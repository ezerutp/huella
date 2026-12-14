//! Fuentes y su índice invertido de huellas.

use std::ops::Range;

use huella_texto::{Documento, tokenizar};

use crate::analisis::{self, Analisis};
use crate::huellas::{MapaHash, hash_palabra, shingles, winnowing};
use crate::{Configuracion, FuenteId, MetaFuente};

/// Un documento contra el que se compara.
#[derive(Debug, Clone)]
pub struct Fuente {
    pub id: FuenteId,
    pub meta: MetaFuente,
    /// Texto original, para mostrar los fragmentos que coinciden.
    pub texto: String,
    /// Hash de cada palabra normalizada.
    pub(crate) palabras: Vec<u64>,
    /// Bytes de `texto` que ocupa cada palabra.
    pub(crate) rangos: Vec<Range<usize>>,
}

impl Fuente {
    /// Número de palabras.
    pub fn palabras(&self) -> usize {
        self.palabras.len()
    }

    /// Texto original de las palabras `inicio..fin`.
    pub fn fragmento(&self, palabras: Range<usize>) -> &str {
        if palabras.is_empty() || palabras.end > self.rangos.len() {
            return "";
        }
        &self.texto[self.rangos[palabras.start].start..self.rangos[palabras.end - 1].end]
    }
}

/// Conjunto de fuentes con su índice de huellas en memoria.
#[derive(Debug, Clone)]
pub struct Corpus {
    configuracion: Configuracion,
    fuentes: Vec<Fuente>,
    /// Huella → (fuente, posición del shingle en la fuente).
    indice: MapaHash<Vec<(FuenteId, u32)>>,
}

impl Corpus {
    pub fn new(configuracion: Configuracion) -> Self {
        Self {
            configuracion,
            fuentes: Vec::new(),
            indice: MapaHash::default(),
        }
    }

    pub fn configuracion(&self) -> Configuracion {
        self.configuracion
    }

    pub fn len(&self) -> usize {
        self.fuentes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fuentes.is_empty()
    }

    pub fn fuentes(&self) -> &[Fuente] {
        &self.fuentes
    }

    pub fn fuente(&self, id: FuenteId) -> Option<&Fuente> {
        self.fuentes.get(id.0 as usize)
    }

    /// Huellas guardadas en el índice.
    pub fn huellas(&self) -> usize {
        self.indice.values().map(Vec::len).sum()
    }

    /// Agrega un documento leído con `huella-texto`. Se compara todo su texto, incluida la
    /// bibliografía.
    pub fn agregar(&mut self, meta: MetaFuente, documento: &Documento) -> FuenteId {
        self.agregar_texto(meta, &documento.texto())
    }

    /// Agrega un texto.
    ///
    /// # Panics
    ///
    /// Si el corpus en memoria supera los 4 294 967 295 fuentes o una fuente esa cantidad
    /// de palabras.
    pub fn agregar_texto(&mut self, meta: MetaFuente, texto: &str) -> FuenteId {
        let preparada = Preparada::new(meta, texto.to_owned(), self.configuracion);
        self.insertar(preparada)
    }

    /// Agrega varios textos. La parte costosa (normalizar y calcular huellas) se hace en
    /// paralelo; el resultado es el mismo que agregarlos uno por uno en este orden.
    ///
    /// # Panics
    ///
    /// Como [`Corpus::agregar_texto`].
    pub fn agregar_textos(&mut self, textos: Vec<(MetaFuente, String)>) -> Vec<FuenteId> {
        let configuracion = self.configuracion;
        let hilos = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .min(textos.len().max(1));
        let tamano = textos.len().div_ceil(hilos).max(1);
        let mut grupos: Vec<Vec<(MetaFuente, String)>> = Vec::new();
        let mut resto = textos.into_iter();
        loop {
            let grupo: Vec<_> = resto.by_ref().take(tamano).collect();
            if grupo.is_empty() {
                break;
            }
            grupos.push(grupo);
        }
        let preparadas: Vec<Preparada> = std::thread::scope(|s| {
            let tareas: Vec<_> = grupos
                .into_iter()
                .map(|grupo| {
                    s.spawn(move || {
                        grupo
                            .into_iter()
                            .map(|(meta, texto)| Preparada::new(meta, texto, configuracion))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            tareas
                .into_iter()
                .flat_map(|t| t.join().expect("un hilo del corpus falló"))
                .collect()
        });
        preparadas.into_iter().map(|p| self.insertar(p)).collect()
    }

    fn insertar(&mut self, p: Preparada) -> FuenteId {
        let id = FuenteId(u32::try_from(self.fuentes.len()).expect("demasiadas fuentes"));
        for (hash, posicion) in p.huellas {
            self.indice.entry(hash).or_default().push((id, posicion));
        }
        self.fuentes.push(Fuente {
            id,
            meta: p.meta,
            texto: p.texto,
            palabras: p.palabras,
            rangos: p.rangos,
        });
        id
    }

    pub(crate) fn buscar(&self, huella: u64) -> &[(FuenteId, u32)] {
        self.indice.get(&huella).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn palabras_de(&self, id: FuenteId) -> &[u64] {
        &self.fuentes[id.0 as usize].palabras
    }

    /// Busca las coincidencias de un documento con todas las fuentes.
    pub fn analizar(&self, documento: &Documento) -> Analisis {
        analisis::analizar(self, documento)
    }
}

/// Una fuente ya tokenizada, con sus huellas, lista para entrar al índice.
struct Preparada {
    meta: MetaFuente,
    texto: String,
    palabras: Vec<u64>,
    rangos: Vec<Range<usize>>,
    huellas: Vec<(u64, u32)>,
}

impl Preparada {
    fn new(meta: MetaFuente, texto: String, configuracion: Configuracion) -> Self {
        let tokens = tokenizar(&texto);
        let palabras: Vec<u64> = tokens.iter().map(|t| hash_palabra(&t.texto)).collect();
        let hashes = shingles(&palabras, configuracion.k);
        let huellas = winnowing(&hashes, configuracion.w)
            .into_iter()
            .map(|i| (hashes[i], u32::try_from(i).expect("fuente demasiado larga")))
            .collect();
        Self {
            meta,
            rangos: tokens.into_iter().map(|t| t.rango).collect(),
            texto,
            palabras,
            huellas,
        }
    }
}

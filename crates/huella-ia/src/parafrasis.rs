//! Búsqueda de paráfrasis: pasajes del documento que dicen lo mismo que una fuente.
//!
//! 1. En el equipo, sin red: el documento y las fuentes se parten en pasajes de unas pocas
//!    oraciones y, para cada pasaje del documento, se eligen los pasajes de las fuentes que
//!    más palabras poco comunes comparten con él ([`preparar`]).
//! 2. Solo esos pares se envían al modelo de lenguaje, que decide si son paráfrasis
//!    ([`consultar`]).
//!
//! Los pasajes que ya coinciden palabra por palabra con el corpus no se buscan: esos ya están
//! en el reporte.

use std::collections::HashMap;
use std::ops::Range;

use huella_motor::{Analisis, Corpus, MetaFuente, Parafrasis};
use huella_texto::{Clase, Documento, Region, tokenizar};
use serde_json::json;
use tokio::task::JoinSet;

use crate::{Cliente, Error, Result, Uso};

/// Instrucciones para el modelo (versionadas en el repositorio).
pub const PROMPT: &str = include_str!("../prompts/parafrasis.md");

/// Opciones de la búsqueda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opciones {
    /// Pasajes del documento que se consultan como mucho (los de más palabras compartidas).
    pub max_pasajes: usize,
    /// Pasajes de fuentes que se comparan con cada pasaje del documento.
    pub candidatas: usize,
    /// Pares por consulta al modelo.
    pub por_consulta: usize,
    /// Consultas a la vez.
    pub simultaneas: usize,
    /// Confianza mínima para marcar una paráfrasis.
    pub confianza: f32,
    /// Palabras de un pasaje: se juntan oraciones hasta este largo.
    pub max_palabras: usize,
    /// Los pasajes más cortos no se comparan.
    pub min_palabras: usize,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            max_pasajes: 60,
            candidatas: 2,
            por_consulta: 8,
            simultaneas: 3,
            confianza: 0.7,
            max_palabras: 70,
            min_palabras: 20,
        }
    }
}

/// Un pasaje del documento y uno de una fuente que se van a comparar.
#[derive(Debug, Clone, PartialEq)]
pub struct Par {
    pub bloque: u32,
    /// Bytes del pasaje en el texto del bloque.
    pub rango: Range<usize>,
    pub texto: String,
    pub fuente: MetaFuente,
    pub texto_fuente: String,
    /// Peso de las palabras poco comunes que comparten.
    puntaje: f32,
}

impl Par {
    /// Un par armado a mano (por ejemplo, para calibrar con pares conocidos).
    pub fn suelto(texto: &str, fuente: MetaFuente, texto_fuente: &str) -> Self {
        Self {
            bloque: 0,
            rango: 0..texto.len(),
            texto: texto.to_owned(),
            fuente,
            texto_fuente: texto_fuente.to_owned(),
            puntaje: 0.0,
        }
    }

    /// Palabras que se envían.
    pub fn palabras(&self) -> usize {
        self.texto.split_whitespace().count() + self.texto_fuente.split_whitespace().count()
    }
}

/// Avance de las consultas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Avance {
    pub hechas: usize,
    pub total: usize,
}

/// Lo que dejó la búsqueda.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Informe {
    pub parafrasis: Vec<Parafrasis>,
    pub pares: usize,
    pub consultas: usize,
    pub uso: Uso,
    /// Último error, si alguna consulta falló.
    pub error: Option<String>,
}

/// De dónde salen los pasajes candidatos.
pub trait Fuentes {
    /// Hasta `max` textos de fuentes (párrafos) que comparten más de los `terminos`, de más a
    /// menos parecido.
    fn parecidos(&mut self, terminos: &[String], max: usize) -> Vec<(MetaFuente, String)>;
}

/// Las fuentes de un [`Corpus`] en memoria (por ejemplo, las de una carpeta).
pub struct EnMemoria<'a> {
    corpus: &'a Corpus,
    pasajes: Vec<(usize, Range<usize>)>,
    indice: Indice,
}

impl std::fmt::Debug for EnMemoria<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnMemoria")
            .field("pasajes", &self.pasajes.len())
            .finish_non_exhaustive()
    }
}

impl<'a> EnMemoria<'a> {
    pub fn new(corpus: &'a Corpus) -> Self {
        let opciones = Opciones::default();
        let mut lista = Vec::new();
        let mut palabras = Vec::new();
        for (i, f) in corpus.fuentes().iter().enumerate() {
            for p in pasajes(&f.texto, &opciones) {
                lista.push((i, p.rango));
                palabras.push(p.palabras);
            }
        }
        let indice = Indice::nuevo(palabras.iter().map(Vec::as_slice));
        Self {
            corpus,
            pasajes: lista,
            indice,
        }
    }
}

impl Fuentes for EnMemoria<'_> {
    fn parecidos(&mut self, terminos: &[String], max: usize) -> Vec<(MetaFuente, String)> {
        self.indice
            .parecidos(terminos, max)
            .into_iter()
            .map(|(u, _)| {
                let (f, r) = &self.pasajes[u];
                let fuente = &self.corpus.fuentes()[*f];
                (fuente.meta.clone(), fuente.texto[r.clone()].to_owned())
            })
            .collect()
    }
}

/// Todo el corpus guardado, con su índice de párrafos (ver [`huella_corpus::Almacen::indexar_parrafos`]).
#[derive(Debug)]
pub struct EnAlmacen<'a> {
    almacen: &'a huella_corpus::Almacen,
    /// Documentos ya leídos: datos y líneas.
    leidos: HashMap<i64, Option<(MetaFuente, Vec<String>)>>,
}

impl<'a> EnAlmacen<'a> {
    pub fn new(almacen: &'a huella_corpus::Almacen) -> Self {
        Self {
            almacen,
            leidos: HashMap::new(),
        }
    }
}

impl Fuentes for EnAlmacen<'_> {
    fn parecidos(&mut self, terminos: &[String], max: usize) -> Vec<(MetaFuente, String)> {
        let Ok(filas) = self.almacen.parrafos_parecidos(terminos, max) else {
            return Vec::new();
        };
        let mut salida = Vec::new();
        for (documento, linea) in filas {
            let leido = self.leidos.entry(documento).or_insert_with(|| {
                self.almacen
                    .texto_de(documento)
                    .ok()
                    .flatten()
                    .map(|(m, t)| (m, t.lines().map(str::to_owned).collect()))
            });
            if let Some((meta, lineas)) = leido
                && let Some(l) = lineas.get(linea)
            {
                salida.push((meta.clone(), l.clone()));
            }
        }
        salida
    }
}

/// Varias fuentes a la vez (por ejemplo, el corpus y una carpeta).
pub struct Varias<'a>(pub Vec<Box<dyn Fuentes + 'a>>);

impl std::fmt::Debug for Varias<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Varias({})", self.0.len())
    }
}

impl Fuentes for Varias<'_> {
    fn parecidos(&mut self, terminos: &[String], max: usize) -> Vec<(MetaFuente, String)> {
        self.0
            .iter_mut()
            .flat_map(|f| f.parecidos(terminos, max))
            .collect()
    }
}

/// Palabras con contenido de un pasaje, sin repetir: las cortas suelen ser artículos y
/// preposiciones.
fn terminos(palabras: &[String]) -> Vec<String> {
    let mut t: Vec<String> = palabras
        .iter()
        .filter(|p| Indice::es_termino(p))
        .cloned()
        .collect();
    t.sort_unstable();
    t.dedup();
    t
}

/// Elige los pares que vale la pena consultar. No usa la red.
pub fn preparar(
    documento: &Documento,
    analisis: &Analisis,
    fuentes: &mut dyn Fuentes,
    opciones: &Opciones,
) -> Vec<Par> {
    let propios = pasajes_documento(documento, analisis, opciones);
    // Por pasaje del documento: sus candidatos y el mejor puntaje.
    let mut grupos: Vec<(f32, Vec<Par>)> = Vec::new();
    for (bloque, p) in &propios {
        let texto = &documento.bloques[*bloque as usize].texto[p.rango.clone()];
        let propios_t = terminos(&p.palabras);
        if propios_t.len() < 4 {
            continue;
        }
        let mut pares: Vec<Par> = Vec::new();
        for (meta, parrafo) in fuentes.parecidos(&propios_t, 10) {
            // El mejor pasaje del párrafo: el que comparte más términos.
            let mejor = pasajes(&parrafo, opciones)
                .into_iter()
                .map(|pf| {
                    let t = terminos(&pf.palabras);
                    let comunes = propios_t
                        .iter()
                        .filter(|x| t.binary_search(x).is_ok())
                        .count();
                    (comunes, pf)
                })
                .max_by_key(|(c, _)| *c);
            let Some((comunes, pf)) = mejor else { continue };
            // Al menos cuatro términos y un cuarto de los del pasaje.
            if comunes < 4 || comunes * 4 < propios_t.len() {
                continue;
            }
            let texto_fuente = parrafo[pf.rango].to_owned();
            if pares.iter().any(|x| x.texto_fuente == texto_fuente) {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let puntaje = comunes as f32 / propios_t.len() as f32;
            pares.push(Par {
                bloque: *bloque,
                rango: p.rango.clone(),
                texto: texto.to_owned(),
                fuente: meta,
                texto_fuente,
                puntaje,
            });
        }
        pares.sort_by(|a, b| b.puntaje.total_cmp(&a.puntaje));
        pares.truncate(opciones.candidatas);
        if let Some(mejor) = pares.first().map(|p| p.puntaje) {
            grupos.push((mejor, pares));
        }
    }
    grupos.sort_by(|a, b| b.0.total_cmp(&a.0));
    grupos.truncate(opciones.max_pasajes);
    let mut pares: Vec<Par> = grupos.into_iter().flat_map(|(_, p)| p).collect();
    pares.sort_by_key(|p| (p.bloque, p.rango.start));
    pares
}

/// Pregunta al modelo por cada par y devuelve las paráfrasis (la de más confianza por pasaje).
pub async fn consultar(
    cliente: &Cliente,
    pares: &[Par],
    opciones: &Opciones,
    aviso: &(dyn Fn(Avance) + Sync),
) -> Result<Informe> {
    let mut informe = Informe {
        pares: pares.len(),
        ..Informe::default()
    };
    let lotes: Vec<(usize, String)> = pares
        .chunks(opciones.por_consulta.max(1))
        .enumerate()
        .map(|(n, lote)| {
            let base = n * opciones.por_consulta.max(1);
            let items: Vec<_> = lote
                .iter()
                .enumerate()
                .map(|(i, p)| json!({"id": base + i, "a": p.texto, "b": p.texto_fuente}))
                .collect();
            (base, json!({ "pares": items }).to_string())
        })
        .collect();
    let total = lotes.len();
    aviso(Avance { hechas: 0, total });
    let mut decisiones: Vec<Option<(bool, f32, String)>> = vec![None; pares.len()];
    let mut tareas = JoinSet::new();
    let mut cola = lotes.into_iter();
    let lanzar = |tareas: &mut JoinSet<_>, (_, usuario): (usize, String)| {
        let cliente = cliente.clone();
        tareas.spawn(async move { cliente.json(PROMPT, &usuario).await });
    };
    for l in cola.by_ref().take(opciones.simultaneas.max(1)) {
        lanzar(&mut tareas, l);
    }
    while let Some(hecha) = tareas.join_next().await {
        let r = hecha.map_err(|e| Error::Respuesta(e.to_string()))?;
        informe.consultas += 1;
        aviso(Avance {
            hechas: informe.consultas,
            total,
        });
        match r {
            Ok((valor, uso)) => {
                informe.uso.entrada += uso.entrada;
                informe.uso.salida += uso.salida;
                for (id, d) in leer_resultados(&valor) {
                    if let Some(slot) = decisiones.get_mut(id) {
                        *slot = Some(d);
                    }
                }
            }
            // Sin clave, sin saldo o sin red no tiene sentido seguir.
            Err(e) if e.es_definitivo() && informe.parafrasis.is_empty() => {
                tareas.abort_all();
                return Err(e);
            }
            Err(e) => {
                let parar = e.es_definitivo() || matches!(e, Error::Limite);
                informe.error = Some(e.to_string());
                if parar {
                    tareas.abort_all();
                    break;
                }
            }
        }
        if let Some(l) = cola.next() {
            lanzar(&mut tareas, l);
        }
    }

    // La de más confianza por pasaje del documento.
    let mut mejores: HashMap<(u32, usize), (usize, f32, String)> = HashMap::new();
    for (i, d) in decisiones.into_iter().enumerate() {
        let Some((true, confianza, motivo)) = d else {
            continue;
        };
        if confianza < opciones.confianza {
            continue;
        }
        let clave = (pares[i].bloque, pares[i].rango.start);
        if mejores.get(&clave).is_none_or(|m| confianza > m.1) {
            mejores.insert(clave, (i, confianza, motivo));
        }
    }
    let mut hallados: Vec<Parafrasis> = mejores
        .into_values()
        .map(|(i, confianza, motivo)| {
            let p = &pares[i];
            Parafrasis {
                bloque: p.bloque,
                rango: p.rango.clone(),
                fuente: p.fuente.clone(),
                texto_fuente: p.texto_fuente.clone(),
                confianza,
                motivo,
            }
        })
        .collect();
    hallados.sort_by_key(|p| (p.bloque, p.rango.start));
    informe.parafrasis = hallados;
    Ok(informe)
}

/// Lee `{"resultados": [{"id", "parafrasis", "confianza", "motivo"}]}`, tolerando campos raros.
fn leer_resultados(valor: &serde_json::Value) -> Vec<(usize, (bool, f32, String))> {
    let lista = valor
        .get("resultados")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    lista
        .iter()
        .filter_map(|r| {
            let id = r
                .get("id")?
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())?;
            let es = r.get("parafrasis")?.as_bool()?;
            #[allow(clippy::cast_possible_truncation)]
            let confianza = r
                .get("confianza")
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0) as f32;
            let motivo = r
                .get("motivo")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Some((id, (es, confianza, motivo)))
        })
        .collect()
}

/// Pasaje de un texto: bytes y palabras normalizadas.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pasaje {
    rango: Range<usize>,
    palabras: Vec<String>,
}

/// Pasajes de los párrafos del cuerpo del documento que no coinciden literalmente.
fn pasajes_documento(
    documento: &Documento,
    analisis: &Analisis,
    opciones: &Opciones,
) -> Vec<(u32, Pasaje)> {
    // Bytes cubiertos por coincidencias, por bloque.
    let mut cubiertos: HashMap<u32, Vec<Range<usize>>> = HashMap::new();
    for t in &analisis.tramos {
        for p in analisis
            .palabras
            .get(t.documento.clone())
            .unwrap_or_default()
        {
            cubiertos.entry(p.bloque).or_default().push(p.rango.clone());
        }
    }
    let mut salida = Vec::new();
    for (b, bloque) in documento.bloques.iter().enumerate() {
        if bloque.clase != Clase::Parrafo || bloque.region != Region::Cuerpo {
            continue;
        }
        let Ok(b) = u32::try_from(b) else { break };
        let cubierto = cubiertos.get(&b);
        for p in pasajes(&bloque.texto, opciones) {
            let dentro = cubierto.map_or(0, |c| {
                c.iter()
                    .filter(|r| r.start >= p.rango.start && r.end <= p.rango.end)
                    .count()
            });
            // Si la mitad ya coincide palabra por palabra, ya está en el reporte.
            if dentro * 2 < p.palabras.len() {
                salida.push((b, p));
            }
        }
    }
    salida
}

/// Parte un texto en pasajes: párrafos (líneas) divididos en grupos de oraciones.
fn pasajes(texto: &str, opciones: &Opciones) -> Vec<Pasaje> {
    let mut salida = Vec::new();
    let mut inicio_linea = 0;
    for linea in texto.split_inclusive('\n') {
        let base = inicio_linea;
        inicio_linea += linea.len();
        let tokens = tokenizar(linea);
        if tokens.len() < opciones.min_palabras {
            continue;
        }
        // Oraciones: índices de tokens donde empieza cada una.
        let mut cortes = vec![0];
        for i in 1..tokens.len() {
            let entre = &linea[tokens[i - 1].rango.end..tokens[i].rango.start];
            if entre.contains(['.', '?', '!', ';']) {
                cortes.push(i);
            }
        }
        cortes.push(tokens.len());
        // Se juntan oraciones hasta `max_palabras`; una oración más larga se corta.
        let mut desde = 0;
        let mut hasta = 0;
        let emitir = |a: usize, b: usize, salida: &mut Vec<Pasaje>| {
            if b - a >= opciones.min_palabras {
                salida.push(Pasaje {
                    rango: base + tokens[a].rango.start..base + tokens[b - 1].rango.end,
                    palabras: tokens[a..b].iter().map(|t| t.texto.clone()).collect(),
                });
            }
        };
        for &c in &cortes[1..] {
            if c - desde > opciones.max_palabras && hasta > desde {
                emitir(desde, hasta, &mut salida);
                desde = hasta;
            }
            while c - desde > opciones.max_palabras {
                emitir(desde, desde + opciones.max_palabras, &mut salida);
                desde += opciones.max_palabras;
            }
            hasta = c;
        }
        if hasta > desde {
            emitir(desde, hasta, &mut salida);
        }
    }
    salida
}

/// Índice invertido de palabras poco comunes, para elegir candidatos sin el modelo.
struct Indice {
    terminos: HashMap<String, u32>,
    /// Pasajes donde aparece cada término.
    apariciones: Vec<Vec<u32>>,
    idf: Vec<f32>,
}

impl Indice {
    /// Palabras con contenido: las cortas suelen ser artículos y preposiciones.
    fn es_termino(p: &str) -> bool {
        p.chars().count() >= 5 && !p.chars().all(|c| c.is_ascii_digit())
    }

    fn nuevo<'a>(pasajes: impl Iterator<Item = &'a [String]>) -> Self {
        let mut terminos: HashMap<String, u32> = HashMap::new();
        let mut apariciones: Vec<Vec<u32>> = Vec::new();
        let mut n = 0u32;
        for (i, palabras) in pasajes.enumerate() {
            let Ok(i) = u32::try_from(i) else { break };
            n = i + 1;
            let mut vistos: Vec<u32> = palabras
                .iter()
                .filter(|p| Self::es_termino(p))
                .map(|p| {
                    let siguiente = u32::try_from(terminos.len()).unwrap_or(u32::MAX);
                    *terminos.entry(p.clone()).or_insert(siguiente)
                })
                .collect();
            vistos.sort_unstable();
            vistos.dedup();
            for t in vistos {
                let t = t as usize;
                if t >= apariciones.len() {
                    apariciones.resize_with(t + 1, Vec::new);
                }
                apariciones[t].push(i);
            }
        }
        #[allow(clippy::cast_precision_loss)]
        let idf = apariciones
            .iter()
            .map(|a| (n as f32 / a.len().max(1) as f32).ln())
            .collect();
        Self {
            terminos,
            apariciones,
            idf,
        }
    }

    /// Hasta `max` pasajes que comparten más palabras poco comunes con `palabras`.
    fn parecidos(&self, palabras: &[String], max: usize) -> Vec<(usize, f32)> {
        let mut vistos: Vec<u32> = palabras
            .iter()
            .filter_map(|p| self.terminos.get(p).copied())
            .collect();
        vistos.sort_unstable();
        vistos.dedup();
        let total: f32 = vistos.iter().map(|&t| self.idf[t as usize]).sum();
        let mut puntaje: HashMap<u32, (f32, usize)> = HashMap::new();
        for &t in &vistos {
            let lista = &self.apariciones[t as usize];
            // Una palabra que está en casi todo no ayuda a elegir y cuesta mucho.
            if lista.len() > 20_000 {
                continue;
            }
            for &p in lista {
                let e = puntaje.entry(p).or_default();
                e.0 += self.idf[t as usize];
                e.1 += 1;
            }
        }
        let mut mejores: Vec<(u32, f32)> = puntaje
            .into_iter()
            // El filtro fino se hace después, con el pasaje completo.
            .filter(|(_, (s, n))| *n >= 3 && *s * 6.0 >= total)
            .map(|(p, (s, _))| (p, s))
            .collect();
        mejores.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        mejores.truncate(max);
        mejores.into_iter().map(|(p, s)| (p as usize, s)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parte_en_pasajes_por_oraciones() {
        let opciones = Opciones {
            max_palabras: 10,
            min_palabras: 3,
            ..Opciones::default()
        };
        let texto = "Uno dos tres cuatro. Cinco seis siete ocho nueve. Diez once.\nCorta.\n\
                     una dos tres cuatro cinco seis siete ocho nueve diez once doce trece";
        let p = pasajes(texto, &opciones);
        let textos: Vec<&str> = p.iter().map(|p| &texto[p.rango.clone()]).collect();
        assert_eq!(
            textos,
            [
                "Uno dos tres cuatro. Cinco seis siete ocho nueve",
                "una dos tres cuatro cinco seis siete ocho nueve diez",
                "once doce trece",
            ]
        );
    }

    #[test]
    fn el_indice_prefiere_pasajes_con_palabras_raras() {
        let pasajes: Vec<Vec<String>> = [
            "la comprension lectora mejora con estrategias de lectura guiada en primaria",
            "la educacion primaria tiene estudiantes y docentes en la escuela",
            "los videojuegos violentos aumentan la agresividad segun algunos estudios",
        ]
        .iter()
        .map(|t| tokenizar(t).into_iter().map(|t| t.texto).collect())
        .collect();
        let indice = Indice::nuevo(pasajes.iter().map(Vec::as_slice));
        let consulta: Vec<String> =
            tokenizar("estrategias de lectura guiada para mejorar la comprension lectora")
                .into_iter()
                .map(|t| t.texto)
                .collect();
        let elegidos: Vec<usize> = indice
            .parecidos(&consulta, 2)
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(elegidos, vec![0]);
    }

    #[test]
    fn lee_resultados_tolerando_errores() {
        let v = json!({"resultados": [
            {"id": 0, "parafrasis": true, "confianza": 0.9, "motivo": "misma definición"},
            {"id": 1, "parafrasis": false, "confianza": 1.5},
            {"id": "x", "parafrasis": true},
        ]});
        let r = leer_resultados(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0], (0, (true, 0.9, "misma definición".to_owned())));
        assert_eq!(r[1], (1, (false, 1.0, String::new())));
    }
}

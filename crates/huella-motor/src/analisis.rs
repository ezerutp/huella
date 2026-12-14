//! Búsqueda de coincidencias: semillas, extensión y fusión de tramos.

use std::collections::HashMap;
use std::ops::Range;

use huella_texto::{Clase, Documento, Region, tokenizar};
use serde::{Deserialize, Serialize};

use crate::corpus::Corpus;
use crate::huellas::{hash_palabra, shingles};
use crate::resultado::{self, Exclusiones, Resultado};
use crate::{Configuracion, FuenteId};

/// Una palabra del documento analizado y lo que hace falta para las exclusiones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PalabraDocumento {
    /// Índice del bloque en [`Documento::bloques`].
    pub bloque: u32,
    /// Bytes que ocupa en el texto del bloque.
    pub rango: Range<usize>,
    /// Está entre comillas o en una cita en bloque.
    pub cita: bool,
    pub region: Region,
}

/// Coincidencia entre un tramo del documento y un tramo de una fuente, en palabras.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tramo {
    pub fuente: FuenteId,
    /// Palabras del documento.
    pub documento: Range<usize>,
    /// Palabras de la fuente.
    pub en_fuente: Range<usize>,
}

/// Coincidencias de un documento, antes de aplicar exclusiones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analisis {
    pub configuracion: Configuracion,
    pub palabras: Vec<PalabraDocumento>,
    /// Tramos ordenados por fuente y posición en el documento.
    pub tramos: Vec<Tramo>,
}

impl Analisis {
    /// Aplica las exclusiones y calcula el índice. Es rápido: no vuelve a buscar.
    pub fn calcular(&self, exclusiones: &Exclusiones) -> Resultado {
        resultado::calcular(self, exclusiones)
    }

    /// Fuentes con al menos un tramo, sin repetir.
    pub fn fuentes(&self) -> Vec<FuenteId> {
        let mut ids: Vec<FuenteId> = self.tramos.iter().map(|t| t.fuente).collect();
        ids.dedup();
        ids
    }
}

pub(crate) fn analizar(corpus: &Corpus, documento: &Documento) -> Analisis {
    let configuracion = corpus.configuracion();
    let (palabras, hashes) = palabras_del_documento(documento);
    let exactas = coincidencias_exactas(corpus, &hashes, configuracion.k, configuracion.comun);
    let tramos = fundir(exactas, configuracion.hueco);
    Analisis {
        configuracion,
        palabras,
        tramos,
    }
}

fn palabras_del_documento(documento: &Documento) -> (Vec<PalabraDocumento>, Vec<u64>) {
    let mut palabras = Vec::new();
    let mut hashes = Vec::new();
    for (i, bloque) in documento.bloques.iter().enumerate() {
        let en_bloque = bloque.clase == Clase::CitaEnBloque;
        let indice = u32::try_from(i).unwrap_or(u32::MAX);
        for token in tokenizar(&bloque.texto) {
            let cita = en_bloque
                || bloque
                    .citas
                    .iter()
                    .any(|c| c.start <= token.rango.start && token.rango.end <= c.end);
            hashes.push(hash_palabra(&token.texto));
            palabras.push(PalabraDocumento {
                bloque: indice,
                rango: token.rango,
                cita,
                region: bloque.region,
            });
        }
    }
    (palabras, hashes)
}

/// Extiende cada semilla mientras las palabras coincidan. Devuelve coincidencias exactas
/// (pueden solaparse entre fuentes, nunca en la misma diagonal de una fuente).
#[allow(clippy::many_single_char_names)]
fn coincidencias_exactas(corpus: &Corpus, documento: &[u64], k: usize, comun: usize) -> Vec<Tramo> {
    let mut exactas = Vec::new();
    // Fin (en el documento) de la última coincidencia de cada fuente y diagonal.
    let mut fin_por_diagonal: HashMap<(FuenteId, i64), usize> = HashMap::new();
    for (i, huella) in shingles(documento, k).into_iter().enumerate() {
        let apariciones = corpus.buscar(huella);
        if comun > 0 && fuentes_distintas(apariciones, comun + 1) > comun {
            continue;
        }
        for &(fuente, j) in apariciones {
            let j = j as usize;
            let diagonal = i64::try_from(i).unwrap_or(i64::MAX)
                - i64::from(u32::try_from(j).unwrap_or(u32::MAX));
            if fin_por_diagonal
                .get(&(fuente, diagonal))
                .is_some_and(|&fin| i < fin)
            {
                continue;
            }
            let texto_fuente = corpus.palabras_de(fuente);
            // Descarta colisiones de hash.
            if documento[i..i + k] != texto_fuente[j..j + k] {
                continue;
            }
            let (mut a, mut b) = (i, j);
            while a > 0 && b > 0 && documento[a - 1] == texto_fuente[b - 1] {
                a -= 1;
                b -= 1;
            }
            let (mut e, mut g) = (i + k, j + k);
            while e < documento.len() && g < texto_fuente.len() && documento[e] == texto_fuente[g] {
                e += 1;
                g += 1;
            }
            fin_por_diagonal.insert((fuente, diagonal), e);
            exactas.push(Tramo {
                fuente,
                documento: a..e,
                en_fuente: b..g,
            });
        }
    }
    exactas
}

/// Fuentes distintas en `apariciones` (ordenadas por fuente), contando hasta `tope`.
fn fuentes_distintas(apariciones: &[(FuenteId, u32)], tope: usize) -> usize {
    let mut n = 0;
    let mut ultima = None;
    for &(fuente, _) in apariciones {
        if ultima != Some(fuente) {
            n += 1;
            ultima = Some(fuente);
            if n >= tope {
                break;
            }
        }
    }
    n
}

/// Funde las coincidencias de una misma fuente separadas por `hueco` palabras o menos,
/// en el documento y en la fuente.
fn fundir(mut exactas: Vec<Tramo>, hueco: usize) -> Vec<Tramo> {
    exactas.sort_by_key(|t| (t.fuente, t.documento.start, t.en_fuente.start));
    let mut tramos: Vec<Tramo> = Vec::with_capacity(exactas.len());
    for t in exactas {
        if let Some(ultimo) = tramos.last_mut() {
            let cerca = ultimo.fuente == t.fuente
                && t.documento.start <= ultimo.documento.end + hueco
                && t.en_fuente.start >= ultimo.en_fuente.start
                && t.en_fuente.start <= ultimo.en_fuente.end + hueco;
            if cerca {
                ultimo.documento.end = ultimo.documento.end.max(t.documento.end);
                ultimo.en_fuente.end = ultimo.en_fuente.end.max(t.en_fuente.end);
                continue;
            }
        }
        tramos.push(t);
    }
    tramos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tramo(f: u32, d: Range<usize>, e: Range<usize>) -> Tramo {
        Tramo {
            fuente: FuenteId(f),
            documento: d,
            en_fuente: e,
        }
    }

    #[test]
    fn funde_con_huecos_pequenos() {
        let t = fundir(
            vec![
                tramo(0, 0..10, 5..15),
                tramo(0, 11..20, 16..25),
                tramo(1, 12..18, 0..6),
            ],
            2,
        );
        assert_eq!(t, [tramo(0, 0..20, 5..25), tramo(1, 12..18, 0..6)]);
    }

    #[test]
    fn no_funde_si_la_fuente_salta_lejos() {
        let t = fundir(vec![tramo(0, 0..10, 100..110), tramo(0, 10..20, 0..10)], 2);
        assert_eq!(t.len(), 2);
    }
}

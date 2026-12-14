//! Reportes en HTML y PDF y archivos de proyecto `.huella`.
//!
//! Un [`Proyecto`] reúne todo lo necesario para ver y recalcular un análisis sin el corpus:
//! el documento, las coincidencias en bruto, las exclusiones elegidas y, de cada fuente, sus
//! datos y los fragmentos que coinciden. Se guarda como `.huella` ([`guardar`] y [`abrir`]) y
//! se exporta a HTML ([`html`]) o PDF ([`pdf`]).

mod archivo;
pub mod asistente;
pub mod calibracion;
pub mod deteccion;
mod error;
pub mod html;
mod iconos;
mod metricas;
pub mod pdf;
mod resumen;
pub mod revision;
pub mod vista;

use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use huella_motor::{Analisis, Corpus, Exclusiones, FuenteId, MetaFuente, Parafrasis, Resultado};
use huella_texto::Documento;
use serde::{Deserialize, Serialize};

pub use archivo::{FORMATO, abrir, guardar};
pub use error::{Error, Result};
pub use resumen::{resumen, resumen_json};

/// Palabras de contexto que se guardan antes y después de cada fragmento de fuente.
const CONTEXTO: usize = 25;

/// Datos generales del análisis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Versión del formato `.huella`.
    pub formato: u32,
    /// Versión de Huella que lo creó.
    pub version_huella: String,
    /// Segundos desde 1970 (UTC).
    pub creado: u64,
    /// Nombre del archivo analizado.
    pub archivo: String,
    /// Hash xxh3 del texto del documento, en hexadecimal.
    pub hash_documento: String,
}

/// Una fuente con al menos una coincidencia, tal como se guarda en el proyecto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuenteGuardada {
    pub id: FuenteId,
    pub meta: MetaFuente,
    /// Palabras de la fuente completa.
    pub palabras: usize,
}

/// Texto de una fuente que coincide con el documento, con algo de contexto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fragmento {
    pub fuente: FuenteId,
    /// Palabras de la fuente que coinciden.
    pub en_fuente: Range<usize>,
    pub antes: String,
    pub texto: String,
    pub despues: String,
}

/// Un análisis completo, que se puede guardar, reabrir y exportar sin el corpus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proyecto {
    pub manifest: Manifest,
    pub documento: Documento,
    pub analisis: Analisis,
    pub exclusiones: Exclusiones,
    pub fuentes: Vec<FuenteGuardada>,
    /// Un fragmento por cada tramo de `analisis.tramos`, en el mismo orden.
    pub fragmentos: Vec<Fragmento>,
    /// Posibles paráfrasis, si se buscaron. No suman al índice.
    #[serde(default)]
    pub parafrasis: Vec<Parafrasis>,
    /// Explicación y sugerencias del asistente IA, si se pidieron.
    #[serde(default)]
    pub asistente: Option<asistente::Asistente>,
    /// Párrafos reescritos desde el reporte y ruta del documento original.
    #[serde(default)]
    pub revision: revision::Revision,
    /// Detección de escritura con IA, si se pidió. No suma al índice.
    #[serde(default)]
    pub ia: Option<deteccion::DeteccionIa>,
}

impl Proyecto {
    /// Reúne el análisis de `documento` contra `corpus`.
    pub fn nuevo(
        archivo: &str,
        documento: Documento,
        corpus: &Corpus,
        analisis: Analisis,
        exclusiones: Exclusiones,
    ) -> Self {
        let mut fuentes = Vec::new();
        for id in analisis.fuentes() {
            if let Some(f) = corpus.fuente(id) {
                fuentes.push(FuenteGuardada {
                    id,
                    meta: f.meta.clone(),
                    palabras: f.palabras(),
                });
            }
        }
        let fragmentos = analisis
            .tramos
            .iter()
            .map(|t| {
                let Some(f) = corpus.fuente(t.fuente) else {
                    return Fragmento {
                        fuente: t.fuente,
                        en_fuente: t.en_fuente.clone(),
                        antes: String::new(),
                        texto: String::new(),
                        despues: String::new(),
                    };
                };
                let r = &t.en_fuente;
                let antes = r.start.saturating_sub(CONTEXTO)..r.start;
                let despues = r.end..(r.end + CONTEXTO).min(f.palabras());
                Fragmento {
                    fuente: t.fuente,
                    en_fuente: r.clone(),
                    antes: f.fragmento(antes).to_owned(),
                    texto: f.fragmento(r.clone()).to_owned(),
                    despues: f.fragmento(despues).to_owned(),
                }
            })
            .collect();
        let creado = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let hash = xxhash_rust::xxh3::xxh3_64(documento.texto().as_bytes());
        Self {
            manifest: Manifest {
                formato: FORMATO,
                version_huella: env!("CARGO_PKG_VERSION").to_owned(),
                creado,
                archivo: archivo.to_owned(),
                hash_documento: format!("{hash:016x}"),
            },
            documento,
            analisis,
            exclusiones,
            fuentes,
            fragmentos,
            parafrasis: Vec::new(),
            asistente: None,
            revision: revision::Revision::default(),
            ia: None,
        }
    }

    /// Índice con las exclusiones guardadas.
    pub fn resultado(&self) -> Resultado {
        self.analisis.calcular(&self.exclusiones)
    }

    /// Datos de una fuente.
    pub fn fuente(&self, id: FuenteId) -> Option<&FuenteGuardada> {
        self.fuentes.iter().find(|f| f.id == id)
    }

    /// Fragmento de la fuente para un tramo.
    pub fn fragmento(&self, fuente: FuenteId, en_fuente: &Range<usize>) -> Option<&Fragmento> {
        self.fragmentos
            .iter()
            .find(|f| f.fuente == fuente && f.en_fuente == *en_fuente)
    }
}

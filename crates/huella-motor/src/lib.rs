//! Huellas, coincidencias exactas, exclusiones y cálculo del índice de similitud.
//!
//! El motor es determinista y no usa IA:
//!
//! 1. Cada texto se parte en palabras normalizadas ([`huella_texto::tokenizar`]) y cada
//!    secuencia de `k` palabras (shingle) recibe un hash de 64 bits.
//! 2. De las fuentes se guardan solo las huellas que elige el *winnowing* (el mínimo de cada
//!    ventana de `w` hashes) en un índice invertido.
//! 3. Del documento se consultan todos sus shingles. Cada hash compartido es una semilla que
//!    se extiende palabra por palabra hacia ambos lados; los tramos cercanos de una misma
//!    fuente se funden tolerando huecos pequeños.
//! 4. [`Analisis::calcular`] aplica las exclusiones y atribuye cada palabra a una sola fuente
//!    (la de mayor cobertura), como Turnitin. Cambiar las exclusiones no repite la búsqueda.
//!
//! Con `k = 5` y `w = 4` se detecta con seguridad toda coincidencia de al menos
//! `w + k − 1 = 8` palabras; las más cortas se detectan solo a veces.
//!
//! ```
//! use huella_motor::{Corpus, Configuracion, Exclusiones, MetaFuente};
//!
//! let mut corpus = Corpus::new(Configuracion::default());
//! let fuente = "La comprensión lectora es un proceso complejo que requiere habilidades \
//!               cognitivas y lingüísticas para construir el significado del texto.";
//! corpus.agregar_texto(MetaFuente::new("Tesis de ejemplo", "repositorio"), fuente);
//!
//! let doc = huella_texto::leer_texto(
//!     "Como se sabe, la comprensión lectora es un proceso complejo que requiere \
//!      habilidades cognitivas y lingüísticas para construir el significado del texto. \
//!      Este trabajo propone actividades nuevas en el aula.",
//! );
//! let resultado = corpus.analizar(&doc).calcular(&Exclusiones::default());
//! assert_eq!(resultado.palabras_coincidentes, 19);
//! assert_eq!(resultado.fuentes.len(), 1);
//! ```

mod analisis;
mod corpus;
mod huellas;
mod resultado;

use serde::{Deserialize, Serialize};

pub use analisis::{Analisis, PalabraDocumento, Tramo};
pub use corpus::{Corpus, Fuente};
pub use resultado::{Exclusiones, Resultado, ResultadoFuente, TramoAtribuido};

/// Parámetros del motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configuracion {
    /// Palabras por shingle.
    pub k: usize,
    /// Ventana del winnowing, en shingles.
    pub w: usize,
    /// Palabras distintas toleradas entre dos tramos de la misma fuente para fundirlos.
    pub hueco: usize,
}

impl Default for Configuracion {
    fn default() -> Self {
        Self {
            k: 5,
            w: 4,
            hueco: 2,
        }
    }
}

/// Identificador de una fuente dentro de un [`Corpus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FuenteId(pub u32);

/// Datos de una fuente para mostrar en el reporte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaFuente {
    /// Título o nombre del archivo.
    pub titulo: String,
    /// De dónde viene: URL, repositorio o ruta.
    pub origen: String,
    #[serde(default)]
    pub tipo: TipoFuente,
}

impl MetaFuente {
    /// Fuente de tipo [`TipoFuente::Local`].
    pub fn new(titulo: impl Into<String>, origen: impl Into<String>) -> Self {
        Self {
            titulo: titulo.into(),
            origen: origen.into(),
            tipo: TipoFuente::Local,
        }
    }

    #[must_use]
    pub fn con_tipo(mut self, tipo: TipoFuente) -> Self {
        self.tipo = tipo;
        self
    }
}

/// De qué clase es una fuente, para el desglose del índice.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TipoFuente {
    /// Tesis y trabajos de repositorios institucionales.
    Repositorio,
    /// Artículos y libros.
    Publicacion,
    /// Páginas web.
    Internet,
    /// Archivos de una carpeta local.
    #[default]
    Local,
}

impl TipoFuente {
    pub fn nombre(self) -> &'static str {
        match self {
            TipoFuente::Repositorio => "Repositorios",
            TipoFuente::Publicacion => "Publicaciones",
            TipoFuente::Internet => "Internet",
            TipoFuente::Local => "Archivos locales",
        }
    }
}

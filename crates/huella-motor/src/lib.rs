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

/// Huellas que se guardan de una fuente (las que elige el winnowing), sin repetir y
/// ordenadas. Sirven para un índice persistente: dos textos que comparten una
/// secuencia de al menos `w + k − 1` palabras comparten al menos una de estas huellas.
pub fn huellas_de_fuente(texto: &str, configuracion: Configuracion) -> Vec<u64> {
    let palabras = palabras_hash(texto);
    let shingles = huellas::shingles(&palabras, configuracion.k);
    let mut elegidas: Vec<u64> = huellas::winnowing(&shingles, configuracion.w)
        .into_iter()
        .map(|i| shingles[i])
        .collect();
    elegidas.sort_unstable();
    elegidas.dedup();
    elegidas
}

/// Todos los shingles de un documento, sin repetir y ordenados: lo que se consulta en un
/// índice de huellas de fuentes.
pub fn huellas_de_documento(texto: &str, configuracion: Configuracion) -> Vec<u64> {
    let mut shingles = huellas::shingles(&palabras_hash(texto), configuracion.k);
    shingles.sort_unstable();
    shingles.dedup();
    shingles
}

fn palabras_hash(texto: &str) -> Vec<u64> {
    huella_texto::tokenizar(texto)
        .iter()
        .map(|t| huellas::hash_palabra(&t.texto))
        .collect()
}

/// Parámetros del motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configuracion {
    /// Palabras por shingle.
    pub k: usize,
    /// Ventana del winnowing, en shingles.
    pub w: usize,
    /// Palabras distintas toleradas entre dos tramos de la misma fuente para fundirlos.
    pub hueco: usize,
    /// Un shingle que está en más fuentes que estas es una frase común ("antes, durante y
    /// después de la lectura") y no inicia una coincidencia por sí solo; dentro de un tramo
    /// copiado más largo sí cuenta. 0 = sin límite.
    #[serde(default)]
    pub comun: usize,
}

impl Default for Configuracion {
    fn default() -> Self {
        Self {
            k: 5,
            w: 4,
            hueco: 2,
            comun: 0,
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

/// Un pasaje del documento que dice lo mismo que una fuente con otras palabras, según un
/// modelo de lenguaje.
///
/// Es un indicador aparte: no suma al índice de similitud.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parafrasis {
    /// Índice del bloque en `Documento::bloques`.
    pub bloque: u32,
    /// Bytes del pasaje en el texto del bloque.
    pub rango: std::ops::Range<usize>,
    pub fuente: MetaFuente,
    /// Pasaje de la fuente.
    pub texto_fuente: String,
    /// Confianza del modelo, de 0 a 1.
    pub confianza: f32,
    /// Por qué el modelo cree que es paráfrasis.
    pub motivo: String,
}

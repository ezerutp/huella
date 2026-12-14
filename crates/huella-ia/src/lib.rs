//! Paráfrasis y asistente con un modelo de lenguaje por API.
//!
//! El modelo corre en el servidor del proveedor (DeepSeek por defecto, o cualquier API
//! compatible con la de OpenAI, también local como Ollama), así que funciona en cualquier
//! equipo. Solo se envían los fragmentos necesarios: [`parafrasis::preparar`] elige en el
//! equipo, sin red, los pares de pasajes que vale la pena consultar y cuántas palabras son, y
//! [`reescritura::preparar`] arma el párrafo que el estudiante pide reescribir con sus fuentes.

pub mod asistente;
pub mod cliente;
pub mod deteccion;
pub mod parafrasis;
pub mod reescritura;

pub use cliente::{Cliente, Uso};

/// Errores de este crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "falta la clave de la API: guárdala en Ajustes o en la variable de entorno DEEPSEEK_API_KEY"
    )]
    SinClave,
    #[error("la API rechazó la clave")]
    ClaveInvalida,
    #[error("la cuenta de la API no tiene saldo")]
    SinSaldo,
    #[error("la API pide esperar (límite de uso)")]
    Limite,
    #[error("no se pudo conectar con la API: {0}")]
    Red(String),
    #[error("la API respondió {0}: {1}")]
    Api(u16, String),
    #[error("la respuesta del modelo no es válida: {0}")]
    Respuesta(String),
}

impl Error {
    /// Si no tiene sentido seguir haciendo consultas.
    pub fn es_definitivo(&self) -> bool {
        matches!(
            self,
            Self::SinClave | Self::ClaveInvalida | Self::SinSaldo | Self::Red(_)
        )
    }
}

pub type Result<T> = std::result::Result<T, Error>;

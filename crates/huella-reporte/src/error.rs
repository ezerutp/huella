use thiserror::Error;

/// Errores al guardar, abrir o exportar un análisis.
#[derive(Debug, Error)]
pub enum Error {
    #[error("no se pudo leer o escribir el archivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("el archivo .huella está dañado: {0}")]
    Danado(String),
    #[error(
        "el archivo .huella usa el formato {0}, más nuevo que el de esta versión ({1}); actualiza Huella"
    )]
    FormatoNuevo(u32, u32),
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Danado(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Danado(e.to_string())
    }
}

/// Resultado de este crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

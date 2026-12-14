use thiserror::Error;

/// Errores al leer un documento.
#[derive(Debug, Error)]
pub enum Error {
    #[error("no se pudo leer el archivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("el DOCX está dañado: {0}")]
    Docx(String),
    #[error("no se pudo extraer el texto del PDF: {0}")]
    Pdf(String),
    #[error("es un .doc antiguo de Word; guárdalo como .docx y vuelve a intentarlo")]
    DocAntiguo,
    #[error("el archivo de texto no está en UTF-8")]
    NoEsUtf8,
    #[error("{0}")]
    Formato(String),
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Error::Docx(e.to_string())
    }
}

impl From<quick_xml::Error> for Error {
    fn from(e: quick_xml::Error) -> Self {
        Error::Docx(e.to_string())
    }
}

/// Resultado de este crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

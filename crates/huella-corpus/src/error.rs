use thiserror::Error;

/// Errores del corpus.
#[derive(Debug, Error)]
pub enum Error {
    #[error("base de datos: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("red: {0}")]
    Red(String),
    #[error("HTTP {estado} en {url}")]
    Http { estado: u16, url: String },
    #[error("robots.txt no permite {0}")]
    Robots(String),
    #[error("el sitio pide verificar que no es un robot: {0}")]
    Desafio(String),
    #[error("respuesta de {origen} no válida: {detalle}")]
    Formato { origen: String, detalle: String },
    #[error("sin PDF de acceso abierto: {0}")]
    SinPdf(&'static str),
    #[error("descartado: {0}")]
    Descartado(String),
    #[error("el archivo supera {0} MB")]
    MuyGrande(u64),
    #[error("texto: {0}")]
    Texto(#[from] huella_texto::Error),
    #[error("el corpus usa el formato {0}, distinto al de esta versión; créalo de nuevo")]
    Esquema(i64),
    #[error("la base fue creada con k={k} y w={w}; esta versión usa otros valores")]
    Configuracion { k: usize, w: usize },
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // Sin la URL completa: puede llevar una clave de API en la consulta.
        Error::Red(e.without_url().to_string())
    }
}

/// Resultado de este crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

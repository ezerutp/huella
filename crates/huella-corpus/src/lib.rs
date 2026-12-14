//! Cosecha de repositorios abiertos, descargas y almacenamiento del corpus.
//!
//! El corpus es una base SQLite local con los metadatos de cada tesis o artículo
//! ([`Almacen`]), su texto comprimido con zstd y un índice de huellas para encontrar
//! rápido las fuentes candidatas de un documento. Se llena con [`cosechar`]:
//!
//! 1. Se piden los metadatos a cada repositorio ([`catalogo`]): OAI-PMH (DSpace), la API de
//!    VuFind (ALICIA, La Referencia), OpenAlex o CORE. Se guardan solo los registros de
//!    educación ([`filtro`]) y el punto donde quedó cada repositorio, para reanudar.
//! 2. De cada registro se busca el PDF (enlace directo o `citation_pdf_url` en la página
//!    del ítem), se descarga respetando `robots.txt` y una espera por dominio, se extrae
//!    el texto y se indexa. La misma tesis en dos repositorios se guarda una sola vez.
//!
//! El corpus se usa solo para comparar en local: no se redistribuye.

mod almacen;
mod cosecha;
mod enlace;
mod error;
pub mod filtro;
mod fuentes;
mod red;
mod repositorios;

use std::path::PathBuf;

pub use almacen::{
    Agregado, Almacen, Candidato, Estado, MetaDocumento, PALABRAS_PARRAFO, PaginaWeb, Resumen,
    ResumenRepositorio, dominio,
};
pub use cosecha::{Evento, OpcionesCosecha, cosechar};
pub use enlace::pdf_en_pagina;
pub use error::{Error, Result};
pub use fuentes::Registro;
pub use red::{Red, Respuesta, dominio_de};
pub use repositorios::{Origen, Repositorio, catalogo};

/// User-Agent de todas las peticiones: identifica el proyecto, sin datos del usuario.
pub const USER_AGENT: &str = concat!(
    "Huella/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ezerutp/huella)"
);

/// Ruta del corpus: `HUELLA_CORPUS` si está definida o, si no, `corpus.sqlite` en la carpeta
/// de datos del usuario (`~/.local/share/huella` en Linux).
pub fn ruta_por_defecto() -> PathBuf {
    if let Some(ruta) = std::env::var_os("HUELLA_CORPUS") {
        return PathBuf::from(ruta);
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("huella")
        .join("corpus.sqlite")
}

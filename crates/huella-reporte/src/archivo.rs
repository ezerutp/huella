//! Archivo de proyecto `.huella`: un ZIP con JSON.

use std::io::{Cursor, Read, Write};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use zip::write::SimpleFileOptions;

use crate::{Error, Proyecto, Result, revision};

/// Versión actual del formato.
pub const FORMATO: u32 = 1;

/// Partes del archivo.
const MANIFEST: &str = "manifest.json";
const DOCUMENTO: &str = "documento.json";
const ANALISIS: &str = "analisis.json";
const CONFIGURACION: &str = "configuracion.json";
const RESULTADO: &str = "resultado.json";
const FUENTES: &str = "fuentes.json";
const FRAGMENTOS: &str = "fragmentos.json";
/// Opcional: los archivos anteriores a la búsqueda de paráfrasis no lo tienen.
const PARAFRASIS: &str = "parafrasis.json";
/// Opcional: explicación y sugerencias del asistente.
const ASISTENTE: &str = "asistente.json";
/// Opcional: párrafos reescritos y ruta del documento original.
const REVISION: &str = "revision.json";
/// Opcional: detección de escritura con IA.
const IA: &str = "ia.json";

/// Guarda el proyecto en un archivo `.huella`.
pub fn guardar(proyecto: &Proyecto, ruta: impl AsRef<Path>) -> Result<()> {
    std::fs::write(ruta, a_bytes(proyecto)?)?;
    Ok(())
}

/// Abre un archivo `.huella`.
pub fn abrir(ruta: impl AsRef<Path>) -> Result<Proyecto> {
    desde_bytes(&std::fs::read(ruta)?)
}

/// El proyecto como bytes de un archivo `.huella`.
pub fn a_bytes(proyecto: &Proyecto) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let opciones = SimpleFileOptions::default();
    let mut parte = |nombre: &str, valor: &dyn erased::Json| -> Result<()> {
        zip.start_file(nombre, opciones)?;
        zip.write_all(&valor.json()?)?;
        Ok(())
    };
    parte(MANIFEST, &proyecto.manifest)?;
    parte(DOCUMENTO, &proyecto.documento)?;
    parte(ANALISIS, &proyecto.analisis)?;
    parte(CONFIGURACION, &proyecto.exclusiones)?;
    // Se guarda para que otras herramientas lo lean sin recalcular; al abrir se recalcula.
    parte(RESULTADO, &proyecto.resultado())?;
    parte(FUENTES, &proyecto.fuentes)?;
    parte(FRAGMENTOS, &proyecto.fragmentos)?;
    if !proyecto.parafrasis.is_empty() {
        parte(PARAFRASIS, &proyecto.parafrasis)?;
    }
    if let Some(a) = &proyecto.asistente {
        parte(ASISTENTE, a)?;
    }
    if !proyecto.revision.vacia() {
        parte(REVISION, &proyecto.revision)?;
    }
    if let Some(ia) = &proyecto.ia {
        parte(IA, ia)?;
    }
    zip.finish()?;
    Ok(buf.into_inner())
}

/// Lee un proyecto desde los bytes de un archivo `.huella`.
pub fn desde_bytes(bytes: &[u8]) -> Result<Proyecto> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let manifest: crate::Manifest = leer(&mut zip, MANIFEST)?;
    if manifest.formato > FORMATO {
        return Err(Error::FormatoNuevo(manifest.formato, FORMATO));
    }
    Ok(Proyecto {
        documento: leer(&mut zip, DOCUMENTO)?,
        analisis: leer(&mut zip, ANALISIS)?,
        exclusiones: leer(&mut zip, CONFIGURACION)?,
        fuentes: leer(&mut zip, FUENTES)?,
        fragmentos: leer(&mut zip, FRAGMENTOS)?,
        parafrasis: if zip.index_for_name(PARAFRASIS).is_some() {
            leer(&mut zip, PARAFRASIS)?
        } else {
            Vec::new()
        },
        asistente: if zip.index_for_name(ASISTENTE).is_some() {
            Some(leer(&mut zip, ASISTENTE)?)
        } else {
            None
        },
        revision: if zip.index_for_name(REVISION).is_some() {
            leer(&mut zip, REVISION)?
        } else {
            revision::Revision::default()
        },
        ia: if zip.index_for_name(IA).is_some() {
            Some(leer(&mut zip, IA)?)
        } else {
            None
        },
        manifest,
    })
}

fn leer<T: DeserializeOwned>(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, nombre: &str) -> Result<T> {
    let mut parte = zip
        .by_name(nombre)
        .map_err(|_| Error::Danado(format!("falta {nombre}")))?;
    let mut bytes = Vec::new();
    parte.read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Danado(format!("{nombre}: {e}")))
}

/// Serialización a JSON detrás de un `dyn`, para escribir partes de distinto tipo.
mod erased {
    pub trait Json {
        fn json(&self) -> serde_json::Result<Vec<u8>>;
    }

    impl<T: super::Serialize> Json for T {
        fn json(&self) -> serde_json::Result<Vec<u8>> {
            serde_json::to_vec(self)
        }
    }
}

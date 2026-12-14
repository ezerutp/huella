//! Lectura de DOCX y PDF, normalización y segmentación del texto.
//!
//! Convierte un documento en una lista de [`Bloque`]s (párrafos, títulos, citas en bloque,
//! celdas de tabla y notas al pie) y marca qué partes son carátula, bibliografía o anexos, y
//! qué tramos van entre comillas. El motor de coincidencias trabaja luego sobre los
//! [`Token`]s de cada bloque, que guardan su posición en el texto original.
//!
//! ```
//! let doc = huella_texto::leer_texto("Introducción\n\nSegún Pérez, «leer es comprender».");
//! assert_eq!(doc.palabras(), 6);
//! assert_eq!(doc.bloques[1].citas.len(), 1);
//! ```

mod docx;
mod error;
mod normalizar;
mod numeracion;
mod pdf;
mod revisar;
mod segmentar;
mod sospechosos;

use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use error::{Error, Result};
pub use normalizar::{Token, contar_palabras, normalizar, tokenizar};
pub use revisar::{Cambio, Revisado, reemplazar_parrafos};

/// Documento leído y segmentado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Documento {
    /// Formato del archivo de origen.
    pub formato: Formato,
    /// Bloques de texto en orden de lectura.
    pub bloques: Vec<Bloque>,
    /// Número de páginas; 1 si el formato no las tiene.
    pub paginas: u32,
    /// Avisos encontrados al leer (PDF escaneado, caracteres invisibles, etc.).
    pub avisos: Vec<Aviso>,
}

/// Formato del archivo de origen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Formato {
    Docx,
    Pdf,
    Texto,
}

/// Un párrafo, título, celda o nota del documento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bloque {
    /// Texto tal como aparece en el documento.
    pub texto: String,
    pub clase: Clase,
    pub region: Region,
    /// Página donde empieza el bloque (desde 1).
    pub pagina: u32,
    /// Tramos entre comillas, en bytes de `texto` e incluyendo las comillas.
    pub citas: Vec<Range<usize>>,
}

/// Qué tipo de bloque es.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "tipo")]
pub enum Clase {
    Parrafo,
    /// Título de sección; `nivel` 1 es el más alto.
    Titulo {
        nivel: u8,
    },
    /// Cita larga sangrada, sin comillas.
    CitaEnBloque,
    ElementoDeLista,
    CeldaDeTabla,
    NotaAlPie,
}

/// Parte del documento a la que pertenece un bloque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    Caratula,
    Cuerpo,
    Bibliografia,
    Anexos,
}

/// Algo raro que se encontró al leer el documento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aviso {
    pub tipo: TipoAviso,
    /// Cuántas veces aparece (caracteres, palabras o páginas, según el tipo).
    pub cantidad: usize,
    /// Algunos ejemplos para mostrar al usuario.
    pub ejemplos: Vec<String>,
}

/// Tipos de aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoAviso {
    /// El PDF casi no tiene texto: probablemente es una imagen escaneada.
    PdfEscaneado,
    /// Caracteres de ancho cero o de control de dirección dentro del texto.
    CaracteresInvisibles,
    /// Palabras que mezclan letras latinas con cirílicas o griegas parecidas.
    Homoglifos,
    /// Texto marcado como oculto en el DOCX (no se analiza).
    TextoOculto,
    /// Texto de color blanco en el DOCX.
    TextoBlanco,
}

impl Aviso {
    /// Explicación breve para el usuario.
    pub fn mensaje(&self) -> String {
        let n = self.cantidad;
        match self.tipo {
            TipoAviso::PdfEscaneado => {
                "El PDF casi no tiene texto: parece escaneado. Usa el DOCX original o un PDF con texto."
                    .to_owned()
            }
            TipoAviso::CaracteresInvisibles => {
                format!("Hay {n} caracteres invisibles dentro del texto; se ignoran al comparar.")
            }
            TipoAviso::Homoglifos => {
                format!("Hay {n} palabras con letras cirílicas o griegas que imitan letras latinas.")
            }
            TipoAviso::TextoOculto => {
                format!("Hay {n} caracteres de texto oculto; no se analizan.")
            }
            TipoAviso::TextoBlanco => format!("Hay {n} caracteres de texto en color blanco."),
        }
    }
}

/// Cómo extraer el texto de un PDF.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MotorPdf {
    /// `pdftotext` si está instalado; si no, el extractor interno.
    #[default]
    Auto,
    /// Solo el extractor interno.
    Interno,
    /// Solo `pdftotext` (falla si no está instalado).
    Pdftotext,
}

/// Opciones de lectura.
#[derive(Debug, Clone, Copy, Default)]
pub struct Opciones {
    pub motor_pdf: MotorPdf,
}

impl Bloque {
    /// El mismo bloque con otro texto (por ejemplo, un párrafo reescrito), con sus citas
    /// buscadas de nuevo.
    #[must_use]
    pub fn con_texto(&self, texto: &str) -> Self {
        let texto = texto.trim().to_owned();
        Self {
            citas: segmentar::buscar_citas(&texto),
            texto,
            ..self.clone()
        }
    }
}

impl Documento {
    /// Palabras de todo el documento, contadas como lo hace Turnitin.
    pub fn palabras(&self) -> usize {
        self.bloques.iter().map(|b| contar_palabras(&b.texto)).sum()
    }

    /// Palabras de los bloques de una región.
    pub fn palabras_en(&self, region: Region) -> usize {
        self.bloques
            .iter()
            .filter(|b| b.region == region)
            .map(|b| contar_palabras(&b.texto))
            .sum()
    }

    /// Texto completo, con una línea en blanco entre bloques.
    pub fn texto(&self) -> String {
        let partes: Vec<&str> = self.bloques.iter().map(|b| b.texto.as_str()).collect();
        partes.join("\n\n")
    }

    /// Bloques que son títulos, con su nivel.
    pub fn titulos(&self) -> impl Iterator<Item = (u8, &Bloque)> {
        self.bloques.iter().filter_map(|b| match b.clase {
            Clase::Titulo { nivel } => Some((nivel, b)),
            _ => None,
        })
    }

    /// Primera página de la bibliografía, si se encontró.
    pub fn inicio_bibliografia(&self) -> Option<u32> {
        self.bloques
            .iter()
            .find(|b| b.region == Region::Bibliografia)
            .map(|b| b.pagina)
    }
}

/// Tramos entre comillas dobles de un texto, en bytes e incluyendo las comillas.
pub fn buscar_citas(texto: &str) -> Vec<Range<usize>> {
    segmentar::buscar_citas(texto)
}

/// Lee un DOCX, PDF o archivo de texto según su contenido y extensión.
pub fn leer(ruta: impl AsRef<Path>) -> Result<Documento> {
    leer_con(ruta, Opciones::default())
}

/// Como [`leer`], con opciones.
pub fn leer_con(ruta: impl AsRef<Path>, opciones: Opciones) -> Result<Documento> {
    let ruta = ruta.as_ref();
    let bytes = std::fs::read(ruta)?;
    let extension = ruta
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match detectar_formato(&bytes, &extension)? {
        Formato::Docx => leer_docx(&bytes),
        Formato::Pdf => pdf::leer(&bytes, Some(ruta), opciones.motor_pdf),
        Formato::Texto => {
            let texto = String::from_utf8(bytes).map_err(|_| Error::NoEsUtf8)?;
            Ok(leer_texto(&texto))
        }
    }
}

/// Lee un DOCX desde memoria.
pub fn leer_docx(bytes: &[u8]) -> Result<Documento> {
    let (crudos, avisos) = docx::leer(bytes)?;
    Ok(segmentar::estructurar(crudos, Formato::Docx, avisos))
}

/// Lee un PDF desde memoria.
pub fn leer_pdf(bytes: &[u8], motor: MotorPdf) -> Result<Documento> {
    pdf::leer(bytes, None, motor)
}

/// Lee texto plano: cada línea en blanco separa un párrafo.
pub fn leer_texto(texto: &str) -> Documento {
    let crudos = texto
        .split("\n\n")
        .flat_map(|p| p.split("\r\n\r\n"))
        .map(|p| segmentar::Crudo::nuevo(p.split_whitespace().collect::<Vec<_>>().join(" "), 1))
        .collect();
    segmentar::estructurar(crudos, Formato::Texto, Vec::new())
}

fn detectar_formato(bytes: &[u8], extension: &str) -> Result<Formato> {
    if bytes.starts_with(b"PK") {
        return Ok(Formato::Docx);
    }
    if bytes.starts_with(b"%PDF") || bytes.windows(4).take(1024).any(|w| w == b"%PDF") {
        return Ok(Formato::Pdf);
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(Error::DocAntiguo);
    }
    match extension {
        "docx" | "pdf" => Err(Error::Formato(format!(
            "el archivo tiene extensión .{extension} pero no lo parece"
        ))),
        "txt" | "md" | "" => Ok(Formato::Texto),
        otra => Err(Error::Formato(format!(
            "formato .{otra} no soportado (usa DOCX, PDF o TXT)"
        ))),
    }
}

/// Extensiones que se leen al recorrer una carpeta.
pub const EXTENSIONES: &[&str] = &["docx", "pdf", "txt"];

/// Archivos DOCX, PDF y TXT de una carpeta y sus subcarpetas, ordenados.
pub fn archivos(carpeta: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut pendientes = vec![carpeta.to_path_buf()];
    let mut encontrados = Vec::new();
    while let Some(dir) = pendientes.pop() {
        for entrada in std::fs::read_dir(&dir)? {
            let ruta = entrada?.path();
            if ruta.is_dir() {
                pendientes.push(ruta);
            } else if ruta
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONES.contains(&e.to_ascii_lowercase().as_str()))
            {
                encontrados.push(ruta);
            }
        }
    }
    encontrados.sort();
    Ok(encontrados)
}

/// Lee varios archivos en paralelo y devuelve los resultados en el mismo orden.
///
/// # Panics
///
/// Si un hilo de lectura entra en pánico (un error de programación, no de un archivo).
pub fn leer_varios(rutas: &[PathBuf], opciones: Opciones) -> Vec<Result<Documento>> {
    let hilos = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let tamano = rutas.len().div_ceil(hilos).max(1);
    std::thread::scope(|s| {
        let tareas: Vec<_> = rutas
            .chunks(tamano)
            .map(|grupo| {
                s.spawn(move || {
                    grupo
                        .iter()
                        .map(|r| leer_con(r, opciones))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        tareas
            .into_iter()
            .flat_map(|t| t.join().expect("un hilo de lectura falló"))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_formatos_por_contenido() {
        assert_eq!(
            detectar_formato(b"PK\x03\x04", "pdf").unwrap(),
            Formato::Docx
        );
        assert_eq!(detectar_formato(b"%PDF-1.7", "").unwrap(), Formato::Pdf);
        assert_eq!(detectar_formato(b"hola", "txt").unwrap(), Formato::Texto);
        assert!(matches!(
            detectar_formato(&[0xD0, 0xCF, 0x11, 0xE0], "doc"),
            Err(Error::DocAntiguo)
        ));
        assert!(detectar_formato(b"hola", "odt").is_err());
    }
}

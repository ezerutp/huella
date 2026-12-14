//! Línea de comandos de Huella.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;

/// `writeln!` sobre un `String`, que nunca falla.
macro_rules! w {
    ($($t:tt)*) => {{
        let _ = writeln!($($t)*);
    }};
}
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use huella_texto::{Clase, Documento, MotorPdf, Opciones, Region};

/// Verificador de similitud académica, libre y local.
#[derive(Debug, Parser)]
#[command(name = "huella", version, about)]
struct Cli {
    #[command(subcommand)]
    comando: Comando,
}

#[derive(Debug, Subcommand)]
enum Comando {
    /// Lee un documento y muestra lo que se detectó en él.
    Leer {
        /// Archivo DOCX, PDF o TXT.
        archivo: PathBuf,
        /// Qué mostrar.
        #[arg(long, value_enum, default_value_t = Salida::Resumen)]
        salida: Salida,
        /// Cómo extraer el texto de un PDF.
        #[arg(long, value_enum, default_value_t = Pdf::Auto)]
        pdf: Pdf,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Salida {
    /// Conteos, regiones y avisos.
    Resumen,
    /// Cada bloque con su página, clase y región.
    Bloques,
    /// El documento completo en JSON.
    Json,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Pdf {
    Auto,
    Interno,
    Pdftotext,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.comando {
        Comando::Leer {
            archivo,
            salida,
            pdf,
        } => {
            let motor_pdf = match pdf {
                Pdf::Auto => MotorPdf::Auto,
                Pdf::Interno => MotorPdf::Interno,
                Pdf::Pdftotext => MotorPdf::Pdftotext,
            };
            let doc = match huella_texto::leer_con(&archivo, Opciones { motor_pdf }) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("huella: {}: {e}", archivo.display());
                    return ExitCode::FAILURE;
                }
            };
            match salida {
                Salida::Resumen => escribir(&imprimir_resumen(&doc)),
                Salida::Bloques => escribir(&imprimir_bloques(&doc)),
                Salida::Json => match serde_json::to_string_pretty(&doc) {
                    Ok(json) => escribir(&format!("{json}\n")),
                    Err(e) => {
                        eprintln!("huella: {e}");
                        return ExitCode::FAILURE;
                    }
                },
            }
            ExitCode::SUCCESS
        }
    }
}

/// Escribe en la salida estándar sin fallar si se cerró (por ejemplo, con `| head`).
fn escribir(texto: &str) {
    let _ = std::io::stdout().lock().write_all(texto.as_bytes());
}

fn imprimir_resumen(doc: &Documento) -> String {
    let mut s = String::new();
    let contar = |f: &dyn Fn(&Clase) -> bool| doc.bloques.iter().filter(|b| f(&b.clase)).count();
    let citas: usize = doc.bloques.iter().map(|b| b.citas.len()).sum();
    let palabras_citas: usize = doc
        .bloques
        .iter()
        .flat_map(|b| b.citas.iter().map(|r| &b.texto[r.clone()]))
        .map(huella_texto::contar_palabras)
        .sum();

    w!(s, "Formato:            {:?}", doc.formato);
    w!(s, "Páginas:            {}", doc.paginas);
    w!(s, "Palabras:           {}", doc.palabras());
    w!(s, "Bloques:            {}", doc.bloques.len());
    w!(s, "  títulos           {}", doc.titulos().count());
    w!(
        s,
        "  elementos lista   {}",
        contar(&|c| *c == Clase::ElementoDeLista)
    );
    w!(
        s,
        "  celdas de tabla   {}",
        contar(&|c| *c == Clase::CeldaDeTabla)
    );
    w!(
        s,
        "  notas al pie      {}",
        contar(&|c| *c == Clase::NotaAlPie)
    );
    w!(s, "Citas:");
    w!(s, "  entre comillas    {citas} ({palabras_citas} palabras)");
    w!(
        s,
        "  en bloque         {}",
        contar(&|c| *c == Clase::CitaEnBloque)
    );
    w!(s, "Regiones:");
    w!(
        s,
        "  carátula          {} palabras",
        doc.palabras_en(Region::Caratula)
    );
    w!(
        s,
        "  cuerpo            {} palabras",
        doc.palabras_en(Region::Cuerpo)
    );
    match doc.inicio_bibliografia() {
        Some(p) => w!(
            s,
            "  bibliografía      {} palabras, desde la p. {p}",
            doc.palabras_en(Region::Bibliografia)
        ),
        None => w!(s, "  bibliografía      no se encontró"),
    }
    w!(
        s,
        "  anexos            {} palabras",
        doc.palabras_en(Region::Anexos)
    );
    if doc.avisos.is_empty() {
        w!(s, "Avisos:             ninguno");
    } else {
        w!(s, "Avisos:");
        for a in &doc.avisos {
            w!(s, "  - {}", a.mensaje());
            for e in &a.ejemplos {
                w!(s, "      {e}");
            }
        }
    }
    s
}

fn imprimir_bloques(doc: &Documento) -> String {
    let mut s = String::new();
    for b in &doc.bloques {
        let clase = match b.clase {
            Clase::Parrafo => "párrafo".to_owned(),
            Clase::Titulo { nivel } => format!("título {nivel}"),
            Clase::CitaEnBloque => "cita en bloque".to_owned(),
            Clase::ElementoDeLista => "lista".to_owned(),
            Clase::CeldaDeTabla => "tabla".to_owned(),
            Clase::NotaAlPie => "nota".to_owned(),
        };
        let region = match b.region {
            Region::Caratula => "carátula",
            Region::Cuerpo => "cuerpo",
            Region::Bibliografia => "bibliografía",
            Region::Anexos => "anexos",
        };
        let citas = if b.citas.is_empty() {
            String::new()
        } else {
            format!(" · {} cita(s)", b.citas.len())
        };
        w!(s, "[p. {} · {clase} · {region}{citas}]", b.pagina);
        w!(s, "{}\n", b.texto);
    }
    s
}

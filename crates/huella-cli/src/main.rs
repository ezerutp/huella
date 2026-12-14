//! Línea de comandos de Huella.

mod analizar;
mod leer;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use huella_motor::Exclusiones;
use huella_reporte::Proyecto;
use huella_texto::{MotorPdf, Opciones};

/// Verificador de similitud académica, libre y local.
#[derive(Debug, Parser)]
#[command(name = "huella", version, about)]
struct Cli {
    #[command(subcommand)]
    comando: Comando,
}

#[derive(Debug, Subcommand)]
enum Comando {
    /// Compara un documento contra los DOCX, PDF y TXT de una carpeta.
    #[command(alias = "comparar")]
    Analizar {
        /// Documento a revisar.
        documento: PathBuf,
        /// Carpeta con las fuentes (se buscan también en subcarpetas).
        #[arg(long)]
        contra: PathBuf,
        #[command(flatten)]
        exclusiones: ArgsExclusiones,
        #[command(flatten)]
        salidas: ArgsSalidas,
        /// Guarda el análisis en un archivo .huella para reabrirlo sin las fuentes.
        #[arg(long, value_name = "ARCHIVO")]
        guardar: Option<PathBuf>,
        /// Cómo extraer el texto de los PDF.
        #[arg(long, value_enum, default_value_t = Pdf::Auto)]
        motor_pdf: Pdf,
    },
    /// Abre un análisis guardado (.huella) y lo muestra o exporta.
    Abrir {
        /// Archivo .huella.
        archivo: PathBuf,
        /// Si se indica alguna exclusión, reemplaza a las guardadas.
        #[command(flatten)]
        exclusiones: ArgsExclusiones,
        #[command(flatten)]
        salidas: ArgsSalidas,
        /// Guarda el análisis con las nuevas exclusiones.
        #[arg(long, value_name = "ARCHIVO")]
        guardar: Option<PathBuf>,
    },
    /// Lee un documento y muestra lo que se detectó en él.
    Leer {
        /// Archivo DOCX, PDF o TXT.
        archivo: PathBuf,
        /// Qué mostrar.
        #[arg(long, value_enum, default_value_t = Salida::Resumen)]
        salida: Salida,
        /// Cómo extraer el texto de un PDF.
        #[arg(long, value_enum, default_value_t = Pdf::Auto)]
        motor_pdf: Pdf,
    },
}

#[derive(Debug, Args)]
struct ArgsExclusiones {
    /// No contar el texto entre comillas ni las citas en bloque.
    #[arg(long)]
    excluir_citas: bool,
    /// No contar la bibliografía.
    #[arg(long)]
    excluir_bibliografia: bool,
    /// No contar la carátula.
    #[arg(long)]
    excluir_caratula: bool,
    /// No contar coincidencias de menos palabras que estas.
    #[arg(long, value_name = "N")]
    min_palabras: Option<usize>,
    /// No contar fuentes que aportan menos de este porcentaje.
    #[arg(long, value_name = "P")]
    min_porcentaje: Option<f64>,
    /// Lo recomendado para revisar: citas, bibliografía y menos de 8 palabras.
    #[arg(long)]
    recomendadas: bool,
}

impl ArgsExclusiones {
    fn alguna(&self) -> bool {
        self.excluir_citas
            || self.excluir_bibliografia
            || self.excluir_caratula
            || self.min_palabras.is_some()
            || self.min_porcentaje.is_some()
            || self.recomendadas
    }

    fn exclusiones(&self) -> Exclusiones {
        let base = if self.recomendadas {
            Exclusiones::recomendadas()
        } else {
            Exclusiones::default()
        };
        Exclusiones {
            citas: base.citas || self.excluir_citas,
            bibliografia: base.bibliografia || self.excluir_bibliografia,
            caratula: base.caratula || self.excluir_caratula,
            min_palabras: self.min_palabras.unwrap_or(base.min_palabras),
            min_porcentaje_fuente: self.min_porcentaje.unwrap_or(base.min_porcentaje_fuente),
            fuentes: Vec::new(),
        }
    }
}

#[derive(Debug, Args)]
struct ArgsSalidas {
    /// Escribe el reporte HTML interactivo.
    #[arg(long, value_name = "ARCHIVO")]
    html: Option<PathBuf>,
    /// Escribe el reporte en PDF.
    #[arg(long, value_name = "ARCHIVO")]
    pdf: Option<PathBuf>,
    /// Muestra el resultado en JSON en vez del resumen.
    #[arg(long)]
    json: bool,
    /// Cuántas fuentes mostrar en el resumen.
    #[arg(long, default_value_t = 10)]
    mostrar: usize,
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

impl Pdf {
    fn opciones(self) -> Opciones {
        let motor_pdf = match self {
            Pdf::Auto => MotorPdf::Auto,
            Pdf::Interno => MotorPdf::Interno,
            Pdf::Pdftotext => MotorPdf::Pdftotext,
        };
        Opciones { motor_pdf }
    }
}

fn main() -> ExitCode {
    let resultado = match Cli::parse().comando {
        Comando::Analizar {
            documento,
            contra,
            exclusiones,
            salidas,
            guardar,
            motor_pdf,
        } => analizar::analizar(
            &documento,
            &contra,
            motor_pdf.opciones(),
            exclusiones.exclusiones(),
        )
        .and_then(|p| entregar(&p, &salidas, guardar.as_deref())),
        Comando::Abrir {
            archivo,
            exclusiones,
            salidas,
            guardar,
        } => huella_reporte::abrir(&archivo)
            .map_err(|e| format!("{}: {e}", archivo.display()))
            .and_then(|mut p| {
                if exclusiones.alguna() {
                    p.exclusiones = exclusiones.exclusiones();
                }
                entregar(&p, &salidas, guardar.as_deref())
            }),
        Comando::Leer {
            archivo,
            salida,
            motor_pdf,
        } => huella_texto::leer_con(&archivo, motor_pdf.opciones())
            .map_err(|e| format!("{}: {e}", archivo.display()))
            .and_then(|doc| {
                match salida {
                    Salida::Resumen => escribir(&leer::imprimir_resumen(&doc)),
                    Salida::Bloques => escribir(&leer::imprimir_bloques(&doc)),
                    Salida::Json => {
                        let json = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
                        escribir(&format!("{json}\n"));
                    }
                }
                Ok(())
            }),
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("huella: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Muestra el resultado y escribe los archivos pedidos.
fn entregar(
    proyecto: &Proyecto,
    salidas: &ArgsSalidas,
    guardar: Option<&Path>,
) -> Result<(), String> {
    let error = |ruta: &Path, e: &dyn std::fmt::Display| format!("{}: {e}", ruta.display());
    if let Some(ruta) = guardar {
        huella_reporte::guardar(proyecto, ruta).map_err(|e| error(ruta, &e))?;
        eprintln!("huella: análisis guardado en {}", ruta.display());
    }
    if let Some(ruta) = &salidas.html {
        std::fs::write(ruta, huella_reporte::html::generar(proyecto))
            .map_err(|e| error(ruta, &e))?;
        eprintln!("huella: reporte HTML en {}", ruta.display());
    }
    if let Some(ruta) = &salidas.pdf {
        std::fs::write(ruta, huella_reporte::pdf::generar(proyecto))
            .map_err(|e| error(ruta, &e))?;
        eprintln!("huella: reporte PDF en {}", ruta.display());
    }
    if salidas.json {
        escribir(&format!("{}\n", huella_reporte::resumen_json(proyecto)));
    } else {
        escribir(&huella_reporte::resumen(proyecto, salidas.mostrar));
    }
    Ok(())
}

/// Escribe en la salida estándar sin fallar si se cerró (por ejemplo, con `| head`).
fn escribir(texto: &str) {
    let _ = std::io::stdout().lock().write_all(texto.as_bytes());
}

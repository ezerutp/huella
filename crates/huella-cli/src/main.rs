//! Línea de comandos de Huella.

// Los comentarios de documentación son la ayuda de la CLI: van sin marcas de Markdown.
#![allow(clippy::doc_markdown)]

mod analizar;
mod asistente;
mod calibrar;
mod corpus;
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
    /// Compara un documento contra el corpus o los DOCX, PDF y TXT de una carpeta.
    #[command(alias = "comparar")]
    Analizar {
        /// Documento a revisar.
        documento: PathBuf,
        /// `corpus` (el corpus local), un archivo .sqlite de corpus o una carpeta con
        /// fuentes (se buscan también en subcarpetas).
        #[arg(long, default_value = "corpus")]
        contra: PathBuf,
        /// Fuentes candidatas del corpus que se comparan en detalle.
        #[arg(long, default_value_t = 300, value_name = "N")]
        max_fuentes: usize,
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
        #[command(flatten)]
        web: ArgsWeb,
        /// Busca también paráfrasis con un modelo de lenguaje por API (DeepSeek por defecto).
        /// Envía al proveedor los pasajes candidatos del documento y de las fuentes; la clave
        /// va en DEEPSEEK_API_KEY (u otro proveedor con HUELLA_IA_URL, HUELLA_IA_MODELO y
        /// HUELLA_IA_CLAVE).
        #[arg(long)]
        parafrasis: bool,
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
    /// Pide al asistente IA que explique un análisis guardado y oriente cada fragmento.
    ///
    /// Envía al modelo (DeepSeek por defecto) la tabla de secciones y los fragmentos que
    /// coinciden con el texto de su fuente, nunca el documento completo. La respuesta se guarda
    /// en el mismo .huella. Clave en DEEPSEEK_API_KEY (u otro proveedor con HUELLA_IA_URL,
    /// HUELLA_IA_MODELO y HUELLA_IA_CLAVE).
    Asistente {
        /// Archivo .huella (de `huella analizar --guardar`).
        archivo: PathBuf,
        /// Fragmentos que se consultan como mucho (los más largos).
        #[arg(long, default_value_t = 30, value_name = "N")]
        max_fragmentos: usize,
        /// Solo muestra lo que se enviaría, sin enviar nada.
        #[arg(long)]
        simular: bool,
        #[command(flatten)]
        salidas: ArgsSalidas,
    },
    /// Compara Huella con informes de Turnitin (archivos de herramientas/turnitin.py).
    Calibrar(ArgsCalibrar),
    /// Corpus local de tesis y artículos: cosecha, estado y pausa.
    Corpus {
        /// Archivo del corpus (por defecto, HUELLA_CORPUS o la carpeta de datos del usuario).
        #[arg(long, global = true, value_name = "ARCHIVO")]
        base: Option<PathBuf>,
        #[command(subcommand)]
        accion: AccionCorpus,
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

#[derive(Debug, Subcommand)]
enum AccionCorpus {
    /// Pide metadatos a los repositorios y descarga e indexa los PDF de educación. Se puede
    /// cortar con Ctrl+C y vuelve a empezar donde quedó.
    Cosechar {
        /// Repositorios a cosechar (ver `huella corpus repositorios`); por defecto, todos.
        #[arg(long = "repositorio", value_name = "CLAVE")]
        repositorios: Vec<String>,
        /// Registros nuevos como máximo por repositorio en esta corrida.
        #[arg(long, value_name = "N")]
        max_registros: Option<u64>,
        /// Registros a descargar como máximo en esta corrida.
        #[arg(long, value_name = "N")]
        max_descargas: Option<u64>,
        /// Solo metadatos, sin descargar.
        #[arg(long, conflicts_with = "solo_descargas")]
        solo_metadatos: bool,
        /// Solo descargar lo ya cosechado.
        #[arg(long)]
        solo_descargas: bool,
        /// Recorre los repositorios desde el principio para traer registros nuevos.
        #[arg(long)]
        actualizar: bool,
        /// Descargas simultáneas.
        #[arg(long, default_value_t = 6, value_name = "N")]
        simultaneas: usize,
        /// Segundos mínimos entre peticiones a un mismo sitio.
        #[arg(long, default_value_t = 1.0, value_name = "SEGUNDOS")]
        espera: f64,
        /// Cómo extraer el texto de los PDF.
        #[arg(long, value_enum, default_value_t = Pdf::Auto)]
        motor_pdf: Pdf,
    },
    /// Documentos indexados, registros por estado y avance por repositorio.
    Estado,
    /// Pone en pausa la cosecha en curso.
    Pausar,
    /// Reanuda una cosecha en pausa.
    Reanudar,
    /// Agrega al corpus los DOCX, PDF y TXT de una carpeta.
    Agregar {
        carpeta: PathBuf,
        #[arg(long, value_enum, default_value_t = Pdf::Auto)]
        motor_pdf: Pdf,
    },
    /// Repositorios conocidos.
    Repositorios,
    /// Deja el índice en un solo bloque ordenado (se hace solo al terminar una cosecha).
    Optimizar,
}

#[derive(Debug, Args)]
struct ArgsCalibrar {
    /// Archivos de referencia (JSON). El documento se busca junto a cada uno.
    #[arg(required = true)]
    referencias: Vec<PathBuf>,
    /// `corpus`, un archivo .sqlite de corpus o una carpeta con fuentes.
    #[arg(long, default_value = "corpus")]
    contra: PathBuf,
    /// Fuentes candidatas del corpus que se comparan en detalle.
    #[arg(long, default_value_t = 300, value_name = "N")]
    max_fuentes: usize,
    /// Palabras por shingle.
    #[arg(long)]
    k: Option<usize>,
    /// Ventana del winnowing.
    #[arg(long)]
    w: Option<usize>,
    /// Palabras distintas toleradas dentro de una coincidencia.
    #[arg(long)]
    hueco: Option<usize>,
    /// No contar coincidencias de menos palabras que estas.
    #[arg(long, default_value_t = 0, value_name = "N")]
    min_palabras: usize,
    /// Frases que están en más fuentes que estas no inician una coincidencia (0 = sin límite).
    #[arg(long)]
    comun: Option<usize>,
    /// Prueba una grilla de valores de k, w y frases comunes y los ordena por F1.
    #[arg(long)]
    barrido: bool,
    /// Resultado en JSON.
    #[arg(long)]
    json: bool,
    /// Guarda la diferencia media para que `analizar` estime el índice de Turnitin.
    #[arg(long, conflicts_with = "barrido")]
    guardar: bool,
    #[arg(long, value_enum, default_value_t = Pdf::Auto)]
    motor_pdf: Pdf,
}

/// Búsqueda web de las frases que el corpus no explica.
#[derive(Debug, clap::Args)]
struct ArgsWeb {
    /// Busca también en la web (necesita una instancia de SearXNG; ver herramientas/searxng).
    #[arg(long)]
    web: bool,
    /// Dirección de SearXNG (por defecto, HUELLA_SEARXNG o http://localhost:8888).
    #[arg(long, value_name = "URL")]
    searxng: Option<String>,
    /// Frases que se buscan como mucho.
    #[arg(long, default_value_t = 40, value_name = "N")]
    max_frases: usize,
    /// Páginas que se descargan como mucho.
    #[arg(long, default_value_t = 20, value_name = "N")]
    max_paginas: usize,
}

impl ArgsWeb {
    fn opciones(&self, motor_pdf: huella_texto::MotorPdf) -> Option<huella_web::Opciones> {
        self.web.then(|| {
            let mut o = huella_web::Opciones {
                max_frases: self.max_frases,
                max_paginas: self.max_paginas,
                motor_pdf,
                ..huella_web::Opciones::default()
            };
            if let Some(u) = &self.searxng {
                o.searxng.clone_from(u);
            }
            o
        })
    }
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
            max_fuentes,
            web,
            parafrasis,
        } => analizar::analizar(
            &documento,
            &analizar::destino(&contra),
            motor_pdf.opciones(),
            exclusiones.exclusiones(),
            max_fuentes,
            web.opciones(motor_pdf.opciones().motor_pdf),
            parafrasis,
        )
        .and_then(|p| entregar(&p, &salidas, guardar.as_deref())),
        Comando::Asistente {
            archivo,
            max_fragmentos,
            simular,
            salidas,
        } => asistente::ejecutar(&archivo, max_fragmentos, simular).and_then(|p| match p {
            Some(p) if salidas.html.is_some() || salidas.pdf.is_some() => {
                entregar(&p, &salidas, None)
            }
            _ => Ok(()),
        }),
        Comando::Calibrar(args) => calibrar_accion(&args),
        Comando::Corpus { base, accion } => {
            let base = base.unwrap_or_else(huella_corpus::ruta_por_defecto);
            corpus_accion(&base, accion)
        }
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

fn corpus_accion(base: &Path, accion: AccionCorpus) -> Result<(), String> {
    match accion {
        AccionCorpus::Cosechar {
            repositorios,
            max_registros,
            max_descargas,
            solo_metadatos,
            solo_descargas,
            actualizar,
            simultaneas,
            espera,
            motor_pdf,
        } => {
            let conocidas: Vec<&str> = huella_corpus::catalogo().iter().map(|r| r.clave).collect();
            if let Some(r) = repositorios
                .iter()
                .find(|r| !conocidas.contains(&r.as_str()))
            {
                return Err(format!(
                    "repositorio desconocido: {r} (conocidos: {})",
                    conocidas.join(", ")
                ));
            }
            let clave = |v: &str| std::env::var(v).ok().filter(|k| !k.is_empty());
            corpus::cosechar(
                base,
                huella_corpus::OpcionesCosecha {
                    repositorios,
                    max_registros,
                    max_descargas,
                    metadatos: !solo_descargas,
                    descargas: !solo_metadatos,
                    actualizar,
                    concurrencia: simultaneas,
                    espera: std::time::Duration::from_secs_f64(espera.clamp(0.1, 60.0)),
                    motor_pdf: motor_pdf.opciones().motor_pdf,
                    openalex_api_key: clave("OPENALEX_API_KEY"),
                    core_api_key: clave("CORE_API_KEY"),
                },
            )
        }
        AccionCorpus::Estado => {
            escribir(&corpus::estado(base)?);
            Ok(())
        }
        AccionCorpus::Pausar => corpus::pausar(base, true),
        AccionCorpus::Reanudar => corpus::pausar(base, false),
        AccionCorpus::Agregar { carpeta, motor_pdf } => {
            corpus::agregar(base, &carpeta, motor_pdf.opciones())
        }
        AccionCorpus::Repositorios => {
            escribir(&corpus::repositorios());
            Ok(())
        }
        AccionCorpus::Optimizar => corpus::optimizar_base(base),
    }
}

fn calibrar_accion(args: &ArgsCalibrar) -> Result<(), String> {
    let base = huella_motor::Configuracion::default();
    let ajustes = if args.barrido {
        calibrar::barrido()
    } else {
        vec![calibrar::Ajuste {
            configuracion: huella_motor::Configuracion {
                k: args.k.unwrap_or(base.k),
                w: args.w.unwrap_or(base.w),
                hueco: args.hueco.unwrap_or(base.hueco),
                comun: args.comun.unwrap_or(base.comun),
            },
            min_palabras: args.min_palabras,
        }]
    };
    let filas = calibrar::ejecutar(
        &args.referencias,
        &analizar::destino(&args.contra),
        args.motor_pdf.opciones(),
        args.max_fuentes,
        &ajustes,
    )?;
    if args.json {
        escribir(&calibrar::json(&filas));
    } else if args.barrido {
        escribir(&calibrar::tabla(&filas));
    } else if let Some(f) = filas.first() {
        escribir(&calibrar::detalle(f));
    }
    if args.guardar
        && let Some(f) = filas.first()
    {
        let ruta = calibrar::guardar_estimacion(f)?;
        eprintln!("huella: diferencia guardada en {}", ruta.display());
    }
    Ok(())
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
        if let Some(linea) = calibrar::linea_estimacion(proyecto.resultado().porcentaje()) {
            escribir(&linea);
        }
    }
    Ok(())
}

/// Escribe en la salida estándar sin fallar si se cerró (por ejemplo, con `| head`).
fn escribir(texto: &str) {
    let _ = std::io::stdout().lock().write_all(texto.as_bytes());
}

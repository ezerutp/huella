//! `huella analizar` y `huella abrir`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};
use huella_reporte::Proyecto;
use huella_texto::{Documento, Opciones};

const EXTENSIONES: &[&str] = &["docx", "pdf", "txt"];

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
pub fn leer_varios(
    rutas: &[PathBuf],
    opciones: Opciones,
) -> Vec<Result<Documento, huella_texto::Error>> {
    let hilos = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let tamano = rutas.len().div_ceil(hilos).max(1);
    std::thread::scope(|s| {
        let tareas: Vec<_> = rutas
            .chunks(tamano)
            .map(|grupo| {
                s.spawn(move || {
                    grupo
                        .iter()
                        .map(|r| huella_texto::leer_con(r, opciones))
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

fn nombre(ruta: &Path) -> String {
    ruta.file_name().map_or_else(
        || ruta.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn mismo_archivo(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Contra qué se compara.
pub enum Destino {
    Carpeta(PathBuf),
    Corpus(PathBuf),
}

/// `corpus` es el corpus local; un archivo `.sqlite` o `.db`, otro corpus; lo demás, una
/// carpeta.
pub fn destino(contra: &Path) -> Destino {
    let es_base = contra
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "sqlite" | "db"));
    if contra.as_os_str() == "corpus" && !contra.is_dir() {
        Destino::Corpus(huella_corpus::ruta_por_defecto())
    } else if es_base {
        Destino::Corpus(contra.to_path_buf())
    } else {
        Destino::Carpeta(contra.to_path_buf())
    }
}

/// Analiza un documento contra un corpus o las fuentes de una carpeta.
pub fn analizar(
    documento: &Path,
    contra: &Destino,
    opciones: Opciones,
    exclusiones: Exclusiones,
    max_fuentes: usize,
) -> Result<Proyecto, String> {
    match contra {
        Destino::Carpeta(carpeta) => analizar_carpeta(documento, carpeta, opciones, exclusiones),
        Destino::Corpus(base) => {
            analizar_corpus(documento, base, opciones, exclusiones, max_fuentes)
        }
    }
}

fn analizar_corpus(
    documento: &Path,
    base: &Path,
    opciones: Opciones,
    exclusiones: Exclusiones,
    max_fuentes: usize,
) -> Result<Proyecto, String> {
    if !base.exists() {
        return Err(format!(
            "no hay corpus en {} (créalo con `huella corpus cosechar` o `huella corpus agregar`, \
             o usa --contra <carpeta>)",
            base.display()
        ));
    }
    let inicio = Instant::now();
    let doc = huella_texto::leer_con(documento, opciones)
        .map_err(|e| format!("{}: {e}", documento.display()))?;
    let almacen =
        huella_corpus::Almacen::abrir(base).map_err(|e| format!("{}: {e}", base.display()))?;
    let total = almacen.documentos().map_err(|e| e.to_string())?;
    let corpus = almacen
        .corpus_para(&doc, max_fuentes)
        .map_err(|e| format!("{}: {e}", base.display()))?;
    let busqueda = inicio.elapsed();
    let analisis = corpus.analizar(&doc);
    eprintln!(
        "huella: {total} documentos en el corpus, {} candidatos en {:.2} s; análisis en {:.3} s",
        corpus.len(),
        busqueda.as_secs_f64(),
        inicio.elapsed().saturating_sub(busqueda).as_secs_f64()
    );
    Ok(Proyecto::nuevo(
        &nombre(documento),
        doc,
        &corpus,
        analisis,
        exclusiones,
    ))
}

fn analizar_carpeta(
    documento: &Path,
    carpeta: &Path,
    opciones: Opciones,
    exclusiones: Exclusiones,
) -> Result<Proyecto, String> {
    let inicio = Instant::now();
    let doc = huella_texto::leer_con(documento, opciones)
        .map_err(|e| format!("{}: {e}", documento.display()))?;
    let rutas: Vec<PathBuf> = archivos(carpeta)
        .map_err(|e| format!("{}: {e}", carpeta.display()))?
        .into_iter()
        .filter(|r| !mismo_archivo(r, documento))
        .collect();
    if rutas.is_empty() {
        return Err(format!(
            "{}: no hay archivos DOCX, PDF ni TXT para comparar",
            carpeta.display()
        ));
    }

    let mut corpus = Corpus::new(Configuracion::default());
    for (ruta, leido) in rutas.iter().zip(leer_varios(&rutas, opciones)) {
        match leido {
            Ok(fuente) => {
                corpus.agregar(
                    MetaFuente::new(nombre(ruta), ruta.display().to_string()),
                    &fuente,
                );
            }
            Err(e) => eprintln!("huella: se omite {}: {e}", ruta.display()),
        }
    }
    let lectura = inicio.elapsed();
    let analisis = corpus.analizar(&doc);
    eprintln!(
        "huella: {} fuentes leídas en {:.2} s; análisis en {:.3} s",
        corpus.len(),
        lectura.as_secs_f64(),
        inicio.elapsed().saturating_sub(lectura).as_secs_f64()
    );
    Ok(Proyecto::nuevo(
        &nombre(documento),
        doc,
        &corpus,
        analisis,
        exclusiones,
    ))
}

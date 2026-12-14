//! `huella comparar`: un documento contra una carpeta de fuentes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};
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

/// Lee varios archivos en paralelo. Devuelve los resultados en el mismo orden.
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

pub struct Parametros<'a> {
    pub documento: &'a Path,
    pub carpeta: &'a Path,
    pub opciones: Opciones,
    pub exclusiones: Exclusiones,
    pub mostrar: usize,
}

pub fn comparar(p: &Parametros) -> Result<String, String> {
    let inicio = Instant::now();
    let documento = huella_texto::leer_con(p.documento, p.opciones)
        .map_err(|e| format!("{}: {e}", p.documento.display()))?;
    let rutas = archivos(p.carpeta).map_err(|e| format!("{}: {e}", p.carpeta.display()))?;
    let rutas: Vec<PathBuf> = rutas
        .into_iter()
        .filter(|r| !mismo_archivo(r, p.documento))
        .collect();
    let leidos = leer_varios(&rutas, p.opciones);
    let lectura = inicio.elapsed();

    let mut salida = String::new();
    let mut corpus = Corpus::new(Configuracion::default());
    for (ruta, leido) in rutas.iter().zip(leidos) {
        match leido {
            Ok(doc) => {
                let titulo = ruta
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                corpus.agregar(MetaFuente::new(titulo, ruta.display().to_string()), &doc);
            }
            Err(e) => {
                let _ = writeln!(salida, "Aviso: se omite {}: {e}", ruta.display());
            }
        }
    }
    let indexado = inicio.elapsed();
    let analisis = corpus.analizar(&documento);
    let resultado = analisis.calcular(&p.exclusiones);
    let total = inicio.elapsed();

    let _ = writeln!(salida, "Documento:   {}", p.documento.display());
    let _ = writeln!(
        salida,
        "Fuentes:     {} archivos ({} huellas)",
        corpus.len(),
        corpus.huellas()
    );
    let _ = writeln!(
        salida,
        "Similitud:   {:.0} % ({} de {} palabras)",
        resultado.porcentaje(),
        resultado.palabras_coincidentes,
        resultado.palabras_totales
    );
    if resultado.fuentes.is_empty() {
        let _ = writeln!(salida, "\nNo hay coincidencias.");
    } else {
        let _ = writeln!(salida, "\nFuentes principales:");
    }
    for (n, f) in resultado.fuentes.iter().take(p.mostrar).enumerate() {
        let titulo = corpus
            .fuente(f.fuente)
            .map_or("", |x| x.meta.titulo.as_str());
        let _ = writeln!(
            salida,
            "  {:>2}. {:>5.1} %  {:>6} palabras  {titulo}",
            n + 1,
            f.porcentaje,
            f.palabras
        );
    }
    if resultado.fuentes.len() > p.mostrar {
        let _ = writeln!(salida, "  … y {} más", resultado.fuentes.len() - p.mostrar);
    }
    let _ = writeln!(
        salida,
        "\nTiempo:      {:.2} s (lectura {:.2} s, índice {:.2} s, análisis {:.3} s)",
        total.as_secs_f64(),
        lectura.as_secs_f64(),
        indexado.saturating_sub(lectura).as_secs_f64(),
        total.saturating_sub(indexado).as_secs_f64()
    );
    Ok(salida)
}

fn mismo_archivo(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

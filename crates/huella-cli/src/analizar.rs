//! `huella analizar` y `huella abrir`.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::Instant;

use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};
use huella_reporte::Proyecto;
use huella_texto::Opciones;

pub use huella_texto::{archivos, leer_varios};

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
    web: Option<huella_web::Opciones>,
    parafrasis: bool,
) -> Result<Proyecto, String> {
    match contra {
        Destino::Carpeta(_) if web.is_some() => Err(
            "--web necesita el corpus (guarda ahí las búsquedas y las páginas); quita --contra"
                .into(),
        ),
        Destino::Carpeta(carpeta) => {
            analizar_carpeta(documento, carpeta, opciones, exclusiones, parafrasis)
        }
        Destino::Corpus(base) => analizar_corpus(
            documento,
            base,
            opciones,
            exclusiones,
            max_fuentes,
            web,
            parafrasis,
        ),
    }
}

fn analizar_corpus(
    documento: &Path,
    base: &Path,
    opciones: Opciones,
    exclusiones: Exclusiones,
    max_fuentes: usize,
    web: Option<huella_web::Opciones>,
    parafrasis: bool,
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
    let mut corpus = almacen
        .corpus_para(&doc, max_fuentes)
        .map_err(|e| format!("{}: {e}", base.display()))?;
    let busqueda = inicio.elapsed();
    let mut analisis = corpus.analizar(&doc);
    eprintln!(
        "huella: {total} documentos en el corpus, {} candidatos en {:.2} s; análisis en {:.3} s",
        corpus.len(),
        busqueda.as_secs_f64(),
        inicio.elapsed().saturating_sub(busqueda).as_secs_f64()
    );
    if let Some(web) = web {
        let informe = buscar_en_web(&almacen, &doc, &analisis, &web)?;
        let nuevas = huella_web::ampliar(&mut corpus, informe.fuentes);
        if nuevas > 0 {
            analisis = corpus.analizar(&doc);
        }
    }
    let encontradas = if parafrasis {
        let pendientes = almacen.parrafos_pendientes().map_err(|e| e.to_string())?;
        if pendientes > 0 {
            eprintln!(
                "huella: paráfrasis: indexando los párrafos de {pendientes} documentos (solo esta vez)…"
            );
            almacen
                .indexar_parrafos(&|_, _| {})
                .map_err(|e| format!("{}: {e}", base.display()))?;
        }
        buscar_parafrasis(
            &doc,
            &analisis,
            &mut huella_ia::parafrasis::EnAlmacen::new(&almacen),
        )?
    } else {
        Vec::new()
    };
    let mut proyecto = Proyecto::nuevo(&nombre(documento), doc, &corpus, analisis, exclusiones);
    proyecto.parafrasis = encontradas;
    Ok(proyecto)
}

/// Pregunta al modelo de lenguaje por los pasajes que pueden ser paráfrasis.
fn buscar_parafrasis(
    doc: &huella_texto::Documento,
    analisis: &huella_motor::Analisis,
    fuentes: &mut dyn huella_ia::parafrasis::Fuentes,
) -> Result<Vec<huella_motor::Parafrasis>, String> {
    let cliente = huella_ia::Cliente::desde_entorno().map_err(|e| format!("paráfrasis: {e}"))?;
    let opciones = huella_ia::parafrasis::Opciones::default();
    let pares = huella_ia::parafrasis::preparar(doc, analisis, fuentes, &opciones);
    let palabras: usize = pares.iter().map(huella_ia::parafrasis::Par::palabras).sum();
    eprintln!(
        "huella: paráfrasis: {} pares de pasajes ({palabras} palabras) a {} en {}",
        pares.len(),
        cliente.modelo(),
        cliente.url()
    );
    if pares.is_empty() {
        return Ok(Vec::new());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let terminal = std::io::stderr().is_terminal();
    let aviso = |a: huella_ia::parafrasis::Avance| {
        if terminal {
            eprint!("\rhuella: paráfrasis: consulta {}/{}   ", a.hechas, a.total);
            if a.hechas == a.total {
                eprintln!();
            }
        }
    };
    let informe = runtime
        .block_on(huella_ia::parafrasis::consultar(
            &cliente, &pares, &opciones, &aviso,
        ))
        .map_err(|e| format!("paráfrasis: {e}"))?;
    eprintln!(
        "huella: paráfrasis: {} posibles en {} consultas ({} tokens de entrada, {} de salida)",
        informe.parafrasis.len(),
        informe.consultas,
        informe.uso.entrada,
        informe.uso.salida
    );
    if let Some(e) = &informe.error {
        eprintln!("huella: paráfrasis: último error: {e}");
    }
    for p in &informe.parafrasis {
        let texto = &doc.bloques[p.bloque as usize].texto[p.rango.clone()];
        let corto: String = texto.chars().take(90).collect();
        eprintln!(
            "huella: paráfrasis:   {:.0} % · p. {} · «{corto}…» ← {} · {}",
            p.confianza * 100.0,
            doc.bloques[p.bloque as usize].pagina,
            p.fuente.titulo,
            p.motivo
        );
    }
    Ok(informe.parafrasis)
}

/// Busca en la web y muestra el progreso en la terminal.
fn buscar_en_web(
    almacen: &huella_corpus::Almacen,
    doc: &huella_texto::Documento,
    analisis: &huella_motor::Analisis,
    opciones: &huella_web::Opciones,
) -> Result<huella_web::Informe, String> {
    use huella_web::Evento;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let aviso = |e: Evento| match e {
        Evento::Frases(n) => eprintln!(
            "huella: web: {n} frases para buscar en {}",
            opciones.searxng
        ),
        Evento::Busqueda {
            hechas,
            total,
            resultados,
            guardada,
        } => {
            let guardada = if guardada { " (guardada)" } else { "" };
            if std::io::stderr().is_terminal() {
                eprint!(
                    "\rhuella: web: búsqueda {hechas}/{total}: {resultados} resultados{guardada}   "
                );
                if hechas == total {
                    eprintln!();
                }
            } else {
                eprintln!(
                    "huella: web: búsqueda {hechas}/{total}: {resultados} resultados{guardada}"
                );
            }
        }
        Evento::Paginas(n) => eprintln!("huella: web: {n} páginas candidatas"),
        Evento::Pagina { url, resultado } => match resultado {
            Ok(titulo) => eprintln!("huella: web:   ✓ {url} · {titulo}"),
            Err(e) => eprintln!("huella: web:   ✗ {url} · {e}"),
        },
    };
    let informe = runtime
        .block_on(huella_web::buscar(almacen, doc, analisis, opciones, &aviso))
        .map_err(|e| format!("búsqueda web: {e}"))?;
    let utiles = informe.fuentes.len();
    eprintln!(
        "huella: web: {} búsquedas nuevas, {} guardadas, {} fallidas; {utiles} páginas útiles de {}",
        informe.busquedas,
        informe.guardadas,
        informe.fallidas,
        informe.paginas.len()
    );
    if let Some(e) = &informe.error {
        eprintln!("huella: web: último error: {e}");
    }
    Ok(informe)
}

fn analizar_carpeta(
    documento: &Path,
    carpeta: &Path,
    opciones: Opciones,
    exclusiones: Exclusiones,
    parafrasis: bool,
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
    let encontradas = if parafrasis {
        buscar_parafrasis(
            &doc,
            &analisis,
            &mut huella_ia::parafrasis::EnMemoria::new(&corpus),
        )?
    } else {
        Vec::new()
    };
    let mut proyecto = Proyecto::nuevo(&nombre(documento), doc, &corpus, analisis, exclusiones);
    proyecto.parafrasis = encontradas;
    Ok(proyecto)
}

//! `huella corpus …`: cosecha, estado, pausa y archivos propios.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use huella_corpus::{Almacen, Estado, Evento, MetaDocumento, OpcionesCosecha};
use huella_motor::TipoFuente;
use huella_texto::Opciones;

use crate::analizar::{archivos, leer_varios};

pub fn abrir(base: &Path) -> Result<Almacen, String> {
    Almacen::abrir(base).map_err(|e| format!("{}: {e}", base.display()))
}

/// Cosecha hasta terminar, llegar a los límites o recibir Ctrl+C.
pub fn cosechar(base: &Path, opciones: OpcionesCosecha) -> Result<(), String> {
    let almacen = Arc::new(abrir(base)?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let parar = Arc::new(AtomicBool::new(false));
    let progreso = Arc::new(Mutex::new(Progreso::default()));

    eprintln!(
        "huella: cosechando en {} (Ctrl+C para cortar; se reanuda donde quedó)",
        base.display()
    );
    runtime.block_on(async {
        let p = Arc::clone(&parar);
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                eprintln!("\nhuella: cortando… termina lo que está en curso (Ctrl+C otra vez para salir ya)");
                p.store(true, Ordering::SeqCst);
                if tokio::signal::ctrl_c().await.is_ok() {
                    std::process::exit(130);
                }
            }
        });
        let pr = Arc::clone(&progreso);
        let reloj = tokio::spawn(async move {
            let mut intervalo = tokio::time::interval(Duration::from_secs(15));
            intervalo.tick().await;
            loop {
                intervalo.tick().await;
                eprintln!("huella: {}", pr.lock().map(|p| p.linea()).unwrap_or_default());
            }
        });
        let pr = Arc::clone(&progreso);
        let r = huella_corpus::cosechar(Arc::clone(&almacen), opciones, Arc::clone(&parar), move |e| {
            if let Ok(mut p) = pr.lock() {
                p.evento(&e);
            }
        })
        .await;
        reloj.abort();
        r
    })
    .map_err(|e| e.to_string())?;
    eprintln!(
        "huella: {}",
        progreso.lock().map(|p| p.linea()).unwrap_or_default()
    );
    if !parar.load(Ordering::SeqCst) && almacen.segmentos().map_err(|e| e.to_string())? > 4 {
        optimizar(&almacen)?;
    }
    Ok(())
}

/// Deja el índice en un segmento, avisando antes porque puede tardar unos minutos.
fn optimizar(almacen: &Almacen) -> Result<(), String> {
    eprintln!("huella: ordenando el índice para búsquedas rápidas (puede tardar unos minutos)…");
    let inicio = Instant::now();
    almacen.optimizar().map_err(|e| e.to_string())?;
    eprintln!(
        "huella: índice ordenado en {:.0} s",
        inicio.elapsed().as_secs_f64()
    );
    Ok(())
}

pub fn optimizar_base(base: &Path) -> Result<(), String> {
    optimizar(&abrir(base)?)
}

struct Progreso {
    inicio: Instant,
    nuevos: u64,
    por_estado: HashMap<Estado, u64>,
    pausado: bool,
}

impl Default for Progreso {
    fn default() -> Self {
        Self {
            inicio: Instant::now(),
            nuevos: 0,
            por_estado: HashMap::new(),
            pausado: false,
        }
    }
}

impl Progreso {
    fn evento(&mut self, e: &Evento) {
        match e {
            Evento::Pagina { nuevos, .. } => self.nuevos += *nuevos as u64,
            Evento::FinRepositorio {
                repositorio,
                completo,
                error,
            } => {
                let texto = match (completo, error) {
                    (true, _) => "metadatos completos".to_owned(),
                    (false, None) => "metadatos en pausa hasta la próxima corrida".to_owned(),
                    (false, Some(e)) => format!("se detuvo ({e}); sigue en la próxima corrida"),
                };
                eprintln!("huella: {repositorio}: {texto}");
            }
            Evento::Registro { estado, .. } => *self.por_estado.entry(*estado).or_default() += 1,
            Evento::Pausa(pausado) if *pausado != self.pausado => {
                self.pausado = *pausado;
                if *pausado {
                    eprintln!("huella: en pausa (huella corpus reanudar)");
                } else {
                    eprintln!("huella: reanudado");
                }
            }
            Evento::Pausa(_) => {}
        }
    }

    fn linea(&self) -> String {
        let mut partes = vec![format!("{} registros nuevos", self.nuevos)];
        for estado in Estado::TODOS {
            if let Some(n) = self.por_estado.get(&estado) {
                partes.push(format!("{n} {}", estado.nombre()));
            }
        }
        let minutos = self.inicio.elapsed().as_secs() / 60;
        format!("{} · {minutos} min", partes.join(" · "))
    }
}

pub fn estado(base: &Path) -> Result<String, String> {
    let r = abrir(base)?.resumen().map_err(|e| e.to_string())?;
    let mut s = String::new();
    let mut l = |t: String| {
        s.push_str(&t);
        s.push('\n');
    };
    l(format!("Corpus:      {}", base.display()));
    l(format!(
        "Documentos:  {} ({} palabras, {} huellas)",
        r.documentos,
        miles(r.palabras),
        miles(r.huellas)
    ));
    #[allow(clippy::cast_precision_loss)]
    l(format!("Tamaño:      {:.1} GB", r.bytes as f64 / 1e9));
    if r.pausado {
        l("Cosecha:     en pausa".to_owned());
    }
    if !r.por_estado.is_empty() {
        l("\nRegistros:".to_owned());
        for (estado, n) in &r.por_estado {
            l(format!("  {n:>8}  {}", estado.nombre()));
        }
    }
    if !r.repositorios.is_empty() {
        l("\nRepositorios:                registros  indexados  metadatos".to_owned());
        for repo in &r.repositorios {
            l(format!(
                "  {:<26} {:>9}  {:>9}  {}",
                repo.clave,
                repo.registros,
                repo.indexados,
                if repo.terminado {
                    "completos"
                } else {
                    "en curso"
                }
            ));
        }
    }
    Ok(s)
}

/// 12345678 → "12 345 678".
fn miles(n: u64) -> String {
    let digitos = n.to_string();
    let mut s = String::new();
    for (i, c) in digitos.chars().enumerate() {
        if i > 0 && (digitos.len() - i).is_multiple_of(3) {
            s.push(' ');
        }
        s.push(c);
    }
    s
}

pub fn pausar(base: &Path, pausado: bool) -> Result<(), String> {
    abrir(base)?.pausar(pausado).map_err(|e| e.to_string())?;
    eprintln!(
        "huella: {}",
        if pausado {
            "la cosecha en curso queda en pausa"
        } else {
            "cosecha reanudada"
        }
    );
    Ok(())
}

pub fn repositorios() -> String {
    let mut s = String::new();
    for r in huella_corpus::catalogo() {
        let como = match r.origen {
            huella_corpus::Origen::Oai { .. } => "OAI-PMH",
            huella_corpus::Origen::VuFind { .. } => "API VuFind",
            huella_corpus::Origen::OpenAlex { .. } => "API OpenAlex (OPENALEX_API_KEY opcional)",
            huella_corpus::Origen::Core { .. } => "API CORE (requiere CORE_API_KEY)",
        };
        let _ = writeln!(s, "  {:<14} {:<48} {como}", r.clave, r.nombre);
    }
    s
}

/// Agrega los DOCX, PDF y TXT de una carpeta al corpus.
pub fn agregar(base: &Path, carpeta: &Path, opciones: Opciones) -> Result<(), String> {
    let almacen = abrir(base)?;
    let rutas: Vec<PathBuf> =
        archivos(carpeta).map_err(|e| format!("{}: {e}", carpeta.display()))?;
    let (mut nuevos, mut repetidos) = (0, 0);
    for grupo in rutas.chunks(64) {
        for (ruta, leido) in grupo.iter().zip(leer_varios(grupo, opciones)) {
            let doc = match leido {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("huella: se omite {}: {e}", ruta.display());
                    continue;
                }
            };
            let meta = MetaDocumento {
                titulo: ruta
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                autores: String::new(),
                anio: None,
                origen: ruta.display().to_string(),
                tipo: TipoFuente::Local,
            };
            match almacen.agregar_documento(&meta, &doc.texto()) {
                Ok(huella_corpus::Agregado::Nuevo(_)) => nuevos += 1,
                Ok(huella_corpus::Agregado::Duplicado(_)) => repetidos += 1,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
    almacen.consolidar().map_err(|e| e.to_string())?;
    eprintln!("huella: {nuevos} documentos agregados, {repetidos} ya estaban");
    Ok(())
}

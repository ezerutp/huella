//! Trabajo pesado fuera del hilo de la interfaz: leer, analizar, cosechar y resumir el
//! corpus. Cada trabajo corre en su hilo y avisa por un canal; la ventana nunca se bloquea.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use huella_corpus::{Almacen, Evento, MetaDocumento, OpcionesCosecha, Resumen};
use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente, TipoFuente};
use huella_reporte::Proyecto;
use huella_texto::{Documento, Opciones};

/// Un trabajo en curso que entrega mensajes de tipo `M`.
pub struct Trabajo<M> {
    rx: Receiver<M>,
}

impl<M: Send + 'static> Trabajo<M> {
    fn lanzar(ctx: &egui::Context, f: impl FnOnce(&Aviso<M>) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let aviso = Aviso {
            tx,
            ctx: ctx.clone(),
        };
        std::thread::spawn(move || f(&aviso));
        Self { rx }
    }

    /// Mensajes que llegaron desde el último llamado; `None` si el trabajo terminó.
    pub fn recibir(&self) -> Option<Vec<M>> {
        let mut v = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(m) => v.push(m),
                Err(TryRecvError::Empty) => return Some(v),
                Err(TryRecvError::Disconnected) => {
                    return if v.is_empty() { None } else { Some(v) };
                }
            }
        }
    }
}

/// Lado del hilo: envía y despierta la ventana.
pub struct Aviso<M> {
    tx: Sender<M>,
    ctx: egui::Context,
}

impl<M> Aviso<M> {
    pub fn enviar(&self, m: M) {
        let _ = self.tx.send(m);
        self.ctx.request_repaint();
    }
}

fn nombre(ruta: &std::path::Path) -> String {
    ruta.file_name().map_or_else(
        || ruta.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

// ---------------------------------------------------------------------------------------
// Leer

pub fn leer(ctx: &egui::Context, ruta: PathBuf) -> Trabajo<Result<Documento, String>> {
    Trabajo::lanzar(ctx, move |a| {
        a.enviar(huella_texto::leer_con(&ruta, Opciones::default()).map_err(|e| e.to_string()));
    })
}

pub fn abrir_proyecto(ctx: &egui::Context, ruta: PathBuf) -> Trabajo<Result<Proyecto, String>> {
    Trabajo::lanzar(ctx, move |a| {
        a.enviar(huella_reporte::abrir(&ruta).map_err(|e| format!("{}: {e}", nombre(&ruta))));
    })
}

// ---------------------------------------------------------------------------------------
// Analizar

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Etapa {
    Leer,
    Buscar,
    Web,
    Comparar,
    Parafrasis,
    Reporte,
}

pub enum MsgAnalisis {
    Etapa(Etapa),
    /// Cómo va la búsqueda web.
    Web(String),
    /// Algo que conviene saber, pero no detiene el análisis.
    Aviso(String),
    Listo(Box<Proyecto>),
    Error(String),
}

pub struct Pedido {
    pub archivo: String,
    pub documento: Documento,
    pub corpus: Option<PathBuf>,
    pub carpeta: Option<PathBuf>,
    pub motor: Configuracion,
    pub exclusiones: Exclusiones,
    pub max_fuentes: usize,
    /// Búsqueda web: el corpus donde guardar búsquedas y páginas, y las opciones.
    pub web: Option<(PathBuf, huella_web::Opciones)>,
    /// Búsqueda de paráfrasis con el modelo de lenguaje.
    pub parafrasis: Option<huella_ia::Cliente>,
    /// Párrafos reescritos y archivo original, que pasan al nuevo análisis.
    pub revision: huella_reporte::revision::Revision,
}

pub fn analizar(ctx: &egui::Context, pedido: Pedido) -> Trabajo<MsgAnalisis> {
    Trabajo::lanzar(ctx, move |a| match analizar_en_hilo(pedido, a) {
        Ok(p) => a.enviar(MsgAnalisis::Listo(Box::new(p))),
        Err(e) => a.enviar(MsgAnalisis::Error(e)),
    })
}

fn analizar_en_hilo(p: Pedido, a: &Aviso<MsgAnalisis>) -> Result<Proyecto, String> {
    let mut corpus = Corpus::new(p.motor);
    a.enviar(MsgAnalisis::Etapa(Etapa::Buscar));
    if let Some(base) = &p.corpus {
        let almacen = Almacen::abrir(base).map_err(|e| e.to_string())?;
        let textos = almacen
            .textos_para(&p.documento, p.max_fuentes)
            .map_err(|e| e.to_string())?;
        corpus.agregar_textos(textos);
    }
    if let Some(carpeta) = &p.carpeta {
        let rutas = huella_texto::archivos(carpeta).map_err(|e| e.to_string())?;
        for (ruta, leido) in rutas
            .iter()
            .zip(huella_texto::leer_varios(&rutas, Opciones::default()))
        {
            if let Ok(doc) = leido {
                corpus.agregar(
                    MetaFuente::new(nombre(ruta), ruta.display().to_string()),
                    &doc,
                );
            }
        }
    }
    if corpus.is_empty() && p.web.is_none() {
        return Err(
            "No hay fuentes para comparar: arma el corpus o elige una carpeta con fuentes."
                .to_owned(),
        );
    }
    let mut analisis = corpus.analizar(&p.documento);
    if let Some((base, opciones)) = &p.web {
        a.enviar(MsgAnalisis::Etapa(Etapa::Web));
        match buscar_en_web(base, &p.documento, &analisis, opciones, a) {
            Ok(fuentes) => {
                if huella_web::ampliar(&mut corpus, fuentes) > 0 {
                    a.enviar(MsgAnalisis::Etapa(Etapa::Comparar));
                    analisis = corpus.analizar(&p.documento);
                }
            }
            Err(e) => a.enviar(MsgAnalisis::Aviso(format!(
                "No se pudo buscar en la web: {e}. El reporte solo usa el corpus."
            ))),
        }
    }
    if corpus.is_empty() {
        return Err(
            "No hay fuentes para comparar: arma el corpus o elige una carpeta con fuentes."
                .to_owned(),
        );
    }
    a.enviar(MsgAnalisis::Etapa(Etapa::Comparar));
    let mut parafrasis = Vec::new();
    if let Some(cliente) = &p.parafrasis {
        a.enviar(MsgAnalisis::Etapa(Etapa::Parafrasis));
        match buscar_parafrasis(&p, &analisis, &corpus, cliente, a) {
            Ok(encontradas) => parafrasis = encontradas,
            Err(e) => a.enviar(MsgAnalisis::Aviso(format!(
                "No se pudieron buscar paráfrasis: {e}. El resto del reporte está completo."
            ))),
        }
    }
    a.enviar(MsgAnalisis::Etapa(Etapa::Reporte));
    let mut proyecto = Proyecto::nuevo(&p.archivo, p.documento, &corpus, analisis, p.exclusiones);
    proyecto.parafrasis = parafrasis;
    proyecto.revision = p.revision;
    Ok(proyecto)
}

/// Elige los pasajes candidatos (en todo el corpus y en la carpeta) y pregunta al modelo.
fn buscar_parafrasis(
    p: &Pedido,
    analisis: &huella_motor::Analisis,
    corpus: &Corpus,
    cliente: &huella_ia::Cliente,
    a: &Aviso<MsgAnalisis>,
) -> Result<Vec<huella_motor::Parafrasis>, String> {
    use huella_ia::parafrasis::{self, EnAlmacen, EnMemoria, Fuentes, Varias};
    let almacen = match &p.corpus {
        Some(base) => Some(Almacen::abrir(base).map_err(|e| e.to_string())?),
        None => None,
    };
    if let Some(al) = &almacen {
        let tx = a.tx.clone();
        let ctx = a.ctx.clone();
        al.indexar_parrafos(&move |hechos, total| {
            let _ = tx.send(MsgAnalisis::Web(format!(
                "Preparando el índice de párrafos (solo la primera vez): {hechos} de {total}"
            )));
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    }
    let mut fuentes: Vec<Box<dyn Fuentes + '_>> = Vec::new();
    if let Some(al) = &almacen {
        fuentes.push(Box::new(EnAlmacen::new(al)));
    }
    // Las fuentes en memoria que no están en el almacén: la carpeta y las páginas web.
    if p.carpeta.is_some() || almacen.is_none() {
        fuentes.push(Box::new(EnMemoria::new(corpus)));
    }
    let opciones = parafrasis::Opciones::default();
    let pares = parafrasis::preparar(&p.documento, analisis, &mut Varias(fuentes), &opciones);
    let palabras: usize = pares.iter().map(parafrasis::Par::palabras).sum();
    a.enviar(MsgAnalisis::Web(format!(
        "Enviando {} pares de pasajes ({palabras} palabras) a {}",
        pares.len(),
        cliente.modelo()
    )));
    if pares.is_empty() {
        return Ok(Vec::new());
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let tx = a.tx.clone();
    let ctx = a.ctx.clone();
    let aviso = move |av: parafrasis::Avance| {
        let _ = tx.send(MsgAnalisis::Web(format!(
            "Consultando al modelo: {} de {} ({palabras} palabras)",
            av.hechas, av.total
        )));
        ctx.request_repaint();
    };
    let informe = runtime
        .block_on(parafrasis::consultar(cliente, &pares, &opciones, &aviso))
        .map_err(|e| e.to_string())?;
    if let Some(e) = &informe.error {
        a.enviar(MsgAnalisis::Aviso(format!(
            "Búsqueda de paráfrasis incompleta: {e}"
        )));
    }
    Ok(informe.parafrasis)
}

/// Mensajes del asistente IA.
pub enum MsgAsistente {
    Avance(usize, usize),
    Listo(Result<(huella_reporte::asistente::Asistente, Option<String>), String>),
}

/// Pide al asistente la explicación y las sugerencias.
pub fn asistente(
    ctx: &egui::Context,
    cliente: huella_ia::Cliente,
    envio: huella_ia::asistente::Envio,
) -> Trabajo<MsgAsistente> {
    Trabajo::lanzar(ctx, move |a| {
        let r = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                let tx = a.tx.clone();
                let ctx = a.ctx.clone();
                let aviso = move |av: huella_ia::asistente::Avance| {
                    let _ = tx.send(MsgAsistente::Avance(av.hechas, av.total));
                    ctx.request_repaint();
                };
                rt.block_on(huella_ia::asistente::consultar(
                    &cliente,
                    &envio,
                    &huella_ia::asistente::Opciones::default(),
                    &aviso,
                ))
                .map(|(asistente, _, error)| (asistente, error))
                .map_err(|e| e.to_string())
            });
        a.enviar(MsgAsistente::Listo(r));
    })
}

/// Pide al modelo una paráfrasis de un párrafo.
pub fn parafrasear(
    ctx: &egui::Context,
    cliente: huella_ia::Cliente,
    pedido: huella_ia::reescritura::Pedido,
) -> Trabajo<Result<huella_ia::reescritura::Propuesta, String>> {
    Trabajo::lanzar(ctx, move |a| {
        let r = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                rt.block_on(huella_ia::reescritura::parafrasear(&cliente, &pedido))
                    .map(|(propuesta, _)| propuesta)
                    .map_err(|e| e.to_string())
            });
        a.enviar(r);
    })
}

/// Mensajes de la detección de escritura con IA.
pub enum MsgIa {
    Avance(usize, usize),
    Listo(Result<(huella_reporte::deteccion::DeteccionIa, Option<String>), String>),
}

/// Pide al modelo que estime qué párrafos se escribieron con IA.
pub fn detectar_ia(
    ctx: &egui::Context,
    cliente: huella_ia::Cliente,
    envio: huella_ia::deteccion::Envio,
) -> Trabajo<MsgIa> {
    Trabajo::lanzar(ctx, move |a| {
        let r = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| {
                let tx = a.tx.clone();
                let ctx = a.ctx.clone();
                let aviso = move |av: huella_ia::deteccion::Avance| {
                    let _ = tx.send(MsgIa::Avance(av.hechas, av.total));
                    ctx.request_repaint();
                };
                rt.block_on(huella_ia::deteccion::consultar(
                    &cliente,
                    &envio,
                    &huella_ia::deteccion::Opciones::default(),
                    &aviso,
                ))
                .map(|(deteccion, _, error)| (deteccion, error))
                .map_err(|e| e.to_string())
            });
        a.enviar(MsgIa::Listo(r));
    })
}

/// Prueba la conexión con el modelo de lenguaje.
pub fn probar_ia(ctx: &egui::Context, cliente: huella_ia::Cliente) -> Trabajo<Result<(), String>> {
    Trabajo::lanzar(ctx, move |a| {
        let r = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.block_on(cliente.probar()).map_err(|e| e.to_string()));
        a.enviar(r);
    })
}

fn buscar_en_web(
    base: &std::path::Path,
    documento: &Documento,
    analisis: &huella_motor::Analisis,
    opciones: &huella_web::Opciones,
    a: &Aviso<MsgAnalisis>,
) -> Result<Vec<(MetaFuente, String)>, String> {
    use huella_web::Evento;
    if let Some(c) = base.parent() {
        std::fs::create_dir_all(c).map_err(|e| e.to_string())?;
    }
    let almacen = Almacen::abrir(base).map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let tx = a.tx.clone();
    let ctx = a.ctx.clone();
    let paginas = std::sync::atomic::AtomicUsize::new(0);
    let total_paginas = std::sync::atomic::AtomicUsize::new(0);
    let aviso = move |e: Evento| {
        use std::sync::atomic::Ordering::Relaxed;
        let texto = match e {
            Evento::Frases(n) => format!("{n} frases para buscar"),
            Evento::Busqueda { hechas, total, .. } => format!("Búsqueda {hechas} de {total}"),
            Evento::Paginas(n) => {
                total_paginas.store(n, Relaxed);
                format!("Leyendo {n} páginas encontradas")
            }
            Evento::Pagina { .. } => {
                let n = paginas.fetch_add(1, Relaxed) + 1;
                format!("Página {n} de {}", total_paginas.load(Relaxed))
            }
        };
        let _ = tx.send(MsgAnalisis::Web(texto));
        ctx.request_repaint();
    };
    let informe = runtime
        .block_on(huella_web::buscar(
            &almacen, documento, analisis, opciones, &aviso,
        ))
        .map_err(|e| e.to_string())?;
    if let Some(e) = &informe.error {
        a.enviar(MsgAnalisis::Aviso(format!("Búsqueda web incompleta: {e}")));
    }
    Ok(informe.fuentes)
}

/// Prueba la conexión con SearXNG: cuántos resultados da una búsqueda de prueba.
pub fn probar_searxng(ctx: &egui::Context, url: String) -> Trabajo<Result<usize, String>> {
    Trabajo::lanzar(ctx, move |a| {
        let r = (|| {
            let buscador = huella_web::SearXng::new(&url).map_err(|e| e.to_string())?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            runtime
                .block_on(buscador.probar())
                .map_err(|e| e.to_string())
        })();
        a.enviar(r);
    })
}

// ---------------------------------------------------------------------------------------
// Corpus

/// Resumen del corpus y documentos por tipo.
pub struct EstadoCorpus {
    pub resumen: Resumen,
    pub por_tipo: Vec<(String, u64)>,
}

pub fn resumir(ctx: &egui::Context, base: PathBuf) -> Trabajo<Result<EstadoCorpus, String>> {
    Trabajo::lanzar(ctx, move |a| {
        let r = (|| {
            if !base.exists() {
                return Err("sin corpus".to_owned());
            }
            let almacen = Almacen::abrir(&base).map_err(|e| e.to_string())?;
            Ok(EstadoCorpus {
                resumen: almacen.resumen().map_err(|e| e.to_string())?,
                por_tipo: almacen.documentos_por_tipo().map_err(|e| e.to_string())?,
            })
        })();
        a.enviar(r);
    })
}

pub enum MsgCosecha {
    Evento(Evento),
    Fin(Result<(), String>),
}

/// Cosecha en curso; `parar` la corta (termina lo que está en curso y se reanuda después).
pub struct Cosecha {
    pub trabajo: Trabajo<MsgCosecha>,
    pub parar: Arc<AtomicBool>,
}

pub fn cosechar(ctx: &egui::Context, base: PathBuf, opciones: OpcionesCosecha) -> Cosecha {
    let parar = Arc::new(AtomicBool::new(false));
    let p = Arc::clone(&parar);
    let trabajo = Trabajo::lanzar(ctx, move |a| {
        let r = (|| {
            if let Some(c) = base.parent() {
                std::fs::create_dir_all(c).map_err(|e| e.to_string())?;
            }
            let almacen = Arc::new(Almacen::abrir(&base).map_err(|e| e.to_string())?);
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            let tx = a.tx.clone();
            let ctx = a.ctx.clone();
            runtime
                .block_on(huella_corpus::cosechar(
                    Arc::clone(&almacen),
                    opciones,
                    p,
                    move |e| {
                        let _ = tx.send(MsgCosecha::Evento(e));
                        ctx.request_repaint();
                    },
                ))
                .map_err(|e| e.to_string())?;
            if almacen.segmentos().unwrap_or(0) > 4 {
                almacen.optimizar().map_err(|e| e.to_string())?;
            }
            Ok(())
        })();
        a.enviar(MsgCosecha::Fin(r));
    });
    Cosecha { trabajo, parar }
}

impl Cosecha {
    pub fn detener(&self) {
        self.parar.store(true, Ordering::SeqCst);
    }

    pub fn deteniendo(&self) -> bool {
        self.parar.load(Ordering::SeqCst)
    }
}

pub fn pausar(base: &std::path::Path, pausado: bool) -> Result<(), String> {
    Almacen::abrir(base)
        .and_then(|a| a.pausar(pausado))
        .map_err(|e| e.to_string())
}

pub enum MsgAgregar {
    Progreso { hechos: usize, total: usize },
    Fin(Result<(usize, usize), String>),
}

/// Agrega al corpus los DOCX, PDF y TXT de una carpeta.
pub fn agregar(ctx: &egui::Context, base: PathBuf, carpeta: PathBuf) -> Trabajo<MsgAgregar> {
    Trabajo::lanzar(ctx, move |a| {
        let r = (|| {
            if let Some(c) = base.parent() {
                std::fs::create_dir_all(c).map_err(|e| e.to_string())?;
            }
            let almacen = Almacen::abrir(&base).map_err(|e| e.to_string())?;
            let rutas = huella_texto::archivos(&carpeta).map_err(|e| e.to_string())?;
            let (mut nuevos, mut repetidos) = (0, 0);
            let mut hechos = 0;
            for grupo in rutas.chunks(16) {
                for (ruta, leido) in grupo
                    .iter()
                    .zip(huella_texto::leer_varios(grupo, Opciones::default()))
                {
                    hechos += 1;
                    let Ok(doc) = leido else { continue };
                    let meta = MetaDocumento {
                        titulo: nombre(ruta),
                        autores: String::new(),
                        anio: None,
                        origen: ruta.display().to_string(),
                        tipo: TipoFuente::Local,
                    };
                    match almacen
                        .agregar_documento(&meta, &doc.texto())
                        .map_err(|e| e.to_string())?
                    {
                        huella_corpus::Agregado::Nuevo(_) => nuevos += 1,
                        huella_corpus::Agregado::Duplicado(_) => repetidos += 1,
                    }
                }
                a.enviar(MsgAgregar::Progreso {
                    hechos,
                    total: rutas.len(),
                });
            }
            almacen.consolidar().map_err(|e| e.to_string())?;
            Ok((nuevos, repetidos))
        })();
        a.enviar(MsgAgregar::Fin(r));
    })
}

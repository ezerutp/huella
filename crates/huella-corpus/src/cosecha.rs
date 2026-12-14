//! Trabajo en segundo plano: cosecha de metadatos y descarga e indexado de los PDF.
//!
//! Todo el progreso queda en la base en cada paso, así que el trabajo se puede cortar en
//! cualquier momento (Ctrl+C, un apagón) y al volver a llamarlo sigue donde quedó.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use huella_texto::{MotorPdf, TipoAviso};
use url::Url;

use crate::almacen::{Agregado, Estado, MetaDocumento, Pendiente};
use crate::enlace::pdf_en_pagina;
use crate::fuentes::Registro;
use crate::red::Red;
use crate::repositorios::{self, Claves, Origen, Repositorio};
use crate::{Almacen, Error, Result, catalogo, filtro};

/// Menos palabras que estas no es una tesis ni un artículo (o el PDF no tiene texto).
const MIN_PALABRAS: usize = 800;
/// Tamaño máximo de un PDF.
const MAX_PDF_MB: u64 = 120;

/// Qué cosechar y cómo.
#[derive(Debug, Clone)]
pub struct OpcionesCosecha {
    /// Claves del catálogo; vacío: todos (CORE solo si hay clave).
    pub repositorios: Vec<String>,
    /// Registros nuevos como máximo por repositorio en esta corrida.
    pub max_registros: Option<u64>,
    /// Registros a procesar (descargar) como máximo en esta corrida.
    pub max_descargas: Option<u64>,
    /// Pedir metadatos.
    pub metadatos: bool,
    /// Descargar e indexar.
    pub descargas: bool,
    /// Volver a recorrer los repositorios desde el principio (trae registros nuevos; los
    /// que ya están se ignoran).
    pub actualizar: bool,
    /// Descargas simultáneas.
    pub concurrencia: usize,
    /// Espera mínima entre peticiones a un mismo dominio.
    pub espera: Duration,
    pub motor_pdf: MotorPdf,
    pub openalex_api_key: Option<String>,
    pub core_api_key: Option<String>,
}

impl Default for OpcionesCosecha {
    fn default() -> Self {
        Self {
            repositorios: Vec::new(),
            max_registros: None,
            max_descargas: None,
            metadatos: true,
            descargas: true,
            actualizar: false,
            concurrencia: 6,
            espera: Duration::from_secs(1),
            motor_pdf: MotorPdf::Auto,
            openalex_api_key: None,
            core_api_key: None,
        }
    }
}

/// Lo que va pasando, para mostrar el progreso.
#[derive(Debug, Clone)]
pub enum Evento {
    /// Una página de metadatos guardada.
    Pagina {
        repositorio: &'static str,
        recibidos: usize,
        nuevos: usize,
    },
    /// Terminó la cosecha de metadatos de un repositorio en esta corrida: `completo` si no
    /// tiene más páginas; si no, llegó al límite, se cortó o falló (y se reanuda después).
    FinRepositorio {
        repositorio: &'static str,
        completo: bool,
        error: Option<String>,
    },
    /// Un registro procesado.
    Registro {
        estado: Estado,
        titulo: String,
        detalle: Option<String>,
    },
    Pausa(bool),
}

type Aviso = Arc<dyn Fn(Evento) + Send + Sync>;

struct Contexto {
    almacen: Arc<Almacen>,
    red: Red,
    opciones: OpcionesCosecha,
    claves: Claves,
    parar: Arc<AtomicBool>,
    aviso: Aviso,
    cosechando: AtomicUsize,
    procesados: AtomicU64,
}

/// Ejecuta `f` con el almacén en un hilo aparte, sin frenar el runtime.
async fn en_base<T, F>(almacen: &Arc<Almacen>, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Almacen) -> Result<T> + Send + 'static,
{
    let a = Arc::clone(almacen);
    tokio::task::spawn_blocking(move || f(&a))
        .await
        .map_err(|e| Error::Red(format!("tarea interrumpida: {e}")))?
}

/// Cosecha y descarga hasta terminar, llegar a los límites o que `parar` se active.
pub async fn cosechar(
    almacen: Arc<Almacen>,
    opciones: OpcionesCosecha,
    parar: Arc<AtomicBool>,
    aviso: impl Fn(Evento) + Send + Sync + 'static,
) -> Result<()> {
    let repos: Vec<Repositorio> = catalogo()
        .into_iter()
        .filter(|r| {
            if opciones.repositorios.is_empty() {
                !matches!(r.origen, Origen::Core { .. }) || opciones.core_api_key.is_some()
            } else {
                opciones.repositorios.iter().any(|c| c == r.clave)
            }
        })
        .collect();
    let ctx = Arc::new(Contexto {
        red: Red::new(opciones.espera)?,
        claves: Claves {
            openalex: opciones.openalex_api_key.clone(),
            core: opciones.core_api_key.clone(),
        },
        almacen,
        opciones,
        parar,
        aviso: Arc::new(aviso),
        cosechando: AtomicUsize::new(0),
        procesados: AtomicU64::new(0),
    });

    let mut tareas = tokio::task::JoinSet::new();
    if ctx.opciones.metadatos {
        if ctx.opciones.actualizar {
            let claves: Vec<&'static str> = repos.iter().map(|r| r.clave).collect();
            en_base(&ctx.almacen, move |a| {
                claves.iter().try_for_each(|c| a.reiniciar_repositorio(c))
            })
            .await?;
        }
        for repo in repos {
            ctx.cosechando.fetch_add(1, Ordering::SeqCst);
            let c = Arc::clone(&ctx);
            tareas.spawn(async move {
                let r = cosechar_repositorio(&c, &repo).await;
                c.cosechando.fetch_sub(1, Ordering::SeqCst);
                (c.aviso)(Evento::FinRepositorio {
                    repositorio: repo.clave,
                    completo: matches!(r, Ok(true)),
                    error: r.err().map(|e| e.to_string()),
                });
            });
        }
    }
    if ctx.opciones.descargas {
        en_base(&ctx.almacen, Almacen::preparar_descargas).await?;
        for _ in 0..ctx.opciones.concurrencia.max(1) {
            let c = Arc::clone(&ctx);
            tareas.spawn(async move { descargar(&c).await });
        }
    }
    while tareas.join_next().await.is_some() {}
    en_base(&ctx.almacen, Almacen::consolidar).await
}

/// Espera mientras la cosecha esté en pausa. Devuelve `false` si hay que parar.
async fn seguir(ctx: &Contexto) -> bool {
    let mut avisado = false;
    loop {
        if ctx.parar.load(Ordering::SeqCst) {
            return false;
        }
        let pausado = en_base(&ctx.almacen, Almacen::pausado)
            .await
            .unwrap_or(false);
        if !pausado {
            if avisado {
                (ctx.aviso)(Evento::Pausa(false));
            }
            return true;
        }
        if !avisado {
            (ctx.aviso)(Evento::Pausa(true));
            avisado = true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Devuelve `true` si el repositorio quedó completo.
async fn cosechar_repositorio(ctx: &Contexto, repo: &Repositorio) -> Result<bool> {
    let mut nuevos_total = 0u64;
    let clave = repo.clave;
    loop {
        if !seguir(ctx).await {
            return Ok(false);
        }
        if ctx
            .opciones
            .max_registros
            .is_some_and(|m| nuevos_total >= m)
        {
            return Ok(false);
        }
        let (cursor, terminado) = en_base(&ctx.almacen, move |a| a.cursor(clave)).await?;
        if terminado {
            return Ok(true);
        }
        let pagina =
            match repositorios::pagina(&ctx.red, repo, cursor.as_deref(), &ctx.claves).await {
                Ok(p) => p,
                // Los tokens de OAI-PMH vencen: se vuelve a empezar (los repetidos se ignoran).
                Err(Error::Formato { detalle, .. })
                    if cursor.is_some() && detalle.contains("badResumptionToken") =>
                {
                    en_base(&ctx.almacen, move |a| a.reiniciar_repositorio(clave)).await?;
                    continue;
                }
                Err(e) => return Err(e),
            };
        let recibidos = pagina.registros.len();
        let aceptados: Vec<Registro> = pagina
            .registros
            .into_iter()
            .filter(filtro::aceptar)
            .map(|r| con_pagina_directa(r, repo))
            .collect();
        let repo_c = repo.clone();
        let siguiente = pagina.siguiente.clone();
        let total = pagina.total;
        let nuevos = en_base(&ctx.almacen, move |a| {
            let refs: Vec<&Registro> = aceptados.iter().collect();
            a.guardar_pagina(&repo_c, &refs, siguiente.as_deref(), total)
        })
        .await?;
        nuevos_total += nuevos as u64;
        (ctx.aviso)(Evento::Pagina {
            repositorio: clave,
            recibidos,
            nuevos,
        });
        if pagina.siguiente.is_none() {
            return Ok(true);
        }
    }
}

/// En OAI-PMH el identificador suele ser `hdl.handle.net/…`, que solo redirige al
/// repositorio: se pide directo la página del ítem en el repositorio.
fn con_pagina_directa(mut r: Registro, repo: &Repositorio) -> Registro {
    if let (Origen::Oai { url }, Some(handle)) = (&repo.origen, r.handle()) {
        if let Ok(base) = Url::parse(url) {
            if let Some(host) = base.host_str() {
                let directa = format!("{}://{host}/handle/{handle}", base.scheme());
                if !r.enlaces.contains(&directa) {
                    r.enlaces.insert(0, directa);
                }
            }
        }
    }
    r
}

async fn descargar(ctx: &Contexto) {
    loop {
        if !seguir(ctx).await {
            return;
        }
        if let Some(max) = ctx.opciones.max_descargas {
            if ctx.procesados.fetch_add(1, Ordering::SeqCst) >= max {
                return;
            }
        }
        let pendiente = match en_base(&ctx.almacen, Almacen::tomar_pendiente).await {
            Ok(p) => p,
            Err(e) => {
                (ctx.aviso)(Evento::Registro {
                    estado: Estado::Error,
                    titulo: String::new(),
                    detalle: Some(e.to_string()),
                });
                return;
            }
        };
        let Some(p) = pendiente else {
            if ctx.opciones.max_descargas.is_some() {
                ctx.procesados.fetch_sub(1, Ordering::SeqCst);
            }
            if ctx.cosechando.load(Ordering::SeqCst) > 0 {
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
            return;
        };
        let (estado, documento, detalle) = match procesar(ctx, &p).await {
            Ok((estado, documento)) => (estado, documento, None),
            Err(e) => (estado_de_error(&e), None, Some(e.to_string())),
        };
        let id = p.id;
        let d = detalle.clone();
        let _ = en_base(&ctx.almacen, move |a| {
            a.marcar(id, estado, d.as_deref(), documento)
        })
        .await;
        (ctx.aviso)(Evento::Registro {
            estado,
            titulo: p.titulo,
            detalle,
        });
    }
}

fn estado_de_error(e: &Error) -> Estado {
    match e {
        Error::Robots(_) | Error::Desafio(_) => Estado::Bloqueado,
        Error::Http {
            estado: 401 | 403 | 404 | 410,
            ..
        }
        | Error::SinPdf(_) => Estado::SinPdf,
        Error::MuyGrande(_) | Error::Texto(_) | Error::Descartado(_) => Estado::Descartado,
        _ => Estado::Error,
    }
}

/// Busca el PDF, lo descarga, extrae el texto y lo indexa.
async fn procesar(ctx: &Contexto, p: &Pendiente) -> Result<(Estado, Option<i64>)> {
    if let Some(handle) = p.handle.clone() {
        let id = p.id;
        if let Some(doc) =
            en_base(&ctx.almacen, move |a| a.documento_por_handle(&handle, id)).await?
        {
            return Ok((Estado::Duplicado, Some(doc)));
        }
    }

    let analizar_url = |u: &str| Url::parse(u).ok();
    let mut pagina_vista: Option<Url> = None;
    let pdf = if let Some(u) = p.url_pdf.as_deref().and_then(analizar_url) {
        ctx.red.obtener(&u, MAX_PDF_MB).await?
    } else {
        let Some(pagina) = p.url_pagina.as_deref().and_then(analizar_url) else {
            return Err(Error::SinPdf("el registro no tiene enlaces"));
        };
        let r = ctx.red.obtener(&pagina, 20).await?;
        if r.es_pdf() {
            r
        } else {
            let Some(enlace) = pdf_en_pagina(&r.texto(), &r.url) else {
                return Err(Error::SinPdf("la página del ítem no enlaza un PDF"));
            };
            pagina_vista = Some(r.url);
            ctx.red.obtener(&enlace, MAX_PDF_MB).await?
        }
    };
    if !pdf.es_pdf() {
        return Err(Error::SinPdf("el enlace no devuelve un PDF"));
    }

    let motor = ctx.opciones.motor_pdf;
    let documento = tokio::task::spawn_blocking(move || huella_texto::leer_pdf(&pdf.cuerpo, motor))
        .await
        .map_err(|e| Error::Red(format!("tarea interrumpida: {e}")))??;
    if documento
        .avisos
        .iter()
        .any(|a| a.tipo == TipoAviso::PdfEscaneado)
    {
        return Err(Error::Descartado("PDF escaneado, sin texto".into()));
    }
    if documento.palabras() < MIN_PALABRAS {
        return Err(Error::Descartado(format!(
            "solo {} palabras",
            documento.palabras()
        )));
    }

    let meta = MetaDocumento {
        titulo: p.titulo.clone(),
        autores: p.autores.clone(),
        anio: p.anio,
        origen: pagina_vista
            .map(String::from)
            .or_else(|| p.url_pagina.clone())
            .or_else(|| p.url_pdf.clone())
            .unwrap_or_default(),
        tipo: p.tipo,
    };
    let texto = documento.texto();
    let agregado = en_base(&ctx.almacen, move |a| a.agregar_documento(&meta, &texto)).await?;
    Ok(match agregado {
        Agregado::Nuevo(id) => (Estado::Indexado, Some(id)),
        Agregado::Duplicado(id) => (Estado::Duplicado, Some(id)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pagina_directa_en_oai() {
        let repo = catalogo().into_iter().find(|r| r.clave == "ucv").unwrap();
        let r = Registro {
            clave: "x".into(),
            enlaces: vec!["https://hdl.handle.net/20.500.12692/98878".into()],
            ..Registro::default()
        };
        let r = con_pagina_directa(r, &repo);
        assert_eq!(
            r.url_pagina(),
            Some("https://repositorio.ucv.edu.pe/handle/20.500.12692/98878")
        );
    }

    #[test]
    fn errores_a_estados() {
        assert_eq!(
            estado_de_error(&Error::Desafio("x".into())),
            Estado::Bloqueado
        );
        assert_eq!(
            estado_de_error(&Error::Http {
                estado: 404,
                url: String::new()
            }),
            Estado::SinPdf
        );
        assert_eq!(
            estado_de_error(&Error::Http {
                estado: 503,
                url: String::new()
            }),
            Estado::Error
        );
    }
}

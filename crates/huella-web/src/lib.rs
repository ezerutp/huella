//! Búsqueda de frases en la web para ampliar el corpus.
//!
//! Lo que no está en los repositorios (Slideshare, Scribd, Docplayer, blogs, páginas de
//! UGEL) se encuentra buscando en la web las frases del documento que el corpus no explica:
//!
//! 1. [`frases::elegir`] toma hasta 40 frases raras, repartidas por el documento.
//! 2. Cada una se busca entre comillas en una instancia propia de SearXNG
//!    ([`searxng::SearXng`]). Las búsquedas se guardan en el corpus y no se repiten.
//! 3. Las páginas que contienen más frases se descargan con el mismo cliente educado de la
//!    cosecha (`robots.txt`, espera por dominio, sin pasar verificaciones anti-robots) y se
//!    guardan en el corpus como fuentes de tipo Internet.
//! 4. Quien llama las suma al corpus del análisis ([`ampliar`]) y vuelve a comparar con el
//!    motor exacto: la web solo propone candidatas, el índice sale de la comparación.

pub mod frases;
pub mod html;
pub mod searxng;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use huella_corpus::{Agregado, Almacen, MetaDocumento, Red};
use huella_motor::{Analisis, Corpus, MetaFuente, TipoFuente};
use huella_texto::{Documento, MotorPdf, contar_palabras, tokenizar};
use thiserror::Error;
use tokio::task::JoinSet;
use url::Url;

pub use frases::Frase;
pub use searxng::{Busqueda, Resultado, SearXng};

/// Dirección de SearXNG si no se indica otra (la de la guía de `herramientas/searxng/`).
pub const SEARXNG_POR_DEFECTO: &str = "http://localhost:8888";

/// Errores de la búsqueda web.
#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Configuracion(String),
    #[error("{0}")]
    SinBuscador(String),
    #[error(
        "SearXNG está limitando las búsquedas; desactiva `limiter` en su settings.yml o espera un rato"
    )]
    Limite,
    #[error("red: {0}")]
    Red(String),
    #[error(transparent)]
    Corpus(#[from] huella_corpus::Error),
    #[error("la página no tiene texto suficiente")]
    SinTexto,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Opciones de la búsqueda web.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Dirección de la instancia de SearXNG.
    pub searxng: String,
    /// Frases que se buscan como mucho por documento.
    pub max_frases: usize,
    /// Páginas que se descargan como mucho por documento.
    pub max_paginas: usize,
    /// Cuánto valen una búsqueda guardada y un fallo anotado antes de repetirlos.
    pub vigencia: Duration,
    pub motor_pdf: MotorPdf,
    /// Descargas simultáneas (cada dominio respeta su propia espera).
    pub simultaneas: usize,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            searxng: std::env::var("HUELLA_SEARXNG")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| SEARXNG_POR_DEFECTO.to_owned()),
            max_frases: 40,
            max_paginas: 20,
            vigencia: Duration::from_secs(30 * 24 * 3600),
            motor_pdf: MotorPdf::Auto,
            simultaneas: 4,
        }
    }
}

/// Lo que va pasando, para mostrar el progreso.
#[derive(Debug, Clone)]
pub enum Evento {
    /// Frases elegidas para buscar.
    Frases(usize),
    /// Una búsqueda hecha (o tomada de la caché).
    Busqueda {
        hechas: usize,
        total: usize,
        resultados: usize,
        guardada: bool,
    },
    /// Páginas candidatas que se van a descargar o leer del corpus.
    Paginas(usize),
    /// Una página lista: su título, o por qué no se usó.
    Pagina {
        url: String,
        resultado: std::result::Result<String, String>,
    },
}

/// Qué pasó con una página candidata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoPagina {
    /// Descargada ahora y guardada en el corpus.
    Nueva,
    /// Ya estaba en el corpus.
    Guardada,
    /// No se pudo usar (robots.txt, verificación anti-robots, sin texto…).
    Fallo(String),
}

/// Una página que salió en las búsquedas.
#[derive(Debug, Clone)]
pub struct Pagina {
    pub url: String,
    pub titulo: String,
    /// Frases del documento que la búsqueda encontró en ella.
    pub frases: usize,
    pub estado: EstadoPagina,
}

/// Resultado de buscar un documento en la web.
#[derive(Debug, Clone, Default)]
pub struct Informe {
    pub frases: Vec<Frase>,
    /// Búsquedas hechas ahora (sin contar las guardadas).
    pub busquedas: usize,
    pub guardadas: usize,
    /// Búsquedas que fallaron (y el último error).
    pub fallidas: usize,
    pub error: Option<String>,
    pub paginas: Vec<Pagina>,
    /// Texto de las páginas útiles, para sumarlas al corpus del análisis.
    pub fuentes: Vec<(MetaFuente, String)>,
}

/// Sitios que no tienen texto que comparar (videos, redes sociales).
const SIN_TEXTO: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "facebook.com",
    "instagram.com",
    "tiktok.com",
    "twitter.com",
    "x.com",
    "pinterest.com",
    "linkedin.com",
    "vimeo.com",
    "spotify.com",
];

/// Palabras seguidas que deben compartir una frase y el extracto del buscador para creer
/// que la página la contiene (los buscadores no siempre respetan las comillas).
const PALABRAS_EN_EXTRACTO: usize = 4;
/// Espera entre búsquedas nuevas: los buscadores detrás de SearXNG bloquean las ráfagas.
const PAUSA: Duration = Duration::from_millis(1500);

/// Busca en la web las frases raras de `documento` y deja en el corpus las páginas útiles.
///
/// `analisis` es el análisis contra el corpus local: lo que ya explica no se busca.
pub async fn buscar(
    almacen: &Almacen,
    documento: &Documento,
    analisis: &Analisis,
    opciones: &Opciones,
    aviso: &(dyn Fn(Evento) + Sync),
) -> Result<Informe> {
    let buscador = SearXng::new(&opciones.searxng)?;
    let mut informe = Informe {
        frases: frases::elegir(documento, analisis, opciones.max_frases),
        ..Informe::default()
    };
    aviso(Evento::Frases(informe.frases.len()));
    let candidatas = buscar_frases(almacen, &buscador, &mut informe, opciones, aviso).await?;
    aviso(Evento::Paginas(candidatas.len()));
    let pendientes = leer_guardadas(almacen, candidatas, &mut informe, opciones, aviso)?;
    descargar_pendientes(almacen, pendientes, &mut informe, opciones, aviso).await?;
    Ok(informe)
}

/// Una página que salió en las búsquedas, con cuántas frases del documento contiene.
struct Candidata {
    url: String,
    frases: usize,
    titulo: String,
}

/// Busca cada frase (o la toma de la caché) y devuelve las páginas que contienen más.
async fn buscar_frases(
    almacen: &Almacen,
    buscador: &SearXng,
    informe: &mut Informe,
    opciones: &Opciones,
    aviso: &(dyn Fn(Evento) + Sync),
) -> Result<Vec<Candidata>> {
    // URL → (frases, orden de aparición, título).
    let mut votos: HashMap<String, (usize, usize, String)> = HashMap::new();
    let total = informe.frases.len();
    for n in 0..total {
        let frase = informe.frases[n].texto.clone();
        let consulta = format!("\"{frase}\"");
        let guardada = almacen
            .busqueda(&consulta, opciones.vigencia)?
            .and_then(|j| serde_json::from_str::<Vec<Resultado>>(&j).ok());
        let (resultados, de_cache) = if let Some(r) = guardada {
            informe.guardadas += 1;
            (r, true)
        } else {
            if informe.busquedas > 0 {
                tokio::time::sleep(PAUSA).await;
            }
            match buscador.buscar(&consulta).await {
                Ok(b) => {
                    informe.busquedas += 1;
                    // Vacía con buscadores caídos no es definitiva: no se guarda.
                    let definitiva = !b.resultados.is_empty() || b.fallidos == 0;
                    if definitiva && let Ok(j) = serde_json::to_string(&b.resultados) {
                        almacen.guardar_busqueda(&consulta, &j)?;
                    }
                    (b.resultados, false)
                }
                // Sin buscador no tiene sentido seguir; si ya hubo búsquedas, se usa lo hallado.
                Err(e @ Error::SinBuscador(_)) if informe.busquedas == 0 => return Err(e),
                Err(Error::Limite) => {
                    informe.fallidas += total - n;
                    informe.error = Some(Error::Limite.to_string());
                    break;
                }
                Err(e) => {
                    informe.fallidas += 1;
                    informe.error = Some(e.to_string());
                    (Vec::new(), false)
                }
            }
        };
        aviso(Evento::Busqueda {
            hechas: n + 1,
            total,
            resultados: resultados.len(),
            guardada: de_cache,
        });
        let palabras: Vec<String> = tokenizar(&frase).into_iter().map(|t| t.texto).collect();
        let mut vistas = HashSet::new();
        for r in resultados {
            let Some(url) = url_util(&r.url) else {
                continue;
            };
            if !vistas.insert(url.clone()) || !contiene(&palabras, &r) {
                continue;
            }
            let orden = votos.len();
            votos.entry(url).or_insert((0, orden, r.titulo.clone())).0 += 1;
        }
    }
    let mut candidatas: Vec<(usize, Candidata)> = votos
        .into_iter()
        .map(|(url, (frases, orden, titulo))| {
            (
                orden,
                Candidata {
                    url,
                    frases,
                    titulo,
                },
            )
        })
        .collect();
    candidatas.sort_by_key(|(orden, c)| (std::cmp::Reverse(c.frases), *orden));
    candidatas.truncate(opciones.max_paginas);
    Ok(candidatas.into_iter().map(|(_, c)| c).collect())
}

/// Las páginas que ya están en el corpus se leen de ahí, y las que fallaron hace poco se
/// saltan. Devuelve las que hay que descargar.
fn leer_guardadas(
    almacen: &Almacen,
    candidatas: Vec<Candidata>,
    informe: &mut Informe,
    opciones: &Opciones,
    aviso: &(dyn Fn(Evento) + Sync),
) -> Result<Vec<Candidata>> {
    let mut pendientes = Vec::new();
    for c in candidatas {
        let anterior = almacen.pagina_web(&c.url)?;
        let guardado = match anterior.as_ref().and_then(|p| p.documento) {
            Some(id) => almacen.texto_de(id)?,
            None => None,
        };
        let fallo_reciente = anterior.as_ref().filter(|p| {
            let edad = u64::try_from(ahora().saturating_sub(p.fecha)).unwrap_or(0);
            p.documento.is_none() && edad < opciones.vigencia.as_secs()
        });
        if let Some((meta, texto)) = guardado {
            anotar(informe, aviso, c, Ok((meta, texto, EstadoPagina::Guardada)));
        } else if let Some(p) = fallo_reciente {
            let error = p.error.clone().unwrap_or_default();
            anotar(informe, aviso, c, Err(error));
        } else {
            pendientes.push(c);
        }
    }
    Ok(pendientes)
}

/// Descarga las páginas (varias a la vez) y las guarda en el corpus.
async fn descargar_pendientes(
    almacen: &Almacen,
    pendientes: Vec<Candidata>,
    informe: &mut Informe,
    opciones: &Opciones,
    aviso: &(dyn Fn(Evento) + Sync),
) -> Result<()> {
    let red = Arc::new(Red::new(Duration::from_secs(1))?);
    let mut tareas = JoinSet::new();
    let mut cola = pendientes.into_iter();
    let lanzar = |tareas: &mut JoinSet<_>, c: Candidata| {
        let red = Arc::clone(&red);
        let motor = opciones.motor_pdf;
        tareas.spawn(async move {
            let r = descargar(&red, &c.url, motor).await;
            (c, r)
        });
    };
    for c in cola.by_ref().take(opciones.simultaneas.max(1)) {
        lanzar(&mut tareas, c);
    }
    while let Some(hecha) = tareas.join_next().await {
        if let Some(c) = cola.next() {
            lanzar(&mut tareas, c);
        }
        let Ok((c, r)) = hecha else {
            continue;
        };
        match r {
            Ok((titulo_pagina, texto)) => {
                let titulo = [titulo_pagina, c.titulo.clone()]
                    .into_iter()
                    .find(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| dominio(&c.url));
                let meta = MetaDocumento {
                    titulo: titulo.clone(),
                    autores: String::new(),
                    anio: None,
                    origen: c.url.clone(),
                    tipo: TipoFuente::Internet,
                };
                let (id, estado) = match almacen.agregar_documento(&meta, &texto)? {
                    Agregado::Nuevo(id) => (id, EstadoPagina::Nueva),
                    Agregado::Duplicado(id) => (id, EstadoPagina::Guardada),
                };
                almacen.guardar_pagina_web(&c.url, Some(id), None)?;
                // Si ya estaba (por ejemplo, la misma tesis de un repositorio), se usa la
                // fuente guardada para no tenerla dos veces en el análisis.
                let fuente = match estado {
                    EstadoPagina::Nueva => None,
                    _ => almacen.texto_de(id)?,
                }
                .unwrap_or_else(|| {
                    (
                        MetaFuente::new(titulo, c.url.clone()).con_tipo(TipoFuente::Internet),
                        texto,
                    )
                });
                anotar(informe, aviso, c, Ok((fuente.0, fuente.1, estado)));
            }
            Err((error, definitivo)) => {
                if definitivo {
                    almacen.guardar_pagina_web(&c.url, None, Some(&error))?;
                }
                anotar(informe, aviso, c, Err(error));
            }
        }
    }
    Ok(())
}

/// Registra una página en el informe y avisa.
fn anotar(
    informe: &mut Informe,
    aviso: &(dyn Fn(Evento) + Sync),
    c: Candidata,
    resultado: std::result::Result<(MetaFuente, String, EstadoPagina), String>,
) {
    match resultado {
        Ok((meta, texto, estado)) => {
            aviso(Evento::Pagina {
                url: c.url.clone(),
                resultado: Ok(meta.titulo.clone()),
            });
            informe.paginas.push(Pagina {
                url: c.url,
                titulo: meta.titulo.clone(),
                frases: c.frases,
                estado,
            });
            informe.fuentes.push((meta, texto));
        }
        Err(error) => {
            aviso(Evento::Pagina {
                url: c.url.clone(),
                resultado: Err(error.clone()),
            });
            informe.paginas.push(Pagina {
                url: c.url,
                titulo: c.titulo,
                frases: c.frases,
                estado: EstadoPagina::Fallo(error),
            });
        }
    }
}

/// Suma al corpus del análisis las fuentes que aún no tiene (por su origen) y dice cuántas.
pub fn ampliar(corpus: &mut Corpus, fuentes: Vec<(MetaFuente, String)>) -> usize {
    let mut origenes: HashSet<String> = corpus
        .fuentes()
        .iter()
        .map(|f| f.meta.origen.clone())
        .collect();
    let nuevas: Vec<(MetaFuente, String)> = fuentes
        .into_iter()
        .filter(|(m, _)| origenes.insert(m.origen.clone()))
        .collect();
    let n = nuevas.len();
    corpus.agregar_textos(nuevas);
    n
}

/// Título y texto de una página o PDF. El error dice si vale la pena anotarlo para no
/// reintentar (robots.txt, verificación anti-robots, sin texto) o fue pasajero.
async fn descargar(
    red: &Red,
    url: &str,
    motor: MotorPdf,
) -> std::result::Result<(String, String), (String, bool)> {
    let url = Url::parse(url).map_err(|e| (e.to_string(), true))?;
    let respuesta = red.obtener(&url, 40).await.map_err(|e| {
        let definitivo = matches!(
            e,
            huella_corpus::Error::Robots(_)
                | huella_corpus::Error::Desafio(_)
                | huella_corpus::Error::MuyGrande(_)
        ) || matches!(e, huella_corpus::Error::Http { estado, .. } if (400..500).contains(&estado) && estado != 429);
        (e.to_string(), definitivo)
    })?;
    let es_pdf = respuesta.es_pdf();
    let (titulo, mut texto) = if es_pdf {
        (
            String::new(),
            texto_pdf(respuesta.cuerpo.clone(), motor).await?,
        )
    } else {
        let (titulo, texto) = html::a_texto(&respuesta.cuerpo);
        (titulo, texto)
    };
    // Página de un repositorio o visor: el texto está en el PDF que enlaza.
    if !es_pdf
        && contar_palabras(&texto) < 300
        && let Some(pdf) = huella_corpus::pdf_en_pagina(&respuesta.texto(), &respuesta.url)
        && let Ok(r) = red.obtener(&pdf, 40).await
        && r.es_pdf()
        && let Ok(t) = texto_pdf(r.cuerpo, motor).await
        && contar_palabras(&t) > contar_palabras(&texto)
    {
        texto = t;
    }
    if contar_palabras(&texto) < 50 {
        return Err((Error::SinTexto.to_string(), true));
    }
    Ok((titulo, texto))
}

async fn texto_pdf(bytes: Vec<u8>, motor: MotorPdf) -> std::result::Result<String, (String, bool)> {
    tokio::task::spawn_blocking(move || huella_texto::leer_pdf(&bytes, motor))
        .await
        .map_err(|e| (e.to_string(), false))?
        .map(|d| d.texto())
        .map_err(|e| (e.to_string(), true))
}

/// La URL sin fragmento, si es de una página con texto.
fn url_util(url: &str) -> Option<String> {
    let mut u = Url::parse(url).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    u.set_fragment(None);
    let host = u.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if SIN_TEXTO
        .iter()
        .any(|s| host == *s || host.ends_with(&format!(".{s}")))
    {
        return None;
    }
    let ruta = u.path().to_ascii_lowercase();
    if [
        ".jpg", ".jpeg", ".png", ".gif", ".mp4", ".mp3", ".zip", ".rar",
    ]
    .iter()
    .any(|e| ruta.ends_with(e))
    {
        return None;
    }
    Some(u.to_string())
}

/// El título o el extracto del resultado comparten con la frase al menos
/// [`PALABRAS_EN_EXTRACTO`] palabras seguidas. Sin extracto se le da el beneficio de la duda.
fn contiene(frase: &[String], resultado: &Resultado) -> bool {
    if resultado.extracto.trim().is_empty() {
        return true;
    }
    let texto: Vec<String> = tokenizar(&format!("{} {}", resultado.titulo, resultado.extracto))
        .into_iter()
        .map(|t| t.texto)
        .collect();
    let n = PALABRAS_EN_EXTRACTO.min(frase.len());
    frase.windows(n).any(|v| texto.windows(n).any(|w| w == v))
}

fn dominio(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.to_owned())
}

fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palabras(t: &str) -> Vec<String> {
        tokenizar(t).into_iter().map(|t| t.texto).collect()
    }

    #[test]
    fn filtra_urls_sin_texto() {
        assert_eq!(
            url_util("https://www.slideshare.net/x/estrategias#p2").as_deref(),
            Some("https://www.slideshare.net/x/estrategias")
        );
        assert!(url_util("https://m.youtube.com/watch?v=1").is_none());
        assert!(url_util("https://x.com/a").is_none());
        assert!(url_util("https://sitio.pe/foto.JPG").is_none());
        assert!(url_util("ftp://sitio.pe/a").is_none());
        assert!(url_util("https://xcom.pe/a").is_some());
    }

    #[test]
    fn el_extracto_debe_compartir_palabras_seguidas() {
        let frase =
            palabras("los estudiantes del distrito rural mostraron dificultades persistentes");
        let r = |extracto: &str| Resultado {
            url: String::new(),
            titulo: "Tesis".into(),
            extracto: extracto.into(),
        };
        assert!(contiene(
            &frase,
            &r("… del Distrito Rural mostraron dificultades …")
        ));
        assert!(!contiene(
            &frase,
            &r("estudiantes rurales con dificultades")
        ));
        assert!(contiene(&frase, &r("")));
    }

    #[test]
    fn ampliar_no_repite_origenes() {
        let mut corpus = Corpus::new(huella_motor::Configuracion::default());
        corpus.agregar_texto(
            MetaFuente::new("a", "https://a.pe"),
            "uno dos tres cuatro cinco",
        );
        let n = ampliar(
            &mut corpus,
            vec![
                (MetaFuente::new("a", "https://a.pe"), "uno".into()),
                (MetaFuente::new("b", "https://b.pe"), "seis siete".into()),
                (MetaFuente::new("b", "https://b.pe"), "seis siete".into()),
            ],
        );
        assert_eq!(n, 1);
        assert_eq!(corpus.len(), 2);
    }
}

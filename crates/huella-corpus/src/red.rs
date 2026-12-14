//! Cliente HTTP educado: un User-Agent que identifica el proyecto, una espera mínima entre
//! peticiones al mismo dominio, `robots.txt`, reintentos con espera y límite de tamaño.
//!
//! Si un sitio responde con una página de verificación anti-robots, no se intenta pasarla:
//! se informa como [`Error::Desafio`] y el registro queda bloqueado.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use texting_robots::Robot;
use tokio::sync::{Mutex, OnceCell};
use tokio::time::Instant;
use url::Url;

use crate::{Error, Result, USER_AGENT};

/// Nombre con el que se buscan reglas propias en `robots.txt`.
const AGENTE_ROBOTS: &str = "Huella";
const REINTENTOS: u32 = 3;

/// Respuesta completa.
#[derive(Debug)]
pub struct Respuesta {
    /// URL final, después de las redirecciones.
    pub url: Url,
    pub tipo: String,
    pub cuerpo: Vec<u8>,
}

impl Respuesta {
    pub fn texto(&self) -> String {
        String::from_utf8_lossy(&self.cuerpo).into_owned()
    }

    pub fn es_pdf(&self) -> bool {
        self.cuerpo.starts_with(b"%PDF") || self.cuerpo.windows(4).take(1024).any(|w| w == b"%PDF")
    }
}

#[derive(Debug)]
struct Dominio {
    proximo: Instant,
    espera: Duration,
}

pub struct Red {
    cliente: reqwest::Client,
    espera: Duration,
    dominios: Mutex<HashMap<String, Dominio>>,
    robots: Mutex<HashMap<String, Arc<OnceCell<Option<Robot>>>>>,
}

impl std::fmt::Debug for Red {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Red")
            .field("espera", &self.espera)
            .finish_non_exhaustive()
    }
}

impl Red {
    /// `espera`: tiempo mínimo entre dos peticiones al mismo dominio (o el `Crawl-delay` de
    /// su `robots.txt`, si es mayor).
    pub fn new(espera: Duration) -> Result<Self> {
        let cliente = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(180))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()?;
        Ok(Self {
            cliente,
            espera,
            dominios: Mutex::new(HashMap::new()),
            robots: Mutex::new(HashMap::new()),
        })
    }

    /// Descarga `url` si `robots.txt` lo permite, con hasta `max_mb` megabytes.
    pub async fn obtener(&self, url: &Url, max_mb: u64) -> Result<Respuesta> {
        self.obtener_con(url, max_mb, &[]).await
    }

    /// Como [`Red::obtener`], con cabeceras adicionales (por ejemplo, una clave de API).
    pub async fn obtener_con(
        &self,
        url: &Url,
        max_mb: u64,
        cabeceras: &[(&str, &str)],
    ) -> Result<Respuesta> {
        let mut actual = url.clone();
        let mut saltos = 0;
        'redireccion: loop {
            let url = &actual;
            if !self.permitido(url).await {
                return Err(Error::Robots(sin_consulta(url)));
            }
            let mut ultimo_error = None;
            for intento in 0..REINTENTOS {
                if intento > 0 {
                    tokio::time::sleep(Duration::from_secs(2u64.pow(intento + 1))).await;
                }
                self.turno(url).await;
                let mut peticion = self.cliente.get(url.clone());
                for (k, v) in cabeceras {
                    peticion = peticion.header(*k, *v);
                }
                let respuesta = match peticion.send().await {
                    Ok(r) => r,
                    Err(e) if e.is_timeout() || e.is_connect() || e.is_request() => {
                        ultimo_error = Some(Error::from(e));
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                };
                let estado = respuesta.status();
                if estado == StatusCode::TOO_MANY_REQUESTS || estado.is_server_error() {
                    if let Some(s) = reintentar_en(&respuesta) {
                        tokio::time::sleep(s.min(Duration::from_secs(120))).await;
                    }
                    ultimo_error = Some(Error::Http {
                        estado: estado.as_u16(),
                        url: sin_consulta(url),
                    });
                    continue;
                }
                let final_ = respuesta.url().clone();
                // reqwest no sigue una redirección cuyo `Location` no es una URL válida (por
                // ejemplo, con bytes Latin-1 sin codificar, como devuelven algunos DSpace).
                if estado.is_redirection() {
                    if let Some(destino) = destino_redireccion(&respuesta, &final_) {
                        saltos += 1;
                        if saltos <= 5 {
                            actual = destino;
                            continue 'redireccion;
                        }
                    }
                }
                if !estado.is_success() {
                    if es_desafio_url(&final_) {
                        return Err(Error::Desafio(dominio_de(url)));
                    }
                    return Err(Error::Http {
                        estado: estado.as_u16(),
                        url: sin_consulta(url),
                    });
                }
                let tipo = respuesta
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let cuerpo = match leer_cuerpo(respuesta, max_mb).await {
                    Ok(c) => c,
                    Err(Error::Red(e)) => {
                        ultimo_error = Some(Error::Red(e));
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let r = Respuesta {
                    url: final_,
                    tipo,
                    cuerpo,
                };
                if es_desafio_url(&r.url) || (r.tipo.contains("html") && es_desafio_html(&r.cuerpo))
                {
                    return Err(Error::Desafio(dominio_de(url)));
                }
                return Ok(r);
            }
            return Err(ultimo_error.unwrap_or_else(|| Error::Red("sin respuesta".into())));
        }
    }

    /// Espera el turno del dominio.
    async fn turno(&self, url: &Url) {
        let host = dominio_de(url);
        let espera = {
            let mut dominios = self.dominios.lock().await;
            let ahora = Instant::now();
            let d = dominios.entry(host).or_insert(Dominio {
                proximo: ahora,
                espera: self.espera,
            });
            let turno = d.proximo.max(ahora);
            d.proximo = turno + d.espera;
            turno - ahora
        };
        if !espera.is_zero() {
            tokio::time::sleep(espera).await;
        }
    }

    async fn permitido(&self, url: &Url) -> bool {
        let host = dominio_de(url);
        let celda = {
            let mut robots = self.robots.lock().await;
            robots.entry(host.clone()).or_default().clone()
        };
        let robot = celda
            .get_or_init(|| async {
                let robot = self.cargar_robots(url).await;
                if let Some(segundos) = robot.as_ref().and_then(|r| r.delay) {
                    let pedido = Duration::from_secs_f32(segundos.clamp(0.0, 60.0));
                    let mut dominios = self.dominios.lock().await;
                    let d = dominios.entry(host).or_insert(Dominio {
                        proximo: Instant::now(),
                        espera: self.espera,
                    });
                    d.espera = d.espera.max(pedido);
                }
                robot
            })
            .await;
        robot.as_ref().is_none_or(|r| r.allowed(url.as_str()))
    }

    /// `robots.txt` del dominio. Si no existe o no se puede leer, todo está permitido.
    async fn cargar_robots(&self, url: &Url) -> Option<Robot> {
        let mut robots = url.clone();
        robots.set_path("/robots.txt");
        robots.set_query(None);
        robots.set_fragment(None);
        self.turno(&robots).await;
        let respuesta = self.cliente.get(robots).send().await.ok()?;
        if !respuesta.status().is_success() {
            return None;
        }
        let cuerpo = leer_cuerpo(respuesta, 1).await.ok()?;
        // Un HTML en lugar de robots.txt (portales que responden 200 a todo) no tiene reglas.
        if cuerpo.trim_ascii_start().starts_with(b"<") {
            return None;
        }
        Robot::new(AGENTE_ROBOTS, &cuerpo).ok()
    }
}

async fn leer_cuerpo(mut respuesta: reqwest::Response, max_mb: u64) -> Result<Vec<u8>> {
    let max = max_mb * 1024 * 1024;
    if respuesta.content_length().is_some_and(|n| n > max) {
        return Err(Error::MuyGrande(max_mb));
    }
    let mut cuerpo = Vec::new();
    while let Some(trozo) = respuesta.chunk().await? {
        cuerpo.extend_from_slice(&trozo);
        if cuerpo.len() as u64 > max {
            return Err(Error::MuyGrande(max_mb));
        }
    }
    Ok(cuerpo)
}

/// Destino de una redirección, codificando los bytes que no son ASCII.
fn destino_redireccion(respuesta: &reqwest::Response, base: &Url) -> Option<Url> {
    let crudo = respuesta
        .headers()
        .get(reqwest::header::LOCATION)?
        .as_bytes();
    base.join(&codificar_bytes(crudo)).ok()
}

fn codificar_bytes(crudo: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(crudo.len());
    for &b in crudo {
        if b.is_ascii_graphic() {
            s.push(char::from(b));
        } else {
            let _ = write!(s, "%{b:02X}");
        }
    }
    s
}

fn reintentar_en(respuesta: &reqwest::Response) -> Option<Duration> {
    respuesta
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
        .map(Duration::from_secs)
}

pub fn dominio_de(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_ascii_lowercase()
}

/// La URL sin la consulta, para mensajes (la consulta puede llevar una clave).
fn sin_consulta(url: &Url) -> String {
    let mut u = url.clone();
    u.set_query(None);
    u.to_string()
}

fn es_desafio_url(url: &Url) -> bool {
    let ruta = url.path().to_ascii_lowercase();
    ruta.starts_with("/challenge") || ruta.contains("/cdn-cgi/challenge")
}

fn es_desafio_html(cuerpo: &[u8]) -> bool {
    let inicio = String::from_utf8_lossy(&cuerpo[..cuerpo.len().min(8192)]).to_ascii_lowercase();
    inicio.contains("<title>just a moment")
        || inicio.contains("<title>bot detection")
        || inicio.contains("cf-browser-verification")
        || inicio.contains("<title>attention required")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_desafios() {
        assert!(es_desafio_html(
            b"<!DOCTYPE html><html><head><title>Just a moment...</title>"
        ));
        assert!(es_desafio_html(b"<html><title>Bot Detection</title>"));
        assert!(!es_desafio_html(b"<html><title>Repositorio</title>"));
        assert!(es_desafio_url(
            &Url::parse("https://repo.edu.pe/challenge?next=%2Fhandle").unwrap()
        ));
    }

    #[test]
    fn codifica_location_latin1() {
        assert_eq!(
            codificar_bytes(b"/bitstream/handle/1/Rodr\xEDguez.pdf?sequence=1"),
            "/bitstream/handle/1/Rodr%EDguez.pdf?sequence=1"
        );
    }

    #[tokio::test]
    async fn espera_entre_peticiones_al_mismo_dominio() {
        let red = Red::new(Duration::from_millis(200)).unwrap();
        let url = Url::parse("https://ejemplo.org/a").unwrap();
        let otro = Url::parse("https://otro.org/a").unwrap();
        let inicio = Instant::now();
        red.turno(&url).await;
        red.turno(&otro).await;
        assert!(inicio.elapsed() < Duration::from_millis(100));
        red.turno(&url).await;
        red.turno(&url).await;
        assert!(inicio.elapsed() >= Duration::from_millis(400));
    }
}

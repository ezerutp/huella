//! Cliente de la API JSON de [SearXNG](https://docs.searxng.org/), un metabuscador libre que
//! cada quien levanta en su equipo. La instancia necesita `json` en `search.formats` de su
//! `settings.yml` (ver `herramientas/searxng/`).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::{Error, Result};

/// Un resultado de búsqueda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resultado {
    pub url: String,
    #[serde(default)]
    pub titulo: String,
    /// Fragmento de la página que muestra el buscador.
    #[serde(default)]
    pub extracto: String,
}

#[derive(Deserialize)]
struct Respuesta {
    #[serde(default)]
    results: Vec<ResultadoCrudo>,
    /// Buscadores que no respondieron (bloqueo, CAPTCHA, tiempo agotado).
    #[serde(default)]
    unresponsive_engines: Vec<serde_json::Value>,
}

/// Resultados de una búsqueda.
#[derive(Debug, Clone, Default)]
pub struct Busqueda {
    pub resultados: Vec<Resultado>,
    /// Buscadores de la instancia que fallaron: una búsqueda vacía con fallos no es una
    /// respuesta definitiva.
    pub fallidos: usize,
}

#[derive(Deserialize)]
struct ResultadoCrudo {
    url: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
}

/// Una instancia de SearXNG.
#[derive(Debug, Clone)]
pub struct SearXng {
    cliente: reqwest::Client,
    busqueda: Url,
}

impl SearXng {
    /// `base`: dirección de la instancia, por ejemplo `http://localhost:8888`.
    pub fn new(base: &str) -> Result<Self> {
        let mut base = Url::parse(base.trim()).map_err(|e| {
            Error::Configuracion(format!("dirección de SearXNG no válida ({base}): {e}"))
        })?;
        if !base.path().ends_with('/') {
            let ruta = format!("{}/", base.path());
            base.set_path(&ruta);
        }
        let busqueda = base
            .join("search")
            .map_err(|e| Error::Configuracion(e.to_string()))?;
        let cliente = reqwest::Client::builder()
            .user_agent(huella_corpus::USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| Error::Red(e.without_url().to_string()))?;
        Ok(Self { cliente, busqueda })
    }

    /// Busca `consulta` (para una frase exacta, entre comillas).
    pub async fn buscar(&self, consulta: &str) -> Result<Busqueda> {
        let mut url = self.busqueda.clone();
        url.query_pairs_mut()
            .append_pair("q", consulta)
            .append_pair("format", "json")
            .append_pair("language", "all")
            .append_pair("safesearch", "0")
            .append_pair("pageno", "1");
        let respuesta = self.cliente.get(url).send().await.map_err(|e| {
            if e.is_connect() || e.is_timeout() {
                Error::SinBuscador(format!(
                    "no responde SearXNG en {}",
                    self.busqueda.origin().ascii_serialization()
                ))
            } else {
                Error::Red(e.without_url().to_string())
            }
        })?;
        let estado = respuesta.status();
        if estado == reqwest::StatusCode::FORBIDDEN {
            return Err(Error::SinBuscador(
                "SearXNG no tiene activado el formato JSON (agrega `json` a search.formats en \
                 su settings.yml)"
                    .into(),
            ));
        }
        if estado == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::Limite);
        }
        if !estado.is_success() {
            return Err(Error::Red(format!(
                "SearXNG respondió HTTP {}",
                estado.as_u16()
            )));
        }
        let cuerpo: Respuesta = respuesta.json().await.map_err(|e| {
            Error::Red(format!(
                "respuesta de SearXNG no válida: {}",
                e.without_url()
            ))
        })?;
        let resultados = cuerpo
            .results
            .into_iter()
            .filter_map(|r| {
                Some(Resultado {
                    url: r.url?,
                    titulo: r.title,
                    extracto: r.content,
                })
            })
            .collect();
        Ok(Busqueda {
            resultados,
            fallidos: cuerpo.unresponsive_engines.len(),
        })
    }

    /// Comprueba que la instancia responde en JSON.
    pub async fn probar(&self) -> Result<usize> {
        self.buscar("\"comprensión lectora\"")
            .await
            .map(|r| r.resultados.len())
    }
}

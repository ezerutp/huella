//! Cliente de chat compatible con la API de OpenAI (DeepSeek, OpenAI, Ollama, llama.cpp…).

use std::time::Duration;

use serde_json::{Value, json};

use crate::{Error, Result};

/// URL de la API de DeepSeek.
pub const URL_DEEPSEEK: &str = "https://api.deepseek.com";
/// Modelo por defecto.
pub const MODELO_DEEPSEEK: &str = "deepseek-chat";

/// Tokens usados en las consultas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uso {
    pub entrada: u64,
    pub salida: u64,
}

/// Conexión con un proveedor.
#[derive(Clone)]
pub struct Cliente {
    http: reqwest::Client,
    url: String,
    modelo: String,
    clave: String,
}

impl std::fmt::Debug for Cliente {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // La clave no se muestra nunca.
        f.debug_struct("Cliente")
            .field("url", &self.url)
            .field("modelo", &self.modelo)
            .finish_non_exhaustive()
    }
}

impl Cliente {
    /// `url` es la base de la API (sin `/chat/completions`). La clave puede ir vacía para un
    /// servidor local.
    pub fn new(url: &str, modelo: &str, clave: &str) -> Result<Self> {
        let url = url.trim().trim_end_matches('/').to_owned();
        if clave.trim().is_empty() && !es_local(&url) {
            return Err(Error::SinClave);
        }
        let http = reqwest::Client::builder()
            .user_agent(concat!(
                "Huella/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/ezerutp/huella)"
            ))
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(|e| Error::Red(e.to_string()))?;
        Ok(Self {
            http,
            url,
            modelo: modelo.trim().to_owned(),
            clave: clave.trim().to_owned(),
        })
    }

    /// Con `HUELLA_IA_URL`, `HUELLA_IA_MODELO` y la clave de `HUELLA_IA_CLAVE` o
    /// `DEEPSEEK_API_KEY`; lo que falte, de DeepSeek.
    pub fn desde_entorno() -> Result<Self> {
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.trim().is_empty());
        let clave = var("HUELLA_IA_CLAVE")
            .or_else(|| var("DEEPSEEK_API_KEY"))
            .unwrap_or_default();
        Self::new(
            &var("HUELLA_IA_URL").unwrap_or_else(|| URL_DEEPSEEK.to_owned()),
            &var("HUELLA_IA_MODELO").unwrap_or_else(|| MODELO_DEEPSEEK.to_owned()),
            &clave,
        )
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn modelo(&self) -> &str {
        &self.modelo
    }

    /// Envía un mensaje de sistema y uno de usuario, y devuelve la respuesta como JSON.
    pub async fn json(&self, sistema: &str, usuario: &str) -> Result<(Value, Uso)> {
        let cuerpo = json!({
            "model": self.modelo,
            "messages": [
                {"role": "system", "content": sistema},
                {"role": "user", "content": usuario},
            ],
            "temperature": 0,
            "response_format": {"type": "json_object"},
        });
        let mut pedido = self
            .http
            .post(format!("{}/chat/completions", self.url))
            .json(&cuerpo);
        if !self.clave.is_empty() {
            pedido = pedido.bearer_auth(&self.clave);
        }
        let respuesta = pedido.send().await.map_err(|e| Error::Red(e.to_string()))?;
        let estado = respuesta.status().as_u16();
        let texto = respuesta
            .text()
            .await
            .map_err(|e| Error::Red(e.to_string()))?;
        match estado {
            200..=299 => {}
            401 | 403 => return Err(Error::ClaveInvalida),
            402 => return Err(Error::SinSaldo),
            429 => return Err(Error::Limite),
            _ => return Err(Error::Api(estado, mensaje_de_error(&texto))),
        }
        let valor: Value =
            serde_json::from_str(&texto).map_err(|e| Error::Respuesta(e.to_string()))?;
        let contenido = valor["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| Error::Respuesta("sin contenido".to_owned()))?;
        let uso = Uso {
            entrada: valor["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            salida: valor["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        };
        let json = serde_json::from_str(sin_cercas(contenido))
            .map_err(|e| Error::Respuesta(format!("{e}")))?;
        Ok((json, uso))
    }

    /// Prueba la conexión y la clave con una consulta mínima.
    pub async fn probar(&self) -> Result<()> {
        let (r, _) = self
            .json(
                "Responde solo con JSON.",
                "Devuelve {\"ok\": true} en formato JSON.",
            )
            .await?;
        if r.get("ok").is_some() {
            Ok(())
        } else {
            Err(Error::Respuesta(r.to_string()))
        }
    }
}

fn es_local(url: &str) -> bool {
    let sin_esquema = url.split("://").nth(1).unwrap_or(url);
    ["localhost", "127.0.0.1", "[::1]"]
        .iter()
        .any(|h| sin_esquema.starts_with(h))
}

/// El mensaje de un error de la API, si viene en el formato de OpenAI.
fn mensaje_de_error(texto: &str) -> String {
    serde_json::from_str::<Value>(texto)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| texto.chars().take(200).collect())
}

/// Algunos modelos envuelven el JSON en un bloque de código.
fn sin_cercas(texto: &str) -> &str {
    let t = texto.trim();
    t.strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .and_then(|t| t.strip_suffix("```"))
        .map_or(t, str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_clave_solo_es_opcional_en_local() {
        assert!(matches!(
            Cliente::new(URL_DEEPSEEK, MODELO_DEEPSEEK, " "),
            Err(Error::SinClave)
        ));
        assert!(Cliente::new("http://localhost:11434/v1", "qwen", "").is_ok());
    }

    #[test]
    fn quita_cercas_de_codigo() {
        assert_eq!(sin_cercas("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(sin_cercas(" {\"a\":1} "), "{\"a\":1}");
    }

    #[test]
    fn la_clave_no_aparece_al_depurar() {
        let c = Cliente::new(URL_DEEPSEEK, MODELO_DEEPSEEK, "sk-secreta").unwrap();
        assert!(!format!("{c:?}").contains("secreta"));
    }
}

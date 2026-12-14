//! Paráfrasis de punta a punta contra un servidor falso compatible con OpenAI.

use std::ops::Range;

use huella_ia::parafrasis::{self, EnMemoria, Opciones};
use huella_ia::{Cliente, Error};
use huella_motor::{Configuracion, Corpus, MetaFuente};
use huella_texto::Documento;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Responde cada pedido con `estado` y, si es 200, marca como paráfrasis el par con id 0.
async fn servidor(estado: u16) -> String {
    let escucha = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = escucha.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = escucha.accept().await else {
                return;
            };
            let mut buf = vec![0; 1 << 16];
            let mut leidos = 0;
            // Lee cabeceras y cuerpo (Content-Length).
            loop {
                let n = s.read(&mut buf[leidos..]).await.unwrap();
                leidos += n;
                let texto = String::from_utf8_lossy(&buf[..leidos]).to_string();
                if let Some(fin) = texto.find("\r\n\r\n") {
                    let largo = texto
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if leidos >= fin + 4 + largo || n == 0 {
                        break;
                    }
                }
            }
            let contenido = serde_json::json!({"resultados": [
                {"id": 0, "parafrasis": true, "confianza": 0.92, "motivo": "misma definición"},
                {"id": 1, "parafrasis": false, "confianza": 0.8, "motivo": "solo el tema"},
            ]})
            .to_string();
            let cuerpo = if estado == 200 {
                serde_json::json!({
                    "choices": [{"message": {"content": contenido}}],
                    "usage": {"prompt_tokens": 100, "completion_tokens": 20},
                })
                .to_string()
            } else {
                r#"{"error":{"message":"Insufficient Balance"}}"#.to_owned()
            };
            let r = format!(
                "HTTP/1.1 {estado} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
            s.write_all(r.as_bytes()).await.unwrap();
        }
    });
    format!("http://127.0.0.1:{}/v1", dir.port())
}

const FUENTE: &str = "La comprensión lectora es un proceso interactivo en el que el lector \
    construye una representación del significado del texto, relacionando la información \
    nueva con sus conocimientos previos, sus propósitos de lectura y el contexto en que lee \
    cada día en la escuela.";
const PROPIO: &str = "Entender lo que se lee es una actividad interactiva: el lector elabora \
    una representación del significado del texto al vincular la información nueva con sus \
    conocimientos previos, con sus propósitos de lectura y con el contexto escolar.";

fn caso() -> (Documento, Corpus) {
    let documento = huella_texto::leer_texto(&format!("{PROPIO}\n"));
    let mut corpus = Corpus::new(Configuracion::default());
    corpus.agregar_texto(MetaFuente::new("Tesis", "repo/1"), FUENTE);
    (documento, corpus)
}

#[tokio::test]
async fn marca_la_parafrasis_que_confirma_el_modelo() {
    let (documento, corpus) = caso();
    let analisis = corpus.analizar(&documento);
    let opciones = Opciones::default();
    let pares = parafrasis::preparar(
        &documento,
        &analisis,
        &mut EnMemoria::new(&corpus),
        &opciones,
    );
    assert_eq!(pares.len(), 1, "un candidato por palabras compartidas");
    assert!(pares[0].palabras() > 50);

    let cliente = Cliente::new(&servidor(200).await, "falso", "").unwrap();
    let informe = parafrasis::consultar(&cliente, &pares, &opciones, &|_| {})
        .await
        .unwrap();
    assert_eq!(informe.consultas, 1);
    assert_eq!(informe.uso.entrada, 100);
    assert_eq!(informe.parafrasis.len(), 1);
    let p = &informe.parafrasis[0];
    let rango: Range<usize> = p.rango.clone();
    assert!(documento.bloques[p.bloque as usize].texto[rango].starts_with("Entender"));
    assert_eq!(p.fuente.titulo, "Tesis");
    assert_eq!(p.motivo, "misma definición");
}

#[tokio::test]
async fn sin_saldo_es_un_error() {
    let (documento, corpus) = caso();
    let analisis = corpus.analizar(&documento);
    let pares = parafrasis::preparar(
        &documento,
        &analisis,
        &mut EnMemoria::new(&corpus),
        &Opciones::default(),
    );
    let cliente = Cliente::new(&servidor(402).await, "falso", "").unwrap();
    let r = parafrasis::consultar(&cliente, &pares, &Opciones::default(), &|_| {}).await;
    assert!(matches!(r, Err(Error::SinSaldo)));
}

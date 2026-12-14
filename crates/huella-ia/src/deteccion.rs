//! Detección de escritura con IA: un modelo de lenguaje estima, párrafo por párrafo, si el
//! texto lo generó una IA.
//!
//! [`preparar`] elige sin red los párrafos que se evalúan (los del cuerpo con suficientes
//! palabras; no títulos, citas en bloque, notas, carátula, bibliografía ni anexos), para
//! mostrar antes qué se envía y pedir permiso. [`consultar`] los manda por lotes. Es un
//! indicador aparte y puede equivocarse.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use huella_reporte::Proyecto;
use huella_reporte::deteccion::{DeteccionIa, ParrafoIa};
use huella_texto::{Clase, Region, contar_palabras};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::{Cliente, Error, Result, Uso};

/// Instrucciones para estimar si un párrafo se escribió con IA.
pub const PROMPT_DETECTAR: &str = include_str!("../prompts/detectar_ia.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opciones {
    /// Los párrafos más cortos no se evalúan: con pocas palabras no hay señales.
    pub min_palabras: usize,
    /// Párrafos por consulta.
    pub por_consulta: usize,
    /// Consultas a la vez.
    pub simultaneas: usize,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            min_palabras: 30,
            por_consulta: 8,
            simultaneas: 3,
        }
    }
}

/// Un párrafo que se envía.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parrafo {
    pub bloque: usize,
    pub seccion: String,
    pub texto: String,
}

/// Lo que se envía.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Envio {
    pub parrafos: Vec<Parrafo>,
}

impl Envio {
    pub fn palabras(&self) -> usize {
        self.parrafos
            .iter()
            .map(|p| contar_palabras(&p.texto))
            .sum()
    }
}

/// Consultas hechas y total, para mostrar el avance.
#[derive(Debug, Clone, Copy)]
pub struct Avance {
    pub hechas: usize,
    pub total: usize,
}

/// Elige los párrafos del cuerpo que se evalúan.
pub fn preparar(proyecto: &Proyecto, opciones: &Opciones) -> Envio {
    let mut seccion = String::new();
    let mut parrafos = Vec::new();
    for (i, b) in proyecto.documento.bloques.iter().enumerate() {
        if let Clase::Titulo { .. } = b.clase {
            seccion.clone_from(&b.texto);
            continue;
        }
        let evaluable = matches!(b.clase, Clase::Parrafo | Clase::ElementoDeLista)
            && b.region == Region::Cuerpo
            && contar_palabras(&b.texto) >= opciones.min_palabras;
        if evaluable {
            parrafos.push(Parrafo {
                bloque: i,
                seccion: seccion.clone(),
                texto: b.texto.clone(),
            });
        }
    }
    Envio { parrafos }
}

/// Pide la estimación de cada párrafo. Si fallan algunas consultas, devuelve lo que se pudo
/// y el error.
pub async fn consultar(
    cliente: &Cliente,
    envio: &Envio,
    opciones: &Opciones,
    aviso: &(dyn Fn(Avance) + Sync),
) -> Result<(DeteccionIa, Uso, Option<String>)> {
    let tamano = opciones.por_consulta.max(1);
    let lotes: Vec<String> = envio
        .parrafos
        .chunks(tamano)
        .enumerate()
        .map(|(n, lote)| {
            let items: Vec<Value> = lote
                .iter()
                .enumerate()
                .map(|(i, p)| json!({ "id": n * tamano + i, "seccion": p.seccion, "texto": p.texto }))
                .collect();
            json!({ "parrafos": items }).to_string()
        })
        .collect();
    let total = lotes.len();
    aviso(Avance { hechas: 0, total });

    let mut uso = Uso::default();
    let mut respuestas: HashMap<usize, (f32, String)> = HashMap::new();
    let mut error = None;
    let mut tareas = JoinSet::new();
    let mut cola = lotes.into_iter();
    let lanzar = |tareas: &mut JoinSet<_>, usuario: String| {
        let cliente = cliente.clone();
        tareas.spawn(async move { cliente.json(PROMPT_DETECTAR, &usuario).await });
    };
    for l in cola.by_ref().take(opciones.simultaneas.max(1)) {
        lanzar(&mut tareas, l);
    }
    let mut hechas = 0;
    while let Some(hecha) = tareas.join_next().await {
        hechas += 1;
        aviso(Avance { hechas, total });
        match hecha.map_err(|e| Error::Respuesta(e.to_string()))? {
            Ok((valor, u)) => {
                uso.entrada += u.entrada;
                uso.salida += u.salida;
                respuestas.extend(leer_respuesta(&valor));
            }
            Err(e) => {
                // Si la primera ya falla por la clave o el saldo, no hay nada que mostrar.
                if e.es_definitivo() && respuestas.is_empty() {
                    tareas.abort_all();
                    return Err(e);
                }
                let parar = e.es_definitivo() || matches!(e, Error::Limite);
                error = Some(e.to_string());
                if parar {
                    tareas.abort_all();
                    break;
                }
            }
        }
        if let Some(l) = cola.next() {
            lanzar(&mut tareas, l);
        }
    }
    if respuestas.is_empty()
        && let Some(e) = error
    {
        return Err(Error::Respuesta(e));
    }

    let parrafos = envio
        .parrafos
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let (probabilidad, motivo) = respuestas.remove(&i)?;
            Some(ParrafoIa {
                bloque: u32::try_from(p.bloque).ok()?,
                probabilidad,
                motivo,
            })
        })
        .collect();
    let creado = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Ok((
        DeteccionIa {
            modelo: cliente.modelo().to_owned(),
            creado,
            parrafos,
        },
        uso,
        error,
    ))
}

/// Lee `{"parrafos": [{"id", "probabilidad", "motivo"}]}`, tolerando campos raros: una
/// probabilidad en porcentaje se pasa a 0–1 y una fuera de rango se descarta.
fn leer_respuesta(valor: &Value) -> Vec<(usize, (f32, String))> {
    let Some(lista) = valor.get("parrafos").and_then(Value::as_array) else {
        return Vec::new();
    };
    lista
        .iter()
        .filter_map(|p| {
            let id = p.get("id").and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })?;
            let mut prob = p.get("probabilidad").and_then(|v| {
                v.as_f64().or_else(|| {
                    v.as_str()
                        .and_then(|s| s.trim().replace(',', ".").parse().ok())
                })
            })?;
            if prob > 1.0 && prob <= 100.0 {
                prob /= 100.0;
            }
            if !(0.0..=1.0).contains(&prob) {
                return None;
            }
            let motivo = p
                .get("motivo")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_owned();
            #[allow(clippy::cast_possible_truncation)]
            Some((usize::try_from(id).ok()?, (prob as f32, motivo)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_respuestas_tolerando_campos_raros() {
        let v = json!({"parrafos": [
            {"id": 0, "probabilidad": 0.8, "motivo": " Conectores. "},
            {"id": "1", "probabilidad": "0,3"},
            {"id": 2, "probabilidad": 75},
            {"id": 3, "probabilidad": 300},
            {"probabilidad": 0.5},
        ]});
        let mut r = leer_respuesta(&v);
        r.sort_by_key(|(i, _)| *i);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0], (0, (0.8, "Conectores.".to_owned())));
        assert!((r[1].1.0 - 0.3).abs() < 1e-6);
        assert!((r[2].1.0 - 0.75).abs() < 1e-6);
        assert_eq!(leer_respuesta(&json!({"otra": 1})).len(), 0);
    }
}

//! Asistente IA: explica el reporte por secciones y orienta la revisión de cada fragmento.
//!
//! [`preparar`] arma, sin red, lo que se va a enviar (para mostrarlo antes y pedir permiso):
//! la tabla de secciones y los fragmentos que coinciden, con el texto de su fuente. Nunca el
//! documento completo. [`consultar`] hace las consultas y valida las respuestas: una idea
//! larga se corta y una que copia el texto se descarta, porque el asistente orienta y no
//! escribe por el estudiante.

use std::collections::HashMap;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use huella_reporte::Proyecto;
use huella_reporte::asistente::{
    Asistente, Explicacion, Peso, SeccionExplicada, Sugerencia, TipoCoincidencia,
};
use huella_reporte::vista::Vista;
use huella_texto::Clase;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::{Cliente, Error, Result, Uso};

/// Instrucciones para explicar el reporte.
pub const PROMPT_EXPLICAR: &str = include_str!("../prompts/explicar.md");
/// Instrucciones para orientar cada fragmento.
pub const PROMPT_SUGERIR: &str = include_str!("../prompts/sugerir.md");

/// Palabras como mucho de una idea: más ya sería redactar por el estudiante.
const MAX_IDEA: usize = 25;
/// Palabras seguidas en común con el texto o la fuente a partir de las cuales una idea se
/// considera copiada.
const COPIA: usize = 6;
/// Palabras entre dos tramos para considerarlos un solo fragmento.
const HUECO: usize = 3;
/// Palabras de cada muestra que se envía para explicar.
const PALABRAS_MUESTRA: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opciones {
    /// Fragmentos que se consultan como mucho (los más largos).
    pub max_fragmentos: usize,
    /// Los fragmentos más cortos no se consultan.
    pub min_palabras: usize,
    /// Fragmentos por consulta.
    pub por_consulta: usize,
    /// Consultas a la vez.
    pub simultaneas: usize,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            max_fragmentos: 30,
            min_palabras: 8,
            por_consulta: 6,
            simultaneas: 3,
        }
    }
}

/// Un fragmento que coincide, tal como se envía.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragmento {
    pub documento: Range<usize>,
    pub seccion: String,
    pub pagina: u32,
    pub texto: String,
    pub fuente: String,
    pub texto_fuente: String,
}

/// Una sección, tal como se envía.
#[derive(Debug, Clone, PartialEq)]
pub struct Seccion {
    pub titulo: String,
    pub pagina: u32,
    pub palabras: usize,
    /// Parte de la sección que coincide, de 0 a 100.
    pub porcentaje: f64,
    /// Puntos del índice que aporta la sección (sus palabras que coinciden sobre el total del
    /// documento).
    pub aporte: f64,
}

/// Todo lo que se va a enviar.
#[derive(Debug, Clone, PartialEq)]
pub struct Envio {
    pub indice: f64,
    pub secciones: Vec<Seccion>,
    pub fragmentos: Vec<Fragmento>,
}

impl Envio {
    /// Palabras que se envían en total (fragmentos y sus fuentes).
    pub fn palabras(&self) -> usize {
        self.fragmentos
            .iter()
            .map(|f| f.texto.split_whitespace().count() + f.texto_fuente.split_whitespace().count())
            .sum()
    }
}

/// Avance: consultas hechas de un total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Avance {
    pub hechas: usize,
    pub total: usize,
}

/// Arma lo que se enviaría, con las exclusiones del proyecto. No usa la red.
pub fn preparar(proyecto: &Proyecto, opciones: &Opciones) -> Envio {
    let vista = Vista::new(proyecto);
    // Sección de cada bloque: la del último título de nivel 1 o 2.
    let mut seccion_de_bloque = Vec::with_capacity(proyecto.documento.bloques.len());
    let mut actual = "Inicio".to_owned();
    for b in &proyecto.documento.bloques {
        if matches!(b.clase, Clase::Titulo { nivel } if nivel <= 2) {
            actual.clone_from(&b.texto);
        }
        seccion_de_bloque.push(actual.clone());
    }
    let total = vista.resultado.palabras_totales;
    let secciones = vista
        .secciones()
        .into_iter()
        .map(|s| Seccion {
            porcentaje: s.porcentaje(),
            aporte: huella_reporte::vista::porcentaje(s.coincidentes, total),
            titulo: s.titulo,
            pagina: s.pagina,
            palabras: s.palabras,
        })
        .collect();

    // Los tramos seguidos del mismo párrafo (aunque sean de fuentes distintas) forman un
    // solo fragmento: así el modelo ve la frase completa.
    let palabras = &proyecto.analisis.palabras;
    let tramos = &vista.resultado.tramos;
    let mut orden: Vec<usize> = (0..tramos.len()).collect();
    orden.sort_by_key(|&t| tramos[t].documento.start);
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for t in orden {
        let bloque = |t: usize| palabras.get(tramos[t].documento.start).map(|p| p.bloque);
        if let Some(g) = grupos.last_mut()
            && let Some(&u) = g.last()
            && bloque(u) == bloque(t)
            && tramos[t].documento.start <= tramos[u].documento.end + HUECO
        {
            g.push(t);
        } else {
            grupos.push(vec![t]);
        }
    }
    let largo = |g: &Vec<usize>| {
        let inicio = tramos[g[0]].documento.start;
        let fin = g
            .iter()
            .map(|&t| tramos[t].documento.end)
            .max()
            .unwrap_or(inicio);
        fin - inicio
    };
    grupos.retain(|g| largo(g) >= opciones.min_palabras);
    grupos.sort_by_key(|g| std::cmp::Reverse(largo(g)));
    grupos.truncate(opciones.max_fragmentos);
    grupos.sort_by_key(|g| tramos[g[0]].documento.start);

    let fragmentos = grupos
        .into_iter()
        .filter_map(|g| {
            let inicio = tramos[g[0]].documento.start;
            let fin = g.iter().map(|&t| tramos[t].documento.end).max()?;
            let (primera, ultima) = (palabras.get(inicio)?, palabras.get(fin - 1)?);
            let bloque = primera.bloque as usize;
            let b = proyecto.documento.bloques.get(bloque)?;
            let texto = b
                .texto
                .get(primera.rango.start..ultima.rango.end)?
                .to_owned();
            // La fuente que más aporta da el título; los textos de todas se envían.
            let principal = *g.iter().max_by_key(|&&t| tramos[t].palabras)?;
            let mut textos_fuente: Vec<String> = Vec::new();
            for &t in &g {
                if let Some(f) = proyecto.fragmento(tramos[t].fuente, &tramos[t].en_fuente)
                    && !textos_fuente.contains(&f.texto)
                {
                    textos_fuente.push(f.texto.clone());
                }
            }
            Some(Fragmento {
                documento: inicio..fin,
                seccion: seccion_de_bloque.get(bloque).cloned().unwrap_or_default(),
                pagina: b.pagina,
                texto,
                fuente: vista.titulo_fuente(tramos[principal].fuente).to_owned(),
                texto_fuente: textos_fuente.join(" … "),
            })
        })
        .collect();
    Envio {
        indice: vista.resultado.porcentaje(),
        secciones,
        fragmentos,
    }
}

/// Pide la explicación y las sugerencias.
pub async fn consultar(
    cliente: &Cliente,
    envio: &Envio,
    opciones: &Opciones,
    aviso: &(dyn Fn(Avance) + Sync),
) -> Result<(Asistente, Uso, Option<String>)> {
    let lotes: Vec<String> = envio
        .fragmentos
        .chunks(opciones.por_consulta.max(1))
        .enumerate()
        .map(|(n, lote)| {
            let base = n * opciones.por_consulta.max(1);
            let items: Vec<Value> = lote
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    json!({
                        "id": base + i,
                        "seccion": f.seccion,
                        "texto": f.texto,
                        "fuente": f.fuente,
                        "texto_fuente": f.texto_fuente,
                    })
                })
                .collect();
            json!({ "fragmentos": items }).to_string()
        })
        .collect();
    let total = lotes.len() + 1;
    aviso(Avance { hechas: 0, total });

    // Primero la explicación: si la clave o el saldo fallan, se sabe enseguida.
    let (valor, mut uso) = cliente
        .json(PROMPT_EXPLICAR, &entrada_explicar(envio))
        .await?;
    let explicacion = leer_explicacion(&valor, envio);
    let mut hechas = 1;
    aviso(Avance { hechas, total });

    let mut respuestas: HashMap<usize, (TipoCoincidencia, String, String, String)> = HashMap::new();
    let mut error = None;
    let mut tareas = JoinSet::new();
    let mut cola = lotes.into_iter();
    let lanzar = |tareas: &mut JoinSet<_>, usuario: String| {
        let cliente = cliente.clone();
        tareas.spawn(async move { cliente.json(PROMPT_SUGERIR, &usuario).await });
    };
    for l in cola.by_ref().take(opciones.simultaneas.max(1)) {
        lanzar(&mut tareas, l);
    }
    while let Some(hecha) = tareas.join_next().await {
        hechas += 1;
        aviso(Avance { hechas, total });
        match hecha.map_err(|e| Error::Respuesta(e.to_string()))? {
            Ok((valor, u)) => {
                uso.entrada += u.entrada;
                uso.salida += u.salida;
                respuestas.extend(leer_sugerencias(&valor));
            }
            Err(e) => {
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

    let sugerencias = envio
        .fragmentos
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let (tipo, por_que, que_cambiar, idea) = respuestas.remove(&i)?;
            Some(Sugerencia {
                documento: f.documento.clone(),
                seccion: f.seccion.clone(),
                pagina: f.pagina,
                texto: f.texto.clone(),
                fuente: f.fuente.clone(),
                tipo,
                por_que,
                que_cambiar,
                idea: validar_idea(&idea, &f.texto, &f.texto_fuente),
            })
        })
        .collect();
    let creado = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Ok((
        Asistente {
            modelo: cliente.modelo().to_owned(),
            creado,
            explicacion,
            sugerencias,
        },
        uso,
        error,
    ))
}

/// La tabla de secciones y algunas muestras cortas de cada una.
fn entrada_explicar(envio: &Envio) -> String {
    let secciones: Vec<Value> = envio
        .secciones
        .iter()
        .map(|s| {
            json!({
                "titulo": s.titulo,
                "pagina": s.pagina,
                "palabras": s.palabras,
                "porcentaje": (s.porcentaje * 10.0).round() / 10.0,
                "aporte": (s.aporte * 10.0).round() / 10.0,
            })
        })
        .collect();
    let mut por_seccion: HashMap<&str, usize> = HashMap::new();
    let muestras: Vec<Value> = envio
        .fragmentos
        .iter()
        .filter(|f| {
            let n = por_seccion.entry(&f.seccion).or_default();
            *n += 1;
            *n <= 2
        })
        .map(|f| {
            let corto: Vec<&str> = f.texto.split_whitespace().take(PALABRAS_MUESTRA).collect();
            json!({"seccion": f.seccion, "texto": corto.join(" "), "fuente": f.fuente})
        })
        .collect();
    json!({
        "indice": (envio.indice * 10.0).round() / 10.0,
        "limite": 25,
        "secciones": secciones,
        "muestras": muestras,
    })
    .to_string()
}

fn texto(v: &Value, campo: &str) -> String {
    v.get(campo)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn leer_explicacion(v: &Value, envio: &Envio) -> Explicacion {
    let secciones = v
        .get("secciones")
        .and_then(Value::as_array)
        .map(|lista| {
            lista
                .iter()
                .filter_map(|s| {
                    let titulo = texto(s, "titulo");
                    // Solo secciones que existen en el documento.
                    if !envio.secciones.iter().any(|x| x.titulo == titulo) {
                        return None;
                    }
                    let peso = match texto(s, "peso").to_lowercase().as_str() {
                        "alto" => Peso::Alto,
                        "medio" => Peso::Medio,
                        _ => Peso::Bajo,
                    };
                    Some(SeccionExplicada {
                        titulo,
                        peso,
                        comentario: texto(s, "comentario"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let prioridades = v
        .get("prioridades")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .take(6)
                .collect()
        })
        .unwrap_or_default();
    Explicacion {
        resumen: texto(v, "resumen"),
        secciones,
        prioridades,
    }
}

fn leer_sugerencias(v: &Value) -> Vec<(usize, (TipoCoincidencia, String, String, String))> {
    v.get("sugerencias")
        .and_then(Value::as_array)
        .map(|lista| {
            lista
                .iter()
                .filter_map(|s| {
                    let id = usize::try_from(s.get("id")?.as_u64()?).ok()?;
                    let tipo = match texto(s, "tipo").as_str() {
                        "frase_tecnica" => TipoCoincidencia::FraseTecnica,
                        "definicion" => TipoCoincidencia::Definicion,
                        "cita" => TipoCoincidencia::Cita,
                        "dato" => TipoCoincidencia::Dato,
                        "parrafo" => TipoCoincidencia::Parrafo,
                        _ => TipoCoincidencia::Otro,
                    };
                    Some((
                        id,
                        (
                            tipo,
                            texto(s, "por_que"),
                            texto(s, "que_cambiar"),
                            texto(s, "idea"),
                        ),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Palabras normalizadas, para comparar sin mayúsculas, tildes ni puntuación.
fn normalizadas(t: &str) -> Vec<String> {
    huella_texto::tokenizar(t)
        .into_iter()
        .map(|t| t.texto)
        .collect()
}

/// Si `a` tiene `n` palabras seguidas que también están seguidas en `b`.
fn comparte_seguidas(a: &[String], b: &[String], n: usize) -> bool {
    if a.len() < n || b.len() < n {
        return false;
    }
    let ventanas: std::collections::HashSet<&[String]> = b.windows(n).collect();
    a.windows(n).any(|w| ventanas.contains(w))
}

/// Una idea es una pista corta: si copia el texto o la fuente se descarta, y si es larga se
/// corta.
fn validar_idea(idea: &str, texto: &str, fuente: &str) -> String {
    let palabras = normalizadas(idea);
    if comparte_seguidas(&palabras, &normalizadas(texto), COPIA)
        || comparte_seguidas(&palabras, &normalizadas(fuente), COPIA)
    {
        return String::new();
    }
    let partes: Vec<&str> = idea.split_whitespace().collect();
    if partes.len() > MAX_IDEA {
        format!("{}…", partes[..MAX_IDEA].join(" "))
    } else {
        idea.trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_idea_que_copia_se_descarta() {
        let texto = "La comprensión lectora es un proceso interactivo entre el lector y el texto";
        assert_eq!(
            validar_idea(
                "Escribe que la comprensión lectora es un proceso interactivo entre ambos",
                texto,
                ""
            ),
            ""
        );
        assert_eq!(
            validar_idea("Relaciónalo con lo que observaste en tu aula", texto, ""),
            "Relaciónalo con lo que observaste en tu aula"
        );
    }

    #[test]
    fn una_idea_larga_se_corta() {
        let larga = (0..40)
            .map(|i| format!("p{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let r = validar_idea(&larga, "", "");
        assert!(r.ends_with('…'));
        assert_eq!(r.split_whitespace().count(), MAX_IDEA);
    }

    #[test]
    fn lee_respuestas_tolerando_campos_raros() {
        let envio = Envio {
            indice: 30.0,
            secciones: vec![Seccion {
                titulo: "Antecedentes".into(),
                pagina: 3,
                palabras: 100,
                porcentaje: 60.0,
                aporte: 5.0,
            }],
            fragmentos: Vec::new(),
        };
        let e = leer_explicacion(
            &json!({
                "resumen": " Hay mucho en antecedentes. ",
                "secciones": [
                    {"titulo": "Antecedentes", "peso": "ALTO", "comentario": "Citas."},
                    {"titulo": "Inventada", "peso": "alto"}
                ],
                "prioridades": ["Revisar antecedentes", ""]
            }),
            &envio,
        );
        assert_eq!(e.resumen, "Hay mucho en antecedentes.");
        assert_eq!(e.secciones.len(), 1);
        assert_eq!(e.secciones[0].peso, Peso::Alto);
        assert_eq!(e.prioridades, vec!["Revisar antecedentes"]);

        let s = leer_sugerencias(&json!({"sugerencias": [
            {"id": 0, "tipo": "cita", "por_que": "a", "que_cambiar": "b", "idea": "c"},
            {"id": 1, "tipo": "rarísimo"},
            {"tipo": "cita"}
        ]}));
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].1.0, TipoCoincidencia::Cita);
        assert_eq!(s[1].1.0, TipoCoincidencia::Otro);
    }
}

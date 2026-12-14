//! Paráfrasis de un párrafo del documento, a pedido del estudiante desde el reporte.
//!
//! [`preparar`] arma, sin red, lo que se envía: el párrafo, sus tramos que coinciden y el texto
//! de esas fuentes. Nunca el resto del documento. [`parafrasear`] pide al modelo una versión
//! con otra estructura que conserve las citas, y la revisa: avisa si se perdió una cita o una
//! cita textual, si todavía repite frases de una fuente o si cambió mucho de largo. Es una
//! propuesta: el estudiante la lee, la corrige y decide si la usa.

use huella_reporte::Proyecto;
use huella_reporte::vista::Vista;
use huella_texto::Clase;
use serde_json::{Value, json};

use crate::{Cliente, Error, Result, Uso};

/// Instrucciones para parafrasear un párrafo.
pub const PROMPT_PARAFRASEAR: &str = include_str!("../prompts/parafrasear.md");

/// Palabras seguidas en común con una fuente a partir de las cuales se avisa.
const REPITE: usize = 8;
/// Fuentes que se envían como mucho.
const MAX_FUENTES: usize = 5;

/// Una fuente con la que coincide el párrafo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fuente {
    pub titulo: String,
    pub texto: String,
}

/// Lo que se envía para parafrasear un párrafo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pedido {
    pub bloque: usize,
    pub parrafo: String,
    pub seccion: String,
    /// Tramos del párrafo que coinciden con alguna fuente.
    pub coincidencias: Vec<String>,
    pub fuentes: Vec<Fuente>,
}

impl Pedido {
    /// Palabras que se envían.
    pub fn palabras(&self) -> usize {
        let fuentes: usize = self
            .fuentes
            .iter()
            .map(|f| f.texto.split_whitespace().count())
            .sum();
        self.parrafo.split_whitespace().count() + fuentes
    }
}

/// Versión propuesta por el modelo, con los avisos de la revisión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Propuesta {
    pub texto: String,
    /// Qué cambió y qué revisar, según el modelo.
    pub nota: String,
    /// Problemas que encontró la revisión en el equipo.
    pub avisos: Vec<String>,
}

/// Arma el pedido para el bloque `bloque`, con su texto vigente (el editado, si lo hay).
pub fn preparar(proyecto: &Proyecto, bloque: usize) -> Option<Pedido> {
    let documento = &proyecto.documento;
    documento.bloques.get(bloque)?;
    let vista = Vista::new(proyecto);
    let palabras = &proyecto.analisis.palabras;

    let mut coincidencias = Vec::new();
    let mut fuentes: Vec<(usize, Fuente)> = Vec::new();
    let mut agregar = |titulo: &str, texto: &str, peso: usize| {
        if texto.trim().is_empty() {
            return;
        }
        if let Some((p, f)) = fuentes.iter_mut().find(|(_, f)| f.titulo == titulo) {
            if !f.texto.contains(texto) {
                f.texto.push_str(" … ");
                f.texto.push_str(texto);
            }
            *p += peso;
        } else {
            fuentes.push((
                peso,
                Fuente {
                    titulo: titulo.to_owned(),
                    texto: texto.to_owned(),
                },
            ));
        }
    };
    for (t, tramo) in vista.resultado.tramos.iter().enumerate() {
        let (Some(primera), Some(ultima)) = (
            palabras.get(tramo.documento.start),
            tramo
                .documento
                .end
                .checked_sub(1)
                .and_then(|i| palabras.get(i)),
        ) else {
            continue;
        };
        if !(primera.bloque as usize..=ultima.bloque as usize).contains(&bloque) {
            continue;
        }
        coincidencias.push(vista.texto_de_tramo(t));
        if let Some(f) = proyecto.fragmento(tramo.fuente, &tramo.en_fuente) {
            agregar(vista.titulo_fuente(tramo.fuente), &f.texto, tramo.palabras);
        }
    }
    for p in proyecto
        .parafrasis
        .iter()
        .filter(|p| p.bloque as usize == bloque)
    {
        agregar(&p.fuente.titulo, &p.texto_fuente, 0);
    }
    fuentes.sort_by_key(|(peso, _)| std::cmp::Reverse(*peso));
    fuentes.truncate(MAX_FUENTES);

    let seccion = documento.bloques[..bloque]
        .iter()
        .rev()
        .find(|b| matches!(b.clase, Clase::Titulo { .. }))
        .map(|b| b.texto.clone())
        .unwrap_or_default();
    Some(Pedido {
        bloque,
        parrafo: proyecto.revision.texto(documento, bloque).to_owned(),
        seccion,
        coincidencias,
        fuentes: fuentes.into_iter().map(|(_, f)| f).collect(),
    })
}

/// Pide al modelo una paráfrasis del párrafo y la revisa.
pub async fn parafrasear(cliente: &Cliente, pedido: &Pedido) -> Result<(Propuesta, Uso)> {
    let entrada = json!({
        "parrafo": pedido.parrafo,
        "seccion": pedido.seccion,
        "coincidencias": pedido.coincidencias,
        "fuentes": pedido
            .fuentes
            .iter()
            .map(|f| json!({ "titulo": f.titulo, "texto": f.texto }))
            .collect::<Vec<_>>(),
    });
    let (valor, uso) = cliente
        .json(PROMPT_PARAFRASEAR, &entrada.to_string())
        .await?;
    let propuesta = leer_propuesta(&valor, pedido)?;
    Ok((propuesta, uso))
}

fn leer_propuesta(valor: &Value, pedido: &Pedido) -> Result<Propuesta> {
    let campo = |nombre: &str| {
        valor
            .get(nombre)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let texto = campo("texto");
    if texto.is_empty() {
        return Err(Error::Respuesta("no trae el párrafo reescrito".to_owned()));
    }
    let avisos = revisar(&pedido.parrafo, &texto, &pedido.fuentes);
    Ok(Propuesta {
        texto,
        nota: campo("nota"),
        avisos,
    })
}

/// Lo que conviene revisar de una paráfrasis antes de usarla.
pub fn revisar(original: &str, nuevo: &str, fuentes: &[Fuente]) -> Vec<String> {
    let mut avisos = Vec::new();
    let clave_nueva = clave(nuevo);
    for cita in referencias(original) {
        if !clave_nueva.contains(&clave(&cita)) {
            avisos.push(format!("Se perdió la cita {cita}: agrégala."));
        }
    }
    for rango in huella_texto::buscar_citas(original) {
        let textual = &original[rango];
        if textual.split_whitespace().count() >= 4 && !clave_nueva.contains(&clave(textual)) {
            avisos.push(format!(
                "La cita textual {} cambió: una cita entre comillas va igual que en la fuente.",
                cortar(textual, 12)
            ));
        }
    }
    let palabras_nuevas = normalizadas(nuevo);
    for f in fuentes {
        let n = seguidas_en_comun(&palabras_nuevas, &normalizadas(&f.texto));
        if n >= REPITE {
            avisos.push(format!(
                "Todavía repite {n} palabras seguidas de «{}».",
                cortar(&f.titulo, 10)
            ));
        }
    }
    let antes = original.split_whitespace().count();
    let despues = nuevo.split_whitespace().count();
    if antes >= 20 && (despues * 2 < antes || despues * 2 > antes * 3) {
        avisos.push(format!(
            "Cambió mucho de largo ({antes} palabras antes, {despues} ahora): revisa que no \
             falte ni sobre nada."
        ));
    }
    avisos
}

/// Referencias entre paréntesis con año («(Solé, 1992)», «(2006, p. 15)», «(MINEDU, s. f.)»).
fn referencias(texto: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut resto = texto;
    while let Some(i) = resto.find('(') {
        let tras = &resto[i..];
        let Some(j) = tras.find(')') else { break };
        let dentro = &tras[1..j];
        let con_anio = dentro
            .split(|c: char| !c.is_ascii_digit())
            .any(|d| d.len() == 4 && (d.starts_with("19") || d.starts_with("20")));
        let sin_fecha = clave(dentro).contains("sf");
        if (con_anio || sin_fecha) && dentro.chars().count() <= 120 {
            let cita = tras[..=j].to_owned();
            if !v.contains(&cita) {
                v.push(cita);
            }
        }
        resto = &tras[j + 1..];
    }
    v
}

/// Letras y números en minúscula, para comparar sin espacios ni puntuación.
fn clave(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn normalizadas(t: &str) -> Vec<String> {
    huella_texto::tokenizar(t)
        .into_iter()
        .map(|t| t.texto)
        .collect()
}

/// Largo del tramo más largo de palabras seguidas que está en ambos textos.
fn seguidas_en_comun(a: &[String], b: &[String]) -> usize {
    let mut previa = vec![0usize; b.len() + 1];
    let mut mejor = 0;
    for x in a {
        let mut fila = vec![0usize; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            if x == y {
                fila[j + 1] = previa[j] + 1;
                mejor = mejor.max(fila[j + 1]);
            }
        }
        previa = fila;
    }
    mejor
}

/// Las primeras `n` palabras, con «…» si hay más.
fn cortar(texto: &str, n: usize) -> String {
    let partes: Vec<&str> = texto.split_whitespace().collect();
    if partes.len() > n {
        format!("{}…", partes[..n].join(" "))
    } else {
        partes.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fuente(texto: &str) -> Fuente {
        Fuente {
            titulo: "Tesis de prueba".to_owned(),
            texto: texto.to_owned(),
        }
    }

    #[test]
    fn encuentra_referencias_con_anio() {
        assert_eq!(
            referencias(
                "Según Cassany (2006, p. 15), leer (y escribir) es social (Solé, 1992; MINEDU, s. f.)."
            ),
            ["(2006, p. 15)", "(Solé, 1992; MINEDU, s. f.)"]
        );
    }

    #[test]
    fn avisa_si_se_pierde_una_cita() {
        let original =
            "La lectura es un proceso interactivo entre el lector y el texto (Solé, 1992).";
        let bien =
            "Entre lector y texto se da una interacción que define a la lectura (Solé, 1992).";
        let mal = "Entre lector y texto se da una interacción que define a la lectura.";
        assert_eq!(revisar(original, bien, &[]), Vec::<String>::new());
        let avisos = revisar(original, mal, &[]);
        assert_eq!(avisos.len(), 1);
        assert!(avisos[0].contains("(Solé, 1992)"));
    }

    #[test]
    fn avisa_si_cambia_una_cita_textual() {
        let original = "Para Freire, \"leer es conversar con alguien que no está\" (1981).";
        let nuevo = "Freire (1981) entiende la lectura como una conversación con un ausente.";
        let avisos = revisar(original, nuevo, &[]);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(avisos[0].contains("cita textual"));
    }

    #[test]
    fn avisa_si_repite_la_fuente() {
        let f = fuente(
            "la comprensión lectora es la capacidad de entender lo que se lee tanto en referencia \
             al significado de las palabras",
        );
        let nuevo = "Se define la comprensión lectora es la capacidad de entender lo que se lee \
                     en distintos textos.";
        let avisos = revisar("Texto original de prueba.", nuevo, &[f]);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(avisos[0].contains("palabras seguidas"));
    }

    #[test]
    fn lee_la_propuesta_y_rechaza_una_vacia() {
        let pedido = Pedido {
            bloque: 0,
            parrafo: "Un párrafo.".to_owned(),
            seccion: String::new(),
            coincidencias: Vec::new(),
            fuentes: Vec::new(),
        };
        let p = leer_propuesta(&json!({"texto": " Otro párrafo. ", "nota": 3}), &pedido).unwrap();
        assert_eq!(p.texto, "Otro párrafo.");
        assert_eq!(p.nota, "");
        assert!(leer_propuesta(&json!({"nota": "x"}), &pedido).is_err());
    }
}

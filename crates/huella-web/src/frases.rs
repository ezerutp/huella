//! Qué frases del documento vale la pena buscar en la web.
//!
//! Se buscan frases del cuerpo que el corpus no explica (ninguna de sus palabras está en una
//! coincidencia) y con muchas palabras de contenido: "la presente
//! investigación tiene como objetivo" sale en miles de páginas, una frase concreta del
//! marco teórico sale solo en la página de la que se copió. Las oraciones propias del
//! estudiante no están en ninguna parte, así que se prefieren las citas textuales (copiadas
//! al pie de la letra) y las oraciones de párrafos que el corpus explica en parte: quien copia un párrafo de una tesis suele copiar el siguiente de otra
//! página. Se reparten a lo largo del documento para no gastar todas las búsquedas en un
//! capítulo.

use std::ops::Range;

use huella_motor::{Analisis, PalabraDocumento};
use huella_texto::{Clase, Documento, Region, normalizar};

/// Palabras por frase: lo bastante larga para ser rara y lo bastante corta para que los
/// buscadores la acepten entre comillas.
pub const LARGO: usize = 12;
/// Una oración más corta que esto no se busca.
pub const MINIMO: usize = 8;

/// Una frase para buscar entre comillas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frase {
    /// El texto tal como está en el documento.
    pub texto: String,
    /// Palabras del documento (índices de [`Analisis::palabras`]).
    pub palabras: Range<usize>,
}

/// Puntos extra de una oración de un párrafo que el corpus explica en parte (una frase
/// tiene a lo sumo [`LARGO`] palabras de contenido).
const EXTRA_PARRAFO_COPIADO: usize = 8;

/// Puntos extra de una cita textual: está copiada al pie de la letra, así que es lo que con
/// más seguridad aparece en la web (aunque luego el reporte pueda excluir las citas).
const EXTRA_CITA: usize = 2 * LARGO;

/// Palabras vacías del español: no cuentan como contenido.
const VACIAS: &[&str] = &[
    "a", "al", "algo", "algunos", "ante", "antes", "asi", "aun", "bajo", "bien", "cada", "como",
    "con", "contra", "cual", "cuales", "cuando", "de", "del", "desde", "donde", "dos", "durante",
    "e", "el", "ella", "ellas", "ellos", "en", "entre", "era", "es", "esa", "esas", "ese", "eso",
    "esos", "esta", "estan", "estas", "este", "esto", "estos", "fue", "fueron", "ha", "han",
    "hasta", "hay", "la", "las", "le", "les", "lo", "los", "mas", "me", "mediante", "mismo", "muy",
    "ni", "no", "nos", "o", "otra", "otras", "otro", "otros", "para", "pero", "por", "porque",
    "puede", "pueden", "que", "quien", "se", "sea", "segun", "ser", "si", "sin", "sino", "sobre",
    "son", "su", "sus", "tambien", "tanto", "te", "tiene", "tienen", "todo", "todos", "tras", "u",
    "un", "una", "unas", "uno", "unos", "y", "ya",
];

fn es_contenido(palabra: &str) -> bool {
    palabra.chars().count() >= 4
        && palabra.chars().any(char::is_alphabetic)
        && !VACIAS.contains(&palabra)
}

/// Hasta `max` frases para buscar, repartidas por el documento.
pub fn elegir(documento: &Documento, analisis: &Analisis, max: usize) -> Vec<Frase> {
    if max == 0 {
        return Vec::new();
    }
    let palabras = &analisis.palabras;
    let mut cubierta = vec![false; palabras.len()];
    for t in &analisis.tramos {
        for c in cubierta
            .iter_mut()
            .take(t.documento.end)
            .skip(t.documento.start)
        {
            *c = true;
        }
    }
    let texto_de = |i: usize| -> Option<&str> {
        let p = &palabras[i];
        documento
            .bloques
            .get(p.bloque as usize)
            .and_then(|b| b.texto.get(p.rango.clone()))
    };
    let elegible = |i: usize| {
        let p = &palabras[i];
        let parrafo = documento
            .bloques
            .get(p.bloque as usize)
            .is_some_and(|b| matches!(b.clase, Clase::Parrafo | Clase::CitaEnBloque));
        parrafo && p.region == Region::Cuerpo && !cubierta[i]
    };
    let oraciones = oraciones(documento, palabras, elegible);

    // Párrafos con parte de su texto en el corpus.
    let mut con_coincidencias = vec![false; documento.bloques.len()];
    for (i, p) in palabras.iter().enumerate() {
        if cubierta[i]
            && let Some(c) = con_coincidencias.get_mut(p.bloque as usize)
        {
            *c = true;
        }
    }

    // La mejor ventana de cada oración, con su puntaje: palabras de contenido, más un
    // extra si el párrafo tiene coincidencias.
    let contenido: Vec<bool> = (0..palabras.len())
        .map(|i| texto_de(i).is_some_and(|t| es_contenido(&normalizar(t))))
        .collect();
    let mut candidatas: Vec<(usize, Range<usize>)> = Vec::new();
    for o in oraciones {
        if o.len() < MINIMO {
            continue;
        }
        let largo = o.len().min(LARGO);
        let mejor = (o.start..=o.end - largo)
            .map(|s| (contenido[s..s + largo].iter().filter(|c| **c).count(), s))
            .max_by_key(|(n, s)| (*n, std::cmp::Reverse(*s)));
        if let Some((n, s)) = mejor
            && n * 2 >= largo
        {
            let cita = palabras[s..s + largo].iter().all(|p| p.cita);
            let extra = if cita {
                EXTRA_CITA
            } else if con_coincidencias[palabras[s].bloque as usize] {
                EXTRA_PARRAFO_COPIADO
            } else {
                0
            };
            candidatas.push((n + extra, s..s + largo));
        }
    }

    let elegidas = repartir(&candidatas, palabras.len(), max);
    elegidas
        .into_iter()
        .filter_map(|i| {
            let rango = candidatas[i].1.clone();
            let (a, b) = (&palabras[rango.start], &palabras[rango.end - 1]);
            let texto = documento
                .bloques
                .get(a.bloque as usize)?
                .texto
                .get(a.rango.start..b.rango.end)?;
            Some(Frase {
                texto: limpiar(texto),
                palabras: rango,
            })
        })
        .collect()
}

/// Tramos de palabras elegibles dentro de una misma oración.
fn oraciones(
    documento: &Documento,
    palabras: &[PalabraDocumento],
    elegible: impl Fn(usize) -> bool,
) -> Vec<Range<usize>> {
    // Corte de oración entre dos palabras seguidas.
    let corte = |i: usize| {
        let (a, b) = (&palabras[i], &palabras[i + 1]);
        if a.bloque != b.bloque || a.cita != b.cita {
            return true;
        }
        documento
            .bloques
            .get(a.bloque as usize)
            .and_then(|bl| bl.texto.get(a.rango.end..b.rango.start))
            .is_none_or(|entre| entre.contains(['.', '?', '!', ';', ':', '\n']))
    };
    let mut oraciones: Vec<Range<usize>> = Vec::new();
    let mut inicio: Option<usize> = None;
    for i in 0..palabras.len() {
        if elegible(i) {
            inicio.get_or_insert(i);
        } else if let Some(s) = inicio.take() {
            oraciones.push(s..i);
        }
        if let Some(s) = inicio
            && (i + 1 == palabras.len() || corte(i))
        {
            oraciones.push(s..i + 1);
            inicio = None;
        }
    }
    oraciones
}

/// Índices de las candidatas elegidas, en orden: la mejor de cada una de `max` partes del
/// documento y, si sobran búsquedas, las de más puntaje.
fn repartir(candidatas: &[(usize, Range<usize>)], palabras: usize, max: usize) -> Vec<usize> {
    let total = palabras.max(1);
    let mut elegidas: Vec<usize> = Vec::new();
    for parte in 0..max {
        let (desde, hasta) = (parte * total / max, (parte + 1) * total / max);
        let mejor = candidatas
            .iter()
            .enumerate()
            .filter(|(_, (_, r))| r.start >= desde && r.start < hasta)
            .max_by_key(|(i, (n, _))| (*n, std::cmp::Reverse(*i)));
        if let Some((i, _)) = mejor {
            elegidas.push(i);
        }
    }
    let mut resto: Vec<usize> = (0..candidatas.len())
        .filter(|i| !elegidas.contains(i))
        .collect();
    resto.sort_by_key(|i| (std::cmp::Reverse(candidatas[*i].0), *i));
    elegidas.extend(resto.into_iter().take(max.saturating_sub(elegidas.len())));
    elegidas.sort_unstable();
    elegidas
}

/// Sin comillas ni saltos: la frase va entre comillas en la búsqueda.
fn limpiar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| {
            if "\"“”«»„".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use huella_motor::{Configuracion, Corpus, MetaFuente};

    #[test]
    fn elige_frases_raras_y_prefiere_citas() {
        let texto = "La comprensión lectora es un proceso complejo que requiere habilidades \
                     cognitivas y lingüísticas para construir el significado del texto. \
                     Los estudiantes del distrito rural mostraron dificultades persistentes \
                     al inferir intenciones comunicativas en textos argumentativos breves. \
                     Como dice el autor, \"la lectura es un diálogo silencioso entre el \
                     lector y el texto escrito por otro\". Sí.";
        let doc = huella_texto::leer_texto(texto);
        let mut corpus = Corpus::new(Configuracion::default());
        corpus.agregar_texto(
            MetaFuente::new("fuente", "x"),
            "La comprensión lectora es un proceso complejo que requiere habilidades \
             cognitivas y lingüísticas para construir el significado del texto.",
        );
        let analisis = corpus.analizar(&doc);
        let frases = elegir(&doc, &analisis, 1);
        assert_eq!(frases.len(), 1, "{frases:?}");
        assert!(
            "la lectura es un diálogo silencioso entre el lector y el texto escrito por otro"
                .contains(&frases[0].texto),
            "{frases:?}"
        );
        let frases = elegir(&doc, &analisis, 5);
        assert_eq!(frases.len(), 2, "{frases:?}");
        assert!(
            "Los estudiantes del distrito rural mostraron dificultades persistentes al inferir \
             intenciones comunicativas en textos argumentativos breves"
                .contains(&frases[0].texto),
            "{frases:?}"
        );
        assert_eq!(frases[0].palabras.len(), LARGO);
        assert_eq!(elegir(&doc, &analisis, 0), Vec::new());
    }

    #[test]
    fn limpia_comillas() {
        assert_eq!(limpiar("el “texto”  \n dice"), "el texto dice");
    }
}

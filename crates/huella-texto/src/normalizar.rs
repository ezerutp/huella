//! Normalización del texto en palabras comparables.

use std::ops::Range;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Una palabra normalizada y su posición en el texto original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    /// Palabra en minúsculas, sin tildes ni puntuación.
    pub texto: String,
    /// Bytes que ocupa en el texto original.
    pub rango: Range<usize>,
}

/// Parte un texto en palabras normalizadas: minúsculas, sin tildes, sin puntuación.
///
/// Los caracteres invisibles (de ancho cero, guion suave) no cortan la palabra, y las
/// letras cirílicas o griegas que imitan latinas se cambian por las latinas cuando
/// aparecen mezcladas con estas en una misma palabra.
pub fn tokenizar(texto: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut actual: Option<Range<usize>> = None;
    for (i, c) in texto.char_indices() {
        let fin = i + c.len_utf8();
        if es_invisible(c) || (is_combining_mark(c) && actual.is_some()) {
            if let Some(r) = actual.as_mut() {
                r.end = fin;
            }
            continue;
        }
        if c.is_alphanumeric() {
            match actual.as_mut() {
                Some(r) => r.end = fin,
                None => actual = Some(i..fin),
            }
        } else if let Some(r) = actual.take() {
            tokens.push(token(texto, r));
        }
    }
    if let Some(r) = actual {
        tokens.push(token(texto, r));
    }
    tokens
}

/// Texto normalizado: las palabras de [`tokenizar`] separadas por un espacio.
pub fn normalizar(texto: &str) -> String {
    let palabras: Vec<String> = tokenizar(texto).into_iter().map(|t| t.texto).collect();
    palabras.join(" ")
}

/// Cuenta palabras como Turnitin: grupos separados por espacios que tienen al menos una
/// letra o número.
pub fn contar_palabras(texto: &str) -> usize {
    texto
        .split(|c: char| c.is_whitespace())
        .filter(|p| p.chars().any(char::is_alphanumeric))
        .count()
}

/// Caracteres que no se ven y que no deben cortar ni cambiar una palabra.
pub(crate) fn es_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

#[derive(Default)]
struct Escrituras {
    latina: bool,
    otra: bool,
}

pub(crate) fn es_cirilica_o_griega(c: char) -> bool {
    matches!(c, '\u{0370}'..='\u{03FF}' | '\u{0400}'..='\u{04FF}')
}

fn es_latina(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\u{00C0}'..='\u{024F}')
}

/// Indica si una palabra mezcla letras latinas con cirílicas o griegas.
pub(crate) fn mezcla_escrituras(palabra: &str) -> bool {
    let e = palabra.chars().fold(Escrituras::default(), |mut e, c| {
        e.latina |= es_latina(c);
        e.otra |= es_cirilica_o_griega(c);
        e
    });
    e.latina && e.otra
}

fn token(texto: &str, rango: Range<usize>) -> Token {
    let original = &texto[rango.clone()];
    let mezcla = mezcla_escrituras(original);
    let mut salida = String::with_capacity(original.len());
    for c in original.chars() {
        if es_invisible(c) {
            continue;
        }
        let c = if mezcla { homoglifo(c).unwrap_or(c) } else { c };
        for d in c.nfkd() {
            if !is_combining_mark(d) {
                salida.extend(d.to_lowercase());
            }
        }
    }
    Token {
        texto: salida,
        rango,
    }
}

/// Letra latina que imita una cirílica o griega.
fn homoglifo(c: char) -> Option<char> {
    Some(match c {
        'а' | 'А' | 'Α' | 'α' => 'a',
        'В' | 'Β' | 'в' => 'b',
        'с' | 'С' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'Е' | 'Ε' | 'ε' => 'e',
        'һ' | 'Н' | 'Η' => 'h',
        'і' | 'І' | 'Ι' | 'ι' | 'ӏ' => 'i',
        'ј' | 'Ј' => 'j',
        'К' | 'Κ' | 'κ' | 'к' => 'k',
        'М' | 'Μ' | 'м' => 'm',
        'Ν' | 'ν' => 'n',
        'о' | 'О' | 'Ο' | 'ο' => 'o',
        'р' | 'Р' | 'Ρ' | 'ρ' => 'p',
        'ԛ' => 'q',
        'ѕ' | 'Ѕ' => 's',
        'Т' | 'Τ' | 'т' => 't',
        'υ' => 'u',
        'ԝ' => 'w',
        'х' | 'Х' | 'Χ' | 'χ' => 'x',
        'у' | 'У' | 'Υ' => 'y',
        'Ζ' => 'z',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palabras(texto: &str) -> Vec<String> {
        tokenizar(texto).into_iter().map(|t| t.texto).collect()
    }

    #[test]
    fn quita_tildes_mayusculas_y_puntuacion() {
        assert_eq!(
            normalizar("¡La COMPRENSIÓN lectora, según Solé (1992)!"),
            "la comprension lectora segun sole 1992"
        );
        assert_eq!(normalizar("Niño   pingüino\tÑandú"), "nino pinguino nandu");
    }

    #[test]
    fn guarda_la_posicion_original() {
        let texto = "«Él leyó» rápido";
        let t = tokenizar(texto);
        assert_eq!(t.len(), 3);
        assert_eq!(&texto[t[0].rango.clone()], "Él");
        assert_eq!(&texto[t[2].rango.clone()], "rápido");
    }

    #[test]
    fn tildes_descompuestas_no_cortan_la_palabra() {
        assert_eq!(palabras("comprensio\u{301}n"), ["comprension"]);
    }

    #[test]
    fn invisibles_no_cortan_la_palabra() {
        assert_eq!(
            palabras("lec\u{200B}tura com\u{00AD}prensiva"),
            ["lectura", "comprensiva"]
        );
    }

    #[test]
    fn homoglifos_mezclados_se_cambian() {
        // «о» y «а» cirílicas dentro de palabras latinas.
        assert_eq!(palabras("lectоra guiаda"), ["lectora", "guiada"]);
        // Una letra griega sola (alfa de Cronbach) no se toca.
        assert_eq!(palabras("α de Cronbach"), ["α", "de", "cronbach"]);
    }

    #[test]
    fn ligaduras_y_guiones() {
        assert_eq!(
            palabras("ﬁnal enseñanza-aprendizaje"),
            ["final", "ensenanza", "aprendizaje"]
        );
    }

    #[test]
    fn cuenta_palabras_por_espacios() {
        assert_eq!(contar_palabras("enseñanza-aprendizaje, en 2024 (p. 4)."), 5);
        assert_eq!(contar_palabras("  — · … "), 0);
        assert_eq!(contar_palabras(""), 0);
    }
}

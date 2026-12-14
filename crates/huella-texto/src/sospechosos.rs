//! Caracteres que se usan para engañar a los verificadores de similitud.

use crate::normalizar::{es_invisible, mezcla_escrituras};
use crate::{Aviso, Bloque, TipoAviso};

const MAX_EJEMPLOS: usize = 5;

pub(crate) fn revisar(bloques: &[Bloque]) -> Vec<Aviso> {
    let mut invisibles = 0;
    let mut ejemplos_invisibles = Vec::new();
    let mut homoglifos = 0;
    let mut ejemplos_homoglifos: Vec<String> = Vec::new();

    for b in bloques {
        for palabra in b.texto.split_whitespace() {
            // El guion suave es normal en PDF con palabras partidas: no se avisa.
            let n = palabra
                .chars()
                .filter(|&c| es_invisible(c) && c != '\u{00AD}')
                .count();
            if n > 0 {
                invisibles += n;
                if ejemplos_invisibles.len() < MAX_EJEMPLOS {
                    ejemplos_invisibles.push(format!("p. {}: {}", b.pagina, visible(palabra)));
                }
            }
            if mezcla_escrituras(palabra) {
                homoglifos += 1;
                if ejemplos_homoglifos.len() < MAX_EJEMPLOS {
                    ejemplos_homoglifos.push(format!("p. {}: {palabra}", b.pagina));
                }
            }
        }
    }

    let mut avisos = Vec::new();
    if invisibles > 0 {
        avisos.push(Aviso {
            tipo: TipoAviso::CaracteresInvisibles,
            cantidad: invisibles,
            ejemplos: ejemplos_invisibles,
        });
    }
    if homoglifos > 0 {
        avisos.push(Aviso {
            tipo: TipoAviso::Homoglifos,
            cantidad: homoglifos,
            ejemplos: ejemplos_homoglifos,
        });
    }
    avisos
}

/// Muestra los caracteres invisibles como `·` para que se vean en el aviso.
fn visible(palabra: &str) -> String {
    palabra
        .chars()
        .map(|c| if es_invisible(c) { '·' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{TipoAviso, leer_texto};

    #[test]
    fn avisa_invisibles_y_homoglifos() {
        let doc = leer_texto("La lec\u{200B}tura guiаda mejora la comprensión.");
        let tipos: Vec<TipoAviso> = doc.avisos.iter().map(|a| a.tipo).collect();
        assert_eq!(
            tipos,
            [TipoAviso::CaracteresInvisibles, TipoAviso::Homoglifos]
        );
        assert_eq!(doc.avisos[0].ejemplos, ["p. 1: lec·tura"]);
        assert_eq!(doc.avisos[1].ejemplos, ["p. 1: guiаda"]);
    }

    #[test]
    fn texto_normal_sin_avisos() {
        let doc = leer_texto("El coeficiente α de Cronbach fue 0,87 en la comprensión lectora.");
        assert_eq!(doc.avisos, []);
    }
}

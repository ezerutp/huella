//! Lector de PDF: extrae el texto por páginas y rearma los párrafos.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::normalizar::{contar_palabras, normalizar};
use crate::segmentar::{self, Crudo};
use crate::{Aviso, Documento, Error, Formato, MotorPdf, Result, TipoAviso};

/// Por debajo de estos caracteres por página, el PDF parece escaneado.
const MIN_CARACTERES_POR_PAGINA: usize = 30;
/// Una línea más corta que esta fracción de la más larga de su página termina párrafo si
/// acaba en punto.
const FRACCION_LINEA_CORTA: f64 = 0.8;
/// Un título sin numeración ocupa menos que esta fracción de la línea más larga.
const FRACCION_TITULO: f64 = 0.6;

pub(crate) fn leer(bytes: &[u8], ruta: Option<&Path>, motor: MotorPdf) -> Result<Documento> {
    let paginas = match motor {
        MotorPdf::Interno => interno(bytes)?,
        MotorPdf::Pdftotext => pdftotext(bytes, ruta)?,
        MotorPdf::Auto => match pdftotext(bytes, ruta) {
            Ok(p) => p,
            Err(_) => interno(bytes)?,
        },
    };
    Ok(desde_paginas(&paginas))
}

/// Arma el documento a partir del texto de cada página.
pub(crate) fn desde_paginas(paginas: &[String]) -> Documento {
    let mut avisos = Vec::new();
    let caracteres: usize = paginas
        .iter()
        .map(|p| p.chars().filter(|c| c.is_alphanumeric()).count())
        .sum();
    if paginas.is_empty() || caracteres / paginas.len() < MIN_CARACTERES_POR_PAGINA {
        avisos.push(Aviso {
            tipo: TipoAviso::PdfEscaneado,
            cantidad: paginas.len(),
            ejemplos: Vec::new(),
        });
    }
    segmentar::estructurar(parrafos(paginas), Formato::Pdf, avisos)
}

fn interno(bytes: &[u8]) -> Result<Vec<String>> {
    let resultado = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(bytes));
    match resultado {
        Ok(Ok(paginas)) => Ok(paginas),
        Ok(Err(e)) => Err(Error::Pdf(e.to_string())),
        Err(_) => Err(Error::Pdf(
            "el extractor interno no pudo leer este PDF".to_owned(),
        )),
    }
}

fn pdftotext(bytes: &[u8], ruta: Option<&Path>) -> Result<Vec<String>> {
    let temporal = match ruta {
        Some(r) if r.is_file() => None,
        _ => {
            let nombre = format!("huella-{}-{:p}.pdf", std::process::id(), bytes.as_ptr());
            let r = std::env::temp_dir().join(nombre);
            std::fs::write(&r, bytes)?;
            Some(r)
        }
    };
    let entrada: PathBuf = temporal
        .clone()
        .or_else(|| ruta.map(Path::to_path_buf))
        .unwrap_or_default();
    let salida = Command::new("pdftotext")
        .args(["-q", "-enc", "UTF-8", "-eol", "unix"])
        .arg(&entrada)
        .arg("-")
        .output();
    if let Some(t) = temporal {
        let _ = std::fs::remove_file(t);
    }
    let salida = salida.map_err(|e| Error::Pdf(format!("no se pudo ejecutar pdftotext: {e}")))?;
    if !salida.status.success() {
        return Err(Error::Pdf(format!(
            "pdftotext terminó con {}",
            salida.status
        )));
    }
    let texto = String::from_utf8_lossy(&salida.stdout);
    let mut paginas: Vec<String> = texto.split('\u{000C}').map(str::to_owned).collect();
    if paginas.last().is_some_and(|p| p.trim().is_empty()) {
        paginas.pop();
    }
    Ok(paginas)
}

/// Clave de una línea para reconocer encabezados y pies repetidos: sin números.
fn clave(linea: &str) -> String {
    normalizar(linea)
        .split(' ')
        .filter(|p| !p.bytes().all(|b| b.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Líneas que solo tienen un número de página: `12`, `- 12 -`, `xii`, `Página 3 de 40`.
fn es_numero_de_pagina(linea: &str) -> bool {
    let n = normalizar(linea);
    if n.is_empty() || n.len() > 24 {
        return false;
    }
    let mut tiene_numero = false;
    for p in n.split(' ') {
        let digitos = p.bytes().all(|b| b.is_ascii_digit()) && p.len() <= 4;
        let romano = p.len() <= 6 && p.chars().all(|c| "ivxlc".contains(c));
        if digitos || romano {
            tiene_numero = true;
        } else if !matches!(p, "pagina" | "pag" | "page" | "de" | "of") {
            return false;
        }
    }
    tiene_numero
}

/// Encabezados y pies que se repiten en más de la mitad de las páginas.
fn repetidas(paginas: &[Vec<&str>]) -> HashMap<String, usize> {
    let mut cuenta: HashMap<String, usize> = HashMap::new();
    if paginas.len() < 4 {
        return cuenta;
    }
    for lineas in paginas {
        let con_texto: Vec<&&str> = lineas.iter().filter(|l| !l.trim().is_empty()).collect();
        let extremos = con_texto
            .iter()
            .take(2)
            .chain(con_texto.iter().rev().take(2));
        let mut vistas: Vec<String> = extremos
            .map(|l| clave(l))
            .filter(|k| !k.is_empty())
            .collect();
        vistas.sort();
        vistas.dedup();
        for k in vistas {
            *cuenta.entry(k).or_default() += 1;
        }
    }
    let minimo = paginas.len() / 2;
    cuenta.retain(|_, n| *n > minimo);
    cuenta
}

/// Con interlineado amplio algunos extractores dejan una línea en blanco entre cada línea
/// de texto; ahí una sola línea en blanco no separa párrafos. Se reconoce porque la mayoría
/// de las líneas seguidas están separadas por exactamente una línea en blanco.
fn con_interlineado(pagina: &[&str]) -> bool {
    let (mut separadas, mut juntas, mut blancas) = (0, 0, None::<usize>);
    for linea in pagina {
        if linea.trim().is_empty() {
            blancas = blancas.map(|n| n + 1);
            continue;
        }
        match blancas {
            Some(0) => juntas += 1,
            Some(1) => separadas += 1,
            _ => {}
        }
        blancas = Some(0);
    }
    separadas >= 3 && separadas >= 2 * juntas
}

/// Largo de una línea sin contar espacios repetidos (los del texto justificado).
fn largo(linea: &str) -> usize {
    linea
        .split_whitespace()
        .map(|p| p.chars().count() + 1)
        .sum::<usize>()
        .saturating_sub(1)
}

fn termina_oracion(linea: &str) -> bool {
    let t = linea.trim_end().trim_end_matches(['"', '”', '»', '’', ')']);
    t.ends_with(['.', ':', '?', '!', ';'])
}

/// Línea corta y sin punto final entre una oración cerrada y otra que empieza en mayúscula:
/// un título sin numeración, como `Introducción`.
fn titulo_por_contexto(
    linea: &str,
    maximo: usize,
    anterior: Option<&str>,
    siguiente: Option<&str>,
) -> bool {
    let empieza_como_oracion = |t: &str| {
        t.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit() || "\"“«¿¡(".contains(c))
    };
    #[allow(clippy::cast_precision_loss)]
    let corta = (largo(linea) as f64) < maximo as f64 * FRACCION_TITULO;
    (1..=8).contains(&contar_palabras(linea))
        && corta
        && !termina_oracion(linea)
        && !linea.ends_with([',', '-', '–'])
        && linea.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        && anterior.is_none_or(termina_oracion)
        && siguiente.is_some_and(empieza_como_oracion)
}

/// Une líneas de un párrafo, quitando el guion de las palabras partidas.
fn unir(lineas: &[&str]) -> String {
    let mut texto = String::new();
    for linea in lineas {
        let linea = linea.split_whitespace().collect::<Vec<_>>().join(" ");
        if linea.is_empty() {
            continue;
        }
        if texto.is_empty() {
            texto.push_str(&linea);
            continue;
        }
        let partida = texto.ends_with('-')
            && texto[..texto.len() - 1].ends_with(char::is_lowercase)
            && linea.starts_with(char::is_lowercase);
        if partida {
            texto.pop();
        } else {
            texto.push(' ');
        }
        texto.push_str(&linea);
    }
    texto
}

enum Linea<'a> {
    Texto {
        pagina: u32,
        texto: &'a str,
        /// Largo de la línea más larga de su página.
        maximo: usize,
    },
    Vacia,
    FinDePagina,
}

fn lineas_utiles(paginas: &[String]) -> Vec<Linea<'_>> {
    let por_pagina: Vec<Vec<&str>> = paginas.iter().map(|p| p.lines().collect()).collect();
    let repetidas = repetidas(&por_pagina);
    let mut lineas = Vec::new();
    for (i, pagina) in por_pagina.iter().enumerate() {
        let numero = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let maximo = pagina.iter().map(|l| largo(l)).max().unwrap_or(0);
        let interlineado = con_interlineado(pagina);
        let mut vacias_seguidas = 0;
        for linea in pagina {
            let texto = linea.trim();
            if texto.is_empty() {
                vacias_seguidas += 1;
                // Con interlineado, solo dos o más líneas en blanco separan párrafos.
                if !interlineado || vacias_seguidas == 2 {
                    lineas.push(Linea::Vacia);
                }
                continue;
            }
            vacias_seguidas = 0;
            if !es_numero_de_pagina(texto) && !repetidas.contains_key(&clave(texto)) {
                lineas.push(Linea::Texto {
                    pagina: numero,
                    texto,
                    maximo,
                });
            }
        }
        lineas.push(Linea::FinDePagina);
    }
    lineas
}

pub(crate) fn parrafos(paginas: &[String]) -> Vec<Crudo> {
    let lineas = lineas_utiles(paginas);
    let mut crudos = Vec::new();
    let mut actual: Vec<&str> = Vec::new();
    let mut pagina_actual = 1;
    let cerrar = |crudos: &mut Vec<Crudo>, actual: &mut Vec<&str>, pagina: u32| {
        if !actual.is_empty() {
            crudos.push(Crudo::nuevo(unir(actual), pagina));
            actual.clear();
        }
    };

    for (i, linea) in lineas.iter().enumerate() {
        let (pagina, texto, maximo) = match *linea {
            Linea::Vacia => {
                cerrar(&mut crudos, &mut actual, pagina_actual);
                continue;
            }
            Linea::FinDePagina => {
                // Un párrafo que no termina en punto sigue en la página siguiente.
                if actual.last().is_some_and(|l| termina_oracion(l)) {
                    cerrar(&mut crudos, &mut actual, pagina_actual);
                }
                continue;
            }
            Linea::Texto {
                pagina,
                texto,
                maximo,
            } => (pagina, texto, maximo),
        };
        let siguiente = lineas[i + 1..].iter().find_map(|l| match l {
            Linea::Texto { texto, .. } => Some(*texto),
            _ => None,
        });
        let nivel = segmentar::titulo_por_forma(texto).or_else(|| {
            titulo_por_contexto(texto, maximo, actual.last().copied(), siguiente).then_some(1)
        });
        if let Some(nivel) = nivel {
            cerrar(&mut crudos, &mut actual, pagina_actual);
            let mut titulo = Crudo::nuevo(unir(&[texto]), pagina);
            titulo.nivel_titulo = Some(nivel);
            crudos.push(titulo);
            continue;
        }
        if let Some(anterior) = actual.last() {
            #[allow(clippy::cast_precision_loss)]
            let corta = (largo(anterior) as f64) < maximo as f64 * FRACCION_LINEA_CORTA;
            if termina_oracion(anterior) && corta {
                cerrar(&mut crudos, &mut actual, pagina_actual);
            }
        }
        if actual.is_empty() {
            pagina_actual = pagina;
        }
        actual.push(texto);
    }
    cerrar(&mut crudos, &mut actual, pagina_actual);
    crudos
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clase, Region};

    fn paginas(textos: &[&str]) -> Vec<String> {
        textos.iter().map(|t| (*t).to_owned()).collect()
    }

    #[test]
    fn rearma_parrafos_y_palabras_partidas() {
        let d = desde_paginas(&paginas(&["INTRODUCCIÓN\n\
             La lectura en voz alta mejora la compren-\n\
             sión de los estudiantes de tercer grado y les\n\
             ayuda a participar.\n\
             Otro párrafo empieza aquí y termina en esta línea.\n"]));
        let textos: Vec<&str> = d.bloques.iter().map(|b| b.texto.as_str()).collect();
        assert_eq!(
            textos,
            [
                "INTRODUCCIÓN",
                "La lectura en voz alta mejora la comprensión de los estudiantes de tercer grado y les ayuda a participar.",
                "Otro párrafo empieza aquí y termina en esta línea."
            ]
        );
        assert_eq!(d.bloques[0].clase, Clase::Titulo { nivel: 1 });
    }

    #[test]
    fn quita_encabezados_pies_y_numeros() {
        let palabras = ["uno", "dos", "tres", "cuatro", "cinco"];
        let pagina = |n: usize| {
            format!(
                "Proyecto de investigación 2026\nTexto propio {} de esta hoja.\n\n{}\n",
                palabras[n],
                n + 1
            )
        };
        let d = desde_paginas(&(0..5).map(pagina).collect::<Vec<_>>());
        assert_eq!(d.bloques.len(), 5);
        assert!(
            d.bloques
                .iter()
                .all(|b| b.texto.starts_with("Texto propio"))
        );
        assert_eq!(d.bloques[4].pagina, 5);
    }

    #[test]
    fn parrafo_que_sigue_en_la_pagina_siguiente() {
        let d = desde_paginas(&paginas(&[
            "Este párrafo es largo y no termina en la primera\n",
            "página sino en la segunda.\n",
        ]));
        assert_eq!(d.bloques.len(), 1);
        assert_eq!(d.bloques[0].pagina, 1);
    }

    #[test]
    fn titulos_sin_numeracion() {
        let d = desde_paginas(&paginas(&["Introducción\n\
             Durante el último año escolar se observó que muchos niños leen con lentitud.\n\
             Bases teóricas\n\
             Las bibliotecas de aula permiten que cada estudiante elija sus libros favoritos.\n"]));
        let clases: Vec<Clase> = d.bloques.iter().map(|b| b.clase).collect();
        assert_eq!(
            clases,
            [
                Clase::Titulo { nivel: 1 },
                Clase::Parrafo,
                Clase::Titulo { nivel: 1 },
                Clase::Parrafo
            ]
        );
    }

    #[test]
    fn interlineado_con_lineas_en_blanco() {
        let d = desde_paginas(&paginas(&[
            "Musci et al. (2022), Argentina. En su estudio tuvo como meta evaluar la mejora\n\n\
             de  la  comprensión  lectora  mediante  la  aplicación  del  proyecto  escolar\n\n\
             “Para leerte mejor” en estudiantes de tercer grado; concluye:\n\n\
             Que  el  proyecto  trajo  mejoras  importantes  en  la  comprensión  de  textos\n\n\
             de forma explícita y metódica.\n",
        ]));
        let textos: Vec<&str> = d.bloques.iter().map(|b| b.texto.as_str()).collect();
        assert_eq!(textos.len(), 2, "{textos:#?}");
        assert!(textos[0].ends_with("concluye:"));
        assert_eq!(d.bloques[0].citas.len(), 1);
    }

    #[test]
    fn avisa_pdf_escaneado() {
        let d = desde_paginas(&paginas(&["", " ", "3"]));
        assert_eq!(d.avisos[0].tipo, TipoAviso::PdfEscaneado);
        assert!(d.bloques.iter().all(|b| b.region == Region::Cuerpo));
    }

    #[test]
    fn numeros_de_pagina() {
        assert!(es_numero_de_pagina("12"));
        assert!(es_numero_de_pagina("- 12 -"));
        assert!(es_numero_de_pagina("xii"));
        assert!(es_numero_de_pagina("Página 3 de 40"));
        assert!(!es_numero_de_pagina("Tabla 3"));
        assert!(!es_numero_de_pagina("2024 fue un año"));
    }
}

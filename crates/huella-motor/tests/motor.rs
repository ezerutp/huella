//! Casos conocidos del motor de coincidencias.

use huella_motor::{Configuracion, Corpus, Exclusiones, FuenteId, MetaFuente, Resultado};
use huella_texto::leer_texto;

const A: &str = "Las bibliotecas de aula permiten que cada estudiante elija libros acordes a sus \
                 intereses y a su nivel de lectura, lo que aumenta el tiempo que dedica a leer \
                 fuera de clase.";
const B: &str = "El huerto escolar es un espacio donde los estudiantes aprenden a sembrar, regar y \
                 cosechar hortalizas mientras conversan sobre alimentación saludable.";
const C: &str = "La evaluación formativa permite al docente ajustar su enseñanza a partir de las \
                 evidencias que recoge durante cada sesión de aprendizaje con sus estudiantes.";
const PROPIO: &str = "Nuestra propuesta combina lecturas compartidas con juegos de palabras \
                      diseñados por el equipo para tercer grado.";

fn corpus(textos: &[&str]) -> Corpus {
    let mut c = Corpus::new(Configuracion::default());
    for (i, t) in textos.iter().enumerate() {
        c.agregar_texto(MetaFuente::new(format!("fuente {i}"), "prueba"), t);
    }
    c
}

fn resultado(c: &Corpus, documento: &str, exclusiones: &Exclusiones) -> Resultado {
    c.analizar(&leer_texto(documento)).calcular(exclusiones)
}

fn palabras(texto: &str) -> usize {
    huella_texto::tokenizar(texto).len()
}

#[test]
fn copia_exacta_da_cien() {
    let c = corpus(&[A]);
    let r = resultado(&c, A, &Exclusiones::default());
    assert!((r.porcentaje() - 100.0).abs() < f64::EPSILON);
    assert_eq!(r.tramos.len(), 1);
}

#[test]
fn texto_distinto_da_cero() {
    let c = corpus(&[A, B]);
    let r = resultado(&c, C, &Exclusiones::default());
    assert_eq!(r.palabras_coincidentes, 0);
    assert_eq!(r.fuentes, []);
}

#[test]
fn mosaico_de_varias_fuentes() {
    let c = corpus(&[A, B, C]);
    let documento = format!("{A}\n\n{PROPIO}\n\n{C}\n\n{B}");
    let r = resultado(&c, &documento, &Exclusiones::default());
    assert_eq!(r.palabras_totales, palabras(&documento));
    assert_eq!(
        r.palabras_coincidentes,
        palabras(A) + palabras(B) + palabras(C)
    );
    let aportes: Vec<(FuenteId, usize)> =
        r.fuentes.iter().map(|f| (f.fuente, f.palabras)).collect();
    assert_eq!(
        aportes,
        [
            (FuenteId(0), palabras(A)),
            (FuenteId(2), palabras(C)),
            (FuenteId(1), palabras(B))
        ]
    );
}

#[test]
fn cita_excluida() {
    let c = corpus(&[A]);
    let documento = format!("Como dice el autor, “{A}” {PROPIO}");
    let sin = resultado(&c, &documento, &Exclusiones::default());
    assert_eq!(sin.palabras_coincidentes, palabras(A));
    let con = resultado(
        &c,
        &documento,
        &Exclusiones {
            citas: true,
            ..Exclusiones::default()
        },
    );
    assert_eq!(con.palabras_coincidentes, 0);
}

#[test]
fn bibliografia_excluida() {
    let referencia = "Martínez, L. (2019). Leer juntos en el aula: estrategias para la biblioteca \
                      escolar. Editorial Ejemplo de Lima.";
    let c = corpus(&[referencia]);
    let documento = format!("{PROPIO}\n\nReferencias\n\n{referencia}");
    let r = resultado(&c, &documento, &Exclusiones::default());
    assert_eq!(r.palabras_coincidentes, palabras(referencia));
    let r = resultado(&c, &documento, &Exclusiones::como_turnitin_por_defecto());
    assert_eq!(r.palabras_coincidentes, 0);
}

#[test]
fn minimo_de_palabras() {
    let c = corpus(&[A]);
    // Solo 9 palabras seguidas de A.
    let documento =
        format!("{PROPIO} Las bibliotecas de aula permiten que cada estudiante elija. {PROPIO}");
    let r = resultado(&c, &documento, &Exclusiones::default());
    assert_eq!(r.palabras_coincidentes, 9);
    let r = resultado(
        &c,
        &documento,
        &Exclusiones {
            min_palabras: 10,
            ..Exclusiones::default()
        },
    );
    assert_eq!(r.palabras_coincidentes, 0);
}

#[test]
fn cada_palabra_cuenta_para_una_sola_fuente() {
    // La fuente 1 contiene A completo y más; la 0 solo la primera mitad de A.
    let mitad = "Las bibliotecas de aula permiten que cada estudiante elija libros acordes a sus \
                 intereses";
    let c = corpus(&[mitad, &format!("{A} {B}")]);
    let r = resultado(&c, A, &Exclusiones::default());
    assert_eq!(r.palabras_coincidentes, palabras(A));
    assert_eq!(r.fuentes.len(), 1);
    assert_eq!(r.fuentes[0].fuente, FuenteId(1));
}

#[test]
fn excluir_una_fuente_reatribuye() {
    let c = corpus(&[A, A]);
    let r = resultado(&c, A, &Exclusiones::default());
    assert_eq!(r.fuentes[0].fuente, FuenteId(0));
    let r = resultado(
        &c,
        A,
        &Exclusiones {
            fuentes: vec![FuenteId(0)],
            ..Exclusiones::default()
        },
    );
    assert_eq!(r.fuentes.len(), 1);
    assert_eq!(r.fuentes[0].fuente, FuenteId(1));
    assert_eq!(r.palabras_coincidentes, palabras(A));
}

#[test]
fn fuentes_pequenas_por_porcentaje() {
    let c = corpus(&[A, B]);
    let largo = format!("{A} {PROPIO} {PROPIO} {PROPIO} {B}");
    let todas = resultado(&c, &largo, &Exclusiones::default());
    assert_eq!(todas.fuentes.len(), 2);
    let minimo = todas.fuentes[1].porcentaje + 0.1;
    let r = resultado(
        &c,
        &largo,
        &Exclusiones {
            min_porcentaje_fuente: minimo,
            ..Exclusiones::default()
        },
    );
    assert_eq!(r.fuentes.len(), 1);
}

#[test]
fn una_palabra_cambiada_no_corta_el_tramo() {
    let c = corpus(&[A]);
    let cambiado = A.replace("aumenta", "incrementa");
    let r = resultado(&c, &cambiado, &Exclusiones::default());
    assert_eq!(r.tramos.len(), 1);
    // El hueco de una palabra se cuenta dentro del tramo.
    assert_eq!(r.palabras_coincidentes, palabras(A));
}

#[test]
fn mayusculas_tildes_y_puntuacion_no_importan() {
    let c = corpus(&[A]);
    let otro = A.to_uppercase().replace(',', ";").replace('í', "i");
    let r = resultado(&c, &otro, &Exclusiones::default());
    assert_eq!(r.palabras_coincidentes, palabras(A));
}

#[test]
fn recalcular_no_cambia_el_analisis_y_es_reproducible() {
    let c = corpus(&[A, B, C]);
    let doc = leer_texto(&format!("“{A}” {PROPIO} {C}\n\nReferencias\n\n{B}"));
    let analisis = c.analizar(&doc);
    assert_eq!(analisis, c.analizar(&doc));
    let todo = analisis.calcular(&Exclusiones::default());
    let recomendado = analisis.calcular(&Exclusiones::recomendadas());
    assert!(recomendado.palabras_coincidentes < todo.palabras_coincidentes);
    assert_eq!(recomendado.palabras_coincidentes, palabras(C));
    assert_eq!(todo, analisis.calcular(&Exclusiones::default()));
}

#[test]
fn fragmento_de_la_fuente() {
    let c = corpus(&[&format!("{B} {A}")]);
    let r = resultado(&c, &format!("{PROPIO} {A}"), &Exclusiones::default());
    let t = &r.tramos[0];
    let fuente = c.fuente(t.fuente).unwrap();
    assert_eq!(
        fuente.fragmento(t.en_fuente.clone()),
        A.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_end_matches('.')
    );
}

#[test]
fn huellas_persistentes_encuentran_la_fuente() {
    use huella_motor::{huellas_de_documento, huellas_de_fuente};
    let cfg = Configuracion::default();
    let fuente = "uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce";
    let doc = "algo distinto antes y luego cuatro cinco seis siete ocho nueve diez once y fin";
    let otra = "un texto que no tiene nada que ver con el anterior en ninguna parte del todo";
    let f = huellas_de_fuente(fuente, cfg);
    let d = huellas_de_documento(doc, cfg);
    assert!(f.iter().any(|h| d.binary_search(h).is_ok()));
    let o = huellas_de_fuente(otra, cfg);
    assert!(!o.iter().any(|h| d.binary_search(h).is_ok()));
    assert!(f.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn agregar_en_paralelo_da_lo_mismo() {
    let textos: Vec<String> = (0..9)
        .map(|i| format!("fuente número {i} con un texto que comparte algunas palabras comunes de la lectura en el aula {i}"))
        .collect();
    let mut uno = Corpus::new(Configuracion::default());
    for (i, t) in textos.iter().enumerate() {
        uno.agregar_texto(MetaFuente::new(format!("f{i}"), "x"), t);
    }
    let mut varios = Corpus::new(Configuracion::default());
    let ids = varios.agregar_textos(
        textos
            .iter()
            .enumerate()
            .map(|(i, t)| (MetaFuente::new(format!("f{i}"), "x"), t.clone()))
            .collect(),
    );
    assert_eq!(ids.len(), 9);
    let doc = huella_texto::leer_texto(&textos[4]);
    assert_eq!(
        uno.analizar(&doc).calcular(&Exclusiones::default()),
        varios.analizar(&doc).calcular(&Exclusiones::default())
    );
    assert_eq!(uno.huellas(), varios.huellas());
}

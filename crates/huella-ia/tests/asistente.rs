//! El asistente arma lo que se envía sin red.

use huella_ia::asistente::{self, Opciones};
use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};
use huella_reporte::Proyecto;

#[test]
fn une_tramos_seguidos_y_no_envia_el_documento() {
    let a = "la comprension lectora es un proceso activo de construccion del significado";
    let b = "que depende de los conocimientos previos y del proposito del lector en el aula";
    let propio = "esta oracion es propia del estudiante y no aparece en ninguna fuente conocida";
    let documento = huella_texto::leer_texto(&format!(
        "Introducción\n\n{propio}. {a} {b}. Otra oración propia sin coincidencias.\n"
    ));
    let mut corpus = Corpus::new(Configuracion::default());
    corpus.agregar_texto(
        MetaFuente::new("Fuente A", "a"),
        &format!("Inicio distinto. {a}."),
    );
    corpus.agregar_texto(
        MetaFuente::new("Fuente B", "b"),
        &format!("{b}. Final distinto."),
    );
    let analisis = corpus.analizar(&documento);
    let proyecto = Proyecto::nuevo(
        "prueba.txt",
        documento,
        &corpus,
        analisis,
        Exclusiones::default(),
    );
    let envio = asistente::preparar(&proyecto, &Opciones::default());
    assert_eq!(envio.fragmentos.len(), 1, "{:?}", envio.fragmentos);
    let f = &envio.fragmentos[0];
    assert!(f.texto.starts_with("la comprension"));
    assert!(f.texto.ends_with("en el aula"));
    assert!(
        f.texto_fuente.contains(" … "),
        "lleva el texto de las dos fuentes"
    );
    assert!(!f.texto.contains("propia"));
    assert!(envio.indice > 0.0);
}

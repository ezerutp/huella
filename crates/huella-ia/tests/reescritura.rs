//! El pedido de paráfrasis lleva solo el párrafo elegido y sus fuentes.

use huella_ia::reescritura;
use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};
use huella_reporte::Proyecto;
use huella_reporte::revision::Autor;

#[test]
fn envia_solo_el_parrafo_y_sus_fuentes() {
    let a = "la comprension lectora es un proceso activo de construccion del significado";
    let b = "que depende de los conocimientos previos y del proposito del lector en el aula";
    let documento = huella_texto::leer_texto(&format!(
        "Introducción\n\nPrimer párrafo: {a}.\n\nOtro párrafo propio, sin fuentes.\n\n\
         Marco teórico\n\nTercer párrafo: {b}.\n"
    ));
    let mut corpus = Corpus::new(Configuracion::default());
    corpus.agregar_texto(MetaFuente::new("Fuente A", "a"), &format!("Inicio. {a}."));
    corpus.agregar_texto(MetaFuente::new("Fuente B", "b"), &format!("{b}. Final."));
    let analisis = corpus.analizar(&documento);
    let mut proyecto = Proyecto::nuevo(
        "prueba.txt",
        documento,
        &corpus,
        analisis,
        Exclusiones::default(),
    );

    let pedido = reescritura::preparar(&proyecto, 4).unwrap();
    assert_eq!(pedido.seccion, "Marco teórico");
    assert!(pedido.parrafo.starts_with("Tercer párrafo"));
    assert_eq!(pedido.fuentes.len(), 1);
    assert_eq!(pedido.fuentes[0].titulo, "Fuente B");
    assert_eq!(pedido.coincidencias.len(), 1);
    assert!(!pedido.fuentes[0].texto.contains("comprension"));

    // Con una edición, se envía el texto vigente.
    let documento = proyecto.documento.clone();
    proyecto
        .revision
        .editar(&documento, 4, "Texto ya retocado.", Autor::Manual, 1);
    let pedido = reescritura::preparar(&proyecto, 4).unwrap();
    assert_eq!(pedido.parrafo, "Texto ya retocado.");

    assert!(reescritura::preparar(&proyecto, 99).is_none());
}

//! Lectura de los documentos de `fixtures/`.

use std::path::PathBuf;
use std::process::Command;

use huella_texto::{Clase, Documento, MotorPdf, Opciones, Region, leer, leer_con};

fn fixture(nombre: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(nombre)
}

fn clases_y_regiones(doc: &Documento) -> Vec<(Clase, Region)> {
    doc.bloques.iter().map(|b| (b.clase, b.region)).collect()
}

fn comprobar_ejemplo(doc: &Documento) {
    let titulo = Clase::Titulo { nivel: 1 };
    assert_eq!(
        clases_y_regiones(doc),
        [
            (titulo, Region::Cuerpo),
            (Clase::Parrafo, Region::Cuerpo),
            (Clase::Parrafo, Region::Cuerpo),
            (titulo, Region::Cuerpo),
            (Clase::Parrafo, Region::Cuerpo),
            (titulo, Region::Bibliografia),
            (Clase::Parrafo, Region::Bibliografia),
            (Clase::Parrafo, Region::Bibliografia),
        ]
    );
    assert_eq!(doc.palabras(), 119);
    assert_eq!(doc.palabras_en(Region::Bibliografia), 18);
    let cita = &doc.bloques[2];
    assert_eq!(
        &cita.texto[cita.citas[0].clone()],
        "\"leer es conversar con alguien que no está presente\""
    );
    assert_eq!(doc.avisos, []);
}

#[test]
fn ejemplo_docx() {
    comprobar_ejemplo(&leer(fixture("documentos/ejemplo.docx")).unwrap());
}

#[test]
fn ejemplo_pdf_con_el_extractor_interno() {
    let opciones = Opciones {
        motor_pdf: MotorPdf::Interno,
    };
    comprobar_ejemplo(&leer_con(fixture("documentos/ejemplo.pdf"), opciones).unwrap());
}

#[test]
fn ejemplo_pdf_con_pdftotext() {
    if Command::new("pdftotext").arg("-v").output().is_err() {
        eprintln!("pdftotext no está instalado; se omite");
        return;
    }
    let opciones = Opciones {
        motor_pdf: MotorPdf::Pdftotext,
    };
    comprobar_ejemplo(&leer_con(fixture("documentos/ejemplo.pdf"), opciones).unwrap());
}

#[test]
fn textos_planos() {
    let doc = leer(fixture("textos/documento.txt")).unwrap();
    assert_eq!(doc.bloques[0].clase, Clase::Titulo { nivel: 1 });
    assert_eq!(doc.inicio_bibliografia(), Some(1));
    assert_eq!(doc.bloques.iter().map(|b| b.citas.len()).sum::<usize>(), 1);
    for nombre in ["textos/fuente-a.txt", "textos/fuente-b.txt"] {
        let doc = leer(fixture(nombre)).unwrap();
        assert_eq!(doc.bloques.len(), 2, "{nombre}");
    }
}

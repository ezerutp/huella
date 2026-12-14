//! Copia de un DOCX con párrafos reemplazados: se vuelve a leer y cambian solo esos.

use std::path::PathBuf;

use huella_texto::{Cambio, Clase, leer_docx, reemplazar_parrafos};

fn fixture(nombre: &str) -> Vec<u8> {
    let ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/documentos")
        .join(nombre);
    std::fs::read(ruta).unwrap()
}

/// Un DOCX propio para probar a mano: `HUELLA_DOCX=tesis.docx cargo test -- --ignored`. Con
/// `HUELLA_DOCX_SALIDA=copia.docx` guarda la copia con todos los párrafos reemplazados.
fn propio() -> (String, Vec<u8>) {
    let ruta = std::env::var("HUELLA_DOCX").expect("falta HUELLA_DOCX");
    let bytes = std::fs::read(&ruta).unwrap();
    (ruta, bytes)
}

/// Reemplaza todos los bloques que no son notas y comprueba que al releer cambió cada uno.
fn reemplaza_todos(nombre: &str, bytes: &[u8]) {
    let doc = leer_docx(bytes).unwrap();
    let elegidos: Vec<usize> = doc
        .bloques
        .iter()
        .enumerate()
        .filter(|(_, b)| b.clase != Clase::NotaAlPie)
        .map(|(i, _)| i)
        .collect();
    let cambios: Vec<Cambio> = elegidos
        .iter()
        .map(|&i| Cambio {
            original: doc.bloques[i].texto.clone(),
            nuevo: format!("Texto nuevo número {i}, con «comillas» & signos <raros>."),
        })
        .collect();
    let revisado = reemplazar_parrafos(bytes, &cambios).unwrap();
    if let Some(salida) = std::env::var_os("HUELLA_DOCX_SALIDA") {
        std::fs::write(salida, &revisado.bytes).unwrap();
    }
    let fallidos: Vec<&str> = revisado
        .aplicados
        .iter()
        .zip(&cambios)
        .filter(|(a, _)| !**a)
        .map(|(_, c)| c.original.as_str())
        .collect();
    assert!(fallidos.is_empty(), "{nombre}: sin aplicar {fallidos:#?}");

    let nuevo = leer_docx(&revisado.bytes).unwrap();
    assert_eq!(nuevo.bloques.len(), doc.bloques.len(), "{nombre}");
    for (i, (antes, despues)) in doc.bloques.iter().zip(&nuevo.bloques).enumerate() {
        if elegidos.contains(&i) {
            assert!(
                despues.texto.ends_with(&format!(
                    "Texto nuevo número {i}, con «comillas» & signos <raros>."
                )),
                "{nombre}, bloque {i}: {:?}",
                despues.texto
            );
            assert_eq!(antes.pagina, despues.pagina, "{nombre}, bloque {i}");
        } else {
            assert_eq!(antes.texto, despues.texto, "{nombre}, bloque {i}");
        }
    }
}

#[test]
fn reemplaza_los_parrafos_del_ejemplo() {
    reemplaza_todos("ejemplo.docx", &fixture("ejemplo.docx"));
}

#[test]
#[ignore = "necesita HUELLA_DOCX"]
fn reemplaza_los_parrafos_de_un_docx_propio() {
    let (ruta, bytes) = propio();
    reemplaza_todos(&ruta, &bytes);
    un_solo_cambio(&bytes);
    sin_cambios(&bytes);
}

#[test]
fn sin_cambios_el_documento_se_lee_igual() {
    sin_cambios(&fixture("ejemplo.docx"));
}

fn sin_cambios(bytes: &[u8]) {
    let revisado = reemplazar_parrafos(bytes, &[]).unwrap();
    assert_eq!(
        leer_docx(&revisado.bytes).unwrap(),
        leer_docx(bytes).unwrap()
    );
}

#[test]
fn un_solo_cambio_deja_el_resto_igual() {
    un_solo_cambio(&fixture("ejemplo.docx"));
}

fn un_solo_cambio(bytes: &[u8]) {
    let doc = leer_docx(bytes).unwrap();
    let (i, bloque) = doc
        .bloques
        .iter()
        .enumerate()
        .find(|(_, b)| b.clase == Clase::Parrafo && b.texto.split_whitespace().count() > 20)
        .unwrap();
    let cambio = Cambio {
        original: bloque.texto.clone(),
        nuevo: "Un párrafo reescrito.".to_owned(),
    };
    let revisado = reemplazar_parrafos(bytes, &[cambio]).unwrap();
    assert_eq!(revisado.aplicados, [true]);
    let nuevo = leer_docx(&revisado.bytes).unwrap();
    let mut esperado = doc.clone();
    esperado.bloques[i] = bloque.con_texto("Un párrafo reescrito.");
    assert_eq!(nuevo.bloques, esperado.bloques);
}

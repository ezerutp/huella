//! Proyecto `.huella`, HTML y PDF con los textos de `fixtures/textos`.

use std::path::Path;

use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente, TipoFuente};
use huella_reporte::{FORMATO, Proyecto, abrir, guardar, html, pdf, resumen, resumen_json};

fn fixture(nombre: &str) -> String {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/textos")
        .join(nombre);
    std::fs::read_to_string(ruta).expect("existe el fixture")
}

fn proyecto() -> Proyecto {
    let mut corpus = Corpus::new(Configuracion::default());
    for (nombre, tipo) in [
        ("fuente-a.txt", TipoFuente::Repositorio),
        ("fuente-b.txt", TipoFuente::Internet),
    ] {
        let meta = MetaFuente::new(nombre, format!("https://ejemplo.org/{nombre}")).con_tipo(tipo);
        corpus.agregar_texto(meta, &fixture(nombre));
    }
    let documento = huella_texto::leer_texto(&fixture("documento.txt"));
    let analisis = corpus.analizar(&documento);
    Proyecto::nuevo(
        "documento.txt",
        documento,
        &corpus,
        analisis,
        Exclusiones::default(),
    )
}

#[test]
fn hay_coincidencias() {
    let p = proyecto();
    let r = p.resultado();
    assert!(r.porcentaje() > 0.0);
    assert_eq!(p.fragmentos.len(), p.analisis.tramos.len());
    assert!(p.fragmentos.iter().all(|f| !f.texto.is_empty()));
}

#[test]
fn ida_y_vuelta_del_archivo() {
    let mut p = proyecto();
    p.revision.original = Some("/tmp/documento.txt".into());
    let documento = p.documento.clone();
    p.revision.editar(
        &documento,
        1,
        "Un párrafo reescrito.",
        huella_reporte::revision::Autor::Ia,
        1,
    );
    assert_eq!(p.revision.ediciones.len(), 1);
    p.ia = Some(huella_reporte::deteccion::DeteccionIa {
        modelo: "modelo".to_owned(),
        creado: 1,
        parrafos: vec![huella_reporte::deteccion::ParrafoIa {
            bloque: 1,
            probabilidad: 0.8,
            motivo: "Conectores genéricos.".to_owned(),
        }],
    });
    let dir = std::env::temp_dir().join(format!("huella-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ruta = dir.join("analisis.huella");
    guardar(&p, &ruta).unwrap();
    let abierto = abrir(&ruta).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(abierto, p);
    assert_eq!(abierto.manifest.formato, FORMATO);
    assert_eq!(abierto.resultado(), p.resultado());
}

#[test]
fn recalcula_al_cambiar_exclusiones() {
    let mut p = proyecto();
    let antes = p.resultado().porcentaje();
    p.exclusiones = Exclusiones {
        min_palabras: 1000,
        ..Exclusiones::default()
    };
    assert!(antes > 0.0);
    assert_eq!(p.resultado().porcentaje(), 0.0);
}

#[test]
fn rechaza_formatos_nuevos_y_archivos_danados() {
    let dir = std::env::temp_dir().join(format!("huella-formato-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ruta = dir.join("roto.huella");
    std::fs::write(&ruta, b"no es un zip").unwrap();
    assert!(matches!(
        abrir(&ruta),
        Err(huella_reporte::Error::Danado(_))
    ));

    let mut p = proyecto();
    p.manifest.formato = FORMATO + 1;
    guardar(&p, &ruta).unwrap();
    assert!(matches!(
        abrir(&ruta),
        Err(huella_reporte::Error::FormatoNuevo(n, _)) if n == FORMATO + 1
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn html_autocontenido() {
    let p = proyecto();
    let h = html::generar(&p);
    assert!(h.starts_with("<!DOCTYPE html>"));
    assert!(h.contains("<mark class=\"m\""));
    assert!(h.contains("fuente-a.txt"));
    assert!(h.contains("<svg class=\"icono\""));
    // Sin recursos externos: todo va dentro del archivo.
    assert!(!h.contains("<link "));
    assert!(!h.contains("src=\"http"));
    // El JSON incrustado no puede cerrar el <script> antes de tiempo.
    let datos = h.split("id=\"datos\">").nth(1).unwrap();
    let datos = datos.split("</script>").next().unwrap();
    assert!(datos.starts_with('['));
}

#[test]
fn texto_del_documento_intacto_en_el_html() {
    let p = proyecto();
    let h = html::generar(&p);
    let sin_etiquetas = quitar_etiquetas(&h);
    for bloque in &p.documento.bloques {
        let primeras: String = bloque
            .texto
            .split_whitespace()
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            sin_etiquetas.contains(&primeras),
            "falta «{primeras}» en el HTML"
        );
    }
}

fn quitar_etiquetas(h: &str) -> String {
    let mut s = String::new();
    let mut dentro = false;
    let mut en_sup = false;
    for (i, c) in h.char_indices() {
        if h[i..].starts_with("<sup>") {
            en_sup = true;
        } else if h[i..].starts_with("</sup>") {
            en_sup = false;
        }
        match c {
            '<' => dentro = true,
            '>' => dentro = false,
            _ if !dentro && !en_sup => s.push(c),
            _ => {}
        }
    }
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[test]
fn pdf_con_portada_y_texto() {
    let p = proyecto();
    let bytes = pdf::generar(&p);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    let texto = String::from_utf8_lossy(&bytes);
    assert!(texto.contains("/BaseFont /Helvetica-Bold"));
    // Portada y al menos una página de texto.
    let paginas = texto.matches("/Type /Page ").count();
    assert!(paginas >= 2, "{paginas} páginas");
}

#[test]
fn resumenes() {
    let p = proyecto();
    let r = resumen(&p, 10);
    assert!(r.contains("Similitud:"));
    assert!(r.contains("fuente-a.txt"));
    let json: serde_json::Value = serde_json::from_str(&resumen_json(&p)).unwrap();
    assert_eq!(json["fuentes"][0]["numero"], 1);
    assert!(json["porcentaje"].as_f64().unwrap() > 0.0);
}

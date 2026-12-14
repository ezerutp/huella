//! Lectura de un DOCX armado a mano con los casos difíciles.

use std::io::Write;

use huella_texto::{Clase, Documento, Region, TipoAviso, leer_docx};
use zip::write::SimpleFileOptions;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;

const ESTILOS: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
  <w:style w:type="paragraph" w:styleId="Ttulo1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/>
    <w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
  <w:style w:type="paragraph" w:styleId="MiTitulo"><w:name w:val="Mi título"/><w:basedOn w:val="Ttulo1"/></w:style>
  <w:style w:type="paragraph" w:styleId="Parrafo"><w:name w:val="PÁRRAFO"/><w:basedOn w:val="Normal"/>
    <w:pPr><w:ind w:firstLine="720"/></w:pPr></w:style>
  <w:style w:type="paragraph" w:styleId="Cita"><w:name w:val="Quote"/></w:style>
  <w:style w:type="paragraph" w:styleId="TDC1"><w:name w:val="toc 1"/></w:style>
  <w:style w:type="character" w:styleId="Fuerte"><w:name w:val="Strong"/></w:style>
</w:styles>"#;

const NUMERACION: &str = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:abstractNum w:abstractNumId="0">
    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1)"/></w:lvl>
  </w:abstractNum>
  <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
</w:numbering>"#;

const NOTAS: &str = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
  <w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Nota del autor.</w:t></w:r></w:p></w:footnote>
</w:footnotes>"#;

fn p(estilo: &str, contenido: &str) -> String {
    let ppr = if estilo.is_empty() {
        String::new()
    } else {
        format!(r#"<w:pPr><w:pStyle w:val="{estilo}"/></w:pPr>"#)
    };
    format!("<w:p>{ppr}{contenido}</w:p>")
}

fn r(texto: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{texto}</w:t></w:r>"#)
}

fn cuerpo() -> String {
    let sangrado = |izq: u32, texto: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Parrafo"/><w:ind w:left="{izq}" w:firstLine="0"/></w:pPr>{}</w:p>"#,
            r(texto)
        )
    };
    let lista = |texto: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>{}</w:p>"#,
            r(texto)
        )
    };
    [
        p("", &r("Universidad Nacional de Prueba")),
        p("", &format!("{}<w:r><w:br w:type=\"page\"/></w:r>", r("Trabajo de investigación"))),
        p("TDC1", &r("Referencias\t9")),
        p("Ttulo1", &r("Introducción")),
        p(
            "Parrafo",
            &[
                r("Según la autora, “leer es conversar” con otros"),
                r"<w:r><w:rPr><w:vanish/></w:rPr><w:t>OCULTO</w:t></w:r>".to_owned(),
                r"<w:del><w:r><w:delText>borrado</w:delText></w:r></w:del>".to_owned(),
                r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> ADDIN CSL_CITATION {"x":1} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#.to_owned(),
                r(" (Pérez, 2020)"),
                r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#.to_owned(),
                r#"<w:r><w:footnoteReference w:id="1"/></w:r>"#.to_owned(),
                r(" y M&amp;M."),
            ]
            .concat(),
        ),
        sangrado(
            1134,
            "Los espacios educativos deben ofrecer condiciones favorables para aprender (Pérez, 2020, p. 4).",
        ),
        sangrado(708, "Los autores indican que la lectura guiada ayudó a los estudiantes."),
        p("Cita", &r("Una cita con estilo propio.")),
        r"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Celda uno</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Celda dos</w:t></w:r></w:p></w:tc></w:tr></w:tbl>".to_owned(),
        lista("Primer elemento"),
        lista("Segundo elemento"),
        p(
            "",
            &[
                r("Antes del cuadro."),
                r#"<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t>Texto en cuadro</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>Texto en cuadro</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#.to_owned(),
            ]
            .concat(),
        ),
        r#"<w:p><w:pPr><w:pStyle w:val="MiTitulo"/><w:pageBreakBefore/></w:pPr><w:r><w:t>Referencias</w:t></w:r></w:p>"#.to_owned(),
        p("", &r("Pérez, J. (2020). Leer juntos. Editorial.")),
        p("Ttulo1", &r("Anexos")),
        p("", r#"<w:r><w:rPr><w:color w:val="FFFFFF"/></w:rPr><w:t>blanco</w:t></w:r>"#),
        p("", &r("Instrumento de evaluación")),
    ]
    .concat()
}

fn docx(cuerpo: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let opciones = SimpleFileOptions::default();
    let documento = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document {NS}><w:body>{cuerpo}</w:body></w:document>"#
    );
    for (nombre, contenido) in [
        ("word/document.xml", documento.as_str()),
        ("word/styles.xml", ESTILOS),
        ("word/numbering.xml", NUMERACION),
        ("word/footnotes.xml", NOTAS),
    ] {
        zip.start_file(nombre, opciones).unwrap();
        zip.write_all(contenido.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    buf.into_inner()
}

fn leer() -> Documento {
    leer_docx(&docx(&cuerpo())).unwrap()
}

fn bloque<'a>(doc: &'a Documento, inicio: &str) -> &'a huella_texto::Bloque {
    doc.bloques
        .iter()
        .find(|b| b.texto.starts_with(inicio))
        .unwrap_or_else(|| panic!("no hay bloque que empiece con {inicio:?}"))
}

#[test]
fn texto_sin_oculto_borrado_ni_codigos_de_campo() {
    let doc = leer();
    let b = bloque(&doc, "Según la autora");
    assert_eq!(
        b.texto,
        "Según la autora, “leer es conversar” con otros (Pérez, 2020) y M&M."
    );
    assert_eq!(b.citas.len(), 1);
    assert_eq!(&b.texto[b.citas[0].clone()], "“leer es conversar”");
}

#[test]
fn clases_de_bloque() {
    let doc = leer();
    assert_eq!(
        bloque(&doc, "Introducción").clase,
        Clase::Titulo { nivel: 1 }
    );
    // Hereda el nivel de título del estilo base; la entrada del índice no es título.
    let referencias: Vec<Clase> = doc
        .bloques
        .iter()
        .filter(|b| b.texto.starts_with("Referencias"))
        .map(|b| b.clase)
        .collect();
    assert_eq!(referencias, [Clase::Parrafo, Clase::Titulo { nivel: 1 }]);
    assert_eq!(bloque(&doc, "Los espacios").clase, Clase::CitaEnBloque);
    assert_eq!(bloque(&doc, "Los autores").clase, Clase::Parrafo);
    assert_eq!(
        bloque(&doc, "Una cita con estilo").clase,
        Clase::CitaEnBloque
    );
    assert_eq!(bloque(&doc, "Celda uno").clase, Clase::CeldaDeTabla);
    assert_eq!(bloque(&doc, "Nota del autor").clase, Clase::NotaAlPie);
    assert_eq!(bloque(&doc, "a) Primer").clase, Clase::ElementoDeLista);
    assert_eq!(bloque(&doc, "b) Segundo").clase, Clase::ElementoDeLista);
}

#[test]
fn nota_al_pie_despues_de_su_parrafo() {
    let doc = leer();
    let i = doc
        .bloques
        .iter()
        .position(|b| b.texto.starts_with("Según"))
        .unwrap();
    assert_eq!(doc.bloques[i + 1].texto, "Nota del autor.");
}

#[test]
fn cuadro_de_texto_una_sola_vez() {
    let doc = leer();
    let veces = doc
        .bloques
        .iter()
        .filter(|b| b.texto == "Texto en cuadro")
        .count();
    assert_eq!(veces, 1);
}

#[test]
fn paginas_y_regiones() {
    let doc = leer();
    assert_eq!(doc.paginas, 3);
    assert_eq!(bloque(&doc, "Universidad").region, Region::Caratula);
    assert_eq!(bloque(&doc, "Trabajo de").region, Region::Caratula);
    assert_eq!(bloque(&doc, "Introducción").pagina, 2);
    // La entrada del índice no inicia la bibliografía.
    assert_eq!(bloque(&doc, "Referencias\t9").region, Region::Cuerpo);
    assert_eq!(doc.inicio_bibliografia(), Some(3));
    assert_eq!(bloque(&doc, "Pérez, J.").region, Region::Bibliografia);
    assert_eq!(bloque(&doc, "Anexos").region, Region::Anexos);
    assert_eq!(bloque(&doc, "Instrumento").region, Region::Anexos);
}

#[test]
fn avisos_de_texto_oculto_y_blanco() {
    let doc = leer();
    let oculto = doc
        .avisos
        .iter()
        .find(|a| a.tipo == TipoAviso::TextoOculto)
        .unwrap();
    assert_eq!(oculto.cantidad, 6);
    assert_eq!(oculto.ejemplos, ["OCULTO"]);
    let blanco = doc
        .avisos
        .iter()
        .find(|a| a.tipo == TipoAviso::TextoBlanco)
        .unwrap();
    assert_eq!(blanco.cantidad, 6);
}

#[test]
fn sin_saltos_dibujados_usa_los_explicitos() {
    // Este DOCX no tiene `lastRenderedPageBreak`: las páginas salen del salto de página y
    // de `pageBreakBefore`.
    let doc = leer();
    assert_eq!(bloque(&doc, "Universidad").pagina, 1);
    assert_eq!(bloque(&doc, "Pérez, J.").pagina, 3);
}

#[test]
fn docx_sin_document_xml_da_error() {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    zip.start_file("otra.xml", SimpleFileOptions::default())
        .unwrap();
    zip.finish().unwrap();
    assert!(leer_docx(&buf.into_inner()).is_err());
}

//! Copia de un DOCX con algunos párrafos reemplazados.
//!
//! Cada [`Cambio`] dice el texto de un párrafo tal como lo leyó Huella y el texto nuevo. Se
//! recorre `word/document.xml`, se busca el párrafo por su texto (sin mayúsculas, espacios ni
//! puntuación, para tolerar diferencias de lectura) y se reemplazan sus runs por uno solo con
//! el formato del primero. Se conservan las propiedades del párrafo (estilo, sangría,
//! numeración), los marcadores y las referencias a notas al pie; lo demás del archivo se copia
//! sin tocar.

use std::io::{Cursor, Read, Write};

use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::name::ResolveResult;
use quick_xml::{NsReader, Writer};
use zip::write::SimpleFileOptions;

use crate::{Error, Result};

const DOCUMENTO: &str = "word/document.xml";

/// Un párrafo que hay que reemplazar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cambio {
    /// Texto del párrafo tal como lo leyó Huella (con la etiqueta de lista, si la tiene).
    pub original: String,
    /// Texto nuevo.
    pub nuevo: String,
}

/// Resultado de [`reemplazar_parrafos`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revisado {
    /// El DOCX nuevo.
    pub bytes: Vec<u8>,
    /// Por cada cambio, si se encontró su párrafo y se reemplazó.
    pub aplicados: Vec<bool>,
}

/// Devuelve una copia del DOCX con los párrafos de `cambios` reemplazados.
pub fn reemplazar_parrafos(docx: &[u8], cambios: &[Cambio]) -> Result<Revisado> {
    let mut zip = zip::ZipArchive::new(Cursor::new(docx))?;
    let mut xml = String::new();
    zip.by_name(DOCUMENTO)
        .map_err(|_| Error::Docx("no tiene word/document.xml".to_owned()))?
        .read_to_string(&mut xml)
        .map_err(|e| Error::Docx(format!("{DOCUMENTO}: {e}")))?;
    let (nuevo_xml, aplicados) = reemplazar_en_xml(&xml, cambios)?;

    let mut salida = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let archivo = zip.by_index_raw(i)?;
        if archivo.name()? == DOCUMENTO {
            let nombre = archivo.name()?.into_owned();
            drop(archivo);
            salida.start_file(nombre, SimpleFileOptions::default())?;
            salida
                .write_all(nuevo_xml.as_bytes())
                .map_err(|e| Error::Docx(e.to_string()))?;
        } else {
            salida.raw_copy_file(archivo)?;
        }
    }
    let bytes = salida.finish()?.into_inner();
    Ok(Revisado { bytes, aplicados })
}

/// Un evento guardado con su espacio de nombres ya resuelto.
struct Nodo {
    evento: Event<'static>,
    /// Es del espacio de nombres de `WordprocessingML`.
    w: bool,
    /// Es de markup-compatibility.
    mc: bool,
}

impl Nodo {
    fn local(&self) -> Option<String> {
        match &self.evento {
            Event::Start(e) | Event::Empty(e) => Some(e.local_name().as_ref().to_owned()),
            Event::End(e) => Some(e.local_name().as_ref().to_owned()),
            _ => None,
        }
    }

    fn es(&self, nombre: &str) -> bool {
        self.w && self.local().as_deref() == Some(nombre)
    }
}

fn reemplazar_en_xml(xml: &str, cambios: &[Cambio]) -> Result<(String, Vec<bool>)> {
    let claves: Vec<(String, String)> = cambios
        .iter()
        .map(|c| (clave(&c.original), etiqueta_de_lista(&c.original)))
        .collect();
    let mut aplicados = vec![false; cambios.len()];
    let mut lector = NsReader::from_reader(xml.as_bytes());
    let mut escritor = Writer::new(Vec::with_capacity(xml.len() + 1024));
    let mut buf = Vec::new();
    // Párrafo en curso (el de más afuera) y cuántos `w:p` hay abiertos dentro de él.
    let mut parrafo: Vec<Nodo> = Vec::new();
    let mut abiertos = 0u32;
    // Dentro de `mc:Fallback`, que repite el contenido de `mc:Choice`: se copia tal cual.
    let mut alternativa = 0u32;
    loop {
        buf.clear();
        let (ns, evento) = lector.read_resolved_event_into(&mut buf)?;
        if matches!(evento, Event::Eof) {
            break;
        }
        let nodo = Nodo {
            w: es_ns(&ns, &[NS_W, NS_W_ESTRICTO]),
            mc: es_ns(&ns, &[NS_MC]),
            evento: evento.into_owned(),
        };
        if abiertos == 0 {
            match &nodo.evento {
                Event::Start(_) if alternativa > 0 => alternativa += 1,
                Event::End(_) if alternativa > 0 => alternativa -= 1,
                Event::Start(e) if nodo.mc && e.local_name().as_ref() == "Fallback" => {
                    alternativa = 1;
                }
                Event::Start(_) if alternativa == 0 && nodo.es("p") => {
                    abiertos = 1;
                    parrafo.push(nodo);
                    continue;
                }
                _ => {}
            }
            escribir(&mut escritor, nodo.evento)?;
            continue;
        }
        if nodo.es("p") {
            match nodo.evento {
                Event::Start(_) => abiertos += 1,
                Event::End(_) => abiertos -= 1,
                _ => {}
            }
        }
        parrafo.push(nodo);
        if abiertos > 0 {
            continue;
        }
        let nodos = std::mem::take(&mut parrafo);
        let texto = texto_del_parrafo(&nodos);
        let elegido = buscar_cambio(&texto, &claves, &aplicados);
        match elegido {
            Some((i, con_etiqueta)) => {
                aplicados[i] = true;
                let nuevo = if con_etiqueta {
                    sin_etiqueta(&cambios[i].nuevo, &claves[i].1)
                } else {
                    cambios[i].nuevo.trim()
                };
                for evento in reescribir(&nodos, nuevo) {
                    escribir(&mut escritor, evento)?;
                }
            }
            None => {
                for n in nodos {
                    escribir(&mut escritor, n.evento)?;
                }
            }
        }
    }
    let xml = String::from_utf8(escritor.into_inner())
        .map_err(|e| Error::Docx(format!("{DOCUMENTO}: {e}")))?;
    Ok((xml, aplicados))
}

const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_W_ESTRICTO: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn es_ns(ns: &ResolveResult, nombres: &[&str]) -> bool {
    matches!(ns, ResolveResult::Bound(n) if nombres.contains(&n.0))
}

fn escribir(escritor: &mut Writer<Vec<u8>>, evento: Event<'_>) -> Result<()> {
    escritor
        .write_event(evento)
        .map_err(|e| Error::Docx(format!("{DOCUMENTO}: {e}")))
}

/// Texto del párrafo como lo arma el lector: solo `w:t` propios (no los de un párrafo anidado
/// ni de `mc:Fallback`), sin texto oculto.
fn texto_del_parrafo(nodos: &[Nodo]) -> String {
    let mut texto = String::new();
    let mut ruta: Vec<String> = Vec::new();
    let mut parrafos = 0u32;
    let mut alternativa = 0u32;
    let mut oculto = false;
    for n in nodos {
        match &n.evento {
            Event::Start(e) => {
                if alternativa > 0 {
                    alternativa += 1;
                    continue;
                }
                if n.mc && e.local_name().as_ref() == "Fallback" {
                    alternativa = 1;
                    continue;
                }
                let local = if n.w {
                    e.local_name().as_ref().to_owned()
                } else {
                    String::new()
                };
                match local.as_str() {
                    "p" => parrafos += 1,
                    "r" => oculto = false,
                    _ => {}
                }
                vacio(&mut texto, &ruta, local.as_str(), e, parrafos, &mut oculto);
                ruta.push(local);
            }
            Event::Empty(e) => {
                if alternativa == 0 && n.w {
                    vacio(
                        &mut texto,
                        &ruta,
                        e.local_name().as_ref(),
                        e,
                        parrafos,
                        &mut oculto,
                    );
                }
            }
            Event::End(e) => {
                if alternativa > 0 {
                    alternativa -= 1;
                    continue;
                }
                if n.w && e.local_name().as_ref() == "p" {
                    parrafos = parrafos.saturating_sub(1);
                }
                ruta.pop();
            }
            Event::Text(t)
                if alternativa == 0 && parrafos == 1 && !oculto && padre(&ruta) == "t" =>
            {
                texto.push_str(&t.xml10_content());
            }
            Event::GeneralRef(r)
                if alternativa == 0 && parrafos == 1 && !oculto && padre(&ruta) == "t" =>
            {
                let c = match r.resolve_char_ref() {
                    Ok(Some(c)) => c.to_string(),
                    _ => quick_xml::escape::resolve_predefined_entity(&r.xml10_content())
                        .unwrap_or_default()
                        .to_owned(),
                };
                texto.push_str(&c);
            }
            _ => {}
        }
    }
    texto
}

fn padre(ruta: &[String]) -> &str {
    ruta.last().map_or("", String::as_str)
}

/// Lo que aportan al texto los elementos sin contenido (o abiertos que se tratan igual).
fn vacio(
    texto: &mut String,
    ruta: &[String],
    local: &str,
    e: &BytesStart,
    parrafos: u32,
    oculto: &mut bool,
) {
    if parrafos != 1 {
        return;
    }
    let en_run = padre(ruta) == "r";
    match local {
        "vanish" | "specVanish" if padre(ruta) == "rPr" => {
            *oculto = activo(e);
        }
        "tab" if en_run && !*oculto => texto.push('\t'),
        "br" | "cr" if en_run && !*oculto => {
            let pagina = e
                .attributes()
                .flatten()
                .any(|a| a.key.local_name().as_ref() == "type" && a.value.as_ref() == "page");
            if !pagina {
                texto.push('\n');
            }
        }
        "noBreakHyphen" if en_run && !*oculto => texto.push('-'),
        _ => {}
    }
}

/// Una propiedad booleana de Word (`<w:vanish/>` o `<w:vanish w:val="true"/>`).
fn activo(e: &BytesStart) -> bool {
    !e.attributes().flatten().any(|a| {
        a.key.local_name().as_ref() == "val" && matches!(a.value.as_ref(), "0" | "false" | "off")
    })
}

/// Texto reducido a letras y números en minúscula, para comparar sin depender de espacios,
/// comillas ni guiones.
fn clave(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Primera palabra del texto si parece una etiqueta de lista ("1.", "a)", "•", "1.2.").
fn etiqueta_de_lista(texto: &str) -> String {
    let Some(primera) = texto.split_whitespace().next() else {
        return String::new();
    };
    let corta = primera.chars().count() <= 6;
    let parece = primera
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | ')' | '-' | '•' | '–' | '·' | '▪' | '◦'))
        || !primera.chars().any(char::is_alphanumeric);
    if corta && parece {
        primera.to_owned()
    } else {
        String::new()
    }
}

/// El texto nuevo sin la etiqueta de lista, que en el DOCX pone la numeración.
fn sin_etiqueta<'a>(nuevo: &'a str, etiqueta: &str) -> &'a str {
    let nuevo = nuevo.trim();
    if etiqueta.is_empty() {
        return nuevo;
    }
    nuevo
        .strip_prefix(etiqueta)
        .map_or(nuevo, |resto| resto.trim_start())
}

/// El primer cambio pendiente que corresponde al párrafo, y si coincidió sin la etiqueta de
/// lista.
fn buscar_cambio(
    texto: &str,
    claves: &[(String, String)],
    aplicados: &[bool],
) -> Option<(usize, bool)> {
    let propia = clave(texto);
    if propia.is_empty() {
        return None;
    }
    claves
        .iter()
        .enumerate()
        .filter(|(i, _)| !aplicados[*i])
        .find_map(|(i, (c, etiqueta))| {
            if *c == propia {
                return Some((i, false));
            }
            let sin = c.strip_prefix(clave(etiqueta).as_str())?;
            (!etiqueta.is_empty() && sin == propia).then_some((i, true))
        })
}

/// Elementos de un run que no son texto y hay que conservar.
const CONSERVAR_EN_RUN: &[&str] = &[
    "footnoteReference",
    "endnoteReference",
    "commentReference",
    "drawing",
    "pict",
    "object",
];

/// El párrafo con el texto nuevo en un solo run, después de sus propiedades.
#[allow(clippy::too_many_lines)]
fn reescribir(nodos: &[Nodo], nuevo: &str) -> Vec<Event<'static>> {
    let prefijo = match &nodos[0].evento {
        Event::Start(e) => {
            let nombre = e.name();
            nombre
                .prefix()
                .map(|p| format!("{}:", p.as_ref()))
                .unwrap_or_default()
        }
        _ => String::new(),
    };
    // Hijos directos del párrafo: rangos [inicio, fin] en `nodos`.
    let mut hijos: Vec<(usize, usize)> = Vec::new();
    let mut profundidad = 0i32;
    let mut inicio = 0;
    for (i, n) in nodos.iter().enumerate().skip(1).take(nodos.len() - 2) {
        match &n.evento {
            Event::Start(_) => {
                if profundidad == 0 {
                    inicio = i;
                }
                profundidad += 1;
            }
            Event::End(_) => {
                profundidad -= 1;
                if profundidad == 0 {
                    hijos.push((inicio, i));
                }
            }
            Event::Empty(_) if profundidad == 0 => hijos.push((i, i)),
            _ => {}
        }
    }

    let formato = formato_del_texto(nodos);
    let mut salida: Vec<Event<'static>> = Vec::with_capacity(nodos.len());
    let mut quedan: Vec<&[Nodo]> = Vec::new();
    let mut propiedades: Option<&[Nodo]> = None;
    // Saltos de página que dibujó Word antes y después del primer texto, en lo que se quita:
    // se conservan para que el párrafo y los siguientes sigan en la misma página.
    let (mut saltos_antes, mut saltos_despues) = (0, 0);
    let mut con_texto = false;
    for &(a, b) in &hijos {
        let hijo = &nodos[a..=b];
        let cabeza = &hijo[0];
        let local = cabeza.local().unwrap_or_default();
        let queda = if cabeza.w && local == "pPr" {
            propiedades = Some(hijo);
            true
        } else if cabeza.w && local == "r" {
            hijo.iter().any(|n| {
                n.w && n
                    .local()
                    .is_some_and(|l| CONSERVAR_EN_RUN.contains(&l.as_str()))
            })
        } else {
            // Marcadores y rangos de comentarios: pueden abrir en un párrafo y cerrar en otro.
            matches!(cabeza.evento, Event::Empty(_))
                && (local.ends_with("Start") || local.ends_with("End"))
        };
        if queda {
            if local != "pPr" {
                quedan.push(hijo);
            }
            continue;
        }
        for n in hijo {
            if n.es("t") {
                con_texto = true;
            } else if n.es("lastRenderedPageBreak") {
                if con_texto {
                    saltos_despues += 1;
                } else {
                    saltos_antes += 1;
                }
            }
        }
    }

    let (Some(apertura), Some(cierre)) = (nodos.first(), nodos.last()) else {
        return Vec::new();
    };
    salida.push(apertura.evento.clone());
    if let Some(p) = propiedades {
        salida.extend(p.iter().map(|n| n.evento.clone()));
    }
    let etiqueta = |nombre: &str| format!("{prefijo}{nombre}");
    let saltos = |salida: &mut Vec<Event<'static>>, n: usize| {
        if n > 0 {
            salida.push(Event::Start(BytesStart::new(etiqueta("r"))));
            for _ in 0..n {
                salida.push(Event::Empty(BytesStart::new(etiqueta(
                    "lastRenderedPageBreak",
                ))));
            }
            salida.push(Event::End(BytesEnd::new(etiqueta("r"))));
        }
    };
    saltos(&mut salida, saltos_antes);
    salida.push(Event::Start(BytesStart::new(etiqueta("r"))));
    salida.extend(formato);
    for (i, linea) in nuevo.split('\n').enumerate() {
        if i > 0 {
            salida.push(Event::Empty(BytesStart::new(etiqueta("br"))));
        }
        for (j, parte) in linea.split('\t').enumerate() {
            if j > 0 {
                salida.push(Event::Empty(BytesStart::new(etiqueta("tab"))));
            }
            if parte.is_empty() {
                continue;
            }
            let mut t = BytesStart::new(etiqueta("t"));
            t.push_attribute(("xml:space", "preserve"));
            salida.push(Event::Start(t));
            salida.push(Event::Text(BytesText::new(parte).into_owned()));
            salida.push(Event::End(BytesEnd::new(etiqueta("t"))));
        }
    }
    salida.push(Event::End(BytesEnd::new(etiqueta("r"))));
    saltos(&mut salida, saltos_despues);
    for hijo in quedan {
        salida.extend(hijo.iter().map(|n| n.evento.clone()));
    }
    salida.push(cierre.evento.clone());
    salida
}

/// `w:rPr` del primer run con texto, sin estilo de hipervínculo ni marca de oculto.
fn formato_del_texto(nodos: &[Nodo]) -> Vec<Event<'static>> {
    let mut i = 0;
    while i < nodos.len() {
        if nodos[i].es("r") && matches!(nodos[i].evento, Event::Start(_)) {
            let fin = cierre(nodos, i);
            let run = &nodos[i..=fin];
            if run.iter().any(|n| n.es("t")) {
                return propiedades_de_run(run);
            }
            i = fin;
        }
        i += 1;
    }
    Vec::new()
}

/// Índice del `End` que cierra el `Start` en `inicio`.
fn cierre(nodos: &[Nodo], inicio: usize) -> usize {
    let mut profundidad = 0i32;
    for (i, n) in nodos.iter().enumerate().skip(inicio) {
        match n.evento {
            Event::Start(_) => profundidad += 1,
            Event::End(_) => {
                profundidad -= 1;
                if profundidad == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    nodos.len() - 1
}

fn propiedades_de_run(run: &[Nodo]) -> Vec<Event<'static>> {
    let Some(inicio) = run
        .iter()
        .position(|n| n.es("rPr") && matches!(n.evento, Event::Start(_)))
    else {
        return Vec::new();
    };
    let fin = cierre(run, inicio);
    run[inicio..=fin]
        .iter()
        .filter(|n| {
            let Some(local) = n.local() else { return true };
            if !n.w {
                return true;
            }
            match local.as_str() {
                "vanish" | "specVanish" | "webHidden" => false,
                "rStyle" => match &n.evento {
                    Event::Empty(e) => !e.attributes().flatten().any(|a| {
                        a.key.local_name().as_ref() == "val"
                            && a.value.to_lowercase().contains("perv")
                    }),
                    _ => true,
                },
                _ => true,
            }
        })
        .map(|n| n.evento.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

    fn documento(cuerpo: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <w:document {W}><w:body>{cuerpo}<w:sectPr/></w:body></w:document>"
        )
    }

    fn cambio(original: &str, nuevo: &str) -> Cambio {
        Cambio {
            original: original.to_owned(),
            nuevo: nuevo.to_owned(),
        }
    }

    #[test]
    fn sin_cambios_el_xml_queda_igual() {
        let xml = documento(
            "<w:p><w:pPr><w:pStyle w:val=\"Normal\"/></w:pPr><w:r><w:t xml:space=\"preserve\">Hola &amp; adiós</w:t></w:r></w:p>",
        );
        let (nuevo, aplicados) = reemplazar_en_xml(&xml, &[]).unwrap();
        assert_eq!(nuevo, xml);
        assert_eq!(aplicados, [false; 0]);
    }

    #[test]
    fn reemplaza_el_parrafo_con_el_formato_del_primer_run() {
        let xml = documento(
            "<w:p><w:r><w:t>Otro párrafo.</w:t></w:r></w:p>\
             <w:p><w:pPr><w:jc w:val=\"both\"/></w:pPr>\
             <w:bookmarkStart w:id=\"1\" w:name=\"m\"/>\
             <w:r><w:rPr><w:rFonts w:ascii=\"Arial\"/></w:rPr><w:t xml:space=\"preserve\">La lectura es </w:t></w:r>\
             <w:hyperlink r:id=\"x\" xmlns:r=\"r\"><w:r><w:rPr><w:rStyle w:val=\"Hipervnculo\"/></w:rPr><w:t>un proceso</w:t></w:r></w:hyperlink>\
             <w:r><w:t>.</w:t></w:r>\
             <w:r><w:rPr><w:rStyle w:val=\"Refdenotaalpie\"/></w:rPr><w:footnoteReference w:id=\"2\"/></w:r>\
             <w:bookmarkEnd w:id=\"1\"/></w:p>",
        );
        let (nuevo, aplicados) = reemplazar_en_xml(
            &xml,
            &[cambio(
                "La lectura es un proceso.",
                "Leer es un proceso <activo> & complejo.",
            )],
        )
        .unwrap();
        assert_eq!(aplicados, [true]);
        assert!(nuevo.contains("<w:p><w:r><w:t>Otro párrafo.</w:t></w:r></w:p>"));
        assert!(nuevo.contains(
            "<w:pPr><w:jc w:val=\"both\"/></w:pPr>\
             <w:r><w:rPr><w:rFonts w:ascii=\"Arial\"/></w:rPr>\
             <w:t xml:space=\"preserve\">Leer es un proceso &lt;activo&gt; &amp; complejo.</w:t></w:r>\
             <w:bookmarkStart w:id=\"1\" w:name=\"m\"/>\
             <w:r><w:rPr><w:rStyle w:val=\"Refdenotaalpie\"/></w:rPr><w:footnoteReference w:id=\"2\"/></w:r>\
             <w:bookmarkEnd w:id=\"1\"/></w:p>"
        ));
        assert!(!nuevo.contains("hyperlink"));
    }

    #[test]
    fn encuentra_el_parrafo_aunque_cambien_espacios_y_la_etiqueta_de_lista() {
        let xml = documento(
            "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"3\"/></w:numPr></w:pPr>\
             <w:r><w:t xml:space=\"preserve\">Primer  </w:t></w:r><w:r><w:tab/><w:t>objetivo</w:t></w:r></w:p>",
        );
        let (nuevo, aplicados) = reemplazar_en_xml(
            &xml,
            &[
                cambio("No existe", "x"),
                cambio("1. Primer objetivo", "1. El objetivo inicial"),
            ],
        )
        .unwrap();
        assert_eq!(aplicados, [false, true]);
        assert!(nuevo.contains("<w:t xml:space=\"preserve\">El objetivo inicial</w:t>"));
        assert!(nuevo.contains("<w:numId w:val=\"3\"/>"));
    }

    #[test]
    fn dos_parrafos_iguales_se_reemplazan_en_orden() {
        let xml = documento(
            "<w:p><w:r><w:t>Igual.</w:t></w:r></w:p><w:p><w:r><w:t>Igual.</w:t></w:r></w:p>",
        );
        let (nuevo, aplicados) = reemplazar_en_xml(
            &xml,
            &[cambio("Igual.", "Primero."), cambio("Igual.", "Segundo.")],
        )
        .unwrap();
        assert_eq!(aplicados, [true, true]);
        let primero = nuevo.find("Primero.").unwrap();
        let segundo = nuevo.find("Segundo.").unwrap();
        assert!(primero < segundo);
    }

    #[test]
    fn no_toca_parrafos_vacios() {
        let xml = documento("<w:p/><w:p><w:r><w:t> </w:t></w:r></w:p>");
        let (nuevo, aplicados) = reemplazar_en_xml(&xml, &[cambio("Algo", "Otra cosa")]).unwrap();
        assert_eq!(aplicados, [false]);
        assert_eq!(nuevo, xml);
    }
}

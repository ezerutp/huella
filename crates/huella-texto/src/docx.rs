//! Lector de DOCX: `word/document.xml`, estilos y notas.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::ResolveResult;

use crate::numeracion::Numeraciones;
use crate::segmentar::Crudo;
use crate::{Aviso, Error, Result, TipoAviso};

const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_W_ESTRICTO: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// Sangría mínima (en veinteavos de punto) para considerar un párrafo sangrado como cita:
/// unos 1,2 cm.
const SANGRIA_CITA: i32 = 680;

pub(crate) fn leer(bytes: &[u8]) -> Result<(Vec<Crudo>, Vec<Aviso>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let documento = leer_parte(&mut zip, "word/document.xml")?
        .ok_or_else(|| Error::Docx("no tiene word/document.xml".to_owned()))?;
    let estilos = match leer_parte(&mut zip, "word/styles.xml")? {
        Some(xml) => leer_estilos(&xml)?,
        None => HashMap::new(),
    };
    let mut notas = HashMap::new();
    for (parte, tipo) in [
        ("word/footnotes.xml", TipoNota::Pie),
        ("word/endnotes.xml", TipoNota::Final),
    ] {
        if let Some(xml) = leer_parte(&mut zip, parte)? {
            for (id, textos) in leer_notas(&xml)? {
                notas.insert((tipo, id), textos);
            }
        }
    }

    let mut numeraciones = match leer_parte(&mut zip, "word/numbering.xml")? {
        Some(xml) => Numeraciones::leer(&xml)?,
        None => Numeraciones::default(),
    };

    let mut lector = Lector::new(&documento);
    lector.recorrer(Modo::Documento)?;
    let usar_saltos_dibujados = lector.saltos_dibujados > 0;

    let mut crudos = Vec::with_capacity(lector.parrafos.len());
    for p in lector.parrafos {
        let pagina = 1 + if usar_saltos_dibujados {
            p.saltos_dibujados
        } else {
            p.saltos_explicitos
        };
        let referencias = p.notas.clone();
        crudos.push(p.en_crudo(&estilos, &mut numeraciones, pagina));
        for nota in referencias {
            for texto in notas.get(&nota).into_iter().flatten() {
                let mut c = Crudo::nuevo(texto.clone(), pagina);
                c.nota = true;
                crudos.push(c);
            }
        }
    }

    let mut avisos = Vec::new();
    if lector.oculto > 0 {
        avisos.push(Aviso {
            tipo: TipoAviso::TextoOculto,
            cantidad: lector.oculto,
            ejemplos: lector.ejemplos_oculto,
        });
    }
    if lector.blanco > 0 {
        avisos.push(Aviso {
            tipo: TipoAviso::TextoBlanco,
            cantidad: lector.blanco,
            ejemplos: lector.ejemplos_blanco,
        });
    }
    Ok((crudos, avisos))
}

fn leer_parte(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, nombre: &str) -> Result<Option<String>> {
    let mut archivo = match zip.by_name(nombre) {
        Ok(a) => a,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut xml = String::new();
    archivo
        .read_to_string(&mut xml)
        .map_err(|e| Error::Docx(format!("{nombre}: {e}")))?;
    Ok(Some(xml))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum TipoNota {
    Pie,
    Final,
}

/// Sangrías en veinteavos de punto; `None` si no se indican.
#[derive(Debug, Clone, Copy, Default)]
struct Sangria {
    izquierda: Option<i32>,
    primera_linea: Option<i32>,
}

impl Sangria {
    fn leer(e: &BytesStart) -> Self {
        let mut s = Self::default();
        for (nombre, valor) in atributos(e) {
            let Ok(n) = valor.parse::<i32>() else {
                continue;
            };
            match nombre.as_str() {
                "left" | "start" => s.izquierda = Some(n),
                "firstLine" => s.primera_linea = Some(n),
                "hanging" => s.primera_linea = Some(-n),
                _ => {}
            }
        }
        s
    }

    /// Completa lo que falta con la sangría heredada.
    fn sobre(self, base: Sangria) -> Sangria {
        Sangria {
            izquierda: self.izquierda.or(base.izquierda),
            primera_linea: self.primera_linea.or(base.primera_linea),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Estilo {
    nombre: String,
    basado_en: Option<String>,
    nivel_esquema: Option<u8>,
    sangria: Sangria,
    numero: Numero,
}

/// Numeración de un párrafo o estilo (`w:numPr`).
#[derive(Debug, Clone, Default)]
struct Numero {
    /// `numId`; `"0"` quita la numeración heredada.
    id: Option<String>,
    nivel: Option<usize>,
}

impl Numero {
    fn sobre(&self, base: &Numero) -> Numero {
        Numero {
            id: self.id.clone().or_else(|| base.id.clone()),
            nivel: self.nivel.or(base.nivel),
        }
    }
}

/// Propiedades de un estilo resueltas con su cadena de herencia.
#[derive(Debug, Default)]
struct EstiloResuelto {
    nivel_titulo: Option<u8>,
    sangria: Sangria,
    numero: Numero,
    cita: bool,
    indice: bool,
}

fn resolver_estilo(estilos: &HashMap<String, Estilo>, id: &str) -> EstiloResuelto {
    let mut r = EstiloResuelto::default();
    let mut actual = Some(id.to_owned());
    for profundidad in 0..12 {
        let Some(estilo) = actual.as_deref().and_then(|id| estilos.get(id)) else {
            break;
        };
        let nombre = estilo.nombre.to_lowercase();
        if profundidad == 0 {
            r.cita = matches!(
                nombre.as_str(),
                "quote"
                    | "intense quote"
                    | "block text"
                    | "cita"
                    | "cita destacada"
                    | "texto de bloque"
            );
            r.indice = nombre.starts_with("toc")
                || nombre.starts_with("tdc")
                || nombre.starts_with("índice");
        }
        r.nivel_titulo = r
            .nivel_titulo
            .or(estilo.nivel_esquema.map(|n| n + 1))
            .or_else(|| nivel_por_nombre(&nombre));
        r.sangria = r.sangria.sobre(estilo.sangria);
        r.numero = r.numero.sobre(&estilo.numero);
        actual.clone_from(&estilo.basado_en);
    }
    r
}

/// `heading 2`, `título 2`, `titulo 2` → 2.
fn nivel_por_nombre(nombre: &str) -> Option<u8> {
    let resto = ["heading ", "título ", "titulo "]
        .iter()
        .find_map(|p| nombre.strip_prefix(p))?;
    resto
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=9).contains(n))
}

fn leer_estilos(xml: &str) -> Result<HashMap<String, Estilo>> {
    let mut lector = NsReader::from_str(xml);
    let mut estilos = HashMap::new();
    let mut actual: Option<(String, Estilo)> = None;
    let mut en_ppr = false;
    loop {
        let (ns, evento) = lector.read_resolved_event()?;
        match evento {
            Event::Start(ref e) | Event::Empty(ref e) if es_w(&ns) => {
                let vacio = matches!(evento, Event::Empty(_));
                let nombre = e.local_name();
                match (nombre.as_ref(), actual.as_mut()) {
                    ("style", _) => {
                        let attrs = atributos(e);
                        let es_parrafo = valor(&attrs, "type").is_none_or(|t| t == "paragraph");
                        actual = valor(&attrs, "styleId")
                            .filter(|_| es_parrafo)
                            .map(|id| (id.to_owned(), Estilo::default()));
                    }
                    ("name", Some((_, est))) => est.nombre = val(e).unwrap_or_default(),
                    ("basedOn", Some((_, est))) => est.basado_en = val(e),
                    ("pPr", Some(_)) if !vacio => en_ppr = true,
                    ("outlineLvl", Some((_, est))) if en_ppr => {
                        est.nivel_esquema = val(e).and_then(|v| v.parse().ok()).filter(|n| *n < 9);
                    }
                    ("ind", Some((_, est))) if en_ppr => est.sangria = Sangria::leer(e),
                    ("numId", Some((_, est))) if en_ppr => est.numero.id = val(e),
                    ("ilvl", Some((_, est))) if en_ppr => {
                        est.numero.nivel = val(e).and_then(|v| v.parse().ok());
                    }
                    _ => {}
                }
            }
            Event::End(ref e) if es_w(&ns) => match e.local_name().as_ref() {
                "style" => {
                    if let Some((id, estilo)) = actual.take() {
                        estilos.insert(id, estilo);
                    }
                }
                "pPr" => en_ppr = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(estilos)
}

fn leer_notas(xml: &str) -> Result<Vec<(String, Vec<String>)>> {
    let mut lector = Lector::new(xml);
    lector.recorrer(Modo::Notas)?;
    let mut notas: Vec<(String, Vec<String>)> = Vec::new();
    for p in lector.parrafos {
        let Some(id) = p.nota_id else { continue };
        match notas.last_mut() {
            Some((ultimo, textos)) if *ultimo == id => textos.push(p.texto),
            _ => notas.push((id, vec![p.texto])),
        }
    }
    Ok(notas)
}

fn es_w(ns: &ResolveResult) -> bool {
    matches!(ns, ResolveResult::Bound(n) if n.0 == NS_W || n.0 == NS_W_ESTRICTO)
}

fn es_mc(ns: &ResolveResult) -> bool {
    matches!(ns, ResolveResult::Bound(n) if n.0 == NS_MC)
}

fn atributos(e: &BytesStart) -> Vec<(String, String)> {
    e.attributes()
        .flatten()
        .map(|a| {
            let nombre = a.key.local_name().as_ref().to_owned();
            let valor = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(std::borrow::Cow::into_owned)
                .unwrap_or_default();
            (nombre, valor)
        })
        .collect()
}

fn valor<'a>(attrs: &'a [(String, String)], nombre: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(n, _)| n == nombre)
        .map(|(_, v)| v.as_str())
}

/// Valor de `w:val`.
fn val(e: &BytesStart) -> Option<String> {
    valor(&atributos(e), "val").map(str::to_owned)
}

/// Propiedades booleanas como `<w:vanish/>` o `<w:vanish w:val="false"/>`.
fn activo(e: &BytesStart) -> bool {
    val(e).is_none_or(|v| !matches!(v.as_str(), "0" | "false" | "off"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Modo {
    Documento,
    Notas,
}

/// Elementos que importan para saber en qué contexto aparece un texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etiqueta {
    Parrafo,
    PropParrafo,
    Run,
    PropRun,
    Texto,
    SeccionEnParrafo,
    Numeracion,
    Otra,
}

#[derive(Debug, Default)]
struct Parrafo {
    texto: String,
    estilo: Option<String>,
    nivel_esquema: Option<u8>,
    sangria: Sangria,
    numero: Numero,
    tabla: bool,
    nota_id: Option<String>,
    notas: Vec<(TipoNota, String)>,
    /// Página según los saltos que dibujó Word al guardar.
    saltos_dibujados: u32,
    /// Página según los saltos de página y de sección explícitos.
    saltos_explicitos: u32,
    con_pagina: bool,
    /// Hay un salto de sección al final del párrafo que empieza página nueva.
    salto_seccion: bool,
}

impl Parrafo {
    fn en_crudo(
        self,
        estilos: &HashMap<String, Estilo>,
        numeraciones: &mut Numeraciones,
        pagina: u32,
    ) -> Crudo {
        let estilo = self
            .estilo
            .as_deref()
            .map(|id| resolver_estilo(estilos, id))
            .unwrap_or_default();
        let sangria = self.sangria.sobre(estilo.sangria);
        let izquierda = sangria.izquierda.unwrap_or(0);
        let primera = sangria.primera_linea.unwrap_or(0);
        let numero = self.numero.sobre(&estilo.numero);
        let num_id = numero.id.filter(|id| id != "0");
        let lista = num_id.is_some();
        let mut texto = self.texto;
        if let Some(id) = num_id {
            // El contador avanza aunque el párrafo esté vacío, como en Word.
            let etiqueta = numeraciones.siguiente(&id, numero.nivel.unwrap_or(0));
            if let Some(etiqueta) = etiqueta.filter(|_| !texto.trim().is_empty()) {
                texto = format!("{etiqueta} {}", texto.trim_start());
            }
        }
        // Sangría izquierda grande sin sangría de primera línea. Para que sea cita en bloque
        // además tiene que terminar en una referencia (ver `segmentar`).
        let sangrado = !lista && izquierda >= SANGRIA_CITA && primera.abs() < 200;
        Crudo {
            texto,
            pagina,
            nivel_titulo: self.nivel_esquema.map(|n| n + 1).or(estilo.nivel_titulo),
            sangrado,
            estilo_cita: estilo.cita,
            lista,
            tabla: self.tabla,
            nota: false,
            indice: estilo.indice,
        }
    }
}

struct Lector<'a> {
    xml: NsReader<&'a [u8]>,
    ruta: Vec<Etiqueta>,
    abiertos: Vec<Parrafo>,
    parrafos: Vec<Parrafo>,
    tablas: u32,
    /// Profundidad dentro de `mc:Fallback`, que repite el contenido de `mc:Choice`.
    en_alternativa: u32,
    saltos_dibujados: u32,
    saltos_explicitos: u32,
    nota_actual: Option<String>,
    run_oculto: bool,
    run_blanco: bool,
    oculto: usize,
    ejemplos_oculto: Vec<String>,
    blanco: usize,
    ejemplos_blanco: Vec<String>,
}

impl<'a> Lector<'a> {
    fn new(xml: &'a str) -> Self {
        Self {
            xml: NsReader::from_reader(xml.as_bytes()),
            ruta: Vec::new(),
            abiertos: Vec::new(),
            parrafos: Vec::new(),
            tablas: 0,
            en_alternativa: 0,
            saltos_dibujados: 0,
            saltos_explicitos: 0,
            nota_actual: None,
            run_oculto: false,
            run_blanco: false,
            oculto: 0,
            ejemplos_oculto: Vec::new(),
            blanco: 0,
            ejemplos_blanco: Vec::new(),
        }
    }

    fn dentro_de(&self, etiqueta: Etiqueta) -> bool {
        self.ruta.contains(&etiqueta)
    }

    fn padre_es(&self, etiqueta: Etiqueta) -> bool {
        self.ruta.last() == Some(&etiqueta)
    }

    fn recorrer(&mut self, modo: Modo) -> Result<()> {
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let (ns, evento) = self.xml.read_resolved_event_into(&mut buf)?;
            let ns_w = es_w(&ns);
            let ns_mc = es_mc(&ns);
            match evento {
                Event::Start(e) => {
                    if self.en_alternativa > 0 {
                        self.en_alternativa += 1;
                        continue;
                    }
                    if ns_mc && e.local_name().as_ref() == "Fallback" {
                        self.en_alternativa = 1;
                        continue;
                    }
                    let etiqueta = if ns_w {
                        self.abrir(&e, modo)
                    } else {
                        Etiqueta::Otra
                    };
                    self.ruta.push(etiqueta);
                }
                Event::Empty(e) => {
                    if self.en_alternativa == 0 && ns_w {
                        self.vacio(&e);
                    }
                }
                Event::End(e) => {
                    if self.en_alternativa > 0 {
                        self.en_alternativa -= 1;
                        continue;
                    }
                    if ns_w {
                        self.cerrar(e.local_name().as_ref());
                    }
                    self.ruta.pop();
                }
                Event::Text(t) => {
                    if self.en_alternativa == 0 && self.padre_es(Etiqueta::Texto) {
                        let texto = t.xml10_content();
                        self.agregar_texto(&texto);
                    }
                }
                Event::GeneralRef(r) => {
                    if self.en_alternativa == 0 && self.padre_es(Etiqueta::Texto) {
                        let texto = match r.resolve_char_ref() {
                            Ok(Some(c)) => c.to_string(),
                            _ => quick_xml::escape::resolve_predefined_entity(&r.xml10_content())
                                .unwrap_or_default()
                                .to_owned(),
                        };
                        self.agregar_texto(&texto);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(())
    }

    fn abrir(&mut self, e: &BytesStart, modo: Modo) -> Etiqueta {
        let nombre = e.local_name();
        match nombre.as_ref() {
            "p" => {
                self.abiertos.push(Parrafo {
                    tabla: self.tablas > 0,
                    nota_id: self.nota_actual.clone(),
                    ..Parrafo::default()
                });
                Etiqueta::Parrafo
            }
            "pPr" => Etiqueta::PropParrafo,
            "r" => {
                self.run_oculto = false;
                self.run_blanco = false;
                Etiqueta::Run
            }
            "rPr" => Etiqueta::PropRun,
            "t" => Etiqueta::Texto,
            "tbl" => {
                self.tablas += 1;
                Etiqueta::Otra
            }
            "numPr" if self.padre_es(Etiqueta::PropParrafo) => Etiqueta::Numeracion,
            "sectPr" if self.padre_es(Etiqueta::PropParrafo) => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.salto_seccion = true;
                }
                Etiqueta::SeccionEnParrafo
            }
            "footnote" | "endnote" if modo == Modo::Notas => {
                let attrs = atributos(e);
                let separador = valor(&attrs, "type").is_some_and(|t| t != "normal");
                self.nota_actual = valor(&attrs, "id")
                    .filter(|_| !separador)
                    .map(str::to_owned);
                Etiqueta::Otra
            }
            _ => {
                self.vacio(e);
                Etiqueta::Otra
            }
        }
    }

    /// Elementos sin contenido de texto (o que se tratan igual abiertos que vacíos).
    #[allow(clippy::too_many_lines)]
    fn vacio(&mut self, e: &BytesStart) {
        let nombre = e.local_name();
        let en_prop_parrafo = self.padre_es(Etiqueta::PropParrafo);
        let en_prop_run = self.padre_es(Etiqueta::PropRun) && self.dentro_de(Etiqueta::Run);
        let en_run = self.padre_es(Etiqueta::Run);
        match nombre.as_ref() {
            "pStyle" if en_prop_parrafo => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.estilo = val(e);
                }
            }
            "outlineLvl" if en_prop_parrafo => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.nivel_esquema = val(e).and_then(|v| v.parse().ok()).filter(|n| *n < 9);
                }
            }
            "ind" if en_prop_parrafo => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.sangria = Sangria::leer(e);
                }
            }
            "numId" if self.padre_es(Etiqueta::Numeracion) => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.numero.id = val(e);
                }
            }
            "ilvl" if self.padre_es(Etiqueta::Numeracion) => {
                if let Some(p) = self.abiertos.last_mut() {
                    p.numero.nivel = val(e).and_then(|v| v.parse().ok());
                }
            }
            "pageBreakBefore" if en_prop_parrafo && activo(e) => self.saltos_explicitos += 1,
            "type" if self.padre_es(Etiqueta::SeccionEnParrafo) => {
                if val(e).as_deref() == Some("continuous") {
                    if let Some(p) = self.abiertos.last_mut() {
                        p.salto_seccion = false;
                    }
                }
            }
            "vanish" | "specVanish" if en_prop_run => self.run_oculto = activo(e),
            "color" if en_prop_run => {
                self.run_blanco = val(e).is_some_and(|v| v.eq_ignore_ascii_case("FFFFFF"));
            }
            "tab" if en_run => self.agregar_texto("\t"),
            "br" | "cr" if en_run => {
                let es_pagina = valor(&atributos(e), "type") == Some("page");
                if es_pagina {
                    self.saltos_explicitos += 1;
                } else {
                    self.agregar_texto("\n");
                }
            }
            "noBreakHyphen" if en_run => self.agregar_texto("-"),
            "lastRenderedPageBreak" => self.saltos_dibujados += 1,
            "footnoteReference" | "endnoteReference" => {
                let tipo = if nombre.as_ref() == "footnoteReference" {
                    TipoNota::Pie
                } else {
                    TipoNota::Final
                };
                if let (Some(id), Some(p)) = (valor(&atributos(e), "id"), self.abiertos.last_mut())
                {
                    p.notas.push((tipo, id.to_owned()));
                }
            }
            _ => {}
        }
    }

    fn cerrar(&mut self, nombre: &str) {
        match nombre {
            "p" => {
                if let Some(mut p) = self.abiertos.pop() {
                    if !p.con_pagina {
                        p.saltos_dibujados = self.saltos_dibujados;
                        p.saltos_explicitos = self.saltos_explicitos;
                    }
                    if p.salto_seccion {
                        self.saltos_explicitos += 1;
                    }
                    self.parrafos.push(p);
                }
            }
            "tbl" => self.tablas = self.tablas.saturating_sub(1),
            "footnote" | "endnote" => self.nota_actual = None,
            _ => {}
        }
    }

    fn agregar_texto(&mut self, texto: &str) {
        if self.run_oculto {
            let n = texto.chars().filter(|c| !c.is_whitespace()).count();
            if n > 0 {
                self.oculto += n;
                if self.ejemplos_oculto.len() < 5 {
                    self.ejemplos_oculto.push(texto.trim().to_owned());
                }
            }
            return;
        }
        if self.run_blanco {
            let n = texto.chars().filter(|c| !c.is_whitespace()).count();
            if n > 0 {
                self.blanco += n;
                if self.ejemplos_blanco.len() < 5 {
                    self.ejemplos_blanco.push(texto.trim().to_owned());
                }
            }
        }
        let (dibujados, explicitos) = (self.saltos_dibujados, self.saltos_explicitos);
        if let Some(p) = self.abiertos.last_mut() {
            if !p.con_pagina && texto.chars().any(|c| !c.is_whitespace()) {
                p.con_pagina = true;
                p.saltos_dibujados = dibujados;
                p.saltos_explicitos = explicitos;
            }
            p.texto.push_str(texto);
        }
    }
}

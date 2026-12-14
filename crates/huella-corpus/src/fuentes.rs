//! Registros de metadatos y lectura de las respuestas de cada tipo de repositorio.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde_json::Value;

use crate::{Error, Result};

/// Metadatos de una tesis o artículo, tal como los da el repositorio.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registro {
    /// Identificador dentro del repositorio (OAI, id de VuFind, de OpenAlex…).
    pub clave: String,
    pub titulo: String,
    pub autores: Vec<String>,
    pub anio: Option<i32>,
    pub institucion: Option<String>,
    pub materias: Vec<String>,
    /// Resumen o descripción. Solo se usa para el filtro temático.
    pub resumen: String,
    /// Tipos (`bachelorThesis`, `article`…), sin el prefijo `info:eu-repo/semantics/`.
    pub tipos: Vec<String>,
    pub idioma: Option<String>,
    /// Identificadores y URLs del registro.
    pub enlaces: Vec<String>,
    /// Enlace directo al PDF, si el repositorio lo da.
    pub pdf: Option<String>,
    /// Registro borrado en el repositorio (OAI-PMH).
    pub borrado: bool,
}

impl Registro {
    /// Página del ítem: un handle o una URL que no sea el PDF.
    pub fn url_pagina(&self) -> Option<&str> {
        let http = || {
            self.enlaces
                .iter()
                .map(String::as_str)
                .filter(|e| e.starts_with("http://") || e.starts_with("https://"))
        };
        http()
            .find(|e| {
                e.contains("/handle/") || e.contains("hdl.handle.net/") || e.contains("/items/")
            })
            .or_else(|| http().find(|e| !es_pdf(e)))
    }

    /// PDF directo: el que da el repositorio o un enlace que lo parece.
    pub fn url_pdf(&self) -> Option<&str> {
        self.pdf.as_deref().or_else(|| {
            self.enlaces
                .iter()
                .map(String::as_str)
                .find(|e| e.starts_with("http") && es_pdf(e))
        })
    }

    /// Handle (`20.500.12692/98878`), para reconocer el mismo ítem en ALICIA y en el
    /// repositorio de origen.
    pub fn handle(&self) -> Option<String> {
        self.enlaces.iter().find_map(|e| handle(e))
    }
}

fn es_pdf(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    std::path::Path::new(u.split(['?', '#']).next().unwrap_or(""))
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        || u.contains("/bitstream/")
        || u.contains("/bitstreams/")
}

/// Extrae el handle de una URL de handle.net o de una página `/handle/…`.
pub(crate) fn handle(url: &str) -> Option<String> {
    let resto = ["hdl.handle.net/", "/handle/"]
        .iter()
        .find_map(|m| url.find(m).map(|i| &url[i + m.len()..]))?;
    let (prefijo, sufijo) = resto.split_once('/')?;
    let sufijo: String = sufijo
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    let valido = !prefijo.is_empty()
        && prefijo.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !sufijo.is_empty();
    valido.then(|| format!("{prefijo}/{sufijo}"))
}

fn anio(texto: &str) -> Option<i32> {
    let digitos: Vec<char> = texto.chars().collect();
    digitos.windows(4).find_map(|w| {
        let s: String = w.iter().collect();
        let n: i32 = s.parse().ok()?;
        (1900..=2100).contains(&n).then_some(n)
    })
}

fn tipo_corto(tipo: &str) -> String {
    tipo.rsplit('/').next().unwrap_or(tipo).to_owned()
}

/// Una página de resultados: registros y por dónde seguir.
#[derive(Debug, Default)]
pub(crate) struct Pagina {
    pub registros: Vec<Registro>,
    /// Cursor de la página siguiente; `None` si no hay más.
    pub siguiente: Option<String>,
    /// Total de registros que anuncia el repositorio.
    pub total: Option<u64>,
}

fn formato(origen: &str, detalle: impl std::fmt::Display) -> Error {
    Error::Formato {
        origen: origen.to_owned(),
        detalle: detalle.to_string(),
    }
}

// ---------------------------------------------------------------------------------------
// OAI-PMH (oai_dc)

/// Lee una respuesta de `ListRecords` con `metadataPrefix=oai_dc`.
pub(crate) fn oai(xml: &str) -> Result<Pagina> {
    let mut lector = Reader::from_str(xml);
    let mut pagina = Pagina::default();
    let mut actual: Option<Registro> = None;
    let mut campo: Option<String> = None;
    let mut en_header = false;
    let mut en_token = false;
    let mut texto = String::new();
    let mut token: Option<String> = None;

    loop {
        match lector.read_event().map_err(|e| formato("OAI-PMH", e))? {
            Event::Start(e) => {
                let nombre = nombre(&e);
                match nombre.as_str() {
                    "record" => actual = Some(Registro::default()),
                    "header" => {
                        en_header = true;
                        if let Some(r) = actual.as_mut() {
                            r.borrado = atributo(&e, "status").as_deref() == Some("deleted");
                        }
                    }
                    "resumptionToken" => {
                        en_token = true;
                        pagina.total =
                            atributo(&e, "completeListSize").and_then(|n| n.parse().ok());
                    }
                    "error" => {
                        let codigo = atributo(&e, "code").unwrap_or_default();
                        if codigo == "noRecordsMatch" {
                            return Ok(Pagina::default());
                        }
                        return Err(formato("OAI-PMH", format!("error {codigo}")));
                    }
                    _ => {}
                }
                campo = Some(nombre);
                texto.clear();
            }
            Event::Empty(e) => {
                let nombre = nombre(&e);
                if nombre == "resumptionToken" {
                    token = Some(String::new());
                }
                if nombre == "header" {
                    if let Some(r) = actual.as_mut() {
                        r.borrado = atributo(&e, "status").as_deref() == Some("deleted");
                    }
                }
                if nombre == "error" && atributo(&e, "code").as_deref() == Some("noRecordsMatch") {
                    return Ok(Pagina::default());
                }
            }
            Event::Text(t) => texto.push_str(&t.xml10_content()),
            Event::CData(t) => texto.push_str(&t[..]),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => texto.push(c),
                _ => texto.push_str(
                    quick_xml::escape::resolve_predefined_entity(&r.xml10_content())
                        .unwrap_or_default(),
                ),
            },
            Event::End(e) => {
                let nombre = e.local_name().as_ref().to_owned();
                let valor = texto.trim().to_owned();
                match nombre.as_str() {
                    "record" => {
                        if let Some(r) = actual.take() {
                            if !r.clave.is_empty() {
                                pagina.registros.push(r);
                            }
                        }
                    }
                    "header" => en_header = false,
                    "resumptionToken" if en_token => {
                        token = Some(valor);
                        en_token = false;
                    }
                    _ => {
                        if let Some(r) = actual.as_mut() {
                            campo_oai(r, &nombre, valor, en_header);
                        }
                    }
                }
                campo = None;
                texto.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let _ = campo;
    pagina.siguiente = token.filter(|t| !t.is_empty());
    Ok(pagina)
}

fn campo_oai(r: &mut Registro, nombre: &str, valor: String, en_header: bool) {
    if valor.is_empty() {
        return;
    }
    match (en_header, nombre) {
        (true, "identifier") => r.clave = valor,
        (false, "title") if r.titulo.is_empty() => r.titulo = valor,
        (false, "creator") => r.autores.push(valor),
        (false, "subject") => r.materias.push(valor),
        (false, "description") => {
            if !r.resumen.is_empty() {
                r.resumen.push(' ');
            }
            r.resumen.push_str(&valor);
        }
        (false, "date") if r.anio.is_none() => r.anio = anio(&valor),
        (false, "type") => r.tipos.push(tipo_corto(&valor)),
        (false, "language") if r.idioma.is_none() => r.idioma = Some(valor),
        (false, "identifier" | "relation") => r.enlaces.push(valor),
        (false, "publisher") if r.institucion.is_none() => r.institucion = Some(valor),
        _ => {}
    }
}

fn nombre(e: &BytesStart) -> String {
    e.local_name().as_ref().to_owned()
}

fn atributo(e: &BytesStart, clave: &str) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (a.key.local_name().as_ref() == clave).then(|| {
            a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(std::borrow::Cow::into_owned)
                .unwrap_or_default()
        })
    })
}

// ---------------------------------------------------------------------------------------
// VuFind (API REST de ALICIA y La Referencia)

/// Campos que se piden a VuFind.
pub(crate) const CAMPOS_VUFIND: &[&str] = &[
    "id",
    "title",
    "primaryAuthors",
    "publicationDates",
    "institutions",
    "subjects",
    "formats",
    "languages",
    "urls",
    "summary",
];

/// Lee una respuesta de `/api/v1/search`.
pub(crate) fn vufind(json: &str) -> Result<(Vec<Registro>, u64)> {
    let v: Value = serde_json::from_str(json).map_err(|e| formato("VuFind", e))?;
    if v["status"] != "OK" {
        return Err(formato(
            "VuFind",
            v["statusMessage"].as_str().unwrap_or("estado no OK"),
        ));
    }
    let total = v["resultCount"].as_u64().unwrap_or(0);
    let textos = |x: &Value| -> Vec<String> {
        x.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let registros = v["records"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|r| Registro {
            clave: r["id"].as_str().unwrap_or_default().to_owned(),
            titulo: r["title"].as_str().unwrap_or_default().to_owned(),
            autores: textos(&r["primaryAuthors"]),
            anio: textos(&r["publicationDates"]).first().and_then(|d| anio(d)),
            institucion: textos(&r["institutions"]).into_iter().next(),
            materias: r["subjects"]
                .as_array()
                .map(|a| a.iter().flat_map(textos).collect())
                .unwrap_or_default(),
            resumen: textos(&r["summary"]).join(" "),
            tipos: textos(&r["formats"]),
            idioma: textos(&r["languages"]).into_iter().next(),
            enlaces: r["urls"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|u| u["url"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            pdf: None,
            borrado: false,
        })
        .filter(|r| !r.clave.is_empty())
        .collect();
    Ok((registros, total))
}

// ---------------------------------------------------------------------------------------
// OpenAlex

/// Lee una respuesta de `/works` con paginado por cursor.
pub(crate) fn openalex(json: &str) -> Result<Pagina> {
    let v: Value = serde_json::from_str(json).map_err(|e| formato("OpenAlex", e))?;
    if let Some(e) = v["error"].as_str() {
        return Err(formato("OpenAlex", e));
    }
    let registros: Vec<Registro> = v["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|w| {
            let mejor = &w["best_oa_location"];
            let mut enlaces = Vec::new();
            for u in [&mejor["landing_page_url"], &w["doi"]] {
                if let Some(u) = u.as_str() {
                    enlaces.push(u.to_owned());
                }
            }
            Registro {
                clave: w["id"].as_str().unwrap_or_default().to_owned(),
                titulo: w["display_name"].as_str().unwrap_or_default().to_owned(),
                autores: w["authorships"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x["author"]["display_name"].as_str())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
                anio: w["publication_year"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok()),
                institucion: mejor["source"]["display_name"].as_str().map(str::to_owned),
                materias: Vec::new(),
                resumen: String::new(),
                tipos: w["type"]
                    .as_str()
                    .map(|t| vec![t.to_owned()])
                    .unwrap_or_default(),
                idioma: w["language"].as_str().map(str::to_owned),
                enlaces,
                pdf: mejor["pdf_url"].as_str().map(str::to_owned),
                borrado: false,
            }
        })
        .filter(|r| !r.clave.is_empty())
        .collect();
    let siguiente = if registros.is_empty() {
        None
    } else {
        v["meta"]["next_cursor"].as_str().map(str::to_owned)
    };
    Ok(Pagina {
        registros,
        siguiente,
        total: v["meta"]["count"].as_u64(),
    })
}

// ---------------------------------------------------------------------------------------
// CORE (api.core.ac.uk v3)

/// Lee una respuesta de `/v3/search/works`.
pub(crate) fn core(json: &str) -> Result<(Vec<Registro>, u64)> {
    let v: Value = serde_json::from_str(json).map_err(|e| formato("CORE", e))?;
    if let Some(e) = v["message"].as_str() {
        if v["results"].is_null() {
            return Err(formato("CORE", e));
        }
    }
    let registros = v["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|w| {
            let mut enlaces: Vec<String> = w["sourceFulltextUrls"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|u| u.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(doi) = w["doi"].as_str() {
                enlaces.push(format!("https://doi.org/{doi}"));
            }
            Registro {
                clave: w["id"].as_u64().map(|n| n.to_string()).unwrap_or_default(),
                titulo: w["title"].as_str().unwrap_or_default().to_owned(),
                autores: w["authors"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x["name"].as_str())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
                anio: w["yearPublished"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok()),
                institucion: w["publisher"].as_str().map(str::to_owned),
                materias: Vec::new(),
                resumen: w["abstract"].as_str().unwrap_or_default().to_owned(),
                tipos: w["documentType"]
                    .as_str()
                    .map(|t| vec![t.to_owned()])
                    .unwrap_or_default(),
                idioma: w["language"]["code"].as_str().map(str::to_owned),
                enlaces,
                pdf: w["downloadUrl"]
                    .as_str()
                    .filter(|u| !u.is_empty())
                    .map(str::to_owned),
                borrado: false,
            }
        })
        .filter(|r| !r.clave.is_empty())
        .collect();
    Ok((registros, v["totalHits"].as_u64().unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OAI: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<OAI-PMH xmlns="http://www.openarchives.org/OAI/2.0/"><ListRecords>
<record><header><identifier>oai:repo:20.500.1/10</identifier><datestamp>2022</datestamp></header>
<metadata><oai_dc:dc xmlns:oai_dc="http://www.openarchives.org/OAI/2.0/oai_dc/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:title>Comprensión lectora &amp; escritura</dc:title>
<dc:creator>Pérez, Ana</dc:creator><dc:subject>Educación primaria</dc:subject>
<dc:description>Resumen &#xd;
en dos líneas</dc:description>
<dc:date>2021-05-01</dc:date><dc:type>info:eu-repo/semantics/bachelorThesis</dc:type>
<dc:identifier>https://hdl.handle.net/20.500.1/10</dc:identifier><dc:language>spa</dc:language>
</oai_dc:dc></metadata></record>
<record><header status="deleted"><identifier>oai:repo:20.500.1/11</identifier></header></record>
<resumptionToken completeListSize="2" cursor="0">oai_dc////100</resumptionToken>
</ListRecords></OAI-PMH>"#;

    #[test]
    fn lee_oai_dc() {
        let p = oai(OAI).unwrap();
        assert_eq!(p.registros.len(), 2);
        let r = &p.registros[0];
        assert_eq!(r.clave, "oai:repo:20.500.1/10");
        assert_eq!(r.titulo, "Comprensión lectora & escritura");
        assert_eq!(r.autores, ["Pérez, Ana"]);
        assert_eq!(r.anio, Some(2021));
        assert_eq!(r.tipos, ["bachelorThesis"]);
        assert!(r.resumen.contains("en dos líneas"));
        assert_eq!(r.handle().as_deref(), Some("20.500.1/10"));
        assert_eq!(r.url_pagina(), Some("https://hdl.handle.net/20.500.1/10"));
        assert!(p.registros[1].borrado);
        assert_eq!(p.siguiente.as_deref(), Some("oai_dc////100"));
        assert_eq!(p.total, Some(2));
    }

    #[test]
    fn oai_sin_registros_y_ultima_pagina() {
        let vacio = r#"<OAI-PMH><error code="noRecordsMatch">nada</error></OAI-PMH>"#;
        assert_eq!(oai(vacio).unwrap().registros, []);
        let ultima = r#"<OAI-PMH><ListRecords><resumptionToken completeListSize="5" cursor="4"/></ListRecords></OAI-PMH>"#;
        assert_eq!(oai(ultima).unwrap().siguiente, None);
        assert!(oai(r#"<OAI-PMH><error code="badArgument">x</error></OAI-PMH>"#).is_err());
    }

    #[test]
    fn lee_vufind() {
        let json = r#"{"resultCount":8553,"records":[{"id":"UCPI_06","title":"COMPRENSIÓN LECTORA",
            "primaryAuthors":["Arévalo, Linda"],"publicationDates":["2019"],"institutions":["UCP"],
            "subjects":[["Comprensión Lectora"],["https://purl.org/pe-repo/ocde/ford#5.03.01"]],
            "formats":["bachelorThesis"],"languages":["spa"],
            "urls":[{"url":"http://repositorio.ucp.edu.pe/handle/20.500.14503/1358","desc":"x"}]}],"status":"OK"}"#;
        let (r, total) = vufind(json).unwrap();
        assert_eq!(total, 8553);
        assert_eq!(r[0].materias.len(), 2);
        assert_eq!(r[0].handle().as_deref(), Some("20.500.14503/1358"));
        assert_eq!(r[0].anio, Some(2019));
    }

    #[test]
    fn lee_openalex() {
        let json = r#"{"meta":{"count":2,"next_cursor":"abc"},"results":[{"id":"https://openalex.org/W1",
            "display_name":"Lectura","publication_year":2020,"type":"article","language":"es",
            "doi":"https://doi.org/10.1/x","authorships":[{"author":{"display_name":"Ana"}}],
            "best_oa_location":{"pdf_url":"https://revista.org/a.pdf","landing_page_url":"https://revista.org/a",
            "source":{"display_name":"Revista"}}}]}"#;
        let p = openalex(json).unwrap();
        assert_eq!(p.siguiente.as_deref(), Some("abc"));
        assert_eq!(p.registros[0].url_pdf(), Some("https://revista.org/a.pdf"));
        assert_eq!(p.registros[0].url_pagina(), Some("https://revista.org/a"));
    }

    #[test]
    fn lee_core() {
        let json = r#"{"totalHits":1,"results":[{"id":42,"title":"Lectura","authors":[{"name":"Ana"}],
            "yearPublished":2018,"downloadUrl":"https://core.ac.uk/download/42.pdf","language":{"code":"es"}}]}"#;
        let (r, total) = core(json).unwrap();
        assert_eq!(total, 1);
        assert_eq!(r[0].clave, "42");
        assert_eq!(r[0].url_pdf(), Some("https://core.ac.uk/download/42.pdf"));
    }

    #[test]
    fn handles() {
        assert_eq!(
            handle("https://repositorio.ucv.edu.pe/handle/20.500.12692/98878").as_deref(),
            Some("20.500.12692/98878")
        );
        assert_eq!(
            handle("http://hdl.handle.net/123456789/55?x=1").as_deref(),
            Some("123456789/55")
        );
        assert_eq!(handle("https://repositorio.upeu.edu.pe/items/abc"), None);
    }
}

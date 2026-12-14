//! Enlace al PDF dentro de la página HTML de un ítem.
//!
//! DSpace (6 y 7), OJS y la mayoría de repositorios publican
//! `<meta name="citation_pdf_url" content="…">` para Google Scholar. Si no está, se busca un
//! enlace a un archivo del ítem (`/bitstream/…`, `/bitstreams/…/download` o `….pdf`).

use url::Url;

/// El primer enlace a un PDF en la página, como URL absoluta.
pub(crate) fn pdf_en_pagina(html: &str, base: &Url) -> Option<Url> {
    let absoluta = |href: &str| base.join(&decodificar(href)).ok();
    let mut enlaces = Vec::new();
    let mut resto = html;
    while let Some(i) = resto.find('<') {
        resto = &resto[i + 1..];
        let fin = resto.find('>').unwrap_or(resto.len());
        let etiqueta = &resto[..fin];
        resto = &resto[fin..];
        let nombre: String = etiqueta
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        match nombre.as_str() {
            "meta" => {
                let atributos = atributos(etiqueta);
                let es_pdf = atributos
                    .iter()
                    .any(|(k, v)| k == "name" && v.eq_ignore_ascii_case("citation_pdf_url"));
                if es_pdf {
                    if let Some(u) = valor(&atributos, "content").and_then(|c| absoluta(&c)) {
                        return Some(u);
                    }
                }
            }
            "a" | "link" => {
                if let Some(href) = valor(&atributos(etiqueta), "href") {
                    enlaces.push(href);
                }
            }
            _ => {}
        }
    }
    enlaces
        .into_iter()
        .filter(|h| parece_archivo(h))
        .find_map(|h| absoluta(&h))
}

fn parece_archivo(href: &str) -> bool {
    let h = href.to_ascii_lowercase();
    let sin_consulta = h.split(['?', '#']).next().unwrap_or("");
    let es_pdf = std::path::Path::new(sin_consulta)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    (h.contains("/bitstreams/") && sin_consulta.ends_with("/download")) || es_pdf
}

fn valor(atributos: &[(String, String)], clave: &str) -> Option<String> {
    atributos
        .iter()
        .find(|(k, _)| k == clave)
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
}

/// Atributos de una etiqueta: `nombre="valor"`, `nombre='valor'` o `nombre=valor`.
fn atributos(etiqueta: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let b = etiqueta.as_bytes();
    let mut i = 0;
    // Salta el nombre de la etiqueta.
    while i < b.len() && !b[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let inicio = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        if inicio == i {
            break;
        }
        let clave = etiqueta[inicio..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut valor = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let comilla = b[i];
                i += 1;
                let inicio = i;
                while i < b.len() && b[i] != comilla {
                    i += 1;
                }
                etiqueta[inicio..i].clone_into(&mut valor);
                i += 1;
            } else {
                let inicio = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                etiqueta[inicio..i].clone_into(&mut valor);
            }
        }
        v.push((clave, valor));
    }
    v
}

/// Entidades HTML que aparecen en URLs.
fn decodificar(texto: &str) -> String {
    texto
        .replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&quot;", "\"")
        .replace("&#x2F;", "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://repositorio.ucv.edu.pe/handle/20.500.12692/98878").unwrap()
    }

    #[test]
    fn citation_pdf_url() {
        let html = r#"<html><head><meta content="https://repositorio.ucv.edu.pe/bitstream/20.500.12692/98878/1/Tesis.pdf" name="citation_pdf_url">
            <META NAME='citation_title' CONTENT='x'></head></html>"#;
        assert_eq!(
            pdf_en_pagina(html, &base()).unwrap().as_str(),
            "https://repositorio.ucv.edu.pe/bitstream/20.500.12692/98878/1/Tesis.pdf"
        );
    }

    #[test]
    fn enlaces_de_bitstream_relativos() {
        let html = r#"<a href="/bitstream/20.500.12692/98878/2/license.txt">licencia</a>
            <a href="/bitstream/20.500.12692/98878/1/Tesis.pdf?sequence=1&amp;isAllowed=y">PDF</a>"#;
        assert_eq!(
            pdf_en_pagina(html, &base()).unwrap().as_str(),
            "https://repositorio.ucv.edu.pe/bitstream/20.500.12692/98878/1/Tesis.pdf?sequence=1&isAllowed=y"
        );
        let dspace7 = r#"<a class="x" href="/bitstreams/1ef7-16/download">Descargar</a>"#;
        assert_eq!(
            pdf_en_pagina(dspace7, &base()).unwrap().as_str(),
            "https://repositorio.ucv.edu.pe/bitstreams/1ef7-16/download"
        );
    }

    #[test]
    fn sin_pdf() {
        assert_eq!(
            pdf_en_pagina("<a href='/otra'>x</a><p>nada</p>", &base()),
            None
        );
    }
}

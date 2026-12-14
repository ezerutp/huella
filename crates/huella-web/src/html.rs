//! Texto legible de una página HTML: sin scripts, estilos ni menús, con un salto por bloque.

/// Elementos que se quitan con todo su contenido.
const FUERA: &[&str] = &[
    "script", "style", "noscript", "svg", "head", "nav", "footer", "header", "form", "aside",
    "template", "iframe", "button", "select",
];

/// Elementos que separan bloques de texto.
const BLOQUES: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "td",
    "th",
    "section",
    "article",
    "blockquote",
    "pre",
    "table",
    "main",
    "dd",
    "dt",
];

/// Una línea con menos palabras que esto es un menú, un botón o un pie, no texto.
const MIN_PALABRAS_LINEA: usize = 4;

/// Título y texto de una página.
pub fn a_texto(bytes: &[u8]) -> (String, String) {
    let html = decodificar_bytes(bytes);
    let titulo = titulo(&html);
    let mut texto = String::with_capacity(html.len() / 3);
    let mut resto = html.as_str();
    while let Some(i) = resto.find('<') {
        texto.push_str(&resto[..i].replace(['\n', '\r', '\t'], " "));
        resto = &resto[i + 1..];
        if let Some(r) = resto.strip_prefix("!--") {
            resto = r.find("-->").map_or("", |f| &r[f + 3..]);
            continue;
        }
        let fin = resto.find('>').unwrap_or(resto.len());
        let etiqueta = &resto[..fin];
        resto = resto.get(fin + 1..).unwrap_or("");
        let cierre = etiqueta.starts_with('/');
        let nombre: String = etiqueta
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if !cierre && !etiqueta.ends_with('/') && FUERA.contains(&nombre.as_str()) {
            resto = saltar_hasta_cierre(resto, &nombre);
            texto.push('\n');
        } else if BLOQUES.contains(&nombre.as_str()) {
            texto.push('\n');
        } else {
            texto.push(' ');
        }
    }
    texto.push_str(&resto.replace(['\n', '\r', '\t'], " "));
    let texto = entidades(&texto);
    let lineas: Vec<String> = texto
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| l.split(' ').count() >= MIN_PALABRAS_LINEA)
        .collect();
    (titulo, lineas.join("\n"))
}

fn saltar_hasta_cierre<'a>(resto: &'a str, nombre: &str) -> &'a str {
    let minus = resto.to_ascii_lowercase();
    let cierre = format!("</{nombre}");
    match minus.find(&cierre) {
        Some(i) => {
            let tras = &resto[i..];
            tras.find('>').map_or("", |f| &tras[f + 1..])
        }
        None => "",
    }
}

fn titulo(html: &str) -> String {
    let minus = html.to_ascii_lowercase();
    let Some(i) = minus.find("<title") else {
        return String::new();
    };
    let Some(abre) = minus[i..].find('>') else {
        return String::new();
    };
    let desde = i + abre + 1;
    let hasta = minus[desde..]
        .find("</title")
        .map_or(html.len(), |f| desde + f);
    entidades(html.get(desde..hasta).unwrap_or_default())
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// UTF-8 o, si la página lo declara, Latin-1 / Windows-1252.
fn decodificar_bytes(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    let inicio = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    if inicio.contains("iso-8859-1") || inicio.contains("windows-1252") || inicio.contains("latin1")
    {
        bytes.iter().map(|&b| char::from(b)).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn entidades(texto: &str) -> String {
    if !texto.contains('&') {
        return texto.to_owned();
    }
    let mut salida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find('&') {
        salida.push_str(&resto[..i]);
        resto = &resto[i..];
        let fin = resto[1..]
            .find(|c: char| c == ';' || c.is_whitespace() || c == '&')
            .map(|f| f + 1);
        let decodificada = fin
            .filter(|f| resto.as_bytes().get(*f) == Some(&b';') && *f <= 10)
            .and_then(|f| entidad(&resto[1..f]).map(|c| (c, f + 1)));
        if let Some((c, largo)) = decodificada {
            salida.push(c);
            resto = &resto[largo..];
        } else {
            salida.push('&');
            resto = &resto[1..];
        }
    }
    salida.push_str(resto);
    salida
}

fn entidad(nombre: &str) -> Option<char> {
    if let Some(num) = nombre.strip_prefix('#') {
        let codigo = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(codigo);
    }
    Some(match nombre {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "aacute" => 'á',
        "eacute" => 'é',
        "iacute" => 'í',
        "oacute" => 'ó',
        "uacute" => 'ú',
        "Aacute" => 'Á',
        "Eacute" => 'É',
        "Iacute" => 'Í',
        "Oacute" => 'Ó',
        "Uacute" => 'Ú',
        "ntilde" => 'ñ',
        "Ntilde" => 'Ñ',
        "uuml" => 'ü',
        "Uuml" => 'Ü',
        "iexcl" => '¡',
        "iquest" => '¿',
        "laquo" => '«',
        "raquo" => '»',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "deg" => '°',
        "ordm" => 'º',
        "ordf" => 'ª',
        "middot" => '·',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saca_texto_sin_scripts_ni_menus() {
        let html = br#"<html><head><title>Estrategias &amp; lectura</title>
            <script>var x = "<p>no</p>";</script></head>
            <body><nav><a href="/">Inicio</a> <a>Contacto de la p&aacute;gina web</a></nav>
            <!-- comentario <p>oculto</p> -->
            <h1>Inicio</h1>
            <p>La comprensi&oacute;n lectora es un proceso <b>complejo</b> que requiere
            habilidades.</p><div>Otro bloque con varias palabras&nbsp;aqu&#237;.</div>
            <footer>Todos los derechos reservados por la empresa</footer></body></html>"#;
        let (titulo, texto) = a_texto(html);
        assert_eq!(titulo, "Estrategias & lectura");
        assert_eq!(
            texto,
            "La comprensión lectora es un proceso complejo que requiere habilidades.\n\
             Otro bloque con varias palabras aquí."
        );
    }

    #[test]
    fn latin1_y_entidades_sueltas() {
        let bytes =
            b"<meta charset=\"iso-8859-1\"><p>Educaci\xf3n b\xe1sica regular & m\xe1s cosas</p>";
        let (_, texto) = a_texto(bytes);
        assert_eq!(texto, "Educación básica regular & más cosas");
    }
}

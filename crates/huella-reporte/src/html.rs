//! Reporte HTML autocontenido e interactivo.

#![allow(clippy::write_with_newline)]

use std::fmt::Write as _;

use huella_texto::{Clase, Region};
use serde::Serialize;

use crate::vista::{Pieza, Vista, cuenta, describir_exclusiones, fecha};
use crate::{Proyecto, iconos};

const CSS: &str = include_str!("reporte.css");
const JS: &str = include_str!("reporte.js");

/// Datos de cada coincidencia para la vista lado a lado.
#[derive(Serialize)]
struct DatosTramo<'a> {
    numero: usize,
    color: &'static str,
    claro: &'static str,
    titulo: &'a str,
    origen: &'a str,
    palabras: usize,
    documento: String,
    antes: &'a str,
    texto: &'a str,
    despues: &'a str,
}

/// Escapa texto para HTML.
fn esc(texto: &str) -> String {
    let mut s = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&#39;"),
            '\t' => s.push(' '),
            _ => s.push(c),
        }
    }
    s
}

/// Genera el reporte HTML completo, en un solo archivo.
pub fn generar(proyecto: &Proyecto) -> String {
    let v = Vista::new(proyecto);
    let mut h = String::with_capacity(proyecto.documento.texto().len() * 3);
    let archivo = esc(&proyecto.manifest.archivo);
    let _ = write!(
        h,
        "<!DOCTYPE html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"Huella {version}\">\n\
         <title>Reporte de similitud · {archivo}</title>\n<style>{CSS}</style>\n</head>\n<body>\n",
        version = proyecto.manifest.version_huella,
    );
    cabecera(&mut h, &v);
    h.push_str("<main class=\"cuerpo\">\n<section class=\"visor\">\n");
    h.push_str(
        "<nav class=\"pestanas\" role=\"tablist\">\
         <button class=\"activa\" data-panel=\"documento\">Documento</button>\
         <button data-panel=\"secciones\">Por secciones</button>",
    );
    if !proyecto.parafrasis.is_empty() {
        let _ = write!(
            h,
            "<button data-panel=\"parafrasis\">Paráfrasis ({})</button>",
            proyecto.parafrasis.len()
        );
    }
    if proyecto.asistente.is_some() {
        h.push_str("<button data-panel=\"asistente\">Asistente</button>");
    }
    h.push_str("</nav>\n");
    documento(&mut h, &v);
    secciones(&mut h, &v);
    parafrasis(&mut h, proyecto);
    asistente(&mut h, proyecto);
    h.push_str("</section>\n<aside class=\"lateral\">\n");
    indice(&mut h, &v);
    avisos(&mut h, &v);
    fuentes(&mut h, &v);
    h.push_str("</aside>\n</main>\n");
    lado_a_lado(&mut h);
    let _ = write!(
        h,
        "<footer>Generado con Huella {} el {}. El índice es una estimación: compara contra \
         las fuentes disponibles en este equipo y no contra trabajos privados de otros \
         estudiantes.</footer>\n",
        esc(&proyecto.manifest.version_huella),
        fecha(proyecto.manifest.creado)
    );
    datos(&mut h, &v);
    let _ = write!(h, "<script>{JS}</script>\n</body>\n</html>\n");
    h
}

fn cabecera(h: &mut String, v: &Vista) {
    let m = &v.proyecto.manifest;
    let _ = write!(
        h,
        "<header class=\"cabecera\">\
         <div class=\"marca\"><span class=\"logo\">H</span><div><b>Huella</b>\
         <small>Reporte de similitud</small></div></div>\
         <div class=\"titulo\"><h1>{doc}{archivo}</h1><p>Analizado el {fecha} · {palabras} \
         palabras · {paginas} · {fuentes}</p></div>\
         <button class=\"boton\" onclick=\"window.print()\">{imprimir}Imprimir o guardar PDF</button>\
         </header>\n",
        doc = iconos::documento(),
        archivo = esc(&m.archivo),
        fecha = fecha(m.creado),
        palabras = v.resultado.palabras_totales,
        paginas = cuenta(v.proyecto.documento.paginas as usize, "página", "páginas"),
        fuentes = cuenta(v.resultado.fuentes.len(), "fuente", "fuentes"),
        imprimir = iconos::imprimir(),
    );
}

fn documento(h: &mut String, v: &Vista) {
    h.push_str("<div id=\"documento\" class=\"panel activo\">\n");
    let mut pagina = 0;
    let mut region_excluida: Option<Region> = None;
    for (i, b) in v.proyecto.documento.bloques.iter().enumerate() {
        if b.pagina != pagina {
            pagina = b.pagina;
            let _ = write!(h, "<div class=\"pagina\">p. {pagina}</div>\n");
        }
        let excluido = v.bloque_excluido(b.region);
        if excluido && region_excluida != Some(b.region) {
            let nombre = match b.region {
                Region::Bibliografia => "Bibliografía",
                Region::Caratula => "Carátula",
                _ => "Esta parte",
            };
            let _ = write!(
                h,
                "<div class=\"aviso-region\">{nombre}: excluida del índice</div>\n"
            );
        }
        region_excluida = excluido.then_some(b.region);
        let (etiqueta, clase) = match b.clase {
            Clase::Titulo { nivel: 1 } => ("h2", "t1"),
            Clase::Titulo { nivel: 2 } => ("h3", "t2"),
            Clase::Titulo { .. } => ("h4", "t3"),
            Clase::CitaEnBloque => ("blockquote", "cita"),
            Clase::ElementoDeLista => ("p", "lista"),
            Clase::CeldaDeTabla => ("p", "celda"),
            Clase::NotaAlPie => ("p", "nota"),
            Clase::Parrafo => ("p", "parrafo"),
        };
        let extra = if excluido { " excluido" } else { "" };
        let _ = write!(h, "<{etiqueta} class=\"{clase}{extra}\">");
        for pieza in v.piezas(i) {
            match pieza {
                Pieza::Texto(t) => h.push_str(&esc(t)),
                Pieza::Marca {
                    texto,
                    numero,
                    tramo,
                } => {
                    let (fuerte, claro) = Vista::color(numero);
                    let _ = write!(
                        h,
                        "<mark class=\"m\" data-t=\"{tramo}\" data-n=\"{numero}\" \
                         style=\"--c:{fuerte};--l:{claro}\" tabindex=\"0\">\
                         <sup>{numero}</sup>{}</mark>",
                        esc(texto)
                    );
                }
            }
        }
        let _ = write!(h, "</{etiqueta}>\n");
    }
    h.push_str("</div>\n");
}

fn secciones(h: &mut String, v: &Vista) {
    h.push_str(
        "<div id=\"secciones\" class=\"panel\">\n<p class=\"explica\">Porcentaje de cada \
         sección que coincide con alguna fuente. Empieza a reescribir por las más altas.</p>\n\
         <table class=\"secciones\"><thead><tr><th>Sección</th><th>Página</th>\
         <th>Palabras</th><th colspan=\"2\">Coincide</th></tr></thead><tbody>\n",
    );
    for s in v.secciones() {
        let pct = s.porcentaje();
        let nivel = if pct >= 40.0 {
            "alto"
        } else if pct >= 15.0 {
            "medio"
        } else {
            "bajo"
        };
        let _ = write!(
            h,
            "<tr><td>{}</td><td>{}</td><td>{}</td>\
             <td class=\"barra\"><span class=\"{nivel}\" style=\"width:{pct:.1}%\"></span></td>\
             <td class=\"pct\">{pct:.0} %</td></tr>\n",
            esc(&s.titulo),
            s.pagina,
            s.palabras
        );
    }
    h.push_str("</tbody></table>\n</div>\n");
}

/// Posibles paráfrasis, cada una al lado del pasaje de la fuente.
fn parafrasis(h: &mut String, proyecto: &Proyecto) {
    if proyecto.parafrasis.is_empty() {
        return;
    }
    h.push_str(
        "<div id=\"parafrasis\" class=\"panel\">\n<p class=\"explica\">Pasajes que, según \
         el modelo de lenguaje, dicen lo mismo que una fuente con otras palabras. Es un \
         indicador aparte: no suma al índice. Revisa cada caso, porque el modelo puede \
         equivocarse.</p>\n",
    );
    for p in &proyecto.parafrasis {
        let Some(bloque) = proyecto.documento.bloques.get(p.bloque as usize) else {
            continue;
        };
        let mio = bloque.texto.get(p.rango.clone()).unwrap_or_default();
        let _ = write!(
            h,
            "<div class=\"parafrasis\"><div class=\"fila\"><span class=\"confianza\">{:.0} %\
             </span><strong>p. {} · {}</strong></div><p class=\"motivo\">{}</p>\
             <div class=\"columnas\"><div><h4>Tu documento</h4><p>{}</p></div>\
             <div><h4>Fuente</h4><p>{}</p><p class=\"motivo\">{}</p></div></div></div>\n",
            p.confianza * 100.0,
            bloque.pagina,
            esc(&p.fuente.titulo),
            esc(&p.motivo),
            esc(mio),
            esc(&p.texto_fuente),
            esc(&origen_visible(&p.fuente.origen)),
        );
    }
    h.push_str("</div>\n");
}

/// Explicación del asistente y orientación para cada fragmento.
fn asistente(h: &mut String, proyecto: &Proyecto) {
    let Some(a) = &proyecto.asistente else {
        return;
    };
    let e = &a.explicacion;
    let _ = write!(
        h,
        "<div id=\"asistente\" class=\"panel asistente\">\n<p class=\"explica\">Explicación y \
         sugerencias de {} (IA). Orientan la revisión: tú decides y redactas.</p>\n<p>{}</p>\n",
        esc(&a.modelo),
        esc(&e.resumen)
    );
    if !e.secciones.is_empty() {
        h.push_str("<h3>Por sección</h3>\n<ul class=\"secciones-ia\">");
        for s in &e.secciones {
            let clase = match s.peso {
                crate::asistente::Peso::Alto => "alto",
                crate::asistente::Peso::Medio => "medio",
                crate::asistente::Peso::Bajo => "bajo",
            };
            let _ = write!(
                h,
                "<li><span class=\"peso {clase}\">{}</span> <strong>{}</strong>: {}</li>",
                s.peso.nombre(),
                esc(&s.titulo),
                esc(&s.comentario)
            );
        }
        h.push_str("</ul>\n");
    }
    if !e.prioridades.is_empty() {
        h.push_str("<h3>Por dónde empezar</h3>\n<ol>");
        for p in &e.prioridades {
            let _ = write!(h, "<li>{}</li>", esc(p));
        }
        h.push_str("</ol>\n");
    }
    if !a.sugerencias.is_empty() {
        h.push_str("<h3>Fragmentos</h3>\n");
    }
    for s in &a.sugerencias {
        let _ = write!(
            h,
            "<div class=\"parafrasis\"><div class=\"fila\"><span class=\"confianza\">{}</span>\
             <strong>p. {} · {}</strong></div><blockquote>{}</blockquote>\
             <p class=\"motivo\">Coincide con: {}</p><p><strong>Por qué:</strong> {}</p>\
             <p><strong>Qué cambiar:</strong> {}</p>",
            s.tipo.nombre(),
            s.pagina,
            esc(&s.seccion),
            esc(&s.texto),
            esc(&s.fuente),
            esc(&s.por_que),
            esc(&s.que_cambiar)
        );
        if !s.idea.is_empty() {
            let _ = write!(
                h,
                "<p><strong>Idea para empezar:</strong> {}</p>",
                esc(&s.idea)
            );
        }
        h.push_str("</div>\n");
    }
    h.push_str("</div>\n");
}

fn indice(h: &mut String, v: &Vista) {
    let r = &v.resultado;
    let pct = r.porcentaje();
    let _ = write!(
        h,
        "<div class=\"tarjeta indice\">\n<div class=\"fila\">{icono}<h2>Índice de similitud</h2></div>\n\
         <div class=\"grande\">{pct:.0}<span> %</span></div>\n\
         <p class=\"detalle\">{} de {} palabras coinciden con {}</p>\n<div class=\"segmentos\">",
        r.palabras_coincidentes,
        r.palabras_totales,
        cuenta(r.fuentes.len(), "fuente", "fuentes"),
        icono = iconos::reporte(),
    );
    for f in &r.fuentes {
        let (fuerte, _) = Vista::color(v.numero(f.fuente));
        let _ = write!(
            h,
            "<span style=\"width:{:.2}%;background:{fuerte}\" title=\"Fuente {}: {:.1} %\"></span>",
            f.porcentaje,
            v.numero(f.fuente),
            f.porcentaje
        );
    }
    h.push_str("</div>\n<dl class=\"desglose\">");
    for (tipo, pct) in v.por_tipo() {
        let _ = write!(h, "<dt>{}</dt><dd>{pct:.0} %</dd>", tipo.nombre());
    }
    let exclusiones = describir_exclusiones(&v.proyecto.exclusiones);
    let excluido = if exclusiones.is_empty() {
        "nada".to_owned()
    } else {
        exclusiones.join(", ")
    };
    let _ = write!(
        h,
        "</dl>\n<p class=\"excluido\"><b>Excluido:</b> {}</p>\n</div>\n",
        esc(&excluido)
    );
}

fn avisos(h: &mut String, v: &Vista) {
    let avisos = &v.proyecto.documento.avisos;
    if avisos.is_empty() {
        return;
    }
    let _ = write!(
        h,
        "<div class=\"tarjeta avisos\"><div class=\"fila\">{}<h2>Avisos del documento</h2></div><ul>",
        iconos::alerta()
    );
    for a in avisos {
        let _ = write!(h, "<li>{}</li>", esc(&a.mensaje()));
    }
    h.push_str("</ul></div>\n");
}

fn fuentes(h: &mut String, v: &Vista) {
    let r = &v.resultado;
    let _ = write!(
        h,
        "<div class=\"tarjeta fuentes\">\n<div class=\"fila\"><h2>Fuentes primarias</h2>\
         <span class=\"cuenta\">{}</span></div>\n<ol>\n",
        r.fuentes.len()
    );
    for f in &r.fuentes {
        let n = v.numero(f.fuente);
        let (fuerte, claro) = Vista::color(n);
        let meta = v.proyecto.fuente(f.fuente).map(|x| &x.meta);
        let origen = meta.map_or("", |m| m.origen.as_str());
        let tipo = meta.map_or("", |m| m.tipo.nombre());
        let enlace = if origen.starts_with("http://") || origen.starts_with("https://") {
            format!(
                " <a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\" title=\"Abrir la fuente\">{}</a>",
                esc(origen),
                iconos::externo()
            )
        } else {
            String::new()
        };
        let _ = write!(
            h,
            "<li data-n=\"{n}\" style=\"--c:{fuerte};--l:{claro}\" tabindex=\"0\">\
             <span class=\"num\">{n}</span><div class=\"datos\"><b>{titulo}</b>\
             <small>{tipo} · {origen_corto}{enlace}</small></div>\
             <span class=\"pct\">{pct}</span></li>\n",
            titulo = esc(v.titulo_fuente(f.fuente)),
            origen_corto = esc(&acortar(&origen_visible(origen), 40)),
            pct = if f.porcentaje < 1.0 {
                "&lt;1 %".to_owned()
            } else {
                format!("{:.0} %", f.porcentaje)
            },
        );
    }
    h.push_str(
        "</ol>\n<p class=\"explica\">Haz clic en una fuente para ver solo sus coincidencias, \
         y en un texto resaltado para compararlo con la fuente.</p>\n</div>\n",
    );
}

/// En una URL, la dirección; en un archivo local, solo su carpeta (el nombre ya es el título).
fn origen_visible(origen: &str) -> String {
    if origen.contains("://") {
        return origen.to_owned();
    }
    std::path::Path::new(origen)
        .parent()
        .and_then(|p| p.file_name())
        .map_or_else(String::new, |c| format!("carpeta {}", c.to_string_lossy()))
}

/// Deja los últimos `max` caracteres, que en una ruta o URL son los que distinguen.
fn acortar(texto: &str, max: usize) -> String {
    let n = texto.chars().count();
    if n <= max {
        return texto.to_owned();
    }
    let fin: String = texto.chars().skip(n - (max - 1)).collect();
    format!("…{fin}")
}

fn lado_a_lado(h: &mut String) {
    h.push_str(
        "<div id=\"lado\" class=\"lado oculto\" role=\"dialog\" aria-label=\"Comparación con la fuente\">\
         <div class=\"lado-cabecera\"><span id=\"lado-num\" class=\"num\"></span>\
         <b id=\"lado-titulo\"></b><span id=\"lado-palabras\" class=\"detalle\"></span>\
         <button id=\"lado-cerrar\" class=\"cerrar\" aria-label=\"Cerrar\">×</button></div>\
         <div class=\"columnas\"><div><h3>Tu documento</h3><p id=\"lado-doc\"></p></div>\
         <div class=\"fuente\"><h3 id=\"lado-fuente\">Fuente</h3><p><span id=\"lado-antes\"></span> \
         <mark id=\"lado-texto\"></mark> <span id=\"lado-despues\"></span></p></div></div></div>\n",
    );
}

fn datos(h: &mut String, v: &Vista) {
    let tramos: Vec<DatosTramo> = v
        .resultado
        .tramos
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let numero = v.numero(t.fuente);
            let (color, claro) = Vista::color(numero);
            let fragmento = v.proyecto.fragmento(t.fuente, &t.en_fuente);
            DatosTramo {
                numero,
                color,
                claro,
                titulo: v.titulo_fuente(t.fuente),
                origen: v
                    .proyecto
                    .fuente(t.fuente)
                    .map_or("", |f| f.meta.origen.as_str()),
                palabras: t.palabras,
                documento: v.texto_de_tramo(i),
                antes: fragmento.map_or("", |f| f.antes.as_str()),
                texto: fragmento.map_or("", |f| f.texto.as_str()),
                despues: fragmento.map_or("", |f| f.despues.as_str()),
            }
        })
        .collect();
    let json = serde_json::to_string(&tramos)
        .unwrap_or_else(|_| "[]".to_owned())
        .replace("</", "<\\/");
    let _ = write!(
        h,
        "<script type=\"application/json\" id=\"datos\">{json}</script>\n"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapa_html() {
        assert_eq!(
            esc("<b>\"a\" & 'b'</b>"),
            "&lt;b&gt;&quot;a&quot; &amp; &#39;b&#39;&lt;/b&gt;"
        );
    }

    #[test]
    fn acorta_textos_largos() {
        assert_eq!(acortar("abcdef", 4), "…def");
        assert_eq!(acortar("abc", 4), "abc");
    }
}

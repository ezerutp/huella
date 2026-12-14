//! Resumen en texto para la terminal.

use std::fmt::Write as _;

use serde::Serialize;

use crate::Proyecto;
use crate::vista::{Vista, describir_exclusiones};

/// Índice, desglose y las `mostrar` fuentes principales.
pub fn resumen(proyecto: &Proyecto, mostrar: usize) -> String {
    let v = Vista::new(proyecto);
    let r = &v.resultado;
    let mut s = String::new();
    let _ = writeln!(s, "Documento:   {}", proyecto.manifest.archivo);
    let _ = writeln!(
        s,
        "Similitud:   {:.0} % ({} de {} palabras)",
        r.porcentaje(),
        r.palabras_coincidentes,
        r.palabras_totales
    );
    let exclusiones = describir_exclusiones(&proyecto.exclusiones);
    let _ = writeln!(
        s,
        "Excluido:    {}",
        if exclusiones.is_empty() {
            "nada".to_owned()
        } else {
            exclusiones.join(", ")
        }
    );
    let tipos = v.por_tipo();
    if !tipos.is_empty() {
        let _ = writeln!(s, "Por tipo:");
        for (tipo, pct) in tipos {
            let _ = writeln!(s, "  {:<18} {pct:>5.1} %", tipo.nombre());
        }
    }
    if r.fuentes.is_empty() {
        let _ = writeln!(s, "\nNo hay coincidencias.");
        return s;
    }
    let _ = writeln!(s, "\nFuentes principales:");
    for f in r.fuentes.iter().take(mostrar) {
        let _ = writeln!(
            s,
            "  {:>2}. {:>5.1} %  {:>6} palabras  {}",
            v.numero(f.fuente),
            f.porcentaje,
            f.palabras,
            v.titulo_fuente(f.fuente)
        );
    }
    if r.fuentes.len() > mostrar {
        let _ = writeln!(s, "  … y {} más", r.fuentes.len() - mostrar);
    }
    s
}

#[derive(Serialize)]
struct JsonFuente<'a> {
    numero: usize,
    titulo: &'a str,
    origen: &'a str,
    tipo: huella_motor::TipoFuente,
    palabras: usize,
    porcentaje: f64,
}

#[derive(Serialize)]
struct JsonTramo<'a> {
    fuente: usize,
    palabras: usize,
    documento: String,
    fuente_texto: &'a str,
}

#[derive(Serialize)]
struct JsonResumen<'a> {
    archivo: &'a str,
    porcentaje: f64,
    palabras_totales: usize,
    palabras_coincidentes: usize,
    exclusiones: &'a huella_motor::Exclusiones,
    fuentes: Vec<JsonFuente<'a>>,
    tramos: Vec<JsonTramo<'a>>,
}

/// Resultado en JSON: índice, fuentes numeradas como en el reporte y cada coincidencia.
pub fn resumen_json(proyecto: &Proyecto) -> String {
    let v = Vista::new(proyecto);
    let fuentes = v
        .resultado
        .fuentes
        .iter()
        .map(|f| {
            let meta = proyecto.fuente(f.fuente).map(|x| &x.meta);
            JsonFuente {
                numero: v.numero(f.fuente),
                titulo: v.titulo_fuente(f.fuente),
                origen: meta.map_or("", |m| m.origen.as_str()),
                tipo: meta.map_or(huella_motor::TipoFuente::Local, |m| m.tipo),
                palabras: f.palabras,
                porcentaje: f.porcentaje,
            }
        })
        .collect();
    let tramos = v
        .resultado
        .tramos
        .iter()
        .enumerate()
        .map(|(i, t)| JsonTramo {
            fuente: v.numero(t.fuente),
            palabras: t.palabras,
            documento: v.texto_de_tramo(i),
            fuente_texto: proyecto
                .fragmento(t.fuente, &t.en_fuente)
                .map_or("", |f| f.texto.as_str()),
        })
        .collect();
    let json = JsonResumen {
        archivo: &proyecto.manifest.archivo,
        porcentaje: v.resultado.porcentaje(),
        palabras_totales: v.resultado.palabras_totales,
        palabras_coincidentes: v.resultado.palabras_coincidentes,
        exclusiones: &proyecto.exclusiones,
        fuentes,
        tramos,
    };
    serde_json::to_string_pretty(&json).unwrap_or_default()
}

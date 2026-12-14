//! `huella leer`: lo que se detectó en un documento.

use std::fmt::Write as _;

use huella_texto::{Clase, Documento, Region};

/// `writeln!` sobre un `String`, que nunca falla.
macro_rules! w {
    ($($t:tt)*) => {{
        let _ = writeln!($($t)*);
    }};
}

pub fn imprimir_resumen(doc: &Documento) -> String {
    let mut s = String::new();
    let contar = |f: &dyn Fn(&Clase) -> bool| doc.bloques.iter().filter(|b| f(&b.clase)).count();
    let citas: usize = doc.bloques.iter().map(|b| b.citas.len()).sum();
    let palabras_citas: usize = doc
        .bloques
        .iter()
        .flat_map(|b| b.citas.iter().map(|r| &b.texto[r.clone()]))
        .map(huella_texto::contar_palabras)
        .sum();

    w!(s, "Formato:            {:?}", doc.formato);
    w!(s, "Páginas:            {}", doc.paginas);
    w!(s, "Palabras:           {}", doc.palabras());
    w!(s, "Bloques:            {}", doc.bloques.len());
    w!(s, "  títulos           {}", doc.titulos().count());
    w!(
        s,
        "  elementos lista   {}",
        contar(&|c| *c == Clase::ElementoDeLista)
    );
    w!(
        s,
        "  celdas de tabla   {}",
        contar(&|c| *c == Clase::CeldaDeTabla)
    );
    w!(
        s,
        "  notas al pie      {}",
        contar(&|c| *c == Clase::NotaAlPie)
    );
    w!(s, "Citas:");
    w!(s, "  entre comillas    {citas} ({palabras_citas} palabras)");
    w!(
        s,
        "  en bloque         {}",
        contar(&|c| *c == Clase::CitaEnBloque)
    );
    w!(s, "Regiones:");
    w!(
        s,
        "  carátula          {} palabras",
        doc.palabras_en(Region::Caratula)
    );
    w!(
        s,
        "  cuerpo            {} palabras",
        doc.palabras_en(Region::Cuerpo)
    );
    match doc.inicio_bibliografia() {
        Some(p) => w!(
            s,
            "  bibliografía      {} palabras, desde la p. {p}",
            doc.palabras_en(Region::Bibliografia)
        ),
        None => w!(s, "  bibliografía      no se encontró"),
    }
    w!(
        s,
        "  anexos            {} palabras",
        doc.palabras_en(Region::Anexos)
    );
    if doc.avisos.is_empty() {
        w!(s, "Avisos:             ninguno");
    } else {
        w!(s, "Avisos:");
        for a in &doc.avisos {
            w!(s, "  - {}", a.mensaje());
            for e in &a.ejemplos {
                w!(s, "      {e}");
            }
        }
    }
    s
}

pub fn imprimir_bloques(doc: &Documento) -> String {
    let mut s = String::new();
    for b in &doc.bloques {
        let clase = match b.clase {
            Clase::Parrafo => "párrafo".to_owned(),
            Clase::Titulo { nivel } => format!("título {nivel}"),
            Clase::CitaEnBloque => "cita en bloque".to_owned(),
            Clase::ElementoDeLista => "lista".to_owned(),
            Clase::CeldaDeTabla => "tabla".to_owned(),
            Clase::NotaAlPie => "nota".to_owned(),
        };
        let region = match b.region {
            Region::Caratula => "carátula",
            Region::Cuerpo => "cuerpo",
            Region::Bibliografia => "bibliografía",
            Region::Anexos => "anexos",
        };
        let citas = if b.citas.is_empty() {
            String::new()
        } else {
            format!(" · {} cita(s)", b.citas.len())
        };
        w!(s, "[p. {} · {clase} · {region}{citas}]", b.pagina);
        w!(s, "{}\n", b.texto);
    }
    s
}

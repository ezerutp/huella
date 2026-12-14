//! De bloques crudos a un [`Documento`] con clases, regiones y citas.

use std::ops::Range;

use crate::normalizar::{contar_palabras, normalizar};
use crate::{Aviso, Bloque, Clase, Documento, Formato, Region};

/// Un bloque tal como sale del lector, antes de clasificarlo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Crudo {
    pub texto: String,
    pub pagina: u32,
    /// Nivel de título que da el estilo del DOCX.
    pub nivel_titulo: Option<u8>,
    /// Sangría izquierda de cita (en ambos lados o grande) sin sangría de primera línea.
    pub sangrado: bool,
    /// El estilo es de cita ("Quote", "Cita"…).
    pub estilo_cita: bool,
    pub lista: bool,
    pub tabla: bool,
    pub nota: bool,
    /// Entrada de un índice o tabla de contenido.
    pub indice: bool,
}

impl Crudo {
    pub fn nuevo(texto: String, pagina: u32) -> Self {
        Self {
            texto,
            pagina,
            ..Self::default()
        }
    }
}

/// Palabras máximas de una carátula; si la primera página tiene más, no es carátula.
const MAX_PALABRAS_CARATULA: usize = 400;
/// Un párrafo con estas palabras o más en la primera página indica que no es carátula.
const MIN_PALABRAS_PARRAFO_LARGO: usize = 40;

pub(crate) fn estructurar(
    crudos: Vec<Crudo>,
    formato: Formato,
    mut avisos: Vec<Aviso>,
) -> Documento {
    let con_estilos = formato == Formato::Docx;
    let crudos: Vec<Crudo> = crudos
        .into_iter()
        .filter_map(|mut c| {
            let recortado = c.texto.trim();
            if recortado.is_empty() {
                return None;
            }
            if recortado.len() != c.texto.len() {
                c.texto = recortado.to_owned();
            }
            Some(c)
        })
        .collect();

    let mut bloques: Vec<Bloque> = Vec::with_capacity(crudos.len());
    for (i, c) in crudos.iter().enumerate() {
        let anterior = i.checked_sub(1).map(|j| crudos[j].texto.as_str());
        let clase = clasificar(c, anterior, con_estilos);
        bloques.push(Bloque {
            citas: buscar_citas(&c.texto),
            texto: c.texto.clone(),
            clase,
            region: Region::Cuerpo,
            pagina: c.pagina.max(1),
        });
    }

    marcar_bibliografia_y_anexos(&mut bloques, &crudos);
    let paginas = bloques.iter().map(|b| b.pagina).max().unwrap_or(1);
    marcar_caratula(&mut bloques, paginas);

    avisos.extend(crate::sospechosos::revisar(&bloques));
    Documento {
        formato,
        bloques,
        paginas,
        avisos,
    }
}

fn clasificar(c: &Crudo, anterior: Option<&str>, con_estilos: bool) -> Clase {
    if c.nota {
        return Clase::NotaAlPie;
    }
    if c.tabla {
        return Clase::CeldaDeTabla;
    }
    if !c.indice {
        if let Some(nivel) = c.nivel_titulo {
            return Clase::Titulo { nivel };
        }
    }
    if c.estilo_cita || (c.sangrado && termina_en_referencia(&c.texto)) {
        return Clase::CitaEnBloque;
    }
    if !con_estilos {
        if let Some(nivel) = titulo_por_forma(&c.texto) {
            return Clase::Titulo { nivel };
        }
        if es_titulo_corto(&c.texto) {
            return Clase::Titulo { nivel: 1 };
        }
        let tras_dos_puntos = anterior.is_some_and(|a| a.trim_end().ends_with(':'));
        if tras_dos_puntos && termina_en_referencia(&c.texto) && contar_palabras(&c.texto) >= 25 {
            return Clase::CitaEnBloque;
        }
    }
    if c.lista {
        return Clase::ElementoDeLista;
    }
    Clase::Parrafo
}

/// Indica si el texto termina con una referencia entre paréntesis: `(p. 10)`,
/// `(Pérez, 2020, p. 4).` o `(MINEDU, s.f.)`.
pub(crate) fn termina_en_referencia(texto: &str) -> bool {
    let t = texto.trim_end().trim_end_matches('.').trim_end();
    let Some(sin_cierre) = t.strip_suffix(')') else {
        return false;
    };
    let Some(inicio) = sin_cierre.rfind('(') else {
        return false;
    };
    let dentro = &sin_cierre[inicio + 1..];
    if dentro.len() > 120 {
        return false;
    }
    let n = normalizar(dentro);
    let palabras: Vec<&str> = n.split(' ').collect();
    let tiene_anio = palabras.iter().any(|p| {
        p.len() == 4 && p.starts_with(['1', '2']) && p.bytes().all(|b| b.is_ascii_digit())
    });
    let tiene_pagina = palabras.windows(2).any(|w| {
        matches!(w[0], "p" | "pp" | "pag" | "pags") && w[1].bytes().all(|b| b.is_ascii_digit())
    });
    let sin_fecha = n.contains("s f");
    tiene_anio || tiene_pagina || sin_fecha
}

/// Título reconocido por su forma, para formatos sin estilos (PDF y texto).
pub(crate) fn titulo_por_forma(texto: &str) -> Option<u8> {
    let t = texto.trim();
    let palabras = contar_palabras(t);
    if palabras == 0 || palabras > 10 || t.ends_with([',', ';']) {
        return None;
    }
    if let Some(nivel) = nivel_por_numeracion(t) {
        return Some(nivel);
    }
    if t.ends_with('.') || t.ends_with(':') {
        return es_titulo_especial(t).then_some(1);
    }
    let letras: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
    if letras.len() >= 4 && letras.iter().all(|c| !c.is_lowercase()) {
        return Some(1);
    }
    es_titulo_especial(t).then_some(1)
}

/// Bloque corto, sin puntuación final, que empieza en mayúscula: en texto plano y PDF
/// suele ser un título sin numeración.
fn es_titulo_corto(texto: &str) -> bool {
    let t = texto.trim();
    (1..=10).contains(&contar_palabras(t))
        && !t.ends_with(['.', ',', ';', ':', '?', '!', ')', '"', '”', '»'])
        && t.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
}

/// Nivel según una numeración inicial como `2.`, `2.1`, `2.1.3.` o `IV.`.
fn nivel_por_numeracion(t: &str) -> Option<u8> {
    let (primera, resto) = t.split_once(char::is_whitespace)?;
    if resto.trim().is_empty() || !resto.trim_start().starts_with(char::is_uppercase) {
        return None;
    }
    let num = primera.trim_end_matches('.');
    if !num.is_empty()
        && num
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && p.len() <= 2)
    {
        let nivel = num.split('.').count();
        return u8::try_from(nivel).ok();
    }
    let es_romano =
        primera.ends_with('.') && !num.is_empty() && num.chars().all(|c| "IVXL".contains(c));
    es_romano.then_some(1)
}

/// Títulos que se reconocen aunque no tengan forma de título.
fn es_titulo_especial(texto: &str) -> bool {
    es_titulo_bibliografia(texto) || es_titulo_anexos(texto)
}

const TITULOS_BIBLIOGRAFIA: &[&str] = &[
    "referencias",
    "referencias bibliograficas",
    "referencia bibliografica",
    "referencias bibliograficas y electronicas",
    "lista de referencias",
    "bibliografia",
    "bibliografia consultada",
    "fuentes consultadas",
    "fuentes de informacion",
    "obras citadas",
    "webgrafia",
    "references",
    "bibliography",
    "works cited",
];

/// Quita numeraciones del principio: `5`, `5 1`, `vi`, `capitulo vi`.
fn sin_numeracion(normalizado: &str) -> &str {
    let mut resto = normalizado;
    loop {
        let (primera, siguiente) = resto.split_once(' ').unwrap_or((resto, ""));
        let es_numero = primera.bytes().all(|b| b.is_ascii_digit());
        let es_romano = primera.len() <= 4 && primera.chars().all(|c| "ivxl".contains(c));
        if siguiente.is_empty() || !(es_numero || es_romano || primera == "capitulo") {
            return resto;
        }
        resto = siguiente;
    }
}

fn es_titulo_bibliografia(texto: &str) -> bool {
    if contar_palabras(texto) > 6 || texto.contains('\t') {
        return false;
    }
    let n = normalizar(texto);
    TITULOS_BIBLIOGRAFIA.contains(&sin_numeracion(&n))
}

fn es_titulo_anexos(texto: &str) -> bool {
    if contar_palabras(texto) > 8 || texto.contains('\t') {
        return false;
    }
    let n = normalizar(texto);
    let n = sin_numeracion(&n);
    ["anexo", "apendice", "annex", "appendix"]
        .iter()
        .any(|p| n.starts_with(p))
}

fn puede_ser_encabezado(b: &Bloque, c: &Crudo) -> bool {
    !c.indice
        && !matches!(
            b.clase,
            Clase::CeldaDeTabla | Clase::NotaAlPie | Clase::CitaEnBloque
        )
        && !termina_en_numero_de_pagina(&b.texto)
}

/// Entradas de índice como `Referencias ........ 39`.
fn termina_en_numero_de_pagina(texto: &str) -> bool {
    let t = texto.trim_end();
    let sin_digitos = t.trim_end_matches(|c: char| c.is_ascii_digit());
    sin_digitos.len() < t.len() && sin_digitos.ends_with(['.', '\t', ' ', '…'])
}

fn marcar_bibliografia_y_anexos(bloques: &mut [Bloque], crudos: &[Crudo]) {
    let inicio_bib = (0..bloques.len()).rev().find(|&i| {
        puede_ser_encabezado(&bloques[i], &crudos[i]) && es_titulo_bibliografia(&bloques[i].texto)
    });
    let desde_anexos = inicio_bib.map_or(bloques.len() / 2, |i| i + 1);
    let inicio_anexos = (desde_anexos..bloques.len()).find(|&i| {
        puede_ser_encabezado(&bloques[i], &crudos[i]) && es_titulo_anexos(&bloques[i].texto)
    });

    let fin_bib = inicio_anexos.unwrap_or(bloques.len());
    if let Some(i) = inicio_bib {
        if let Clase::Parrafo = bloques[i].clase {
            bloques[i].clase = Clase::Titulo { nivel: 1 };
        }
        for b in &mut bloques[i..fin_bib] {
            b.region = Region::Bibliografia;
        }
    }
    if let Some(i) = inicio_anexos {
        if let Clase::Parrafo = bloques[i].clase {
            bloques[i].clase = Clase::Titulo { nivel: 1 };
        }
        for b in &mut bloques[i..] {
            b.region = Region::Anexos;
        }
    }
}

/// La carátula es la primera página cuando el documento tiene más de una y esa página
/// no tiene párrafos largos (una página de texto normal no es carátula).
fn marcar_caratula(bloques: &mut [Bloque], paginas: u32) {
    if paginas < 2 {
        return;
    }
    let fin = bloques
        .iter()
        .position(|b| b.pagina > 1)
        .unwrap_or(bloques.len());
    let primera = &bloques[..fin];
    let palabras: usize = primera.iter().map(|b| contar_palabras(&b.texto)).sum();
    let con_parrafo_largo = primera
        .iter()
        .any(|b| contar_palabras(&b.texto) >= MIN_PALABRAS_PARRAFO_LARGO);
    if fin == 0 || palabras > MAX_PALABRAS_CARATULA || con_parrafo_largo {
        return;
    }
    for b in &mut bloques[..fin] {
        b.region = Region::Caratula;
    }
}

/// Pares de comillas reconocidos.
const COMILLAS: &[(char, char)] = &[('“', '”'), ('«', '»'), ('"', '"'), ('„', '“')];

/// Busca tramos entre comillas dobles. Las comillas que no se cierran en el mismo
/// bloque no cuentan.
pub(crate) fn buscar_citas(texto: &str) -> Vec<Range<usize>> {
    let mut citas = Vec::new();
    let mut abierta: Option<(usize, char)> = None;
    for (i, c) in texto.char_indices() {
        match abierta {
            None => {
                if let Some(&(_, cierre)) = COMILLAS.iter().find(|(a, _)| *a == c) {
                    abierta = Some((i, cierre));
                }
            }
            Some((inicio, cierre)) if c == cierre => {
                let fin = i + c.len_utf8();
                if texto[inicio..fin].chars().any(char::is_alphanumeric) {
                    citas.push(inicio..fin);
                }
                abierta = None;
            }
            Some(_) => {}
        }
    }
    citas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(textos: &[(&str, u32)]) -> Documento {
        let crudos = textos
            .iter()
            .map(|(t, p)| Crudo::nuevo((*t).to_owned(), *p))
            .collect();
        estructurar(crudos, Formato::Pdf, Vec::new())
    }

    #[test]
    fn citas_entre_comillas() {
        let t = "Dijo “leer es pensar” y «escribir es ordenar». Una \"tercera\" y “sin cierre";
        let citas: Vec<&str> = buscar_citas(t).into_iter().map(|r| &t[r]).collect();
        assert_eq!(
            citas,
            ["“leer es pensar”", "«escribir es ordenar»", "\"tercera\""]
        );
    }

    #[test]
    fn comillas_anidadas_cuentan_una_vez() {
        let t = "«el lema “leer juntos” funcionó» dijo";
        let citas: Vec<&str> = buscar_citas(t).into_iter().map(|r| &t[r]).collect();
        assert_eq!(citas, ["«el lema “leer juntos” funcionó»"]);
    }

    #[test]
    fn referencias_al_final() {
        assert!(termina_en_referencia("…un clima escolar adecuado. (p. 10)"));
        assert!(termina_en_referencia(
            "…como señala el autor (Pérez, 2020, p. 4)."
        ));
        assert!(termina_en_referencia("…del sistema (MINEDU, s.f.)"));
        assert!(!termina_en_referencia("…con los resultados (ver tabla)."));
        assert!(!termina_en_referencia(
            "Los autores indican que la lectura ayudó."
        ));
    }

    #[test]
    fn titulos_por_forma() {
        assert_eq!(titulo_por_forma("2.1 Bases teóricas"), Some(2));
        assert_eq!(titulo_por_forma("2.1.3. Definición de lectura"), Some(3));
        assert_eq!(titulo_por_forma("IV. RESULTADOS"), Some(1));
        assert_eq!(titulo_por_forma("INTRODUCCIÓN"), Some(1));
        assert_eq!(titulo_por_forma("Referencias"), Some(1));
        assert_eq!(titulo_por_forma("La lectura es importante."), None);
        assert_eq!(
            titulo_por_forma("2024 fue un año difícil para la lectura"),
            None
        );
    }

    #[test]
    fn bibliografia_hasta_los_anexos() {
        let d = doc(&[
            ("Carátula del trabajo", 1),
            ("INTRODUCCIÓN", 2),
            ("Texto del cuerpo con varias palabras.", 2),
            ("VI. Referencias bibliográficas", 3),
            ("Pérez, J. (2020). Leer. Lima: Editorial.", 3),
            ("Anexos", 4),
            ("Anexo 1. Instrumento", 4),
        ]);
        let regiones: Vec<Region> = d.bloques.iter().map(|b| b.region).collect();
        assert_eq!(
            regiones,
            [
                Region::Caratula,
                Region::Cuerpo,
                Region::Cuerpo,
                Region::Bibliografia,
                Region::Bibliografia,
                Region::Anexos,
                Region::Anexos
            ]
        );
        assert_eq!(d.inicio_bibliografia(), Some(3));
    }

    #[test]
    fn el_indice_no_marca_bibliografia() {
        let d = doc(&[
            ("ÍNDICE", 1),
            ("Referencias ........ 39", 1),
            ("Cuerpo del trabajo sin bibliografía al final.", 2),
        ]);
        assert!(d.bloques.iter().all(|b| b.region != Region::Bibliografia));
    }

    #[test]
    fn primera_pagina_con_texto_no_es_caratula() {
        let largo = "Este párrafo tiene muchas palabras porque el trabajo no tiene carátula y \
                     empieza directamente con la introducción, que ocupa buena parte de la \
                     primera página del documento y sigue con más texto hasta superar el límite \
                     de palabras que se espera en una carátula común.";
        let d = doc(&[("INTRODUCCIÓN", 1), (largo, 1), ("Más texto.", 2)]);
        assert!(d.bloques.iter().all(|b| b.region == Region::Cuerpo));
    }

    #[test]
    fn sin_varias_paginas_no_hay_caratula() {
        let d = doc(&[("Título", 1), ("Un párrafo.", 1)]);
        assert!(d.bloques.iter().all(|b| b.region == Region::Cuerpo));
    }

    #[test]
    fn cita_en_bloque_en_pdf() {
        let larga = "Los espacios educativos deben ofrecer condiciones favorables de ventilación \
                     e iluminación, mobiliario adecuado y materiales accesibles para que los \
                     estudiantes participen y aprendan en un clima escolar adecuado. (p. 10)";
        let d = doc(&[
            ("El Ministerio de Educación (2024) señala lo siguiente:", 1),
            (larga, 1),
        ]);
        assert_eq!(d.bloques[1].clase, Clase::CitaEnBloque);
    }
}

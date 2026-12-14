//! Filtro temático: se guardan solo tesis y artículos de educación.

use huella_texto::normalizar;

use crate::Registro;

/// Código OCDE de Ciencias de la Educación (`ford#5.03`), que usan los repositorios
/// peruanos en `dc.subject`.
const OCDE_EDUCACION: &str = "ford#5.03";

/// Palabras (normalizadas, sin tildes) que marcan un tema de educación.
const PALABRAS: &[&str] = &[
    "educacion",
    "educativa",
    "educativo",
    "educativas",
    "educativos",
    "pedagog",
    "docente",
    "docentes",
    "ensenanza",
    "aprendizaje",
    "aprendizajes",
    "didactic",
    "curricul",
    "escolar",
    "escolares",
    "estudiantes",
    "alumnos",
    "aula",
    "comprension lectora",
    "lectura",
    "lectoescritura",
    "escritura",
    "produccion de textos",
    "competencias comunicativas",
    "primaria",
    "inicial",
    "preescolar",
    "secundaria",
    "matematica",
    "tutoria",
    "convivencia escolar",
    "institucion educativa",
];

/// Tipos que no son texto, en palabras o como código COAR (`c_ddb1` es un conjunto de
/// datos, `c_c513` una imagen…). Los demás se aceptan: los repositorios usan nombres
/// (`bachelorThesis`), códigos COAR (`c_7a1f`) y versiones (`acceptedVersion`) sin orden.
const TIPOS_EXCLUIDOS: &[&str] = &[
    "dataset", "image", "video", "sound", "audio", "software", "patent", "map", "c_ddb1", "c_c513",
    "c_12ce", "c_18cc", "c_5ce6", "c_15cd", "c_12cc", "c_8a7e",
];

/// ¿El registro es de educación? Basta el código OCDE de educación en las materias, o
/// alguna palabra del tema en el título o las materias.
pub fn es_de_educacion(r: &Registro) -> bool {
    if r.materias.iter().any(|m| m.contains(OCDE_EDUCACION)) {
        return true;
    }
    let mut texto = normalizar(&r.titulo);
    for m in &r.materias {
        texto.push(' ');
        texto.push_str(&normalizar(m));
    }
    contiene_tema(&texto)
}

/// ¿Vale la pena descargarlo? Educación, un tipo de documento útil y, si se conoce, en
/// español o portugués.
pub fn aceptar(r: &Registro) -> bool {
    if r.borrado || r.titulo.trim().is_empty() {
        return false;
    }
    let idioma_ok = r.idioma.as_deref().is_none_or(|i| {
        let i = i.to_ascii_lowercase();
        i.starts_with("es") || i.starts_with("spa") || i.starts_with("pt") || i.starts_with("por")
    });
    let tipo_ok = !r.tipos.iter().any(|t| {
        let t = t.to_ascii_lowercase();
        TIPOS_EXCLUIDOS.iter().any(|x| t.contains(x))
    });
    idioma_ok && tipo_ok && es_de_educacion(r)
}

fn contiene_tema(texto: &str) -> bool {
    PALABRAS.iter().any(|p| {
        // Prefijos como "pedagog" valen al comienzo de una palabra.
        texto.match_indices(p).any(|(i, _)| {
            i == 0
                || !texto[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registro(titulo: &str, materias: &[&str]) -> Registro {
        Registro {
            clave: "x".into(),
            titulo: titulo.into(),
            materias: materias.iter().map(|m| (*m).to_owned()).collect(),
            ..Registro::default()
        }
    }

    #[test]
    fn reconoce_educacion() {
        assert!(es_de_educacion(&registro(
            "Estrategias de comprensión lectora",
            &[]
        )));
        assert!(es_de_educacion(&registro(
            "Un título cualquiera",
            &["https://purl.org/pe-repo/ocde/ford#5.03.01"]
        )));
        assert!(es_de_educacion(&registro(
            "Práctica pedagógica en el aula",
            &[]
        )));
        assert!(!es_de_educacion(&registro(
            "Conocimiento de las madres sobre infecciones respiratorias",
            &["Promoción de la salud"]
        )));
        // "inicial" dentro de otra palabra no cuenta.
        assert!(!es_de_educacion(&registro(
            "Reinicialización de servidores",
            &[]
        )));
    }

    #[test]
    fn filtra_idioma_tipo_y_borrados() {
        let mut r = registro("Didáctica de la matemática", &[]);
        r.tipos = vec!["bachelorThesis".into()];
        r.idioma = Some("spa".into());
        assert!(aceptar(&r));
        r.idioma = Some("eng".into());
        assert!(!aceptar(&r));
        r.idioma = None;
        r.tipos = vec!["dataset".into()];
        assert!(!aceptar(&r));
        r.tipos = vec!["c_7a1f".into(), "acceptedVersion".into()];
        assert!(aceptar(&r));
        r.tipos = vec!["c_ddb1".into()];
        assert!(!aceptar(&r));
        r.tipos.clear();
        r.borrado = true;
        assert!(!aceptar(&r));
    }
}

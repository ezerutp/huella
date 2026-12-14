//! Párrafos que el estudiante reescribió desde el reporte, a mano o con la IA.
//!
//! Las ediciones no cambian el análisis guardado: el reporte sigue mostrando lo que se
//! analizó y marca los párrafos con cambios pendientes. [`Revision::documento`] arma el
//! documento con los cambios para volver a analizarlo, y [`Revision::cambios`] da lo que hay
//! que reemplazar en el archivo original para exportar una copia revisada.

use std::path::PathBuf;

use huella_texto::{Cambio, Documento};
use serde::{Deserialize, Serialize};

/// Quién escribió el texto nuevo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autor {
    /// El estudiante, a mano.
    Manual,
    /// Una propuesta del modelo de lenguaje, quizá retocada a mano.
    Ia,
}

/// Un párrafo reescrito.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edicion {
    /// Índice del bloque en el documento.
    pub bloque: u32,
    /// Texto del párrafo en el archivo original, para encontrarlo al exportar.
    pub original: String,
    /// Texto nuevo.
    pub texto: String,
    pub autor: Autor,
    /// Segundos desde 1970 (UTC).
    pub creado: u64,
}

/// Las ediciones de un análisis y el archivo de donde vino el documento.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// Ruta del documento analizado, para exportar la copia revisada sin volver a pedirlo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<PathBuf>,
    #[serde(default)]
    pub ediciones: Vec<Edicion>,
}

impl Revision {
    /// Si no hay nada que guardar.
    pub fn vacia(&self) -> bool {
        self.original.is_none() && self.ediciones.is_empty()
    }

    pub fn edicion(&self, bloque: usize) -> Option<&Edicion> {
        self.ediciones.iter().find(|e| e.bloque as usize == bloque)
    }

    /// Texto vigente de un bloque: el editado, o el del documento.
    pub fn texto<'a>(&'a self, documento: &'a Documento, bloque: usize) -> &'a str {
        self.edicion(bloque).map_or_else(
            || {
                documento
                    .bloques
                    .get(bloque)
                    .map_or("", |b| b.texto.as_str())
            },
            |e| e.texto.as_str(),
        )
    }

    /// El bloque tiene un cambio que el análisis todavía no incluye.
    pub fn pendiente(&self, documento: &Documento, bloque: usize) -> bool {
        self.edicion(bloque).is_some_and(|e| {
            documento
                .bloques
                .get(bloque)
                .is_none_or(|b| b.texto != e.texto)
        })
    }

    /// Bloques con cambios que el análisis todavía no incluye.
    pub fn pendientes(&self, documento: &Documento) -> usize {
        self.ediciones
            .iter()
            .filter(|e| self.pendiente(documento, e.bloque as usize))
            .count()
    }

    /// Guarda el texto nuevo de un bloque. Si vuelve a ser el del archivo original, la
    /// edición se quita.
    pub fn editar(
        &mut self,
        documento: &Documento,
        bloque: usize,
        texto: &str,
        autor: Autor,
        creado: u64,
    ) {
        let texto = texto.trim();
        let Some(actual) = documento.bloques.get(bloque) else {
            return;
        };
        let original = self
            .edicion(bloque)
            .map_or_else(|| actual.texto.clone(), |e| e.original.clone());
        self.ediciones.retain(|e| e.bloque as usize != bloque);
        if texto == original || texto.is_empty() {
            return;
        }
        let Ok(bloque) = u32::try_from(bloque) else {
            return;
        };
        let i = self.ediciones.partition_point(|e| e.bloque < bloque);
        self.ediciones.insert(
            i,
            Edicion {
                bloque,
                original,
                texto: texto.to_owned(),
                autor,
                creado,
            },
        );
    }

    /// El documento con los textos nuevos, para volver a analizarlo.
    pub fn documento(&self, documento: &Documento) -> Documento {
        let mut nuevo = documento.clone();
        for e in &self.ediciones {
            if let Some(b) = nuevo.bloques.get_mut(e.bloque as usize)
                && b.texto != e.texto
            {
                *b = b.con_texto(&e.texto);
            }
        }
        nuevo
    }

    /// Qué reemplazar en el archivo original, en el orden del documento.
    pub fn cambios(&self) -> Vec<Cambio> {
        self.ediciones
            .iter()
            .map(|e| Cambio {
                original: e.original.clone(),
                nuevo: e.texto.clone(),
            })
            .collect()
    }

    /// Todo el texto con los cambios, un bloque por párrafo (para documentos que no son DOCX).
    pub fn texto_completo(&self, documento: &Documento) -> String {
        let partes: Vec<&str> = (0..documento.bloques.len())
            .map(|b| self.texto(documento, b))
            .collect();
        partes.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Documento {
        huella_texto::leer_texto("Primero.\n\nSegundo párrafo.\n\nTercero.")
    }

    #[test]
    fn editar_guarda_el_original_y_vuelve_atras() {
        let d = doc();
        let mut r = Revision::default();
        r.editar(&d, 1, "Otro texto.", Autor::Ia, 1);
        r.editar(&d, 1, "Otro texto, retocado.", Autor::Manual, 2);
        assert_eq!(r.ediciones.len(), 1);
        assert_eq!(r.ediciones[0].original, "Segundo párrafo.");
        assert_eq!(r.texto(&d, 1), "Otro texto, retocado.");
        assert_eq!(r.pendientes(&d), 1);
        r.editar(&d, 1, "Segundo párrafo.", Autor::Manual, 3);
        assert_eq!(r.ediciones, []);
    }

    #[test]
    fn el_documento_revisado_ya_no_tiene_pendientes() {
        let d = doc();
        let mut r = Revision::default();
        r.editar(&d, 2, "Tercero «citado».", Autor::Manual, 1);
        r.editar(&d, 0, "Inicio.", Autor::Manual, 1);
        assert_eq!(
            r.ediciones.iter().map(|e| e.bloque).collect::<Vec<_>>(),
            [0, 2]
        );
        let nuevo = r.documento(&d);
        assert_eq!(nuevo.bloques[2].citas.len(), 1);
        assert_eq!(r.pendientes(&nuevo), 0);
        // Una edición más sobre el documento ya revisado conserva el texto del archivo.
        r.editar(&nuevo, 2, "Tercero, otra vez.", Autor::Manual, 2);
        assert_eq!(r.cambios()[1].original, "Tercero.");
        assert_eq!(
            r.texto_completo(&nuevo),
            "Inicio.\n\nSegundo párrafo.\n\nTercero, otra vez."
        );
    }
}

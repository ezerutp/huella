//! Probabilidad de que cada párrafo se haya escrito con IA, según un modelo de lenguaje.
//!
//! Es un indicador aparte: no suma al índice de similitud y puede equivocarse, sobre todo con
//! redacción académica muy formal.

use huella_texto::{Documento, contar_palabras};
use serde::{Deserialize, Serialize};

use crate::vista::porcentaje;

/// Probabilidad desde la que un párrafo se marca como escrito con IA.
pub const UMBRAL: f32 = 0.5;

/// Un párrafo evaluado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParrafoIa {
    /// Índice del bloque en el documento.
    pub bloque: u32,
    /// Entre 0 y 1.
    pub probabilidad: f32,
    /// Por qué, en una oración.
    pub motivo: String,
}

impl ParrafoIa {
    pub fn marcado(&self) -> bool {
        self.probabilidad >= UMBRAL
    }
}

/// Resultado de la detección de escritura con IA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeteccionIa {
    /// Modelo que respondió.
    pub modelo: String,
    /// Segundos desde 1970 (UTC).
    pub creado: u64,
    /// Los párrafos evaluados, en el orden del documento.
    pub parrafos: Vec<ParrafoIa>,
}

impl DeteccionIa {
    pub fn parrafo(&self, bloque: usize) -> Option<&ParrafoIa> {
        self.parrafos.iter().find(|p| p.bloque as usize == bloque)
    }

    /// Porcentaje de las palabras evaluadas que están en párrafos marcados.
    pub fn porcentaje(&self, documento: &Documento) -> f64 {
        let palabras = |p: &ParrafoIa| {
            documento
                .bloques
                .get(p.bloque as usize)
                .map_or(0, |b| contar_palabras(&b.texto))
        };
        let total: usize = self.parrafos.iter().map(palabras).sum();
        let marcadas: usize = self
            .parrafos
            .iter()
            .filter(|p| p.marcado())
            .map(palabras)
            .sum();
        porcentaje(marcadas, total)
    }

    pub fn marcados(&self) -> usize {
        self.parrafos.iter().filter(|p| p.marcado()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcentaje_por_palabras_de_los_parrafos_marcados() {
        let d =
            huella_texto::leer_texto("Uno dos tres.\n\nCuatro cinco seis siete ocho nueve uno.");
        let ia = DeteccionIa {
            modelo: "m".to_owned(),
            creado: 0,
            parrafos: vec![
                ParrafoIa {
                    bloque: 0,
                    probabilidad: 0.9,
                    motivo: String::new(),
                },
                ParrafoIa {
                    bloque: 1,
                    probabilidad: 0.2,
                    motivo: String::new(),
                },
            ],
        };
        assert!((ia.porcentaje(&d) - 30.0).abs() < 0.01);
        assert_eq!(ia.marcados(), 1);
    }
}

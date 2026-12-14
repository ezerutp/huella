//! Exclusiones, atribución por fuente e índice de similitud.

use std::ops::Range;

use huella_texto::Region;
use serde::{Deserialize, Serialize};

use crate::FuenteId;
use crate::analisis::{Analisis, PalabraDocumento};

/// Qué no cuenta para el índice. Por defecto no se excluye nada.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Exclusiones {
    /// Texto entre comillas y citas en bloque.
    pub citas: bool,
    pub bibliografia: bool,
    pub caratula: bool,
    /// Coincidencias de menos palabras que estas (contando solo las no excluidas).
    pub min_palabras: usize,
    /// Fuentes que aportan menos que este porcentaje del documento (0 a 100).
    pub min_porcentaje_fuente: f64,
    /// Fuentes que no se tienen en cuenta (por ejemplo, un borrador propio).
    pub fuentes: Vec<FuenteId>,
}

impl Exclusiones {
    /// Como en el informe de Turnitin del proyecto de referencia: solo la bibliografía.
    pub fn como_turnitin_por_defecto() -> Self {
        Self {
            bibliografia: true,
            ..Self::default()
        }
    }

    /// Lo que recomienda Huella para revisar un trabajo propio: citas, bibliografía y
    /// coincidencias de menos de 8 palabras.
    pub fn recomendadas() -> Self {
        Self {
            citas: true,
            bibliografia: true,
            min_palabras: 8,
            ..Self::default()
        }
    }

    /// La palabra no cuenta por citas, bibliografía o carátula.
    pub fn excluye(&self, p: &PalabraDocumento) -> bool {
        (self.citas && p.cita)
            || (self.bibliografia && p.region == Region::Bibliografia)
            || (self.caratula && p.region == Region::Caratula)
    }
}

/// Aporte de una fuente al índice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultadoFuente {
    pub fuente: FuenteId,
    /// Palabras del documento atribuidas a esta fuente.
    pub palabras: usize,
    /// `palabras` sobre el total de palabras del documento, de 0 a 100.
    pub porcentaje: f64,
}

/// Un tramo que cuenta para el índice, con las palabras que se le atribuyen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TramoAtribuido {
    pub fuente: FuenteId,
    pub documento: Range<usize>,
    pub en_fuente: Range<usize>,
    /// Palabras del tramo que cuentan para esta fuente.
    pub palabras: usize,
}

/// Índice de similitud y su desglose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resultado {
    pub palabras_totales: usize,
    pub palabras_coincidentes: usize,
    /// Fuentes ordenadas de mayor a menor aporte.
    pub fuentes: Vec<ResultadoFuente>,
    pub tramos: Vec<TramoAtribuido>,
    /// Fuente atribuida a cada palabra del documento.
    pub atribucion: Vec<Option<FuenteId>>,
}

impl Resultado {
    /// Índice de similitud, de 0 a 100.
    pub fn porcentaje(&self) -> f64 {
        porcentaje(self.palabras_coincidentes, self.palabras_totales)
    }
}

#[allow(clippy::cast_precision_loss)]
fn porcentaje(parte: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        parte as f64 * 100.0 / total as f64
    }
}

pub(crate) fn calcular(analisis: &Analisis, exclusiones: &Exclusiones) -> Resultado {
    let total = analisis.palabras.len();
    let excluida: Vec<bool> = analisis
        .palabras
        .iter()
        .map(|p| exclusiones.excluye(p))
        .collect();
    let mut fuera: Vec<FuenteId> = exclusiones.fuentes.clone();

    // Atribuye y vuelve a atribuir sin las fuentes que quedan por debajo del mínimo, hasta
    // que no cambie nada.
    loop {
        let tramos: Vec<_> = analisis
            .tramos
            .iter()
            .filter(|t| !fuera.contains(&t.fuente))
            .filter(|t| {
                let utiles = t.documento.clone().filter(|&i| !excluida[i]).count();
                utiles > 0 && utiles >= exclusiones.min_palabras
            })
            .collect();
        let atribucion = atribuir(&tramos, &excluida);
        let mut fuentes = resumen(&atribucion, total);
        let bajas: Vec<FuenteId> = fuentes
            .iter()
            .filter(|f| f.porcentaje < exclusiones.min_porcentaje_fuente)
            .map(|f| f.fuente)
            .collect();
        if !bajas.is_empty() {
            fuera.extend(bajas);
            continue;
        }
        fuentes.sort_by(|a, b| b.palabras.cmp(&a.palabras).then(a.fuente.cmp(&b.fuente)));
        let tramos = tramos
            .into_iter()
            .filter_map(|t| {
                let palabras = t
                    .documento
                    .clone()
                    .filter(|&i| atribucion[i] == Some(t.fuente))
                    .count();
                (palabras > 0).then(|| TramoAtribuido {
                    fuente: t.fuente,
                    documento: t.documento.clone(),
                    en_fuente: t.en_fuente.clone(),
                    palabras,
                })
            })
            .collect();
        return Resultado {
            palabras_totales: total,
            palabras_coincidentes: atribucion.iter().filter(|a| a.is_some()).count(),
            fuentes,
            tramos,
            atribucion,
        };
    }
}

/// Cada palabra va a una sola fuente: se elige repetidamente la fuente que cubre más
/// palabras todavía libres (con empate, la de menor id).
fn atribuir(tramos: &[&crate::Tramo], excluida: &[bool]) -> Vec<Option<FuenteId>> {
    let mut cubiertas: Vec<(FuenteId, Vec<usize>)> = Vec::new();
    for t in tramos {
        if cubiertas.last().is_none_or(|(f, _)| *f != t.fuente) {
            cubiertas.push((t.fuente, Vec::new()));
        }
        let lista = &mut cubiertas.last_mut().expect("recién agregada").1;
        lista.extend(t.documento.clone().filter(|&i| !excluida[i]));
    }
    for (_, lista) in &mut cubiertas {
        lista.sort_unstable();
        lista.dedup();
    }

    let mut atribucion = vec![None; excluida.len()];
    loop {
        let mejor = cubiertas
            .iter()
            .enumerate()
            .map(|(n, (f, lista))| {
                let libres = lista.iter().filter(|&&i| atribucion[i].is_none()).count();
                (libres, std::cmp::Reverse(*f), n)
            })
            .max();
        let Some((libres, _, n)) = mejor else { break };
        if libres == 0 {
            break;
        }
        let (fuente, lista) = cubiertas.swap_remove(n);
        for i in lista {
            if atribucion[i].is_none() {
                atribucion[i] = Some(fuente);
            }
        }
    }
    atribucion
}

fn resumen(atribucion: &[Option<FuenteId>], total: usize) -> Vec<ResultadoFuente> {
    let mut cuenta: Vec<(FuenteId, usize)> = Vec::new();
    for f in atribucion.iter().flatten() {
        match cuenta.iter_mut().find(|(id, _)| id == f) {
            Some((_, n)) => *n += 1,
            None => cuenta.push((*f, 1)),
        }
    }
    cuenta
        .into_iter()
        .map(|(fuente, palabras)| ResultadoFuente {
            fuente,
            palabras,
            porcentaje: porcentaje(palabras, total),
        })
        .collect()
}

//! Datos ya preparados para dibujar un reporte (lo comparten el HTML y el PDF).

use std::collections::HashMap;
use std::ops::Range;

use huella_motor::{FuenteId, Resultado, TipoFuente};
use huella_texto::{Clase, Region};

use crate::Proyecto;

/// Colores de las fuentes por orden de aporte: (fuerte, claro).
pub(crate) const COLORES: [(&str, &str); 10] = [
    ("#E5484D", "#FCE2E3"),
    ("#8E4EC6", "#EEE3F8"),
    ("#12A594", "#D9F3EF"),
    ("#E2650E", "#FDE6D6"),
    ("#0B74D6", "#DCEBFA"),
    ("#C93D8E", "#F9E0EE"),
    ("#2B9A5A", "#DDF1E4"),
    ("#A87900", "#F6EBCB"),
    ("#3E63DD", "#E1E8FB"),
    ("#8D6346", "#EFE5DD"),
];

/// Un trozo del texto de un bloque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pieza<'a> {
    Texto(&'a str),
    /// Texto atribuido a una fuente.
    Marca {
        texto: &'a str,
        /// Número de la fuente en el reporte (1 es la que más aporta).
        numero: usize,
        /// Índice en `Resultado::tramos`.
        tramo: usize,
    },
}

/// Parte del documento bajo un título de nivel 1 o 2.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seccion {
    pub titulo: String,
    pub pagina: u32,
    pub palabras: usize,
    pub coincidentes: usize,
}

impl Seccion {
    pub fn porcentaje(&self) -> f64 {
        porcentaje(self.coincidentes, self.palabras)
    }
}

#[allow(clippy::cast_precision_loss)]
pub(crate) fn porcentaje(parte: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        parte as f64 * 100.0 / total as f64
    }
}

pub(crate) struct Vista<'a> {
    pub proyecto: &'a Proyecto,
    pub resultado: Resultado,
    numeros: HashMap<FuenteId, usize>,
    /// Palabras de cada bloque.
    bloques: Vec<Range<usize>>,
}

impl<'a> Vista<'a> {
    pub fn new(proyecto: &'a Proyecto) -> Self {
        let resultado = proyecto.resultado();
        let numeros = resultado
            .fuentes
            .iter()
            .enumerate()
            .map(|(i, f)| (f.fuente, i + 1))
            .collect();
        let mut bloques = vec![0..0; proyecto.documento.bloques.len()];
        let palabras = &proyecto.analisis.palabras;
        let mut i = 0;
        while i < palabras.len() {
            let b = palabras[i].bloque as usize;
            let inicio = i;
            while i < palabras.len() && palabras[i].bloque as usize == b {
                i += 1;
            }
            if let Some(r) = bloques.get_mut(b) {
                *r = inicio..i;
            }
        }
        Self {
            proyecto,
            resultado,
            numeros,
            bloques,
        }
    }

    pub fn numero(&self, fuente: FuenteId) -> usize {
        self.numeros.get(&fuente).copied().unwrap_or(0)
    }

    pub fn color(numero: usize) -> (&'static str, &'static str) {
        COLORES[numero.saturating_sub(1) % COLORES.len()]
    }

    pub fn titulo_fuente(&self, fuente: FuenteId) -> &str {
        self.proyecto
            .fuente(fuente)
            .map_or("Fuente sin datos", |f| f.meta.titulo.as_str())
    }

    /// El bloque no cuenta para el índice por las exclusiones elegidas.
    pub fn bloque_excluido(&self, region: Region) -> bool {
        let e = &self.proyecto.exclusiones;
        (e.bibliografia && region == Region::Bibliografia)
            || (e.caratula && region == Region::Caratula)
    }

    /// Texto de un bloque partido en trozos normales y trozos atribuidos a una fuente.
    pub fn piezas(&self, bloque: usize) -> Vec<Pieza<'a>> {
        let texto = self.proyecto.documento.bloques[bloque].texto.as_str();
        let palabras = &self.proyecto.analisis.palabras;
        let atribucion = &self.resultado.atribucion;
        let rango = self.bloques[bloque].clone();
        let mut piezas = Vec::new();
        let mut pos = 0;
        let mut i = rango.start;
        while i < rango.end {
            let Some(fuente) = atribucion[i] else {
                i += 1;
                continue;
            };
            let mut j = i;
            while j < rango.end && atribucion[j] == Some(fuente) {
                j += 1;
            }
            let (inicio, fin) = (palabras[i].rango.start, palabras[j - 1].rango.end);
            if pos < inicio {
                piezas.push(Pieza::Texto(&texto[pos..inicio]));
            }
            let tramo = self
                .resultado
                .tramos
                .iter()
                .position(|t| t.fuente == fuente && t.documento.contains(&i))
                .unwrap_or(0);
            piezas.push(Pieza::Marca {
                texto: &texto[inicio..fin],
                numero: self.numero(fuente),
                tramo,
            });
            pos = fin;
            i = j;
        }
        if pos < texto.len() {
            piezas.push(Pieza::Texto(&texto[pos..]));
        }
        piezas
    }

    /// Texto del documento que cubre un tramo.
    pub fn texto_de_tramo(&self, tramo: usize) -> String {
        let t = &self.resultado.tramos[tramo];
        let palabras = &self.proyecto.analisis.palabras;
        let bloques = &self.proyecto.documento.bloques;
        let mut partes: Vec<&str> = Vec::new();
        let mut i = t.documento.start;
        while i < t.documento.end {
            let b = palabras[i].bloque;
            let inicio = palabras[i].rango.start;
            let mut fin = palabras[i].rango.end;
            while i < t.documento.end && palabras[i].bloque == b {
                fin = palabras[i].rango.end;
                i += 1;
            }
            partes.push(&bloques[b as usize].texto[inicio..fin]);
        }
        partes.join(" ")
    }

    /// Coincidencias por sección (títulos de nivel 1 y 2).
    pub fn secciones(&self) -> Vec<Seccion> {
        let mut secciones: Vec<Seccion> = Vec::new();
        for (b, bloque) in self.proyecto.documento.bloques.iter().enumerate() {
            let es_seccion = matches!(bloque.clase, Clase::Titulo { nivel } if nivel <= 2);
            if es_seccion || secciones.is_empty() {
                secciones.push(Seccion {
                    titulo: if es_seccion {
                        bloque.texto.clone()
                    } else {
                        "Inicio".to_owned()
                    },
                    pagina: bloque.pagina,
                    palabras: 0,
                    coincidentes: 0,
                });
            }
            let s = secciones.last_mut().expect("hay al menos una sección");
            s.palabras += self.bloques[b].len();
            s.coincidentes += self.resultado.atribucion[self.bloques[b].clone()]
                .iter()
                .filter(|a| a.is_some())
                .count();
        }
        secciones.retain(|s| s.palabras > 0);
        secciones
    }

    /// Aporte al índice por tipo de fuente.
    pub fn por_tipo(&self) -> Vec<(TipoFuente, f64)> {
        let mut tipos: Vec<(TipoFuente, usize)> = Vec::new();
        for f in &self.resultado.fuentes {
            let tipo = self
                .proyecto
                .fuente(f.fuente)
                .map_or(TipoFuente::Local, |x| x.meta.tipo);
            match tipos.iter_mut().find(|(t, _)| *t == tipo) {
                Some((_, n)) => *n += f.palabras,
                None => tipos.push((tipo, f.palabras)),
            }
        }
        tipos.sort();
        tipos
            .into_iter()
            .map(|(t, n)| (t, porcentaje(n, self.resultado.palabras_totales)))
            .collect()
    }
}

/// `n` y la palabra en singular o plural: "1 fuente", "3 fuentes".
pub(crate) fn cuenta(n: usize, singular: &str, plural: &str) -> String {
    format!("{n} {}", if n == 1 { singular } else { plural })
}

/// Descripción breve de las exclusiones aplicadas.
pub(crate) fn describir_exclusiones(e: &huella_motor::Exclusiones) -> Vec<String> {
    let mut v = Vec::new();
    if e.citas {
        v.push("citas".to_owned());
    }
    if e.bibliografia {
        v.push("bibliografía".to_owned());
    }
    if e.caratula {
        v.push("carátula".to_owned());
    }
    if e.min_palabras > 0 {
        v.push(format!(
            "coincidencias de menos de {} palabras",
            e.min_palabras
        ));
    }
    if e.min_porcentaje_fuente > 0.0 {
        v.push(format!("fuentes de menos de {} %", e.min_porcentaje_fuente));
    }
    if !e.fuentes.is_empty() {
        v.push(format!("{} fuente(s) elegidas", e.fuentes.len()));
    }
    v
}

/// Fecha `AAAA-MM-DD` a partir de segundos desde 1970 (UTC).
pub(crate) fn fecha(segundos: u64) -> String {
    let dias = i64::try_from(segundos / 86_400).unwrap_or(0);
    // Algoritmo de Howard Hinnant para pasar días a fecha civil.
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::fecha;

    #[test]
    fn fechas() {
        assert_eq!(fecha(0), "1970-01-01");
        assert_eq!(fecha(1_797_206_400), "2026-12-14");
        assert_eq!(fecha(951_782_400), "2000-02-29");
    }
}

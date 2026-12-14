//! Comparación de un análisis de Huella con un informe de Turnitin del mismo documento.
//!
//! La referencia ([`Referencia`]) sale del informe PDF de Turnitin (ver
//! `herramientas/turnitin.py`): el índice, la lista de fuentes y cada frase marcada con su
//! fuente, como texto exacto de un bloque del documento. [`calibrar`] la cruza palabra por
//! palabra con lo que marcó Huella.

use std::collections::{BTreeMap, BTreeSet};

use huella_motor::{Exclusiones, FuenteId};
use serde::{Deserialize, Serialize};

use crate::Proyecto;

/// Lo que marcó Turnitin en un documento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Referencia {
    /// Nombre del documento, relativo a la carpeta del archivo de referencia.
    pub documento: String,
    /// Índice de similitud del informe, de 0 a 100.
    pub indice: Option<f64>,
    #[serde(default)]
    pub opciones: OpcionesTurnitin,
    pub fuentes: Vec<FuenteTurnitin>,
    pub marcas: Vec<Marca>,
}

/// Configuración con la que se generó el informe.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpcionesTurnitin {
    #[serde(default)]
    pub excluir_citas: bool,
    #[serde(default)]
    pub excluir_bibliografia: bool,
    /// "Excluir coincidencias" (por tamaño): si estaba activo no se puede saber el mínimo.
    #[serde(default)]
    pub excluir_coincidencias: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FuenteTurnitin {
    pub numero: u32,
    /// Dominio, institución ("Submitted to …") o referencia de la publicación.
    pub nombre: String,
    /// `internet`, `publicacion` o `estudiante`.
    pub tipo: Option<String>,
    /// Porcentaje del informe; "<1 %" se guarda como 0,5.
    pub porcentaje: Option<f64>,
}

/// Una frase marcada por Turnitin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marca {
    pub fuente: u32,
    /// Bloque del documento (como lo lee Huella).
    pub bloque: usize,
    /// Texto exacto dentro del bloque.
    pub texto: String,
}

impl Referencia {
    /// Exclusiones de Huella equivalentes a la configuración del informe.
    pub fn exclusiones(&self) -> Exclusiones {
        Exclusiones {
            citas: self.opciones.excluir_citas,
            bibliografia: self.opciones.excluir_bibliografia,
            ..Exclusiones::default()
        }
    }
}

/// Diferencia medida con Turnitin, para estimar su índice a partir del de Huella.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Estimacion {
    /// Índice de Turnitin menos índice de Huella, en puntos (media de los informes).
    pub diferencia: f64,
    /// Informes reales con los que se midió.
    pub informes: usize,
    /// Configuración del motor con la que se midió.
    pub ajuste: String,
}

impl Estimacion {
    /// Índice de Turnitin estimado para un índice de Huella, de 0 a 100.
    pub fn turnitin(&self, indice_huella: f64) -> f64 {
        (indice_huella + self.diferencia).clamp(0.0, 100.0)
    }

    pub fn leer(ruta: &std::path::Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(ruta).ok()?).ok()
    }

    pub fn guardar(&self, ruta: &std::path::Path) -> std::io::Result<()> {
        if let Some(carpeta) = ruta.parent() {
            std::fs::create_dir_all(carpeta)?;
        }
        std::fs::write(
            ruta,
            serde_json::to_string_pretty(self).unwrap_or_default() + "\n",
        )
    }
}

/// Resultado de comparar Huella con Turnitin en un documento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calibracion {
    pub indice_turnitin: Option<f64>,
    pub indice_huella: f64,
    /// Palabras del documento que cuentan (sin las excluidas).
    pub palabras: usize,
    /// Palabras marcadas por Turnitin, por Huella y por los dos.
    pub turnitin: usize,
    pub huella: usize,
    pub ambas: usize,
    /// Palabras marcadas por Turnitin cuya fuente es un dominio que está en el corpus.
    pub turnitin_alcanzable: Option<usize>,
    pub ambas_alcanzable: Option<usize>,
    /// Marcas de la referencia que no se encontraron en el documento.
    pub marcas_sin_ubicar: usize,
    pub por_tipo: Vec<PorTipo>,
    /// Fuentes de Turnitin de 1 % o más.
    pub fuentes: Vec<FuenteCalibrada>,
    /// Los tramos más largos que marcó solo Huella y solo Turnitin, para revisar a mano.
    #[serde(default)]
    pub solo_huella: Vec<String>,
    #[serde(default)]
    pub solo_turnitin: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PorTipo {
    pub tipo: String,
    pub turnitin: usize,
    pub ambas: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FuenteCalibrada {
    pub numero: u32,
    pub nombre: String,
    pub tipo: Option<String>,
    pub porcentaje: Option<f64>,
    /// Palabras que Turnitin le atribuye y cuántas marcó también Huella.
    pub turnitin: usize,
    pub ambas: usize,
    /// El dominio está en el corpus.
    pub en_corpus: Option<bool>,
    /// Título de una fuente de Huella del mismo dominio que coincide en esas palabras.
    pub encontrada: Option<String>,
}

impl Calibracion {
    /// Qué parte de lo marcado por Turnitin también marcó Huella, de 0 a 1.
    pub fn recall(&self) -> f64 {
        fraccion(self.ambas, self.turnitin)
    }

    /// Qué parte de lo marcado por Huella también marcó Turnitin, de 0 a 1.
    pub fn precision(&self) -> f64 {
        fraccion(self.ambas, self.huella)
    }

    /// Recall solo sobre lo que venía de dominios que están en el corpus.
    pub fn recall_alcanzable(&self) -> Option<f64> {
        Some(fraccion(self.ambas_alcanzable?, self.turnitin_alcanzable?))
    }

    /// Índice de Turnitin menos índice de Huella, en puntos.
    pub fn diferencia(&self) -> Option<f64> {
        Some(self.indice_turnitin? - self.indice_huella)
    }
}

#[allow(clippy::cast_precision_loss)]
fn fraccion(parte: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        parte as f64 / total as f64
    }
}

/// Dominio de una URL o de un nombre de Turnitin, en minúsculas y sin `www.`.
fn dominio(texto: &str) -> Option<String> {
    let resto = texto.split_once("://").map_or(texto, |(_, r)| r);
    let host = resto.split(['/', '?', '#']).next()?.split(':').next()?;
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (host.contains('.') && !host.contains(' ')).then(|| host.to_string())
}

/// Fuente de Turnitin de cada palabra del análisis (o `None`), y cuántas marcas no se
/// ubicaron.
fn marcas_por_palabra(proyecto: &Proyecto, referencia: &Referencia) -> (Vec<Option<u32>>, usize) {
    let palabras = &proyecto.analisis.palabras;
    let mut por_bloque: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, p) in palabras.iter().enumerate() {
        por_bloque.entry(p.bloque).or_default().push(i);
    }
    let mut marca = vec![None; palabras.len()];
    let mut sin_ubicar = 0;
    let mut desde: BTreeMap<usize, usize> = BTreeMap::new();
    for m in &referencia.marcas {
        let Some(bloque) = proyecto.documento.bloques.get(m.bloque) else {
            sin_ubicar += 1;
            continue;
        };
        let inicio_busqueda = desde.get(&m.bloque).copied().unwrap_or(0);
        let encontrado = bloque
            .texto
            .get(inicio_busqueda..)
            .and_then(|t| t.find(&m.texto))
            .map(|i| i + inicio_busqueda)
            .or_else(|| bloque.texto.find(&m.texto));
        let Some(ini) = encontrado else {
            sin_ubicar += 1;
            continue;
        };
        let fin = ini + m.texto.len();
        desde.insert(m.bloque, fin);
        let Ok(b) = u32::try_from(m.bloque) else {
            continue;
        };
        for &i in por_bloque.get(&b).map_or(&[][..], Vec::as_slice) {
            let r = &palabras[i].rango;
            if r.start < fin && ini < r.end {
                marca[i] = Some(m.fuente);
            }
        }
    }
    (marca, sin_ubicar)
}

/// Cruza el análisis de Huella con la referencia de Turnitin. `dominios` son los dominios del
/// corpus, si se conocen, para separar lo que Huella podía encontrar de lo que no.
#[allow(clippy::too_many_lines)]
pub fn calibrar(
    proyecto: &Proyecto,
    referencia: &Referencia,
    dominios: Option<&BTreeSet<String>>,
) -> Calibracion {
    let resultado = proyecto.resultado();
    let (marca, marcas_sin_ubicar) = marcas_por_palabra(proyecto, referencia);
    let fuentes_tii: BTreeMap<u32, &FuenteTurnitin> =
        referencia.fuentes.iter().map(|f| (f.numero, f)).collect();
    let dominio_huella: BTreeMap<FuenteId, (Option<String>, &str)> = proyecto
        .fuentes
        .iter()
        .map(|f| (f.id, (dominio(&f.meta.origen), f.meta.titulo.as_str())))
        .collect();
    let en_corpus = |numero: u32| -> Option<bool> {
        let d = dominios?;
        Some(
            fuentes_tii
                .get(&numero)
                .and_then(|f| dominio(&f.nombre))
                .is_some_and(|n| d.contains(&n)),
        )
    };

    let mut cal = Calibracion {
        indice_turnitin: referencia.indice,
        indice_huella: resultado.porcentaje(),
        palabras: 0,
        turnitin: 0,
        huella: 0,
        ambas: 0,
        turnitin_alcanzable: dominios.map(|_| 0),
        ambas_alcanzable: dominios.map(|_| 0),
        marcas_sin_ubicar,
        por_tipo: Vec::new(),
        fuentes: Vec::new(),
        solo_huella: Vec::new(),
        solo_turnitin: Vec::new(),
    };
    let mut lado: Vec<Option<bool>> = vec![None; proyecto.analisis.palabras.len()];
    let mut tipos: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut por_fuente: BTreeMap<u32, (usize, usize, Option<String>)> = BTreeMap::new();
    for (i, p) in proyecto.analisis.palabras.iter().enumerate() {
        if proyecto.exclusiones.excluye(p) {
            continue;
        }
        cal.palabras += 1;
        let de_huella = resultado.atribucion.get(i).copied().flatten();
        if de_huella.is_some() {
            cal.huella += 1;
        }
        lado[i] = match (de_huella.is_some(), marca[i].is_some()) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        };
        let Some(de_turnitin) = marca[i] else {
            continue;
        };
        cal.turnitin += 1;
        let ambas = de_huella.is_some();
        if ambas {
            cal.ambas += 1;
        }
        let tipo = fuentes_tii
            .get(&de_turnitin)
            .and_then(|f| f.tipo.clone())
            .unwrap_or_else(|| "desconocido".into());
        let cuenta = tipos.entry(tipo).or_default();
        cuenta.0 += 1;
        cuenta.1 += usize::from(ambas);
        if en_corpus(de_turnitin) == Some(true) {
            *cal.turnitin_alcanzable.get_or_insert(0) += 1;
            *cal.ambas_alcanzable.get_or_insert(0) += usize::from(ambas);
        }
        let fuente = por_fuente.entry(de_turnitin).or_default();
        fuente.0 += 1;
        fuente.1 += usize::from(ambas);
        if fuente.2.is_none()
            && let Some(id) = de_huella
            && let Some((Some(d), titulo)) = dominio_huella.get(&id)
            && fuentes_tii
                .get(&de_turnitin)
                .and_then(|f| dominio(&f.nombre))
                .as_ref()
                == Some(d)
        {
            fuente.2 = Some((*titulo).to_string());
        }
    }
    cal.solo_huella = tramos_de(proyecto, &lado, true);
    cal.solo_turnitin = tramos_de(proyecto, &lado, false);
    cal.por_tipo = tipos
        .into_iter()
        .map(|(tipo, (turnitin, ambas))| PorTipo {
            tipo,
            turnitin,
            ambas,
        })
        .collect();
    cal.fuentes = referencia
        .fuentes
        .iter()
        .filter(|f| f.porcentaje.is_some_and(|p| p >= 1.0))
        .map(|f| {
            let (turnitin, ambas, encontrada) = por_fuente.remove(&f.numero).unwrap_or_default();
            FuenteCalibrada {
                numero: f.numero,
                nombre: f.nombre.clone(),
                tipo: f.tipo.clone(),
                porcentaje: f.porcentaje,
                turnitin,
                ambas,
                en_corpus: en_corpus(f.numero),
                encontrada,
            }
        })
        .collect();
    cal
}

/// Los 20 tramos más largos de palabras seguidas (en un mismo bloque) con `lado == quien`.
fn tramos_de(proyecto: &Proyecto, lado: &[Option<bool>], quien: bool) -> Vec<String> {
    let palabras = &proyecto.analisis.palabras;
    let mut tramos: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < palabras.len() {
        if lado[i] != Some(quien) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < palabras.len()
            && lado[j + 1] == Some(quien)
            && palabras[j + 1].bloque == palabras[i].bloque
        {
            j += 1;
        }
        tramos.push((i, j));
        i = j + 1;
    }
    tramos.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
    tramos
        .into_iter()
        .take(20)
        .filter_map(|(a, b)| {
            let bloque = proyecto
                .documento
                .bloques
                .get(usize::try_from(palabras[a].bloque).ok()?)?;
            let texto = bloque
                .texto
                .get(palabras[a].rango.start..palabras[b].rango.end)?;
            Some(format!("[{}] {texto}", b - a + 1))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use huella_motor::{Configuracion, Corpus, MetaFuente};

    fn proyecto(texto: &str, fuente: &str, origen: &str) -> Proyecto {
        let doc = huella_texto::leer_texto(texto);
        let mut corpus = Corpus::new(Configuracion::default());
        corpus.agregar_texto(MetaFuente::new("Fuente", origen), fuente);
        let analisis = corpus.analizar(&doc);
        Proyecto::nuevo("doc.txt", doc, &corpus, analisis, Exclusiones::default())
    }

    #[test]
    fn cuenta_recall_y_precision() {
        let copiado = "la lectura guiada permite acompañar a los estudiantes al interpretar textos";
        let propio = "este párrafo fue escrito por la autora sin copiar de ninguna parte conocida";
        let otro = "y esta frase la marcó turnitin pero no está en ninguna fuente nuestra";
        let p = proyecto(
            &format!("{copiado} {propio} {otro}"),
            &format!("texto previo {copiado} texto final"),
            "https://repositorio.ucv.edu.pe/handle/1/2",
        );
        let r = Referencia {
            documento: "doc.txt".into(),
            indice: Some(50.0),
            opciones: OpcionesTurnitin::default(),
            fuentes: vec![
                FuenteTurnitin {
                    numero: 1,
                    nombre: "repositorio.ucv.edu.pe".into(),
                    tipo: Some("internet".into()),
                    porcentaje: Some(30.0),
                },
                FuenteTurnitin {
                    numero: 2,
                    nombre: "Submitted to Universidad X".into(),
                    tipo: Some("estudiante".into()),
                    porcentaje: Some(20.0),
                },
            ],
            marcas: vec![
                Marca {
                    fuente: 1,
                    bloque: 0,
                    texto: copiado.into(),
                },
                Marca {
                    fuente: 2,
                    bloque: 0,
                    texto: otro.into(),
                },
                Marca {
                    fuente: 2,
                    bloque: 0,
                    texto: "no está en el documento".into(),
                },
            ],
        };
        let dominios: BTreeSet<String> = ["repositorio.ucv.edu.pe".to_string()].into();
        let c = calibrar(&p, &r, Some(&dominios));
        assert_eq!(c.marcas_sin_ubicar, 1);
        assert_eq!(c.turnitin, 11 + 13);
        assert_eq!(c.ambas, 11);
        assert_eq!(c.huella, 11);
        assert!((c.precision() - 1.0).abs() < 1e-9);
        assert!((c.recall() - 11.0 / 24.0).abs() < 1e-9);
        assert_eq!(c.recall_alcanzable(), Some(1.0));
        assert_eq!(c.fuentes[0].encontrada.as_deref(), Some("Fuente"));
        assert_eq!(c.fuentes[1].en_corpus, Some(false));
        assert_eq!(
            c.por_tipo,
            vec![
                PorTipo {
                    tipo: "estudiante".into(),
                    turnitin: 13,
                    ambas: 0
                },
                PorTipo {
                    tipo: "internet".into(),
                    turnitin: 11,
                    ambas: 11
                },
            ]
        );
    }

    #[test]
    fn dominios() {
        assert_eq!(
            dominio("http://hdl.handle.net/20.500/1").as_deref(),
            Some("hdl.handle.net")
        );
        assert_eq!(
            dominio("www.slideshare.net").as_deref(),
            Some("slideshare.net")
        );
        assert_eq!(dominio("Submitted to Universidad X"), None);
    }
}

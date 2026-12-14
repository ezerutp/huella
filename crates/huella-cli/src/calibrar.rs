//! `huella calibrar`: compara Huella con informes de Turnitin.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use huella_motor::{Configuracion, Corpus, MetaFuente};
use huella_reporte::Proyecto;
use huella_reporte::calibracion::{Calibracion, Referencia, calibrar};
use huella_texto::{Documento, Opciones};

use crate::analizar::{Destino, archivos, leer_varios};

/// Una configuración del motor y el mínimo de palabras por coincidencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ajuste {
    pub configuracion: Configuracion,
    pub min_palabras: usize,
}

impl Ajuste {
    fn nombre(self) -> String {
        let c = self.configuracion;
        format!(
            "k={} w={} hueco={} común={} mínimo={}",
            c.k, c.w, c.hueco, c.comun, self.min_palabras
        )
    }
}

/// Valores que prueba `--barrido`. El hueco y un mínimo de palabras casi no cambian el
/// resultado (medido): se prueban k, w y el límite de frases comunes.
pub fn barrido() -> Vec<Ajuste> {
    let mut res = Vec::new();
    for k in [4, 5, 6] {
        for w in [1, 2, 4] {
            for comun in [0, 3, 5, 10, 20, 40] {
                res.push(Ajuste {
                    configuracion: Configuracion {
                        k,
                        w,
                        hueco: 2,
                        comun,
                    },
                    min_palabras: 0,
                });
            }
        }
    }
    res
}

/// Las fuentes contra las que se compara, ya leídas, para armar un corpus con cualquier
/// configuración sin volver a leerlas.
enum Fuentes {
    Textos(Vec<(MetaFuente, String)>),
    Documentos(Vec<(MetaFuente, Documento)>),
}

impl Fuentes {
    fn corpus(&self, configuracion: Configuracion) -> Corpus {
        let mut corpus = Corpus::new(configuracion);
        match self {
            Fuentes::Textos(t) => {
                corpus.agregar_textos(t.clone());
            }
            Fuentes::Documentos(d) => {
                for (meta, doc) in d {
                    corpus.agregar(meta.clone(), doc);
                }
            }
        }
        corpus
    }
}

struct Caso {
    nombre: String,
    referencia: Referencia,
    documento: Documento,
    fuentes: Fuentes,
    dominios: Option<BTreeSet<String>>,
}

fn preparar(
    ruta: &Path,
    contra: &Destino,
    opciones: Opciones,
    max_fuentes: usize,
) -> Result<Caso, String> {
    let texto = std::fs::read_to_string(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    let referencia: Referencia =
        serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", ruta.display()))?;
    let ruta_doc = ruta
        .parent()
        .unwrap_or(Path::new("."))
        .join(&referencia.documento);
    let documento = huella_texto::leer_con(&ruta_doc, opciones)
        .map_err(|e| format!("{}: {e}", ruta_doc.display()))?;
    let (fuentes, dominios) = match contra {
        Destino::Corpus(base) => {
            let almacen = huella_corpus::Almacen::abrir(base)
                .map_err(|e| format!("{}: {e}", base.display()))?;
            let textos = almacen
                .textos_para(&documento, max_fuentes)
                .map_err(|e| e.to_string())?;
            let dominios = almacen.dominios().map_err(|e| e.to_string())?;
            (Fuentes::Textos(textos), Some(dominios))
        }
        Destino::Carpeta(carpeta) => {
            let rutas: Vec<PathBuf> = archivos(carpeta)
                .map_err(|e| format!("{}: {e}", carpeta.display()))?
                .into_iter()
                .filter(|r| r != &ruta_doc)
                .collect();
            let mut docs = Vec::new();
            for (r, leido) in rutas.iter().zip(leer_varios(&rutas, opciones)) {
                match leido {
                    Ok(d) => docs.push((
                        MetaFuente::new(
                            r.file_name().map_or_else(
                                || r.display().to_string(),
                                |n| n.to_string_lossy().into_owned(),
                            ),
                            r.display().to_string(),
                        ),
                        d,
                    )),
                    Err(e) => eprintln!("huella: se omite {}: {e}", r.display()),
                }
            }
            (Fuentes::Documentos(docs), None)
        }
    };
    Ok(Caso {
        nombre: referencia.documento.clone(),
        referencia,
        documento,
        fuentes,
        dominios,
    })
}

fn medir(caso: &Caso, ajuste: Ajuste) -> Calibracion {
    let corpus = caso.fuentes.corpus(ajuste.configuracion);
    let analisis = corpus.analizar(&caso.documento);
    let mut exclusiones = caso.referencia.exclusiones();
    exclusiones.min_palabras = ajuste.min_palabras;
    let proyecto = Proyecto::nuevo(
        &caso.nombre,
        caso.documento.clone(),
        &corpus,
        analisis,
        exclusiones,
    );
    calibrar(&proyecto, &caso.referencia, caso.dominios.as_ref())
}

/// Resultado de un ajuste en todos los informes.
pub struct Fila {
    pub ajuste: Ajuste,
    pub casos: Vec<(String, Calibracion)>,
}

impl Fila {
    /// Diferencia media (Turnitin menos Huella), en puntos.
    pub fn diferencia_media(&self) -> Option<f64> {
        let difs: Vec<f64> = self
            .casos
            .iter()
            .filter_map(|(_, c)| c.diferencia())
            .collect();
        #[allow(clippy::cast_precision_loss)]
        (!difs.is_empty()).then(|| difs.iter().sum::<f64>() / difs.len() as f64)
    }

    fn media(&self, f: impl Fn(&Calibracion) -> Option<f64>) -> Option<f64> {
        let v: Vec<f64> = self.casos.iter().filter_map(|(_, c)| f(c)).collect();
        #[allow(clippy::cast_precision_loss)]
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    }
}

pub fn ejecutar(
    referencias: &[PathBuf],
    contra: &Destino,
    opciones: Opciones,
    max_fuentes: usize,
    ajustes: &[Ajuste],
) -> Result<Vec<Fila>, String> {
    let mut casos = Vec::new();
    for r in referencias {
        let caso = preparar(r, contra, opciones, max_fuentes)?;
        eprintln!(
            "huella: {}: {} marcas de Turnitin, {} fuentes candidatas",
            caso.nombre,
            caso.referencia.marcas.len(),
            match &caso.fuentes {
                Fuentes::Textos(t) => t.len(),
                Fuentes::Documentos(d) => d.len(),
            }
        );
        casos.push(caso);
    }
    Ok(ajustes
        .iter()
        .map(|&ajuste| Fila {
            ajuste,
            casos: casos
                .iter()
                .map(|c| (c.nombre.clone(), medir(c, ajuste)))
                .collect(),
        })
        .collect())
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

/// Detalle de un ajuste.
pub fn detalle(fila: &Fila) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "Ajuste: {}", fila.ajuste.nombre());
    for (nombre, c) in &fila.casos {
        let _ = writeln!(s, "\n{nombre}");
        let _ = writeln!(
            s,
            "  Índice:       Turnitin {}, Huella {:.1} %{}",
            c.indice_turnitin
                .map_or_else(|| "?".into(), |i| format!("{i:.0} %")),
            c.indice_huella,
            c.diferencia()
                .map_or_else(String::new, |d| format!(" (diferencia {d:+.1})"))
        );
        let _ = writeln!(
            s,
            "  Palabras:     {} contadas; Turnitin marcó {}, Huella {}, las dos {}",
            c.palabras, c.turnitin, c.huella, c.ambas
        );
        let _ = writeln!(
            s,
            "  Recall:       {} de lo que marcó Turnitin",
            pct(c.recall())
        );
        if let (Some(r), Some(t)) = (c.recall_alcanzable(), c.turnitin_alcanzable) {
            let _ = writeln!(
                s,
                "  Alcanzable:   {} de lo que viene de dominios del corpus ({t} palabras)",
                pct(r)
            );
        }
        let _ = writeln!(
            s,
            "  Precisión:    {} de lo que marcó Huella",
            pct(c.precision())
        );
        if c.marcas_sin_ubicar > 0 {
            let _ = writeln!(s, "  Sin ubicar:   {} marcas", c.marcas_sin_ubicar);
        }
        let _ = writeln!(s, "  Por tipo de fuente de Turnitin:");
        for t in &c.por_tipo {
            let _ = writeln!(
                s,
                "    {:<12} {:>6} palabras, Huella encontró {:>6} ({})",
                t.tipo,
                t.turnitin,
                t.ambas,
                pct(if t.turnitin == 0 {
                    0.0
                } else {
                    #[allow(clippy::cast_precision_loss)]
                    {
                        t.ambas as f64 / t.turnitin as f64
                    }
                })
            );
        }
        let _ = writeln!(s, "  Fuentes de Turnitin de 1 % o más:");
        for f in &c.fuentes {
            let _ = writeln!(
                s,
                "    {:>3}. {:<45} {:>3.0} %  {:>5} palabras, Huella {:>5}{}{}",
                f.numero,
                recortar(&f.nombre, 45),
                f.porcentaje.unwrap_or(0.0),
                f.turnitin,
                f.ambas,
                match f.en_corpus {
                    Some(true) => "  · dominio en el corpus",
                    _ => "",
                },
                f.encontrada
                    .as_ref()
                    .map_or_else(String::new, |t| format!("  · {}", recortar(t, 50)))
            );
        }
    }
    if mostrar_ejemplos() {
        for (nombre, c) in &fila.casos {
            let _ = writeln!(s, "\n{nombre}: marcado solo por Huella (los más largos)");
            for t in &c.solo_huella {
                let _ = writeln!(s, "  {}", recortar(t, 160));
            }
            let _ = writeln!(s, "\n{nombre}: marcado solo por Turnitin (los más largos)");
            for t in &c.solo_turnitin {
                let _ = writeln!(s, "  {}", recortar(t, 160));
            }
        }
    }
    if let Some(d) = fila.diferencia_media() {
        let _ = writeln!(
            s,
            "\nDiferencia media con Turnitin: {d:+.1} puntos en {} informe(s)",
            fila.casos.len()
        );
    }
    s
}

/// Dónde se guarda la diferencia medida con Turnitin: `HUELLA_CALIBRACION` o la carpeta de
/// configuración del usuario.
pub fn ruta_estimacion() -> PathBuf {
    std::env::var_os("HUELLA_CALIBRACION").map_or_else(
        || {
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("huella")
                .join("calibracion.json")
        },
        PathBuf::from,
    )
}

/// Guarda la diferencia media de un ajuste para que `analizar` estime el índice de
/// Turnitin.
pub fn guardar_estimacion(fila: &Fila) -> Result<PathBuf, String> {
    let diferencia = fila
        .diferencia_media()
        .ok_or("las referencias no traen el índice de Turnitin")?;
    let estimacion = huella_reporte::calibracion::Estimacion {
        diferencia,
        informes: fila.casos.len(),
        ajuste: fila.ajuste.nombre(),
    };
    let ruta = ruta_estimacion();
    estimacion
        .guardar(&ruta)
        .map_err(|e| format!("{}: {e}", ruta.display()))?;
    Ok(ruta)
}

/// Línea con el índice de Turnitin estimado, si hay una calibración guardada.
pub fn linea_estimacion(indice_huella: f64) -> Option<String> {
    let e = huella_reporte::calibracion::Estimacion::leer(&ruta_estimacion())?;
    Some(format!(
        "Turnitin est.: ~{:.0} % (Huella {:+.1}, medido con {} informe{} real{}; varía con el corpus)\n",
        e.turnitin(indice_huella),
        e.diferencia,
        e.informes,
        if e.informes == 1 { "" } else { "s" },
        if e.informes == 1 { "" } else { "es" },
    ))
}

/// `HUELLA_EJEMPLOS=1` agrega al detalle los tramos que marcó solo uno de los dos.
fn mostrar_ejemplos() -> bool {
    std::env::var_os("HUELLA_EJEMPLOS").is_some_and(|v| v == "1")
}

/// Una línea por ajuste, de mejor a peor F1 medio.
pub fn tabla(filas: &[Fila]) -> String {
    let mut orden: Vec<&Fila> = filas.iter().collect();
    orden.sort_by(|a, b| {
        let fa = a.media(|c| Some(f1(c))).unwrap_or(0.0);
        let fb = b.media(|c| Some(f1(c))).unwrap_or(0.0);
        fb.total_cmp(&fa)
    });
    let mut s = String::from(
        "ajuste                                       índice  dif.   recall  alcanz.  precisión  F1\n",
    );
    for f in orden {
        let _ = writeln!(
            s,
            "{:<44} {:>5.1}  {:>+5.1}  {:>6}  {:>7}  {:>9}  {:>3}",
            f.ajuste.nombre(),
            f.media(|c| Some(c.indice_huella)).unwrap_or(0.0),
            f.diferencia_media().unwrap_or(0.0),
            pct(f.media(|c| Some(c.recall())).unwrap_or(0.0)),
            f.media(Calibracion::recall_alcanzable)
                .map_or_else(|| "-".into(), pct),
            pct(f.media(|c| Some(c.precision())).unwrap_or(0.0)),
            pct(f.media(|c| Some(f1(c))).unwrap_or(0.0)),
        );
    }
    s
}

/// Media armónica de recall y precisión.
fn f1(c: &Calibracion) -> f64 {
    let (r, p) = (c.recall(), c.precision());
    if r + p == 0.0 {
        0.0
    } else {
        2.0 * r * p / (r + p)
    }
}

fn recortar(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut r: String = s.chars().take(n - 1).collect();
        r.push('…');
        r
    }
}

pub fn json(filas: &[Fila]) -> String {
    let v: Vec<serde_json::Value> = filas
        .iter()
        .map(|f| {
            serde_json::json!({
                "k": f.ajuste.configuracion.k,
                "w": f.ajuste.configuracion.w,
                "hueco": f.ajuste.configuracion.hueco,
                "comun": f.ajuste.configuracion.comun,
                "min_palabras": f.ajuste.min_palabras,
                "diferencia_media": f.diferencia_media(),
                "casos": f.casos.iter().map(|(n, c)| serde_json::json!({
                    "documento": n,
                    "recall": c.recall(),
                    "precision": c.precision(),
                    "recall_alcanzable": c.recall_alcanzable(),
                    "detalle": c,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

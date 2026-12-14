//! Mide el corpus a escala con textos sintéticos.
//!
//! ```sh
//! cargo run --release -p huella-corpus --example escala -- escala.sqlite 20000 8000
//! ```
//!
//! Crea (o completa) un corpus con `N` documentos de `P` palabras: palabras inventadas con
//! una distribución parecida a la del español y algunas frases repetidas en muchos
//! documentos, como las fórmulas de las tesis. Luego analiza un documento que copia partes
//! de tres fuentes y mide cuánto tarda.

use std::sync::Arc;
use std::time::Instant;

use huella_corpus::{Almacen, MetaDocumento};
use huella_motor::{Exclusiones, TipoFuente};

/// Generador pseudoaleatorio pequeño y determinista (xorshift).
struct Azar(u64);

impl Azar {
    fn siguiente(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn hasta(&mut self, n: usize) -> usize {
        usize::try_from(self.siguiente() % n as u64).unwrap_or(0)
    }
}

fn vocabulario() -> Vec<String> {
    let silabas = [
        "ca", "de", "la", "en", "ti", "mo", "ra", "pe", "sa", "lo", "ne", "ri", "ta", "co", "me",
        "pa", "do", "ci", "ga", "tu", "ble", "tra", "pro", "con", "es", "an", "ver", "dad", "ción",
        "men", "to", "li", "za",
    ];
    let mut azar = Azar(7);
    let mut v: Vec<String> = [
        "de", "la", "que", "el", "en", "y", "a", "los", "del", "se", "las", "por", "un", "para",
        "con", "no", "una", "su", "al", "lo",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    while v.len() < 20_000 {
        let n = 2 + azar.hasta(3);
        v.push((0..n).map(|_| silabas[azar.hasta(silabas.len())]).collect());
    }
    v
}

/// Una palabra con distribución aproximada de Zipf.
fn palabra<'a>(v: &'a [String], azar: &mut Azar) -> &'a str {
    let u = f64::from(u32::try_from(azar.siguiente() % 1_000_000).unwrap_or(0)) / 1_000_000.0;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let i = ((v.len() as f64).powf(u) - 1.0) as usize;
    &v[i.min(v.len() - 1)]
}

fn texto(v: &[String], formulas: &[String], palabras: usize, semilla: u64) -> String {
    let mut azar = Azar(semilla.wrapping_mul(2).wrapping_add(1));
    let mut t = String::with_capacity(palabras * 7);
    let mut n = 0;
    while n < palabras {
        if azar.hasta(40) == 0 {
            let f = &formulas[azar.hasta(formulas.len())];
            t.push_str(f);
            n += f.split(' ').count();
        } else {
            for _ in 0..12 {
                t.push_str(palabra(v, &mut azar));
                t.push(' ');
            }
            n += 12;
        }
        t.push_str(". ");
    }
    t
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ruta = args.get(1).map_or("escala.sqlite", String::as_str);
    let n: u64 = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(2000);
    let palabras: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(8000);

    let v = vocabulario();
    let mut azar = Azar(99);
    let formulas: Vec<String> = (0..300)
        .map(|_| {
            (0..15)
                .map(|_| palabra(&v, &mut azar))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();

    let almacen = Arc::new(Almacen::abrir(ruta).expect("abre el corpus"));
    let ya = almacen.documentos().expect("cuenta");
    if ya < n {
        let inicio = Instant::now();
        let hilos = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        std::thread::scope(|s| {
            for h in 0..hilos as u64 {
                let (almacen, v, formulas) = (Arc::clone(&almacen), &v, &formulas);
                s.spawn(move || {
                    let mut i = ya + h;
                    while i < n {
                        let meta = MetaDocumento {
                            titulo: format!("Tesis sintética {i}"),
                            autores: String::new(),
                            anio: None,
                            origen: format!("sintetico:{i}"),
                            tipo: TipoFuente::Repositorio,
                        };
                        almacen
                            .agregar_documento(&meta, &texto(v, formulas, palabras, i + 1))
                            .expect("agrega");
                        if i.is_multiple_of(1000) {
                            eprintln!("{i} documentos ({:.0} s)", inicio.elapsed().as_secs_f64());
                        }
                        i += hilos as u64;
                    }
                });
            }
        });
        almacen.consolidar().expect("consolida");
        eprintln!("indexado en {:.0} s", inicio.elapsed().as_secs_f64());
    }
    let r = almacen.resumen().expect("resumen");
    #[allow(clippy::cast_precision_loss)]
    let gb = r.bytes as f64 / 1e9;
    println!(
        "corpus: {} documentos, {} millones de palabras, {} huellas, {gb:.1} GB",
        r.documentos,
        r.palabras / 1_000_000,
        r.huellas
    );

    // Documento de 11 000 palabras: texto propio con trozos de tres fuentes.
    let mut doc = texto(&v, &formulas, 9000, 123_456_789);
    for i in [3, n / 2, n - 1] {
        let fuente = texto(&v, &formulas, palabras, i + 1);
        let trozo: Vec<&str> = fuente.split(' ').skip(500).take(700).collect();
        doc.push_str(&trozo.join(" "));
        doc.push_str(". ");
    }
    let doc = huella_texto::leer_texto(&doc);

    for vuelta in 1..=2 {
        let inicio = Instant::now();
        let candidatos = almacen.candidatos(&doc, 300).expect("candidatos");
        let t_candidatos = inicio.elapsed();
        let inicio = Instant::now();
        let corpus = almacen.corpus_para(&doc, 300).expect("corpus");
        let t_corpus = inicio.elapsed();
        let resultado = corpus.analizar(&doc).calcular(&Exclusiones::default());
        println!(
            "vuelta {vuelta}: {} candidatos en {:.2} s; analizar completo (candidatos, \
             cargar y comparar) {:.2} s; índice {:.1} % con {} fuentes",
            candidatos.len(),
            t_candidatos.as_secs_f64(),
            inicio.elapsed().as_secs_f64(),
            resultado.porcentaje(),
            resultado.fuentes.len()
        );
        let _ = t_corpus;
    }
}

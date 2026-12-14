//! Un documento de 12 000 palabras contra 100 fuentes de 20 000 palabras.

use std::fmt::Write as _;
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use huella_motor::{Configuracion, Corpus, Exclusiones, MetaFuente};

/// Texto pseudoaleatorio y reproducible con un vocabulario de 5 000 palabras.
fn texto(semilla: u64, palabras: usize) -> String {
    let mut x = semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut s = String::with_capacity(palabras * 8);
    for _ in 0..palabras {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let _ = write!(s, "p{} ", x % 5_000);
    }
    s
}

fn corpus() -> (Corpus, huella_texto::Documento) {
    let mut corpus = Corpus::new(Configuracion::default());
    let fuentes: Vec<String> = (0..100).map(|i| texto(i + 1, 20_000)).collect();
    for (i, f) in fuentes.iter().enumerate() {
        corpus.agregar_texto(MetaFuente::new(format!("fuente {i}"), "bench"), f);
    }
    // Mosaico: trozos de 40 palabras de 30 fuentes y texto propio entre ellos.
    let mut doc = String::new();
    for i in 0..150 {
        if i % 5 == 0 {
            let f: Vec<&str> = fuentes[i % 30].split(' ').collect();
            doc.push_str(&f[i * 50..i * 50 + 40].join(" "));
            doc.push(' ');
        } else {
            doc.push_str(&texto(1_000 + i as u64, 80));
        }
    }
    (corpus, huella_texto::leer_texto(&doc))
}

fn bench(c: &mut Criterion) {
    let (corpus, doc) = corpus();
    c.bench_function("indexar 100 fuentes de 20 000 palabras", |b| {
        let fuentes: Vec<String> = (0..100).map(|i| texto(i + 1, 20_000)).collect();
        b.iter(|| {
            let mut c = Corpus::new(Configuracion::default());
            for f in &fuentes {
                c.agregar_texto(MetaFuente::new("f", "bench"), f);
            }
            black_box(c.huellas())
        });
    });
    c.bench_function("analizar 12 000 palabras", |b| {
        b.iter(|| black_box(corpus.analizar(black_box(&doc))));
    });
    let analisis = corpus.analizar(&doc);
    c.bench_function("recalcular con exclusiones", |b| {
        b.iter(|| black_box(analisis.calcular(black_box(&Exclusiones::recomendadas()))));
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(10);
    targets = bench
}
criterion_main!(benches);

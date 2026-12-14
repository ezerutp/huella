//! Pasa pares conocidos por el modelo para ver cuántos acierta.
//!
//! ```sh
//! DEEPSEEK_API_KEY=… cargo run -p huella-ia --example calibrar -- crates/huella-ia/calibracion/pares.tsv
//! ```
//!
//! Cada línea del archivo es `etiqueta<TAB>texto A<TAB>texto B`; la etiqueta `parafrasis`
//! marca los pares que sí lo son. Usa la misma configuración que la CLI (`HUELLA_IA_URL`,
//! `HUELLA_IA_MODELO`, `HUELLA_IA_CLAVE` o `DEEPSEEK_API_KEY`).

use huella_ia::Cliente;
use huella_ia::parafrasis::{self, Opciones, Par};
use huella_motor::MetaFuente;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ruta = std::env::args().nth(1).ok_or("falta el archivo de pares")?;
    let texto = std::fs::read_to_string(ruta)?;
    let filas: Vec<Vec<&str>> = texto
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|c| c.len() == 3)
        .collect();
    let pares: Vec<Par> = filas
        .iter()
        .enumerate()
        .map(|(i, c)| {
            // Cada par en su propio "bloque" para que no se agrupen.
            let mut p = Par::suelto(c[1], MetaFuente::new(c[0], i.to_string()), c[2]);
            p.bloque = u32::try_from(i).unwrap_or(u32::MAX);
            p
        })
        .collect();
    let cliente = Cliente::desde_entorno()?;
    let opciones = Opciones {
        confianza: 0.0,
        ..Opciones::default()
    };
    let informe = parafrasis::consultar(&cliente, &pares, &opciones, &|_| {}).await?;
    let mut aciertos = 0;
    for (i, c) in filas.iter().enumerate() {
        let hallada = informe.parafrasis.iter().find(|p| p.bloque as usize == i);
        let dice = hallada.is_some();
        let es = c[0] == "parafrasis";
        if dice == es {
            aciertos += 1;
        }
        println!(
            "{}\t{}\t{}\t{}",
            if dice == es { "ok" } else { "MAL" },
            c[0],
            hallada.map_or_else(|| "-".to_owned(), |p| format!("{:.2}", p.confianza)),
            hallada.map_or("", |p| p.motivo.as_str())
        );
    }
    println!(
        "{aciertos} de {} bien · {} tokens de entrada, {} de salida",
        filas.len(),
        informe.uso.entrada,
        informe.uso.salida
    );
    Ok(())
}

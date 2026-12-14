//! Pide la paráfrasis de los párrafos con más coincidencias de un `.huella`, para revisar el
//! prompt a mano.
//!
//! ```sh
//! DEEPSEEK_API_KEY=… cargo run -p huella-ia --example parafrasear -- analisis.huella [n]
//! ```
//!
//! Usa la misma configuración que la CLI (`HUELLA_IA_URL`, `HUELLA_IA_MODELO`,
//! `HUELLA_IA_CLAVE` o `DEEPSEEK_API_KEY`).

use huella_ia::Cliente;
use huella_ia::reescritura;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let ruta = args.next().ok_or("falta el archivo .huella")?;
    let n: usize = args.next().map_or(Ok(3), |a| a.parse())?;
    let proyecto = huella_reporte::abrir(ruta)?;
    let cliente = Cliente::desde_entorno()?;

    // Los párrafos con más palabras que coinciden.
    let resultado = proyecto.resultado();
    let mut por_bloque = vec![0usize; proyecto.documento.bloques.len()];
    for (i, a) in resultado.atribucion.iter().enumerate() {
        if a.is_some() {
            por_bloque[proyecto.analisis.palabras[i].bloque as usize] += 1;
        }
    }
    let mut bloques: Vec<usize> = (0..por_bloque.len()).collect();
    bloques.sort_by_key(|&b| std::cmp::Reverse(por_bloque[b]));

    for &b in bloques.iter().take(n) {
        let Some(pedido) = reescritura::preparar(&proyecto, b) else {
            continue;
        };
        println!(
            "=== Bloque {b} · {} · {} palabras que coinciden",
            pedido.seccion, por_bloque[b]
        );
        println!("--- Original\n{}\n", pedido.parrafo);
        for f in &pedido.fuentes {
            println!("--- Fuente: {}", f.titulo);
        }
        match reescritura::parafrasear(&cliente, &pedido).await {
            Ok((p, uso)) => {
                println!(
                    "--- Propuesta ({} + {} tokens)\n{}\n",
                    uso.entrada, uso.salida, p.texto
                );
                println!("--- Nota: {}", p.nota);
                println!("--- Avisos: {:?}\n", p.avisos);
            }
            Err(e) => println!("--- Error: {e}\n"),
        }
    }
    Ok(())
}

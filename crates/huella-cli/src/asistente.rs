//! `huella asistente`: explicación y sugerencias del modelo de lenguaje sobre un análisis.

use std::io::IsTerminal;
use std::path::Path;

use huella_ia::asistente::{self, Avance, Opciones};
use huella_reporte::Proyecto;

/// Consulta al asistente y guarda la respuesta en el mismo `.huella`. Con `simular`, solo
/// muestra lo que se enviaría y devuelve `None`.
pub fn ejecutar(
    archivo: &Path,
    max_fragmentos: usize,
    simular: bool,
) -> Result<Option<Proyecto>, String> {
    let mut proyecto =
        huella_reporte::abrir(archivo).map_err(|e| format!("{}: {e}", archivo.display()))?;
    let opciones = Opciones {
        max_fragmentos,
        ..Opciones::default()
    };
    let envio = asistente::preparar(&proyecto, &opciones);
    let cliente = huella_ia::Cliente::desde_entorno();
    let destino = cliente.as_ref().map_or_else(
        |_| "al modelo".to_owned(),
        |c| format!("a {} en {}", c.modelo(), c.url()),
    );
    eprintln!(
        "huella: asistente: se envían {destino} la tabla de {} secciones y {} fragmentos \
         con su fuente ({} palabras); el documento completo no se envía",
        envio.secciones.len(),
        envio.fragmentos.len(),
        envio.palabras()
    );
    if simular {
        for f in &envio.fragmentos {
            let corto: String = f.texto.chars().take(80).collect();
            eprintln!(
                "huella: asistente:   p. {} · {} · «{corto}…»",
                f.pagina, f.seccion
            );
        }
        return Ok(None);
    }
    let cliente = cliente.map_err(|e| format!("asistente: {e}"))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let terminal = std::io::stderr().is_terminal();
    let aviso = |a: Avance| {
        if terminal {
            eprint!("\rhuella: asistente: consulta {}/{}   ", a.hechas, a.total);
            if a.hechas == a.total {
                eprintln!();
            }
        }
    };
    let (resultado, uso, error) = runtime
        .block_on(asistente::consultar(&cliente, &envio, &opciones, &aviso))
        .map_err(|e| format!("asistente: {e}"))?;
    eprintln!(
        "huella: asistente: {} tokens de entrada, {} de salida",
        uso.entrada, uso.salida
    );
    if let Some(e) = error {
        eprintln!("huella: asistente: algunas consultas fallaron: {e}");
    }
    // Se guarda antes de imprimir: la respuesta ya está pagada aunque la salida se corte.
    proyecto.asistente = Some(resultado);
    huella_reporte::guardar(&proyecto, archivo)
        .map_err(|e| format!("{}: {e}", archivo.display()))?;
    eprintln!(
        "huella: asistente: respuesta guardada en {}",
        archivo.display()
    );
    if let Some(a) = &proyecto.asistente {
        imprimir(a);
    }
    Ok(Some(proyecto))
}

fn imprimir(a: &huella_reporte::asistente::Asistente) {
    let e = &a.explicacion;
    println!("{}\n", e.resumen);
    for s in &e.secciones {
        println!("[{}] {}: {}", s.peso.nombre(), s.titulo, s.comentario);
    }
    if !e.prioridades.is_empty() {
        println!("\nPor dónde empezar:");
        for (i, p) in e.prioridades.iter().enumerate() {
            println!("  {}. {p}", i + 1);
        }
    }
    if !a.sugerencias.is_empty() {
        println!("\nFragmentos:");
    }
    for s in &a.sugerencias {
        let corto: String = s.texto.chars().take(100).collect();
        println!("\n- p. {} · {} · {}", s.pagina, s.seccion, s.tipo.nombre());
        println!("  «{corto}…» ({})", s.fuente);
        println!("  Por qué: {}", s.por_que);
        println!("  Qué cambiar: {}", s.que_cambiar);
        if !s.idea.is_empty() {
            println!("  Idea para empezar: {}", s.idea);
        }
    }
}

//! Línea de comandos de Huella.

fn main() {
    let version = env!("CARGO_PKG_VERSION");
    if std::env::args()
        .skip(1)
        .any(|a| a == "--version" || a == "-V")
    {
        println!("huella {version}");
        return;
    }
    println!("huella {version}");
    println!("Verificador de similitud académica, libre y local.");
    println!();
    println!("Todavía no hay comandos disponibles: el motor llega en las próximas versiones.");
}

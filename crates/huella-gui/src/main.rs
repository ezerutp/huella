//! Huella: aplicación de escritorio.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Dibujar una pantalla en modo inmediato es largo por naturaleza.
#![allow(clippy::too_many_lines)]

mod ajustes;
mod analizar;
mod app;
mod asistente;
mod componentes;
mod config;
mod corpus;
mod iconos;
mod reporte;
mod revisar;
mod tema;
mod trabajos;

fn main() -> eframe::Result {
    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Huella")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_drag_and_drop(true)
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icono.png"))
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "Huella",
        opciones,
        Box::new(|cc| {
            let mut app = app::App::new(cc);
            if let Some(ruta) = std::env::args_os().nth(1) {
                app.abrir_archivo(&cc.egui_ctx, ruta.into());
            }
            Ok(Box::new(app))
        }),
    )
}

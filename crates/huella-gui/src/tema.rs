//! Colores, tipografía y estilo, tomados del diseño de `FigCraft`.

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};

pub const FONDO: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xFA);
pub const LATERAL: Color32 = Color32::from_rgb(0x15, 0x1A, 0x2E);
pub const LATERAL_ACTIVO: Color32 = Color32::from_rgb(0x26, 0x2E, 0x4A);
pub const LATERAL_TARJETA: Color32 = Color32::from_rgb(0x1D, 0x24, 0x3B);
pub const LATERAL_TEXTO: Color32 = Color32::from_rgb(0xC3, 0xC8, 0xD8);
pub const LATERAL_TENUE: Color32 = Color32::from_rgb(0x7C, 0x84, 0x9C);
pub const TARJETA: Color32 = Color32::WHITE;
pub const BORDE: Color32 = Color32::from_rgb(0xE3, 0xE6, 0xEE);
pub const SUAVE: Color32 = Color32::from_rgb(0xF6, 0xF7, 0xFB);
pub const TEXTO: Color32 = Color32::from_rgb(0x1B, 0x20, 0x33);
pub const TENUE: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
pub const PRIMARIO: Color32 = Color32::from_rgb(0x4F, 0x46, 0xE5);
pub const PRIMARIO_OSCURO: Color32 = Color32::from_rgb(0x43, 0x38, 0xCA);
pub const PRIMARIO_CLARO: Color32 = Color32::from_rgb(0xEE, 0xED, 0xFD);
pub const LILA: Color32 = Color32::from_rgb(0xA5, 0xA0, 0xFF);
pub const EXITO: Color32 = Color32::from_rgb(0x15, 0x80, 0x3D);
pub const EXITO_VIVO: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
pub const EXITO_CLARO: Color32 = Color32::from_rgb(0xDC, 0xFC, 0xE7);
pub const AVISO: Color32 = Color32::from_rgb(0xB4, 0x53, 0x09);
pub const AVISO_CLARO: Color32 = Color32::from_rgb(0xFE, 0xF3, 0xC7);
pub const ERROR: Color32 = Color32::from_rgb(0xDC, 0x26, 0x26);
pub const ERROR_CLARO: Color32 = Color32::from_rgb(0xFE, 0xE2, 0xE2);
pub const DESACTIVADO: Color32 = Color32::from_rgb(0xD5, 0xD8, 0xE1);

/// Familia de la variante seminegrita de Inter.
pub fn seminegrita() -> FontFamily {
    FontFamily::Name("seminegrita".into())
}

pub fn fuente(tamano: f32) -> FontId {
    FontId::proportional(tamano)
}

pub fn fuerte(tamano: f32) -> FontId {
    FontId::new(tamano, seminegrita())
}

/// Texto normal de un tamaño y color.
pub fn texto(t: impl Into<String>, tamano: f32, color: Color32) -> RichText {
    RichText::new(t).font(fuente(tamano)).color(color)
}

/// Texto en seminegrita.
pub fn negrita(t: impl Into<String>, tamano: f32, color: Color32) -> RichText {
    RichText::new(t).font(fuerte(tamano)).color(color)
}

/// `#RRGGBB` a color (los colores de las fuentes vienen así de `huella-reporte`).
pub fn hex(codigo: &str) -> Color32 {
    let valor = u32::from_str_radix(codigo.trim_start_matches('#'), 16).unwrap_or(0x88_88_88);
    let [_, r, g, b] = valor.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

pub fn aplicar(ctx: &egui::Context) {
    let mut fuentes = FontDefinitions::default();
    fuentes.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fuentes/Inter-Regular.ttf"
        ))),
    );
    fuentes.font_data.insert(
        "inter-seminegrita".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fuentes/Inter-SemiBold.ttf"
        ))),
    );
    fuentes
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".into());
    let mut respaldo = fuentes
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    respaldo.insert(0, "inter-seminegrita".into());
    respaldo.retain(|f| f != "inter");
    fuentes.families.insert(seminegrita(), respaldo);
    ctx.set_fonts(fuentes);

    ctx.global_style_mut(|estilo| {
        estilo.text_styles = [
            (TextStyle::Small, fuente(12.0)),
            (TextStyle::Body, fuente(14.0)),
            (TextStyle::Button, fuente(14.0)),
            (TextStyle::Heading, fuerte(26.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        estilo.spacing.item_spacing = egui::vec2(8.0, 8.0);
        estilo.spacing.button_padding = egui::vec2(14.0, 8.0);
        estilo.spacing.interact_size.y = 34.0;
        estilo.spacing.scroll = egui::style::ScrollStyle::floating();
        let v = &mut estilo.visuals;
        *v = egui::Visuals::light();
        v.panel_fill = FONDO;
        v.window_fill = TARJETA;
        v.extreme_bg_color = TARJETA;
        v.override_text_color = Some(TEXTO);
        v.hyperlink_color = PRIMARIO;
        v.selection.bg_fill = PRIMARIO_CLARO;
        v.selection.stroke = egui::Stroke::new(1.0, PRIMARIO);
        v.window_corner_radius = 12.into();
        v.menu_corner_radius = 12.into();
        v.window_stroke = egui::Stroke::new(1.0, BORDE);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = 8.into();
        }
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDE);
        v.widgets.inactive.weak_bg_fill = TARJETA;
        v.widgets.inactive.bg_fill = TARJETA;
        v.widgets.hovered.weak_bg_fill = SUAVE;
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, LILA);
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDE);
    });
}

//! Botón, interruptor, campo, tarjeta, pastilla de estado y barra de progreso.

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Response, Sense, Stroke, Ui, Vec2,
    WidgetText,
};

use crate::iconos::Icono;
use crate::tema::{self, BORDE, PRIMARIO, TARJETA, TENUE, TEXTO};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estilo {
    Primario,
    Secundario,
}

/// Botón con el estilo del diseño, opcionalmente con ícono.
pub fn boton(ui: &mut Ui, texto: &str, estilo: Estilo, icono: Option<Icono>) -> Response {
    boton_activo(ui, texto, estilo, icono, true)
}

pub fn boton_activo(
    ui: &mut Ui,
    texto: &str,
    estilo: Estilo,
    icono: Option<Icono>,
    activo: bool,
) -> Response {
    let (fondo, borde, color) = match estilo {
        Estilo::Primario => (PRIMARIO, PRIMARIO, Color32::WHITE),
        Estilo::Secundario => (TARJETA, Color32::from_rgb(0xCF, 0xD3, 0xDE), TEXTO),
    };
    let galeria = WidgetText::from(tema::negrita(texto, 14.0, color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let ancho_icono = if icono.is_some() { 24.0 } else { 0.0 };
    let tamano = Vec2::new(galeria.size().x + 36.0 + ancho_icono, 38.0);
    let sentido = if activo {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, respuesta) = ui.allocate_exact_size(tamano, sentido);
    if ui.is_rect_visible(rect) {
        let hover = activo && respuesta.hovered();
        let fondo = match (estilo, hover, activo) {
            (_, _, false) => tema::DESACTIVADO,
            (Estilo::Primario, true, _) => tema::PRIMARIO_OSCURO,
            (Estilo::Secundario, true, _) => tema::SUAVE,
            _ => fondo,
        };
        let borde = if activo { borde } else { tema::DESACTIVADO };
        ui.painter().rect(
            rect,
            8,
            fondo,
            Stroke::new(1.0, borde),
            egui::StrokeKind::Inside,
        );
        let mut x = rect.left() + 18.0;
        if let Some(i) = icono {
            let r =
                egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 9.0), Vec2::splat(18.0));
            i.imagen(color, 18.0).paint_at(ui, r);
            x += ancho_icono;
        }
        ui.painter().galley(
            egui::pos2(x, rect.center().y - galeria.size().y / 2.0),
            galeria,
            color,
        );
    }
    if activo {
        respuesta.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        respuesta
    }
}

/// Enlace con ícono, en el color primario.
pub fn enlace(ui: &mut Ui, texto: &str, icono: Option<Icono>, color: Color32) -> Response {
    let respuesta = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(i) = icono {
                ui.add(i.imagen(color, 18.0));
            }
            ui.label(tema::negrita(texto, 14.0, color));
        })
        .response;
    let respuesta = ui.interact(respuesta.rect, respuesta.id.with("enlace"), Sense::click());
    respuesta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interruptor de encendido y apagado.
pub fn interruptor(ui: &mut Ui, valor: &mut bool, activo: bool) -> Response {
    let tamano = Vec2::new(36.0, 20.0);
    let sentido = if activo {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut respuesta) = ui.allocate_exact_size(tamano, sentido);
    if respuesta.clicked() {
        *valor = !*valor;
        respuesta.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(respuesta.id, *valor);
        let apagado = Color32::from_rgb(0xD5, 0xD8, 0xE1);
        let fondo = if activo {
            apagado.lerp_to_gamma(PRIMARIO, t)
        } else {
            Color32::from_rgb(0xE8, 0xEA, 0xF0)
        };
        ui.painter().rect_filled(rect, 10, fondo);
        let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
        ui.painter()
            .circle_filled(egui::pos2(x, rect.center().y), 7.5, Color32::WHITE);
    }
    if activo {
        respuesta.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        respuesta
    }
}

/// Marco blanco con borde y esquinas redondeadas.
pub fn tarjeta() -> Frame {
    Frame::new()
        .fill(TARJETA)
        .stroke(Stroke::new(1.0, BORDE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(24))
}

/// Pastilla de estado ("Al día", "Cosechando 42 %").
pub fn pastilla(ui: &mut Ui, texto: &str, color: Color32, fondo: Color32) -> Response {
    Frame::new()
        .fill(fondo)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(tema::negrita(texto, 12.0, color));
        })
        .response
}

/// Barra de progreso fina; `fraccion` entre 0 y 1.
pub fn barra(ui: &mut Ui, fraccion: f32, color: Color32, alto: f32) -> Response {
    let ancho = ui.available_width();
    let (rect, respuesta) = ui.allocate_exact_size(Vec2::new(ancho, alto), Sense::hover());
    let radio = (alto / 2.0).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let radio = radio as u8;
    ui.painter()
        .rect_filled(rect, radio, Color32::from_rgb(0xEB, 0xEC, 0xFB));
    let f = fraccion.clamp(0.0, 1.0);
    if f > 0.0 {
        let mut lleno = rect;
        lleno.set_width(rect.width() * f);
        ui.painter().rect_filled(lleno, radio, color);
    }
    respuesta
}

/// Título y subtítulo de una pantalla.
pub fn encabezado(ui: &mut Ui, titulo: &str, subtitulo: &str) {
    ui.label(tema::negrita(titulo, 26.0, TEXTO));
    ui.add_space(2.0);
    ui.label(tema::texto(subtitulo, 14.5, TENUE));
}

/// Título y descripción de una tarjeta.
pub fn titulo_tarjeta(ui: &mut Ui, titulo: &str, descripcion: &str) {
    ui.label(tema::negrita(titulo, 17.0, TEXTO));
    if !descripcion.is_empty() {
        ui.label(tema::texto(descripcion, 13.5, TENUE));
    }
}

/// Fila con título y descripción a la izquierda y un control a la derecha.
pub fn fila<R>(
    ui: &mut Ui,
    icono: Option<(Icono, Color32)>,
    titulo: &str,
    descripcion: &str,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        if let Some((i, color)) = icono {
            ui.add(i.imagen(color, 20.0));
            ui.add_space(4.0);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(tema::negrita(titulo, 14.5, TEXTO));
            ui.label(tema::texto(descripcion, 12.5, TENUE));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control)
            .inner
    })
    .inner
}

/// Formato de números con espacios de miles: 48213 → "48 213".
pub fn miles(n: u64) -> String {
    let d = n.to_string();
    let mut s = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            s.push('\u{202F}');
        }
        s.push(c);
    }
    s
}

/// Porcentaje con coma decimal: 31,0 → "31 %", 4,25 → "4,3 %".
pub fn porcentaje(p: f64) -> String {
    if p > 0.0 && p < 1.0 {
        "<1 %".to_owned()
    } else if (p - p.round()).abs() < 0.05 {
        format!("{p:.0} %")
    } else {
        format!("{p:.1} %").replace('.', ",")
    }
}

/// Bytes en GB o MB con coma decimal.
#[allow(clippy::cast_precision_loss)]
pub fn tamano(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 {
        format!("{gb:.1} GB").replace('.', ",")
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatos() {
        assert_eq!(miles(48_213), "48\u{202F}213");
        assert_eq!(miles(7), "7");
        assert_eq!(porcentaje(31.0), "31 %");
        assert_eq!(porcentaje(4.26), "4,3 %");
        assert_eq!(porcentaje(0.4), "<1 %");
        assert_eq!(tamano(3_100_000_000), "3,1 GB");
        assert_eq!(tamano(120_000_000), "120 MB");
    }
}

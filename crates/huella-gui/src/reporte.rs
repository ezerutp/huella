//! Pantalla Reporte.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Sense, Stroke, Ui, Vec2};
use huella_motor::{Exclusiones, FuenteId, TipoFuente};
use huella_reporte::Proyecto;
use huella_reporte::vista::{Pieza, Vista};
use huella_texto::Clase;

use crate::app::{App, Pantalla, ahora, hace};
use crate::componentes::{self, Estilo};
use crate::iconos::Icono;
use crate::revisar::{self, Accion, Editor};
use crate::tema::{self, BORDE, EXITO, EXITO_CLARO, PRIMARIO, SUAVE, TENUE, TEXTO};
use crate::trabajos::{self, MsgIa, Trabajo};

/// Amarillo de la escritura con IA: (fuerte, claro). No se usa para ninguna fuente.
const IA_FUERTE: Color32 = Color32::from_rgb(0xC9, 0x8A, 0x00);
const IA_CLARO: Color32 = Color32::from_rgb(0xFF, 0xF1, 0xA8);

/// Límite de similitud que suelen pedir las universidades peruanas.
const LIMITE: f64 = 25.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pestana {
    Documento,
    Secciones,
    Parafrasis,
}

pub struct Reporte {
    pub proyecto: Proyecto,
    estado: Estado,
}

/// Lo que se elige en la pantalla (separado del proyecto, que la vista toma prestado).
struct Estado {
    /// Tramo elegido (índice en `Resultado::tramos`).
    seleccion: Option<usize>,
    /// Solo resaltar esta fuente.
    filtro: Option<FuenteId>,
    pestana: Pestana,
    ver_todas: bool,
    exportar: bool,
    /// Índice sin exclusiones y con la configuración de Turnitin, recalculados al cambiar.
    sin_exclusiones: f64,
    como_turnitin: f64,
    /// Párrafo que se está reescribiendo.
    editor: Option<Editor>,
    /// Pedir la propuesta de la IA en cuanto se abre el editor.
    pedir_ia: bool,
    /// Pedidos para la app, que se atienden al terminar de dibujar.
    reanalizar: bool,
    exportar_revisado: bool,
    /// Mostrar solo la escritura con IA (en amarillo), sin las coincidencias.
    modo_ia: bool,
    /// Ventana de permiso antes de enviar los párrafos para la detección de IA.
    confirmar_ia: Option<huella_ia::deteccion::Envio>,
    lanzar_ia: bool,
    trabajo_ia: Option<Trabajo<MsgIa>>,
    /// Consultas hechas y total mientras corre la detección.
    avance_ia: Option<(usize, usize)>,
}

impl Reporte {
    pub fn new(proyecto: Proyecto) -> Self {
        let sin_exclusiones = proyecto
            .analisis
            .calcular(&Exclusiones::default())
            .porcentaje();
        let como_turnitin = proyecto
            .analisis
            .calcular(&Exclusiones::como_turnitin_por_defecto())
            .porcentaje();
        Self {
            proyecto,
            estado: Estado {
                seleccion: None,
                filtro: None,
                pestana: Pestana::Documento,
                ver_todas: false,
                exportar: false,
                sin_exclusiones,
                como_turnitin,
                editor: None,
                pedir_ia: false,
                reanalizar: false,
                exportar_revisado: false,
                modo_ia: false,
                confirmar_ia: None,
                lanzar_ia: false,
                trabajo_ia: None,
                avance_ia: None,
            },
        }
    }
}

fn color_fuente(numero: usize) -> (Color32, Color32) {
    let (fuerte, claro) = Vista::color(numero);
    (tema::hex(fuerte), tema::hex(claro))
}

fn nombre_tipo(t: TipoFuente) -> &'static str {
    match t {
        TipoFuente::Repositorio => "Tesis",
        TipoFuente::Publicacion => "Publicaciones",
        TipoFuente::Internet => "Internet",
        TipoFuente::Local => "Fuentes propias",
    }
}

fn color_tipo(t: TipoFuente) -> Color32 {
    match t {
        TipoFuente::Repositorio => Color32::from_rgb(0xE5, 0x48, 0x4D),
        TipoFuente::Publicacion => Color32::from_rgb(0x12, 0xA5, 0x94),
        TipoFuente::Internet => Color32::from_rgb(0xE2, 0x65, 0x0E),
        TipoFuente::Local => Color32::from_rgb(0x8E, 0x4E, 0xC6),
    }
}

/// Dominio o carpeta de donde viene una fuente, para mostrar debajo del título.
fn origen_corto(origen: &str) -> String {
    origen.split_once("://").map_or_else(
        || {
            std::path::Path::new(origen)
                .parent()
                .map_or_else(String::new, |p| p.display().to_string())
        },
        |(_, r)| r.split('/').next().unwrap_or(r).to_owned(),
    )
}

impl App {
    pub fn pantalla_reporte(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let Some(r) = &mut self.reporte else {
            componentes::encabezado(
                ui,
                "Reporte de similitud",
                "Todavía no hay un análisis. Analiza un documento o abre un archivo .huella.",
            );
            ui.add_space(20.0);
            let mut ir = false;
            ui.horizontal(|ui| {
                ir = componentes::boton(
                    ui,
                    "Analizar un documento",
                    Estilo::Primario,
                    Some(Icono::Buscar),
                )
                .clicked();
            });
            if ir {
                self.pantalla = Pantalla::Analizar;
            }
            return;
        };

        let mut avisos: Vec<(String, bool)> = Vec::new();
        let mut otro = false;
        let rect_exportar = ui
            .horizontal(|ui| {
                ui.vertical(|ui| {
                    componentes::encabezado(
                        ui,
                        "Reporte de similitud",
                        &format!(
                            "{} · analizado {} · {}",
                            r.proyecto.manifest.archivo,
                            hace(r.proyecto.manifest.creado),
                            componentes_fuentes(r.proyecto.fuentes.len())
                        ),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    otro =
                        componentes::boton(ui, "Analizar otro", Estilo::Primario, None).clicked();
                    ui.add_space(4.0);
                    let e = componentes::boton(
                        ui,
                        "Exportar",
                        Estilo::Secundario,
                        Some(Icono::Descargar),
                    );
                    if e.clicked() {
                        r.estado.exportar = !r.estado.exportar;
                    }
                    e.rect
                })
                .inner
            })
            .inner;
        if otro {
            self.pantalla = Pantalla::Analizar;
        }
        ui.add_space(18.0);

        let Reporte {
            proyecto, estado, ..
        } = r;
        let vista = Vista::new(proyecto);
        let mut nuevas = None;
        let alto = ui.available_height();
        ui.horizontal_top(|ui| {
            let ancho_derecha = 370.0;
            let ancho_izq = (ui.available_width() - ancho_derecha - 20.0).max(400.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ancho_izq, alto),
                Layout::top_down(Align::Min),
                |ui| documento(ui, estado, &vista, alto),
            );
            ui.add_space(20.0);
            ui.allocate_ui_with_layout(
                Vec2::new(ancho_derecha, alto),
                Layout::top_down(Align::Min),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("lado")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 0,
                                    right: 10,
                                    top: 0,
                                    bottom: 4,
                                })
                                .show(ui, |ui| {
                                    nuevas = indice(ui, estado, &vista, self.estimacion.as_ref());
                                    ui.add_space(16.0);
                                    fuentes(ui, estado, &vista);
                                });
                        });
                },
            );
        });

        drop(vista);
        if let Some(e) = nuevas {
            proyecto.exclusiones = e;
            estado.seleccion = None;
        }
        if estado.exportar {
            menu_exportar(&ctx, proyecto, estado, rect_exportar, &mut avisos);
        }

        // Detección de escritura con IA.
        let mut guardar = false;
        if let Some(envio) = &estado.confirmar_ia {
            let destino = format!("{} ({})", self.config.ia_modelo, self.config.ia_url);
            match permiso_ia(&ctx, envio, &destino) {
                Some(true) => estado.lanzar_ia = true,
                Some(false) => estado.confirmar_ia = None,
                None => {}
            }
        }
        if std::mem::take(&mut estado.lanzar_ia)
            && let Some(envio) = estado.confirmar_ia.take()
        {
            match self.config.cliente_ia() {
                Ok(c) => {
                    estado.avance_ia = Some((0, 1));
                    estado.trabajo_ia = Some(trabajos::detectar_ia(&ctx, c, envio));
                }
                Err(e) => avisos.push((
                    format!("Sin modelo de lenguaje: {e}. Configúralo en Ajustes."),
                    true,
                )),
            }
        }
        if let Some(t) = &estado.trabajo_ia {
            match t.recibir() {
                None => {
                    estado.trabajo_ia = None;
                    estado.avance_ia = None;
                }
                Some(msgs) => {
                    for m in msgs {
                        match m {
                            MsgIa::Avance(h, total) => estado.avance_ia = Some((h, total)),
                            MsgIa::Listo(r) => {
                                estado.trabajo_ia = None;
                                estado.avance_ia = None;
                                match r {
                                    Ok((d, error)) => {
                                        if let Some(e) = error {
                                            avisos.push((
                                                format!("Algunas consultas fallaron: {e}"),
                                                true,
                                            ));
                                        }
                                        proyecto.ia = Some(d);
                                        estado.modo_ia = true;
                                        estado.seleccion = None;
                                        estado.filtro = None;
                                        guardar = true;
                                    }
                                    Err(e) => avisos.push((
                                        format!("No se pudo analizar la escritura con IA: {e}"),
                                        true,
                                    )),
                                }
                            }
                        }
                    }
                }
            }
        }

        // Editor de párrafo.
        if let Some(ed) = &mut estado.editor {
            if std::mem::take(&mut estado.pedir_ia) {
                ed.pedir(&ctx, self.config.cliente_ia());
            }
            let destino = format!("a {} ({})", self.config.ia_modelo, self.config.ia_url);
            match ed.mostrar(&ctx, proyecto, &destino) {
                Accion::Nada => {}
                Accion::Cerrar => estado.editor = None,
                Accion::PedirIa => ed.pedir(&ctx, self.config.cliente_ia()),
                Accion::Aplicar(texto, autor) => {
                    let bloque = ed.bloque;
                    proyecto
                        .revision
                        .editar(&proyecto.documento, bloque, &texto, autor, ahora());
                    estado.editor = None;
                    estado.seleccion = None;
                    guardar = true;
                    let mensaje = if proyecto.revision.pendiente(&proyecto.documento, bloque) {
                        "Párrafo cambiado. Reanaliza para ver el nuevo índice, o exporta el \
                         documento revisado."
                    } else {
                        "Párrafo restaurado."
                    };
                    avisos.push((mensaje.to_owned(), false));
                }
            }
        }
        if std::mem::take(&mut estado.exportar_revisado)
            && let Some(r) = revisar::exportar(proyecto)
        {
            guardar = true;
            match r {
                Ok(m) => avisos.push((m, false)),
                Err(e) => avisos.push((format!("No se pudo exportar: {e}"), true)),
            }
        }
        let reanalizar = std::mem::take(&mut estado.reanalizar);

        for (a, error) in avisos {
            self.avisar(&ctx, a, error);
        }
        if guardar {
            self.guardar_reporte(&ctx);
        }
        if reanalizar {
            self.reanalizar(&ctx);
        }
    }
}

fn componentes_fuentes(n: usize) -> String {
    if n == 1 {
        "1 fuente".to_owned()
    } else {
        format!("{n} fuentes")
    }
}

// ---------------------------------------------------------------------------------------
// Documento

fn documento(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>, alto: f32) {
    componentes::tarjeta()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(alto - 2.0);
            Frame::new()
                .inner_margin(Margin {
                    left: 24,
                    right: 24,
                    top: 14,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let n_parafrasis = vista.proyecto.parafrasis.len();
                        let nombre_parafrasis = format!("Paráfrasis ({n_parafrasis})");
                        let mut pestanas = vec![
                            (Pestana::Documento, "Documento"),
                            (Pestana::Secciones, "Por secciones"),
                        ];
                        if n_parafrasis > 0 {
                            pestanas.push((Pestana::Parafrasis, nombre_parafrasis.as_str()));
                        }
                        for (p, nombre) in pestanas {
                            let activo = r.pestana == p;
                            let color = if activo { PRIMARIO } else { TENUE };
                            let resp = ui.add(
                                egui::Label::new(tema::negrita(nombre, 14.5, color))
                                    .sense(Sense::click()),
                            );
                            if activo {
                                let y = resp.rect.bottom() + 9.0;
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(resp.rect.left(), y),
                                        egui::pos2(resp.rect.right(), y),
                                    ],
                                    Stroke::new(2.0, PRIMARIO),
                                );
                            }
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                r.pestana = p;
                            }
                            ui.add_space(18.0);
                        }
                        if r.modo_ia {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if componentes::enlace(ui, "Ver coincidencias", None, PRIMARIO)
                                    .clicked()
                                {
                                    r.modo_ia = false;
                                }
                                ui.label(tema::texto("Solo escritura con IA", 13.0, IA_FUERTE));
                            });
                        } else if let Some(f) = r.filtro {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if componentes::enlace(ui, "Ver todas", None, PRIMARIO).clicked() {
                                    r.filtro = None;
                                }
                                ui.label(tema::texto(
                                    format!("Solo la fuente {}", vista.numero(f)),
                                    13.0,
                                    TENUE,
                                ));
                            });
                        }
                    });
                    ui.add_space(8.0);
                    banner_revision(ui, r, vista);
                });
            ui.separator();
            let alto_comparacion = if r.seleccion.is_some() { 250.0 } else { 0.0 };
            let alto_texto = (ui.available_height() - alto_comparacion).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("documento")
                .max_height(alto_texto)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin::symmetric(28, 16))
                        .show(ui, |ui| match r.pestana {
                            Pestana::Documento => texto_resaltado(ui, r, vista),
                            Pestana::Secciones => secciones(ui, vista),
                            Pestana::Parafrasis => parafrasis(ui, r, vista),
                        });
                });
            if let Some(t) = r.seleccion {
                comparacion(ui, r, vista, t);
            }
        });
}

/// Barra con los párrafos reescritos y las acciones para usarlos.
fn banner_revision(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>) {
    let revision = &vista.proyecto.revision;
    let n = revision.ediciones.len();
    if n == 0 {
        return;
    }
    let pendientes = revision.pendientes(&vista.proyecto.documento);
    Frame::new()
        .fill(EXITO_CLARO)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Primero los enlaces, a la derecha; el texto ocupa lo que queda y se parte en
            // líneas si no entra. El `horizontal` de fuera limita el alto a una fila: un
            // `with_layout` suelto en un padre vertical se queda con todo el alto que queda.
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let nombre = if vista.proyecto.documento.formato == huella_texto::Formato::Docx
                    {
                        "Exportar DOCX revisado"
                    } else {
                        "Exportar texto revisado"
                    };
                    if componentes::enlace(ui, nombre, Some(Icono::Descargar), EXITO).clicked() {
                        r.exportar_revisado = true;
                    }
                    if pendientes > 0 {
                        ui.add_space(12.0);
                        if componentes::enlace(ui, "Reanalizar", Some(Icono::Buscar), EXITO)
                            .clicked()
                        {
                            r.reanalizar = true;
                        }
                    }
                    ui.add_space(12.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Icono::Check.imagen(EXITO, 16.0));
                        let texto = match (n, pendientes) {
                            (1, 0) => "1 párrafo revisado, ya analizado.".to_owned(),
                            (_, 0) => format!("{n} párrafos revisados, ya analizados."),
                            (1, _) => "1 párrafo revisado, sin reanalizar.".to_owned(),
                            (_, p) if p == n => format!("{n} párrafos revisados, sin reanalizar."),
                            (_, p) => format!("{n} párrafos revisados, {p} sin reanalizar."),
                        };
                        ui.add(egui::Label::new(tema::texto(texto, 13.0, EXITO)).wrap());
                    });
                })
            });
        });
    ui.add_space(8.0);
}

/// Un párrafo con cambios que el análisis todavía no incluye: el texto nuevo, sin resaltar.
fn parrafo_revisado(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>, b: usize) {
    let revision = &vista.proyecto.revision;
    let texto = revision.texto(&vista.proyecto.documento, b);
    let ia = revision
        .edicion(b)
        .is_some_and(|e| e.autor == huella_reporte::revision::Autor::Ia);
    let resp = Frame::new()
        .fill(EXITO_CLARO.gamma_multiply(0.6))
        .stroke(Stroke::new(1.0, EXITO_CLARO))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                componentes::pastilla(
                    ui,
                    if ia { "Revisado con IA" } else { "Revisado" },
                    EXITO,
                    EXITO_CLARO,
                );
                ui.label(tema::texto(
                    "Sin reanalizar · clic para editar",
                    12.0,
                    TENUE,
                ));
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(texto)
                    .font(tema::fuente(15.0))
                    .color(TEXTO)
                    .line_height(Some(26.0)),
            );
        })
        .response;
    let resp = ui
        .interact(
            resp.rect,
            ui.scope_id().with(("revisado", b)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        r.editor = Some(Editor::nuevo(vista.proyecto, b));
    }
    ui.add_space(8.0);
}

/// Un párrafo en el modo de escritura con IA: amarillo si el modelo lo marcó, con su
/// probabilidad; al hacer clic se abre para reescribirlo.
fn parrafo_ia(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>, b: usize, excluido: bool) {
    let proyecto = vista.proyecto;
    let bloque = &proyecto.documento.bloques[b];
    let evaluado = proyecto.ia.as_ref().and_then(|d| d.parrafo(b));
    let marcado = evaluado.filter(|p| p.marcado());
    let normal = TextFormat {
        font_id: tema::fuente(15.0),
        color: if excluido || evaluado.is_none() {
            TENUE
        } else {
            TEXTO
        },
        line_height: Some(26.0),
        ..TextFormat::default()
    };
    let mut job = LayoutJob {
        wrap: egui::text::TextWrapping {
            max_width: ui.available_width(),
            ..Default::default()
        },
        ..LayoutJob::default()
    };
    if let Some(p) = marcado {
        job.append(
            &format!("\u{2009}IA {:.0} %\u{2009}", p.probabilidad * 100.0),
            0.0,
            TextFormat {
                font_id: tema::fuerte(10.5),
                color: Color32::WHITE,
                background: IA_FUERTE,
                valign: Align::Center,
                ..TextFormat::default()
            },
        );
        job.append(
            &bloque.texto,
            4.0,
            TextFormat {
                background: IA_CLARO,
                ..normal
            },
        );
    } else {
        job.append(&bloque.texto, 0.0, normal);
    }
    let galeria = ui.fonts_mut(|f| f.layout_job(job));
    let (rect, resp) = ui.allocate_exact_size(galeria.size(), Sense::click());
    ui.painter().galley(rect.min, galeria, TEXTO);
    if let Some(p) = marcado {
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n\nClic para reescribirlo. Es una estimación del modelo y puede equivocarse.",
                if p.motivo.is_empty() {
                    "El modelo no dio un motivo."
                } else {
                    p.motivo.as_str()
                }
            ));
        if resp.clicked() {
            r.editor = Some(Editor::nuevo(proyecto, b));
        }
    } else if let Some(p) = evaluado {
        resp.on_hover_text(format!(
            "Probabilidad de IA: {:.0} %. {}",
            p.probabilidad * 100.0,
            p.motivo
        ));
    }
}

/// Ventana de permiso para la detección de IA: `Some(true)` si se acepta, `Some(false)` si se
/// cancela.
fn permiso_ia(
    ctx: &egui::Context,
    envio: &huella_ia::deteccion::Envio,
    destino: &str,
) -> Option<bool> {
    let mut decision = None;
    let respuesta = egui::Modal::new(egui::Id::unique("permiso-ia"))
        .frame(
            Frame::new()
                .fill(tema::TARJETA)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(22)),
        )
        .show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(tema::negrita("Analizar escritura con IA", 19.0, TEXTO));
            ui.add_space(8.0);
            ui.label(tema::texto(
                format!(
                    "Se envían a {destino} los {} párrafos del cuerpo del documento \
                     ({} palabras), sin carátula, títulos, citas en bloque, bibliografía ni \
                     anexos. El modelo estima si cada uno parece escrito con IA.",
                    envio.parrafos.len(),
                    componentes::miles(envio.palabras() as u64),
                ),
                13.5,
                TEXTO,
            ));
            ui.add_space(8.0);
            ui.label(tema::texto(
                "Es una estimación, no una prueba: ningún detector es confiable y la redacción \
                 académica formal puede salir marcada aunque la hayas escrito tú. No suma al \
                 índice de similitud.",
                13.0,
                TENUE,
            ));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let hay = !envio.parrafos.is_empty();
                if componentes::boton_activo(
                    ui,
                    "Enviar y analizar",
                    Estilo::Primario,
                    Some(Icono::Ia),
                    hay,
                )
                .clicked()
                {
                    decision = Some(true);
                }
                if componentes::boton(ui, "Cancelar", Estilo::Secundario, None).clicked() {
                    decision = Some(false);
                }
                if !hay {
                    ui.label(tema::texto("No hay párrafos para evaluar.", 13.0, TENUE));
                }
            });
        });
    if decision.is_none() && respuesta.should_close() {
        decision = Some(false);
    }
    decision
}

/// Fila de la escritura con IA en el resumen: analizar, avance o el porcentaje, que al
/// hacer clic muestra solo esa marca.
fn fila_ia(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>) {
    let proyecto = vista.proyecto;
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
    if let Some((h, total)) = r.avance_ia {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(tema::texto(
                format!("Analizando escritura con IA: {h} de {total}"),
                13.0,
                TENUE,
            ));
        });
        return;
    }
    let Some(d) = &proyecto.ia else {
        ui.horizontal(|ui| {
            let (c, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().rect_filled(c, 3, IA_FUERTE);
            ui.label(tema::texto("Escritura con IA", 13.5, TEXTO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if componentes::enlace(ui, "Analizar", Some(Icono::Ia), PRIMARIO).clicked() {
                    r.confirmar_ia = Some(huella_ia::deteccion::preparar(
                        proyecto,
                        &huella_ia::deteccion::Opciones::default(),
                    ));
                }
            });
        });
        return;
    };
    let porcentaje = d.porcentaje(&proyecto.documento);
    let resp = Frame::new()
        .fill(if r.modo_ia {
            IA_CLARO
        } else {
            Color32::TRANSPARENT
        })
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (c, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(c, 3, IA_FUERTE);
                ui.label(tema::texto("Escritura con IA", 13.5, TEXTO));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(tema::negrita(
                        componentes::porcentaje(porcentaje),
                        13.5,
                        TEXTO,
                    ));
                });
            });
        })
        .response;
    let resp = ui
        .interact(resp.rect, ui.scope_id().with("fila-ia"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{} de {} párrafos parecen escritos con IA, según {}. Clic para verlos en \
             amarillo. Es una estimación y no suma al índice.",
            d.marcados(),
            d.parrafos.len(),
            d.modelo
        ));
    if resp.clicked() {
        r.modo_ia = !r.modo_ia;
        r.seleccion = None;
        r.filtro = None;
        r.pestana = Pestana::Documento;
    }
    ui.horizontal(|ui| {
        ui.add_space(16.0);
        if componentes::enlace(ui, "Volver a analizar", None, TENUE).clicked() {
            r.confirmar_ia = Some(huella_ia::deteccion::preparar(
                proyecto,
                &huella_ia::deteccion::Opciones::default(),
            ));
        }
    });
}

fn texto_resaltado(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>) {
    let ancho = ui.available_width();
    let mut pagina = 0;
    for (b, bloque) in vista.proyecto.documento.bloques.iter().enumerate() {
        if bloque.texto.trim().is_empty() {
            continue;
        }
        let excluido = vista.bloque_excluido(bloque.region)
            || (vista.proyecto.exclusiones.citas && bloque.clase == Clase::CitaEnBloque);
        if bloque.pagina != pagina {
            pagina = bloque.pagina;
            ui.add_space(4.0);
            ui.label(tema::texto(format!("p. {pagina}"), 11.5, TENUE));
        }
        if let Clase::Titulo { .. } = bloque.clase {
            ui.add_space(6.0);
            ui.label(tema::negrita(bloque.texto.to_uppercase(), 12.0, TENUE));
            ui.add_space(2.0);
            continue;
        }
        if vista
            .proyecto
            .revision
            .pendiente(&vista.proyecto.documento, b)
        {
            parrafo_revisado(ui, r, vista, b);
            continue;
        }
        if r.modo_ia {
            parrafo_ia(ui, r, vista, b, excluido);
            ui.add_space(8.0);
            continue;
        }
        let color_texto = if excluido { TENUE } else { TEXTO };
        let normal = TextFormat {
            font_id: tema::fuente(15.0),
            color: color_texto,
            line_height: Some(26.0),
            ..TextFormat::default()
        };
        let mut job = LayoutJob {
            wrap: egui::text::TextWrapping {
                max_width: ancho,
                ..Default::default()
            },
            ..LayoutJob::default()
        };
        // Tramo de cada rango de caracteres del texto armado, para saber qué se cliqueó.
        let mut marcas: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
        let mut caracteres = 0;
        for pieza in vista.piezas(b) {
            match pieza {
                Pieza::Texto(t) => {
                    job.append(t, 0.0, normal.clone());
                    caracteres += t.chars().count();
                }
                Pieza::Marca {
                    texto,
                    numero,
                    tramo,
                } => {
                    let id_fuente = vista.resultado.tramos[tramo].fuente;
                    let apagada = r.filtro.is_some_and(|f| f != id_fuente);
                    if apagada || excluido {
                        job.append(texto, 0.0, normal.clone());
                        caracteres += texto.chars().count();
                        continue;
                    }
                    let (fuerte, claro) = color_fuente(numero);
                    let elegida = r.seleccion == Some(tramo);
                    let etiqueta = format!("\u{2009}{numero}\u{2009}");
                    job.append(
                        &etiqueta,
                        0.0,
                        TextFormat {
                            font_id: tema::fuerte(10.5),
                            color: Color32::WHITE,
                            background: fuerte,
                            valign: Align::Center,
                            ..TextFormat::default()
                        },
                    );
                    let inicio = caracteres;
                    caracteres += etiqueta.chars().count();
                    job.append(
                        texto,
                        2.0,
                        TextFormat {
                            background: if elegida {
                                fuerte.gamma_multiply(0.35)
                            } else {
                                claro
                            },
                            underline: if elegida {
                                Stroke::new(1.5, fuerte)
                            } else {
                                Stroke::NONE
                            },
                            ..normal.clone()
                        },
                    );
                    caracteres += texto.chars().count();
                    marcas.push((inicio..caracteres, tramo));
                }
            }
        }
        let galeria = ui.fonts_mut(|f| f.layout_job(job));
        let (rect, resp) = ui.allocate_exact_size(galeria.size(), Sense::click());
        ui.painter().galley(rect.min, galeria.clone(), color_texto);
        if !marcas.is_empty() && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let i = galeria.cursor_from_pos(pos - rect.min).index;
            r.seleccion = marcas
                .iter()
                .find(|(rango, _)| rango.contains(&i.0))
                .map(|(_, t)| *t);
        }
        ui.add_space(8.0);
    }
}

/// Posibles paráfrasis: cada pasaje al lado del de la fuente, con el motivo del modelo.
fn parafrasis(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>) {
    let proyecto = vista.proyecto;
    ui.label(tema::texto(
        "Pasajes que, según el modelo de lenguaje, dicen lo mismo que una fuente con otras \
         palabras. Es un indicador aparte: no suma al índice. Revisa cada caso, porque el \
         modelo puede equivocarse; si citas la idea con su autor, no es plagio.",
        13.0,
        TENUE,
    ));
    ui.add_space(14.0);
    for p in &proyecto.parafrasis {
        let Some(bloque) = proyecto.documento.bloques.get(p.bloque as usize) else {
            continue;
        };
        let mio = bloque.texto.get(p.rango.clone()).unwrap_or_default();
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                componentes::pastilla(
                    ui,
                    &format!("{:.0} %", p.confianza * 100.0),
                    PRIMARIO,
                    tema::PRIMARIO_CLARO,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if componentes::enlace(ui, "Reescribir", Some(Icono::Ia), PRIMARIO).clicked() {
                        r.editor = Some(Editor::nuevo(proyecto, p.bloque as usize));
                    }
                    ui.add_space(8.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(tema::negrita(
                                format!("p. {} · {}", bloque.pagina, p.fuente.titulo),
                                13.5,
                                TEXTO,
                            ))
                            .truncate(),
                        );
                    });
                });
            });
            if !p.motivo.is_empty() {
                ui.add_space(4.0);
                ui.label(tema::texto(&p.motivo, 13.0, TENUE));
            }
            ui.add_space(8.0);
            ui.columns(2, |c| {
                lado_completo(&mut c[0], "TU DOCUMENTO", |ui| {
                    ui.label(tema::texto(mio, 13.5, TEXTO));
                });
                lado_completo(&mut c[1], "FUENTE", |ui| {
                    ui.label(tema::texto(&p.texto_fuente, 13.5, TEXTO));
                    ui.add_space(4.0);
                    ui.label(tema::texto(&p.fuente.origen, 12.0, TENUE));
                });
            });
        });
        ui.add_space(12.0);
    }
}

fn secciones(ui: &mut Ui, vista: &Vista<'_>) {
    egui::Grid::new("secciones")
        .num_columns(3)
        .spacing(Vec2::new(18.0, 12.0))
        .show(ui, |ui| {
            ui.label(tema::negrita("SECCIÓN", 11.5, TENUE));
            ui.label(tema::negrita("PÁGINA", 11.5, TENUE));
            ui.label(tema::negrita("SIMILITUD", 11.5, TENUE));
            ui.end_row();
            for s in vista.secciones() {
                ui.add(egui::Label::new(tema::texto(&s.titulo, 14.0, TEXTO)).truncate());
                ui.label(tema::texto(s.pagina.to_string(), 13.5, TENUE));
                ui.horizontal(|ui| {
                    ui.set_width(200.0);
                    ui.label(tema::negrita(
                        componentes::porcentaje(s.porcentaje()),
                        13.5,
                        TEXTO,
                    ));
                    #[allow(clippy::cast_possible_truncation)]
                    let f = (s.porcentaje() / 100.0) as f32;
                    componentes::barra(ui, f, PRIMARIO, 6.0);
                });
                ui.end_row();
            }
        });
}

fn comparacion(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>, t: usize) {
    let Some(tramo) = vista.resultado.tramos.get(t) else {
        r.seleccion = None;
        return;
    };
    let numero = vista.numero(tramo.fuente);
    let (fuerte, claro) = color_fuente(numero);
    let titulo = vista.titulo_fuente(tramo.fuente).to_owned();
    let mio = vista.texto_de_tramo(t);
    let bloque = vista
        .proyecto
        .analisis
        .palabras
        .get(tramo.documento.start)
        .map(|p| p.bloque as usize);
    let fragmento = vista
        .proyecto
        .fragmento(tramo.fuente, &tramo.en_fuente)
        .cloned();
    ui.separator();
    Frame::new()
        .fill(SUAVE)
        .inner_margin(Margin::symmetric(22, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                componentes::pastilla(ui, &numero.to_string(), Color32::WHITE, fuerte);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if componentes::enlace(ui, "Cerrar", None, TENUE).clicked() {
                        r.seleccion = None;
                    }
                    if let Some(b) = bloque {
                        ui.add_space(12.0);
                        if componentes::enlace(ui, "Parafrasear con IA", Some(Icono::Ia), PRIMARIO)
                            .clicked()
                        {
                            r.editor = Some(Editor::nuevo(vista.proyecto, b));
                            r.pedir_ia = true;
                        }
                        ui.add_space(12.0);
                        if componentes::enlace(ui, "Editar párrafo", None, PRIMARIO).clicked() {
                            r.editor = Some(Editor::nuevo(vista.proyecto, b));
                        }
                    }
                    ui.add_space(12.0);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(tema::negrita(
                                format!("{} palabras · {titulo}", tramo.documento.len()),
                                14.0,
                                TEXTO,
                            ))
                            .truncate(),
                        );
                    });
                });
            });
            ui.add_space(6.0);
            ui.columns(2, |c| {
                lado(&mut c[0], "TU DOCUMENTO", |ui| {
                    ui.label(tema::texto(&mio, 13.5, TEXTO));
                });
                lado(&mut c[1], "FUENTE", |ui| {
                    let Some(f) = &fragmento else {
                        ui.label(tema::texto("Sin texto de la fuente.", 13.5, TENUE));
                        return;
                    };
                    let normal = TextFormat {
                        font_id: tema::fuente(13.5),
                        color: TENUE,
                        ..TextFormat::default()
                    };
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    job.append(&format!("…{} ", cola(&f.antes, 160)), 0.0, normal.clone());
                    job.append(
                        &f.texto,
                        0.0,
                        TextFormat {
                            color: TEXTO,
                            background: claro,
                            ..normal.clone()
                        },
                    );
                    job.append(&format!(" {}…", cabeza(&f.despues, 240)), 0.0, normal);
                    ui.label(job);
                });
            });
        });
}

/// Las últimas `n` letras de un texto, cortando en un espacio.
fn cola(texto: &str, n: usize) -> &str {
    let total = texto.chars().count();
    if total <= n {
        return texto;
    }
    let inicio = texto.char_indices().nth(total - n).map_or(0, |(i, _)| i);
    let resto = &texto[inicio..];
    resto.split_once(' ').map_or(resto, |(_, r)| r)
}

/// Las primeras `n` letras de un texto, cortando en un espacio.
fn cabeza(texto: &str, n: usize) -> &str {
    let Some((fin, _)) = texto.char_indices().nth(n) else {
        return texto;
    };
    let parte = &texto[..fin];
    parte.rsplit_once(' ').map_or(parte, |(p, _)| p)
}

/// Como [`lado`], pero con todo el texto a la vista (sin desplazamiento).
fn lado_completo(ui: &mut Ui, titulo: &str, contenido: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(tema::TARJETA)
        .stroke(Stroke::new(1.0, BORDE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(tema::negrita(titulo, 11.0, TENUE));
            ui.with_layout(Layout::top_down(Align::Min), contenido);
        });
}

fn lado(ui: &mut Ui, titulo: &str, contenido: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(tema::TARJETA)
        .stroke(Stroke::new(1.0, BORDE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(tema::negrita(titulo, 11.0, TENUE));
            egui::ScrollArea::vertical()
                .id_salt(titulo)
                .max_height(130.0)
                .show(ui, |ui| {
                    // Sin justificar: las columnas estiran el texto y separan las letras.
                    ui.with_layout(Layout::top_down(Align::Min), contenido);
                });
        });
}

// ---------------------------------------------------------------------------------------
// Índice y fuentes

fn indice(
    ui: &mut Ui,
    r: &mut Estado,
    vista: &Vista<'_>,
    estimacion: Option<&huella_reporte::calibracion::Estimacion>,
) -> Option<Exclusiones> {
    let mut e = vista.proyecto.exclusiones.clone();
    let indice = vista.resultado.porcentaje();
    let mut cambio = false;
    componentes::tarjeta().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(tema::negrita(componentes::porcentaje(indice), 40.0, TEXTO));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(tema::negrita("Índice de similitud", 15.0, TEXTO));
                if let Some(e) = estimacion {
                    let estimado = componentes::porcentaje(e.turnitin(r.como_turnitin).round());
                    let informes = if e.informes == 1 {
                        "1 informe real".to_owned()
                    } else {
                        format!("{} informes reales", e.informes)
                    };
                    ui.label(tema::texto(
                        format!("Turnitin estimado: ~{estimado}"),
                        13.0,
                        TENUE,
                    ))
                    .on_hover_text(format!(
                        "Con la configuración de Turnitin (citas incluidas, bibliografía \
                         excluida) Huella da {}. La estimación se midió con {informes}.",
                        componentes::porcentaje(r.como_turnitin),
                    ));
                }
            });
        });
        ui.add_space(4.0);
        if indice > LIMITE {
            componentes::pastilla(
                ui,
                "Sobre el límite de 25 %",
                tema::AVISO,
                tema::AVISO_CLARO,
            );
        } else {
            componentes::pastilla(
                ui,
                "Dentro del límite de 25 %",
                tema::EXITO,
                tema::EXITO_CLARO,
            );
        }
        ui.add_space(12.0);
        let tipos = vista.por_tipo();
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, 4, Color32::from_rgb(0xEE, 0xEF, 0xF4));
        let mut x = rect.left();
        for (t, p) in &tipos {
            #[allow(clippy::cast_possible_truncation)]
            let w = rect.width() * (*p / 100.0) as f32;
            let seg =
                egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(w, rect.height()));
            ui.painter().rect_filled(seg, 0, color_tipo(*t));
            x += w;
        }
        ui.add_space(6.0);
        for (t, p) in &tipos {
            ui.horizontal(|ui| {
                let (c, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(c, 3, color_tipo(*t));
                ui.label(tema::texto(nombre_tipo(*t), 13.5, TEXTO));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(tema::negrita(componentes::porcentaje(*p), 13.5, TEXTO));
                });
            });
        }
        fila_ia(ui, r, vista);
        ui.add_space(12.0);
        Frame::new()
            .fill(SUAVE)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(tema::negrita("Simulador de exclusiones", 13.5, TEXTO));
                ui.label(tema::texto(
                    "Cambia qué cuenta sin volver a analizar.",
                    12.0,
                    TENUE,
                ));
                ui.add_space(4.0);
                for (nombre, valor) in [
                    ("Citas", &mut e.citas),
                    ("Bibliografía", &mut e.bibliografia),
                    ("Carátula", &mut e.caratula),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(tema::texto(nombre, 13.0, TEXTO));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            cambio |= componentes::interruptor(ui, valor, true).changed();
                        });
                    });
                }
                ui.horizontal(|ui| {
                    ui.label(tema::texto("Mínimo de palabras", 13.0, TEXTO));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cambio |= ui
                            .add(egui::DragValue::new(&mut e.min_palabras).range(0..=50))
                            .changed();
                    });
                });
                ui.add_space(2.0);
                ui.label(tema::texto(
                    format!(
                        "Sin exclusiones el índice sería {}",
                        componentes::porcentaje(r.sin_exclusiones)
                    ),
                    12.5,
                    TENUE,
                ));
            });
    });
    cambio.then_some(e)
}

fn fuentes(ui: &mut Ui, r: &mut Estado, vista: &Vista<'_>) {
    componentes::tarjeta().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let total = vista.resultado.fuentes.len();
        ui.horizontal(|ui| {
            ui.label(tema::negrita("Fuentes", 16.0, TEXTO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(tema::texto(total.to_string(), 13.5, TENUE));
            });
        });
        ui.add_space(6.0);
        let mostrar = if r.ver_todas { total } else { total.min(8) };
        for (i, f) in vista.resultado.fuentes.iter().take(mostrar).enumerate() {
            let numero = i + 1;
            let (fuerte, claro) = color_fuente(numero);
            let meta = vista.proyecto.fuente(f.fuente).map(|x| &x.meta);
            let elegida = r.filtro == Some(f.fuente);
            let resp = Frame::new()
                .fill(if elegida { claro } else { tema::TARJETA })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (c, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                        ui.painter().rect_filled(c, 5, fuerte);
                        ui.painter().text(
                            c.center(),
                            egui::Align2::CENTER_CENTER,
                            numero.to_string(),
                            tema::fuerte(11.0),
                            Color32::WHITE,
                        );
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 56.0);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let titulo = meta.map_or("Fuente sin datos", |m| m.titulo.as_str());
                            ui.add(egui::Label::new(tema::negrita(titulo, 13.5, TEXTO)).truncate());
                            let sub = meta.map_or_else(String::new, |m| {
                                format!("{} · {}", nombre_tipo(m.tipo), origen_corto(&m.origen))
                            });
                            ui.add(egui::Label::new(tema::texto(sub, 12.0, TENUE)).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(tema::negrita(
                                componentes::porcentaje(f.porcentaje),
                                14.0,
                                fuerte,
                            ));
                        });
                    });
                })
                .response;
            let resp = ui
                .interact(
                    resp.rect,
                    ui.scope_id().with(("fuente", numero)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(meta.map_or_else(String::new, |m| m.origen.clone()));
            if resp.clicked() {
                r.filtro = if elegida { None } else { Some(f.fuente) };
                r.seleccion = None;
            }
        }
        if total > 8 {
            ui.add_space(4.0);
            let texto = if r.ver_todas {
                "Ver menos".to_owned()
            } else {
                format!("Ver las {total} fuentes")
            };
            if componentes::enlace(ui, &texto, Some(Icono::Flecha), PRIMARIO).clicked() {
                r.ver_todas = !r.ver_todas;
            }
        }
    });
}

// ---------------------------------------------------------------------------------------
// Exportar

fn menu_exportar(
    ctx: &egui::Context,
    proyecto: &Proyecto,
    r: &mut Estado,
    boton: egui::Rect,
    avisos: &mut Vec<(String, bool)>,
) {
    let base = std::path::Path::new(&proyecto.manifest.archivo)
        .file_stem()
        .map_or_else(
            || "reporte".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
    let mut elegido = None;
    let area = egui::Area::new(egui::Id::unique("exportar"))
        .fixed_pos(egui::pos2(boton.right() - 340.0, boton.bottom() + 8.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            Frame::new()
                .fill(tema::TARJETA)
                .stroke(Stroke::new(1.0, BORDE))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(8))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(30),
                })
                .show(ui, |ui| {
                    ui.set_width(340.0);
                    for (formato, icono, color, titulo, desc) in [
                        ("html", Icono::Html, Color32::from_rgb(0x25, 0x63, 0xEB), "Reporte HTML", "Interactivo, se abre en cualquier navegador"),
                        ("pdf", Icono::Pdf, tema::ERROR, "PDF", "Para imprimir o adjuntar a un correo"),
                        ("huella", Icono::Proyecto, PRIMARIO, "Proyecto Huella (.huella)", "Reabre el análisis sin volver a procesarlo"),
                    ] {
                        let resp = Frame::new()
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.add(icono.imagen(color, 22.0));
                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(tema::negrita(titulo, 14.0, TEXTO));
                                        ui.label(tema::texto(desc, 12.5, TENUE));
                                    });
                                });
                            })
                            .response;
                        let resp = ui
                            .interact(resp.rect, ui.scope_id().with(formato), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.hovered() {
                            ui.painter().rect_filled(resp.rect, 8, tema::PRIMARIO_CLARO.gamma_multiply(0.5));
                        }
                        if resp.clicked() {
                            elegido = Some(formato);
                        }
                    }
                    ui.separator();
                    ui.label(tema::texto(
                        "El .huella guarda tu texto, las coincidencias, los fragmentos de las fuentes y la configuración. No incluye el corpus.",
                        12.0,
                        TENUE,
                    ));
                });
        });
    let fuera = ctx.input(|i| i.pointer.any_click())
        && !area
            .response
            .rect
            .contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or_default()))
        && !boton.contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or_default()));
    if fuera {
        r.exportar = false;
    }
    let Some(formato) = elegido else { return };
    r.exportar = false;
    let Some(ruta) = rfd::FileDialog::new()
        .set_file_name(format!("{base}.{formato}"))
        .add_filter(formato.to_uppercase(), &[formato])
        .save_file()
    else {
        return;
    };
    let resultado = match formato {
        "html" => std::fs::write(&ruta, huella_reporte::html::generar(proyecto))
            .map_err(|e| e.to_string()),
        "pdf" => {
            std::fs::write(&ruta, huella_reporte::pdf::generar(proyecto)).map_err(|e| e.to_string())
        }
        _ => huella_reporte::guardar(proyecto, &ruta).map_err(|e| e.to_string()),
    };
    match resultado {
        Ok(()) => avisos.push((format!("Guardado en {}", ruta.display()), false)),
        Err(e) => avisos.push((format!("No se pudo guardar: {e}"), true)),
    }
}

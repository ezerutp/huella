//! Reescribir un párrafo desde el reporte, a mano o con una propuesta de la IA, y exportar
//! el documento con los cambios.

use std::fmt::Write as _;

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke, Ui};
use huella_ia::reescritura::{self, Fuente, Pedido, Propuesta};
use huella_reporte::Proyecto;
use huella_reporte::revision::Autor;
use huella_texto::Formato;

use crate::componentes::{self, Estilo};
use crate::iconos::Icono;
use crate::tema::{self, AVISO, AVISO_CLARO, BORDE, PRIMARIO, TENUE, TEXTO};
use crate::trabajos::{self, Trabajo};

/// El párrafo que se está reescribiendo.
pub struct Editor {
    pub bloque: usize,
    /// Texto vigente del párrafo al abrir el editor.
    original: String,
    /// Texto que se está escribiendo.
    texto: String,
    autor: Autor,
    pedido: Option<Pedido>,
    trabajo: Option<Trabajo<Result<Propuesta, String>>>,
    /// Lo que dijo el modelo de su última propuesta.
    nota: String,
    error: Option<String>,
    /// Hay una edición guardada que se puede deshacer.
    editado: bool,
}

/// Lo que pidió el usuario en el editor.
pub enum Accion {
    Nada,
    Cerrar,
    /// Pedir una propuesta al modelo (lo lanza la app, que tiene la clave).
    PedirIa,
    /// Guardar el texto en el documento.
    Aplicar(String, Autor),
}

impl Editor {
    pub fn nuevo(proyecto: &Proyecto, bloque: usize) -> Self {
        let original = proyecto
            .revision
            .texto(&proyecto.documento, bloque)
            .to_owned();
        let edicion = proyecto.revision.edicion(bloque);
        Self {
            bloque,
            texto: original.clone(),
            original,
            autor: edicion.map_or(Autor::Manual, |e| e.autor),
            pedido: reescritura::preparar(proyecto, bloque),
            trabajo: None,
            nota: String::new(),
            error: None,
            editado: edicion.is_some(),
        }
    }

    /// Lanza la consulta al modelo con el párrafo vigente.
    pub fn pedir(&mut self, ctx: &egui::Context, cliente: Result<huella_ia::Cliente, String>) {
        let Some(mut pedido) = self.pedido.clone() else {
            return;
        };
        // Si ya se retocó el texto, se parafrasea lo que hay escrito.
        if !self.texto.trim().is_empty() {
            self.texto.trim().clone_into(&mut pedido.parrafo);
        }
        match cliente {
            Ok(c) => {
                self.error = None;
                self.trabajo = Some(trabajos::parafrasear(ctx, c, pedido));
            }
            Err(e) => {
                self.error = Some(format!("{e}. Configúralo en Ajustes → Modelo de lenguaje."));
            }
        }
    }

    fn atender(&mut self) {
        let Some(t) = &self.trabajo else { return };
        match t.recibir() {
            None => self.trabajo = None,
            Some(msgs) => {
                for m in msgs {
                    self.trabajo = None;
                    match m {
                        Ok(p) => {
                            self.texto = p.texto;
                            self.nota = p.nota;
                            self.autor = Autor::Ia;
                        }
                        Err(e) => self.error = Some(format!("El modelo no respondió: {e}")),
                    }
                }
            }
        }
    }

    /// Dibuja el editor como ventana modal.
    pub fn mostrar(&mut self, ctx: &egui::Context, proyecto: &Proyecto, destino: &str) -> Accion {
        self.atender();
        let mut accion = Accion::Nada;
        let pagina = proyecto
            .documento
            .bloques
            .get(self.bloque)
            .map_or(0, |b| b.pagina);
        let ancho = (ctx.content_rect().width() - 120.0).clamp(480.0, 860.0);
        let alto = (ctx.content_rect().height() - 140.0).max(360.0);
        let respuesta = egui::Modal::new(egui::Id::unique("editor-parrafo"))
            .frame(
                Frame::new()
                    .fill(tema::TARJETA)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(ancho);
                ui.set_max_height(alto);
                ui.horizontal(|ui| {
                    ui.label(tema::negrita("Reescribir párrafo", 19.0, TEXTO));
                    ui.label(tema::texto(format!("p. {pagina}"), 13.0, TENUE));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if componentes::enlace(ui, "Cerrar", None, TENUE).clicked() {
                            accion = Accion::Cerrar;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(tema::texto(
                    "Escríbelo con tus palabras o pide una propuesta a la IA y corrígela. \
                     Conserva las citas: si la idea es de un autor, va con su referencia aunque \
                     la digas de otra forma.",
                    13.0,
                    TENUE,
                ));
                ui.add_space(12.0);
                egui::ScrollArea::vertical()
                    .id_salt("editor-cuerpo")
                    .max_height(alto - 150.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.cuerpo(ui, &mut accion, destino));
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let cambio =
                        self.texto.trim() != self.original.trim() && !self.texto.trim().is_empty();
                    if componentes::boton_activo(
                        ui,
                        "Aplicar al documento",
                        Estilo::Primario,
                        Some(Icono::Check),
                        cambio && self.trabajo.is_none(),
                    )
                    .clicked()
                    {
                        accion = Accion::Aplicar(self.texto.trim().to_owned(), self.autor);
                    }
                    if componentes::boton(ui, "Cancelar", Estilo::Secundario, None).clicked() {
                        accion = Accion::Cerrar;
                    }
                    if self.editado {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let original = proyecto
                                .revision
                                .edicion(self.bloque)
                                .map(|e| e.original.clone());
                            if let Some(o) = original
                                && componentes::enlace(ui, "Volver al texto original", None, TENUE)
                                    .clicked()
                            {
                                accion = Accion::Aplicar(o, Autor::Manual);
                            }
                        });
                    }
                });
            });
        if respuesta.should_close() && matches!(accion, Accion::Nada) && self.trabajo.is_none() {
            accion = Accion::Cerrar;
        }
        accion
    }

    fn cuerpo(&mut self, ui: &mut Ui, accion: &mut Accion, destino: &str) {
        ui.label(tema::negrita("TEXTO ACTUAL", 11.0, TENUE));
        ui.add_space(2.0);
        caja(ui, |ui| {
            ui.label(tema::texto(&self.original, 13.5, TENUE));
        });
        let fuentes: &[Fuente] = self.pedido.as_ref().map_or(&[], |p| p.fuentes.as_slice());
        if !fuentes.is_empty() {
            ui.add_space(6.0);
            egui::CollapsingHeader::new(tema::texto(
                format!(
                    "Coincide con {} {}",
                    fuentes.len(),
                    if fuentes.len() == 1 {
                        "fuente"
                    } else {
                        "fuentes"
                    }
                ),
                12.5,
                PRIMARIO,
            ))
            .id_salt("editor-fuentes")
            .show(ui, |ui| {
                for f in fuentes {
                    ui.label(tema::negrita(&f.titulo, 12.5, TEXTO));
                    ui.label(tema::texto(&f.texto, 12.5, TENUE));
                    ui.add_space(4.0);
                }
            });
        }
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label(tema::negrita("TEXTO NUEVO", 11.0, TENUE));
            if self.autor == Autor::Ia {
                componentes::pastilla(ui, "Propuesta de la IA", PRIMARIO, tema::PRIMARIO_CLARO);
            }
        });
        ui.add_space(2.0);
        let ocupado = self.trabajo.is_some();
        let edit = egui::TextEdit::multiline(&mut self.texto)
            .font(tema::fuente(14.5))
            .desired_rows(8)
            .desired_width(f32::INFINITY)
            .interactive(!ocupado)
            .margin(Margin::same(10));
        ui.add(edit);
        ui.add_space(6.0);
        if self.pedido.is_some() {
            ui.horizontal(|ui| {
                if ocupado {
                    ui.spinner();
                    ui.label(tema::texto(
                        "Pidiendo una propuesta al modelo…",
                        13.0,
                        TENUE,
                    ));
                } else {
                    let texto = if self.autor == Autor::Ia {
                        "Pedir otra propuesta"
                    } else {
                        "Parafrasear con IA"
                    };
                    if componentes::boton(ui, texto, Estilo::Secundario, Some(Icono::Ia)).clicked()
                    {
                        *accion = Accion::PedirIa;
                    }
                }
            });
            if !ocupado {
                let palabras = self.pedido.as_ref().map_or(0, |p| {
                    p.palabras() - p.parrafo.split_whitespace().count()
                        + self.texto.split_whitespace().count()
                });
                ui.add_space(2.0);
                ui.label(tema::texto(
                    format!(
                        "Se envía {destino} solo este párrafo y el texto de sus fuentes \
                         ({} palabras), nada más del documento.",
                        componentes::miles(palabras as u64)
                    ),
                    12.0,
                    TENUE,
                ));
            }
        }
        if let Some(e) = &self.error {
            ui.add_space(6.0);
            ui.label(tema::texto(e, 13.0, tema::ERROR));
        }
        if !self.nota.is_empty() && self.autor == Autor::Ia {
            ui.add_space(8.0);
            ui.label(tema::texto(
                format!("Nota del modelo: {}", self.nota),
                13.0,
                TEXTO,
            ));
        }

        // Revisión en el equipo, también para lo escrito a mano.
        if self.texto.trim() != self.original.trim() {
            let avisos = reescritura::revisar(&self.original, &self.texto, fuentes);
            if !avisos.is_empty() {
                ui.add_space(8.0);
                Frame::new()
                    .fill(AVISO_CLARO)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for a in avisos {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(Icono::Alerta.imagen(AVISO, 14.0));
                                ui.label(tema::texto(a, 13.0, AVISO));
                            });
                        }
                    });
            }
        }
    }
}

fn caja(ui: &mut Ui, contenido: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(tema::SUAVE)
        .stroke(Stroke::new(1.0, BORDE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::top_down(Align::Min), contenido);
        });
}

/// Exporta el documento con los párrafos reescritos: una copia del DOCX original, o un TXT
/// si el documento no era DOCX. Devuelve el mensaje para el usuario.
pub fn exportar(proyecto: &mut Proyecto) -> Option<Result<String, String>> {
    let base = std::path::Path::new(&proyecto.manifest.archivo)
        .file_stem()
        .map_or_else(
            || "documento".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
    let revision = &proyecto.revision;
    if proyecto.documento.formato != Formato::Docx {
        let ruta = rfd::FileDialog::new()
            .set_file_name(format!("{base}-revisado.txt"))
            .add_filter("Texto", &["txt"])
            .save_file()?;
        return Some(
            std::fs::write(&ruta, revision.texto_completo(&proyecto.documento))
                .map(|()| format!("Guardado en {}", ruta.display()))
                .map_err(|e| e.to_string()),
        );
    }

    // El DOCX original: el que se analizó, o el que elija el usuario si ya no está.
    let original = match revision.original.clone().filter(|r| r.is_file()) {
        Some(r) => r,
        None => rfd::FileDialog::new()
            .set_title(format!(
                "Elige el documento original ({})",
                proyecto.manifest.archivo
            ))
            .add_filter("Word", &["docx"])
            .pick_file()?,
    };
    let bytes = match std::fs::read(&original) {
        Ok(b) => b,
        Err(e) => return Some(Err(format!("{}: {e}", original.display()))),
    };
    let cambios = revision.cambios();
    let revisado = match huella_texto::reemplazar_parrafos(&bytes, &cambios) {
        Ok(r) => r,
        Err(e) => return Some(Err(e.to_string())),
    };
    let hechos = revisado.aplicados.iter().filter(|a| **a).count();
    if hechos == 0 {
        return Some(Err(
            "Ningún párrafo cambiado está en ese DOCX. ¿Es el documento que analizaste?".to_owned(),
        ));
    }
    proyecto.revision.original = Some(original.clone());
    let carpeta = original.parent().map(std::path::Path::to_path_buf);
    let mut dialogo = rfd::FileDialog::new()
        .set_file_name(format!("{base}-revisado.docx"))
        .add_filter("Word", &["docx"]);
    if let Some(c) = carpeta {
        dialogo = dialogo.set_directory(c);
    }
    let ruta = dialogo.save_file()?;
    if ruta == original {
        return Some(Err(
            "Guárdalo con otro nombre: el original no se sobrescribe.".to_owned(),
        ));
    }
    if let Err(e) = std::fs::write(&ruta, &revisado.bytes) {
        return Some(Err(e.to_string()));
    }
    let faltan = cambios.len() - hechos;
    let mut mensaje = format!(
        "Guardado en {}: {hechos} {} reemplazado{}.",
        ruta.display(),
        if hechos == 1 { "párrafo" } else { "párrafos" },
        if hechos == 1 { "" } else { "s" },
    );
    if faltan > 0 {
        let _ = write!(
            mensaje,
            " {faltan} no se encontraron en el DOCX (quizá cambió después del análisis): \
             cópialos a mano."
        );
    }
    Some(Ok(mensaje))
}

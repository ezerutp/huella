//! Pantalla del asistente IA: qué se envía, permiso, avance y respuesta.

use egui::{Align, Layout, Ui};
use huella_ia::asistente::{self, Envio, Opciones};
use huella_reporte::asistente::{Asistente, Peso};

use crate::app::{App, Pantalla};
use crate::componentes::{self, Estilo};
use crate::iconos::Icono;
use crate::tema::{self, PRIMARIO, TENUE, TEXTO};
use crate::trabajos::{self, MsgAsistente};

/// Lo que se enviaría para el reporte abierto, con las exclusiones con que se calculó.
pub struct EnvioPreparado {
    creado: u64,
    exclusiones: huella_motor::Exclusiones,
    pub envio: Envio,
}

impl App {
    pub fn pantalla_ia(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        componentes::encabezado(
            ui,
            "Asistente IA",
            "Te explica el reporte por secciones y te orienta en cada fragmento. Tú decides y \
             redactas: no escribe por ti.",
        );
        ui.add_space(20.0);
        let Some(reporte) = &self.reporte else {
            componentes::tarjeta().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(tema::texto(
                    "Primero analiza un documento o abre un archivo .huella.",
                    14.0,
                    TENUE,
                ));
                ui.add_space(8.0);
                if componentes::boton(ui, "Ir a Analizar", Estilo::Primario, Some(Icono::Buscar))
                    .clicked()
                {
                    self.pantalla = Pantalla::Analizar;
                }
            });
            return;
        };
        let proyecto = &reporte.proyecto;
        let vigente = self.envio_asistente.as_ref().is_some_and(|e| {
            e.creado == proyecto.manifest.creado && e.exclusiones == proyecto.exclusiones
        });
        if !vigente {
            self.envio_asistente = Some(EnvioPreparado {
                creado: proyecto.manifest.creado,
                exclusiones: proyecto.exclusiones.clone(),
                envio: asistente::preparar(proyecto, &Opciones::default()),
            });
        }
        if let Some((hechas, total)) = self.avance_asistente {
            componentes::tarjeta().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tema::negrita(
                        format!("Consultando al modelo: {hechas} de {total}"),
                        14.0,
                        TEXTO,
                    ));
                });
                ui.add_space(8.0);
                #[allow(clippy::cast_precision_loss)]
                let f = hechas as f32 / total.max(1) as f32;
                componentes::barra(ui, f, PRIMARIO, 6.0);
            });
            return;
        }
        let respuesta = self
            .reporte
            .as_ref()
            .and_then(|r| r.proyecto.asistente.clone());
        if let Some(a) = respuesta {
            mostrar(ui, &a);
            ui.add_space(10.0);
            self.tarjeta_permiso(ui, &ctx, true);
        } else {
            self.tarjeta_permiso(ui, &ctx, false);
        }
    }

    /// Qué se envía y el botón para enviarlo. Devuelve si se lanzó la consulta.
    fn tarjeta_permiso(&mut self, ui: &mut Ui, ctx: &egui::Context, repetir: bool) -> bool {
        let Some(preparado) = &self.envio_asistente else {
            return false;
        };
        let envio = &preparado.envio;
        let cliente = self.config.cliente_ia();
        let mut lanzar = false;
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let titulo = if repetir {
                "Volver a consultar"
            } else {
                "Qué se envía"
            };
            let destino = cliente.as_ref().map_or_else(
                |_| "al modelo de lenguaje".to_owned(),
                |c| format!("a {} ({})", c.modelo(), c.url()),
            );
            componentes::titulo_tarjeta(
                ui,
                titulo,
                &format!(
                    "Se envían {destino} la tabla de {} secciones con su porcentaje y {} \
                     fragmentos que coinciden, cada uno con el texto de su fuente: {} palabras \
                     en total. El documento completo no se envía. La respuesta se guarda con el \
                     análisis.",
                    envio.secciones.len(),
                    envio.fragmentos.len(),
                    componentes::miles(envio.palabras() as u64),
                ),
            );
            if !repetir {
                ui.add_space(10.0);
                egui::CollapsingHeader::new(tema::texto("Ver los fragmentos", 13.0, PRIMARIO))
                    .id_salt("fragmentos-envio")
                    .show(ui, |ui| {
                        for f in &envio.fragmentos {
                            let corto: String = f.texto.chars().take(140).collect();
                            ui.label(tema::texto(
                                format!("p. {} · {} · «{corto}…»", f.pagina, f.seccion),
                                12.5,
                                TENUE,
                            ));
                        }
                    });
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                match &cliente {
                    Ok(_) => {
                        let texto = if repetir {
                            "Consultar de nuevo"
                        } else {
                            "Enviar y pedir orientación"
                        };
                        let estilo = if repetir {
                            Estilo::Secundario
                        } else {
                            Estilo::Primario
                        };
                        lanzar = componentes::boton_activo(
                            ui,
                            texto,
                            estilo,
                            Some(Icono::Ia),
                            !envio.fragmentos.is_empty(),
                        )
                        .clicked();
                    }
                    Err(e) => {
                        let mut letras = e.chars();
                        let e: String = letras
                            .next()
                            .map(|c| c.to_uppercase().chain(letras).collect())
                            .unwrap_or_default();
                        ui.label(tema::texto(e, 13.0, tema::ERROR));
                        if componentes::enlace(ui, "Configurar en Ajustes", None, PRIMARIO)
                            .clicked()
                        {
                            self.pantalla = Pantalla::Ajustes;
                        }
                    }
                }
                if envio.fragmentos.is_empty() {
                    ui.label(tema::texto(
                        "No hay fragmentos que coincidan: no hace falta el asistente.",
                        13.0,
                        TENUE,
                    ));
                }
            });
        });
        if lanzar && let Ok(c) = cliente {
            self.avance_asistente = Some((0, 1));
            self.trabajo_asistente = Some(trabajos::asistente(ctx, c, envio.clone()));
        }
        lanzar
    }

    /// Atiende los mensajes del asistente.
    pub fn atender_asistente(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.trabajo_asistente else {
            return;
        };
        let Some(msgs) = t.recibir() else {
            self.trabajo_asistente = None;
            self.avance_asistente = None;
            return;
        };
        for m in msgs {
            match m {
                MsgAsistente::Avance(h, total) => self.avance_asistente = Some((h, total)),
                MsgAsistente::Listo(r) => {
                    self.trabajo_asistente = None;
                    self.avance_asistente = None;
                    match r {
                        Ok((a, error)) => {
                            if let Some(e) = error {
                                self.avisar(ctx, format!("Algunas consultas fallaron: {e}"), true);
                            }
                            let copia = self.reporte.as_mut().map(|r| {
                                r.proyecto.asistente = Some(a);
                                r.proyecto.clone()
                            });
                            match (copia, self.ruta_reporte.clone()) {
                                (Some(p), Some(ruta)) => {
                                    if let Err(e) = huella_reporte::guardar(&p, &ruta) {
                                        self.avisar(
                                            ctx,
                                            format!("No se pudo guardar la respuesta: {e}"),
                                            true,
                                        );
                                    }
                                }
                                (Some(p), None) => self.guardar_reciente(ctx, &p),
                                _ => {}
                            }
                        }
                        Err(e) => self.avisar(ctx, format!("El asistente no respondió: {e}"), true),
                    }
                    return;
                }
            }
        }
    }
}

fn color_peso(p: Peso) -> (egui::Color32, egui::Color32) {
    match p {
        Peso::Alto => (tema::ERROR, tema::ERROR_CLARO),
        Peso::Medio => (tema::AVISO, tema::AVISO_CLARO),
        Peso::Bajo => (tema::EXITO, tema::EXITO_CLARO),
    }
}

/// La explicación y las sugerencias.
fn mostrar(ui: &mut Ui, a: &Asistente) {
    let e = &a.explicacion;
    componentes::tarjeta().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(Icono::Ia.imagen(PRIMARIO, 20.0));
            ui.label(tema::negrita("Tu reporte, explicado", 16.0, TEXTO));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(tema::texto(
                    format!("{} · {}", a.modelo, huella_reporte::vista::fecha(a.creado)),
                    12.0,
                    TENUE,
                ));
            });
        });
        ui.add_space(8.0);
        ui.label(tema::texto(&e.resumen, 14.0, TEXTO));
        ui.add_space(12.0);
        for s in &e.secciones {
            let (color, fondo) = color_peso(s.peso);
            ui.horizontal_top(|ui| {
                componentes::pastilla(ui, s.peso.nombre(), color, fondo);
                ui.vertical(|ui| {
                    ui.label(tema::negrita(s.titulo.trim_end_matches('.'), 13.5, TEXTO));
                    ui.label(tema::texto(&s.comentario, 13.0, TENUE));
                });
            });
            ui.add_space(8.0);
        }
        if !e.prioridades.is_empty() {
            ui.add_space(6.0);
            ui.label(tema::negrita("Por dónde empezar", 14.0, TEXTO));
            ui.add_space(4.0);
            for (i, p) in e.prioridades.iter().enumerate() {
                ui.label(tema::texto(format!("{}. {p}", i + 1), 13.5, TEXTO));
                ui.add_space(2.0);
            }
        }
    });
    ui.add_space(20.0);
    if !a.sugerencias.is_empty() {
        ui.label(tema::negrita(
            format!("Fragmentos ({})", a.sugerencias.len()),
            16.0,
            TEXTO,
        ));
        ui.add_space(10.0);
    }
    for s in &a.sugerencias {
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                componentes::pastilla(ui, s.tipo.nombre(), PRIMARIO, tema::PRIMARIO_CLARO);
                ui.add(
                    egui::Label::new(tema::negrita(
                        format!("p. {} · {}", s.pagina, s.seccion.trim_end_matches('.')),
                        13.5,
                        TEXTO,
                    ))
                    .truncate(),
                );
            });
            ui.add_space(6.0);
            ui.label(tema::texto(format!("«{}»", s.texto), 13.0, TENUE));
            ui.label(tema::texto(
                format!("Coincide con: {}", s.fuente),
                12.0,
                TENUE,
            ));
            ui.add_space(8.0);
            for (titulo, texto) in [("Por qué", &s.por_que), ("Qué cambiar", &s.que_cambiar)] {
                ui.label(tema::negrita(titulo, 12.5, TEXTO));
                ui.label(tema::texto(texto, 13.5, TEXTO));
                ui.add_space(4.0);
            }
            if !s.idea.is_empty() {
                ui.label(tema::negrita("Idea para empezar", 12.5, PRIMARIO));
                ui.label(tema::texto(&s.idea, 13.5, TEXTO));
            }
        });
        ui.add_space(10.0);
    }
}

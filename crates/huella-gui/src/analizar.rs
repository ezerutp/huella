//! Pantalla Analizar.

use std::fmt::Write as _;

use egui::{Align, Color32, Layout, Sense, Shape, Stroke, Ui, Vec2};
use huella_reporte::revision::Revision;
use huella_texto::{Clase, Documento, Formato, Region};

use crate::app::{App, Cargado};
use crate::componentes::{self, Estilo};
use crate::iconos::Icono;
use crate::tema::{self, PRIMARIO, PRIMARIO_CLARO, TENUE, TEXTO};
use crate::trabajos::{self, Etapa, Pedido};

/// Citas entre comillas y citas en bloque.
fn citas(d: &Documento) -> usize {
    d.bloques
        .iter()
        .map(|b| {
            if b.clase == Clase::CitaEnBloque {
                1
            } else {
                b.citas.len()
            }
        })
        .sum()
}

fn descripcion(d: &Documento) -> String {
    let mut partes = vec![
        format!("{} palabras", componentes::miles(d.palabras() as u64)),
        format!(
            "{} {}",
            d.paginas,
            if d.paginas == 1 {
                "página"
            } else {
                "páginas"
            }
        ),
        format!("{} citas detectadas", citas(d)),
    ];
    if let Some(b) = d.bloques.iter().find(|b| b.region == Region::Bibliografia) {
        partes.push(format!("bibliografía desde la p. {}", b.pagina));
    }
    partes.join(" · ")
}

impl App {
    pub fn pantalla_analizar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        componentes::encabezado(
            ui,
            "Analizar documento",
            "Revisa tu trabajo antes de entregarlo. El documento se procesa en tu computadora y no se sube a ningún servidor.",
        );
        ui.add_space(20.0);
        self.zona_para_soltar(ui);
        ui.add_space(20.0);

        if let Some((ruta, _)) = &self.lectura {
            componentes::tarjeta().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tema::texto(
                        format!(
                            "Leyendo {}…",
                            ruta.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        14.0,
                        TENUE,
                    ));
                });
            });
            ui.add_space(20.0);
        } else if let Some(c) = &self.cargado {
            let mut cambiar = false;
            componentes::tarjeta()
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let formato = match c.documento.formato {
                            Formato::Docx => "DOCX",
                            Formato::Pdf => "PDF",
                            Formato::Texto => "TXT",
                        };
                        let (r, _) = ui.allocate_exact_size(Vec2::new(42.0, 42.0), Sense::hover());
                        ui.painter()
                            .rect_filled(r, 8, Color32::from_rgb(0xE8, 0xF0, 0xFE));
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            formato,
                            tema::fuerte(11.0),
                            Color32::from_rgb(0x25, 0x63, 0xEB),
                        );
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(tema::negrita(
                                c.ruta.file_name().unwrap_or_default().to_string_lossy(),
                                15.0,
                                TEXTO,
                            ));
                            let mut detalle = descripcion(&c.documento);
                            if let Some(n) = c
                                .revision
                                .as_ref()
                                .map(|r| r.ediciones.len())
                                .filter(|n| *n > 0)
                            {
                                if n == 1 {
                                    detalle.push_str(" · 1 párrafo revisado");
                                } else {
                                    let _ = write!(detalle, " · {n} párrafos revisados");
                                }
                            }
                            ui.label(tema::texto(detalle, 13.0, TENUE));
                            for a in &c.documento.avisos {
                                ui.horizontal(|ui| {
                                    ui.add(Icono::Alerta.imagen(tema::AVISO, 14.0));
                                    ui.label(tema::texto(
                                        format!("{:?}: {}", a.tipo, a.cantidad),
                                        12.5,
                                        tema::AVISO,
                                    ));
                                });
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            cambiar = componentes::boton(ui, "Cambiar", Estilo::Secundario, None)
                                .clicked();
                        });
                    });
                });
            if cambiar {
                self.elegir_archivo(&ctx);
            }
            ui.add_space(20.0);
        }

        let mut cambio = false;
        ui.columns(2, |c| {
            componentes::tarjeta().show(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                componentes::titulo_tarjeta(
                    ui,
                    "Exclusiones",
                    "Igual que en Turnitin: lo excluido no cuenta en el índice.",
                );
                ui.add_space(14.0);
                let cfg = &mut self.config;
                for (titulo, desc, valor) in [
                    (
                        "Excluir citas",
                        "Texto entre comillas y citas en bloque",
                        &mut cfg.excluir_citas,
                    ),
                    (
                        "Excluir bibliografía",
                        "Desde «Referencias» hasta el final",
                        &mut cfg.excluir_bibliografia,
                    ),
                    (
                        "Excluir carátula",
                        "Primera página del documento",
                        &mut cfg.excluir_caratula,
                    ),
                ] {
                    cambio |= componentes::fila(ui, None, titulo, desc, |ui| {
                        componentes::interruptor(ui, valor, true).changed()
                    });
                    ui.add_space(10.0);
                }
                componentes::fila(
                    ui,
                    None,
                    "Ignorar coincidencias menores a",
                    "Frases cortas y comunes no cuentan",
                    |ui| {
                        cambio |= ui
                            .add(
                                egui::DragValue::new(&mut cfg.min_palabras)
                                    .range(0..=50)
                                    .suffix(" palabras"),
                            )
                            .changed();
                    },
                );
            });
            componentes::tarjeta().show(&mut c[1], |ui| {
                ui.set_width(ui.available_width());
                componentes::titulo_tarjeta(
                    ui,
                    "Comparar contra",
                    "Dónde se buscan coincidencias.",
                );
                ui.add_space(14.0);
                let docs = self.corpus.as_ref().map_or_else(
                    || "Todavía no hay corpus: ármalo en la sección Corpus".to_owned(),
                    |c| {
                        format!(
                            "{} documentos indexados en tu equipo",
                            componentes::miles(c.resumen.documentos)
                        )
                    },
                );
                cambio |= componentes::fila(
                    ui,
                    Some((Icono::Corpus, PRIMARIO)),
                    "Corpus de tesis y artículos",
                    &docs,
                    |ui| componentes::interruptor(ui, &mut self.config.usar_corpus, true).changed(),
                );
                ui.add_space(10.0);
                let carpeta = self.config.carpeta_fuentes.as_ref().map_or_else(
                    || "Tus propios PDF o DOCX, además del corpus".to_owned(),
                    |c| c.display().to_string(),
                );
                let mut elegir = false;
                let mut quitar = false;
                componentes::fila(
                    ui,
                    Some((Icono::Carpeta, PRIMARIO)),
                    "Carpeta con fuentes",
                    &carpeta,
                    |ui| {
                        if self.config.carpeta_fuentes.is_some() {
                            quitar = componentes::enlace(ui, "Quitar", None, TENUE).clicked();
                        } else {
                            elegir = componentes::enlace(ui, "Elegir…", None, PRIMARIO).clicked();
                        }
                    },
                );
                if elegir && let Some(c) = rfd::FileDialog::new().pick_folder() {
                    self.config.carpeta_fuentes = Some(c);
                    cambio = true;
                }
                if quitar {
                    self.config.carpeta_fuentes = None;
                    cambio = true;
                }
                ui.add_space(10.0);
                let desc_web = format!(
                    "Frases poco comunes del texto, con SearXNG en {}",
                    self.config.searxng
                );
                cambio |= componentes::fila(
                    ui,
                    Some((Icono::Web, PRIMARIO)),
                    "Búsqueda web",
                    &desc_web,
                    |ui| componentes::interruptor(ui, &mut self.config.usar_web, true).changed(),
                );
                ui.add_space(10.0);
                let desc_parafrasis = format!(
                    "Con {}: envía solo los pasajes parecidos a una fuente",
                    self.config.ia_modelo
                );
                cambio |= componentes::fila(
                    ui,
                    Some((Icono::Parafrasis, PRIMARIO)),
                    "Detectar paráfrasis",
                    &desc_parafrasis,
                    |ui| {
                        componentes::interruptor(ui, &mut self.config.usar_parafrasis, true)
                            .changed()
                    },
                );
                ui.add_space(10.0);
            });
        });
        if cambio {
            self.guardar_config(&ctx);
        }

        ui.add_space(20.0);
        self.barra_de_analisis(ui);
    }

    fn zona_para_soltar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let encima = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 170.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let fondo = if encima || resp.hovered() {
            PRIMARIO_CLARO
        } else {
            Color32::from_rgb(0xFA, 0xFA, 0xFE)
        };
        let p = ui.painter();
        p.rect_filled(rect, 12, fondo);
        let r = rect.shrink(1.0);
        let puntos = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        p.extend(Shape::dashed_line(
            &puntos,
            Stroke::new(1.5, tema::LILA),
            7.0,
            5.0,
        ));
        let c = rect.center();
        p.circle_filled(egui::pos2(c.x, rect.top() + 40.0), 22.0, PRIMARIO_CLARO);
        Icono::Subir.imagen(PRIMARIO, 22.0).paint_at(
            ui,
            egui::Rect::from_center_size(egui::pos2(c.x, rect.top() + 40.0), Vec2::splat(22.0)),
        );
        let p = ui.painter();
        p.text(
            egui::pos2(c.x, rect.top() + 82.0),
            egui::Align2::CENTER_CENTER,
            if encima {
                "Suelta el archivo para leerlo"
            } else {
                "Arrastra tu documento aquí o haz clic para elegirlo"
            },
            tema::fuerte(16.0),
            TEXTO,
        );
        p.text(
            egui::pos2(c.x, rect.top() + 106.0),
            egui::Align2::CENTER_CENTER,
            "DOCX, PDF con texto o TXT",
            tema::fuente(13.0),
            TENUE,
        );
        let enlace = egui::Rect::from_center_size(
            egui::pos2(c.x, rect.top() + 138.0),
            Vec2::new(300.0, 24.0),
        );
        let resp_enlace = ui
            .interact(enlace, ui.scope_id().with("abrir-huella"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        Icono::Carpeta.imagen(PRIMARIO, 18.0).paint_at(
            ui,
            egui::Rect::from_center_size(
                egui::pos2(c.x - 118.0, enlace.center().y),
                Vec2::splat(18.0),
            ),
        );
        ui.painter().text(
            egui::pos2(c.x - 104.0, enlace.center().y),
            egui::Align2::LEFT_CENTER,
            "o abre un análisis guardado (.huella)",
            tema::fuerte(14.0),
            PRIMARIO,
        );
        if resp_enlace.clicked() {
            self.elegir_huella(&ctx);
        } else if resp.clicked() {
            self.elegir_archivo(&ctx);
        }
    }

    fn barra_de_analisis(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let analizando = self.analisis.is_some();
        let hay_fuentes = (self.config.usar_corpus && self.corpus.is_some())
            || self.config.carpeta_fuentes.is_some()
            || self.config.usar_web;
        let mut lanzar = false;
        componentes::tarjeta()
            .inner_margin(egui::Margin::symmetric(24, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 230.0);
                        let mut etapas = vec![
                            (Etapa::Leer, "Leer documento"),
                            (Etapa::Buscar, "Buscar en las fuentes"),
                            (Etapa::Comparar, "Comparar"),
                            (Etapa::Reporte, "Reporte"),
                        ];
                        if self.config.usar_web {
                            etapas.insert(2, (Etapa::Web, "Buscar en la web"));
                        }
                        if self.config.usar_parafrasis {
                            let n = etapas.len();
                            etapas.insert(n - 1, (Etapa::Parafrasis, "Paráfrasis"));
                        }
                        let actual = self.etapa;
                        let leido = self.cargado.is_some();
                        ui.horizontal(|ui| {
                            for (e, nombre) in etapas {
                                let hecho =
                                    (e == Etapa::Leer && leido) || actual.is_some_and(|a| e < a);
                                let en_curso = actual == Some(e);
                                let (marca, color) = if hecho {
                                    ("✓", tema::EXITO)
                                } else if en_curso {
                                    ("●", PRIMARIO)
                                } else {
                                    ("○", TENUE)
                                };
                                let texto = format!("{marca} {nombre}");
                                if en_curso || hecho {
                                    ui.label(tema::negrita(texto, 13.5, color));
                                } else {
                                    ui.label(tema::texto(texto, 13.5, color));
                                }
                                ui.add_space(14.0);
                            }
                        });
                        let fraccion = match (leido, actual) {
                            (_, Some(Etapa::Leer)) => 0.1,
                            (_, Some(Etapa::Buscar)) => 0.3,
                            (_, Some(Etapa::Web)) => 0.5,
                            (_, Some(Etapa::Comparar)) => 0.7,
                            (_, Some(Etapa::Parafrasis)) => 0.8,
                            (_, Some(Etapa::Reporte)) => 0.95,
                            (true, None) => 0.25,
                            (false, None) => 0.0,
                        };
                        ui.add_space(6.0);
                        componentes::barra(ui, fraccion, PRIMARIO, 6.0);
                        if matches!(self.etapa, Some(Etapa::Web | Etapa::Parafrasis))
                            && let Some(d) = &self.detalle_web
                        {
                            ui.add_space(4.0);
                            ui.label(tema::texto(d, 12.5, TENUE));
                        }
                        if !hay_fuentes {
                            ui.add_space(4.0);
                            ui.label(tema::texto(
                                "Activa el corpus, la búsqueda web o elige una carpeta con fuentes para comparar.",
                                12.5,
                                tema::AVISO,
                            ));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let activo = self.cargado.is_some() && !analizando && hay_fuentes;
                        let texto = if analizando {
                            "Analizando…"
                        } else {
                            "Analizar documento"
                        };
                        lanzar =
                            componentes::boton_activo(ui, texto, Estilo::Primario, None, activo)
                                .clicked();
                    });
                });
            });
        if lanzar {
            self.lanzar_analisis(&ctx);
        }
    }

    pub fn lanzar_analisis(&mut self, ctx: &egui::Context) {
        let Some(Cargado {
            ruta,
            documento,
            revision,
        }) = &self.cargado
        else {
            return;
        };
        let revision = revision.clone().unwrap_or_else(|| Revision {
            original: Some(ruta.clone()),
            ediciones: Vec::new(),
        });
        let corpus = self.config.ruta_corpus();
        let mut pedido = Pedido {
            archivo: ruta
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            documento: documento.clone(),
            corpus: (self.config.usar_corpus && corpus.exists()).then_some(corpus),
            carpeta: self.config.carpeta_fuentes.clone(),
            motor: self.config.motor(),
            exclusiones: self.config.exclusiones(),
            max_fuentes: self.config.max_fuentes,
            web: self.config.web().map(|w| (self.config.ruta_corpus(), w)),
            parafrasis: None,
            revision,
        };
        if self.config.usar_parafrasis {
            match self.config.cliente_ia() {
                Ok(c) => pedido.parafrasis = Some(c),
                Err(e) => self.avisar(
                    ctx,
                    format!("Sin búsqueda de paráfrasis: {e}. Configúrala en Ajustes."),
                    true,
                ),
            }
        }
        self.detalle_web = None;
        self.etapa = Some(Etapa::Buscar);
        self.analisis = Some(trabajos::analizar(ctx, pedido));
    }
}

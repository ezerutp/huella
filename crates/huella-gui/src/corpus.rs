//! Pantalla Corpus.

use egui::{Align, Color32, Layout, Ui, Vec2};
use huella_corpus::{OpcionesCosecha, Origen, catalogo};
use huella_motor::TipoFuente;

use crate::app::{App, ProgresoCosecha};
use crate::componentes::{self, Estilo};
use crate::iconos::Icono;
use crate::tema::{self, BORDE, PRIMARIO, TENUE, TEXTO};
use crate::trabajos;

fn protocolo(o: &Origen) -> &'static str {
    match o {
        Origen::Oai { .. } => "OAI-PMH",
        Origen::VuFind { .. } => "VuFind",
        Origen::OpenAlex { .. } => "API OpenAlex",
        Origen::Core { .. } => "API CORE",
    }
}

fn clave_api(v: &str) -> Option<String> {
    std::env::var(v).ok().filter(|k| !k.is_empty())
}

impl App {
    pub fn pantalla_corpus(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut agregar = false;
        let mut actualizar = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                componentes::encabezado(
                    ui,
                    "Corpus",
                    "Tesis y artículos guardados en tu equipo para comparar sin internet.",
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let ocupado = self.cosecha.is_some();
                actualizar = componentes::boton_activo(
                    ui,
                    "Actualizar corpus",
                    Estilo::Primario,
                    Some(Icono::Descargar),
                    !ocupado,
                )
                .clicked();
                ui.add_space(4.0);
                agregar = componentes::boton_activo(
                    ui,
                    "Añadir fuentes",
                    Estilo::Secundario,
                    Some(Icono::Carpeta),
                    self.agregado.is_none(),
                )
                .clicked();
            });
        });
        let base = self.config.ruta_corpus();
        if agregar && let Some(carpeta) = rfd::FileDialog::new().pick_folder() {
            self.progreso_agregar = (0, 0);
            self.agregado = Some(trabajos::agregar(&ctx, base.clone(), carpeta));
        }
        if actualizar {
            self.progreso = ProgresoCosecha::default();
            let opciones = OpcionesCosecha {
                actualizar: true,
                openalex_api_key: clave_api("OPENALEX_API_KEY"),
                core_api_key: clave_api("CORE_API_KEY"),
                ..OpcionesCosecha::default()
            };
            if self.corpus.as_ref().is_some_and(|c| c.resumen.pausado) {
                let _ = trabajos::pausar(&base, false);
            }
            self.cosecha = Some(trabajos::cosechar(&ctx, base.clone(), opciones));
        }
        ui.add_space(20.0);

        self.tarjetas_de_numeros(ui);
        ui.add_space(20.0);
        if self.cosecha.is_some() || self.agregado.is_some() {
            self.trabajos_en_curso(ui);
            ui.add_space(20.0);
        }
        self.tabla_repositorios(ui);
    }

    fn tarjetas_de_numeros(&self, ui: &mut Ui) {
        let (docs, tesis, articulos, bytes) = self.corpus.as_ref().map_or((0, 0, 0, 0), |c| {
            let tipo = |t: &str| {
                c.por_tipo
                    .iter()
                    .find(|(k, _)| k == t)
                    .map_or(0, |(_, n)| *n)
            };
            (
                c.resumen.documentos,
                tipo("repositorio"),
                tipo("publicacion"),
                c.resumen.bytes,
            )
        });
        let datos = [
            ("Documentos", componentes::miles(docs), "indexados"),
            ("Tesis", componentes::miles(tesis), "de repositorios"),
            (
                "Artículos",
                componentes::miles(articulos),
                "de revistas abiertas",
            ),
            ("Espacio", componentes::tamano(bytes), "en disco"),
        ];
        ui.columns(4, |c| {
            for (i, (titulo, valor, pie)) in datos.into_iter().enumerate() {
                componentes::tarjeta()
                    .inner_margin(egui::Margin::same(20))
                    .show(&mut c[i], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(tema::texto(titulo, 13.0, TENUE));
                        ui.label(tema::negrita(valor, 28.0, TEXTO));
                        ui.label(tema::texto(pie, 12.5, TENUE));
                    });
            }
        });
    }

    fn trabajos_en_curso(&mut self, ui: &mut Ui) {
        let base = self.config.ruta_corpus();
        let mut pausar = None;
        let mut detener = false;
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(
                ui,
                "En segundo plano",
                "Puedes seguir usando Huella mientras tanto.",
            );
            ui.add_space(12.0);
            if let Some(c) = &self.cosecha {
                let p = &self.progreso;
                let pausado = self.corpus.as_ref().is_some_and(|c| c.resumen.pausado) || p.en_pausa;
                ui.horizontal(|ui| {
                    if !pausado && !c.deteniendo() {
                        ui.spinner();
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let estado = if c.deteniendo() {
                            "Deteniendo (termina lo que está descargando)…".to_owned()
                        } else if pausado {
                            "Cosecha en pausa".to_owned()
                        } else {
                            format!(
                                "Cosechando{}",
                                p.repositorio
                                    .map_or_else(String::new, |r| format!(" · {r}"))
                            )
                        };
                        ui.label(tema::negrita(estado, 14.5, TEXTO));
                        ui.label(tema::texto(
                            format!(
                                "{} registros nuevos · {} procesados · {} indexados",
                                p.registros_nuevos, p.procesados, p.indexados
                            ),
                            12.5,
                            TENUE,
                        ));
                        if !p.ultimo.is_empty() {
                            ui.add(
                                egui::Label::new(tema::texto(&p.ultimo, 12.5, TENUE)).truncate(),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        detener = componentes::boton_activo(
                            ui,
                            "Detener",
                            Estilo::Secundario,
                            None,
                            !c.deteniendo(),
                        )
                        .clicked();
                        ui.add_space(4.0);
                        let (texto, icono) = if pausado {
                            ("Reanudar", Icono::Flecha)
                        } else {
                            ("Pausar", Icono::Pausa)
                        };
                        if componentes::boton(ui, texto, Estilo::Secundario, Some(icono)).clicked()
                        {
                            pausar = Some(!pausado);
                        }
                    });
                });
            }
            if self.agregado.is_some() {
                let (hechos, total) = self.progreso_agregar;
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tema::negrita(
                        format!("Añadiendo fuentes · {hechos} de {total}"),
                        14.5,
                        TEXTO,
                    ));
                });
                #[allow(clippy::cast_precision_loss)]
                let f = if total == 0 {
                    0.0
                } else {
                    hechos as f32 / total as f32
                };
                componentes::barra(ui, f, PRIMARIO, 6.0);
            }
        });
        if let Some(p) = pausar {
            match trabajos::pausar(&base, p) {
                Ok(()) => {
                    self.progreso.en_pausa = p;
                    if let Some(c) = &mut self.corpus {
                        c.resumen.pausado = p;
                    }
                }
                Err(e) => {
                    let ctx = ui.ctx().clone();
                    self.avisar(&ctx, format!("No se pudo pausar: {e}"), true);
                }
            }
        }
        if detener && let Some(c) = &self.cosecha {
            c.detener();
        }
    }

    fn tabla_repositorios(&self, ui: &mut Ui) {
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(
                ui,
                "Repositorios",
                "De dónde salen las tesis y los artículos. «Actualizar corpus» trae lo nuevo de todos.",
            );
            ui.add_space(12.0);
            let ancho = ui.available_width();
            let columnas = [0.36, 0.16, 0.16, 0.16, 0.16];
            let fila = |ui: &mut Ui, celdas: [&dyn Fn(&mut Ui); 5]| {
                ui.horizontal(|ui| {
                    for (c, f) in celdas.iter().enumerate() {
                        ui.allocate_ui_with_layout(
                            Vec2::new(ancho * columnas[c] - 8.0, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_min_width(ancho * columnas[c] - 8.0);
                                f(ui);
                            },
                        );
                    }
                });
            };
            fila(
                ui,
                [
                    &|ui: &mut Ui| {
                        ui.label(tema::negrita("REPOSITORIO", 11.5, TENUE));
                    },
                    &|ui: &mut Ui| {
                        ui.label(tema::negrita("TIPO", 11.5, TENUE));
                    },
                    &|ui: &mut Ui| {
                        ui.label(tema::negrita("PROTOCOLO", 11.5, TENUE));
                    },
                    &|ui: &mut Ui| {
                        ui.label(tema::negrita("DOCUMENTOS", 11.5, TENUE));
                    },
                    &|ui: &mut Ui| {
                        ui.label(tema::negrita("ESTADO", 11.5, TENUE));
                    },
                ],
            );
            let resumen = self.corpus.as_ref().map(|c| &c.resumen);
            let cosechando = self.cosecha.as_ref().and(self.progreso.repositorio);
            for r in catalogo() {
                ui.add_space(4.0);
                let linea = ui.cursor().min.y;
                ui.painter().hline(
                    ui.min_rect().left()..=ui.min_rect().left() + ancho,
                    linea,
                    egui::Stroke::new(1.0, BORDE),
                );
                ui.add_space(6.0);
                let datos = resumen.and_then(|s| s.repositorios.iter().find(|x| x.clave == r.clave));
                let tipo = match r.tipo {
                    TipoFuente::Repositorio => "Tesis",
                    TipoFuente::Publicacion => "Artículos",
                    TipoFuente::Internet => "Internet",
                    TipoFuente::Local => "Propias",
                };
                let documentos = datos.map_or_else(
                    || "—".to_owned(),
                    |d| componentes::miles(d.indexados),
                );
                let sin_clave = matches!(r.origen, Origen::Core { .. }) && clave_api("CORE_API_KEY").is_none();
                let (estado, color, fondo): (String, Color32, Color32) = if cosechando == Some(r.clave) {
                    ("Cosechando".into(), PRIMARIO, tema::PRIMARIO_CLARO)
                } else if sin_clave {
                    ("Necesita clave".into(), tema::AVISO, tema::AVISO_CLARO)
                } else {
                    match datos {
                        Some(d) if d.terminado => ("Al día".into(), tema::EXITO, tema::EXITO_CLARO),
                        Some(d) => {
                            let p = d.total_anunciado.filter(|t| *t > 0).map_or_else(
                                || "En curso".to_owned(),
                                |t| {
                                    #[allow(clippy::cast_precision_loss)]
                                    let p = d.registros as f64 / t as f64 * 100.0;
                                    format!("En curso {}", componentes::porcentaje(p.min(100.0)))
                                },
                            );
                            (p, tema::AVISO, tema::AVISO_CLARO)
                        }
                        None => ("Sin cosechar".into(), TENUE, tema::SUAVE),
                    }
                };
                fila(
                    ui,
                    [
                        &|ui: &mut Ui| {
                            ui.add(egui::Label::new(tema::negrita(r.nombre, 14.0, TEXTO)).truncate());
                        },
                        &|ui: &mut Ui| {
                            ui.label(tema::texto(tipo, 13.5, TENUE));
                        },
                        &|ui: &mut Ui| {
                            ui.label(tema::texto(protocolo(&r.origen), 13.5, TENUE));
                        },
                        &|ui: &mut Ui| {
                            ui.label(tema::texto(&documentos, 13.5, TEXTO));
                        },
                        &|ui: &mut Ui| {
                            componentes::pastilla(ui, &estado, color, fondo);
                        },
                    ],
                );
            }
        });
    }
}

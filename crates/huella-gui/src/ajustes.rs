//! Pantallas Ajustes y Asistente IA.

use egui::Ui;

use crate::app::App;
use crate::componentes::{self, Estilo};
use crate::config::{self, Config};
use crate::iconos::Icono;
use crate::tema::{self, PRIMARIO, TENUE, TEXTO};

impl App {
    pub fn pantalla_ajustes(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        componentes::encabezado(
            ui,
            "Ajustes",
            "Cómo compara Huella y dónde guarda sus datos. Todo queda en tu equipo.",
        );
        ui.add_space(20.0);
        let mut cambio = false;
        let mut cambio_corpus = false;

        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(
                ui,
                "Motor de comparación",
                "Valores medidos contra informes reales de Turnitin. Cámbialos solo si sabes lo que haces.",
            );
            ui.add_space(14.0);
            let c = &mut self.config;
            for (titulo, desc, valor, rango) in [
                (
                    "Palabras por huella (k)",
                    "Menos encuentra más coincidencias cortas; más, solo frases largas",
                    &mut c.k,
                    2..=20,
                ),
                (
                    "Ventana (w)",
                    "Cuántas huellas se guardan; 1 guarda todas",
                    &mut c.w,
                    1..=20,
                ),
                (
                    "Hueco permitido",
                    "Palabras distintas que se toleran dentro de una coincidencia",
                    &mut c.hueco,
                    0..=20,
                ),
                (
                    "Fuentes que se comparan en detalle",
                    "Las más parecidas del corpus",
                    &mut c.max_fuentes,
                    10..=2000,
                ),
            ] {
                componentes::fila(ui, None, titulo, desc, |ui| {
                    cambio |= ui.add(egui::DragValue::new(valor).range(rango)).changed();
                });
                ui.add_space(10.0);
            }
            ui.horizontal(|ui| {
                if componentes::enlace(ui, "Volver a los valores recomendados", None, PRIMARIO)
                    .clicked()
                {
                    let d = Config::default();
                    c.k = d.k;
                    c.w = d.w;
                    c.hueco = d.hueco;
                    c.max_fuentes = d.max_fuentes;
                    cambio = true;
                }
            });
            ui.add_space(8.0);
            let texto = self.estimacion.as_ref().map_or_else(
                || {
                    "Sin calibrar: corre «huella calibrar --guardar» con informes reales de Turnitin para estimar su índice."
                        .to_owned()
                },
                |e| {
                    let puntos = format!("{:.1}", e.diferencia.abs()).replace('.', ",");
                    let sentido = if e.diferencia < 0.0 { "menos" } else { "más" };
                    let informes = if e.informes == 1 {
                        "1 informe real".to_owned()
                    } else {
                        format!("{} informes reales", e.informes)
                    };
                    format!(
                        "Calibrado con {informes} de Turnitin: Turnitin da en promedio {puntos} puntos {sentido} que Huella ({}).",
                        e.ajuste
                    )
                },
            );
            ui.horizontal(|ui| {
                ui.add(Icono::Info.imagen(TENUE, 16.0));
                ui.label(tema::texto(texto, 12.5, TENUE));
            });
        });
        ui.add_space(20.0);

        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(ui, "Almacenamiento", "");
            ui.add_space(12.0);
            let ruta = self.config.ruta_corpus();
            let mut elegir = false;
            let mut por_defecto = false;
            componentes::fila(
                ui,
                Some((Icono::Corpus, PRIMARIO)),
                "Archivo del corpus",
                &ruta.display().to_string(),
                |ui| {
                    if self.config.corpus.is_some() {
                        por_defecto =
                            componentes::enlace(ui, "Usar el de siempre", None, TENUE).clicked();
                        ui.add_space(8.0);
                    }
                    elegir = componentes::boton(ui, "Cambiar…", Estilo::Secundario, None).clicked();
                },
            );
            if elegir
                && let Some(r) = rfd::FileDialog::new()
                    .add_filter("Corpus de Huella", &["sqlite"])
                    .set_file_name("corpus.sqlite")
                    .save_file()
            {
                self.config.corpus = Some(r);
                cambio = true;
                cambio_corpus = true;
            }
            if por_defecto {
                self.config.corpus = None;
                cambio = true;
                cambio_corpus = true;
            }
            ui.add_space(10.0);
            componentes::fila(
                ui,
                Some((Icono::Historial, PRIMARIO)),
                "Análisis guardados",
                &config::carpeta_analisis().display().to_string(),
                |ui| {
                    if componentes::enlace(ui, "Olvidar recientes", None, TENUE).clicked() {
                        self.config.recientes.clear();
                        cambio = true;
                    }
                },
            );
        });
        ui.add_space(20.0);

        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(
                ui,
                "Búsqueda web",
                "Busca entre comillas las frases del documento que el corpus no explica y suma \
                 al corpus las páginas que las contienen. Usa tu propia instancia de SearXNG \
                 (guía en herramientas/searxng del repositorio); solo se envían esas frases.",
            );
            ui.add_space(14.0);
            let mut probar = false;
            componentes::fila(
                ui,
                Some((Icono::Web, PRIMARIO)),
                "Buscar en la web al analizar",
                "También se puede activar en cada análisis",
                |ui| {
                    cambio |=
                        componentes::interruptor(ui, &mut self.config.usar_web, true).changed();
                },
            );
            ui.add_space(10.0);
            componentes::fila(
                ui,
                None,
                "Dirección de SearXNG",
                "La instancia necesita el formato json activado",
                |ui| {
                    probar = componentes::boton_activo(
                        ui,
                        "Probar",
                        Estilo::Secundario,
                        None,
                        self.prueba_web.is_none(),
                    )
                    .clicked();
                    ui.add_space(8.0);
                    cambio |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.config.searxng)
                                .desired_width(260.0),
                        )
                        .lost_focus();
                },
            );
            if probar {
                self.resultado_prueba_web = None;
                self.prueba_web = Some(crate::trabajos::probar_searxng(
                    &ctx,
                    self.config.searxng.clone(),
                ));
            }
            if self.prueba_web.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tema::texto("Probando…", 12.5, TENUE));
                });
            } else if let Some(r) = &self.resultado_prueba_web {
                let (texto, color) = match r {
                    Ok(n) => (format!("Responde: {n} resultados de prueba."), tema::EXITO),
                    Err(e) => (e.clone(), tema::ERROR),
                };
                ui.label(tema::texto(texto, 12.5, color));
            }
            ui.add_space(10.0);
            let c = &mut self.config;
            for (titulo, desc, valor, rango) in [
                (
                    "Frases por documento",
                    "Más frases encuentran más páginas, pero tardan más",
                    &mut c.max_frases,
                    1..=200,
                ),
                (
                    "Páginas que se descargan",
                    "Las que contienen más frases del documento",
                    &mut c.max_paginas,
                    1..=100,
                ),
            ] {
                componentes::fila(ui, None, titulo, desc, |ui| {
                    cambio |= ui.add(egui::DragValue::new(valor).range(rango)).changed();
                });
                ui.add_space(10.0);
            }
        });
        ui.add_space(20.0);

        cambio |= self.tarjeta_ia(ui, &ctx);

        if cambio {
            self.guardar_config(&ctx);
        }
        if cambio_corpus {
            self.corpus = None;
            self.resumen = None;
            self.pedir_resumen(&ctx);
        }
    }

    #[allow(clippy::unused_self)]
    pub fn pantalla_ia(&mut self, ui: &mut Ui) {
        componentes::encabezado(
            ui,
            "Asistente IA",
            "Te explicará cada coincidencia y te ayudará a citar o reescribir con tus palabras.",
        );
        ui.add_space(20.0);
        proximamente(
            ui,
            Icono::Ia,
            "Llega en una próxima versión",
            "Usará la API de DeepSeek con tu propia clave. Solo se enviarán los párrafos que elijas, nunca el documento completo. Mientras tanto, el reporte ya muestra cada coincidencia al lado de su fuente.",
        );
    }
}

impl App {
    /// Modelo de lenguaje por API: dirección, modelo, clave (en el llavero) y paráfrasis.
    fn tarjeta_ia(&mut self, ui: &mut Ui, ctx: &egui::Context) -> bool {
        let mut cambio = false;
        componentes::tarjeta().show(ui, |ui| {
            ui.set_width(ui.available_width());
            componentes::titulo_tarjeta(
                ui,
                "Modelo de lenguaje",
                "Detecta paráfrasis con una IA por API (DeepSeek por defecto, o cualquier API \
                 compatible con la de OpenAI, también local como Ollama). Solo se envían los \
                 pasajes del documento que se parecen a una fuente y esos pasajes de la fuente, \
                 nunca el documento completo. El resultado es aparte: no suma al índice.",
            );
            ui.add_space(14.0);
            componentes::fila(
                ui,
                Some((Icono::Parafrasis, PRIMARIO)),
                "Detectar paráfrasis al analizar",
                "También se puede activar en cada análisis",
                |ui| {
                    cambio |= componentes::interruptor(ui, &mut self.config.usar_parafrasis, true)
                        .changed();
                },
            );
            ui.add_space(10.0);
            for (titulo, desc, valor) in [
                (
                    "Dirección de la API",
                    "Sin /chat/completions al final",
                    &mut self.config.ia_url,
                ),
                (
                    "Modelo",
                    "deepseek-chat, o el que ofrezca tu proveedor",
                    &mut self.config.ia_modelo,
                ),
            ] {
                componentes::fila(ui, None, titulo, desc, |ui| {
                    cambio |= ui
                        .add(egui::TextEdit::singleline(valor).desired_width(260.0))
                        .lost_focus();
                });
                ui.add_space(10.0);
            }
            let estado = if self.clave_ia_guardada {
                "Guardada en el llavero del sistema"
            } else {
                "Sin clave (o en DEEPSEEK_API_KEY)"
            };
            let mut guardar = false;
            let mut borrar = false;
            let mut probar = false;
            componentes::fila(ui, None, "Clave de la API", estado, |ui| {
                probar = componentes::boton_activo(
                    ui,
                    "Probar",
                    Estilo::Secundario,
                    None,
                    self.prueba_ia.is_none(),
                )
                .clicked();
                ui.add_space(8.0);
                if self.clave_ia_guardada {
                    borrar =
                        componentes::boton(ui, "Borrar clave", Estilo::Secundario, None).clicked();
                } else {
                    guardar = componentes::boton_activo(
                        ui,
                        "Guardar",
                        Estilo::Secundario,
                        None,
                        !self.clave_ia.trim().is_empty(),
                    )
                    .clicked();
                    ui.add_space(8.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.clave_ia)
                            .password(true)
                            .hint_text("sk-…")
                            .desired_width(200.0),
                    );
                }
            });
            if guardar {
                match crate::config::clave::guardar(&self.clave_ia) {
                    Ok(()) => {
                        self.clave_ia.clear();
                        self.clave_ia_guardada = true;
                    }
                    Err(e) => self.avisar(ctx, format!("No se pudo guardar la clave: {e}"), true),
                }
            }
            if borrar {
                match crate::config::clave::borrar() {
                    Ok(()) => self.clave_ia_guardada = false,
                    Err(e) => self.avisar(ctx, format!("No se pudo borrar la clave: {e}"), true),
                }
            }
            if probar {
                self.resultado_prueba_ia = None;
                match self.config.cliente_ia() {
                    Ok(c) => self.prueba_ia = Some(crate::trabajos::probar_ia(ctx, c)),
                    Err(e) => self.resultado_prueba_ia = Some(Err(e)),
                }
            }
            if self.prueba_ia.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tema::texto("Probando…", 12.5, TENUE));
                });
            } else if let Some(r) = &self.resultado_prueba_ia {
                let (texto, color) = match r {
                    Ok(()) => ("Responde correctamente.".to_owned(), tema::EXITO),
                    Err(e) => (e.clone(), tema::ERROR),
                };
                ui.label(tema::texto(texto, 12.5, color));
            }
        });
        ui.add_space(20.0);
        cambio
    }
}

fn proximamente(ui: &mut Ui, icono: Icono, titulo: &str, texto: &str) {
    componentes::tarjeta().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(icono.imagen(PRIMARIO, 22.0));
            ui.label(tema::negrita(titulo, 16.0, TEXTO));
            componentes::pastilla(ui, "Próximamente", PRIMARIO, tema::PRIMARIO_CLARO);
        });
        ui.add_space(6.0);
        ui.label(tema::texto(texto, 13.5, TENUE));
    });
}

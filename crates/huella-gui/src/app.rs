//! Estado de la aplicación, barra lateral y atención de los trabajos en segundo plano.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Sense, Ui, Vec2};
use huella_corpus::{Estado, Evento};
use huella_reporte::Proyecto;
use huella_reporte::calibracion::Estimacion;
use huella_reporte::revision::Revision;
use huella_texto::Documento;

use crate::componentes;
use crate::config::{self, Config, Reciente};
use crate::iconos::Icono;
use crate::reporte::Reporte;
use crate::tema::{self, LATERAL, LATERAL_ACTIVO, LATERAL_TENUE, LATERAL_TEXTO};
use crate::trabajos::{
    self, Cosecha, EstadoCorpus, Etapa, MsgAgregar, MsgAnalisis, MsgCosecha, Trabajo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pantalla {
    Analizar,
    Reporte,
    Corpus,
    Ia,
    Ajustes,
}

/// Documento elegido para analizar.
pub struct Cargado {
    pub ruta: PathBuf,
    pub documento: Documento,
    /// Párrafos reescritos desde un reporte anterior (el documento ya los incluye).
    pub revision: Option<Revision>,
}

/// Lo que va pasando en la cosecha en curso.
#[derive(Debug, Default)]
pub struct ProgresoCosecha {
    pub paginas: usize,
    pub registros_nuevos: usize,
    pub procesados: usize,
    pub indexados: usize,
    pub ultimo: String,
    pub repositorio: Option<&'static str>,
    pub en_pausa: bool,
    pub terminados: Vec<&'static str>,
}

pub struct App {
    pub pantalla: Pantalla,
    pub config: Config,
    pub cargado: Option<Cargado>,
    pub lectura: Option<(PathBuf, Trabajo<Result<Documento, String>>)>,
    pub analisis: Option<Trabajo<MsgAnalisis>>,
    pub etapa: Option<Etapa>,
    pub reporte: Option<Reporte>,
    pub apertura: Option<Trabajo<Result<Proyecto, String>>>,
    /// Archivo `.huella` que se está abriendo.
    ruta_apertura: Option<PathBuf>,
    /// Archivo del que vino el reporte abierto (si se abrió un `.huella`); los cambios, como
    /// la respuesta del asistente, se guardan ahí.
    pub ruta_reporte: Option<PathBuf>,
    pub corpus: Option<EstadoCorpus>,
    pub resumen: Option<Trabajo<Result<EstadoCorpus, String>>>,
    pub resumen_pedido: f64,
    pub cosecha: Option<Cosecha>,
    pub progreso: ProgresoCosecha,
    pub agregado: Option<Trabajo<MsgAgregar>>,
    pub progreso_agregar: (usize, usize),
    /// Cómo va la búsqueda web del análisis en curso.
    pub detalle_web: Option<String>,
    pub prueba_web: Option<Trabajo<Result<usize, String>>>,
    pub resultado_prueba_web: Option<Result<usize, String>>,
    /// Clave que se está escribiendo en Ajustes (se borra al guardarla en el llavero).
    pub clave_ia: String,
    pub clave_ia_guardada: bool,
    pub prueba_ia: Option<Trabajo<Result<(), String>>>,
    pub resultado_prueba_ia: Option<Result<(), String>>,
    pub envio_asistente: Option<crate::asistente::EnvioPreparado>,
    pub trabajo_asistente: Option<Trabajo<crate::trabajos::MsgAsistente>>,
    /// Consultas hechas y total mientras el asistente trabaja.
    pub avance_asistente: Option<(usize, usize)>,
    pub estimacion: Option<Estimacion>,
    aviso: Option<(String, bool, f64)>,
    /// Solo para desarrollo: `HUELLA_CAPTURA=ruta.ppm` guarda la ventana y cierra la app.
    captura: Option<(PathBuf, u32)>,
}

/// Dónde guarda `huella calibrar --guardar` la diferencia con Turnitin.
fn ruta_estimacion() -> PathBuf {
    std::env::var_os("HUELLA_CALIBRACION").map_or_else(
        || {
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("huella")
                .join("calibracion.json")
        },
        PathBuf::from,
    )
}

pub fn ahora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "hace 5 min", "hace 3 h", "hace 2 días".
pub fn hace(segundos: u64) -> String {
    let d = ahora().saturating_sub(segundos);
    match d {
        0..60 => "recién".to_owned(),
        60..3600 => format!("hace {} min", d / 60),
        3600..86_400 => format!("hace {} h", d / 3600),
        86_400..172_800 => "ayer".to_owned(),
        _ => format!("hace {} días", d / 86_400),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        tema::aplicar(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut config = Config::cargar();
        config.limpiar_recientes();
        let mut app = Self {
            pantalla: Pantalla::Analizar,
            config,
            cargado: None,
            lectura: None,
            analisis: None,
            etapa: None,
            reporte: None,
            apertura: None,
            ruta_apertura: None,
            ruta_reporte: None,
            corpus: None,
            resumen: None,
            resumen_pedido: f64::NEG_INFINITY,
            cosecha: None,
            progreso: ProgresoCosecha::default(),
            agregado: None,
            progreso_agregar: (0, 0),
            detalle_web: None,
            prueba_web: None,
            resultado_prueba_web: None,
            clave_ia: String::new(),
            clave_ia_guardada: crate::config::clave::leer().is_some(),
            prueba_ia: None,
            resultado_prueba_ia: None,
            envio_asistente: None,
            trabajo_asistente: None,
            avance_asistente: None,
            estimacion: Estimacion::leer(&ruta_estimacion()),
            aviso: None,
            captura: std::env::var_os("HUELLA_CAPTURA").map(|r| (PathBuf::from(r), 0)),
        };
        app.pantalla = match std::env::var("HUELLA_PANTALLA").as_deref() {
            Ok("reporte") => Pantalla::Reporte,
            Ok("corpus") => Pantalla::Corpus,
            Ok("ia") => Pantalla::Ia,
            Ok("ajustes") => Pantalla::Ajustes,
            _ => Pantalla::Analizar,
        };
        app.pedir_resumen(&cc.egui_ctx);
        app
    }

    pub fn avisar(&mut self, ctx: &egui::Context, texto: impl Into<String>, error: bool) {
        let hasta = ctx.input(|i| i.time) + if error { 8.0 } else { 4.0 };
        self.aviso = Some((texto.into(), error, hasta));
    }

    pub fn guardar_config(&mut self, ctx: &egui::Context) {
        if let Err(e) = self.config.guardar() {
            self.avisar(
                ctx,
                format!("No se pudo guardar la configuración: {e}"),
                true,
            );
        }
    }

    pub fn pedir_resumen(&mut self, ctx: &egui::Context) {
        if self.resumen.is_none() {
            self.resumen = Some(trabajos::resumir(ctx, self.config.ruta_corpus()));
            self.resumen_pedido = ctx.input(|i| i.time);
        }
    }

    // -----------------------------------------------------------------------------------
    // Acciones

    /// Abre un documento para analizar o un `.huella` para ver su reporte.
    pub fn abrir_archivo(&mut self, ctx: &egui::Context, ruta: PathBuf) {
        let es_proyecto = ruta
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("huella"));
        if es_proyecto {
            self.ruta_apertura = Some(ruta.clone());
            self.apertura = Some(trabajos::abrir_proyecto(ctx, ruta));
        } else {
            self.pantalla = Pantalla::Analizar;
            self.cargado = None;
            self.etapa = None;
            self.lectura = Some((ruta.clone(), trabajos::leer(ctx, ruta)));
        }
    }

    pub fn elegir_archivo(&mut self, ctx: &egui::Context) {
        if let Some(ruta) = rfd::FileDialog::new()
            .add_filter("Documentos", &["docx", "pdf", "txt"])
            .add_filter("Análisis guardado", &["huella"])
            .pick_file()
        {
            self.abrir_archivo(ctx, ruta);
        }
    }

    pub fn elegir_huella(&mut self, ctx: &egui::Context) {
        if let Some(ruta) = rfd::FileDialog::new()
            .add_filter("Análisis guardado", &["huella"])
            .pick_file()
        {
            self.abrir_archivo(ctx, ruta);
        }
    }

    /// Guarda solo el análisis en la carpeta de datos y lo agrega a los recientes.
    pub fn guardar_reciente(&mut self, ctx: &egui::Context, proyecto: &Proyecto) {
        let carpeta = config::carpeta_analisis();
        let base = Path::new(&proyecto.manifest.archivo)
            .file_stem()
            .map_or_else(
                || "analisis".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
        let ruta = carpeta.join(format!("{}-{base}.huella", proyecto.manifest.creado));
        let r = std::fs::create_dir_all(&carpeta)
            .map_err(|e| e.to_string())
            .and_then(|()| huella_reporte::guardar(proyecto, &ruta).map_err(|e| e.to_string()));
        match r {
            Ok(()) => {
                self.config.agregar_reciente(Reciente {
                    ruta,
                    nombre: base,
                    indice: proyecto.resultado().porcentaje(),
                    creado: proyecto.manifest.creado,
                });
                self.guardar_config(ctx);
            }
            Err(e) => {
                self.avisar(ctx, format!("No se pudo guardar el análisis: {e}"), true);
            }
        }
    }

    /// Guarda el reporte abierto donde corresponde: en su `.huella` si se abrió de un
    /// archivo, o en los recientes si salió de un análisis.
    pub fn guardar_reporte(&mut self, ctx: &egui::Context) {
        let Some(p) = self.reporte.as_ref().map(|r| r.proyecto.clone()) else {
            return;
        };
        match self.ruta_reporte.clone() {
            Some(ruta) => {
                if let Err(e) = huella_reporte::guardar(&p, &ruta) {
                    self.avisar(ctx, format!("No se pudo guardar el análisis: {e}"), true);
                }
            }
            None => self.guardar_reciente(ctx, &p),
        }
    }

    /// Vuelve a analizar el documento del reporte con los párrafos reescritos.
    pub fn reanalizar(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.reporte else { return };
        let p = &r.proyecto;
        let ruta = p
            .revision
            .original
            .clone()
            .unwrap_or_else(|| PathBuf::from(&p.manifest.archivo));
        self.cargado = Some(Cargado {
            ruta,
            documento: p.revision.documento(&p.documento),
            revision: Some(p.revision.clone()),
        });
        self.pantalla = Pantalla::Analizar;
        self.lanzar_analisis(ctx);
    }

    // -----------------------------------------------------------------------------------
    // Trabajos

    fn atender(&mut self, ctx: &egui::Context) {
        // Archivos soltados sobre la ventana.
        let soltados: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(ruta) = soltados.into_iter().next() {
            self.abrir_archivo(ctx, ruta);
        }

        if let Some((ruta, msgs)) = self.lectura.as_ref().map(|(r, t)| (r.clone(), t.recibir())) {
            match msgs {
                None => self.lectura = None,
                Some(msgs) => {
                    for m in msgs {
                        match m {
                            Ok(documento) => {
                                self.cargado = Some(Cargado {
                                    ruta: ruta.clone(),
                                    documento,
                                    revision: None,
                                });
                            }
                            Err(e) => {
                                self.avisar(
                                    ctx,
                                    format!("No se pudo leer el documento: {e}"),
                                    true,
                                );
                            }
                        }
                        self.lectura = None;
                    }
                }
            }
        }

        if let Some(t) = &self.apertura {
            match t.recibir() {
                None => self.apertura = None,
                Some(msgs) => {
                    for m in msgs {
                        match m {
                            Ok(p) => {
                                self.reporte = Some(Reporte::new(p));
                                self.ruta_reporte = self.ruta_apertura.take();
                                // Con HUELLA_PANTALLA (solo para capturas) se queda en esa.
                                if std::env::var_os("HUELLA_PANTALLA").is_none() {
                                    self.pantalla = Pantalla::Reporte;
                                }
                            }
                            Err(e) => self.avisar(ctx, format!("No se pudo abrir: {e}"), true),
                        }
                        self.apertura = None;
                    }
                }
            }
        }

        if let Some(t) = &self.analisis {
            let msgs = t.recibir();
            let terminado = msgs.is_none();
            for m in msgs.unwrap_or_default() {
                match m {
                    MsgAnalisis::Etapa(e) => self.etapa = Some(e),
                    MsgAnalisis::Web(t) => self.detalle_web = Some(t),
                    MsgAnalisis::Aviso(t) => self.avisar(ctx, t, true),
                    MsgAnalisis::Listo(p) => {
                        self.guardar_reciente(ctx, &p);
                        self.reporte = Some(Reporte::new(*p));
                        self.ruta_reporte = None;
                        self.pantalla = Pantalla::Reporte;
                        self.etapa = None;
                        self.analisis = None;
                        return;
                    }
                    MsgAnalisis::Error(e) => {
                        self.avisar(ctx, e, true);
                        self.etapa = None;
                        self.analisis = None;
                        return;
                    }
                }
            }
            if terminado {
                self.analisis = None;
                self.etapa = None;
            }
        }

        if let Some(t) = &self.resumen
            && let Some(msgs) = t.recibir()
        {
            let llego = !msgs.is_empty();
            for m in msgs {
                self.corpus = m.ok();
            }
            if llego {
                self.resumen = None;
            }
        }

        self.atender_cosecha(ctx);

        self.atender_asistente(ctx);
        if let Some(t) = &self.prueba_ia
            && let Some(msgs) = t.recibir()
        {
            let llego = !msgs.is_empty();
            for m in msgs {
                self.resultado_prueba_ia = Some(m);
            }
            if llego {
                self.prueba_ia = None;
            }
        }
        if let Some(t) = &self.prueba_web
            && let Some(msgs) = t.recibir()
        {
            let llego = !msgs.is_empty();
            for m in msgs {
                self.resultado_prueba_web = Some(m);
            }
            if llego {
                self.prueba_web = None;
            }
        }

        if let Some(t) = &self.agregado {
            let msgs = t.recibir();
            let terminado = msgs.is_none();
            for m in msgs.unwrap_or_default() {
                match m {
                    MsgAgregar::Progreso { hechos, total } => {
                        self.progreso_agregar = (hechos, total);
                    }
                    MsgAgregar::Fin(r) => {
                        match r {
                            Ok((n, rep)) => self.avisar(
                                ctx,
                                format!("{n} documentos agregados al corpus ({rep} ya estaban)."),
                                false,
                            ),
                            Err(e) => self.avisar(ctx, format!("No se pudo agregar: {e}"), true),
                        }
                        self.agregado = None;
                        self.pedir_resumen(ctx);
                        return;
                    }
                }
            }
            if terminado {
                self.agregado = None;
            }
        }
    }

    fn atender_cosecha(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.cosecha else { return };
        let msgs = c.trabajo.recibir();
        let terminado = msgs.is_none();
        let mut fin = None;
        for m in msgs.unwrap_or_default() {
            match m {
                MsgCosecha::Evento(e) => {
                    let p = &mut self.progreso;
                    match e {
                        Evento::Pagina {
                            repositorio,
                            nuevos,
                            ..
                        } => {
                            p.paginas += 1;
                            p.registros_nuevos += nuevos;
                            p.repositorio = Some(repositorio);
                        }
                        Evento::FinRepositorio { repositorio, .. } => {
                            p.terminados.push(repositorio);
                        }
                        Evento::Registro { estado, titulo, .. } => {
                            p.procesados += 1;
                            if estado == Estado::Indexado {
                                p.indexados += 1;
                            }
                            p.ultimo = titulo;
                        }
                        Evento::Pausa(b) => p.en_pausa = b,
                    }
                }
                MsgCosecha::Fin(r) => fin = Some(r),
            }
        }
        if let Some(r) = fin {
            match r {
                Ok(()) => self.avisar(
                    ctx,
                    format!(
                        "Cosecha detenida: {} documentos nuevos en esta sesión.",
                        self.progreso.indexados
                    ),
                    false,
                ),
                Err(e) => self.avisar(ctx, format!("La cosecha se detuvo: {e}"), true),
            }
            self.cosecha = None;
            self.resumen = None;
            self.pedir_resumen(ctx);
        } else if terminado {
            self.cosecha = None;
        } else {
            let t = ctx.input(|i| i.time);
            if t - self.resumen_pedido > 5.0 {
                self.pedir_resumen(ctx);
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
    }

    // -----------------------------------------------------------------------------------
    // Dibujo

    fn lateral(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            ui.painter().rect_filled(rect, 9, tema::PRIMARIO);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "H",
                tema::fuerte(18.0),
                Color32::WHITE,
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(tema::negrita("Huella", 17.0, Color32::WHITE));
                ui.label(tema::texto("Verificador de similitud", 12.0, LATERAL_TENUE));
            });
        });
        ui.add_space(26.0);
        for (p, icono, texto) in [
            (Pantalla::Analizar, Icono::Buscar, "Analizar"),
            (Pantalla::Reporte, Icono::Reporte, "Reporte"),
            (Pantalla::Corpus, Icono::Corpus, "Corpus"),
            (Pantalla::Ia, Icono::Ia, "Asistente IA"),
            (Pantalla::Ajustes, Icono::Ajustes, "Ajustes"),
        ] {
            if item_lateral(ui, icono, texto, self.pantalla == p).clicked() {
                self.pantalla = p;
                if p == Pantalla::Corpus {
                    self.pedir_resumen(&ctx);
                }
            }
            ui.add_space(2.0);
        }

        ui.add_space(22.0);
        ui.label(
            RichText::new("RECIENTES")
                .font(tema::fuerte(11.0))
                .color(LATERAL_TENUE),
        );
        ui.add_space(4.0);
        let mut abrir = None;
        for r in &self.config.recientes {
            let resp = ui
                .horizontal(|ui| {
                    ui.add(Icono::Proyecto.imagen(LATERAL_TENUE, 18.0));
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(
                            egui::Label::new(tema::texto(&r.nombre, 13.5, LATERAL_TEXTO))
                                .truncate(),
                        );
                        ui.label(tema::texto(
                            format!("{} · {}", componentes::porcentaje(r.indice), hace(r.creado)),
                            11.5,
                            LATERAL_TENUE,
                        ));
                    });
                })
                .response;
            let resp = ui
                .interact(resp.rect, resp.id.with("reciente"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(r.ruta.display().to_string());
            if resp.clicked() {
                abrir = Some(r.ruta.clone());
            }
            ui.add_space(4.0);
        }
        if let Some(r) = abrir {
            self.abrir_archivo(&ctx, r);
        }
        ui.add_space(2.0);
        if componentes::enlace(
            ui,
            "Abrir archivo .huella…",
            Some(Icono::Carpeta),
            tema::LILA,
        )
        .clicked()
        {
            self.elegir_huella(&ctx);
        }

        // La tarjeta de estado va abajo de todo.
        let resto = ui.available_height() - 78.0;
        if resto > 0.0 {
            ui.add_space(resto);
        }
        self.estado_corpus(ui);
    }

    fn estado_corpus(&self, ui: &mut Ui) {
        Frame::new()
            .fill(tema::LATERAL_TARJETA)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.contenido_estado(ui);
            });
    }

    fn contenido_estado(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.0;
        let (titulo, color, detalle) = match (&self.cosecha, &self.corpus) {
            (Some(_), _) => (
                "Actualizando corpus",
                tema::LILA,
                format!("{} documentos nuevos", self.progreso.indexados),
            ),
            (None, Some(c)) => (
                "Corpus listo",
                tema::EXITO_VIVO,
                format!(
                    "{} documentos · {}",
                    componentes::miles(c.resumen.documentos),
                    componentes::tamano(c.resumen.bytes)
                ),
            ),
            (None, None) => (
                "Sin corpus",
                tema::AVISO_CLARO,
                "Ármalo en la sección Corpus".to_owned(),
            ),
        };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color);
            ui.label(tema::negrita(titulo, 13.0, Color32::WHITE));
        });
        ui.label(tema::texto(detalle, 12.0, LATERAL_TENUE));
    }

    fn dibujar_aviso(&mut self, ctx: &egui::Context) {
        let Some((texto, error, hasta)) = &self.aviso else {
            return;
        };
        let t = ctx.input(|i| i.time);
        if t > *hasta {
            self.aviso = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        let (color, fondo) = if *error {
            (tema::ERROR, tema::ERROR_CLARO)
        } else {
            (tema::EXITO, tema::EXITO_CLARO)
        };
        let mut cerrar = false;
        egui::Area::new(egui::Id::unique("aviso"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-24.0, -24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(fondo)
                    .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.4)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_max_width(460.0);
                        ui.horizontal(|ui| {
                            let icono = if *error { Icono::Alerta } else { Icono::Check };
                            ui.add(icono.imagen(color, 18.0));
                            ui.label(tema::texto(texto.as_str(), 14.0, color));
                            if ui
                                .add(
                                    egui::Label::new(tema::negrita("×", 16.0, color))
                                        .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                cerrar = true;
                            }
                        });
                    });
            });
        if cerrar {
            self.aviso = None;
        }
    }
}

impl App {
    /// Espera a que no haya trabajos en curso y unos cuadros más, guarda la ventana como PPM
    /// y cierra.
    fn capturar(&mut self, ctx: &egui::Context) {
        let ocupado = self.lectura.is_some()
            || self.analisis.is_some()
            || self.apertura.is_some()
            || self.resumen.is_some()
            || self.trabajo_asistente.is_some()
            || self.prueba_web.is_some()
            || self.prueba_ia.is_some();
        let Some((ruta, cuadros)) = &mut self.captura else {
            return;
        };
        if ocupado {
            ctx.request_repaint();
            return;
        }
        *cuadros += 1;
        if *cuadros == 20 {
            let ruta = ruta.clone();
            let c = ctx.clone();
            ctx.request_screenshot(move |imagen| {
                let [ancho, alto] = imagen.resolution();
                let mut datos = format!("P6\n{ancho} {alto}\n255\n").into_bytes();
                for p in imagen.pixels() {
                    datos.extend_from_slice(&[p.r(), p.g(), p.b()]);
                }
                if let Err(e) = std::fs::write(&ruta, datos) {
                    eprintln!("huella: no se pudo guardar la captura: {e}");
                }
                c.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
        ctx.request_repaint();
    }
}

fn item_lateral(ui: &mut Ui, icono: Icono, texto: &str, activo: bool) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fondo = if activo {
        LATERAL_ACTIVO
    } else if resp.hovered() {
        tema::LATERAL_TARJETA
    } else {
        LATERAL
    };
    ui.painter().rect_filled(rect, 9, fondo);
    let color = if activo {
        Color32::WHITE
    } else {
        LATERAL_TEXTO
    };
    let r_icono = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 14.0, rect.center().y - 10.0),
        Vec2::splat(20.0),
    );
    icono.imagen(color, 20.0).paint_at(ui, r_icono);
    let fuente = if activo {
        tema::fuerte(15.0)
    } else {
        tema::fuente(15.0)
    };
    ui.painter().text(
        egui::pos2(rect.left() + 46.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        texto,
        fuente,
        color,
    );
    resp
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.atender(&ctx);
        egui::Panel::left("lateral")
            .exact_size(244.0)
            .resizable(false)
            .frame(Frame::new().fill(LATERAL).inner_margin(Margin::same(22)))
            .show(ui, |ui| self.lateral(ui));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(tema::FONDO).inner_margin(Margin {
                left: 40,
                right: 40,
                top: 32,
                bottom: 24,
            }))
            .show(ui, |ui| match self.pantalla {
                Pantalla::Reporte => self.pantalla_reporte(ui),
                p => {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // Un poco de aire para que la barra no tape el borde de las tarjetas.
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 1,
                                    right: 12,
                                    top: 0,
                                    bottom: 8,
                                })
                                .show(ui, |ui| match p {
                                    Pantalla::Analizar => self.pantalla_analizar(ui),
                                    Pantalla::Corpus => self.pantalla_corpus(ui),
                                    Pantalla::Ia => self.pantalla_ia(ui),
                                    Pantalla::Ajustes => self.pantalla_ajustes(ui),
                                    Pantalla::Reporte => {}
                                });
                        });
                }
            });
        self.dibujar_aviso(&ctx);
        self.capturar(&ctx);
    }

    fn on_exit(&mut self) {
        if let Some(c) = &self.cosecha {
            c.detener();
        }
    }
}

//! Íconos SVG del diseño (`assets/iconos/`), teñidos al dibujarlos.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use egui::{Color32, Image, Vec2};

/// Todos los íconos del diseño, aunque alguna pantalla aún no los use.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icono {
    Abajo,
    Ajustes,
    Alerta,
    Buscar,
    Carpeta,
    Check,
    Corpus,
    Descargar,
    Documento,
    Escudo,
    Externo,
    Flecha,
    Historial,
    Html,
    Ia,
    Info,
    Llave,
    Ojo,
    Parafrasis,
    Pausa,
    Pdf,
    Proyecto,
    Reporte,
    Subir,
    Web,
}

macro_rules! svg {
    ($n:literal) => {
        (
            $n,
            include_bytes!(concat!("../../../assets/iconos/", $n, ".svg")),
        )
    };
}

impl Icono {
    fn archivo(self) -> (&'static str, &'static [u8]) {
        match self {
            Icono::Abajo => svg!("abajo"),
            Icono::Ajustes => svg!("ajustes"),
            Icono::Alerta => svg!("alerta"),
            Icono::Buscar => svg!("buscar"),
            Icono::Carpeta => svg!("carpeta"),
            Icono::Check => svg!("check"),
            Icono::Corpus => svg!("corpus"),
            Icono::Descargar => svg!("descargar"),
            Icono::Documento => svg!("documento"),
            Icono::Escudo => svg!("escudo"),
            Icono::Externo => svg!("externo"),
            Icono::Flecha => svg!("flecha"),
            Icono::Historial => svg!("historial"),
            Icono::Html => svg!("html"),
            Icono::Ia => svg!("ia"),
            Icono::Info => svg!("info"),
            Icono::Llave => svg!("llave"),
            Icono::Ojo => svg!("ojo"),
            Icono::Parafrasis => svg!("parafrasis"),
            Icono::Pausa => svg!("pausa"),
            Icono::Pdf => svg!("pdf"),
            Icono::Proyecto => svg!("proyecto"),
            Icono::Reporte => svg!("reporte"),
            Icono::Subir => svg!("subir"),
            Icono::Web => svg!("web"),
        }
    }

    /// El ícono en blanco: el tinte de egui multiplica, así que se parte de blanco.
    fn blanco(self) -> (&'static str, Arc<[u8]>) {
        static CACHE: OnceLock<Mutex<HashMap<Icono, Arc<[u8]>>>> = OnceLock::new();
        let (nombre, bytes) = self.archivo();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut cache = cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let datos = cache
            .entry(self)
            .or_insert_with(|| {
                String::from_utf8_lossy(bytes)
                    .replace("#1B2033", "#FFFFFF")
                    .into_bytes()
                    .into()
            })
            .clone();
        (nombre, datos)
    }

    pub fn imagen(self, color: Color32, tamano: f32) -> Image<'static> {
        let (nombre, datos) = self.blanco();
        Image::from_bytes(
            format!("bytes://icono/{nombre}.svg"),
            egui::load::Bytes::Shared(datos),
        )
        .tint(color)
        .fit_to_exact_size(Vec2::splat(tamano))
    }
}

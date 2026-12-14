//! Configuración de la aplicación (`gui.toml` en la carpeta de configuración del usuario) y
//! análisis recientes.

use std::path::{Path, PathBuf};

use huella_motor::{Configuracion, Exclusiones};
use serde::{Deserialize, Serialize};

/// Un análisis guardado que se muestra en la barra lateral.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reciente {
    pub ruta: PathBuf,
    pub nombre: String,
    pub indice: f64,
    /// Segundos desde 1970.
    pub creado: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub k: usize,
    pub w: usize,
    pub hueco: usize,
    /// Fuentes candidatas del corpus que se comparan en detalle.
    pub max_fuentes: usize,
    /// Archivo del corpus; vacío: el de siempre.
    pub corpus: Option<PathBuf>,
    pub excluir_citas: bool,
    pub excluir_bibliografia: bool,
    pub excluir_caratula: bool,
    pub min_palabras: usize,
    pub usar_corpus: bool,
    /// Carpeta con fuentes propias para comparar además del corpus.
    pub carpeta_fuentes: Option<PathBuf>,
    /// Buscar también en la web (con SearXNG).
    pub usar_web: bool,
    /// Dirección de la instancia de SearXNG.
    pub searxng: String,
    pub max_frases: usize,
    pub max_paginas: usize,
    /// Buscar paráfrasis con el modelo de lenguaje.
    pub usar_parafrasis: bool,
    /// API compatible con OpenAI. La clave no va aquí: va en el llavero del sistema.
    pub ia_url: String,
    pub ia_modelo: String,
    pub recientes: Vec<Reciente>,
}

impl Default for Config {
    fn default() -> Self {
        let motor = Configuracion::default();
        let recomendadas = Exclusiones::recomendadas();
        let web = huella_web::Opciones::default();
        Self {
            k: motor.k,
            w: motor.w,
            hueco: motor.hueco,
            max_fuentes: 300,
            corpus: None,
            excluir_citas: recomendadas.citas,
            excluir_bibliografia: recomendadas.bibliografia,
            excluir_caratula: false,
            min_palabras: recomendadas.min_palabras,
            usar_corpus: true,
            carpeta_fuentes: None,
            usar_web: false,
            searxng: web.searxng,
            max_frases: web.max_frases,
            max_paginas: web.max_paginas,
            usar_parafrasis: false,
            ia_url: huella_ia::cliente::URL_DEEPSEEK.to_owned(),
            ia_modelo: huella_ia::cliente::MODELO_DEEPSEEK.to_owned(),
            recientes: Vec::new(),
        }
    }
}

/// Carpeta de configuración de Huella.
fn carpeta_config() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("huella")
}

/// Carpeta donde se guardan solos los análisis (`.huella`).
pub fn carpeta_analisis() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("huella")
        .join("analisis")
}

impl Config {
    fn ruta() -> PathBuf {
        std::env::var_os("HUELLA_GUI_CONFIG")
            .map_or_else(|| carpeta_config().join("gui.toml"), PathBuf::from)
    }

    pub fn cargar() -> Self {
        std::fs::read_to_string(Self::ruta())
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn guardar(&self) -> Result<(), String> {
        let ruta = Self::ruta();
        if let Some(c) = ruta.parent() {
            std::fs::create_dir_all(c).map_err(|e| e.to_string())?;
        }
        let texto = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&ruta, texto).map_err(|e| format!("{}: {e}", ruta.display()))
    }

    pub fn ruta_corpus(&self) -> PathBuf {
        self.corpus
            .clone()
            .unwrap_or_else(huella_corpus::ruta_por_defecto)
    }

    pub fn motor(&self) -> Configuracion {
        Configuracion {
            k: self.k.clamp(2, 20),
            w: self.w.clamp(1, 20),
            hueco: self.hueco.min(20),
            ..Configuracion::default()
        }
    }

    /// Opciones de la búsqueda web, si está activada.
    pub fn web(&self) -> Option<huella_web::Opciones> {
        self.usar_web.then(|| huella_web::Opciones {
            searxng: self.searxng.clone(),
            max_frases: self.max_frases.clamp(1, 200),
            max_paginas: self.max_paginas.clamp(1, 100),
            ..huella_web::Opciones::default()
        })
    }

    /// Cliente del modelo de lenguaje, con la clave del llavero (o de `DEEPSEEK_API_KEY`).
    pub fn cliente_ia(&self) -> Result<huella_ia::Cliente, String> {
        let clave = clave::leer()
            .or_else(|| std::env::var("DEEPSEEK_API_KEY").ok())
            .unwrap_or_default();
        huella_ia::Cliente::new(&self.ia_url, &self.ia_modelo, &clave).map_err(|e| e.to_string())
    }

    pub fn exclusiones(&self) -> Exclusiones {
        Exclusiones {
            citas: self.excluir_citas,
            bibliografia: self.excluir_bibliografia,
            caratula: self.excluir_caratula,
            min_palabras: self.min_palabras,
            ..Exclusiones::default()
        }
    }

    /// Pone un análisis al principio de los recientes (sin repetir y como mucho 8).
    pub fn agregar_reciente(&mut self, r: Reciente) {
        self.recientes.retain(|x| x.ruta != r.ruta);
        self.recientes.insert(0, r);
        self.recientes.truncate(8);
    }

    /// Quita los recientes cuyo archivo ya no existe.
    pub fn limpiar_recientes(&mut self) {
        self.recientes.retain(|r| Path::new(&r.ruta).exists());
    }
}

/// Clave de la API en el llavero del sistema (Secret Service, Llavero de macOS o el
/// Administrador de credenciales de Windows). Nunca se escribe en un archivo.
pub mod clave {
    const SERVICIO: &str = "huella";
    const USUARIO: &str = "api-ia";

    fn entrada() -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICIO, USUARIO).ok()
    }

    pub fn leer() -> Option<String> {
        entrada()?
            .get_password()
            .ok()
            .filter(|c| !c.trim().is_empty())
    }

    pub fn guardar(clave: &str) -> Result<(), String> {
        let e = entrada().ok_or("no hay llavero del sistema")?;
        e.set_password(clave.trim()).map_err(|e| e.to_string())
    }

    pub fn borrar() -> Result<(), String> {
        let e = entrada().ok_or("no hay llavero del sistema")?;
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

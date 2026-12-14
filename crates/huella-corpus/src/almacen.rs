//! Base SQLite del corpus.
//!
//! - `registros`: metadatos cosechados y estado de su descarga.
//! - `documentos`: textos indexados (uno por contenido distinto), comprimidos con zstd.
//! - `huellas`: índice invertido `hash → documento` con las huellas del winnowing, en
//!   segmentos ordenados (ver abajo).
//! - `repositorios`: hasta dónde se cosechó cada uno, para reanudar.
//! - `meta`: versión del esquema, parámetros del motor, contadores y la pausa.
//!
//! ## Índice por segmentos
//!
//! Insertar las ~8 000 huellas de una tesis directo en un árbol B ordenado por hash toca
//! miles de páginas al azar por documento: la base se reescribe entera muchas veces (y en
//! sistemas de archivos con copia en escritura, como btrfs, aún más). En cambio:
//!
//! 1. Cada documento nuevo guarda sus huellas como un solo blob en `huellas_nuevas`.
//! 2. Cada [`CONSOLIDAR`] documentos, las huellas pendientes se ordenan y se escriben como un
//!    segmento nuevo al final de `huellas` (clave `segmento, hash, documento`): escritura
//!    secuencial.
//! 3. Con más de [`MAX_SEGMENTOS`] segmentos se fusionan los más chicos en uno.
//!
//! La búsqueda consulta cada segmento y los blobs pendientes.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use huella_motor::{
    Configuracion, Corpus, MetaFuente, TipoFuente, huellas_de_documento, huellas_de_fuente,
};
use huella_texto::Documento;
use rusqlite::{Connection, OptionalExtension, params};

use crate::fuentes::Registro;
use crate::repositorios::Repositorio;
use crate::{Error, Result};

const ESQUEMA: i64 = 2;
/// Documentos pendientes que se consolidan en un segmento.
pub const CONSOLIDAR: i64 = 1000;
/// Segmentos antes de fusionar los más chicos.
pub const MAX_SEGMENTOS: usize = 16;
/// Segmentos que se fusionan de una vez.
const FUSIONAR: usize = 8;
/// Intentos de descarga antes de dejar un registro con error.
pub(crate) const MAX_INTENTOS: i64 = 3;
/// Mínimo de huellas compartidas para que una fuente sea candidata.
const MIN_HUELLAS: i64 = 2;
/// Una huella en más documentos que estos es una frase de fórmula.
const FRECUENTE: usize = 200;
/// Documentos que cuenta una huella de fórmula.
const DE_FRECUENTE: usize = 3;

/// Estado de un registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Estado {
    /// Falta buscar y descargar el PDF.
    Pendiente,
    /// Lo está procesando una cosecha (si se cortó, vuelve a pendiente al reanudar).
    EnCurso,
    /// Texto extraído e indexado.
    Indexado,
    /// El mismo texto ya estaba (por ejemplo, la tesis en ALICIA y en su universidad).
    Duplicado,
    /// No se encontró un PDF de acceso abierto.
    SinPdf,
    /// `robots.txt` no lo permite o el sitio pide verificar que no es un robot.
    Bloqueado,
    /// PDF escaneado, demasiado corto o que no se pudo leer.
    Descartado,
    /// Falló la descarga varias veces.
    Error,
}

impl Estado {
    pub const TODOS: [Estado; 8] = [
        Estado::Pendiente,
        Estado::EnCurso,
        Estado::Indexado,
        Estado::Duplicado,
        Estado::SinPdf,
        Estado::Bloqueado,
        Estado::Descartado,
        Estado::Error,
    ];

    fn codigo(self) -> i64 {
        match self {
            Estado::Pendiente => 0,
            Estado::EnCurso => 1,
            Estado::Indexado => 2,
            Estado::Duplicado => 3,
            Estado::SinPdf => 4,
            Estado::Bloqueado => 5,
            Estado::Descartado => 6,
            Estado::Error => 7,
        }
    }

    fn desde(codigo: i64) -> Self {
        Estado::TODOS
            .into_iter()
            .find(|e| e.codigo() == codigo)
            .unwrap_or(Estado::Error)
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Estado::Pendiente => "pendientes",
            Estado::EnCurso => "en curso",
            Estado::Indexado => "indexados",
            Estado::Duplicado => "duplicados",
            Estado::SinPdf => "sin PDF abierto",
            Estado::Bloqueado => "bloqueados",
            Estado::Descartado => "descartados",
            Estado::Error => "con error",
        }
    }
}

/// Resultado de agregar un texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agregado {
    Nuevo(i64),
    /// Ya había un documento con el mismo contenido.
    Duplicado(i64),
}

impl Agregado {
    pub fn id(self) -> i64 {
        match self {
            Agregado::Nuevo(id) | Agregado::Duplicado(id) => id,
        }
    }
}

/// Una fuente que comparte huellas con el documento analizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidato {
    pub documento: i64,
    pub huellas: usize,
}

/// Progreso de un repositorio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumenRepositorio {
    pub clave: String,
    pub registros: u64,
    pub indexados: u64,
    pub total_anunciado: Option<u64>,
    pub terminado: bool,
}

/// Una página web descargada antes (o que falló).
/// Palabras mínimas de una línea para entrar en el índice de párrafos.
pub const PALABRAS_PARRAFO: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginaWeb {
    pub documento: Option<i64>,
    pub error: Option<String>,
    /// Segundos desde 1970.
    pub fecha: i64,
}

/// Estado del corpus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resumen {
    pub documentos: u64,
    pub palabras: u64,
    pub huellas: u64,
    pub por_estado: Vec<(Estado, u64)>,
    pub repositorios: Vec<ResumenRepositorio>,
    pub pausado: bool,
    pub bytes: u64,
}

/// Datos de un registro para descargarlo.
#[derive(Debug, Clone)]
pub(crate) struct Pendiente {
    pub id: i64,
    pub titulo: String,
    pub autores: String,
    pub anio: Option<i32>,
    pub url_pagina: Option<String>,
    pub url_pdf: Option<String>,
    pub handle: Option<String>,
    pub tipo: TipoFuente,
}

/// Datos de un documento para guardarlo.
#[derive(Debug, Clone)]
pub struct MetaDocumento {
    pub titulo: String,
    pub autores: String,
    pub anio: Option<i32>,
    /// URL de la página o ruta del archivo.
    pub origen: String,
    pub tipo: TipoFuente,
}

/// El corpus en disco.
#[derive(Debug)]
pub struct Almacen {
    con: Mutex<Connection>,
    configuracion: Configuracion,
    /// Ruta del archivo, para abrir conexiones de lectura en paralelo (`None` en memoria).
    ruta: Option<std::path::PathBuf>,
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn tipo_a_texto(t: TipoFuente) -> &'static str {
    match t {
        TipoFuente::Repositorio => "repositorio",
        TipoFuente::Publicacion => "publicacion",
        TipoFuente::Internet => "internet",
        TipoFuente::Local => "local",
    }
}

fn tipo_desde(t: &str) -> TipoFuente {
    match t {
        "repositorio" => TipoFuente::Repositorio,
        "publicacion" => TipoFuente::Publicacion,
        "internet" => TipoFuente::Internet,
        _ => TipoFuente::Local,
    }
}

/// Hash del contenido: las palabras normalizadas, para que el mismo texto extraído de dos
/// PDF algo distintos se reconozca.
fn hash_contenido(texto: &str) -> String {
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    for t in huella_texto::tokenizar(texto) {
        h.update(t.texto.as_bytes());
        h.update(b" ");
    }
    format!("{:032x}", h.digest128())
}

type Cuentas = std::collections::HashMap<i64, usize>;

/// Dominio de una URL, en minúsculas y sin `www.`.
pub fn dominio(url: &str) -> Option<String> {
    let resto = url.split_once("://")?.1;
    let host = resto.split(['/', '?', '#']).next()?.split(':').next()?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

/// Filas que se escriben entre confirmaciones al fusionar segmentos.
const TANDA: usize = 1_000_000;
/// Filas que se leen de cada segmento por vez al fusionar.
const TRAMO: i64 = 50_000;

fn tabla(segmento: i64) -> String {
    format!("seg_{segmento}")
}

fn crear_tabla(segmento: i64) -> String {
    format!(
        "CREATE TABLE {} (
             hash INTEGER NOT NULL,
             documento INTEGER NOT NULL,
             PRIMARY KEY (hash, documento)
         ) WITHOUT ROWID;",
        tabla(segmento)
    )
}

fn insertar_en(segmento: i64) -> String {
    format!(
        "INSERT INTO {} (hash, documento) VALUES (?1, ?2)",
        tabla(segmento)
    )
}

/// Lee un segmento en orden por tramos, sin dejar una lectura abierta entre tramos.
struct Tramo {
    segmento: i64,
    filas: std::collections::VecDeque<(i64, i64)>,
    desde: Option<(i64, i64)>,
    fin: bool,
}

impl Tramo {
    fn new(segmento: i64) -> Self {
        Self {
            segmento,
            filas: std::collections::VecDeque::new(),
            desde: None,
            fin: false,
        }
    }

    fn siguiente(&mut self, con: &Connection) -> Result<Option<(i64, i64)>> {
        if self.filas.is_empty() && !self.fin {
            let t = tabla(self.segmento);
            let filas: Vec<(i64, i64)> = if let Some((h, d)) = self.desde {
                let mut q = con.prepare_cached(&format!(
                    "SELECT hash, documento FROM {t} WHERE (hash, documento) > (?1, ?2)
                     ORDER BY hash, documento LIMIT ?3"
                ))?;
                q.query_map(params![h, d, TRAMO], |f| Ok((f.get(0)?, f.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            } else {
                let mut q = con.prepare_cached(&format!(
                    "SELECT hash, documento FROM {t} ORDER BY hash, documento LIMIT ?1"
                ))?;
                q.query_map(params![TRAMO], |f| Ok((f.get(0)?, f.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            self.fin = i64::try_from(filas.len()).unwrap_or(0) < TRAMO;
            self.desde = filas.last().copied();
            self.filas.extend(filas);
        }
        Ok(self.filas.pop_front())
    }
}

/// Huellas compartidas por documento en los segmentos dados. Una huella que aparece en
/// más de [`FRECUENTE`] documentos de un segmento solo cuenta para los primeros.
fn contar_en_segmentos(con: &Connection, segmentos: &[i64], claves: &[i64]) -> Result<Cuentas> {
    let mut cuentas = Cuentas::new();
    let limite = i64::try_from(FRECUENTE + 1).unwrap_or(i64::MAX);
    let mut docs = Vec::with_capacity(FRECUENTE + 1);
    for segmento in segmentos {
        let mut buscar = con.prepare(&format!(
            "SELECT documento FROM {} WHERE hash = ?1 ORDER BY documento LIMIT ?2",
            tabla(*segmento)
        ))?;
        for clave in claves {
            docs.clear();
            let filas = buscar.query_map(params![clave, limite], |f| f.get::<_, i64>(0))?;
            for fila in filas {
                docs.push(fila?);
            }
            let tomar = if docs.len() > FRECUENTE {
                DE_FRECUENTE
            } else {
                docs.len()
            };
            for d in &docs[..tomar] {
                *cuentas.entry(*d).or_default() += 1;
            }
        }
    }
    Ok(cuentas)
}

/// Huellas guardadas como `u64` en little endian.
fn desde_blob(blob: &[u8]) -> impl Iterator<Item = u64> + '_ {
    blob.chunks_exact(8).map(|c| {
        let mut b = [0u8; 8];
        b.copy_from_slice(c);
        u64::from_le_bytes(b)
    })
}

/// Elementos comunes entre `a` (ordenado) y `b` (ordenado).
fn interseccion(a: &[u64], b: impl Iterator<Item = u64>) -> usize {
    let mut i = 0;
    let mut n = 0;
    for x in b {
        while i < a.len() && a[i] < x {
            i += 1;
        }
        if i == a.len() {
            break;
        }
        if a[i] == x {
            n += 1;
            i += 1;
        }
    }
    n
}

#[allow(clippy::cast_possible_wrap)]
fn a_sql(hash: u64) -> i64 {
    hash as i64
}

fn contar(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

impl Almacen {
    /// Abre (o crea) el corpus en `ruta`.
    pub fn abrir(ruta: impl AsRef<Path>) -> Result<Self> {
        let ruta = ruta.as_ref();
        if let Some(carpeta) = ruta.parent() {
            if !carpeta.as_os_str().is_empty() {
                std::fs::create_dir_all(carpeta)?;
            }
        }
        let mut almacen = Self::con_conexion(Connection::open(ruta)?)?;
        almacen.ruta = Some(ruta.to_path_buf());
        Ok(almacen)
    }

    /// Un corpus en memoria, para pruebas.
    pub fn en_memoria() -> Result<Self> {
        Self::con_conexion(Connection::open_in_memory()?)
    }

    fn con_conexion(con: Connection) -> Result<Self> {
        con.busy_timeout(Duration::from_secs(30))?;
        con.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -262144;
             PRAGMA temp_store = MEMORY;
             CREATE TABLE IF NOT EXISTS meta (
                 clave TEXT PRIMARY KEY,
                 valor TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS repositorios (
                 clave TEXT PRIMARY KEY,
                 cursor TEXT,
                 terminado INTEGER NOT NULL DEFAULT 0,
                 total INTEGER,
                 actualizado INTEGER
             );
             CREATE TABLE IF NOT EXISTS registros (
                 id INTEGER PRIMARY KEY,
                 repositorio TEXT NOT NULL,
                 clave TEXT NOT NULL,
                 titulo TEXT NOT NULL,
                 autores TEXT NOT NULL DEFAULT '',
                 anio INTEGER,
                 institucion TEXT,
                 url_pagina TEXT,
                 url_pdf TEXT,
                 handle TEXT,
                 tipo TEXT NOT NULL,
                 estado INTEGER NOT NULL DEFAULT 0,
                 intentos INTEGER NOT NULL DEFAULT 0,
                 error TEXT,
                 documento INTEGER,
                 actualizado INTEGER,
                 UNIQUE (repositorio, clave)
             );
             CREATE INDEX IF NOT EXISTS registros_estado ON registros (estado);
             CREATE INDEX IF NOT EXISTS registros_handle ON registros (handle);
             CREATE TABLE IF NOT EXISTS documentos (
                 id INTEGER PRIMARY KEY,
                 hash TEXT NOT NULL UNIQUE,
                 titulo TEXT NOT NULL,
                 autores TEXT NOT NULL DEFAULT '',
                 anio INTEGER,
                 origen TEXT NOT NULL,
                 tipo TEXT NOT NULL,
                 palabras INTEGER NOT NULL,
                 texto BLOB NOT NULL,
                 creado INTEGER
             );
             CREATE TABLE IF NOT EXISTS segmentos (
                 id INTEGER PRIMARY KEY,
                 huellas INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS huellas_nuevas (
                 documento INTEGER PRIMARY KEY,
                 hashes BLOB NOT NULL
             );
             CREATE TABLE IF NOT EXISTS busquedas (
                 consulta TEXT PRIMARY KEY,
                 resultados TEXT NOT NULL,
                 fecha INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS paginas (
                 url TEXT PRIMARY KEY,
                 documento INTEGER,
                 error TEXT,
                 fecha INTEGER NOT NULL
             );
             CREATE VIRTUAL TABLE IF NOT EXISTS parrafos USING fts5(
                 texto, content='', tokenize='unicode61 remove_diacritics 2'
             );
             CREATE TABLE IF NOT EXISTS parrafos_origen (
                 id INTEGER PRIMARY KEY,
                 documento INTEGER NOT NULL,
                 linea INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS parrafos_hechos (documento INTEGER PRIMARY KEY);",
        )?;
        let configuracion = Configuracion::default();
        let almacen = Self {
            con: Mutex::new(con),
            configuracion,
            ruta: None,
        };
        almacen.revisar_meta()?;
        Self::limpiar_segmentos_sueltos(&almacen.con())?;
        Ok(almacen)
    }

    fn con(&self) -> MutexGuard<'_, Connection> {
        // Si otro hilo entró en pánico con la conexión, la base sigue siendo válida
        // (cada operación es una transacción).
        self.con
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn revisar_meta(&self) -> Result<()> {
        let con = self.con();
        let leer = |clave: &str| -> Result<Option<String>> {
            Ok(con
                .query_row("SELECT valor FROM meta WHERE clave = ?1", [clave], |f| {
                    f.get(0)
                })
                .optional()?)
        };
        let (k, w) = (self.configuracion.k, self.configuracion.w);
        if let Some(esquema) = leer("esquema")? {
            let esquema: i64 = esquema.parse().unwrap_or(0);
            if esquema != ESQUEMA {
                return Err(Error::Esquema(esquema));
            }
        }
        match (leer("k")?, leer("w")?) {
            (Some(kk), Some(ww)) => {
                let (kk, ww): (usize, usize) = (kk.parse().unwrap_or(0), ww.parse().unwrap_or(0));
                if (kk, ww) != (k, w) {
                    return Err(Error::Configuracion { k: kk, w: ww });
                }
            }
            _ => {
                con.execute_batch(&format!(
                    "INSERT OR REPLACE INTO meta VALUES ('esquema', '{ESQUEMA}'), ('k', '{k}'), ('w', '{w}');"
                ))?;
            }
        }
        Ok(())
    }

    fn meta_numero(con: &Connection, clave: &str) -> Result<i64> {
        Ok(con
            .query_row("SELECT valor FROM meta WHERE clave = ?1", [clave], |f| {
                f.get::<_, String>(0)
            })
            .optional()?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0))
    }

    // -----------------------------------------------------------------------------------
    // Pausa

    /// Pide a la cosecha en curso que se detenga hasta reanudar (o la reanuda).
    pub fn pausar(&self, pausado: bool) -> Result<()> {
        self.con().execute(
            "INSERT OR REPLACE INTO meta VALUES ('pausado', ?1)",
            [if pausado { "1" } else { "0" }],
        )?;
        Ok(())
    }

    pub fn pausado(&self) -> Result<bool> {
        Ok(Self::meta_numero(&self.con(), "pausado")? == 1)
    }

    // -----------------------------------------------------------------------------------
    // Cosecha de metadatos

    /// Dónde quedó un repositorio: `(cursor, terminado)`.
    pub(crate) fn cursor(&self, repo: &str) -> Result<(Option<String>, bool)> {
        Ok(self
            .con()
            .query_row(
                "SELECT cursor, terminado FROM repositorios WHERE clave = ?1",
                [repo],
                |f| Ok((f.get(0)?, f.get::<_, i64>(1)? == 1)),
            )
            .optional()?
            .unwrap_or((None, false)))
    }

    /// Guarda los registros aceptados de una página y el cursor siguiente, juntos: si el
    /// proceso se corta, se reanuda desde esta página o la siguiente sin perder nada.
    /// Devuelve cuántos registros nuevos hubo.
    pub(crate) fn guardar_pagina(
        &self,
        repo: &Repositorio,
        aceptados: &[&Registro],
        siguiente: Option<&str>,
        total: Option<u64>,
    ) -> Result<usize> {
        let mut con = self.con();
        let tx = con.transaction()?;
        let mut nuevos = 0;
        {
            let mut insertar = tx.prepare_cached(
                "INSERT OR IGNORE INTO registros
                 (repositorio, clave, titulo, autores, anio, institucion, url_pagina, url_pdf,
                  handle, tipo, actualizado)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            for r in aceptados {
                nuevos += insertar.execute(params![
                    repo.clave,
                    r.clave,
                    r.titulo,
                    r.autores.join("; "),
                    r.anio,
                    r.institucion,
                    r.url_pagina(),
                    r.url_pdf(),
                    r.handle(),
                    tipo_a_texto(repo.tipo),
                    ahora(),
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO repositorios (clave, cursor, terminado, total, actualizado)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (clave) DO UPDATE SET cursor = ?2, terminado = ?3,
                 total = coalesce(?4, total), actualizado = ?5",
            params![
                repo.clave,
                siguiente,
                i64::from(siguiente.is_none()),
                total.and_then(|t| i64::try_from(t).ok()),
                ahora()
            ],
        )?;
        tx.commit()?;
        Ok(nuevos)
    }

    /// Vuelve a pedir la cosecha completa de un repositorio (para traer registros nuevos).
    pub fn reiniciar_repositorio(&self, repo: &str) -> Result<()> {
        self.con().execute(
            "UPDATE repositorios SET cursor = NULL, terminado = 0 WHERE clave = ?1",
            [repo],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------
    // Descargas

    /// Al empezar: lo que quedó en curso por un corte vuelve a pendiente, y los errores con
    /// intentos disponibles se reintentan.
    pub(crate) fn preparar_descargas(&self) -> Result<()> {
        self.con().execute(
            "UPDATE registros SET estado = 0
             WHERE estado = 1 OR (estado = 7 AND intentos < ?1)",
            [MAX_INTENTOS],
        )?;
        Ok(())
    }

    /// Toma un registro pendiente y lo marca en curso. Se elige al azar para repartir las
    /// descargas entre dominios.
    pub(crate) fn tomar_pendiente(&self) -> Result<Option<Pendiente>> {
        let mut con = self.con();
        let tx = con.transaction()?;
        let fila = tx
            .query_row(
                "SELECT id, titulo, autores, anio, url_pagina, url_pdf, handle, tipo
                 FROM registros WHERE estado = 0 ORDER BY random() LIMIT 1",
                [],
                |f| {
                    Ok(Pendiente {
                        id: f.get(0)?,
                        titulo: f.get(1)?,
                        autores: f.get(2)?,
                        anio: f.get(3)?,
                        url_pagina: f.get(4)?,
                        url_pdf: f.get(5)?,
                        handle: f.get(6)?,
                        tipo: tipo_desde(&f.get::<_, String>(7)?),
                    })
                },
            )
            .optional()?;
        if let Some(p) = &fila {
            tx.execute("UPDATE registros SET estado = 1 WHERE id = ?1", [p.id])?;
        }
        tx.commit()?;
        Ok(fila)
    }

    /// Documento ya indexado para el mismo handle (otro registro del mismo ítem).
    pub(crate) fn documento_por_handle(&self, handle: &str, id: i64) -> Result<Option<i64>> {
        Ok(self
            .con()
            .query_row(
                "SELECT documento FROM registros
                 WHERE handle = ?1 AND id <> ?2 AND documento IS NOT NULL LIMIT 1",
                params![handle, id],
                |f| f.get(0),
            )
            .optional()?)
    }

    /// Cambia el estado de un registro. Un error suma un intento.
    pub(crate) fn marcar(
        &self,
        id: i64,
        estado: Estado,
        error: Option<&str>,
        documento: Option<i64>,
    ) -> Result<()> {
        self.con().execute(
            "UPDATE registros SET estado = ?2, error = ?3, documento = coalesce(?4, documento),
                 intentos = intentos + ?5, actualizado = ?6
             WHERE id = ?1",
            params![
                id,
                estado.codigo(),
                error,
                documento,
                i64::from(estado == Estado::Error),
                ahora()
            ],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------------------
    // Documentos

    /// Guarda un texto y sus huellas. Si el mismo contenido ya estaba, no lo repite.
    pub fn agregar_documento(&self, meta: &MetaDocumento, texto: &str) -> Result<Agregado> {
        let hash = hash_contenido(texto);
        // Lo costoso (huellas y compresión) se hace sin tomar la conexión.
        let huellas = huellas_de_fuente(texto, self.configuracion);
        let comprimido = zstd::encode_all(texto.as_bytes(), 3)?;
        let palabras = i64::try_from(huella_texto::tokenizar(texto).len()).unwrap_or(i64::MAX);

        let mut con = self.con();
        if let Some(id) = con
            .query_row("SELECT id FROM documentos WHERE hash = ?1", [&hash], |f| {
                f.get(0)
            })
            .optional()?
        {
            return Ok(Agregado::Duplicado(id));
        }
        let tx = con.transaction()?;
        tx.execute(
            "INSERT INTO documentos (hash, titulo, autores, anio, origen, tipo, palabras, texto, creado)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                hash,
                meta.titulo,
                meta.autores,
                meta.anio,
                meta.origen,
                tipo_a_texto(meta.tipo),
                palabras,
                comprimido,
                ahora()
            ],
        )?;
        let id = tx.last_insert_rowid();
        let blob: Vec<u8> = huellas.iter().flat_map(|h| h.to_le_bytes()).collect();
        tx.execute(
            "INSERT INTO huellas_nuevas (documento, hashes) VALUES (?1, ?2)",
            params![id, blob],
        )?;
        let n = i64::try_from(huellas.len()).unwrap_or(0);
        tx.execute(
            "INSERT INTO meta VALUES ('huellas', ?1)
             ON CONFLICT (clave) DO UPDATE SET valor = CAST(valor AS INTEGER) + ?1",
            [n],
        )?;
        tx.commit()?;
        let pendientes: i64 =
            con.query_row("SELECT count(*) FROM huellas_nuevas", [], |f| f.get(0))?;
        if pendientes >= CONSOLIDAR {
            Self::consolidar_con(&mut con)?;
        }
        Ok(Agregado::Nuevo(id))
    }

    /// Pasa las huellas pendientes a un segmento nuevo y, si hay muchos, fusiona los más
    /// chicos. Se llama sola cada [`CONSOLIDAR`] documentos y al terminar una cosecha.
    pub fn consolidar(&self) -> Result<()> {
        Self::consolidar_con(&mut self.con())
    }

    fn consolidar_con(con: &mut Connection) -> Result<()> {
        let tx = con.transaction()?;
        let mut pares: Vec<(i64, i64)> = Vec::new();
        {
            let mut q = tx.prepare("SELECT documento, hashes FROM huellas_nuevas")?;
            let filas = q.query_map([], |f| Ok((f.get::<_, i64>(0)?, f.get::<_, Vec<u8>>(1)?)))?;
            for fila in filas {
                let (documento, blob) = fila?;
                pares.extend(desde_blob(&blob).map(|h| (a_sql(h), documento)));
            }
        }
        if pares.is_empty() {
            return Ok(());
        }
        pares.sort_unstable();
        pares.dedup();
        let segmento = Self::siguiente_segmento(&tx)?;
        tx.execute_batch(&crear_tabla(segmento))?;
        {
            let mut insertar = tx.prepare(&insertar_en(segmento))?;
            for (hash, documento) in &pares {
                insertar.execute(params![hash, documento])?;
            }
        }
        tx.execute(
            "INSERT INTO segmentos (id, huellas) VALUES (?1, ?2)",
            params![segmento, i64::try_from(pares.len()).unwrap_or(i64::MAX)],
        )?;
        tx.execute("DELETE FROM huellas_nuevas", [])?;
        tx.commit()?;

        if Self::contar_segmentos(con)? > MAX_SEGMENTOS {
            Self::fusionar(con, Some(FUSIONAR))?;
        }
        Ok(())
    }

    fn siguiente_segmento(con: &Connection) -> Result<i64> {
        // También cuenta tablas sueltas de una fusión cortada, para no chocar con ellas.
        let registrado: i64 =
            con.query_row("SELECT coalesce(max(id), -1) FROM segmentos", [], |f| {
                f.get(0)
            })?;
        let suelto = Self::tablas_de_segmentos(con)?
            .into_iter()
            .max()
            .unwrap_or(-1);
        Ok(registrado.max(suelto) + 1)
    }

    /// Números de las tablas `seg_N` que existen en la base.
    fn tablas_de_segmentos(con: &Connection) -> Result<Vec<i64>> {
        let mut q = con.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'seg\\_%' ESCAPE '\\'",
        )?;
        let nombres = q.query_map([], |f| f.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for n in nombres {
            if let Some(id) = n?.strip_prefix("seg_").and_then(|n| n.parse().ok()) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    /// Borra las tablas de una fusión que se cortó antes de registrarse.
    fn limpiar_segmentos_sueltos(con: &Connection) -> Result<()> {
        let registrados: std::collections::HashSet<i64> = {
            let mut q = con.prepare("SELECT id FROM segmentos")?;
            q.query_map([], |f| f.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for id in Self::tablas_de_segmentos(con)? {
            if !registrados.contains(&id) {
                con.execute_batch(&format!("DROP TABLE {}", tabla(id)))?;
            }
        }
        Ok(())
    }

    fn contar_segmentos(con: &Connection) -> Result<usize> {
        let n: i64 = con.query_row("SELECT count(*) FROM segmentos", [], |f| f.get(0))?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// Cantidad de segmentos del índice.
    pub fn segmentos(&self) -> Result<usize> {
        Self::contar_segmentos(&self.con())
    }

    /// Deja el índice en un solo segmento: la búsqueda hace una lectura por huella en vez de
    /// una por huella y segmento, lo que importa cuando la base no está en la caché del
    /// sistema. Reescribe el índice entero; si se corta, no se pierde nada.
    pub fn optimizar(&self) -> Result<()> {
        let mut con = self.con();
        Self::consolidar_con(&mut con)?;
        if Self::contar_segmentos(&con)? > 1 {
            Self::fusionar(&mut con, None)?;
        }
        Ok(())
    }

    /// Fusiona los segmentos más chicos (o todos) en uno nuevo. Cada segmento está
    /// ordenado por hash: se leen por tramos, se mezclan y el resultado se escribe de
    /// corrido en una tabla nueva, confirmando cada [`TANDA`] filas para que el WAL no crezca
    /// (con un WAL enorme cada lectura se vuelve lenta). El segmento nuevo se registra y los
    /// viejos se borran en una sola transacción al final: si se corta antes, queda todo como
    /// estaba y la tabla a medias se borra al abrir.
    fn fusionar(con: &mut Connection, cuantos: Option<usize>) -> Result<()> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;

        let elegidos: Vec<i64> = {
            let mut q = con.prepare("SELECT id FROM segmentos ORDER BY huellas, id LIMIT ?1")?;
            let limite = cuantos.map_or(-1, |n| i64::try_from(n).unwrap_or(-1));
            q.query_map([limite], |f| f.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        if elegidos.len() < 2 {
            return Ok(());
        }
        let nuevo = Self::siguiente_segmento(con)?;
        con.execute_batch(&crear_tabla(nuevo))?;

        let resultado = (|| -> Result<i64> {
            let mut tramos: Vec<Tramo> = elegidos.iter().map(|s| Tramo::new(*s)).collect();
            let mut monticulo = BinaryHeap::new();
            for (i, t) in tramos.iter_mut().enumerate() {
                if let Some(par) = t.siguiente(con)? {
                    monticulo.push(Reverse((par, i)));
                }
            }
            let mut total = 0i64;
            let mut en_tanda = 0usize;
            let mut ultimo = None;
            con.execute_batch("BEGIN")?;
            {
                let mut insertar = con.prepare(&insertar_en(nuevo))?;
                while let Some(Reverse((par, i))) = monticulo.pop() {
                    if ultimo != Some(par) {
                        insertar.execute(params![par.0, par.1])?;
                        total += 1;
                        en_tanda += 1;
                        ultimo = Some(par);
                    }
                    if let Some(siguiente) = tramos[i].siguiente(con)? {
                        monticulo.push(Reverse((siguiente, i)));
                    }
                    if en_tanda >= TANDA {
                        con.execute_batch("COMMIT; BEGIN")?;
                        en_tanda = 0;
                    }
                }
            }
            con.execute_batch("COMMIT")?;
            Ok(total)
        })();
        let total = match resultado {
            Ok(total) => total,
            Err(e) => {
                let _ = con.execute_batch("ROLLBACK");
                let _ = con.execute_batch(&format!("DROP TABLE IF EXISTS {}", tabla(nuevo)));
                return Err(e);
            }
        };

        let tx = con.transaction()?;
        tx.execute(
            "INSERT INTO segmentos (id, huellas) VALUES (?1, ?2)",
            params![nuevo, total],
        )?;
        for s in &elegidos {
            tx.execute("DELETE FROM segmentos WHERE id = ?1", [s])?;
            tx.execute_batch(&format!("DROP TABLE {}", tabla(*s)))?;
        }
        tx.commit()?;
        con.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    /// Documentos indexados.
    pub fn documentos(&self) -> Result<u64> {
        Ok(contar(self.con().query_row(
            "SELECT count(*) FROM documentos",
            [],
            |f| f.get(0),
        )?))
    }

    // -----------------------------------------------------------------------------------
    // Análisis

    /// Las fuentes que más huellas comparten con el documento (al menos 2), hasta `max`.
    ///
    /// Una huella que aparece en muchos documentos (frases de fórmula de las tesis) solo
    /// aporta sus primeros documentos: así la búsqueda no crece con el tamaño del corpus.
    pub fn candidatos(&self, documento: &Documento, max: usize) -> Result<Vec<Candidato>> {
        let huellas = huellas_de_documento(&documento.texto(), self.configuracion);
        // En el orden en que SQLite guarda las claves (enteros con signo): búsquedas
        // consecutivas caen en páginas vecinas.
        let mut claves: Vec<i64> = huellas.iter().map(|h| a_sql(*h)).collect();
        claves.sort_unstable();

        let (segmentos, mut cuentas) = {
            let con = self.con();
            let segmentos: Vec<i64> = {
                let mut q = con.prepare("SELECT id FROM segmentos ORDER BY id")?;
                q.query_map([], |f| f.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            // Documentos que aún no están en un segmento: se cruzan sus huellas (ordenadas)
            // con las del documento (también ordenadas).
            let mut cuentas: Cuentas = Cuentas::new();
            let mut q = con.prepare_cached("SELECT documento, hashes FROM huellas_nuevas")?;
            let filas = q.query_map([], |f| Ok((f.get::<_, i64>(0)?, f.get::<_, Vec<u8>>(1)?)))?;
            for fila in filas {
                let (documento, blob) = fila?;
                let comunes = interseccion(&huellas, desde_blob(&blob));
                if comunes > 0 {
                    *cuentas.entry(documento).or_default() += comunes;
                }
            }
            (segmentos, cuentas)
        };

        // Cada hilo busca un tramo contiguo de huellas (ordenadas) en todos los segmentos,
        // con su propia conexión de solo lectura: con la base fuera de la caché del sistema,
        // el disco atiende varias lecturas a la vez.
        let hilos = std::thread::available_parallelism()
            .map_or(4, std::num::NonZero::get)
            .clamp(1, 4);
        let por_hilo = claves.len().div_ceil(hilos).max(256);
        let parciales: Vec<Result<Cuentas>> = match &self.ruta {
            Some(ruta) if claves.len() > por_hilo && !segmentos.is_empty() => {
                std::thread::scope(|s| {
                    let tareas: Vec<_> = claves
                        .chunks(por_hilo)
                        .map(|tramo| {
                            let segmentos = &segmentos;
                            s.spawn(move || {
                                let con = Connection::open_with_flags(
                                    ruta,
                                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                                        | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
                                )?;
                                con.busy_timeout(Duration::from_secs(30))?;
                                contar_en_segmentos(&con, segmentos, tramo)
                            })
                        })
                        .collect();
                    tareas
                        .into_iter()
                        .map(|t| {
                            t.join().unwrap_or_else(|_| {
                                Err(Error::Red("un hilo de búsqueda falló".into()))
                            })
                        })
                        .collect()
                })
            }
            _ => vec![contar_en_segmentos(&self.con(), &segmentos, &claves)],
        };
        for parcial in parciales {
            for (documento, n) in parcial? {
                *cuentas.entry(documento).or_default() += n;
            }
        }
        let minimo = usize::try_from(MIN_HUELLAS).unwrap_or(2);
        let mut candidatos: Vec<Candidato> = cuentas
            .into_iter()
            .filter(|(_, n)| *n >= minimo)
            .map(|(documento, huellas)| Candidato { documento, huellas })
            .collect();
        candidatos.sort_by(|a, b| {
            b.huellas
                .cmp(&a.huellas)
                .then(a.documento.cmp(&b.documento))
        });
        candidatos.truncate(max);
        Ok(candidatos)
    }

    /// Un corpus en memoria con las fuentes candidatas del documento, listo para
    /// [`Corpus::analizar`].
    pub fn corpus_para(&self, documento: &Documento, max: usize) -> Result<Corpus> {
        let mut corpus = Corpus::new(self.configuracion);
        corpus.agregar_textos(self.textos_para(documento, max)?);
        Ok(corpus)
    }

    /// Texto y datos de las fuentes candidatas para `documento`, para armar un [`Corpus`]
    /// con otra configuración (por ejemplo, al calibrar).
    pub fn textos_para(
        &self,
        documento: &Documento,
        max: usize,
    ) -> Result<Vec<(MetaFuente, String)>> {
        let candidatos = self.candidatos(documento, max)?;
        let mut comprimidos = Vec::with_capacity(candidatos.len());
        {
            let con = self.con();
            let mut leer = con.prepare_cached(
                "SELECT titulo, origen, tipo, texto FROM documentos WHERE id = ?1",
            )?;
            for c in &candidatos {
                let fila: (String, String, String, Vec<u8>) = leer
                    .query_row([c.documento], |f| {
                        Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?))
                    })?;
                comprimidos.push(fila);
            }
        }
        let mut textos = Vec::with_capacity(comprimidos.len());
        for (titulo, origen, tipo, comprimido) in comprimidos {
            let texto =
                String::from_utf8(zstd::decode_all(comprimido.as_slice())?).unwrap_or_default();
            textos.push((
                MetaFuente::new(titulo, origen).con_tipo(tipo_desde(&tipo)),
                texto,
            ));
        }
        Ok(textos)
    }

    /// Resultados guardados de una búsqueda web, si tienen menos de `vigencia`.
    pub fn busqueda(&self, consulta: &str, vigencia: Duration) -> Result<Option<String>> {
        let desde = ahora() - i64::try_from(vigencia.as_secs()).unwrap_or(i64::MAX / 2);
        Ok(self
            .con()
            .query_row(
                "SELECT resultados FROM busquedas WHERE consulta = ?1 AND fecha >= ?2",
                params![consulta, desde],
                |f| f.get(0),
            )
            .optional()?)
    }

    /// Guarda los resultados de una búsqueda web (en JSON) para no repetirla.
    pub fn guardar_busqueda(&self, consulta: &str, resultados: &str) -> Result<()> {
        self.con().execute(
            "INSERT OR REPLACE INTO busquedas (consulta, resultados, fecha) VALUES (?1, ?2, ?3)",
            params![consulta, resultados, ahora()],
        )?;
        Ok(())
    }

    /// Lo que pasó la última vez que se descargó una página web.
    pub fn pagina_web(&self, url: &str) -> Result<Option<PaginaWeb>> {
        Ok(self
            .con()
            .query_row(
                "SELECT documento, error, fecha FROM paginas WHERE url = ?1",
                [url],
                |f| {
                    Ok(PaginaWeb {
                        documento: f.get(0)?,
                        error: f.get(1)?,
                        fecha: f.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Anota el resultado de descargar una página: el documento que dio o el error.
    pub fn guardar_pagina_web(
        &self,
        url: &str,
        documento: Option<i64>,
        error: Option<&str>,
    ) -> Result<()> {
        self.con().execute(
            "INSERT OR REPLACE INTO paginas (url, documento, error, fecha) VALUES (?1, ?2, ?3, ?4)",
            params![url, documento, error, ahora()],
        )?;
        Ok(())
    }

    /// Datos y texto de un documento del corpus.
    pub fn texto_de(&self, documento: i64) -> Result<Option<(MetaFuente, String)>> {
        let fila: Option<(String, String, String, Vec<u8>)> = self
            .con()
            .query_row(
                "SELECT titulo, origen, tipo, texto FROM documentos WHERE id = ?1",
                [documento],
                |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?, f.get(3)?)),
            )
            .optional()?;
        let Some((titulo, origen, tipo, comprimido)) = fila else {
            return Ok(None);
        };
        let texto = String::from_utf8(zstd::decode_all(comprimido.as_slice())?).unwrap_or_default();
        Ok(Some((
            MetaFuente::new(titulo, origen).con_tipo(tipo_desde(&tipo)),
            texto,
        )))
    }

    /// Documentos que aún no están en el índice de párrafos.
    pub fn parrafos_pendientes(&self) -> Result<u64> {
        let n: i64 = self.con().query_row(
            "SELECT count(*) FROM documentos
             WHERE id NOT IN (SELECT documento FROM parrafos_hechos)",
            [],
            |f| f.get(0),
        )?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// Agrega al índice de párrafos (búsqueda por palabras, para la paráfrasis) los documentos
    /// que faltan. Se indexan las líneas de al menos [`PALABRAS_PARRAFO`] palabras. `aviso`
    /// recibe los documentos hechos y el total. Devuelve cuántos se indexaron.
    pub fn indexar_parrafos(&self, aviso: &dyn Fn(u64, u64)) -> Result<u64> {
        let pendientes: Vec<i64> = {
            let con = self.con();
            let mut q = con.prepare(
                "SELECT id FROM documentos
                 WHERE id NOT IN (SELECT documento FROM parrafos_hechos) ORDER BY id",
            )?;
            q.query_map([], |f| f.get(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        let total = pendientes.len() as u64;
        let mut hechos = 0;
        for lote in pendientes.chunks(50) {
            let mut con = self.con();
            let tx = con.transaction()?;
            for &id in lote {
                let comprimido: Vec<u8> =
                    tx.query_row("SELECT texto FROM documentos WHERE id = ?1", [id], |f| {
                        f.get(0)
                    })?;
                let texto =
                    String::from_utf8(zstd::decode_all(comprimido.as_slice())?).unwrap_or_default();
                for (n, linea) in texto.lines().enumerate() {
                    if linea.split_whitespace().count() < PALABRAS_PARRAFO {
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO parrafos_origen (documento, linea) VALUES (?1, ?2)",
                        params![id, i64::try_from(n).unwrap_or(i64::MAX)],
                    )?;
                    let fila = tx.last_insert_rowid();
                    tx.execute(
                        "INSERT INTO parrafos (rowid, texto) VALUES (?1, ?2)",
                        params![fila, linea],
                    )?;
                }
                tx.execute("INSERT INTO parrafos_hechos (documento) VALUES (?1)", [id])?;
            }
            tx.commit()?;
            hechos += lote.len() as u64;
            aviso(hechos, total);
        }
        Ok(total)
    }

    /// Párrafos del corpus que comparten más de las `palabras` dadas (ya normalizadas), de más
    /// a menos parecido: documento y número de línea.
    pub fn parrafos_parecidos(&self, palabras: &[String], max: usize) -> Result<Vec<(i64, usize)>> {
        let terminos: Vec<String> = palabras
            .iter()
            .filter(|p| !p.is_empty() && p.chars().all(char::is_alphanumeric))
            .map(|p| format!("\"{p}\""))
            .collect();
        if terminos.is_empty() || max == 0 {
            return Ok(Vec::new());
        }
        let con = self.con();
        let mut q = con.prepare_cached(
            "SELECT o.documento, o.linea FROM parrafos p
             JOIN parrafos_origen o ON o.id = p.rowid
             WHERE parrafos MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let filas = q.query_map(
            params![
                terminos.join(" OR "),
                i64::try_from(max).unwrap_or(i64::MAX)
            ],
            |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)),
        )?;
        let mut res = Vec::new();
        for f in filas {
            let (d, l) = f?;
            res.push((d, usize::try_from(l).unwrap_or(0)));
        }
        Ok(res)
    }

    /// Documentos por tipo (`tesis`, `articulo`, `local`…), de más a menos.
    pub fn documentos_por_tipo(&self) -> Result<Vec<(String, u64)>> {
        let con = self.con();
        let mut q =
            con.prepare("SELECT tipo, count(*) FROM documentos GROUP BY tipo ORDER BY 2 DESC")?;
        let filas = q.query_map([], |f| Ok((f.get::<_, String>(0)?, f.get::<_, i64>(1)?)))?;
        let mut res = Vec::new();
        for fila in filas {
            let (tipo, n) = fila?;
            res.push((tipo, contar(n)));
        }
        Ok(res)
    }

    /// Dominios de donde vienen los documentos del corpus (sin `www.`).
    pub fn dominios(&self) -> Result<std::collections::BTreeSet<String>> {
        let con = self.con();
        let mut q = con.prepare("SELECT DISTINCT origen FROM documentos")?;
        let filas = q.query_map([], |f| f.get::<_, String>(0))?;
        let mut res = std::collections::BTreeSet::new();
        for fila in filas {
            if let Some(h) = dominio(&fila?) {
                res.insert(h);
            }
        }
        Ok(res)
    }

    // -----------------------------------------------------------------------------------
    // Estado

    pub fn resumen(&self) -> Result<Resumen> {
        let con = self.con();
        let (documentos, palabras): (i64, i64) = con.query_row(
            "SELECT count(*), coalesce(sum(palabras), 0) FROM documentos",
            [],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )?;
        let mut por_estado = Vec::new();
        {
            let mut q = con.prepare("SELECT estado, count(*) FROM registros GROUP BY estado")?;
            let filas = q.query_map([], |f| Ok((f.get::<_, i64>(0)?, f.get::<_, i64>(1)?)))?;
            for fila in filas {
                let (e, n) = fila?;
                por_estado.push((Estado::desde(e), contar(n)));
            }
        }
        let mut repositorios = Vec::new();
        {
            let mut q = con.prepare(
                "SELECT r.clave, r.terminado, r.total,
                        (SELECT count(*) FROM registros g WHERE g.repositorio = r.clave),
                        (SELECT count(*) FROM registros g WHERE g.repositorio = r.clave AND g.estado = 2)
                 FROM repositorios r ORDER BY r.clave",
            )?;
            let filas = q.query_map([], |f| {
                Ok(ResumenRepositorio {
                    clave: f.get(0)?,
                    terminado: f.get::<_, i64>(1)? == 1,
                    total_anunciado: f.get::<_, Option<i64>>(2)?.map(contar),
                    registros: contar(f.get(3)?),
                    indexados: contar(f.get(4)?),
                })
            })?;
            for fila in filas {
                repositorios.push(fila?);
            }
        }
        let paginas: i64 = con.query_row("PRAGMA page_count", [], |f| f.get(0))?;
        let tamano: i64 = con.query_row("PRAGMA page_size", [], |f| f.get(0))?;
        Ok(Resumen {
            documentos: contar(documentos),
            palabras: contar(palabras),
            huellas: contar(Self::meta_numero(&con, "huellas")?),
            por_estado,
            repositorios,
            pausado: Self::meta_numero(&con, "pausado")? == 1,
            bytes: contar(paginas.saturating_mul(tamano)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(titulo: &str) -> MetaDocumento {
        MetaDocumento {
            titulo: titulo.into(),
            autores: String::new(),
            anio: Some(2020),
            origen: format!("https://repo.edu.pe/{titulo}"),
            tipo: TipoFuente::Repositorio,
        }
    }

    const FUENTE: &str = "La comprensión lectora es un proceso complejo que requiere \
        habilidades cognitivas y lingüísticas para construir el significado del texto \
        a partir de lo que el lector ya sabe sobre el tema y sobre el mundo.";

    #[test]
    fn agrega_sin_duplicar() {
        let a = Almacen::en_memoria().unwrap();
        let primero = a.agregar_documento(&meta("uno"), FUENTE).unwrap();
        assert!(matches!(primero, Agregado::Nuevo(_)));
        // Mismo contenido con otra puntuación y mayúsculas: duplicado.
        let otro = FUENTE.to_uppercase().replace(',', "");
        assert_eq!(
            a.agregar_documento(&meta("dos"), &otro).unwrap(),
            Agregado::Duplicado(primero.id())
        );
        assert_eq!(a.documentos().unwrap(), 1);
        assert!(a.resumen().unwrap().huellas > 0);
    }

    #[test]
    fn encuentra_candidatos_y_arma_el_corpus() {
        let a = Almacen::en_memoria().unwrap();
        a.agregar_documento(&meta("fuente"), FUENTE).unwrap();
        a.agregar_documento(
            &meta("otra"),
            "Un texto que habla de huertos escolares y de cómo sembrar hortalizas con los \
             niños durante el año, sin relación alguna con la lectura ni con la escritura.",
        )
        .unwrap();
        let doc = huella_texto::leer_texto(
            "Como se sabe, la comprensión lectora es un proceso complejo que requiere \
             habilidades cognitivas y lingüísticas para construir el significado del texto.",
        );
        let c = a.candidatos(&doc, 10).unwrap();
        assert_eq!(c.len(), 1);
        let corpus = a.corpus_para(&doc, 10).unwrap();
        assert_eq!(corpus.len(), 1);
        let r = corpus
            .analizar(&doc)
            .calcular(&huella_motor::Exclusiones::default());
        assert!(r.porcentaje() > 50.0);
        assert_eq!(corpus.fuentes()[0].meta.tipo, TipoFuente::Repositorio);
    }

    #[test]
    fn segmentos_dan_lo_mismo_que_pendientes() {
        let a = Almacen::en_memoria().unwrap();
        let textos: Vec<String> = (0..40)
            .map(|i| {
                format!(
                    "documento {i} sobre lectura en el aula con estudiantes de primaria y \
                     estrategias propias del docente número {i} para mejorar la comprensión"
                )
            })
            .collect();
        for (i, t) in textos.iter().enumerate() {
            a.agregar_documento(&meta(&format!("d{i}")), t).unwrap();
        }
        let doc = huella_texto::leer_texto(&textos[7]);
        let antes = a.candidatos(&doc, 50).unwrap();
        assert_ne!(antes, []);
        // Muchos segmentos chicos: se fusionan y la búsqueda da lo mismo.
        for (i, t) in textos.iter().enumerate() {
            a.agregar_documento(&meta(&format!("e{i}")), &format!("{t} y una línea más"))
                .unwrap();
            a.consolidar().unwrap();
        }
        let segmentos: i64 = a
            .con()
            .query_row("SELECT count(*) FROM segmentos", [], |f| f.get(0))
            .unwrap();
        assert!(usize::try_from(segmentos).unwrap() <= MAX_SEGMENTOS);
        let despues = a.candidatos(&doc, 50).unwrap();
        assert_eq!(antes[0], despues[0]);
        let filas: i64 = a
            .con()
            .query_row("SELECT sum(huellas) FROM segmentos", [], |f| f.get(0))
            .unwrap();
        assert_eq!(u64::try_from(filas).unwrap(), a.resumen().unwrap().huellas);
        a.optimizar().unwrap();
        assert_eq!(a.segmentos().unwrap(), 1);
        assert_eq!(a.candidatos(&doc, 50).unwrap()[0], despues[0]);
    }

    #[test]
    fn fusion_cortada_no_deja_restos() {
        let a = Almacen::en_memoria().unwrap();
        a.agregar_documento(
            &meta("d"),
            "un texto cualquiera sobre la escuela y el aula de clases",
        )
        .unwrap();
        a.consolidar().unwrap();
        // Una tabla a medias, como la que deja una fusión cortada.
        a.con().execute_batch(&crear_tabla(7)).unwrap();
        Almacen::limpiar_segmentos_sueltos(&a.con()).unwrap();
        assert_eq!(Almacen::tablas_de_segmentos(&a.con()).unwrap(), vec![0]);
        assert_eq!(a.segmentos().unwrap(), 1);
    }

    #[test]
    fn intersecciones() {
        assert_eq!(interseccion(&[1, 3, 5, 9], [0, 3, 4, 5, 10].into_iter()), 2);
        assert_eq!(interseccion(&[], [1].into_iter()), 0);
    }

    #[test]
    fn pausa() {
        let a = Almacen::en_memoria().unwrap();
        assert!(!a.pausado().unwrap());
        a.pausar(true).unwrap();
        assert!(a.pausado().unwrap());
        a.pausar(false).unwrap();
        assert!(!a.pausado().unwrap());
    }

    #[test]
    fn cosecha_reanudable() {
        let a = Almacen::en_memoria().unwrap();
        let repo = &crate::catalogo()[1];
        let r = Registro {
            clave: "oai:1".into(),
            titulo: "Lectura".into(),
            enlaces: vec!["https://hdl.handle.net/20.500.1/1".into()],
            ..Registro::default()
        };
        assert_eq!(a.cursor(repo.clave).unwrap(), (None, false));
        assert_eq!(
            a.guardar_pagina(repo, &[&r], Some("t1"), Some(10)).unwrap(),
            1
        );
        // La misma página otra vez (corte antes de guardar el cursor): sin repetidos.
        assert_eq!(a.guardar_pagina(repo, &[&r], Some("t2"), None).unwrap(), 0);
        assert_eq!(a.cursor(repo.clave).unwrap(), (Some("t2".into()), false));
        a.guardar_pagina(repo, &[], None, None).unwrap();
        assert_eq!(a.cursor(repo.clave).unwrap(), (None, true));

        let p = a.tomar_pendiente().unwrap().unwrap();
        assert_eq!(p.handle.as_deref(), Some("20.500.1/1"));
        assert!(a.tomar_pendiente().unwrap().is_none());
        // Un corte deja el registro en curso; al reanudar vuelve a pendiente.
        a.preparar_descargas().unwrap();
        let p = a.tomar_pendiente().unwrap().unwrap();
        a.marcar(p.id, Estado::Error, Some("x"), None).unwrap();
        a.preparar_descargas().unwrap();
        assert!(a.tomar_pendiente().unwrap().is_some());
    }

    #[test]
    fn rechaza_otra_configuracion() {
        let dir = std::env::temp_dir().join(format!("huella-almacen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("c.sqlite");
        drop(Almacen::abrir(&ruta).unwrap());
        {
            let con = Connection::open(&ruta).unwrap();
            con.execute("UPDATE meta SET valor = '9' WHERE clave = 'k'", [])
                .unwrap();
        }
        assert!(matches!(
            Almacen::abrir(&ruta),
            Err(Error::Configuracion { k: 9, .. })
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

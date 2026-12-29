//! Motor de descargas: varias conexiones por archivo, reanudar, cola y limite de velocidad.
//!
//! Ideas de Gopeed (GPL-3), escritas de nuevo en Rust con hilos y sin servidor aparte:
//! - Cada archivo se parte en tramos. Cuando una conexion termina el suyo, parte en dos el tramo mas
//!   largo que quede, asi ninguna queda ociosa al final.
//! - Primero se escribe en el disco y despues se anota el avance: un corte nunca deja huecos.
//! - Al reanudar se comprueba que el archivo del servidor sea el mismo (tamano y ETag o fecha).
//! - Se baja a «nombre.vdescarga» y solo al terminar toma su nombre. Windows queda avisado de que
//!   viene de internet (marca de zona), igual que con un navegador.
//! - HLS (.m3u8): ver `hls`. Nada de DRM.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::nombres::*;
use super::sitios::{self, Elemento};
use super::{navegador, paginas, torrent};

const AGENTE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) VantelDescargas/2.0";
/// Lo mismo sin parecer un navegador: Cloudflare le pide a todo «Mozilla» una verificacion que solo
/// un navegador puede pasar, y deja bajar a los programas que se presentan como lo que son.
const AGENTE_PROPIO: &str = "VantelDescargas/2.0";
pub(super) const BLOQUE: usize = 64 * 1024;
/// Un tramo mas corto que esto no vale la pena partirlo.
const MIN_PARTIR: u64 = 1024 * 1024;
pub(super) const REINTENTOS: u32 = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Estado {
    #[default]
    EnCola,
    Bajando,
    Pausada,
    Lista,
    Error,
    /// El enlace lleva a una pagina: falta que la persona elija el archivo en ella.
    Pagina,
    /// Hay varios archivos (una carpeta, una pagina o un torrent): falta elegir cuales.
    Elegir,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Tramo {
    /// Proximo byte por bajar.
    pub pos: u64,
    /// Primer byte que ya no es de este tramo.
    pub fin: u64,
    #[serde(skip)]
    tomado: bool,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Datos {
    pub id: u64,
    pub url: String,
    pub referer: String,
    pub nombre: String,
    /// El nombre lo puso la persona: no se cambia por el del servidor.
    pub nombre_fijo: bool,
    pub carpeta: PathBuf,
    /// 0 = no se sabe.
    pub total: u64,
    pub bajado: u64,
    pub estado: Estado,
    pub error: String,
    pub creada: u64,
    pub terminada: u64,
    pub conexiones: u32,
    pub marca: String,
    pub reanudable: bool,
    pub tramos: Vec<Tramo>,
    /// Solo HLS: trozos listos y en total.
    pub hls: Option<(usize, usize)>,
    pub torrent: bool,
    /// Permisos que dio la pagina donde empezo la descarga. Se borran al terminar.
    pub cookies: String,
    pub agente: String,
    /// La persona quiere la pagina misma.
    pub guardar_pagina: bool,
    /// Lo que se puede elegir (estado `Elegir`).
    pub elementos: Vec<Elemento>,
    /// Torrent: que archivos se bajan. `None` = todavia no se eligio.
    pub elegidos: Option<Vec<usize>>,
    /// MEGA: clave para descifrar lo que llega.
    pub clave: String,
    /// SHA-256 que tiene que dar el archivo, si la persona lo escribio.
    pub sha: String,
    /// Ya se comprobo, y si calza.
    pub calza: Option<bool>,
    /// Direccion temporal del archivo, cuando `url` es la de su pagina. Se busca en cada bajada.
    #[serde(skip)]
    pub real: String,
}

impl Datos {
    pub fn destino(&self) -> PathBuf {
        self.carpeta.join(&self.nombre)
    }
    pub(super) fn parcial(&self) -> PathBuf {
        self.carpeta.join(format!("{}.{}.vdescarga", self.nombre, self.id))
    }
    pub fn fraccion(&self) -> Option<f32> {
        match self.hls {
            Some((h, t)) if t > 0 => Some(h as f32 / t as f32),
            _ if self.total > 0 => Some(self.bajado as f32 / self.total as f32),
            _ => None,
        }
    }
}

pub struct Tarea {
    pub(super) d: Mutex<Datos>,
    parar: AtomicBool,
    viva: AtomicBool,
    pub velocidad: AtomicU64,
    /// Bytes desde que se abrio el programa (para medir la velocidad).
    pub(super) contador: AtomicU64,
    pub conexiones: AtomicU64,
}

pub(super) fn llave<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Tarea {
    pub(super) fn nueva(mut d: Datos) -> Arc<Tarea> {
        if d.estado == Estado::Bajando {
            d.estado = Estado::EnCola;
        }
        Arc::new(Tarea { d: Mutex::new(d), parar: AtomicBool::new(false), viva: AtomicBool::new(false), velocidad: AtomicU64::new(0), contador: AtomicU64::new(0), conexiones: AtomicU64::new(0) })
    }
    pub fn datos(&self) -> Datos {
        llave(&self.d).clone()
    }
    pub(super) fn parada(&self) -> bool {
        self.parar.load(Relaxed)
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Opciones {
    pub carpeta: PathBuf,
    pub por_tipo: bool,
    pub conexiones: u32,
    pub simultaneas: u32,
    /// KB por segundo; 0 = sin limite.
    pub limite_kb: u64,
    pub portapapeles: bool,
    /// Si hay varios archivos, mostrar la lista para elegir. Si no, se bajan todos.
    pub preguntar: bool,
    /// Bajar solo entre estas horas (de 23 a 7 pasa por la medianoche).
    pub horario: bool,
    pub desde: u32,
    pub hasta: u32,
    /// Terminar lo que falta aunque se cierre la ventana.
    pub seguir_cerrada: bool,
    /// «http://servidor:puerto», o vacio.
    pub proxy: String,
    /// Seguir compartiendo los torrents terminados mientras la ventana este abierta.
    pub compartir: bool,
}

impl Opciones {
    /// Si a esta hora se puede bajar.
    pub fn es_hora(&self, h: u32) -> bool {
        !self.horario || self.desde == self.hasta || if self.desde < self.hasta { h >= self.desde && h < self.hasta } else { h >= self.desde || h < self.hasta }
    }
}

impl Default for Opciones {
    fn default() -> Self {
        let carpeta = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads");
        Opciones { carpeta, por_tipo: false, conexiones: 8, simultaneas: 3, limite_kb: 0, portapapeles: true, preguntar: true, horario: false, desde: 23, hasta: 7, seguir_cerrada: true, proxy: String::new(), compartir: false }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Guardado {
    opciones: Opciones,
    pub(super) tareas: Vec<Datos>,
}

pub struct Motor {
    pub(super) tareas: Mutex<Vec<Arc<Tarea>>>,
    /// Un guardado a la vez (`guardar`).
    guardando: Mutex<()>,
    op: Mutex<Opciones>,
    archivo: PathBuf,
    /// Hasta cuando esta «gastado» el limite de velocidad.
    gasto: Mutex<Option<Instant>>,
    pub(super) sucio: AtomicBool,
    avisar: OnceLock<Box<dyn Fn() + Send + Sync>>,
    ultimo_id: AtomicU64,
}

impl Motor {
    pub fn abrir(archivo: PathBuf) -> Arc<Motor> {
        let g: Guardado = std::fs::read(&archivo).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let ultimo = g.tareas.iter().map(|t| t.id).max().unwrap_or(0);
        let m = Arc::new(Motor {
            tareas: Mutex::new(g.tareas.into_iter().map(Tarea::nueva).collect()),
            guardando: Mutex::new(()),
            op: Mutex::new({
                poner_proxy(&g.opciones.proxy);
                g.opciones
            }),
            archivo,
            gasto: Mutex::new(None),
            sucio: AtomicBool::new(false),
            avisar: OnceLock::new(),
            ultimo_id: AtomicU64::new(ultimo),
        });
        let debil = Arc::downgrade(&m);
        std::thread::spawn(move || {
            let mut contado = false;
            let mut antes: std::collections::HashMap<u64, u64> = Default::default();
            let mut vuelta = 0u32;
            while let Some(m) = debil.upgrade() {
                m.repartir();
                for t in m.lista() {
                    let id = llave(&t.d).id;
                    let c = t.contador.load(Relaxed);
                    let dif = c - antes.insert(id, c).unwrap_or(c);
                    let v = t.velocidad.load(Relaxed);
                    // Media movil: el numero no salta en cada lectura.
                    t.velocidad.store(if t.viva.load(Relaxed) { (v * 7 + dif * 2 * 3) / 10 } else { 0 }, Relaxed);
                }
                vuelta += 1;
                if vuelta % 4 == 0 && m.sucio.swap(false, Relaxed) {
                    m.guardar();
                }
                if m.activas() > 0 {
                    m.aviso();
                }
                // La barra muestra como va todo junto.
                if !cfg!(test) && (m.activas() > 0 || contado) {
                    contado = m.contar();
                }
                drop(m);
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        m
    }

    /// A quien avisar cuando algo cambia (la ventana se redibuja).
    pub fn al_cambiar(&self, f: impl Fn() + Send + Sync + 'static) {
        let _ = self.avisar.set(Box::new(f));
    }
    fn aviso(&self) {
        if let Some(f) = self.avisar.get() {
            f();
        }
    }
    pub fn lista(&self) -> Vec<Arc<Tarea>> {
        llave(&self.tareas).clone()
    }
    pub fn opciones(&self) -> Opciones {
        llave(&self.op).clone()
    }
    /// Le cuenta a la barra como van las descargas. False si ya no queda ninguna.
    fn contar(&self) -> bool {
        let l: Vec<(Datos, u64)> = self.lista().iter().filter(|t| t.viva.load(Relaxed)).map(|t| (t.datos(), t.velocidad.load(Relaxed))).collect();
        let base = crate::avances::Avance { clave: "descargas".into(), app: "--descargas".into(), ..Default::default() };
        if l.is_empty() {
            crate::avances::contar(&crate::avances::Avance { fin: true, ..base });
            return false;
        }
        let (van, total) = l.iter().fold((0, 0), |a, d| (a.0 + d.0.bajado, a.1 + d.0.total.max(d.0.bajado)));
        let v: u64 = l.iter().map(|d| d.1).sum();
        crate::avances::contar(&crate::avances::Avance {
            titulo: if let [d] = &l[..] { d.0.nombre.clone() } else { crate::i18n::fmt("{} descargas", &[&l.len()]) },
            detalle: format!("{}/s", crate::explorador::datos::tamano(v)),
            fraccion: if let [d] = &l[..] { d.0.fraccion() } else { (total > 0).then(|| van as f32 / total as f32) },
            ..base
        });
        true
    }
    /// Queda algo bajando o esperando su turno.
    pub fn pendientes(&self) -> bool {
        self.lista().iter().any(|t| t.viva.load(Relaxed) || llave(&t.d).estado == Estado::EnCola)
    }
    pub fn poner_opciones(&self, o: Opciones) {
        poner_proxy(&o.proxy);
        *llave(&self.op) = o;
        self.guardar();
    }
    pub fn activas(&self) -> usize {
        self.lista().iter().filter(|t| t.viva.load(Relaxed)).count()
    }
    /// Guardan el reloj, cada descarga que termina y el cierre, desde hilos distintos. La copia se toma ya con el
    /// turno: sin eso, uno que la tomo antes podia escribir despues y dejaba en el disco un avance mas viejo.
    pub fn guardar(&self) {
        let _turno = llave(&self.guardando);
        let g = Guardado { opciones: self.opciones(), tareas: self.lista().iter().map(|t| t.datos()).collect() };
        let Ok(b) = serde_json::to_vec(&g) else { return };
        if let Some(d) = self.archivo.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = crate::config::escribir_entero(&self.archivo, &b);
    }

    pub fn agregar(&self, url: &str, nombre: Option<&str>, carpeta: Option<PathBuf>, referer: &str) -> Option<u64> {
        let url = url.trim();
        if !se_baja(url) {
            return None;
        }
        let o = self.opciones();
        let id = self.ultimo_id.fetch_add(1, Relaxed) + 1;
        let fijo = nombre.map(str::trim).filter(|n| !n.is_empty());
        let nombre = fijo.map(limpiar).unwrap_or_else(|| match torrent::nombre_de_magnet(url) {
            Some(n) => n,
            None if torrent::es_magnet(url) => crate::i18n::tr("Torrent").into(),
            None if !es_enlace(url) => Path::new(url).file_stem().map(|n| limpiar(&n.to_string_lossy())).unwrap_or_default(),
            None => sitios::nombre_provisorio(url).unwrap_or_else(|| nombre_de_url(url)),
        });
        let mut dir = carpeta.unwrap_or(o.carpeta);
        if o.por_tipo {
            if let Some(s) = tipo_de(&nombre).carpeta() {
                dir = dir.join(s);
            }
        }
        let d = Datos { id, url: url.into(), referer: referer.into(), nombre, nombre_fijo: fijo.is_some(), carpeta: dir, conexiones: o.conexiones.clamp(1, 32), creada: ahora(), ..Default::default() };
        llave(&self.tareas).insert(0, Tarea::nueva(d));
        self.guardar();
        Some(id)
    }

    /// Una descarga que empezo en la pagina de `navegador`.
    pub fn agregar_captura(&self, c: super::navegador::Captura) {
        let Some(id) = self.agregar(&c.url, Some(&c.nombre), None, &c.pagina) else { return };
        if let Some(t) = self.lista().iter().find(|t| llave(&t.d).id == id) {
            let mut d = llave(&t.d);
            d.cookies = c.cookies;
            d.agente = c.agente;
        }
        self.guardar();
        self.aviso();
    }

    /// La persona ya eligio: se bajan esos archivos, en esa carpeta.
    pub fn aceptar(&self, t: &Arc<Tarea>, cuales: &[usize], carpeta: PathBuf) {
        let d = t.datos();
        if d.torrent {
            let mut g = llave(&t.d);
            g.elegidos = Some(cuales.to_vec());
            g.elementos.clear();
            g.carpeta = carpeta;
            g.estado = Estado::EnCola;
            drop(g);
            return self.guardar();
        }
        // Todo junto en una carpeta con el nombre de la original.
        let base = if d.nombre.is_empty() || d.nombre_fijo { carpeta } else { carpeta.join(limpiar(&d.nombre)) };
        let con = self.opciones().conexiones.clamp(1, 32);
        let mut nuevas: Vec<Arc<Tarea>> = cuales
            .iter()
            .filter_map(|i| d.elementos.get(*i))
            .map(|e| {
                let (sub, nombre) = e.nombre.rsplit_once('/').unwrap_or(("", &e.nombre));
                // Las partes ya vienen con nombres validos; igual ninguna puede salir de la carpeta.
                let dir = sub.split('/').filter(|p| !p.is_empty() && *p != "..").fold(base.clone(), |b, p| b.join(limpiar(p)));
                Tarea::nueva(Datos {
                    id: self.ultimo_id.fetch_add(1, Relaxed) + 1,
                    url: e.url.clone(),
                    nombre: limpiar(nombre),
                    nombre_fijo: true,
                    carpeta: dir,
                    total: e.tam,
                    referer: e.referer.clone(),
                    cookies: e.cookies.clone(),
                    agente: e.agente.clone(),
                    clave: e.clave.clone(),
                    conexiones: con,
                    creada: ahora(),
                    ..Default::default()
                })
            })
            .collect();
        // Las mas antiguas (abajo en la lista) parten primero: quedan en el orden de la carpeta.
        nuevas.reverse();
        llave(&self.tareas).splice(0..0, nuevas);
        self.quitar(t);
        self.aviso();
    }

    pub fn pausar(&self, t: &Tarea) {
        t.parar.store(true, Relaxed);
        let mut d = llave(&t.d);
        if matches!(d.estado, Estado::EnCola | Estado::Bajando) {
            d.estado = Estado::Pausada;
        }
        drop(d);
        self.sucio.store(true, Relaxed);
    }
    pub fn seguir(&self, t: &Tarea) {
        let mut d = llave(&t.d);
        if matches!(d.estado, Estado::Pausada | Estado::Error | Estado::Pagina) || (d.estado == Estado::Elegir && d.elementos.is_empty()) {
            d.estado = Estado::EnCola;
            d.error.clear();
        }
        drop(d);
        self.sucio.store(true, Relaxed);
    }
    /// La quita de la lista. Lo bajado a medias se borra; el archivo terminado queda.
    pub fn quitar(&self, t: &Arc<Tarea>) {
        t.parar.store(true, Relaxed);
        torrent::dejar_de_compartir(llave(&t.d).id);
        llave(&self.tareas).retain(|x| !Arc::ptr_eq(x, t));
        let t = t.clone();
        std::thread::spawn(move || {
            for _ in 0..800 {
                if !t.viva.load(Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let d = t.datos();
            // Solo lo que lleva nuestra terminacion: un torrent baja a una carpeta con ella.
            let _ = std::fs::remove_file(d.parcial());
            if d.torrent {
                let _ = std::fs::remove_dir_all(d.parcial());
                torrent::olvidar(&d.url);
            }
        });
        self.guardar();
    }
    /// Detiene todo y espera un poco a que las conexiones suelten los archivos.
    pub fn cerrar(&self) {
        for t in self.lista() {
            t.parar.store(true, Relaxed);
        }
        let t0 = Instant::now();
        while self.activas() > 0 && t0.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(30));
        }
        self.guardar();
    }

    fn repartir(self: &Arc<Self>) {
        let o = self.opciones();
        if o.horario && !o.es_hora(unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour as u32) {
            // Fuera de hora: lo que baja vuelve a la cola y sigue donde quedo.
            for t in self.lista().iter().filter(|t| t.viva.load(Relaxed)) {
                t.parar.store(true, Relaxed);
            }
            return;
        }
        let max = self.opciones().simultaneas.max(1) as usize;
        let lista = self.lista();
        let mut libres = max.saturating_sub(lista.iter().filter(|t| t.viva.load(Relaxed)).count());
        // Las mas antiguas primero.
        for t in lista.iter().rev() {
            if libres == 0 {
                break;
            }
            if llave(&t.d).estado != Estado::EnCola || t.viva.swap(true, Relaxed) {
                continue;
            }
            libres -= 1;
            t.parar.store(false, Relaxed);
            llave(&t.d).estado = Estado::Bajando;
            let (m, t) = (self.clone(), t.clone());
            std::thread::spawn(move || {
                let mut r = bajar(&m, &t);
                if r.is_ok() && !llave(&t.d).sha.is_empty() {
                    r = comprobar(&t);
                }
                let mut d = llave(&t.d);
                match r {
                    Ok(()) => {
                        if !cfg!(test) {
                            crate::avances::contar(&crate::avances::Avance { clave: format!("descarga-{}", d.id), app: "--descargas".into(), titulo: crate::i18n::tr("Descarga lista").into(), detalle: d.nombre.clone(), archivo: d.destino().display().to_string(), fin: true, ..Default::default() });
                        }
                        d.estado = Estado::Lista;
                        d.terminada = ahora();
                        d.tramos.clear();
                        d.cookies.clear();
                    }
                    Err(Fallo::Pagina) => d.estado = Estado::Pagina,
                    Err(Fallo::Elegir) => d.estado = Estado::Elegir,
                    Err(Fallo::Parada) => {
                        // Al cerrar la app queda en cola y sigue sola la proxima vez.
                        if d.estado == Estado::Bajando {
                            d.estado = Estado::EnCola;
                        }
                    }
                    Err(Fallo::Error(e)) => {
                        d.estado = Estado::Error;
                        d.error = e;
                    }
                }
                drop(d);
                t.velocidad.store(0, Relaxed);
                t.conexiones.store(0, Relaxed);
                t.viva.store(false, Relaxed);
                // Sin preguntar: todo lo que haya.
                let d = t.datos();
                if d.estado == Estado::Elegir && !m.opciones().preguntar {
                    m.aceptar(&t, &(0..d.elementos.len()).collect::<Vec<_>>(), d.carpeta);
                }
                m.guardar();
                m.aviso();
            });
        }
    }

    /// Espera lo necesario para no pasar el limite de velocidad (entre todas las descargas).
    pub(super) fn gastar(&self, n: usize) {
        let lim = llave(&self.op).limite_kb * 1024;
        if lim == 0 {
            return;
        }
        let espera = {
            let mut g = llave(&self.gasto);
            let ahora = Instant::now();
            let hasta = g.filter(|h| *h > ahora).unwrap_or(ahora) + Duration::from_secs_f64(n as f64 / lim as f64);
            *g = Some(hasta);
            hasta - ahora
        };
        std::thread::sleep(espera.min(Duration::from_secs(5)));
    }
}

// ---------------------------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------------------------

#[derive(Debug)]
pub(super) enum Fallo {
    Parada,
    /// No es un archivo sino una pagina.
    Pagina,
    /// Hay varios para elegir (quedaron en `Datos::elementos`).
    Elegir,
    Error(String),
}
impl From<std::io::Error> for Fallo {
    fn from(e: std::io::Error) -> Self {
        Fallo::Error(if e.raw_os_error() == Some(112) { crate::i18n::tr("No queda espacio en el disco.").into() } else { e.to_string() })
    }
}

static CLIENTE: Mutex<Option<(String, ureq::Agent)>> = Mutex::new(None);

fn armar(proxy: &str) -> ureq::Agent {
    let a = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(30)).redirects(10).max_idle_connections_per_host(16).user_agent(AGENTE);
    match ureq::Proxy::new(proxy) {
        Ok(p) if !proxy.is_empty() => a.proxy(p).build(),
        _ => a.build(),
    }
}
fn cliente() -> ureq::Agent {
    llave(&CLIENTE).get_or_insert_with(|| (String::new(), armar(""))).1.clone()
}
fn poner_proxy(p: &str) {
    let p = p.trim();
    let mut c = llave(&CLIENTE);
    if c.as_ref().map_or("", |c| c.0.as_str()) != p {
        *c = Some((p.into(), armar(p)));
    }
}

/// Saca «usuario:clave@» del enlace y lo devuelve como cabecera.
fn con_usuario(url: &str) -> (String, Option<String>) {
    use base64::Engine;
    let Some((esquema, resto)) = url.split_once("://") else { return (url.into(), None) };
    let fin = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    match resto[..fin].rsplit_once('@') {
        Some((q, host)) => (format!("{esquema}://{host}{}", &resto[fin..]), Some(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(super::nombres::decodificar(q))))),
        None => (url.into(), None),
    }
}

/// El SHA-256 de un archivo.
pub fn sha256(p: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let (mut f, mut h, mut b) = (File::open(p)?, sha2::Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        h.update(&b[..n]);
    }
}

/// Lo copiado de una pagina puede traer espacios, mayusculas o el nombre del archivo al lado.
pub fn sha_limpio(t: &str) -> Option<String> {
    t.split(|c: char| !c.is_ascii_hexdigit()).find(|x| x.len() == 64).map(|x| x.to_lowercase())
}

/// Compara lo bajado con el SHA-256 que se esperaba.
pub fn comprobar(t: &Tarea) -> Result<(), Fallo> {
    let d = t.datos();
    let si = sha256(&d.destino())? == d.sha;
    llave(&t.d).calza = Some(si);
    if si { Ok(()) } else { Err(Fallo::Error(crate::i18n::tr("El archivo no coincide con el SHA-256: puede estar dañado o no ser el original. No lo abras.").into())) }
}

/// Error de red: el texto y si vale la pena reintentar.
fn explicar(e: ureq::Error) -> (String, bool) {
    use crate::i18n::{fmt, tr};
    match e {
        ureq::Error::Status(c, _) => {
            let t = match c {
                401 | 403 => tr("El servidor no da permiso (el enlace pudo vencer o pide iniciar sesión).").to_string(),
                404 | 410 => tr("El archivo ya no está en el servidor.").to_string(),
                429 | 503 => tr("El servidor está ocupado.").to_string(),
                _ => fmt("El servidor respondió con el error {}.", &[&c]),
            };
            (t, matches!(c, 408 | 425 | 429) || c >= 500)
        }
        ureq::Error::Transport(t) => {
            let insalvable = matches!(t.kind(), ureq::ErrorKind::InvalidUrl | ureq::ErrorKind::UnknownScheme);
            (fmt("No se pudo conectar: {}", &[&t.kind()]), !insalvable)
        }
    }
}

type Rango = Option<(u64, Option<u64>)>;

/// Con que se presenta una descarga: de donde viene y que permisos trae.
#[derive(Clone, Default)]
pub(super) struct Credencial {
    pub referer: String,
    pub cookies: String,
    pub agente: String,
}
impl Datos {
    pub(super) fn direccion(&self) -> &str {
        if self.real.is_empty() { &self.url } else { &self.real }
    }
    pub(super) fn credencial(&self) -> Credencial {
        Credencial { referer: self.referer.clone(), cookies: self.cookies.clone(), agente: self.agente.clone() }
    }
}

/// Lo que se puede agregar: enlaces, magnets y archivos .torrent del equipo.
pub fn se_baja(s: &str) -> bool {
    es_enlace(s) || super::ftp::es_ftp(s) || torrent::es_magnet(s) || (s.to_lowercase().ends_with(".torrent") && Path::new(s).is_file())
}

fn pedir(url: &str, c: &Credencial, rango: Rango) -> Result<ureq::Response, ureq::Error> {
    // Los sitios que ya prefirieron el nombre propio: los demas pedazos van directo asi.
    static PROPIO: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if !c.agente.is_empty() {
        return pedir_como(url, c, rango, &c.agente);
    }
    let sitio = url.split('/').nth(2).unwrap_or("").to_lowercase();
    if llave(&PROPIO).contains(&sitio) {
        return pedir_como(url, c, rango, AGENTE_PROPIO);
    }
    match pedir_como(url, c, rango, AGENTE) {
        Err(ureq::Error::Status(403, r)) => match pedir_como(url, c, rango, AGENTE_PROPIO) {
            Ok(r) => {
                llave(&PROPIO).push(sitio);
                Ok(r)
            }
            Err(_) => Err(ureq::Error::Status(403, r)),
        },
        r => r,
    }
}

fn pedir_como(url: &str, c: &Credencial, rango: Rango, agente: &str) -> Result<ureq::Response, ureq::Error> {
    let referer = &c.referer;
    let (url, quien) = con_usuario(url);
    let mut p = cliente().get(&url).set("Accept-Encoding", "identity").set("User-Agent", agente);
    if let Some(q) = quien {
        p = p.set("Authorization", &q);
    }
    // Las cookies son solo para ese sitio: al redirigir a otro, no se mandan.
    if !c.cookies.is_empty() {
        p = p.set("Cookie", &c.cookies);
    }
    if !referer.is_empty() {
        p = p.set("Referer", referer);
    }
    if let Some((a, b)) = rango {
        p = p.set("Range", &format!("bytes={a}-{}", b.map(|b| b.to_string()).unwrap_or_default()));
    }
    p.call()
}

/// Espera antes del intento `n`, atento a si hay que parar.
pub(super) fn pausa(t: &Tarea, n: u32) -> Result<(), Fallo> {
    let hasta = Instant::now() + Duration::from_millis(250 << n.min(6));
    while Instant::now() < hasta {
        if t.parada() {
            return Err(Fallo::Parada);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

pub(super) fn con_reintentos(t: &Tarea, url: &str, c: &Credencial, rango: Rango) -> Result<ureq::Response, Fallo> {
    let mut n = 0;
    loop {
        if t.parada() {
            return Err(Fallo::Parada);
        }
        match pedir(url, c, rango) {
            Ok(r) => return Ok(r),
            Err(e) => {
                let (txt, otra) = explicar(e);
                n += 1;
                if !otra || n >= REINTENTOS {
                    return Err(Fallo::Error(txt));
                }
                pausa(t, n)?;
            }
        }
    }
}

fn bajar(m: &Arc<Motor>, t: &Arc<Tarea>) -> Result<(), Fallo> {
    let d = t.datos();
    std::fs::create_dir_all(&d.carpeta)?;
    if torrent::es_magnet(&d.url) {
        return torrent::bajar(m, t, torrent::Fuente::Magnet(d.url.clone()));
    }
    if super::ftp::es_ftp(&d.url) {
        super::ftp::bajar(m, t)?;
        return terminar(t);
    }
    if !es_enlace(&d.url) {
        return torrent::bajar(m, t, torrent::Fuente::Archivo(std::fs::read(&d.url)?));
    }
    if let Some(u) = paginas::directo(&d.url).filter(|_| !d.guardar_pagina) {
        llave(&t.d).url = u;
        return bajar(m, t);
    }
    if !d.guardar_pagina && d.clave.is_empty() {
        if let Some(h) = sitios::escanear(t, &d.url) {
            return resolver(m, t, h?);
        }
    }
    if let Some(r) = sitios::mega_enlace(&d.url, &d.clave) {
        let (real, clave, nombre, _) = r?;
        let mut g = llave(&t.d);
        (g.real, g.clave) = (real, clave);
        if !g.nombre_fijo && g.bajado == 0 && !nombre.is_empty() {
            g.nombre = nombre;
        }
    } else if d.url.contains("mediafire.com/file/") {
        let mut b = Vec::new();
        con_reintentos(t, &d.url, &d.credencial(), None)?.into_reader().take(4 << 20).read_to_end(&mut b)?;
        llave(&t.d).real = sitios::mediafire_directo(&String::from_utf8_lossy(&b)).ok_or(Fallo::Pagina)?;
    }
    let d = t.datos();
    let directa = d.direccion().to_string();
    let cred = d.credencial();
    let r = match con_reintentos(t, &directa, &cred, Some((0, Some(0)))) {
        Ok(r) => r,
        // Hay servidores que rechazan pedir un pedazo (y con un archivo vacio siempre): se pide entero.
        Err(Fallo::Error(_)) if !t.parada() => con_reintentos(t, &directa, &cred, None)?,
        Err(e) => return Err(e),
    };
    let final_url = r.get_url().to_string();
    let tipo = r.content_type().to_lowercase();
    let reanudable = r.status() == 206;
    let total = if reanudable { r.header("Content-Range").and_then(|c| c.rsplit('/').next()).and_then(|n| n.trim().parse().ok()).unwrap_or(0) } else { r.header("Content-Length").and_then(|n| n.parse().ok()).unwrap_or(0) };
    let marca = r.header("ETag").or_else(|| r.header("Last-Modified")).filter(|_| d.clave.is_empty()).unwrap_or("").to_string();
    let adjunto = r.header("Content-Disposition").is_some_and(|c| c.to_lowercase().contains("attachment"));
    if tipo.contains("bittorrent") || (nombre_de_url(&final_url).to_lowercase().ends_with(".torrent") && !tipo.contains("html")) {
        let mut b = Vec::new();
        con_reintentos(t, &final_url, &cred, None)?.into_reader().take(32 << 20).read_to_end(&mut b)?;
        return torrent::bajar(m, t, torrent::Fuente::Archivo(b));
    }
    if matches!(tipo.as_str(), "text/html" | "application/xhtml+xml") && !adjunto && !d.guardar_pagina && !paginas::pide_pagina(&final_url) {
        // Se esperaba un archivo y llego una pagina. Si enlaza uno solo, es ese.
        let mut b = Vec::new();
        con_reintentos(t, &directa, &cred, None)?.into_reader().take(4 << 20).read_to_end(&mut b)?;
        let mut l = paginas::archivos(&String::from_utf8_lossy(&b), &final_url);
        if l.is_empty() && d.real.is_empty() && d.referer.is_empty() {
            // Puede armarse con JavaScript: se mira ya cargada, sin mostrarla.
            let busca = |h: &str| !paginas::archivos(h, &final_url).is_empty();
            match navegador::leer(&final_url, "", "document.documentElement.outerHTML", busca, &|| t.parada()) {
                Ok(h) => l = paginas::archivos(&h.texto, &final_url),
                Err(Fallo::Parada) => return Err(Fallo::Parada),
                Err(_) => {}
            }
        }
        // `cookies` vacio: si ya venia de la pagina, seguir sus enlaces daria vueltas.
        return match &l[..] {
            [uno] if *uno != d.url && d.referer.is_empty() => {
                let mut g = llave(&t.d);
                g.referer = std::mem::replace(&mut g.url, uno.clone());
                g.nombre = nombre_de_url(uno);
                drop(g);
                bajar(m, t)
            }
            [_, _, ..] if d.referer.is_empty() => {
                let lista = l.iter().map(|u| Elemento { nombre: nombre_de_url(u), url: u.clone(), referer: final_url.clone(), ..Default::default() }).collect();
                resolver(m, t, sitios::Hallado { nombre: d.nombre.clone(), lista })
            }
            _ => Err(Fallo::Pagina),
        };
    }
    let hls = tipo.contains("mpegurl") || final_url.split(['?', '#']).next().unwrap_or("").to_lowercase().ends_with(".m3u8");
    if d.bajado == 0 || !d.parcial().exists() {
        let nombre = if d.nombre_fijo || !d.clave.is_empty() {
            d.nombre.clone()
        } else {
            let mut n = r.header("Content-Disposition").and_then(nombre_de_cabecera).unwrap_or_else(|| {
                let a = nombre_de_url(&final_url);
                if Path::new(&a).extension().is_some() { a } else { d.nombre.clone() }
            });
            if Path::new(&n).extension().is_none() {
                if let Some(x) = extension_de(&tipo) {
                    n = format!("{n}.{x}");
                }
            }
            n
        };
        let mut g = llave(&t.d);
        let _ = std::fs::remove_file(g.parcial());
        g.nombre = limpiar(&nombre);
        g.bajado = 0;
        g.tramos.clear();
        g.hls = None;
    }
    drop(r);
    if hls {
        super::hls::bajar(m, t, &final_url)?;
    } else {
        bajar_archivo(m, t, total, reanudable && total > 0, marca)?;
    }
    terminar(t)
}

/// Lo que se encontro en una carpeta: uno solo se baja de una vez; si son varios, se elige.
fn resolver(m: &Arc<Motor>, t: &Arc<Tarea>, h: sitios::Hallado) -> Result<(), Fallo> {
    if h.lista.is_empty() {
        return Err(Fallo::Pagina);
    }
    let mut g = llave(&t.d);
    if let [e] = &h.lista[..] {
        g.url = e.url.clone();
        (g.referer, g.cookies, g.agente, g.clave) = (e.referer.clone(), e.cookies.clone(), e.agente.clone(), e.clave.clone());
        if !g.nombre_fijo {
            g.nombre = limpiar(e.nombre.rsplit('/').next().unwrap_or(&e.nombre));
            g.nombre_fijo = true;
        }
        drop(g);
        return bajar(m, t);
    }
    if !h.nombre.is_empty() && !g.nombre_fijo {
        g.nombre = limpiar(&h.nombre);
    }
    g.total = h.lista.iter().map(|e| e.tam).sum();
    g.elementos = h.lista;
    Err(Fallo::Elegir)
}

fn bajar_archivo(m: &Arc<Motor>, t: &Arc<Tarea>, total: u64, reanudable: bool, marca: String) -> Result<(), Fallo> {
    let (parcial, conexiones) = {
        let mut d = llave(&t.d);
        let mismo = reanudable && d.total == total && d.marca == marca && !d.tramos.is_empty() && d.parcial().exists();
        d.total = total;
        d.marca = marca;
        d.reanudable = reanudable;
        for x in d.tramos.iter_mut() {
            x.tomado = false;
        }
        if !mismo {
            let _ = std::fs::remove_file(d.parcial());
            let n = if reanudable { (d.conexiones.max(1) as u64).min(total / MIN_PARTIR + 1) } else { 1 };
            let fin = if total > 0 { total } else { u64::MAX };
            d.tramos = (0..n).map(|i| Tramo { pos: total / n * i, fin: if i + 1 == n { fin } else { total / n * (i + 1) }, tomado: false }).collect();
        }
        d.bajado = bajado_de(&d);
        (d.parcial(), if reanudable { d.conexiones.max(1) } else { 1 })
    };
    let f = OpenOptions::new().create(true).write(true).truncate(false).open(&parcial)?;
    if total > 0 {
        f.set_len(total)?;
    }
    let fallo: Mutex<Option<Fallo>> = Mutex::new(None);
    std::thread::scope(|s| {
        for i in 0..conexiones {
            let (f, fallo) = (&f, &fallo);
            s.spawn(move || {
                // Escalonadas: hay servidores que cortan si llegan todas a la vez.
                std::thread::sleep(Duration::from_millis(40 * i as u64));
                t.conexiones.fetch_add(1, Relaxed);
                while let Some(k) = tomar(t) {
                    let r = bajar_tramo(m, t, f, k);
                    if let Some(x) = llave(&t.d).tramos.get_mut(k) {
                        x.tomado = false;
                    }
                    if let Err(e) = r {
                        // Esta conexion se retira; si otra sigue viva, toma lo que falta.
                        *llave(fallo) = Some(e);
                        break;
                    }
                }
                t.conexiones.fetch_sub(1, Relaxed);
            });
        }
    });
    if t.parada() {
        return Err(Fallo::Parada);
    }
    if t.datos().tramos.iter().any(|x| x.pos < x.fin) {
        return Err(llave(&fallo).take().unwrap_or(Fallo::Error(crate::i18n::tr("La conexión se cortó.").into())));
    }
    f.sync_all()?;
    Ok(())
}

fn bajado_de(d: &Datos) -> u64 {
    if d.total == 0 {
        return d.tramos.first().map(|t| t.pos).unwrap_or(0);
    }
    d.total - d.tramos.iter().map(|t| t.fin.saturating_sub(t.pos)).sum::<u64>().min(d.total)
}

/// Un tramo libre o, si no queda, la mitad del mas largo.
fn tomar(t: &Tarea) -> Option<usize> {
    if t.parada() {
        return None;
    }
    let mut d = llave(&t.d);
    if let Some(i) = d.tramos.iter().position(|x| !x.tomado && x.pos < x.fin) {
        d.tramos[i].tomado = true;
        return Some(i);
    }
    if !d.reanudable {
        return None;
    }
    let i = (0..d.tramos.len()).max_by_key(|i| d.tramos[*i].fin.saturating_sub(d.tramos[*i].pos))?;
    let (pos, fin) = (d.tramos[i].pos, d.tramos[i].fin);
    let falta = fin.saturating_sub(pos);
    if falta < MIN_PARTIR * 2 {
        return None;
    }
    let medio = pos + falta / 2;
    d.tramos[i].fin = medio;
    // Se reusa un tramo terminado para que la lista no crezca sin fin.
    let nuevo = Tramo { pos: medio, fin, tomado: true };
    if let Some(k) = d.tramos.iter().position(|x| !x.tomado && x.pos >= x.fin) {
        d.tramos[k] = nuevo;
        Some(k)
    } else {
        d.tramos.push(nuevo);
        Some(d.tramos.len() - 1)
    }
}

fn bajar_tramo(m: &Motor, t: &Tarea, f: &File, k: usize) -> Result<(), Fallo> {
    let mut fallos = 0;
    let mut buf = vec![0u8; BLOQUE];
    loop {
        let (url, cred, pos, fin, reanudable) = {
            let mut d = llave(&t.d);
            if !d.reanudable {
                // Sin reanudar, cada intento parte de cero.
                d.tramos[k].pos = 0;
                d.bajado = 0;
            }
            (d.direccion().to_string(), d.credencial(), d.tramos[k].pos, d.tramos[k].fin, d.reanudable)
        };
        let clave = llave(&t.d).clave.clone();
        if pos >= fin {
            return Ok(());
        }
        let motivo = match pedir(&url, &cred, reanudable.then_some((pos, Some(fin.saturating_sub(1))))) {
            Ok(r) if reanudable && (r.status() != 206 || !r.header("Content-Range").unwrap_or("").replace("bytes ", "").starts_with(&format!("{pos}-"))) => {
                return Err(Fallo::Error(crate::i18n::tr("El servidor dejó de aceptar descargas por partes.").into()));
            }
            Ok(r) => {
                let mut r = r.into_reader();
                loop {
                    if t.parada() {
                        return Err(Fallo::Parada);
                    }
                    let n = match r.read(&mut buf) {
                        Ok(0) => {
                            let mut d = llave(&t.d);
                            if d.total == 0 {
                                // Sin tamano conocido, el final es donde termina.
                                d.tramos[k].fin = d.tramos[k].pos;
                                return Ok(());
                            }
                            break crate::i18n::tr("La conexión se cortó.").to_string();
                        }
                        Ok(n) => n,
                        Err(e) => break e.to_string(),
                    };
                    let (pos, fin) = {
                        let d = llave(&t.d);
                        (d.tramos[k].pos, d.tramos[k].fin)
                    };
                    let n = (n as u64).min(fin.saturating_sub(pos)) as usize;
                    if !clave.is_empty() {
                        sitios::mega_descifrar(&clave, pos, &mut buf[..n]);
                    }
                    let mut escrito = 0;
                    while escrito < n {
                        escrito += f.seek_write(&buf[escrito..n], pos + escrito as u64)?;
                    }
                    let listo = {
                        let mut d = llave(&t.d);
                        // Otra conexion pudo partir este tramo mientras se escribia: lo de mas alla es suyo.
                        let nueva = (pos + n as u64).min(d.tramos[k].fin);
                        d.bajado += nueva - pos;
                        d.tramos[k].pos = nueva;
                        nueva >= d.tramos[k].fin
                    };
                    t.contador.fetch_add(n as u64, Relaxed);
                    m.sucio.store(true, Relaxed);
                    fallos = 0;
                    if listo {
                        return Ok(());
                    }
                    m.gastar(n);
                }
            }
            Err(e) => {
                let (txt, otra) = explicar(e);
                if !otra {
                    return Err(Fallo::Error(txt));
                }
                txt
            }
        };
        fallos += 1;
        if fallos >= REINTENTOS {
            return Err(Fallo::Error(motivo));
        }
        pausa(t, fallos)?;
    }
}

/// Un nombre que no exista todavia en la carpeta.
pub(super) fn libre(carpeta: &Path, nombre: &str) -> PathBuf {
    let (base, ext) = partir(nombre);
    let mut destino = carpeta.join(nombre);
    let mut k = 2;
    while destino.exists() {
        destino = carpeta.join(if ext.is_empty() { format!("{base} ({k})") } else { format!("{base} ({k}).{ext}") });
        k += 1;
    }
    destino
}

pub(super) fn mudar(de: &Path, a: &Path) -> std::io::Result<()> {
    // El antivirus puede tener el archivo tomado un momento.
    let mut r = std::fs::rename(de, a);
    for _ in 0..20 {
        if r.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
        r = std::fs::rename(de, a);
    }
    r
}

/// Le pone su nombre definitivo y la marca de «viene de internet».
fn terminar(t: &Tarea) -> Result<(), Fallo> {
    let d = t.datos();
    let destino = libre(&d.carpeta, &d.nombre);
    mudar(&d.parcial(), &destino)?;
    let mut zona = destino.as_os_str().to_owned();
    zona.push(":Zone.Identifier");
    let _ = std::fs::write(PathBuf::from(zona), format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={}\r\n", con_usuario(&d.url).0.split(['?', '#']).next().unwrap_or("")));
    let tam = std::fs::metadata(&destino).map(|m| m.len()).unwrap_or(d.bajado);
    let mut g = llave(&t.d);
    g.nombre = destino.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    g.bajado = tam;
    g.total = tam;
    Ok(())
}

fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

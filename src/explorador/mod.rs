//! Vantel Explorador (Fase 1): ventana propia con pestanas, doble panel, panel lateral, ruta por
//! segmentos, lista o cuadricula de archivos, arrastrar y soltar, y operaciones de archivo.
//!
//! Corre en su propio proceso (`vantel.exe --explorador [ruta]`), asi un problema aqui nunca
//! toca la barra. Se dibuja con el mismo motor de Vantel (Direct2D + DirectComposition) sobre el
//! fondo Mica de Windows 11, sin barra de titulo del sistema: las pestanas van arriba como en el
//! Explorador de Windows 11 y se arrastra la ventana desde el espacio libre de esa franja.
//!
//! Modulos: `datos` (leer carpetas, iconos, unidades), `ops` (copiar, mover, borrar, portapapeles),
//! `campo` (texto editable), `dibujo` (todo lo que se pinta), `ventana` (mouse y teclado) y
//! `arrastre` (arrastrar y soltar con otras ventanas).
//!
//! Solo funciona en Windows 11 (build 22000 o superior); en Windows 10 avisa y sale.

pub mod arrastre;
pub mod campo;
pub mod datos;
pub(crate) mod dentro;
pub(crate) mod papelera;
mod responder;
mod dibujo;
pub mod biblioteca;
pub mod comprimir;
pub mod empaque;
pub mod indice;
pub(crate) mod vistas;
pub mod iconos;
mod herramientas;
mod detalles;
pub mod masivo;
pub mod ops;
mod renombrado;
pub mod historial;
mod ventana;
mod vista;
mod vigia;
mod extras;
mod git;
mod grupos;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::render::{rect, Gpu, Surface};
use campo::Campo;
use datos::{Columna, Item, Lugar};
use ops::Tipo;

const CLASE: PCWSTR = w!("Vantel_Explorador");
const WM_LISTA: u32 = WM_APP + 40;
const WM_TAM: u32 = WM_APP + 42;
/// Termino el cambio de nombre de una unidad (en otro hilo).
const WM_UNIDAD: u32 = WM_APP + 61;
const TIMER_ANIM: usize = 1;
const TIMER_CURSOR: usize = 2;

/// Medidas en puntos (antes de la escala del monitor).
const TITULO: f32 = 42.0;
const BARRA: f32 = 50.0;
/// Barra de herramientas (sobre la lista).
const HERR: f32 = 44.0;
/// Ancho del panel de detalles.
const DET_W: f32 = 300.0;
const LATERAL: f32 = 236.0;
const CABECERA: f32 = 32.0;
const ESTADO: f32 = 30.0;

/// Modo «Guardar como» / «Abrir» para otras apps de Vantel (Notas): el explorador elige un
/// archivo y escribe su ruta en `salida` (vacio o sin archivo = cancelado).
pub(crate) struct Selector {
    pub guardar: bool,
    pub salida: PathBuf,
    /// Ventana que pidio elegir (de otro proceso; 0 = ninguna).
    pub duenia: isize,
}
static SELECTOR: std::sync::OnceLock<Selector> = std::sync::OnceLock::new();
static SELECTOR_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub(crate) fn selector() -> Option<&'static Selector> {
    SELECTOR.get()
}

/// Alto de la barra de abajo (mas alta en el modo selector: lleva el nombre y los botones).
pub(super) fn alto_estado() -> f32 {
    if selector().is_some() { 64.0 } else { ESTADO }
}

/// Antes de cerrar el selector: pasa el frente a la ventana que lo pidio. Solo puede hacerlo quien
/// tiene el frente; si se espera a que este proceso termine, Windows activa otra ventana cualquiera
/// y ya no deja que la duenia se ponga delante.
pub(super) fn devolver_foco() {
    let Some(s) = selector().filter(|s| s.duenia != 0) else { return };
    let (yo, h) = (HWND(SELECTOR_HWND.load(Ordering::Relaxed) as *mut _), HWND(s.duenia as *mut _));
    unsafe {
        if GetForegroundWindow() == yo && IsWindow(h).as_bool() {
            // Estaba deshabilitada mientras se elegia: asi Windows no la activaria.
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(h, true);
            let _ = SetForegroundWindow(h);
        }
    }
}

/// Termina el modo selector: deja la ruta elegida (o nada) y cierra la ventana.
pub(super) fn sel_terminar(r: Option<PathBuf>) {
    let Some(s) = selector() else { return };
    let _ = std::fs::write(&s.salida, r.map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
    let h = HWND(SELECTOR_HWND.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

fn sel_preguntar(texto: &str) -> bool {
    let h = HWND(SELECTOR_HWND.load(Ordering::Relaxed) as *mut _);
    unsafe { MessageBoxW(h, &HSTRING::from(texto), crate::i18n::w("Vantel"), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

fn sel_avisar(texto: &str) {
    let h = HWND(SELECTOR_HWND.load(Ordering::Relaxed) as *mut _);
    unsafe {
        MessageBoxW(h, &HSTRING::from(texto), crate::i18n::w("Vantel"), MB_OK | MB_ICONINFORMATION);
    }
}

/// Se eligio un archivo (doble clic o Enter sobre el).
pub(super) fn sel_archivo(r: PathBuf) {
    let Some(s) = selector() else { return };
    if s.guardar && r.exists() && !sel_preguntar(&crate::i18n::fmt("«{}» ya existe. ¿Quieres reemplazarlo?", &[&r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()])) {
        return;
    }
    sel_terminar(Some(r));
}

/// Boton Guardar / Abrir de la barra del selector.
pub(super) fn sel_aceptar() {
    let Some(s) = selector() else { return };
    let Some((carpeta, nombre, marcado)) = con(|e| {
        if e.foco == Foco::Nombre {
            e.nombre = e.campo.texto.clone();
            e.foco = Foco::Lista;
        }
        let p = e.pest_ref();
        let marcado = p.item_foco().filter(|i| !i.dir).map(|i| i.ruta.clone());
        (p.ruta().to_path_buf(), e.nombre.trim().to_string(), marcado)
    }) else { return };
    if !nombre.is_empty() {
        let r = carpeta.join(&nombre);
        if r.is_dir() {
            con(|e| e.nombre.clear());
            ir(r);
            return;
        }
        if !carpeta.is_dir() {
            sel_avisar(crate::i18n::tr("Elige primero una carpeta donde guardar."));
            return;
        }
        if !s.guardar && !r.is_file() {
            sel_avisar(&crate::i18n::fmt("No se encontró «{}».", &[&nombre]));
            return;
        }
        sel_archivo(r);
    } else if let (false, Some(r)) = (s.guardar, marcado) {
        sel_terminar(Some(r));
    } else {
        sel_avisar(crate::i18n::tr("Escribe un nombre para el archivo."));
    }
}
const BOTON_VENTANA: f32 = 46.0;
const COL_FECHA: f32 = 150.0;
const COL_TIPO: f32 = 170.0;
const COL_TAM: f32 = 96.0;
const COL_DET: f32 = 170.0;
/// Separacion entre los dos paneles.
const DIVISION: f32 = 6.0;

mod g {
    pub const ATRAS: char = '\u{E72B}';
    pub const ADELANTE: char = '\u{E72A}';
    pub const ARRIBA: char = '\u{E74A}';
    pub const RECARGAR: char = '\u{E72C}';
    pub const BUSCAR: char = '\u{E721}';
    pub const MAS: char = '\u{E710}';
    pub const CERRAR: char = '\u{E8BB}';
    pub const CHEVRON: char = '\u{E76C}';
    pub const FLECHA_ARRIBA: char = '\u{E70E}';
    pub const FLECHA_ABAJO: char = '\u{E70D}';
    pub const LISTA: char = '\u{E8FD}';
    pub const CUADRICULA: char = '\u{E80A}';
    pub const DOBLE: char = '\u{E89F}';
}

static GENERACION: AtomicU64 = AtomicU64::new(1);

type Resultado = (u64, u64, Result<Vec<Item>, String>);
fn pendientes() -> &'static Mutex<Vec<Resultado>> {
    static P: std::sync::OnceLock<Mutex<Vec<Resultado>>> = std::sync::OnceLock::new();
    P.get_or_init(|| Mutex::new(Vec::new()))
}
fn tamanos() -> &'static Mutex<Vec<(PathBuf, u64)>> {
    static P: std::sync::OnceLock<Mutex<Vec<(PathBuf, u64)>>> = std::sync::OnceLock::new();
    P.get_or_init(|| Mutex::new(Vec::new()))
}

pub(crate) struct Pestana {
    id: u64,
    historia: Vec<PathBuf>,
    pos: usize,
    items: Vec<Item>,
    /// Indices de `items` que se ven (filtro y ocultos aplicados), en orden.
    vista: Vec<usize>,
    /// Seleccion: indices de `items`.
    sel: HashSet<usize>,
    /// Elemento con el foco del teclado (indice en `vista`).
    foco: Option<usize>,
    /// Inicio de una seleccion con Shift (indice en `vista`).
    ancla: Option<usize>,
    scroll: f32,
    scroll_obj: f32,
    cargando: bool,
    error: Option<String>,
    gen: u64,
    filtro: String,
    /// Nombres a marcar cuando llegue la lista (al recargar o al crear algo).
    reseleccionar: Vec<String>,
    /// Carpeta de la que se vino (se marca al subir o volver).
    venia_de: Option<PathBuf>,
    /// Recarga por un cambio de afuera: no mover la lista ni el foco.
    mantener: bool,
    /// Fijada: va primero y no se cierra por accidente.
    fija: bool,
    /// Titulo y primer elemento de cada grupo de `vista` (vacio: sin grupos).
    grupos: Vec<(String, usize)>,
}

impl Pestana {
    fn nueva(ruta: PathBuf) -> Self {
        Self {
            id: GENERACION.fetch_add(1, Ordering::Relaxed),
            historia: vec![ruta],
            pos: 0,
            items: Vec::new(),
            vista: Vec::new(),
            sel: HashSet::new(),
            foco: None,
            ancla: None,
            scroll: 0.0,
            scroll_obj: 0.0,
            cargando: false,
            error: None,
            gen: 0,
            filtro: String::new(),
            reseleccionar: Vec::new(),
            venia_de: None,
            mantener: false,
            fija: false,
            grupos: Vec::new(),
        }
    }
    fn ruta(&self) -> &Path {
        &self.historia[self.pos]
    }
    fn seleccionados(&self) -> Vec<PathBuf> {
        let mut v: Vec<usize> = self.sel.iter().copied().collect();
        v.sort();
        v.into_iter().filter_map(|i| self.items.get(i).map(|x| x.ruta.clone())).collect()
    }
    fn item_foco(&self) -> Option<&Item> {
        self.foco.and_then(|f| self.vista.get(f)).and_then(|i| self.items.get(*i))
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Foco {
    Lista,
    Ruta,
    Buscar,
    Renombrar(PathBuf),
    /// Cambiando el nombre de una etiqueta en el panel lateral.
    Etiqueta(usize),
    /// Cambiando la etiqueta (nombre) de una unidad en el panel lateral.
    Unidad(PathBuf),
    /// Escribiendo el nombre del archivo (modo selector).
    Nombre,
}

#[derive(Clone, PartialEq, Debug)]
enum Zona {
    Tab(usize),
    TabCerrar(usize),
    TabNueva,
    Min,
    Max,
    Cerrar,
    Atras,
    Adelante,
    Arriba,
    Recargar,
    Segmento(PathBuf),
    Ruta,
    Buscar,
    Lugar(PathBuf),
    Papelera,
    /// (panel, columna)
    Columna(usize, Columna),
    /// (panel, indice en la vista)
    Fila(usize, usize),
    /// Algo de las columnas de al lado.
    Vecina(PathBuf),
    /// Espacio libre de un panel.
    Lista(usize),
    /// Boton de la barra de herramientas o del panel de detalles (ver `herramientas::accion`).
    Herr(u8),
    /// Flecha de la ruta: muestra las subcarpetas de esa carpeta.
    Chevron(PathBuf),
    /// Titulo de una seccion del panel lateral (se pliega).
    Seccion(u8),
    /// Sugerencia del buscador (como en Alt+Espacio).
    Sug(usize),
    /// Modo selector: campo del nombre y botones.
    SelNombre,
    SelAceptar,
    SelCancelar,
}

pub(crate) struct Ex {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    pestanas: Vec<Pestana>,
    activa: usize,
    /// Segundo panel (doble panel): una carpeta propia con su historial.
    derecha: Option<Pestana>,
    /// Panel con el foco: 0 = el de las pestanas, 1 = el derecho.
    lado: usize,
    col: Columna,
    asc: bool,
    foco: Foco,
    campo: Campo,
    cursor_vis: bool,
    hover: Option<Zona>,
    /// Globo con el nombre del boton bajo el mouse.
    globo: crate::globo::Estado,
    zonas: Vec<(Zona, D2D_RECT_F)>,
    favoritos: Vec<Lugar>,
    unidades: Vec<Lugar>,
    /// Carpetas de OneDrive, Google Drive y otras.
    nubes: Vec<Lugar>,
    iconos: HashMap<String, Option<ID2D1Bitmap1>>,
    /// Parte util (sin borde transparente) de cada miniatura.
    recortes: HashMap<String, D2D_RECT_F>,
    cfg: crate::config::Config,
    aviso: Option<(String, Instant, bool)>,
    /// Lo cortado al portapapeles desde aqui: se dibuja mas tenue hasta pegarlo o copiar otra cosa.
    cortados: std::collections::HashSet<PathBuf>,
    /// Sugerencias del buscador mientras se escribe, y la marcada con las flechas.
    sug: Vec<crate::indice::Entrada>,
    sug_sel: Option<usize>,
    /// Pestana que se arrastra para reordenar o sacar a otra ventana.
    arrastre: Option<usize>,
    /// Recuadro de seleccion arrastrando desde un espacio vacio: (panel, x0, y0, x1, y1, lo que
    /// ya estaba marcado si se empezo con Ctrl).
    marco: Option<(usize, f32, f32, f32, f32, HashSet<usize>)>,
    /// Fila apretada que puede empezar un arrastre: (panel, indice, x, y).
    toma: Option<(usize, usize, i32, i32)>,
    /// Donde se soltaria lo que se arrastra (se resalta).
    soltar_en: Option<Zona>,
    /// Letras escritas en la lista para saltar a un nombre.
    salto: (String, Instant),
    tam_carpetas: HashMap<PathBuf, u64>,
    calculando: HashSet<PathBuf>,
    /// Vista previa rapida abierta (Espacio).
    previa: Option<vista::Previa>,
    /// Carpetas fijadas por el usuario (van despues de las carpetas conocidas).
    fijados: Vec<Lugar>,
    /// Etiquetas de cada ruta (en minusculas), para los puntos de color.
    etiquetas: HashMap<String, Vec<u8>>,
    /// Nombres de las 7 etiquetas.
    nombres_etiquetas: Vec<String>,
    /// Color de cada etiqueta por indice (0 = borrada).
    colores_etiquetas: Vec<u32>,
    /// Unidad a la que se le esta cambiando el nombre (y el nombre nuevo), mientras Windows trabaja.
    unidad_cambiando: Option<(PathBuf, String)>,
    /// Iconos y miniaturas pedidos a los hilos que todavia no llegan.
    pedidos: HashSet<String>,
    /// Secciones del panel lateral plegadas.
    plegadas: HashSet<u8>,
    /// Desplazamiento del panel lateral.
    lat_scroll: f32,
    /// Informacion del panel de detalles.
    det: Option<detalles::Info>,
    /// Hash del archivo: (ruta, None mientras se calcula).
    hashes: Option<(PathBuf, Option<Vec<(String, String)>>)>,
    /// Nombre del archivo en el modo selector (Guardar como / Abrir).
    nombre: String,
}

impl Ex {
    #[allow(clippy::too_many_arguments)]
    fn nuevo(hwnd: HWND, gpu: Gpu, dpi: f32, cfg: crate::config::Config, pestanas: Vec<Pestana>, activa: usize, derecha: Option<Pestana>, nombre: String) -> Self {
        Ex {
            nubes: extras::nubes(),
            hwnd,
            gpu,
            surface: None,
            dpi,
            pestanas,
            activa,
            derecha,
            lado: 0,
            col: Columna::Nombre,
            asc: true,
            foco: Foco::Lista,
            campo: Campo::default(),
            cursor_vis: true,
            hover: None,
            zonas: Vec::new(),
            favoritos: datos::carpetas_usuario(),
            unidades: datos::unidades(),
            iconos: HashMap::new(),
            recortes: HashMap::new(),
            cfg,
            aviso: None,
            cortados: Default::default(),
            sug: Vec::new(),
            sug_sel: None,
            arrastre: None,
            toma: None,
            soltar_en: None,
            salto: (String::new(), Instant::now()),
            tam_carpetas: HashMap::new(),
            calculando: HashSet::new(),
            previa: None,
            fijados: Vec::new(),
            etiquetas: HashMap::new(),
            nombres_etiquetas: Vec::new(),
            colores_etiquetas: Vec::new(),
            unidad_cambiando: None,
            pedidos: HashSet::new(),
            plegadas: HashSet::new(),
            lat_scroll: 0.0,
            det: None,
            hashes: None,
            marco: None,
            globo: Default::default(),
            nombre,
        }
    }
    /// Carpeta del panel con el foco.
    fn pest(&mut self) -> &mut Pestana {
        if self.lado == 1 && self.derecha.is_some() {
            return self.derecha.as_mut().unwrap();
        }
        &mut self.pestanas[self.activa]
    }
    fn pest_ref(&self) -> &Pestana {
        match (&self.derecha, self.lado) {
            (Some(d), 1) => d,
            _ => &self.pestanas[self.activa],
        }
    }
    /// Carpeta de un panel (0 o 1).
    fn panel(&self, lado: usize) -> &Pestana {
        match (&self.derecha, lado) {
            (Some(d), 1) => d,
            _ => &self.pestanas[self.activa],
        }
    }
    fn panel_mut(&mut self, lado: usize) -> &mut Pestana {
        if lado == 1 && self.derecha.is_some() {
            return self.derecha.as_mut().unwrap();
        }
        &mut self.pestanas[self.activa]
    }
    fn por_id(&mut self, id: u64) -> Option<&mut Pestana> {
        if self.derecha.as_ref().map(|d| d.id) == Some(id) {
            return self.derecha.as_mut();
        }
        self.pestanas.iter_mut().find(|p| p.id == id)
    }
    fn iconos_grandes(&self) -> bool {
        self.cfg.explorador.iconos
    }
}

thread_local! {
    static E: RefCell<Option<Ex>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Ex) -> R) -> Option<R> {
    E.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Build de Windows (22000 o mas = Windows 11).
fn build_windows() -> u32 {
    let mut buf = [0u16; 32];
    let mut tam = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut tam),
        )
    };
    if r.is_err() {
        return 0;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    String::from_utf16_lossy(&buf[..n]).trim().parse().unwrap_or(0)
}

pub fn disponible() -> bool {
    build_windows() >= 22000
}

/// Una accion del menu de Windows sobre un archivo, carpeta o unidad (por ejemplo, «eject»).
pub fn verbo_de_windows(ruta: &Path, verbo: &str) -> bool {
    herramientas::invocar_verbo(HWND::default(), &[ruta.to_path_buf()], verbo)
}

/// Punto de entrada del proceso `--explorador [ruta]`.
/// «Guardar como» / «Abrir» con el Explorador de Vantel (en su propio proceso, en modo selector).
/// Lo usan Notas y PDF. None si no se pudo abrir (usar el de Windows); Some(None) si se cancelo.
pub fn elegir(h: HWND, guardar: bool, carpeta: Option<PathBuf>, sugerido: Option<String>) -> Option<Option<PathBuf>> {
    if !disponible() {
        return None;
    }
    let carpeta = carpeta.or_else(|| std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Documents"))).unwrap_or_default();
    let salida = std::env::temp_dir().join(format!("vantel-selector-{}-{}.txt", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    let _ = std::fs::remove_file(&salida);
    let mut cmd = std::process::Command::new(crate::asociaciones::exe_para("--explorador"));
    cmd.arg("--explorador").arg(&carpeta).args(["--seleccionar", if guardar { "guardar" } else { "abrir" }]).arg("--salida").arg(&salida).arg("--duenia").arg((h.0 as isize).to_string());
    if let Some(n) = sugerido {
        cmd.arg("--nombre").arg(n);
    }
    let mut hijo = cmd.spawn().ok()?;
    // Modal: la ventana que lo pide queda quieta (pero se sigue pintando) hasta que el explorador se cierra.
    unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(h, false);
        loop {
            if !matches!(hijo.try_wait(), Ok(None)) {
                break;
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(h, true);
        let _ = SetForegroundWindow(h);
    }
    let r = std::fs::read_to_string(&salida).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).map(PathBuf::from);
    let _ = std::fs::remove_file(&salida);
    Some(r)
}

pub fn ejecutar(ruta: Option<PathBuf>) {
    // Lo abrio Windows en lugar de su Explorador: puede pedir algo que Vantel no muestra.
    let de_windows = std::env::args().any(|a| a == "--de-windows");
    let ruta = if de_windows {
        match crate::explorador_windows::recibir(&ruta.unwrap_or_default().to_string_lossy()) {
            Some(r) => r,
            None => return,
        }
    } else {
        ruta
    };
    // La raiz de una unidad entre comillas llega con la comilla pegada y sin su barra final.
    let ruta = ruta.map(|p| match p.to_string_lossy().trim_end_matches('"') {
        u if u.len() == 2 && u.ends_with(':') => PathBuf::from(format!("{u}\\")),
        u => PathBuf::from(u),
    });
    let cfg = crate::config::cargar();
    // --seleccionar guardar|abrir --nombre <archivo> --salida <archivo donde escribir la ruta>
    let args: Vec<String> = std::env::args().collect();
    let arg = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    if let (Some(modo), Some(salida)) = (arg("--seleccionar"), arg("--salida")) {
        let _ = SELECTOR.set(Selector { guardar: modo == "guardar", salida: PathBuf::from(salida), duenia: arg("--duenia").and_then(|d| d.parse().ok()).unwrap_or(0) });
    }
    let nombre_ini = arg("--nombre").unwrap_or_default();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // OLE (no solo COM): lo pide arrastrar y soltar.
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }
    if !disponible() {
        unsafe {
            MessageBoxW(None, crate::i18n::w("Vantel Archivos necesita Windows 11. En este equipo no está disponible."), w!("Vantel"), MB_ICONINFORMATION | MB_OK);
        }
        return;
    }
    let Ok(gpu) = Gpu::new() else {
        crate::config::log("Explorador: no se pudo iniciar la GPU.");
        return;
    };
    // Sin carpeta pedida y sin otra ventana abierta, las pestanas de la ultima vez.
    let sesion = if ruta.is_none() && SELECTOR.get().is_none() && cfg.explorador.recordar && unsafe { FindWindowW(CLASE, None) }.is_err() { extras::sesion() } else { None };
    // Sin carpeta pedida se abre «Este equipo» (o la carpeta personal, si asi se eligio).
    // Si piden un archivo, se abre su carpeta con el archivo marcado («Abrir ubicación»).
    let mut marcar: Vec<String> = ruta.as_ref().filter(|p| p.is_file()).and_then(|p| p.file_name()).map(|n| vec![n.to_string_lossy().to_string()]).unwrap_or_default();
    // --marcar <nombre> (se puede repetir): que dejar seleccionado.
    marcar.extend(args.windows(2).filter(|a| a[0] == "--marcar").map(|a| a[1].clone()));
    let ruta = ruta.filter(|p| !p.to_string_lossy().starts_with("--")).map(|p| if p.is_file() { p.parent().map(|d| d.to_path_buf()).unwrap_or(p) } else { p });
    let inicio = ruta.filter(|p| p.is_dir() || dentro::es_carpeta(p) || vistas::es_papelera(p)).unwrap_or_else(|| if cfg.explorador.inicio_equipo { vistas::equipo() } else { datos::inicio() });
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(ventana::wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(2 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // Centrada en el monitor del mouse (un poco corrida si ya hay otra ventana del explorador).
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcWork;
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        let (w, h) = ((mw as f32 * 0.72) as i32, (mh as f32 * 0.75) as i32);
        let corrido = if FindWindowW(CLASE, None).is_ok() { 32 } else { 0 };
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            CLASE,
            crate::i18n::w("Vantel Archivos"),
            // Sin WS_SYSMENU: si no, Windows dibuja sus propios botones debajo de los nuestros.
            WS_OVERLAPPED | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CAPTION,
            m.left + (mw - w) / 2 + corrido,
            m.top + (mh - h) / 2 + corrido,
            w,
            h,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        if de_windows && inicio.is_dir() {
            responder::anunciar(hwnd, &inicio);
        }
        let dpi = crate::aspecto::dpi(hwnd);
        SELECTOR_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        if let Some(s) = selector() {
            let _ = SetWindowTextW(hwnd, crate::i18n::w(if s.guardar { crate::i18n::tr("Guardar como") } else { crate::i18n::tr("Abrir") }));
        }
        let tm = crate::tema::por_id(&cfg.barra.estilo);
        // Fondo Mica, tema oscuro o claro, esquinas redondas.
        let oscuro: i32 = (!tm.claro) as i32;
        // Los menus del clic derecho, «Abrir con» y la barra siguen el tema (no siempre claros).
        crate::menus_segun_tema(!tm.claro);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let mica: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(38), &mica as *const _ as *const _, 4);
        let esquina = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &esquina as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        let doble = cfg.explorador.doble;
        let mut primera = Pestana::nueva(inicio.clone());
        primera.reseleccionar = marcar;
        let (pestanas, activa) = match sesion {
            Some((v, a)) => {
                let v = v.into_iter().map(|(r, fija)| Pestana { fija, ..Pestana::nueva(r) }).collect::<Vec<_>>();
                (v, a)
            }
            None => (vec![primera], 0),
        };
        GRUPO.with(|g| g.set(grupos::de_texto(&cfg.explorador.agrupar)));
        let (id_izq, id_der) = (pestanas[activa].id, if doble { Some(GENERACION.load(Ordering::Relaxed)) } else { None });
        let derecha = if doble { Some(Pestana::nueva(inicio)) } else { None };
        let ex = Ex::nuevo(hwnd, gpu, dpi, cfg, pestanas, activa, derecha, nombre_ini);
        E.with(|e| *e.borrow_mut() = Some(ex));
        // Fuerza el recalculo del marco (sin barra de titulo del sistema).
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        arrastre::registrar(hwnd);
        refrescar_biblioteca();
        indice::iniciar();
        cargar(id_izq, false);
        if let Some(id) = id_der {
            cargar(id, false);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        if de_windows {
            crate::explorador_windows::al_frente(hwnd);
        }
        crate::aspecto::seguir_ventana(hwnd);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        arrastre::quitar(hwnd);
        responder::retirar();
        indice::guardar_si_cambio();
    }
}

/// Windows pidio marcar un archivo de la carpeta con la que se abrio la ventana.
fn marcar_pedido(nombre: String) {
    static PEDIDOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let Ok(mut v) = PEDIDOS.lock() else { return };
    if v.contains(&nombre) {
        return;
    }
    v.push(nombre);
    let todos = v.clone();
    drop(v);
    let cargando = con(|e| {
        let p = e.pest();
        // Si la persona ya se fue a otra carpeta, no hay nada que marcar.
        if p.historia.len() > 1 {
            return true;
        }
        p.reseleccionar = todos;
        p.cargando
    });
    if cargando == Some(false) {
        cargar_actual(true);
    }
}

/// Vuelve a leer favoritos fijados y etiquetas (cambian desde el menu o desde otra ventana).
fn refrescar_biblioteca() {
    let d = biblioteca::cargar();
    let fijados: Vec<Lugar> = d.favoritos.iter().map(PathBuf::from).filter(|p| p.exists()).map(|p| Lugar { nombre: datos::nombre_de(&p), detalle: biblioteca::clase_anclado(&d, &p), ruta: p, uso: None, bytes: None }).collect();
    let colores = biblioteca::colores_etiquetas(&d);
    let nombres: Vec<String> = (0..colores.len()).map(|i| biblioteca::nombre_etiqueta(&d, i)).collect();
    let mapa: HashMap<String, Vec<u8>> = d.marcas.into_iter().map(|(k, (_, v))| (k, v)).collect();
    con(|e| {
        e.fijados = fijados;
        e.etiquetas = mapa;
        e.nombres_etiquetas = nombres;
        e.colores_etiquetas = colores;
    });
}

// ---------------------------------------------------------------------------------------------
// Navegacion y datos
// ---------------------------------------------------------------------------------------------

/// Lee en un hilo aparte la carpeta actual de la pestana `id`.
fn cargar(id: u64, conservar: bool) {
    let datos = con(|e| {
        let hwnd = e.hwnd;
        let p = e.por_id(id)?;
        if conservar && p.reseleccionar.is_empty() {
            p.reseleccionar = p.sel.iter().filter_map(|i| p.items.get(*i).map(|x| x.nombre.clone())).collect();
        }
        p.gen = GENERACION.fetch_add(1, Ordering::Relaxed);
        p.cargando = true;
        let r = (hwnd.0 as isize, p.gen, p.ruta().to_path_buf());
        // Lo pedido para la carpeta anterior ya no se ve.
        if !conservar {
            for k in iconos::vaciar() {
                e.pedidos.remove(&k);
            }
        }
        e.det = None;
        Some(r)
    })
    .flatten();
    let Some((h, gen, ruta)) = datos else { return };
    actualizar_vigia();
    extras::olvidar_detalles(&ruta);
    if con(|e| e.cfg.explorador.git).unwrap_or(false) && !vistas::es_virtual(&ruta) && !es_red(&ruta) {
        git::mirar(h, &ruta);
    }
    std::thread::spawn(move || {
        let r = if vistas::es_virtual(&ruta) { vistas::leer(&ruta) } else { datos::leer(&ruta) };
        if let Ok(mut v) = pendientes().lock() {
            v.push((id, gen, r));
        }
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_LISTA, WPARAM(0), LPARAM(0));
        }
    });
    pintar();
}

/// Recarga el panel con el foco.
fn cargar_actual(conservar: bool) {
    if let Some(id) = con(|e| e.pest_ref().id) {
        cargar(id, conservar);
    }
}

/// Recarga todo lo que muestra una carpeta (los dos paneles, si ven la misma).
fn cargar_visibles(conservar: bool) {
    let ids: Vec<u64> = con(|e| {
        let mut v = vec![e.pestanas[e.activa].id];
        if let Some(d) = &e.derecha {
            v.push(d.id);
        }
        v
    })
    .unwrap_or_default();
    for id in ids {
        cargar(id, conservar);
    }
}

/// Vigila las carpetas reales que se ven (los dos paneles), para recargarlas si cambian por fuera.
fn actualizar_vigia() {
    let Some((hwnd, rutas)) = con(|e| {
        let mut v = vec![e.pestanas[e.activa].ruta().to_path_buf()];
        if let Some(d) = &e.derecha {
            v.push(d.ruta().to_path_buf());
        }
        v.retain(|r| !vistas::es_virtual(r));
        (e.hwnd, v)
    }) else {
        return;
    };
    vigia::seguir(hwnd, rutas);
}

/// Algo cambio por fuera en carpetas que se ven: se recargan sin mover la lista.
fn recargar_cambiadas() {
    let cambiadas = vigia::cambiadas();
    let mut despues: Vec<PathBuf> = Vec::new();
    let ids: Vec<u64> = con(|e| {
        let mut v = Vec::new();
        let activa = e.pestanas[e.activa].id;
        let derecha = e.derecha.as_ref().map(|d| d.id);
        for id in std::iter::once(activa).chain(derecha) {
            let Some(p) = e.por_id(id) else { continue };
            if !cambiadas.iter().any(|c| c.as_path() == p.ruta()) {
                continue;
            }
            if p.cargando {
                // Ya se esta leyendo, quiza sin lo nuevo: se vuelve a mirar al terminar.
                despues.push(p.ruta().to_path_buf());
            } else {
                p.mantener = true;
                v.push(id);
            }
        }
        v
    })
    .unwrap_or_default();
    vigia::reavisar(despues);
    for id in ids {
        cargar(id, true);
    }
}

fn recibir_listas() {
    let lista: Vec<Resultado> = pendientes().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
    con(|e| {
        let (col, asc, primero, ocultos) = (e.col, e.asc, e.cfg.explorador.carpetas_primero, e.cfg.explorador.ocultos);
        let medidos = if col == Columna::Tam { e.tam_carpetas.clone() } else { HashMap::new() };
        for (id, gen, r) in lista {
            let Some(p) = e.por_id(id) else { continue };
            if p.gen != gen {
                continue;
            }
            p.cargando = false;
            let mantener = std::mem::take(&mut p.mantener);
            let foco_previo = p.foco;
            match r {
                Ok(mut v) => {
                    for i in v.iter_mut().filter(|i| i.dir) {
                        if let Some(t) = medidos.get(&i.ruta) {
                            i.tam = *t;
                        }
                    }
                    // Recientes y busqueda llegan en su orden (lo mas nuevo o lo mejor primero).
                    if vistas::ordena(p.ruta()) {
                        datos::ordenar(&mut v, col, asc, primero);
                    }
                    p.items = v;
                    p.error = None;
                }
                Err(err) => {
                    p.items.clear();
                    p.error = Some(err);
                }
            }
            p.sel.clear();
            filtrar(p, ocultos);
            // Marca lo pedido (recarga, carpeta nueva, carpeta de la que se vino).
            let marcar: Vec<String> = if !p.reseleccionar.is_empty() {
                std::mem::take(&mut p.reseleccionar)
            } else {
                p.venia_de.take().and_then(|v| v.file_name().map(|n| vec![n.to_string_lossy().to_string()])).unwrap_or_default()
            };
            p.foco = None;
            for n in &marcar {
                if let Some(k) = p.vista.iter().position(|i| p.items[*i].nombre.eq_ignore_ascii_case(n)) {
                    p.sel.insert(p.vista[k]);
                    p.foco = Some(k);
                }
            }
            if mantener && p.foco.is_none() && !p.vista.is_empty() {
                // Cambio de afuera sin nada marcado: el foco y el desplazamiento quedan donde estaban.
                p.foco = foco_previo.map(|f| f.min(p.vista.len() - 1));
            } else if p.foco.is_none() && !p.vista.is_empty() {
                p.foco = Some(0);
                p.scroll = 0.0;
                p.scroll_obj = 0.0;
            }
            p.ancla = p.foco;
        }
        for lado in 0..2 {
            asegurar_visible(e, lado);
        }
    });
    medir_solas();
    pintar();
}

/// Los tamaños ya medidos pasan a las carpetas de las listas (para ordenar por tamaño).
fn poner_tamanos(e: &mut Ex) {
    let m = &e.tam_carpetas;
    for i in e.pestanas.iter_mut().chain(e.derecha.iter_mut()).flat_map(|p| p.items.iter_mut()).filter(|i| i.dir) {
        if let Some(t) = m.get(&i.ruta) {
            i.tam = *t;
        }
    }
}

/// Unidad de red: medir sus carpetas seria lento y cargaria al servidor.
fn es_red(p: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let t = p.to_string_lossy();
    const REMOTA: u32 = 4;
    t.starts_with("\\\\") || t.get(..3).is_some_and(|r| unsafe { GetDriveTypeW(&HSTRING::from(r)) } == REMOTA)
}

/// Si esta activado, mide en segundo plano las carpetas que se ven, una por una y con prioridad baja.
/// Al cambiar de carpeta, lo que faltaba de la anterior se abandona.
fn medir_solas() {
    static TANDA: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
    let Some((h, rutas)) = con(|e| {
        if !e.cfg.explorador.tam_auto {
            return None;
        }
        let mut v: Vec<PathBuf> = Vec::new();
        for p in [Some(&e.pestanas[e.activa]), e.derecha.as_ref()].into_iter().flatten() {
            if !vistas::es_virtual(p.ruta()) && !dentro::mirando(p.ruta()) && !es_red(p.ruta()) {
                v.extend(p.vista.iter().map(|i| &p.items[*i]).filter(|i| i.dir && !e.tam_carpetas.contains_key(&i.ruta)).map(|i| i.ruta.clone()));
            }
        }
        e.calculando = v.iter().cloned().collect();
        Some((e.hwnd.0 as isize, v))
    })
    .flatten() else {
        return;
    };
    let no = Arc::new(AtomicBool::new(false));
    if let Some(antes) = TANDA.lock().ok().and_then(|mut t| t.replace(no.clone())) {
        antes.store(true, Ordering::Relaxed);
    }
    if rutas.is_empty() {
        return;
    }
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        for r in rutas {
            let t = datos::tamano_carpeta(&r, &no);
            if no.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(mut v) = tamanos().lock() {
                v.push((r, t));
            }
            let _ = PostMessageW(HWND(h as *mut _), WM_TAM, WPARAM(0), LPARAM(0));
        }
    });
}

thread_local! {
    /// Como se agrupa la lista en esta ventana.
    static GRUPO: std::cell::Cell<grupos::Por> = const { std::cell::Cell::new(grupos::Por::Nada) };
}

fn filtrar(p: &mut Pestana, ocultos: bool) {
    let q = crate::indice::plegar(p.filtro.trim());
    p.vista = (0..p.items.len())
        .filter(|i| {
            let it = &p.items[*i];
            (ocultos || !(it.oculto || it.sistema)) && (q.is_empty() || crate::indice::plegar(&it.nombre).contains(&q))
        })
        .collect();
    let por = if vistas::ordena(p.ruta()) { GRUPO.with(|g| g.get()) } else { grupos::Por::Nada };
    p.grupos = grupos::armar(&p.items, &mut p.vista, por);
    if let Some(f) = p.foco {
        if f >= p.vista.len() {
            p.foco = if p.vista.is_empty() { None } else { Some(p.vista.len() - 1) };
        }
    }
}

/// Va a una carpeta en el panel con el foco (agrega al historial).
fn ir(ruta: PathBuf) {
    let es_equipo = vistas::es_equipo(&ruta);
    let id = con(|e| {
        let buscando = e.foco == Foco::Buscar;
        let p = e.pest();
        let id = p.id;
        if p.ruta() == ruta {
            return id;
        }
        p.historia.truncate(p.pos + 1);
        if !vistas::es_virtual(&ruta) && !dentro::mirando(&ruta) {
            let r = ruta.clone();
            std::thread::spawn(move || biblioteca::registrar(&r));
        }
        p.historia.push(ruta);
        p.pos = p.historia.len() - 1;
        p.filtro.clear();
        p.venia_de = None;
        if buscando {
            e.foco = Foco::Lista;
        }
        id
    });
    if es_equipo {
        // Espacio libre al dia cada vez que se entra.
        con(|e| e.unidades = datos::unidades());
    }
    if let Some(id) = id {
        cargar(id, false);
    }
}

fn historial(paso: i32) {
    let id = con(|e| {
        let p = e.pest();
        let n = p.pos as i32 + paso;
        if n < 0 || n >= p.historia.len() as i32 {
            return None;
        }
        let antes = p.ruta().to_path_buf();
        p.pos = n as usize;
        p.filtro.clear();
        p.venia_de = Some(antes);
        Some(p.id)
    })
    .flatten();
    if let Some(id) = id {
        cargar(id, false);
    }
}

fn subir() {
    if con(|e| vistas::es_virtual(e.pest_ref().ruta())).unwrap_or(false) {
        return;
    }
    let r = con(|e| {
        let p = e.pest_ref();
        p.ruta().parent().map(|x| (x.to_path_buf(), p.ruta().to_path_buf()))
    })
    .flatten();
    match r {
        Some((padre, antes)) => {
            ir(padre);
            con(|e| e.pest().venia_de = Some(antes));
        }
        // Raiz de una unidad: se sube a «Este equipo».
        None => ir(vistas::equipo()),
    }
}

fn nueva_pestana(ruta: PathBuf, activar: bool) {
    let id = con(|e| {
        let p = Pestana::nueva(ruta);
        let id = p.id;
        e.pestanas.insert(e.activa + 1, p);
        if activar {
            e.activa += 1;
            e.lado = 0;
        }
        // Las fijas se quedan todas juntas al comienzo.
        let id_activa = e.pestanas[e.activa].id;
        e.pestanas.sort_by_key(|p| !p.fija);
        e.activa = e.pestanas.iter().position(|p| p.id == id_activa).unwrap_or(0);
        id
    });
    if let Some(id) = id {
        cargar(id, false);
    }
}

thread_local! {
    /// Pestanas cerradas en esta ventana (lugar y carpeta), para poder reabrirlas.
    static CERRADAS: std::cell::RefCell<Vec<(usize, PathBuf)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn reabrir_pestana() {
    let Some((i, ruta)) = CERRADAS.with(|c| c.borrow_mut().pop()) else {
        return avisar(crate::i18n::tr("No hay pestañas cerradas."), false);
    };
    let id = con(|e| {
        let p = Pestana::nueva(ruta);
        let id = p.id;
        e.activa = i.min(e.pestanas.len());
        e.pestanas.insert(e.activa, p);
        e.lado = 0;
        id
    });
    if let Some(id) = id {
        cargar(id, false);
    }
}

fn cerrar_otras() {
    let (n, activa) = con(|e| (e.pestanas.len(), e.activa)).unwrap_or_default();
    for i in (0..n).rev().filter(|i| *i != activa) {
        cerrar_pestana(i);
    }
    pintar();
}

fn cerrar_pestana(i: usize) {
    if con(|e| e.pestanas.get(i).is_some_and(|p| p.fija) && e.pestanas.len() > 1).unwrap_or(false) {
        return avisar(crate::i18n::tr("Está fijada: suéltala con clic derecho para poder cerrarla."), false);
    }
    let salir = con(|e| {
        if i >= e.pestanas.len() {
            return false;
        }
        let p = e.pestanas.remove(i);
        CERRADAS.with(|c| c.borrow_mut().push((i, p.ruta().to_path_buf())));
        if e.pestanas.is_empty() {
            return true;
        }
        if e.activa >= i && e.activa > 0 {
            e.activa -= 1;
        }
        e.activa = e.activa.min(e.pestanas.len() - 1);
        false
    })
    .unwrap_or(false);
    if salir {
        if let Some(h) = con(|e| e.hwnd) {
            unsafe {
                devolver_foco();
                let _ = DestroyWindow(h);
            }
        }
    } else {
        pintar();
    }
}

/// Saca una pestana a una ventana nueva del explorador (otro proceso con esa carpeta).
fn sacar_pestana(i: usize) {
    let r = con(|e| if e.pestanas.len() > 1 { e.pestanas.get(i).map(|p| p.ruta().to_path_buf()) } else { None }).flatten();
    let Some(ruta) = r else { return };
    if std::env::current_exe().is_ok() {
        if std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&ruta).spawn().is_ok() {
            cerrar_pestana(i);
        }
    }
}

fn avisar(texto: impl Into<String>, error: bool) {
    con(|e| e.aviso = Some((texto.into(), Instant::now(), error)));
    pintar();
}

fn reordenar() {
    con(|e| {
        let (col, asc, primero, ocultos) = (e.col, e.asc, e.cfg.explorador.carpetas_primero, e.cfg.explorador.ocultos);
        for p in e.pestanas.iter_mut().chain(e.derecha.iter_mut()) {
            let sel: HashSet<PathBuf> = p.sel.iter().filter_map(|i| p.items.get(*i).map(|x| x.ruta.clone())).collect();
            let foco = p.item_foco().map(|x| x.ruta.clone());
            datos::ordenar(&mut p.items, col, asc, primero);
            p.sel = p.items.iter().enumerate().filter(|(_, x)| sel.contains(&x.ruta)).map(|(i, _)| i).collect();
            filtrar(p, ocultos);
            p.foco = foco.and_then(|r| p.vista.iter().position(|i| p.items[*i].ruta == r));
        }
    });
    pintar();
}

/// Guarda en la configuracion la vista, el doble panel y lo que se elige en los menus de la barra
/// (sin pisar otros cambios hechos en Configurar).
fn guardar_preferencias() {
    let Some((x, doble)) = con(|e| (e.cfg.explorador.clone(), e.derecha.is_some())) else { return };
    let mut c = crate::config::cargar();
    c.explorador.iconos = x.iconos;
    c.explorador.tam_icono = x.tam_icono;
    c.explorador.detalles = x.detalles;
    c.explorador.ocultos = x.ocultos;
    c.explorador.extensiones = x.extensiones;
    c.explorador.densidad = x.densidad;
    c.explorador.carpetas_primero = x.carpetas_primero;
    c.explorador.doble = doble;
    c.explorador.agrupar = x.agrupar;
    c.explorador.columnas = x.columnas;
    c.explorador.col_detalles = x.col_detalles;
    c.explorador.git = x.git;
    c.explorador.comprobar = x.comprobar;
    c.explorador.barra_sin = x.barra_sin;
    crate::config::guardar(&c);
}

fn alternar_vista() {
    let iconos_ = con(|e| e.iconos_grandes()).unwrap_or(false);
    herramientas::poner_vista(!iconos_, None);
}

fn alternar_doble() {
    let nuevo = con(|e| {
        if e.derecha.is_some() {
            e.derecha = None;
            e.lado = 0;
            None
        } else {
            let p = Pestana::nueva(e.pestanas[e.activa].ruta().to_path_buf());
            let id = p.id;
            e.derecha = Some(p);
            e.lado = 1;
            Some(id)
        }
    })
    .flatten();
    if let Some(id) = nuevo {
        cargar(id, false);
    }
    guardar_preferencias();
    pintar();
}

/// Copia o mueve la seleccion al otro panel (Shift+F5 / Shift+F6).
fn al_otro_panel(mover: bool) {
    let r = con(|e| {
        e.derecha.as_ref()?;
        let otro = 1 - e.lado.min(1);
        Some((e.hwnd, e.pest_ref().seleccionados(), e.panel(otro).ruta().to_path_buf()))
    })
    .flatten();
    let Some((h, sel, destino)) = r else {
        avisar(crate::i18n::tr("Abre el doble panel para copiar o mover al otro lado."), false);
        return;
    };
    ops::lanzar(h, if mover { Tipo::Mover } else { Tipo::Copiar }, sel, Some(destino));
}

// ---------------------------------------------------------------------------------------------
// Acciones sobre archivos
// ---------------------------------------------------------------------------------------------

fn seleccion_actual() -> (HWND, PathBuf, Vec<PathBuf>) {
    con(|e| {
        let p = e.pest_ref();
        (e.hwnd, p.ruta().to_path_buf(), p.seleccionados())
    })
    .unwrap_or((HWND::default(), PathBuf::new(), Vec::new()))
}

fn abrir_seleccion(en_pestana: bool) {
    if papelera::mirando() {
        return avisar(crate::i18n::tr("Está en la papelera: restáuralo primero."), false);
    }
    let item = con(|e| e.pest_ref().item_foco().cloned()).flatten();
    let (_, _, sel) = seleccion_actual();
    let lista: Vec<PathBuf> = if sel.len() > 1 { sel } else { item.map(|i| vec![i.ruta]).unwrap_or_default() };
    for (k, r) in lista.iter().enumerate() {
        if r.is_dir() || (selector().is_none() && dentro::es_carpeta(r)) {
            if en_pestana || k > 0 {
                nueva_pestana(r.clone(), false);
            } else {
                ir(r.clone());
            }
        } else {
            ops::abrir(r);
        }
    }
}

fn borrar(permanente: bool) {
    if papelera::mirando() {
        return papelera::eliminar();
    }
    let (hwnd, dir, sel) = seleccion_actual();
    let en_zip = dentro::se_edita(&dir);
    if dentro::mirando(&dir) && !en_zip {
        return avisar(ops::solo_mirar(), true);
    }
    if sel.is_empty() {
        return;
    }
    if en_zip {
        let t = crate::i18n::fmt("¿Quitar {} elementos de este ZIP?\n\nNo pasan por la papelera y no se pueden recuperar.", &[&sel.len()]);
        if unsafe { MessageBoxW(hwnd, &HSTRING::from(t), crate::i18n::w("Vantel Archivos"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) } == IDYES {
            ops::lanzar(hwnd, Tipo::Borrar, sel, None);
        }
        return;
    }
    let que = if sel.len() == 1 { format!("«{}»", datos::nombre_de(&sel[0])) } else { crate::i18n::fmt("{} elementos", &[&sel.len()]) };
    let (texto, estilo) = if permanente {
        (crate::i18n::fmt("¿Eliminar {} PARA SIEMPRE?\n\nNo pasa por la papelera y no se puede recuperar.", &[&que]), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2)
    } else {
        (crate::i18n::fmt("¿Mover {} a la papelera?\n\nPuedes recuperarlo desde la papelera.", &[&que]), MB_YESNO | MB_ICONQUESTION)
    };
    let r = unsafe { MessageBoxW(hwnd, &HSTRING::from(texto), crate::i18n::w("Vantel Archivos"), estilo) };
    if r != IDYES {
        return;
    }
    // Segundo aviso para el borrado permanente de varias cosas o de carpetas.
    if permanente && (sel.len() > 1 || sel.iter().any(|p| p.is_dir())) {
        let r2 = unsafe { MessageBoxW(hwnd, crate::i18n::w("Última confirmación: esto borra definitivamente, incluido todo lo que haya dentro de las carpetas. ¿Continuar?"), crate::i18n::w("Vantel Archivos"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) };
        if r2 != IDYES {
            return;
        }
    }
    ops::lanzar(hwnd, if permanente { Tipo::Borrar } else { Tipo::Papelera }, sel, None);
}

/// La ventana del explorador (para avisar desde otras partes).
fn ventana_principal() -> HWND {
    con(|e| e.hwnd).unwrap_or_default()
}

fn copiar(cortar: bool) {
    if papelera::mirando() {
        return avisar(crate::i18n::tr("Está en la papelera: restáuralo primero."), false);
    }
    let (hwnd, dir, sel) = seleccion_actual();
    let cortar = cortar && !dentro::mirando(&dir);
    if ops::portapapeles_poner(hwnd, &sel, cortar) {
        let n = sel.len();
        let marcados: std::collections::HashSet<PathBuf> = if cortar { sel.iter().cloned().collect() } else { Default::default() };
        con(|e| e.cortados = marcados);
        pintar();
        avisar(if cortar { crate::i18n::fmt("{} cortado(s): pégalos donde quieras moverlos", &[&n]) } else { crate::i18n::fmt("{} copiado(s)", &[&n]) }, false);
    }
}

fn pegar() {
    let (hwnd, dir, _) = seleccion_actual();
    if vistas::es_virtual(&dir) {
        avisar(crate::i18n::tr("Aquí no se puede pegar: abre una carpeta."), true);
        return;
    }
    let Some((lista, cortar)) = ops::portapapeles_leer(hwnd) else {
        avisar(crate::i18n::tr("No hay archivos copiados."), false);
        return;
    };
    let nombres: Vec<String> = lista.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
    con(|e| {
        e.pest().reseleccionar = nombres;
        if cortar {
            e.cortados.clear();
        }
    });
    ops::lanzar(hwnd, if cortar { Tipo::Mover } else { Tipo::Copiar }, lista, Some(dir));
}

fn empezar_renombrar() {
    if papelera::mirando() {
        return avisar(crate::i18n::tr("Está en la papelera: restáuralo primero."), false);
    }
    if con(|e| dentro::mirando(e.pest_ref().ruta())).unwrap_or(false) {
        return avisar(ops::solo_mirar(), true);
    }
    // Con varios seleccionados, el panel de renombrado masivo.
    if con(|e| e.pest_ref().sel.len() > 1).unwrap_or(false) {
        renombrado::mostrar();
        return;
    }
    con(|e| {
        let Some(it) = e.pest_ref().item_foco().cloned() else { return };
        e.campo = Campo::sin_extension(&it.nombre, it.dir);
        e.foco = Foco::Renombrar(it.ruta);
    });
    pintar();
}

fn terminar_renombrar(aceptar: bool) {
    let r = con(|e| {
        let Foco::Renombrar(ruta) = e.foco.clone() else { return None };
        e.foco = Foco::Lista;
        Some((ruta, e.campo.texto.clone()))
    })
    .flatten();
    let Some((ruta, nuevo)) = r else { return };
    if !aceptar || datos::nombre_de(&ruta) == nuevo {
        pintar();
        return;
    }
    match ops::renombrar(&ruta, &nuevo) {
        Ok(nueva) => {
            if nueva != ruta {
                historial::anotar(historial::Accion::Renombrar(vec![(ruta.clone(), nueva.clone())]));
            }
            biblioteca::seguir(&ruta, &nueva);
            refrescar_biblioteca();
            con(|e| e.pest().reseleccionar = vec![nuevo.trim().to_string()]);
            cargar_visibles(false);
        }
        Err(err) => avisar(err, true),
    }
}

/// Deshace (true) o rehace (false) la ultima operacion del explorador.
pub(crate) fn deshacer_rehacer(deshacer: bool) {
    use crate::i18n::tr;
    match historial::paso(deshacer) {
        None => avisar(tr(if deshacer { "Nada que deshacer." } else { "Nada que rehacer." }), false),
        Some(Err(e)) => avisar(crate::i18n::fmt("No se pudo: {}", &[&e]), true),
        Some(Ok(())) => {
            refrescar_biblioteca();
            cargar_actual(true);
            avisar(tr(if deshacer { "Deshecho" } else { "Rehecho" }), false);
        }
    }
}

/// Crea una carpeta y mueve adentro lo seleccionado (se deshace con Ctrl+Z).
fn carpeta_con_seleccion() {
    let (hwnd, dir, sel) = seleccion_actual();
    if vistas::es_virtual(&dir) || dentro::mirando(&dir) || sel.is_empty() {
        return avisar(crate::i18n::tr("Selecciona primero lo que quieres agrupar."), false);
    }
    match ops::nueva_carpeta(&dir) {
        Ok(p) => {
            historial::anotar(historial::Accion::CrearCarpeta(p.clone()));
            con(|e| e.pest().reseleccionar = vec![datos::nombre_de(&p)]);
            ops::lanzar(hwnd, Tipo::Mover, sel, Some(p));
        }
        Err(err) => avisar(err, true),
    }
}

/// Crea accesos directos a lo copiado, en vez de copiarlo.
fn pegar_accesos() {
    let (hwnd, dir, _) = seleccion_actual();
    if vistas::es_virtual(&dir) || dentro::mirando(&dir) {
        return avisar(crate::i18n::tr("Aquí no se puede pegar: abre una carpeta."), true);
    }
    let Some((lista, _)) = ops::portapapeles_leer(hwnd) else {
        return avisar(crate::i18n::tr("No hay archivos copiados."), false);
    };
    let hechos: Vec<String> = lista.iter().filter_map(|p| ops::acceso_directo(p, &dir)).collect();
    if hechos.len() < lista.len() {
        avisar(crate::i18n::tr("No se pudieron crear todos los accesos directos."), true);
    }
    con(|e| e.pest().reseleccionar = hechos);
    cargar_actual(true);
}

fn crear_carpeta() {
    let (_, dir, _) = seleccion_actual();
    if vistas::es_virtual(&dir) {
        avisar(crate::i18n::tr("Aquí no se pueden crear carpetas."), true);
        return;
    }
    match ops::nueva_carpeta(&dir) {
        Ok(p) => {
            historial::anotar(historial::Accion::CrearCarpeta(p.clone()));
            let nombre = datos::nombre_de(&p);
            con(|e| e.pest().reseleccionar = vec![nombre.clone()]);
            cargar_actual(false);
            // Al llegar la lista queda marcada y se abre el renombrado para ponerle nombre.
            con(|e| {
                e.campo = Campo::con(&nombre);
                e.foco = Foco::Renombrar(p);
            });
        }
        Err(err) => avisar(err, true),
    }
}

fn calcular_tamano(ruta: PathBuf) {
    let h = con(|e| {
        e.calculando.insert(ruta.clone());
        e.hwnd.0 as isize
    });
    let Some(h) = h else { return };
    std::thread::spawn(move || {
        let no = Arc::new(AtomicBool::new(false));
        let t = datos::tamano_carpeta(&ruta, &no);
        if let Ok(mut v) = tamanos().lock() {
            v.push((ruta, t));
        }
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_TAM, WPARAM(0), LPARAM(0));
        }
    });
    pintar();
}

/// Menu dentro de un comprimido: mirar y sacar.
fn menu_dentro(x: i32, y: i32, sobre_item: bool) {
    let (hwnd, dir, sel) = seleccion_actual();
    let Some((arch, _)) = dentro::partir(&dir) else { return };
    let tr = crate::i18n::tr;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str| {
            let _ = AppendMenuW(m, MF_STRING, id, &HSTRING::from(t));
        };
        let sep = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        if sobre_item {
            item(1, tr("Abrir"));
            item(2, tr("Copiar\tCtrl+C"));
            item(3, &crate::i18n::fmt("Extraer solo esto junto a «{}»", &[&datos::nombre_de(&arch)]));
            sep();
            item(5, tr("Copiar ruta"));
            sep();
        }
        item(4, tr("Extraer todo"));
        submenu_seleccionar(m, sobre_item);
        item(6, tr("Actualizar"));
        let r = crate::menu::seguir(m, x, y, hwnd, &[]);
        let _ = DestroyMenu(m);
        match r {
            1 => abrir_seleccion(false),
            2 => copiar(false),
            3 => ops::lanzar(hwnd, Tipo::Copiar, sel, arch.parent().map(|p| p.to_path_buf())),
            4 => {
                let ok = comprimir::extraer(hwnd, arch);
                avisar(if ok { tr("Extrayendo…") } else { tr("Ya hay una compresión en curso.") }, !ok);
            }
            5 => {
                ops::texto_poner(&sel.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n"));
                avisar(tr("Ruta copiada"), false);
            }
            6 => cargar_actual(true),
            61 => seleccionar_todo(),
            62 => herramientas::invertir(),
            63 => herramientas::mismo_tipo(),
            64 => herramientas::ninguno(),
            _ => {}
        }
    }
}

/// Menu contextual de Windows con las acciones del explorador.
fn sel_es_favorito() -> bool {
    let (_, _, sel) = seleccion_actual();
    sel.first().map(|p| biblioteca::es_favorito(p)).unwrap_or(false)
}

/// Submenu «Seleccionar», comun al menu de un archivo y al de la carpeta.
unsafe fn submenu_seleccionar(m: HMENU, hay: bool) {
    let tr = crate::i18n::tr;
    let Ok(sub) = CreatePopupMenu() else { return };
    for (id, t, activo) in [(61, tr("Todo\tCtrl+A"), true), (62, tr("Invertir"), true), (63, tr("Del mismo tipo"), hay), (64, tr("Nada"), hay)] {
        let _ = AppendMenuW(sub, if activo { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(t));
    }
    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Seleccionar")));
}

fn menu_contextual(x: i32, y: i32, sobre_item: bool) {
    if papelera::mirando() {
        return papelera::menu(x, y, sobre_item);
    }
    if con(|e| dentro::mirando(e.pest_ref().ruta())).unwrap_or(false) {
        return menu_dentro(x, y, sobre_item);
    }
    let Some((hwnd, varios, es_dir, hay_pegar, doble, comprimido)) = con(|e| {
        let p = e.pest_ref();
        let sel = p.seleccionados();
        let es_dir = sel.first().map(|r| r.is_dir()).unwrap_or(false);
        let comprimido = sel.len() == 1 && comprimir::se_puede_extraer(&sel[0]);
        (e.hwnd, p.sel.len() > 1, es_dir, ops::portapapeles_leer(e.hwnd).is_some(), e.derecha.is_some(), comprimido)
    }) else {
        return;
    };
    let (en_virtual, etiquetas_sel, nombres_et) = con(|e| {
        let p = e.pest_ref();
        let sel = p.seleccionados();
        // Etiquetas que tienen todos los seleccionados (se muestran marcadas).
        let todas: Vec<u8> = (0..e.colores_etiquetas.len() as u8).filter(|i| !sel.is_empty() && sel.iter().all(|r| biblioteca::etiquetas_de(&e.etiquetas, r).contains(i))).collect();
        let lista: Vec<(usize, String)> = e.colores_etiquetas.iter().enumerate().filter(|(_, c)| **c != 0).map(|(i, _)| (i, e.nombres_etiquetas.get(i).cloned().unwrap_or_default())).collect();
        (vistas::es_virtual(p.ruta()), todas, lista)
    })
    .unwrap_or((false, Vec::new(), Vec::new()));

    let tr = crate::i18n::tr;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, activo: bool| {
            let f = if activo { MF_STRING } else { MF_STRING | MF_GRAYED };
            let _ = AppendMenuW(m, f, id, &HSTRING::from(t));
        };
        let sep = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        if sobre_item {
            item(1, tr("Abrir"), true);
            if es_dir {
                item(2, tr("Abrir en una pestaña nueva"), true);
            } else if !varios {
                let ext = con(|e| e.pest_ref().seleccionados().first().and_then(|r| r.extension()).map(|x| x.to_string_lossy().to_lowercase())).flatten().unwrap_or_default();
                herramientas::submenu_abrir_con(m, &ext);
            }
            sep();
            item(6, tr("Duplicar\tCtrl+D"), true);
            item(67, tr("Carpeta nueva con la selección"), !en_virtual);
            submenu_seleccionar(m, true);
            if doble {
                item(17, tr("Copiar al otro panel\tShift+F5"), true);
                item(18, tr("Mover al otro panel\tShift+F6"), true);
            }
            // Etiquetas de color (submenu).
            if let Ok(sub) = CreatePopupMenu() {
                for (i, n) in nombres_et.iter() {
                    let f = if etiquetas_sel.contains(&(*i as u8)) { MF_STRING | MF_CHECKED } else { MF_STRING };
                    let _ = AppendMenuW(sub, f, 300 + i, &HSTRING::from(format!("●  {n}")));
                }
                let _ = AppendMenuW(sub, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(sub, MF_STRING, 299, &HSTRING::from(tr("Nueva etiqueta…")));
                let _ = AppendMenuW(sub, MF_STRING, 49, &HSTRING::from(tr("Quitar etiquetas")));
                let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Etiquetas")));
            }
            if es_dir && !varios {
                let fav = sel_es_favorito();
                item(21, if fav { tr("Quitar de favoritos") } else { tr("Agregar a favoritos") }, true);
                item(26, tr("Ver uso del espacio"), true);
                item(27, tr("Buscar duplicados"), true);
            }
            if en_virtual {
                item(22, tr("Abrir la ubicación"), !varios);
            }
            sep();
            if comprimido {
                item(20, tr("Extraer aquí"), true);
            }
            if con(|e| e.pest_ref().seleccionados().iter().any(|p| crate::convertir::se_puede(p))).unwrap_or(false) {
                item(65, tr("Convertir…"), true);
            }
            if !varios && con(|e| e.pest_ref().seleccionados().first().is_some_and(|p| crate::convertir::imagen::es_imagen(p))).unwrap_or(false) {
                item(66, tr("Copiar el texto de la imagen"), true);
            }
            if let Ok(sub) = CreatePopupMenu() {
                let _ = AppendMenuW(sub, if en_virtual { MF_STRING | MF_GRAYED } else { MF_STRING }, 48, &HSTRING::from(tr("Elegir opciones…")));
                let _ = AppendMenuW(sub, MF_STRING, 19, &HSTRING::from(tr("ZIP ahora")));
                let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Comprimir")));
            }
            crate::enviar::submenu(m, &crate::enviar::Paquete::archivos(con(|e| e.pest_ref().seleccionados()).unwrap_or_default()), "archivos");
            sep();
            item(8, tr("Copiar ruta"), true);
            if es_dir && !varios {
                item(9, tr("Calcular tamaño"), true);
            }
            item(10, tr("Mostrar en el Explorador de Windows"), !varios);
            sep();
            item(12, tr("Eliminar permanentemente\tShift+Supr"), true);
            sep();
            if !es_dir && !varios {
                item(47, tr("Calcular hash…"), true);
            }
            item(13, tr("Propiedades\tAlt+Enter"), !varios);
            item(24, tr("Mostrar más opciones"), !en_virtual || !varios);
        } else {
            if let Ok(sub) = CreatePopupMenu() {
                let marcar = |id: usize, t: &str, si: bool| {
                    let _ = AppendMenuW(sub, if si { MF_STRING | MF_CHECKED } else { MF_STRING }, id, &HSTRING::from(t));
                };
                let (iconos_, col) = con(|e| (e.iconos_grandes(), e.col)).unwrap_or((false, Columna::Nombre));
                marcar(30, tr("Detalles"), !iconos_);
                marcar(31, tr("Íconos"), iconos_);
                let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Ver")));
                if let Ok(s2) = CreatePopupMenu() {
                    for (k, (c, n)) in [(Columna::Nombre, tr("Nombre")), (Columna::Fecha, tr("Fecha de modificación")), (Columna::Tipo, tr("Tipo")), (Columna::Tam, tr("Tamaño"))].iter().enumerate() {
                        let _ = AppendMenuW(s2, if col == *c { MF_STRING | MF_CHECKED } else { MF_STRING }, 32 + k, &HSTRING::from(*n));
                    }
                    let _ = AppendMenuW(m, MF_POPUP, s2.0 as usize, &HSTRING::from(tr("Ordenar por")));
                }
                if let Ok(s3) = CreatePopupMenu() {
                    let _ = AppendMenuW(s3, MF_STRING, 36, &HSTRING::from(tr("Carpeta")));
                    let _ = AppendMenuW(s3, MF_STRING, 37, &HSTRING::from(tr("Documento de texto")));
                    let _ = AppendMenuW(m, MF_POPUP, s3.0 as usize, &HSTRING::from(tr("Nuevo")));
                }
                sep();
            }
            submenu_seleccionar(m, false);
            item(68, tr("Pegar como acceso directo"), hay_pegar && !en_virtual);
            sep();
            item(8, tr("Copiar ruta"), true);
            item(15, tr("Abrir en el Explorador de Windows"), true);
            item(23, tr("Rearmar el índice de búsqueda"), !indice::armando());
            sep();
            item(13, tr("Propiedades"), true);
        }
        let ic = |id, simbolo, nombre, activo| crate::menu::Icono { id, simbolo, nombre, activo };
        let iconos = if sobre_item {
            vec![ic(3, '\u{E8C6}', tr("Cortar"), true), ic(4, '\u{E8C8}', tr("Copiar"), true), ic(5, '\u{E77F}', tr("Pegar"), hay_pegar), ic(7, '\u{E8AC}', tr("Renombrar"), true), ic(60, '\u{E72D}', tr("Compartir"), true), ic(11, '\u{E74D}', tr("Papelera"), true)]
        } else {
            vec![ic(5, '\u{E77F}', tr("Pegar"), hay_pegar), ic(14, '\u{E8F4}', tr("Carpeta"), !en_virtual), ic(37, '\u{E8A5}', tr("Texto"), !en_virtual), ic(25, '\u{E756}', tr("Terminal"), !en_virtual), ic(16, '\u{E72C}', tr("Actualizar"), true)]
        };
        let r = BOOL(crate::menu::seguir(m, x, y, hwnd, &iconos) as i32);
        let _ = DestroyMenu(m);
        let (_, dir, sel) = seleccion_actual();
        if let Some(ok) = crate::enviar::elegido(r.0, &crate::enviar::Paquete::archivos(sel.clone())) {
            if !ok {
                avisar(tr("No se pudo enviar. Revisa que Vantel esté abierto."), true);
            }
            return;
        }
        match r.0 {
            1 => abrir_seleccion(false),
            2 => abrir_seleccion(true),
            3 => copiar(true),
            4 => copiar(false),
            5 => pegar(),
            6 => ops::lanzar(hwnd, Tipo::Duplicar, sel, None),
            7 => empezar_renombrar(),
            8 => {
                let t = if sobre_item { sel.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n") } else { dir.display().to_string() };
                ops::texto_poner(&t);
                avisar(crate::i18n::tr("Ruta copiada"), false);
            }
            9 => {
                if let Some(p) = sel.first() {
                    calcular_tamano(p.clone());
                }
            }
            10 => {
                if let Some(p) = sel.first() {
                    ops::en_explorador_windows(p);
                }
            }
            11 => borrar(false),
            12 => borrar(true),
            13 => ops::propiedades(hwnd, sel.first().unwrap_or(&dir)),
            47 => {
                if let Some(p) = sel.first() {
                    ops::ventana_hash(p);
                }
            }
            14 => crear_carpeta(),
            15 => {
                crate::asociaciones::permitir_explorador_windows();
                crate::abrir("explorer.exe", &format!("\"{}\"", dir.display()))
            }
            16 => cargar_actual(true),
            17 => al_otro_panel(false),
            18 => al_otro_panel(true),
            24 => herramientas::menu_windows(x, y, if sobre_item { sel } else { vec![dir] }),
            25 => herramientas::accion(21),
            30 => herramientas::poner_vista(false, None),
            31 => herramientas::poner_vista(true, None),
            32..=35 => {
                con(|e| e.col = [Columna::Nombre, Columna::Fecha, Columna::Tipo, Columna::Tam][r.0 as usize - 32]);
                reordenar();
            }
            36 => crear_carpeta(),
            37 => herramientas::accion(0),
            100..=199 => {
                if let Some(p) = sel.first() {
                    herramientas::abrir_con(r.0 as usize, p);
                }
            }
            23 => {
                indice::rearmar_ya();
                avisar(crate::i18n::tr("Rearmando el índice en segundo plano…"), false);
            }
            21 => {
                if let Some(p) = sel.first() {
                    let ahora = biblioteca::alternar_favorito(p);
                    refrescar_biblioteca();
                    avisar(if ahora { crate::i18n::tr("Agregado a favoritos") } else { crate::i18n::tr("Quitado de favoritos") }, false);
                }
            }
            22 => {
                if let Some(p) = sel.first() {
                    if let Some(padre) = p.parent() {
                        con(|e| e.pest().reseleccionar = vec![datos::nombre_de(p)]);
                        ir(padre.to_path_buf());
                    }
                }
            }
            26 | 27 => {
                if let Some(p) = sel.first() {
                    crate::espacio::abrir(p, r.0 == 27);
                }
            }
            299 => {
                let i = biblioteca::nueva_etiqueta("", biblioteca::PALETA[(sel.len() * 5) % biblioteca::PALETA.len()].1);
                biblioteca::alternar_etiqueta(&sel, i as u8);
                refrescar_biblioteca();
                ventana::empezar_etiqueta(i);
            }
            300..=555 => {
                biblioteca::alternar_etiqueta(&sel, (r.0 - 300) as u8);
                refrescar_biblioteca();
                if vistas::es_virtual(&dir) {
                    cargar_actual(true);
                }
            }
            49 => {
                biblioteca::quitar_etiquetas(&sel);
                refrescar_biblioteca();
                if vistas::es_virtual(&dir) {
                    cargar_actual(true);
                }
            }
            60 => herramientas::accion(5),
            67 => carpeta_con_seleccion(),
            68 => pegar_accesos(),
            61 => seleccionar_todo(),
            62 => herramientas::invertir(),
            63 => herramientas::mismo_tipo(),
            64 => herramientas::ninguno(),
            66 => {
                if let Some(p) = sel.first().cloned() {
                    avisar(crate::i18n::tr("Leyendo el texto…"), false);
                    // Con la ventana libre: una foto grande tarda un par de segundos.
                    let h = hwnd.0 as isize;
                    std::thread::spawn(move || {
                        unsafe {
                            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                        }
                        let r = crate::convertir::texto_de(&p);
                        comprimir::avisar_texto(h, r);
                    });
                }
            }
            65 => {
                ops::dialogo_convertir(&dir, &sel);
            }
            48 => {
                ops::dialogo_comprimir(&dir, &sel);
            }
            19 => {
                if comprimir::comprimir(hwnd, sel, dir) {
                    avisar(crate::i18n::tr("Comprimiendo…"), false);
                } else {
                    avisar(crate::i18n::tr("Ya hay una compresión en curso."), true);
                }
            }
            20 => {
                if let Some(a) = sel.into_iter().next() {
                    if comprimir::extraer(hwnd, a) {
                        avisar(crate::i18n::tr("Extrayendo…"), false);
                    } else {
                        avisar(crate::i18n::tr("Ya hay una compresión en curso."), true);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Geometria de los paneles (la usan el dibujo, el mouse y el teclado)
// ---------------------------------------------------------------------------------------------

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

fn alto_fila(e: &Ex) -> f32 {
    let base = match e.cfg.explorador.densidad.as_str() {
        "compacta" => 26.0,
        "comoda" | "cómoda" => 40.0,
        _ => 32.0,
    };
    base * e.dpi
}

/// Rectangulo completo de un panel (cabecera incluida).
fn area_panel(e: &Ex, lado: usize) -> D2D_RECT_F {
    let (w, h) = tam(e.hwnd);
    let d = e.dpi;
    let (x0, y0, y1) = (LATERAL * d, (TITULO + BARRA + HERR) * d, h - alto_estado() * d);
    let w = w - ancho_detalles(e);
    if e.derecha.is_none() {
        return rect(x0, y0, w, y1);
    }
    let medio = x0 + (w - x0) / 2.0;
    if lado == 0 {
        rect(x0, y0, medio - DIVISION * d / 2.0, y1)
    } else {
        rect(medio + DIVISION * d / 2.0, y0, w, y1)
    }
}

/// Vista de columnas: solo en la lista y con un panel.
fn en_columnas(e: &Ex) -> bool {
    e.cfg.explorador.columnas && !e.iconos_grandes() && e.derecha.is_none() && !vistas::es_virtual(e.pest_ref().ruta())
}

type Vecinas = HashMap<PathBuf, (Instant, Option<std::rc::Rc<Vec<Item>>>)>;
thread_local! {
    /// Lo que hay en las carpetas de al lado, en la vista de columnas.
    static VECINAS: RefCell<Vecinas> = RefCell::new(HashMap::new());
}
static VECINAS_LISTAS: Mutex<Vec<(PathBuf, Vec<Item>)>> = Mutex::new(Vec::new());

/// Los elementos de `dir`, leidos en otro hilo. Lo que se muestra se vuelve a leer cada pocos segundos.
fn vecinas(e: &Ex, dir: &Path) -> Option<std::rc::Rc<Vec<Item>>> {
    VECINAS.with(|m| {
        let mut m = m.borrow_mut();
        for (r, v) in VECINAS_LISTAS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default() {
            m.insert(r, (Instant::now(), Some(v.into())));
        }
        if m.len() > 60 {
            m.retain(|_, x| x.0.elapsed().as_secs() < 30);
        }
        let hay = m.get(dir).map(|x| (x.0.elapsed().as_secs() > 5, x.1.clone()));
        if hay.as_ref().is_none_or(|x| x.0) {
            let antes = hay.as_ref().and_then(|x| x.1.clone());
            m.insert(dir.to_path_buf(), (Instant::now(), antes));
            let (h, d, x) = (e.hwnd.0 as isize, dir.to_path_buf(), &e.cfg.explorador);
            let (ocultos, primero, col, asc) = (x.ocultos, x.carpetas_primero, e.col, e.asc);
            std::thread::spawn(move || {
                let mut v = datos::leer(&d).unwrap_or_default();
                v.retain(|i| ocultos || !(i.oculto || i.sistema));
                datos::ordenar(&mut v, col, asc, primero);
                if let Ok(mut l) = VECINAS_LISTAS.lock() {
                    l.push((d, v));
                }
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), ops::WM_OP_AVANCE, WPARAM(0), LPARAM(0));
                }
            });
        }
        hay.and_then(|x| x.1)
    })
}

/// Zona de los elementos (sin la cabecera).
fn area_lista(e: &Ex, lado: usize) -> D2D_RECT_F {
    let mut a = area_panel(e, lado);
    if en_columnas(e) {
        // La de arriba a la izquierda, esta al medio y lo elegido a la derecha.
        let an = (a.right - a.left) / 3.0;
        (a.left, a.right) = (a.left + an, a.right - an);
    }
    // La vista de iconos no lleva cabecera de columnas (se ordena desde la barra).
    let cab = if e.iconos_grandes() { 4.0 } else { CABECERA };
    rect(a.left, a.top + cab * e.dpi, a.right, a.bottom)
}

/// Ancho del panel de detalles (0 si esta apagado o la ventana es angosta).
fn ancho_detalles(e: &Ex) -> f32 {
    if !e.cfg.explorador.detalles {
        return 0.0;
    }
    let (w, _) = tam(e.hwnd);
    let d = e.dpi;
    if w - LATERAL * d - DET_W * d < 460.0 * d {
        0.0
    } else {
        DET_W * d
    }
}

/// Lado de los iconos de la vista de iconos (en puntos).
fn tam_icono(e: &Ex) -> f32 {
    e.cfg.explorador.tam_icono.clamp(40.0, 256.0)
}

/// Ancho y alto de una celda de la vista de iconos (en pixeles).
fn celda_wh(e: &Ex) -> (f32, f32) {
    let t = tam_icono(e);
    ((t + 44.0) * e.dpi, (t + 62.0) * e.dpi)
}

/// Columnas de la vista de iconos que caben en el panel.
fn columnas(e: &Ex, lado: usize) -> usize {
    if !e.iconos_grandes() {
        return 1;
    }
    let a = area_lista(e, lado);
    (((a.right - a.left) - 16.0 * e.dpi) / celda_wh(e).0).floor().max(1.0) as usize
}

/// Alto de una "linea" (fila de la lista o fila de la cuadricula).
fn alto_linea(e: &Ex) -> f32 {
    if e.iconos_grandes() {
        celda_wh(e).1
    } else {
        alto_fila(e)
    }
}

/// Columna y altura (sin el desplazamiento) del elemento `k`.
fn lugar(e: &Ex, lado: usize, k: usize) -> (usize, f32) {
    let p = e.panel(lado);
    grupos::lugar(&p.grupos, p.vista.len(), k, columnas(e, lado), alto_linea(e), grupos::TITULO * e.dpi)
}

/// Rectangulo del elemento `k` del panel, en coordenadas de la ventana (con el desplazamiento).
fn celda(e: &Ex, lado: usize, k: usize) -> D2D_RECT_F {
    let a = area_lista(e, lado);
    let d = e.dpi;
    let p = e.panel(lado);
    let (c, y) = lugar(e, lado, k);
    if e.iconos_grandes() {
        let cols = columnas(e, lado);
        let ancho = (a.right - a.left - 16.0 * d) / cols as f32;
        let x = a.left + 8.0 * d + c as f32 * ancho;
        let ch = celda_wh(e).1;
        let y = a.top + 6.0 * d + y - p.scroll;
        rect(x + 3.0 * d, y, x + ancho - 3.0 * d, y + ch - 6.0 * d)
    } else {
        let h = alto_fila(e);
        let y = a.top + y - p.scroll;
        rect(a.left + 6.0 * d, y + 1.0, a.right - 8.0 * d, y + h - 1.0)
    }
}

/// Al elegir varios aparece una barra con lo que se puede hacer con todos.
fn hay_barra(e: &Ex, lado: usize) -> bool {
    e.lado == lado && e.pest_ref().sel.len() > 1 && selector().is_none()
}

fn alto_contenido(e: &Ex, lado: usize) -> f32 {
    let n = e.panel(lado).vista.len();
    // Lugar para que la barra de acciones no tape la ultima fila.
    let extra = if hay_barra(e, lado) { 64.0 * e.dpi } else { 0.0 };
    if n == 0 {
        return extra;
    }
    extra + lugar(e, lado, n - 1).1 + alto_linea(e) + if e.iconos_grandes() { 12.0 * e.dpi } else { 0.0 }
}

fn limitar_scroll(e: &mut Ex, lado: usize) {
    let a = area_lista(e, lado);
    let max = (alto_contenido(e, lado) - (a.bottom - a.top)).max(0.0);
    let p = e.panel_mut(lado);
    p.scroll_obj = p.scroll_obj.clamp(0.0, max);
    p.scroll = p.scroll.clamp(0.0, max);
}

fn asegurar_visible(e: &mut Ex, lado: usize) {
    if lado == 1 && e.derecha.is_none() {
        return;
    }
    let a = area_lista(e, lado);
    let alto = a.bottom - a.top;
    let linea = alto_linea(e);
    let y = e.panel(lado).foco.map(|f| lugar(e, lado, f).1);
    // El primero de un grupo se muestra con su titulo.
    let titulo = if e.panel(lado).foco.is_some_and(|f| e.panel(lado).grupos.iter().any(|g| g.1 == f)) { grupos::TITULO * e.dpi } else { 0.0 };
    let p = e.panel_mut(lado);
    if let Some(y) = y {
        let (y, linea) = (y - titulo, linea + titulo);
        if y < p.scroll_obj {
            p.scroll_obj = y;
        } else if y + linea > p.scroll_obj + alto {
            p.scroll_obj = y + linea - alto + 12.0;
        }
    }
    limitar_scroll(e, lado);
    animar_con(e.hwnd);
}

fn animar_con(h: HWND) {
    unsafe {
        SetTimer(h, TIMER_ANIM, 8, None);
    }
}

fn pintar() {
    E.with(|m| {
        let Ok(mut g) = m.try_borrow_mut() else { return };
        let Some(e) = g.as_mut() else { return };
        dibujo::dibujar(e);
    });
}

// ---------------------------------------------------------------------------------------------
// Seleccion y teclado de la lista
// ---------------------------------------------------------------------------------------------

/// Mueve el foco. `paso` especial: i32::MIN inicio, i32::MAX fin, +-100 una pagina.
fn mover_foco(paso: i32, shift: bool, ctrl: bool) {
    con(|e| {
        let lado = e.lado;
        let a = area_lista(e, lado);
        let por_pag = (((a.bottom - a.top) / alto_linea(e)).floor().max(1.0) as usize * columnas(e, lado)) as i32;
        let p = e.pest();
        if p.vista.is_empty() {
            return;
        }
        let n = p.vista.len() as i32;
        let paso = match paso {
            i32::MIN => -n,
            i32::MAX => n,
            100 => por_pag,
            -100 => -por_pag,
            x => x,
        };
        let nuevo = (p.foco.map(|f| f as i32).unwrap_or(-1) + paso).clamp(0, n - 1) as usize;
        p.foco = Some(nuevo);
        if shift {
            let a = p.ancla.unwrap_or(nuevo);
            p.sel = (a.min(nuevo)..=a.max(nuevo)).map(|k| p.vista[k]).collect();
        } else if !ctrl {
            p.sel = [p.vista[nuevo]].into_iter().collect();
            p.ancla = Some(nuevo);
        }
        asegurar_visible(e, lado);
    });
    pintar();
}

/// Flechas: en la cuadricula arriba/abajo saltan una fila entera.
fn flecha(vertical: bool, adelante: bool, shift: bool, ctrl: bool) {
    let cols = con(|e| columnas(e, e.lado) as i32).unwrap_or(1);
    let paso = match (vertical, cols > 1) {
        (true, true) => cols,
        (false, true) => 1,
        (true, false) => 1,
        // En columnas entran y salen; en la lista no hacen nada.
        (false, false) => {
            if con(|e| en_columnas(e)).unwrap_or(false) {
                match (adelante, con(|e| e.pest_ref().item_foco().filter(|i| i.dir).map(|i| i.ruta.clone())).flatten()) {
                    (true, Some(r)) => ir(r),
                    (false, _) => subir(),
                    _ => {}
                }
            }
            return;
        }
    };
    mover_foco(if adelante { paso } else { -paso }, shift, ctrl);
}

fn seleccionar_todo() {
    con(|e| {
        let p = e.pest();
        p.sel = p.vista.iter().copied().collect();
    });
    pintar();
}

/// Escribir letras en la lista salta al nombre que empieza asi. Repetir la misma letra pasa al
/// siguiente que empieza con ella (y vuelve al primero al final), como en el Explorador de Windows.
fn saltar(c: char) {
    con(|e| {
        if e.salto.1.elapsed().as_millis() > 900 {
            e.salto.0.clear();
        }
        e.salto.0.push(c);
        e.salto.1 = Instant::now();
        let q = crate::indice::plegar(&e.salto.0);
        // Una sola letra, o la misma repetida: se busca esa letra desde el siguiente al actual.
        let mut letras = q.chars();
        let primera = letras.next();
        let repetida = primera.is_some_and(|a| letras.all(|b| b == a));
        let (q, desde_siguiente) = if repetida { (primera.map(String::from).unwrap_or_default(), true) } else { (q, false) };
        let lado = e.lado;
        let p = e.pest();
        let n = p.vista.len();
        // Se avanza desde el elegido; si no hay ninguno elegido se parte del primero de la lista.
        let elegido = p.foco.filter(|f| p.vista.get(*f).is_some_and(|i| p.sel.contains(i)));
        let inicio = match elegido {
            Some(f) if desde_siguiente => f + 1,
            Some(f) => f,
            None => 0,
        };
        let hallado = (0..n).map(|d| (inicio + d) % n.max(1)).find(|&k| crate::indice::plegar(&p.items[p.vista[k]].nombre).starts_with(&q));
        if let Some(k) = hallado {
            p.foco = Some(k);
            p.ancla = Some(k);
            p.sel = [p.vista[k]].into_iter().collect();
            asegurar_visible(e, lado);
        }
    });
    pintar();
}

fn editar_ruta() {
    con(|e| {
        let r = e.pest_ref().ruta().display().to_string();
        e.campo = Campo::con(&r);
        e.foco = Foco::Ruta;
    });
    pintar();
}

fn editar_busqueda() {
    con(|e| {
        let f = e.pest_ref().filtro.clone();
        e.campo = Campo::con(&f);
        e.foco = Foco::Buscar;
    });
    pintar();
}

fn aplicar_busqueda() {
    // Sugerencias como en Alt+Espacio: cuenta o conversion, apps, ajustes y archivos de todo el
    // equipo (indice del explorador), y buscar en la web.
    crate::indice::iniciar_apps();
    let (t, buscando) = con(|e| (e.campo.texto.trim().to_string(), e.foco == Foco::Buscar)).unwrap_or_default();
    let mut sug: Vec<crate::indice::Entrada> = Vec::new();
    if buscando && !t.is_empty() {
        use crate::indice::Clase;
        // Aqui solo sirve lo que se abre: ni ordenes ni ventanas.
        let mut globales = crate::indice::buscar(&t, 12);
        globales.retain(|e| e.clase != crate::indice::Clase::Mas);
        sug.extend(globales.iter().filter(|x| matches!(x.clase, Clase::Calculo | Clase::App | Clase::Ajuste)).take(5).cloned());
        for (r, dir) in indice::buscar(&t, 6) {
            let detalle = r.parent().map(|p| p.display().to_string()).unwrap_or_default();
            sug.push(crate::indice::Entrada { nombre: datos::nombre_de(&r), ruta: r.to_string_lossy().to_string(), detalle, clase: if dir { Clase::Carpeta } else { Clase::Archivo } });
        }
        if let Some(w) = globales.into_iter().find(|x| x.clase == Clase::Web) {
            sug.push(w);
        }
    }
    con(|e| {
        e.sug = sug;
        e.sug_sel = None;
    });
    con(|e| {
        let ocultos = e.cfg.explorador.ocultos;
        let t = e.campo.texto.clone();
        let p = e.pest();
        p.filtro = t;
        filtrar(p, ocultos);
        p.foco = if p.vista.is_empty() { None } else { Some(0) };
        p.scroll_obj = 0.0;
    });
    pintar();
}

/// Abre una sugerencia del buscador. `ubicacion` (Ctrl+Enter) muestra la carpeta que la contiene.
pub(crate) fn abrir_sugerencia(i: usize, ubicacion: bool) {
    use crate::indice::Clase;
    let Some(x) = con(|e| e.sug.get(i).cloned()).flatten() else { return };
    con(|e| {
        e.sug.clear();
        e.sug_sel = None;
        e.campo = Campo::default();
        e.foco = Foco::Lista;
    });
    aplicar_busqueda();
    match x.clase {
        Clase::Calculo => {
            if let Some(n) = x.ruta.strip_prefix("vantel:calc:") {
                ops::texto_poner(n);
                avisar(crate::i18n::fmt("{} copiado", &[&n]), false);
            }
        }
        Clase::Carpeta if !ubicacion => ir(PathBuf::from(&x.ruta)),
        Clase::Carpeta | Clase::Archivo => {
            let r = PathBuf::from(&x.ruta);
            if ubicacion || x.clase == Clase::Carpeta {
                if let Some(p) = r.parent() {
                    let nombre = datos::nombre_de(&r);
                    ir(p.to_path_buf());
                    con(|e| e.pest().reseleccionar = vec![nombre]);
                }
            } else {
                ops::abrir(&r);
            }
        }
        _ => crate::inicio::abrir(&x.ruta, ""),
    }
}

/// Expande variables como %USERPROFILE% en lo escrito en la ruta.
fn expandir(s: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let h = HSTRING::from(s);
    let mut buf = vec![0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(h.as_ptr()), Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return s.to_string();
    }
    String::from_utf16_lossy(&buf[..n.saturating_sub(1)])
}

/// Enter en la barra de ruta: va a la carpeta escrita (o abre el archivo).
fn aceptar_ruta() {
    let t = con(|e| {
        e.foco = Foco::Lista;
        e.campo.texto.trim().trim_matches('"').to_string()
    })
    .unwrap_or_default();
    let p = PathBuf::from(expandir(&t));
    if p.is_dir() || (selector().is_none() && dentro::es_carpeta(&p)) {
        ir(p);
    } else if p.is_file() {
        ops::abrir(&p);
        pintar();
    } else {
        avisar(crate::i18n::fmt("No se encontró «{}».", &[&t]), true);
    }
}

#[cfg(test)]
mod foto {
    use super::*;

    /// La ventana de verdad, fuera de la pantalla: grupos, columnas, pestanas fijas y copia en pausa.
    #[test]
    fn vistas_de_archivos() {
        let Ok(gpu) = Gpu::new() else { return eprintln!("saltada: sin tarjeta grafica") };
        crate::i18n::fijar("es");
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let d = std::env::temp_dir().join(format!("vantel-archivos-foto-{}", std::process::id()));
        for (n, t) in [("Trabajo\\Informes\\enero.txt", 10), ("Trabajo\\Informes\\febrero.txt", 20), ("Trabajo\\Fotos\\a.txt", 5), ("Trabajo\\presupuesto.csv", 90_000), ("Trabajo\\notas.txt", 3000), ("Trabajo\\acta.txt", 0), ("Trabajo\\respaldo.zip", 3 << 20), ("Personal\\x.txt", 1)] {
            let p = d.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![b'a'; t]).unwrap();
        }
        let h = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, -30000, -30000, 1320, 760, None, None, None, None) }.unwrap();
        let mut cfg = crate::config::fabrica().clone();
        cfg.barra.estilo = std::env::var("VANTEL_TEMA").unwrap_or("premium_claro".into());
        crate::tema::fijar(&cfg.barra.estilo);
        cfg.explorador.detalles = false;
        let fija = Pestana { fija: true, ..Pestana::nueva(d.join("Personal")) };
        let p = Pestana::nueva(d.join("Trabajo"));
        let id = p.id;
        let mut ex = Ex::nuevo(h, gpu, 1.0, cfg, vec![fija, p], 1, None, String::new());
        ex.nubes.clear();
        E.with(|e| *e.borrow_mut() = Some(ex));
        let espera = |que: &str, f: &dyn Fn(&mut Ex) -> bool| {
            let t = Instant::now();
            while !con(|e| f(e)).unwrap() {
                recibir_listas();
                assert!(t.elapsed().as_secs() < 15, "no llego: {que}");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        let foto = |n: &str| {
            // Los iconos y las columnas llegan de otros hilos.
            for _ in 0..12 {
                pintar();
                std::thread::sleep(std::time::Duration::from_millis(25));
                con(ventana::poner_iconos);
            }
            pintar();
            let (w, h, px) = crate::render::FOTO.with(|f| f.borrow_mut().take()).unwrap();
            if let Some(d) = std::env::var_os("VANTEL_FOTOS").map(PathBuf::from) {
                let _ = std::fs::create_dir_all(&d);
                crate::imagenes::guardar_png(&d.join(format!("archivos-{n}.png")), w, h, &px).unwrap();
            }
        };
        let y_de = |k: usize| con(|e| celda(e, 0, k).top).unwrap();
        cargar(id, false);
        espera("lista", &|e| e.pest_ref().items.len() == 6);
        let junto = y_de(1) - y_de(0);
        GRUPO.with(|g| g.set(grupos::Por::Tam));
        reordenar();
        assert_eq!(con(|e| e.pest_ref().grupos.iter().map(|g| g.0.clone()).collect::<Vec<_>>()).unwrap(), ["Carpetas", "Medianos (1 a 100 MB)", "Chicos (menos de 1 MB)", "Vacíos"]);
        // Entre un grupo y el siguiente hay lugar para el titulo, y el clic cae donde se ve.
        assert_eq!(y_de(1) - y_de(0), junto);
        assert_eq!(y_de(2) - y_de(1), junto + grupos::TITULO);
        foto("grupos");
        let r = con(|e| celda(e, 0, 2)).unwrap();
        assert_eq!(ventana::zona_en(r.left + 50.0, (r.top + r.bottom) / 2.0), Some(Zona::Fila(0, 2)));
        con(|e| e.cfg.explorador.iconos = true);
        foto("grupos-iconos");
        con(|e| (e.cfg.explorador.iconos, e.cfg.explorador.columnas) = (false, true));
        GRUPO.with(|g| g.set(grupos::Por::Nada));
        reordenar();
        con(|e| e.pest().foco = Some(1));
        pintar();
        let t = Instant::now();
        while VECINAS.with(|v| v.borrow().values().filter(|x| x.1.is_some()).count() < 2) {
            pintar();
            assert!(t.elapsed().as_secs() < 15, "no llegaron las columnas");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        foto("columnas");
        assert!(con(|e| e.zonas.iter().filter(|z| matches!(z.0, Zona::Vecina(_))).count()).unwrap() == 4);
        // Lo que oye alguien con un lector de pantalla.
        con(|e| e.cfg.explorador.columnas = false);
        let oido = crate::lector::oir(h, pintar);
        let hay = |t: &str| oido.iter().find(|x| x.0.starts_with(t)).map(|x| (x.1, x.2));
        use crate::lector::Tipo;
        assert_eq!((hay("Informes, "), hay("Personal"), hay(crate::i18n::tr("Atrás (Alt+←)")).map(|x| x.0)), (Some((Tipo::Elemento, true)), Some((Tipo::Pestana, false)), Some(Tipo::Boton)), "{oido:?}");
        assert!(oido.iter().filter(|x| x.1 == Tipo::Elemento).count() == 6);
        con(|e| e.cfg.explorador.columnas = true);
        pintar();
        // Derecha entra e izquierda vuelve.
        flecha(false, true, false, false);
        espera("entrar", &|e| !e.pest_ref().cargando);
        assert_eq!(con(|e| datos::nombre_de(e.pest_ref().ruta())).unwrap(), "Informes");
        flecha(false, false, false, false);
        espera("volver", &|e| !e.pest_ref().cargando);
        assert_eq!(con(|e| datos::nombre_de(e.pest_ref().ruta())).unwrap(), "Trabajo");
        // La fijada no se cierra; al fijar la otra quedan las dos al comienzo.
        cerrar_pestana(0);
        extras::fijar(1);
        assert_eq!(con(|e| (e.pestanas.len(), e.activa, e.pestanas.iter().all(|p| p.fija))).unwrap(), (2, 1, true));
        let _ = std::fs::remove_dir_all(d);
    }
}

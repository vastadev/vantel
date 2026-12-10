//! Vantel Explorador (Fase 1): ventana propia con pestanas, panel lateral, ruta por segmentos,
//! lista de archivos con orden y seleccion multiple, y operaciones de archivo.
//!
//! Corre en su propio proceso (`vantel.exe --explorador [ruta]`), asi un problema aqui nunca
//! toca la barra. Se dibuja con el mismo motor de Vantel (Direct2D + DirectComposition) sobre el
//! fondo Mica de Windows 11, sin barra de titulo del sistema: las pestanas van arriba como en el
//! Explorador de Windows 11 y se arrastra la ventana desde el espacio libre de esa franja.
//!
//! Solo funciona en Windows 11 (build 22000 o superior); en Windows 10 avisa y sale.

pub mod campo;
pub mod datos;
pub mod ops;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::render::{self, rect, rgba, Gpu, Surface};
use campo::Campo;
use datos::{Columna, Item, Lugar};
use ops::Tipo;

const CLASE: PCWSTR = w!("Vantel_Explorador");
const WM_LISTA: u32 = WM_APP + 40;
const WM_TAM: u32 = WM_APP + 42;
const TIMER_ANIM: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_CURSOR: usize = 2;

/// Medidas en puntos (antes de la escala del monitor).
const TITULO: f32 = 42.0;
const BARRA: f32 = 50.0;
const LATERAL: f32 = 236.0;
const CABECERA: f32 = 32.0;
const ESTADO: f32 = 30.0;
const BOTON_VENTANA: f32 = 46.0;
const COL_FECHA: f32 = 150.0;
const COL_TIPO: f32 = 170.0;
const COL_TAM: f32 = 96.0;

/// Fuente de simbolos de Windows 11.
const SIMBOLOS: &str = "Segoe Fluent Icons";
mod g {
    pub const ATRAS: char = '\u{E72B}';
    pub const ADELANTE: char = '\u{E72A}';
    pub const ARRIBA: char = '\u{E74A}';
    pub const RECARGAR: char = '\u{E72C}';
    pub const BUSCAR: char = '\u{E721}';
    pub const MAS: char = '\u{E710}';
    pub const CERRAR: char = '\u{E8BB}';
    pub const MIN: char = '\u{E921}';
    pub const MAX: char = '\u{E922}';
    pub const RESTAURAR: char = '\u{E923}';
    pub const CHEVRON: char = '\u{E76C}';
    pub const CASA: char = '\u{E80F}';
    pub const DISCO: char = '\u{EDA2}';
    pub const PAPELERA: char = '\u{E74D}';
    pub const FLECHA_ARRIBA: char = '\u{E70E}';
    pub const FLECHA_ABAJO: char = '\u{E70D}';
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

struct Pestana {
    id: u64,
    historia: Vec<PathBuf>,
    pos: usize,
    items: Vec<Item>,
    /// Indices de `items` que se ven (filtro y ocultos aplicados), en orden.
    vista: Vec<usize>,
    /// Seleccion: indices de `items`.
    sel: HashSet<usize>,
    /// Fila con el foco del teclado (indice en `vista`).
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
    /// Ruta de la carpeta de la que se vino (se marca al subir).
    venia_de: Option<PathBuf>,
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
}

#[derive(Clone, PartialEq, Debug)]
enum Foco {
    Lista,
    Ruta,
    Buscar,
    Renombrar(PathBuf),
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
    Columna(Columna),
    Fila(usize),
    Lista,
}

struct Ex {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    pestanas: Vec<Pestana>,
    activa: usize,
    col: Columna,
    asc: bool,
    foco: Foco,
    campo: Campo,
    cursor_vis: bool,
    hover: Option<Zona>,
    zonas: Vec<(Zona, D2D_RECT_F)>,
    favoritos: Vec<Lugar>,
    unidades: Vec<Lugar>,
    iconos: HashMap<String, Option<ID2D1Bitmap1>>,
    cfg: crate::config::Config,
    aviso: Option<(String, Instant, bool)>,
    /// Pestana que se arrastra para reordenar: (indice, x donde se tomo).
    arrastre: Option<(usize, f32)>,
    /// Letras escritas en la lista para saltar a un nombre.
    salto: (String, Instant),
    tam_carpetas: HashMap<PathBuf, u64>,
    calculando: HashSet<PathBuf>,
    ultimo_clic: (Instant, Option<usize>),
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

/// Punto de entrada del proceso `--explorador [ruta]`.
pub fn ejecutar(ruta: Option<PathBuf>) {
    let cfg = crate::config::cargar();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
    if !disponible() {
        unsafe {
            MessageBoxW(None, crate::i18n::w("El Explorador de Vantel necesita Windows 11. En este equipo no está disponible."), w!("Vantel"), MB_ICONINFORMATION | MB_OK);
        }
        return;
    }
    let Ok(gpu) = Gpu::new() else {
        crate::config::log("Explorador: no se pudo iniciar la GPU.");
        return;
    };
    let inicio = ruta.filter(|p| p.is_dir()).unwrap_or_else(datos::inicio);
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // Centrada en el monitor del mouse, a un 75 % de su tamano.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcWork;
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        let (w, h) = ((mw as f32 * 0.72) as i32, (mh as f32 * 0.75) as i32);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            CLASE,
            crate::i18n::w("Explorador de Vantel"),
            WS_OVERLAPPEDWINDOW,
            m.left + (mw - w) / 2,
            m.top + (mh - h) / 2,
            w,
            h,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd) as f32 / 96.0;
        let tm = crate::tema::por_id(&cfg.barra.estilo);
        // Fondo Mica, tema oscuro o claro, esquinas redondas.
        let oscuro: i32 = (!tm.claro) as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let mica: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(38), &mica as *const _ as *const _, 4);
        let esquina = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &esquina as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        let (asc, col) = (true, Columna::Nombre);
        E.with(|e| {
            *e.borrow_mut() = Some(Ex {
                hwnd,
                gpu,
                surface: None,
                dpi,
                pestanas: vec![Pestana::nueva(inicio)],
                activa: 0,
                col,
                asc,
                foco: Foco::Lista,
                campo: Campo::default(),
                cursor_vis: true,
                hover: None,
                zonas: Vec::new(),
                favoritos: datos::carpetas_usuario(),
                unidades: datos::unidades(),
                iconos: HashMap::new(),
                cfg,
                aviso: None,
                arrastre: None,
                salto: (String::new(), Instant::now()),
                tam_carpetas: HashMap::new(),
                calculando: HashSet::new(),
                ultimo_clic: (Instant::now(), None),
            })
        });
        // Fuerza el recalculo del marco (sin barra de titulo del sistema).
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        cargar(0, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Navegacion y datos
// ---------------------------------------------------------------------------------------------

/// Lee la carpeta actual de la pestana `t` en un hilo aparte.
fn cargar(t: usize, conservar: bool) {
    let datos = con(|e| {
        let hwnd = e.hwnd;
        let p = e.pestanas.get_mut(t)?;
        if conservar && p.reseleccionar.is_empty() {
            p.reseleccionar = p.sel.iter().filter_map(|i| p.items.get(*i).map(|x| x.nombre.clone())).collect();
        }
        p.gen = GENERACION.fetch_add(1, Ordering::Relaxed);
        p.cargando = true;
        Some((hwnd.0 as isize, p.id, p.gen, p.ruta().to_path_buf()))
    })
    .flatten();
    let Some((h, id, gen, ruta)) = datos else { return };
    std::thread::spawn(move || {
        let r = datos::leer(&ruta);
        if let Ok(mut v) = pendientes().lock() {
            v.push((id, gen, r));
        }
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_LISTA, WPARAM(0), LPARAM(0));
        }
    });
    pintar();
}

fn recibir_listas() {
    let lista: Vec<Resultado> = pendientes().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
    con(|e| {
        for (id, gen, r) in lista {
            let (col, asc, primero, ocultos) = (e.col, e.asc, e.cfg.explorador.carpetas_primero, e.cfg.explorador.ocultos);
            let Some(p) = e.pestanas.iter_mut().find(|p| p.id == id) else { continue };
            if p.gen != gen {
                continue;
            }
            p.cargando = false;
            match r {
                Ok(mut v) => {
                    datos::ordenar(&mut v, col, asc, primero);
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
            if p.foco.is_none() && !p.vista.is_empty() {
                p.foco = Some(0);
                p.scroll = 0.0;
                p.scroll_obj = 0.0;
            }
            p.ancla = p.foco;
        }
        asegurar_visible(e);
    });
    pintar();
}

fn filtrar(p: &mut Pestana, ocultos: bool) {
    let q = crate::indice::plegar(p.filtro.trim());
    p.vista = (0..p.items.len())
        .filter(|i| {
            let it = &p.items[*i];
            (ocultos || !(it.oculto || it.sistema)) && (q.is_empty() || crate::indice::plegar(&it.nombre).contains(&q))
        })
        .collect();
    if let Some(f) = p.foco {
        if f >= p.vista.len() {
            p.foco = if p.vista.is_empty() { None } else { Some(p.vista.len() - 1) };
        }
    }
}

/// Va a una carpeta en la pestana activa (agrega al historial).
fn ir(ruta: PathBuf) {
    let t = con(|e| {
        let t = e.activa;
        let p = &mut e.pestanas[t];
        if p.ruta() == ruta {
            return t;
        }
        p.historia.truncate(p.pos + 1);
        p.historia.push(ruta);
        p.pos = p.historia.len() - 1;
        p.filtro.clear();
        p.venia_de = None;
        if e.foco == Foco::Buscar {
            e.foco = Foco::Lista;
        }
        t
    });
    if let Some(t) = t {
        cargar(t, false);
    }
}

fn historial(paso: i32) {
    let t = con(|e| {
        let t = e.activa;
        let p = &mut e.pestanas[t];
        let n = p.pos as i32 + paso;
        if n < 0 || n >= p.historia.len() as i32 {
            return None;
        }
        let antes = p.ruta().to_path_buf();
        p.pos = n as usize;
        p.filtro.clear();
        p.venia_de = Some(antes);
        Some(t)
    })
    .flatten();
    if let Some(t) = t {
        cargar(t, false);
    }
}

fn subir() {
    let r = con(|e| {
        let p = &e.pestanas[e.activa];
        p.ruta().parent().map(|x| (x.to_path_buf(), p.ruta().to_path_buf()))
    })
    .flatten();
    if let Some((padre, antes)) = r {
        ir(padre);
        con(|e| {
            let a = e.activa;
            e.pestanas[a].venia_de = Some(antes);
        });
    }
}

fn nueva_pestana(ruta: PathBuf, activar: bool) {
    let t = con(|e| {
        e.pestanas.insert(e.activa + 1, Pestana::nueva(ruta));
        if activar {
            e.activa += 1;
        }
        e.activa + if activar { 0 } else { 1 }
    });
    if let Some(t) = t {
        cargar(t, false);
    }
}

fn cerrar_pestana(i: usize) {
    let salir = con(|e| {
        if i >= e.pestanas.len() {
            return false;
        }
        e.pestanas.remove(i);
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
                let _ = DestroyWindow(h);
            }
        }
    } else {
        pintar();
    }
}

fn avisar(texto: impl Into<String>, error: bool) {
    con(|e| e.aviso = Some((texto.into(), Instant::now(), error)));
    pintar();
}

fn reordenar() {
    con(|e| {
        let (col, asc, primero, ocultos) = (e.col, e.asc, e.cfg.explorador.carpetas_primero, e.cfg.explorador.ocultos);
        for p in e.pestanas.iter_mut() {
            let sel: HashSet<PathBuf> = p.sel.iter().filter_map(|i| p.items.get(*i).map(|x| x.ruta.clone())).collect();
            let foco = p.foco.and_then(|f| p.vista.get(f)).and_then(|i| p.items.get(*i)).map(|x| x.ruta.clone());
            datos::ordenar(&mut p.items, col, asc, primero);
            p.sel = p.items.iter().enumerate().filter(|(_, x)| sel.contains(&x.ruta)).map(|(i, _)| i).collect();
            filtrar(p, ocultos);
            p.foco = foco.and_then(|r| p.vista.iter().position(|i| p.items[*i].ruta == r));
        }
    });
    pintar();
}

// ---------------------------------------------------------------------------------------------
// Acciones sobre archivos
// ---------------------------------------------------------------------------------------------

fn seleccion_actual() -> (HWND, PathBuf, Vec<PathBuf>) {
    con(|e| {
        let p = &e.pestanas[e.activa];
        (e.hwnd, p.ruta().to_path_buf(), p.seleccionados())
    })
    .unwrap_or((HWND::default(), PathBuf::new(), Vec::new()))
}

fn abrir_seleccion(en_pestana: bool) {
    let item = con(|e| {
        let p = &e.pestanas[e.activa];
        p.foco.and_then(|f| p.vista.get(f)).and_then(|i| p.items.get(*i)).cloned()
    })
    .flatten();
    let (_, _, sel) = seleccion_actual();
    let lista: Vec<PathBuf> = if sel.len() > 1 { sel } else { item.map(|i| vec![i.ruta]).unwrap_or_default() };
    for (k, r) in lista.iter().enumerate() {
        if r.is_dir() {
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
    let (hwnd, dir, sel) = seleccion_actual();
    if sel.is_empty() {
        return;
    }
    let que = if sel.len() == 1 { format!("«{}»", datos::nombre_de(&sel[0])) } else { crate::i18n::fmt("{} elementos", &[&sel.len()]) };
    let (texto, estilo) = if permanente {
        (
            crate::i18n::fmt("¿Eliminar {} PARA SIEMPRE?\n\nNo pasa por la papelera y no se puede recuperar.", &[&que]),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    } else {
        (crate::i18n::fmt("¿Mover {} a la papelera?\n\nPuedes recuperarlo desde la papelera.", &[&que]), MB_YESNO | MB_ICONQUESTION)
    };
    let r = unsafe { MessageBoxW(hwnd, &HSTRING::from(texto), crate::i18n::w("Explorador de Vantel"), estilo) };
    if r != IDYES {
        return;
    }
    // Segundo aviso para el borrado permanente de muchas cosas o de carpetas.
    if permanente && (sel.len() > 1 || sel.iter().any(|p| p.is_dir())) {
        let r2 = unsafe { MessageBoxW(hwnd, crate::i18n::w("Última confirmación: esto borra definitivamente, incluido todo lo que haya dentro de las carpetas. ¿Continuar?"), crate::i18n::w("Explorador de Vantel"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) };
        if r2 != IDYES {
            return;
        }
    }
    let _ = dir;
    ops::lanzar(hwnd, if permanente { Tipo::Borrar } else { Tipo::Papelera }, sel, None);
}

fn copiar(cortar: bool) {
    let (hwnd, _, sel) = seleccion_actual();
    if ops::portapapeles_poner(hwnd, &sel, cortar) {
        let n = sel.len();
        avisar(if cortar { crate::i18n::fmt("{} cortado(s): pégalos donde quieras moverlos", &[&n]) } else { crate::i18n::fmt("{} copiado(s)", &[&n]) }, false);
    }
}

fn pegar() {
    let (hwnd, dir, _) = seleccion_actual();
    let Some((lista, cortar)) = ops::portapapeles_leer(hwnd) else {
        avisar(crate::i18n::tr("No hay archivos copiados."), false);
        return;
    };
    let nombres: Vec<String> = lista.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
    con(|e| {
        let a = e.activa;
        e.pestanas[a].reseleccionar = nombres;
    });
    ops::lanzar(hwnd, if cortar { Tipo::Mover } else { Tipo::Copiar }, lista, Some(dir));
}

fn empezar_renombrar() {
    con(|e| {
        let p = &e.pestanas[e.activa];
        let Some(it) = p.foco.and_then(|f| p.vista.get(f)).and_then(|i| p.items.get(*i)).cloned() else { return };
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
        Ok(_) => {
            con(|e| {
                let a = e.activa;
                e.pestanas[a].reseleccionar = vec![nuevo.trim().to_string()];
            });
            let a = con(|e| e.activa).unwrap_or(0);
            cargar(a, false);
        }
        Err(err) => avisar(err, true),
    }
}

fn crear_carpeta() {
    let (_, dir, _) = seleccion_actual();
    match ops::nueva_carpeta(&dir) {
        Ok(p) => {
            let nombre = datos::nombre_de(&p);
            con(|e| {
                let a = e.activa;
                e.pestanas[a].reseleccionar = vec![nombre.clone()];
            });
            let a = con(|e| e.activa).unwrap_or(0);
            cargar(a, false);
            // Al llegar la lista queda marcada; se abre el renombrado para ponerle nombre.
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

/// Menu contextual de Windows con las acciones del explorador.
fn menu_contextual(x: i32, y: i32, sobre_item: bool) {
    let Some((hwnd, varios, es_dir, hay_pegar)) = con(|e| {
        let p = &e.pestanas[e.activa];
        let es_dir = p.seleccionados().first().map(|r| r.is_dir()).unwrap_or(false);
        (e.hwnd, p.sel.len() > 1, es_dir, ops::portapapeles_leer(e.hwnd).is_some())
    }) else {
        return;
    };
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
            }
            sep();
            item(3, tr("Cortar\tCtrl+X"), true);
            item(4, tr("Copiar\tCtrl+C"), true);
            item(5, tr("Pegar\tCtrl+V"), hay_pegar);
            item(6, tr("Duplicar\tCtrl+D"), true);
            item(7, tr("Cambiar nombre\tF2"), !varios);
            sep();
            item(8, tr("Copiar ruta"), true);
            if es_dir && !varios {
                item(9, tr("Calcular tamaño"), true);
            }
            item(10, tr("Mostrar en el Explorador de Windows"), !varios);
            sep();
            item(11, tr("Mover a la papelera\tSupr"), true);
            item(12, tr("Eliminar permanentemente\tShift+Supr"), true);
            sep();
            item(13, tr("Propiedades"), !varios);
        } else {
            item(5, tr("Pegar\tCtrl+V"), hay_pegar);
            item(14, tr("Nueva carpeta\tCtrl+Shift+N"), true);
            sep();
            item(8, tr("Copiar ruta"), true);
            item(15, tr("Abrir en el Explorador de Windows"), true);
            item(16, tr("Actualizar\tF5"), true);
            sep();
            item(13, tr("Propiedades"), true);
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        let (_, dir, sel) = seleccion_actual();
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
            14 => crear_carpeta(),
            15 => crate::abrir("explorer.exe", &format!("\"{}\"", dir.display())),
            16 => {
                let a = con(|e| e.activa).unwrap_or(0);
                cargar(a, true);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Seleccion y teclado de la lista
// ---------------------------------------------------------------------------------------------

fn alto_fila(e: &Ex) -> f32 {
    let base = match e.cfg.explorador.densidad.as_str() {
        "compacta" => 26.0,
        "comoda" | "cómoda" => 40.0,
        _ => 32.0,
    };
    base * e.dpi
}

fn area_lista(e: &Ex) -> D2D_RECT_F {
    let (w, h) = tam(e.hwnd);
    let d = e.dpi;
    rect(LATERAL * d, (TITULO + BARRA + CABECERA) * d, w, h - ESTADO * d)
}

fn asegurar_visible(e: &mut Ex) {
    let fila = alto_fila(e);
    let a = area_lista(e);
    let alto = a.bottom - a.top;
    let p = &mut e.pestanas[e.activa];
    let Some(f) = p.foco else { return };
    let y = f as f32 * fila;
    if y < p.scroll_obj {
        p.scroll_obj = y;
    } else if y + fila > p.scroll_obj + alto {
        p.scroll_obj = y + fila - alto;
    }
    let max = (p.vista.len() as f32 * fila - alto).max(0.0);
    p.scroll_obj = p.scroll_obj.clamp(0.0, max);
    animar_con(e.hwnd);
}

fn mover_foco(paso: i32, shift: bool, ctrl: bool) {
    con(|e| {
        let filas_pag = ((area_lista(e).bottom - area_lista(e).top) / alto_fila(e)).floor().max(1.0) as i32;
        let p = &mut e.pestanas[e.activa];
        if p.vista.is_empty() {
            return;
        }
        let n = p.vista.len() as i32;
        let paso = match paso {
            i32::MIN => -n,
            i32::MAX => n,
            100 => filas_pag,
            -100 => -filas_pag,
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
        asegurar_visible(e);
    });
    pintar();
}

fn seleccionar_todo() {
    con(|e| {
        let p = &mut e.pestanas[e.activa];
        p.sel = p.vista.iter().copied().collect();
    });
    pintar();
}

/// Escribir letras en la lista salta al primer nombre que empieza asi.
fn saltar(c: char) {
    con(|e| {
        if e.salto.1.elapsed().as_millis() > 900 {
            e.salto.0.clear();
        }
        e.salto.0.push(c);
        e.salto.1 = Instant::now();
        let q = crate::indice::plegar(&e.salto.0);
        let p = &mut e.pestanas[e.activa];
        if let Some(k) = p.vista.iter().position(|i| crate::indice::plegar(&p.items[*i].nombre).starts_with(&q)) {
            p.foco = Some(k);
            p.ancla = Some(k);
            p.sel = [p.vista[k]].into_iter().collect();
            asegurar_visible(e);
        }
    });
    pintar();
}

fn editar_ruta() {
    con(|e| {
        let r = e.pestanas[e.activa].ruta().display().to_string();
        e.campo = Campo::con(&r);
        e.foco = Foco::Ruta;
    });
    pintar();
}

fn editar_busqueda() {
    con(|e| {
        let f = e.pestanas[e.activa].filtro.clone();
        e.campo = Campo::con(&f);
        e.foco = Foco::Buscar;
    });
    pintar();
}

fn aplicar_busqueda() {
    con(|e| {
        let ocultos = e.cfg.explorador.ocultos;
        let t = e.campo.texto.clone();
        let p = &mut e.pestanas[e.activa];
        p.filtro = t;
        filtrar(p, ocultos);
        p.foco = if p.vista.is_empty() { None } else { Some(0) };
        p.scroll_obj = 0.0;
    });
    pintar();
}

/// Enter en la barra de ruta: va a la carpeta escrita (o abre el archivo).
fn aceptar_ruta() {
    let t = con(|e| {
        e.foco = Foco::Lista;
        e.campo.texto.trim().trim_matches('"').to_string()
    })
    .unwrap_or_default();
    let p = PathBuf::from(expandir(&t));
    if p.is_dir() {
        ir(p);
    } else if p.is_file() {
        ops::abrir(&p);
        pintar();
    } else {
        avisar(crate::i18n::fmt("No se encontró «{}».", &[&t]), true);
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

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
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
        dibujar(e);
    });
}

fn formato(e: &Ex, fuente: &str, tam: f32, negrita: bool) -> Option<IDWriteTextFormat> {
    let f = render::text_format(&e.gpu.dwrite, fuente, tam * e.dpi, negrita).ok()?;
    unsafe {
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        if let Ok(signo) = e.gpu.dwrite.CreateEllipsisTrimmingSign(&f) {
            let _ = f.SetTrimming(&trim, &signo);
        }
    }
    Some(f)
}

struct Colores {
    tinta: D2D1_COLOR_F,
    superficie: D2D1_COLOR_F,
    lateral: D2D1_COLOR_F,
    acento: D2D1_COLOR_F,
    sobre_acento: D2D1_COLOR_F,
    peligro: D2D1_COLOR_F,
}

fn colores(e: &Ex) -> Colores {
    let tm = crate::tema::por_id(&e.cfg.barra.estilo);
    let acento = tm.acento;
    if tm.claro {
        Colores { tinta: rgba(0.09, 0.10, 0.11, 1.0), superficie: rgba(0.985, 0.985, 0.99, 0.92), lateral: rgba(1.0, 1.0, 1.0, 0.35), acento, sobre_acento: crate::tema::sobre_acento(), peligro: rgba(0.78, 0.16, 0.12, 1.0) }
    } else {
        Colores { tinta: rgba(0.95, 0.96, 0.97, 1.0), superficie: rgba(0.115, 0.125, 0.13, 0.92), lateral: rgba(0.0, 0.0, 0.0, 0.18), acento, sobre_acento: crate::tema::sobre_acento(), peligro: rgba(1.0, 0.45, 0.38, 1.0) }
    }
}

fn con_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

fn dibujar(e: &mut Ex) {
    let (wf, hf) = tam(e.hwnd);
    if e.surface.is_none() {
        e.surface = Surface::new(&e.gpu, e.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = e.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = e.dpi;
    let px = |v: f32| v * d;
    let c = colores(e);
    let t = |a: f32| con_a(c.tinta, a);
    let fuente = if e.cfg.barra.fuente.trim().is_empty() { "Segoe UI Variable Text".to_string() } else { e.cfg.barra.fuente.clone() };
    let f_tab = formato(e, &fuente, 12.5, false);
    let f_txt = formato(e, &fuente, 13.0, false);
    let f_peq = formato(e, &fuente, 11.5, false);
    let f_tit = formato(e, &fuente, 11.5, true);
    let f_ruta = formato(e, &fuente, 13.5, false);
    let f_sim = render::text_format(&e.gpu.dwrite, SIMBOLOS, px(12.0), false).ok();
    let f_sim_g = render::text_format(&e.gpu.dwrite, SIMBOLOS, px(15.0), false).ok();
    let max = unsafe { IsZoomed(e.hwnd).as_bool() };
    let hover = e.hover.clone();
    let mut zonas: Vec<(Zona, D2D_RECT_F)> = Vec::new();
    let activa = e.activa;
    let fila_h = alto_fila(e);
    let lista_r = area_lista(e);

    // Avance del desplazamiento suave.
    let mut sigue = false;
    {
        let p = &mut e.pestanas[activa];
        let falta = p.scroll_obj - p.scroll;
        if falta.abs() > 0.5 {
            p.scroll += falta * 0.35;
            sigue = true;
        } else {
            p.scroll = p.scroll_obj;
        }
    }

    // Iconos que faltan de las filas visibles (unos pocos por cuadro).
    let mut cargados = 0;
    {
        let p = &e.pestanas[activa];
        let desde = (p.scroll / fila_h).floor().max(0.0) as usize;
        let cuantas = ((lista_r.bottom - lista_r.top) / fila_h).ceil() as usize + 1;
        for k in desde..(desde + cuantas).min(p.vista.len()) {
            if cargados >= 16 {
                sigue = true;
                break;
            }
            let it = &p.items[p.vista[k]];
            let clave = datos::clave_icono(it);
            if !e.iconos.contains_key(&clave) {
                let bm = datos::icono(&dc, &clave, &it.ruta, false);
                e.iconos.insert(clave, bm);
                cargados += 1;
            }
        }
    }

    let simbolo = |dc: &ID2D1DeviceContext, ch: char, r: D2D_RECT_F, col: D2D1_COLOR_F, grande: bool| {
        if let Some(f) = if grande { f_sim_g.as_ref() } else { f_sim.as_ref() } {
            render::draw_text(dc, f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    };
    let caja = |dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F| unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b);
        }
    };

    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));

        // ---- Franja de pestanas (sobre Mica) ----
        let bw = px(BOTON_VENTANA);
        let botones = [(Zona::Cerrar, g::CERRAR), (Zona::Max, if max { g::RESTAURAR } else { g::MAX }), (Zona::Min, g::MIN)];
        for (k, (z, ch)) in botones.iter().enumerate() {
            let r = rect(wf - bw * (k as f32 + 1.0), 0.0, wf - bw * k as f32, px(TITULO) - px(6.0));
            if hover.as_ref() == Some(z) {
                let col = if *z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, 1.0) } else { t(0.08) };
                if let Ok(b) = render::pincel(&dc, &col) {
                    dc.FillRectangle(&r, &b);
                }
            }
            let tinta = if *z == Zona::Cerrar && hover.as_ref() == Some(z) { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.85) };
            simbolo(&dc, *ch, r, tinta, false);
            zonas.push((z.clone(), r));
        }
        let x0 = px(8.0);
        let disp = wf - bw * 3.0 - x0 - px(56.0);
        let n = e.pestanas.len() as f32;
        let ancho_tab = (disp / n).clamp(px(90.0), px(240.0));
        let mut x = x0;
        for (i, p) in e.pestanas.iter().enumerate() {
            let r = rect(x, px(8.0), x + ancho_tab - px(2.0), px(TITULO));
            let es = i == activa;
            if es {
                // La pestana activa se funde con la barra de abajo.
                caja(&dc, rect(r.left, r.top, r.right, r.bottom + px(10.0)), px(8.0), c.superficie);
            } else if hover == Some(Zona::Tab(i)) || hover == Some(Zona::TabCerrar(i)) {
                caja(&dc, rect(r.left, r.top + px(2.0), r.right, r.bottom - px(4.0)), px(8.0), t(0.07));
            }
            let nombre = datos::nombre_de(p.ruta());
            let ir_ = e.iconos.get("<carpeta>").cloned().flatten();
            let iq = rect(r.left + px(12.0), r.top + px(8.0), r.left + px(28.0), r.top + px(24.0));
            if let Some(bm) = ir_ {
                dc.DrawBitmap(&bm, Some(&iq), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            if let Some(f) = f_tab.as_ref() {
                let txt = if p.cargando && p.items.is_empty() { format!("{nombre} …") } else { nombre };
                render::draw_text(&dc, f, &txt, rect(r.left + px(34.0), r.top, r.right - px(30.0), r.bottom - px(2.0)), t(if es { 0.95 } else { 0.7 }), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let rx = rect(r.right - px(28.0), r.top + px(7.0), r.right - px(8.0), r.top + px(27.0));
            if es || hover == Some(Zona::Tab(i)) || hover == Some(Zona::TabCerrar(i)) {
                if hover == Some(Zona::TabCerrar(i)) {
                    caja(&dc, rx, px(4.0), t(0.12));
                }
                if let Some(f) = render::text_format(&e.gpu.dwrite, SIMBOLOS, px(9.0), false).ok().as_ref() {
                    render::draw_text(&dc, f, &g::CERRAR.to_string(), rx, t(0.75), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            zonas.push((Zona::TabCerrar(i), rx));
            zonas.push((Zona::Tab(i), r));
            x += ancho_tab;
        }
        let rn = rect(x + px(4.0), px(11.0), x + px(36.0), px(TITULO) - px(5.0));
        if hover == Some(Zona::TabNueva) {
            caja(&dc, rn, px(6.0), t(0.08));
        }
        simbolo(&dc, g::MAS, rn, t(0.8), false);
        zonas.push((Zona::TabNueva, rn));

        // ---- Barra de navegacion ----
        let yb = px(TITULO);
        caja(&dc, rect(0.0, yb, wf, hf), 0.0, c.superficie);
        let p = &e.pestanas[activa];
        let botones = [(Zona::Atras, g::ATRAS, p.pos > 0), (Zona::Adelante, g::ADELANTE, p.pos + 1 < p.historia.len()), (Zona::Arriba, g::ARRIBA, p.ruta().parent().is_some()), (Zona::Recargar, g::RECARGAR, true)];
        let mut bx = px(10.0);
        for (z, ch, activo) in botones.iter() {
            let r = rect(bx, yb + px(8.0), bx + px(36.0), yb + px(BARRA) - px(8.0));
            if *activo && hover.as_ref() == Some(z) {
                caja(&dc, r, px(6.0), t(0.08));
            }
            simbolo(&dc, *ch, r, t(if *activo { 0.85 } else { 0.28 }), true);
            zonas.push((z.clone(), r));
            bx += px(38.0);
        }
        // Ruta por segmentos (clic en un segmento va ahi; clic en el espacio libre permite escribir).
        let ancho_busca = (wf * 0.22).clamp(px(200.0), px(320.0));
        let rr = rect(bx + px(8.0), yb + px(8.0), wf - ancho_busca - px(20.0), yb + px(BARRA) - px(8.0));
        caja(&dc, rr, px(6.0), t(if e.foco == Foco::Ruta { 0.10 } else { 0.06 }));
        if e.foco == Foco::Ruta {
            dibujar_campo(&dc, e, f_ruta.as_ref(), rr, c.tinta, c.acento);
        } else if let Some(f) = f_ruta.as_ref() {
            zonas.push((Zona::Ruta, rr));
            let segs = datos::segmentos(p.ruta());
            // Si no caben, se muestran los ultimos.
            let medidas: Vec<f32> = segs.iter().map(|(s, _)| render::medir(&e.gpu.dwrite, f, s) + px(16.0)).collect();
            let flecha = px(18.0);
            let disponible = rr.right - rr.left - px(16.0);
            let mut desde = 0;
            while desde + 1 < segs.len() && medidas[desde..].iter().sum::<f32>() + flecha * (segs.len() - desde) as f32 > disponible {
                desde += 1;
            }
            let mut sx = rr.left + px(6.0);
            if desde > 0 {
                render::draw_text(&dc, f, "…", rect(sx, rr.top, sx + px(16.0), rr.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                sx += px(18.0);
            }
            for k in desde..segs.len() {
                let (s, ruta) = &segs[k];
                let r = rect(sx, rr.top + px(3.0), (sx + medidas[k]).min(rr.right - px(4.0)), rr.bottom - px(3.0));
                let z = Zona::Segmento(ruta.clone());
                if hover.as_ref() == Some(&z) {
                    caja(&dc, r, px(4.0), t(0.10));
                }
                render::draw_text(&dc, f, s, r, t(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((z, r));
                sx = r.right;
                if k + 1 < segs.len() {
                    simbolo(&dc, g::CHEVRON, rect(sx, rr.top, sx + flecha, rr.bottom), t(0.45), false);
                    sx += flecha;
                }
            }
        }
        // Buscador de la carpeta.
        let rb = rect(wf - ancho_busca - px(12.0), yb + px(8.0), wf - px(12.0), yb + px(BARRA) - px(8.0));
        caja(&dc, rb, px(6.0), t(if e.foco == Foco::Buscar { 0.10 } else { 0.06 }));
        simbolo(&dc, g::BUSCAR, rect(rb.left + px(6.0), rb.top, rb.left + px(30.0), rb.bottom), t(0.55), false);
        let rbt = rect(rb.left + px(32.0), rb.top, rb.right - px(8.0), rb.bottom);
        if e.foco == Foco::Buscar {
            dibujar_campo(&dc, e, f_txt.as_ref(), rbt, c.tinta, c.acento);
        } else if let Some(f) = f_txt.as_ref() {
            let (txt, a) = if p.filtro.is_empty() { (crate::i18n::fmt("Buscar en {}", &[&datos::nombre_de(p.ruta())]), 0.45) } else { (p.filtro.clone(), 0.9) };
            render::draw_text(&dc, f, &txt, rbt, t(a), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((Zona::Buscar, rb));
        if let Ok(b) = render::pincel(&dc, &t(0.08)) {
            dc.FillRectangle(&rect(0.0, yb + px(BARRA) - px(1.0), wf, yb + px(BARRA)), &b);
        }

        // ---- Panel lateral ----
        let yl = yb + px(BARRA);
        caja(&dc, rect(0.0, yl, px(LATERAL), hf), 0.0, c.lateral);
        let mut ly = yl + px(10.0);
        let actual = p.ruta().to_path_buf();
        let titulo = |dc: &ID2D1DeviceContext, s: &str, y: f32| {
            if let Some(f) = f_tit.as_ref() {
                render::draw_text(dc, f, s, rect(px(18.0), y, px(LATERAL) - px(10.0), y + px(22.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        };
        let fila_lateral = |dc: &ID2D1DeviceContext, zonas: &mut Vec<(Zona, D2D_RECT_F)>, l: &Lugar, y: f32, ch: char, icono: Option<ID2D1Bitmap1>| -> f32 {
            let alto = if l.uso.is_some() { px(46.0) } else { px(32.0) };
            let r = rect(px(8.0), y, px(LATERAL) - px(8.0), y + alto);
            let z = Zona::Lugar(l.ruta.clone());
            let es = l.ruta == actual;
            if es {
                caja(dc, r, px(6.0), con_a(c.acento, 0.22));
                caja(dc, rect(r.left, r.top + px(8.0), r.left + px(3.0), r.bottom - px(8.0)), px(1.5), c.acento);
            } else if hover.as_ref() == Some(&z) {
                caja(dc, r, px(6.0), t(0.07));
            }
            let iq = rect(r.left + px(12.0), r.top + px(8.0), r.left + px(28.0), r.top + px(24.0));
            match icono {
                Some(bm) => dc.DrawBitmap(&bm, Some(&iq), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                None => simbolo(dc, ch, iq, t(0.8), false),
            }
            if let Some(f) = f_txt.as_ref() {
                render::draw_text(dc, f, &l.nombre, rect(r.left + px(38.0), r.top + px(2.0), r.right - px(6.0), r.top + px(30.0)), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(u) = l.uso {
                let bar = rect(r.left + px(38.0), r.top + px(31.0), r.right - px(10.0), r.top + px(35.0));
                caja(dc, bar, px(2.0), t(0.12));
                let col = if u > 0.9 { c.peligro } else { c.acento };
                caja(dc, rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * u.clamp(0.0, 1.0), bar.bottom), px(2.0), col);
            }
            zonas.push((z, r));
            alto + px(2.0)
        };
        titulo(&dc, crate::i18n::tr("Inicio"), ly);
        ly += px(24.0);
        let casa = Lugar { nombre: crate::i18n::tr("Carpeta personal").into(), ruta: datos::inicio(), detalle: String::new(), uso: None };
        ly += fila_lateral(&dc, &mut zonas, &casa, ly, g::CASA, None);
        let favs = e.favoritos.clone();
        for l in &favs {
            let ic = e.iconos.get(&format!("lugar:{}", l.ruta.display())).cloned().flatten();
            ly += fila_lateral(&dc, &mut zonas, l, ly, g::CASA, ic);
        }
        ly += px(10.0);
        titulo(&dc, crate::i18n::tr("Este equipo"), ly);
        ly += px(24.0);
        let unis = e.unidades.clone();
        for l in &unis {
            let ic = e.iconos.get(&format!("lugar:{}", l.ruta.display())).cloned().flatten();
            ly += fila_lateral(&dc, &mut zonas, l, ly, g::DISCO, ic);
        }
        ly += px(6.0);
        let rp = rect(px(8.0), ly, px(LATERAL) - px(8.0), ly + px(32.0));
        if hover == Some(Zona::Papelera) {
            caja(&dc, rp, px(6.0), t(0.07));
        }
        simbolo(&dc, g::PAPELERA, rect(rp.left + px(12.0), rp.top + px(8.0), rp.left + px(28.0), rp.top + px(24.0)), t(0.8), false);
        if let Some(f) = f_txt.as_ref() {
            render::draw_text(&dc, f, crate::i18n::tr("Papelera"), rect(rp.left + px(38.0), rp.top, rp.right, rp.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((Zona::Papelera, rp));

        // ---- Cabecera de columnas ----
        let lx = px(LATERAL);
        let yc = yl;
        let x_tam = wf - px(COL_TAM) - px(16.0);
        let x_tipo = x_tam - px(COL_TIPO);
        let x_fecha = x_tipo - px(COL_FECHA);
        let cols = [(Columna::Nombre, crate::i18n::tr("Nombre"), lx + px(14.0), x_fecha), (Columna::Fecha, crate::i18n::tr("Fecha de modificación"), x_fecha, x_tipo), (Columna::Tipo, crate::i18n::tr("Tipo"), x_tipo, x_tam), (Columna::Tam, crate::i18n::tr("Tamaño"), x_tam, wf - px(16.0))];
        for (col, nombre, a, b) in cols.iter() {
            let r = rect(*a, yc, *b, yc + px(CABECERA));
            let z = Zona::Columna(*col);
            if hover.as_ref() == Some(&z) {
                caja(&dc, rect(r.left - px(6.0), r.top + px(3.0), r.right - px(4.0), r.bottom - px(3.0)), px(4.0), t(0.06));
            }
            if let Some(f) = f_peq.as_ref() {
                render::draw_text(&dc, f, nombre, rect(r.left, r.top, r.right - px(22.0), r.bottom), t(0.62), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if e.col == *col {
                simbolo(&dc, if e.asc { g::FLECHA_ARRIBA } else { g::FLECHA_ABAJO }, rect(r.right - px(24.0), r.top, r.right - px(8.0), r.bottom), con_a(c.acento, 1.0), false);
            }
            zonas.push((z, r));
        }
        if let Ok(b) = render::pincel(&dc, &t(0.07)) {
            dc.FillRectangle(&rect(lx, yc + px(CABECERA) - px(1.0), wf, yc + px(CABECERA)), &b);
        }

        // ---- Filas (solo las visibles) ----
        dc.PushAxisAlignedClip(&lista_r, D2D1_ANTIALIAS_MODE_ALIASED);
        zonas.push((Zona::Lista, lista_r));
        let desde = (p.scroll / fila_h).floor().max(0.0) as usize;
        let hasta = (((p.scroll + lista_r.bottom - lista_r.top) / fila_h).ceil() as usize + 1).min(p.vista.len());
        let renombrando = if let Foco::Renombrar(r) = &e.foco { Some(r.clone()) } else { None };
        for k in desde..hasta {
            let i = p.vista[k];
            let it = &p.items[i];
            let y = lista_r.top + k as f32 * fila_h - p.scroll;
            let r = rect(lx + px(6.0), y + px(1.0), wf - px(8.0), y + fila_h - px(1.0));
            let sel = p.sel.contains(&i);
            if sel {
                caja(&dc, r, px(5.0), con_a(c.acento, 0.26));
            } else if hover == Some(Zona::Fila(k)) {
                caja(&dc, r, px(5.0), t(0.06));
            }
            if p.foco == Some(k) && e.foco == Foco::Lista {
                if let Ok(b) = render::pincel(&dc, &con_a(c.acento, 0.7)) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: px(5.0), radiusY: px(5.0) }, &b, px(1.0), None);
                }
            }
            let a = if it.oculto { 0.55 } else { 1.0 };
            let ic = px(18.0);
            let iq = rect(lx + px(16.0), y + (fila_h - ic) / 2.0, lx + px(16.0) + ic, y + (fila_h + ic) / 2.0);
            if let Some(bm) = e.iconos.get(&datos::clave_icono(it)).cloned().flatten() {
                dc.DrawBitmap(&bm, Some(&iq), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            let nombre = if !it.dir && !e.cfg.explorador.extensiones && !it.ext.is_empty() { it.nombre[..it.nombre.len() - it.ext.len() - 1].to_string() } else { it.nombre.clone() };
            let rn = rect(iq.right + px(10.0), y, x_fecha - px(10.0), y + fila_h);
            if renombrando.as_ref() == Some(&it.ruta) {
                let rc = rect(rn.left - px(4.0), y + px(3.0), rn.right, y + fila_h - px(3.0));
                caja(&dc, rc, px(4.0), c.superficie);
                if let Ok(b) = render::pincel(&dc, &c.acento) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rc, radiusX: px(4.0), radiusY: px(4.0) }, &b, px(1.5), None);
                }
                dibujar_campo(&dc, e, f_txt.as_ref(), rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), c.tinta, c.acento);
            } else if let Some(f) = f_txt.as_ref() {
                render::draw_text(&dc, f, &nombre, rn, t(0.95 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = f_peq.as_ref() {
                render::draw_text(&dc, f, &datos::fecha(it.fecha), rect(x_fecha, y, x_tipo - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                render::draw_text(&dc, f, &it.tipo(), rect(x_tipo, y, x_tam - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                let tam_txt = if it.dir {
                    match e.tam_carpetas.get(&it.ruta) {
                        Some(n) => datos::tamano(*n),
                        None if e.calculando.contains(&it.ruta) => "…".into(),
                        None => String::new(),
                    }
                } else {
                    datos::tamano(it.tam)
                };
                render::draw_text(&dc, f, &tam_txt, rect(x_tam, y, wf - px(20.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
            zonas.push((Zona::Fila(k), r));
        }
        // Barra de desplazamiento fina.
        let total = p.vista.len() as f32 * fila_h;
        let alto = lista_r.bottom - lista_r.top;
        if total > alto {
            let h = (alto * alto / total).max(px(30.0));
            let y = lista_r.top + (p.scroll / (total - alto)) * (alto - h);
            caja(&dc, rect(wf - px(6.0), y, wf - px(3.0), y + h), px(1.5), t(0.25));
        }
        // Estados vacios o de error, centrados.
        let msg = if let Some(err) = &p.error {
            Some((err.clone(), true))
        } else if p.cargando && p.items.is_empty() {
            Some((crate::i18n::tr("Cargando…").to_string(), false))
        } else if p.vista.is_empty() && !p.filtro.is_empty() {
            Some((crate::i18n::fmt("Nada coincide con «{}» en esta carpeta.", &[&p.filtro]), false))
        } else if p.vista.is_empty() {
            Some((crate::i18n::tr("Esta carpeta está vacía.").to_string(), false))
        } else {
            None
        };
        if let (Some((m, error)), Some(f)) = (msg, f_ruta.as_ref()) {
            render::draw_text(&dc, f, &m, rect(lista_r.left, lista_r.top + px(40.0), lista_r.right, lista_r.top + px(80.0)), if error { c.peligro } else { t(0.5) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        dc.PopAxisAlignedClip();

        // ---- Barra de estado ----
        let ye = hf - px(ESTADO);
        if let Ok(b) = render::pincel(&dc, &t(0.07)) {
            dc.FillRectangle(&rect(lx, ye, wf, ye + px(1.0)), &b);
        }
        if let Some(f) = f_peq.as_ref() {
            let mut s = crate::i18n::fmt("{} elementos", &[&p.vista.len()]);
            if !p.sel.is_empty() {
                let bytes: u64 = p.sel.iter().filter_map(|i| p.items.get(*i)).filter(|x| !x.dir).map(|x| x.tam).sum();
                s.push_str("   ·   ");
                s.push_str(&crate::i18n::fmt("{} seleccionados", &[&p.sel.len()]));
                if bytes > 0 {
                    s.push_str(&format!(" ({})", datos::tamano(bytes)));
                }
            }
            render::draw_text(&dc, f, &s, rect(lx + px(16.0), ye, wf * 0.55, hf), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            if let Some((m, cuando, error)) = &e.aviso {
                if cuando.elapsed().as_secs() < 6 {
                    render::draw_text(&dc, f, m, rect(wf * 0.45, ye, wf - px(16.0), hf), if *error { c.peligro } else { con_a(c.acento, 1.0) }, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }
        let _ = c.sobre_acento;
        let _ = dc.EndDraw(None, None);
    }
    if let Some(s) = e.surface.as_ref() {
        let _ = s.present();
    }
    e.zonas = zonas;
    // Iconos del panel lateral (una sola vez).
    if !e.iconos.contains_key("<lateral>") {
        e.iconos.insert("<lateral>".into(), None);
        for l in e.favoritos.iter().chain(e.unidades.iter()) {
            let it = Item { nombre: String::new(), ruta: l.ruta.clone(), dir: true, tam: 0, fecha: None, oculto: false, sistema: false, ext: String::new() };
            let bm = datos::icono(&dc, &l.ruta.display().to_string(), &it.ruta, false);
            e.iconos.insert(format!("lugar:{}", l.ruta.display()), bm);
        }
        sigue = true;
    }
    if !e.iconos.contains_key("<carpeta>") {
        let bm = datos::icono(&dc, "<carpeta>", Path::new("x"), false);
        e.iconos.insert("<carpeta>".into(), bm);
        sigue = true;
    }
    if sigue || cargados > 0 {
        animar_con(e.hwnd);
    }
}

/// Dibuja el campo de texto con su seleccion y el cursor.
fn dibujar_campo(dc: &ID2D1DeviceContext, e: &Ex, f: Option<&IDWriteTextFormat>, r: D2D_RECT_F, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    let Some(f) = f else { return };
    let px = |v: f32| v * e.dpi;
    let x0 = r.left + px(6.0);
    let medir = |s: &str| render::medir(&e.gpu.dwrite, f, s);
    // Si el texto no cabe, se corre para que el cursor siempre se vea.
    let ancho = r.right - r.left - px(12.0);
    let xc = medir(&e.campo.antes_cursor());
    let corrimiento = (xc - ancho).max(0.0);
    unsafe {
        dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some((a, b)) = e.campo.seleccion() {
            let (xa, xb) = (medir(&e.campo.hasta(a)), medir(&e.campo.hasta(b)));
            if let Ok(br) = render::pincel(dc, &con_a(acento, 0.35)) {
                dc.FillRectangle(&rect(x0 + xa - corrimiento, r.top + px(6.0), x0 + xb - corrimiento, r.bottom - px(6.0)), &br);
            }
        }
        render::draw_text(dc, f, &e.campo.texto, rect(x0 - corrimiento, r.top, r.right + corrimiento + px(400.0), r.bottom), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        if e.cursor_vis {
            if let Ok(br) = render::pincel(dc, &tinta) {
                let x = x0 + xc - corrimiento;
                dc.DrawLine(D2D_POINT_2F { x, y: r.top + px(7.0) }, D2D_POINT_2F { x, y: r.bottom - px(7.0) }, &br, px(1.2), None);
            }
        }
        dc.PopAxisAlignedClip();
    }
}

// ---------------------------------------------------------------------------------------------
// Mouse
// ---------------------------------------------------------------------------------------------

fn zona_en(x: f32, y: f32) -> Option<Zona> {
    con(|e| {
        // Las zonas mas especificas (cerrar pestana, segmentos) se agregaron antes que su contenedor.
        e.zonas.iter().find(|(z, r)| *z != Zona::Lista && x >= r.left && x < r.right && y >= r.top && y < r.bottom).or_else(|| e.zonas.iter().find(|(z, r)| *z == Zona::Lista && x >= r.left && x < r.right && y >= r.top && y < r.bottom)).map(|(z, _)| z.clone())
    })
    .flatten()
}

fn clic(z: Zona, ctrl: bool, shift: bool, doble: bool) {
    // Un clic fuera del campo que se edita lo termina (renombrar acepta; ruta y busqueda se cierran).
    let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
    match (&foco, &z) {
        (Foco::Renombrar(_), _) => terminar_renombrar(true),
        (Foco::Ruta, Zona::Ruta) | (Foco::Buscar, Zona::Buscar) => {}
        (Foco::Ruta, _) | (Foco::Buscar, _) => {
            con(|e| e.foco = Foco::Lista);
        }
        _ => {}
    }
    match z {
        Zona::Tab(i) => {
            con(|e| {
                e.activa = i;
                e.foco = Foco::Lista;
            });
            pintar();
        }
        Zona::TabCerrar(i) => cerrar_pestana(i),
        Zona::TabNueva => {
            let r = con(|e| e.pestanas[e.activa].ruta().to_path_buf()).unwrap_or_else(datos::inicio);
            nueva_pestana(r, true);
        }
        Zona::Min => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
        },
        Zona::Max => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            }
        },
        Zona::Cerrar => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                let _ = DestroyWindow(h);
            }
        },
        Zona::Atras => historial(-1),
        Zona::Adelante => historial(1),
        Zona::Arriba => subir(),
        Zona::Recargar => {
            let a = con(|e| e.activa).unwrap_or(0);
            cargar(a, true);
        }
        Zona::Segmento(r) => ir(r),
        Zona::Ruta => editar_ruta(),
        Zona::Buscar => {
            if foco != Foco::Buscar {
                editar_busqueda();
            }
        }
        Zona::Lugar(r) => ir(r),
        Zona::Papelera => crate::abrir("explorer.exe", "shell:RecycleBinFolder"),
        Zona::Columna(col) => {
            con(|e| {
                if e.col == col {
                    e.asc = !e.asc;
                } else {
                    e.col = col;
                    e.asc = true;
                }
            });
            reordenar();
        }
        Zona::Fila(k) => {
            if doble {
                abrir_seleccion(false);
                return;
            }
            con(|e| {
                let p = &mut e.pestanas[e.activa];
                let i = p.vista[k];
                if shift {
                    let a = p.ancla.unwrap_or(k);
                    let rango: HashSet<usize> = (a.min(k)..=a.max(k)).map(|x| p.vista[x]).collect();
                    if ctrl {
                        p.sel.extend(rango);
                    } else {
                        p.sel = rango;
                    }
                } else if ctrl {
                    if !p.sel.remove(&i) {
                        p.sel.insert(i);
                    }
                    p.ancla = Some(k);
                } else {
                    p.sel = [i].into_iter().collect();
                    p.ancla = Some(k);
                }
                p.foco = Some(k);
                e.foco = Foco::Lista;
            });
            pintar();
        }
        Zona::Lista => {
            if !ctrl && !shift {
                con(|e| {
                    let a = e.activa;
                    e.pestanas[a].sel.clear();
                    e.foco = Foco::Lista;
                });
            }
            pintar();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ventana
// ---------------------------------------------------------------------------------------------

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn tecla_abajo(vk: i32) -> bool {
    unsafe { GetKeyState(vk) < 0 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Sin barra de titulo del sistema: todo el rectangulo es nuestro (dejando el borde al maximizar).
        WM_NCCALCSIZE if wp.0 != 0 => {
            if IsZoomed(hwnd).as_bool() {
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let dpi = GetDpiForWindow(hwnd);
                let borde = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                p.rgrc[0].left += borde;
                p.rgrc[0].right -= borde;
                p.rgrc[0].top += borde;
                p.rgrc[0].bottom -= borde;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let (w, h) = tam(hwnd);
            let d = con(|e| e.dpi).unwrap_or(1.0);
            let (x, y) = (pt.x as f32, pt.y as f32);
            if !IsZoomed(hwnd).as_bool() {
                let b = 6.0 * d;
                let (l, r, t, bo) = (x < b, x >= w - b, y < b, y >= h - b);
                let ht = match (l, r, t, bo) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTNOWHERE,
                };
                if ht != HTNOWHERE {
                    return LRESULT(ht as isize);
                }
            }
            if y < TITULO * d {
                return match zona_en(x, y) {
                    // El boton maximizar como HTMAXBUTTON muestra los diseños de ajuste de Windows 11.
                    Some(Zona::Max) => LRESULT(HTMAXBUTTON as isize),
                    Some(_) => LRESULT(HTCLIENT as isize),
                    None => LRESULT(HTCAPTION as isize),
                };
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            let nuevo = if wp.0 as u32 == HTMAXBUTTON { Some(Zona::Max) } else { None };
            if con(|e| std::mem::replace(&mut e.hover, nuevo.clone()) != nuevo).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => LRESULT(0),
        WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            LRESULT(0)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            if con(|e| e.hover.take().is_some()).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SIZE => {
            con(|e| {
                let a = e.activa;
                let fila = alto_fila(e);
                let alto = area_lista(e).bottom - area_lista(e).top;
                let p = &mut e.pestanas[a];
                let max = (p.vista.len() as f32 * fila - alto).max(0.0);
                p.scroll_obj = p.scroll_obj.min(max);
                p.scroll = p.scroll.min(max);
            });
            pintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|e| e.dpi = (wp.0 & 0xFFFF) as f32 / 96.0);
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: 640, y: 420 };
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // Al volver a la ventana se recarga la carpeta por si cambio por fuera.
            if (wp.0 & 0xFFFF) as u32 != WA_INACTIVE {
                let a = con(|e| if e.pestanas[e.activa].cargando { None } else { Some(e.activa) }).flatten();
                if let Some(a) = a {
                    cargar(a, true);
                }
            }
            LRESULT(0)
        }
        WM_LISTA => {
            recibir_listas();
            LRESULT(0)
        }
        WM_TAM => {
            let v: Vec<(PathBuf, u64)> = tamanos().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
            con(|e| {
                for (p, t) in v {
                    e.calculando.remove(&p);
                    e.tam_carpetas.insert(p, t);
                }
            });
            pintar();
            LRESULT(0)
        }
        ops::WM_OP_LISTA => {
            if wp.0 != 0 {
                avisar(crate::i18n::tr("La operación se canceló o no se pudo completar del todo."), true);
            }
            let a = con(|e| e.activa).unwrap_or(0);
            cargar(a, true);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let _ = KillTimer(hwnd, TIMER_ANIM);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            let editando = con(|e| {
                e.cursor_vis = !e.cursor_vis;
                e.foco != Foco::Lista || e.aviso.as_ref().map(|a| a.1.elapsed().as_secs() < 7).unwrap_or(false)
            })
            .unwrap_or(false);
            if editando {
                pintar();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            // Arrastrar una pestana la reordena.
            let arr = con(|e| e.arrastre).flatten();
            if let Some((i, _)) = arr {
                if let Some(Zona::Tab(j)) | Some(Zona::TabCerrar(j)) = zona_en(x, y) {
                    if j != i {
                        con(|e| {
                            let p = e.pestanas.remove(i);
                            e.pestanas.insert(j, p);
                            e.activa = j;
                            e.arrastre = Some((j, x));
                        });
                        pintar();
                    }
                }
                return LRESULT(0);
            }
            let z = zona_en(x, y);
            let z = match z {
                Some(Zona::Lista) => None,
                otra => otra,
            };
            if con(|e| std::mem::replace(&mut e.hover, z.clone()) != z).unwrap_or(false) {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = punto(lp);
            let _ = SetFocus(hwnd);
            let Some(z) = zona_en(x, y) else { return LRESULT(0) };
            let ctrl = wp.0 & 0x0008 != 0;
            let shift = wp.0 & 0x0004 != 0;
            if let Zona::Tab(i) = z {
                con(|e| e.arrastre = Some((i, x)));
                let _ = SetCapture(hwnd);
            }
            // Doble clic: el sistema lo manda como WM_LBUTTONDBLCLK; en la lista abre.
            let doble = msg == WM_LBUTTONDBLCLK;
            if doble && matches!(z, Zona::Tab(_) | Zona::TabNueva) {
                return LRESULT(0);
            }
            // Los botones actuan al soltar; la lista, las pestanas y los campos al presionar.
            if matches!(z, Zona::Fila(_) | Zona::Lista | Zona::Tab(_) | Zona::Ruta | Zona::Buscar) {
                clic(z, ctrl, shift, doble);
            } else {
                con(|e| e.ultimo_clic = (Instant::now(), None));
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            if con(|e| e.arrastre.take().is_some()).unwrap_or(false) {
                let _ = ReleaseCapture();
            }
            if let Some(z) = zona_en(x, y) {
                if !matches!(z, Zona::Fila(_) | Zona::Lista | Zona::Tab(_) | Zona::Ruta | Zona::Buscar) {
                    clic(z, false, false, false);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Clic del medio: cierra una pestana o abre una carpeta en una pestana nueva.
            let (x, y) = punto(lp);
            match zona_en(x, y) {
                Some(Zona::Tab(i)) | Some(Zona::TabCerrar(i)) => cerrar_pestana(i),
                Some(Zona::Fila(k)) => {
                    let r = con(|e| {
                        let p = &e.pestanas[e.activa];
                        p.items.get(p.vista[k]).filter(|x| x.dir).map(|x| x.ruta.clone())
                    })
                    .flatten();
                    if let Some(r) = r {
                        nueva_pestana(r, false);
                    }
                }
                Some(Zona::Lugar(r)) | Some(Zona::Segmento(r)) => nueva_pestana(r, false),
                _ => {}
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = punto(lp);
            let z = zona_en(x, y);
            let sobre = match z {
                Some(Zona::Fila(k)) => {
                    // Clic derecho sobre algo no marcado lo marca solo a el.
                    con(|e| {
                        let p = &mut e.pestanas[e.activa];
                        let i = p.vista[k];
                        if !p.sel.contains(&i) {
                            p.sel = [i].into_iter().collect();
                            p.ancla = Some(k);
                        }
                        p.foco = Some(k);
                    });
                    pintar();
                    true
                }
                Some(Zona::Lista) => {
                    con(|e| {
                        let a = e.activa;
                        e.pestanas[a].sel.clear();
                    });
                    pintar();
                    false
                }
                _ => return LRESULT(0),
            };
            let mut pt = POINT { x: x as i32, y: y as i32 };
            let _ = ClientToScreen(hwnd, &mut pt);
            menu_contextual(pt.x, pt.y, sobre);
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            // Botones laterales del mouse: atras y adelante.
            historial(if (wp.0 >> 16) & 0xFFFF == 1 { -1 } else { 1 });
            LRESULT(1)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            con(|e| {
                let fila = alto_fila(e);
                let alto = area_lista(e).bottom - area_lista(e).top;
                let a = e.activa;
                let p = &mut e.pestanas[a];
                let max = (p.vista.len() as f32 * fila - alto).max(0.0);
                p.scroll_obj = (p.scroll_obj - delta * fila * 3.0).clamp(0.0, max);
                animar_con(e.hwnd);
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
            match foco {
                Foco::Lista => {
                    if let Some(ch) = char::from_u32(c).filter(|ch| !ch.is_control()) {
                        saltar(ch);
                    }
                }
                Foco::Buscar => {
                    if c >= 32 || c == 8 || c == 127 {
                        con(|e| {
                            e.campo.caracter(c);
                            e.cursor_vis = true;
                        });
                        aplicar_busqueda();
                    }
                }
                _ => {
                    if c >= 32 || c == 8 || c == 127 {
                        con(|e| {
                            e.campo.caracter(c);
                            e.cursor_vis = true;
                        });
                        pintar();
                    }
                }
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_LEFT => historial(-1),
                VK_RIGHT => historial(1),
                VK_UP => subir(),
                VK_D => editar_ruta(),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            let ctrl = tecla_abajo(VK_CONTROL.0 as i32);
            let shift = tecla_abajo(VK_SHIFT.0 as i32);
            let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
            // Atajos que valen siempre.
            match vk {
                VK_T if ctrl => {
                    let r = con(|e| e.pestanas[e.activa].ruta().to_path_buf()).unwrap_or_else(datos::inicio);
                    nueva_pestana(r, true);
                    return LRESULT(0);
                }
                VK_W if ctrl => {
                    let a = con(|e| e.activa).unwrap_or(0);
                    cerrar_pestana(a);
                    return LRESULT(0);
                }
                VK_TAB if ctrl => {
                    con(|e| {
                        let n = e.pestanas.len() as i32;
                        e.activa = ((e.activa as i32 + if shift { -1 } else { 1 }).rem_euclid(n)) as usize;
                        e.foco = Foco::Lista;
                    });
                    pintar();
                    return LRESULT(0);
                }
                VK_L if ctrl => {
                    editar_ruta();
                    return LRESULT(0);
                }
                VK_F if ctrl => {
                    editar_busqueda();
                    return LRESULT(0);
                }
                VK_F3 => {
                    editar_busqueda();
                    return LRESULT(0);
                }
                VK_F5 => {
                    let a = con(|e| e.activa).unwrap_or(0);
                    cargar(a, true);
                    return LRESULT(0);
                }
                _ => {}
            }
            // Campos de texto.
            if foco != Foco::Lista {
                match vk {
                    VK_ESCAPE => {
                        if foco == Foco::Buscar {
                            con(|e| e.campo = Campo::default());
                            aplicar_busqueda();
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        } else if matches!(foco, Foco::Renombrar(_)) {
                            terminar_renombrar(false);
                        } else {
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        }
                    }
                    VK_RETURN => match foco {
                        Foco::Ruta => aceptar_ruta(),
                        Foco::Renombrar(_) => terminar_renombrar(true),
                        _ => {
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        }
                    },
                    VK_DOWN if foco == Foco::Buscar => {
                        con(|e| e.foco = Foco::Lista);
                        mover_foco(0, false, false);
                    }
                    _ => {
                        let (atendida, cambio) = con(|e| {
                            e.cursor_vis = true;
                            e.campo.tecla(vk, ctrl, shift, hwnd)
                        })
                        .unwrap_or((false, false));
                        if cambio && foco == Foco::Buscar {
                            aplicar_busqueda();
                        } else if atendida {
                            pintar();
                        }
                    }
                }
                return LRESULT(0);
            }
            // Lista.
            match vk {
                VK_UP => mover_foco(-1, shift, ctrl),
                VK_DOWN => mover_foco(1, shift, ctrl),
                VK_PRIOR => mover_foco(-100, shift, ctrl),
                VK_NEXT => mover_foco(100, shift, ctrl),
                VK_HOME => mover_foco(i32::MIN, shift, ctrl),
                VK_END => mover_foco(i32::MAX, shift, ctrl),
                VK_SPACE if ctrl => {
                    con(|e| {
                        let p = &mut e.pestanas[e.activa];
                        if let Some(i) = p.foco.and_then(|f| p.vista.get(f).copied()) {
                            if !p.sel.remove(&i) {
                                p.sel.insert(i);
                            }
                        }
                    });
                    pintar();
                }
                VK_RETURN => abrir_seleccion(ctrl),
                VK_BACK => historial(-1),
                VK_F2 => empezar_renombrar(),
                VK_DELETE => borrar(shift),
                VK_A if ctrl => seleccionar_todo(),
                VK_C if ctrl && shift => {
                    let (_, _, sel) = seleccion_actual();
                    ops::texto_poner(&sel.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n"));
                    avisar(crate::i18n::tr("Ruta copiada"), false);
                }
                VK_C if ctrl => copiar(false),
                VK_X if ctrl => copiar(true),
                VK_V if ctrl => pegar(),
                VK_D if ctrl => {
                    let (h, _, sel) = seleccion_actual();
                    ops::lanzar(h, Tipo::Duplicar, sel, None);
                }
                VK_N if ctrl && shift => crear_carpeta(),
                VK_ESCAPE => {
                    con(|e| {
                        let a = e.activa;
                        e.pestanas[a].sel.clear();
                    });
                    pintar();
                }
                VK_APPS => {
                    let r = con(|e| {
                        let p = &e.pestanas[e.activa];
                        let fila = alto_fila(e);
                        let l = area_lista(e);
                        p.foco.map(|f| (l.left + 60.0, l.top + (f as f32 + 1.0) * fila - p.scroll, !p.sel.is_empty()))
                    })
                    .flatten();
                    if let Some((x, y, sobre)) = r {
                        let mut pt = POINT { x: x as i32, y: y as i32 };
                        let _ = ClientToScreen(hwnd, &mut pt);
                        menu_contextual(pt.x, pt.y, sobre);
                    }
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

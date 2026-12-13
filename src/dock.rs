//! Dock: barra de tareas de Vantel al estilo de macOS.
//!
//! Abajo al centro del monitor principal, con el tema de Vantel. Muestra las apps ancladas,
//! las abiertas, separadores y la papelera. Los iconos se animan al pasar el mouse (varios
//! estilos), al abrir y al minimizar una app. Al pasar el mouse sobre una app abierta se ve
//! una vista previa de sus ventanas. Puede reemplazar la barra de tareas de Windows y
//! reservar su espacio. Se configura en Configurar > Barra de tareas.
//!
//! Fluidez: la ventana tiene un tamano fijo (no se redimensiona al pasar el mouse); lo que
//! cambia es su region de clic. Las animaciones van cuadro a cuadro sincronizadas con la
//! pantalla y calculadas segun el tiempo real transcurrido.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{Anclado, BarraTareas};
use crate::render::{self, rect, rgba, Surface};

const CLASE: PCWSTR = w!("Vantel_Dock");
const CLASE_VISTA: PCWSTR = w!("Vantel_DockVista");
/// Pide el siguiente cuadro de animacion.
const WM_CUADRO: u32 = WM_APP + 1;
/// Avisos de Windows sobre el espacio reservado.
const WM_DOCK_APPBAR: u32 = WM_APP + 2;
const WM_SALIDA_MOUSE: u32 = 0x02A3;
const TIMER_TICK: usize = 2;
/// Espera antes de abrir la vista previa.
const TIMER_ESPERA: usize = 3;
/// Revisa si hay que cerrar la vista previa.
const TIMER_VISTA: usize = 4;
/// Revisa el mouse cuando el dock se oculta solo.
const TIMER_OCULTO: usize = 5;
/// Alto de la franja que queda en el borde con el dock oculto (px).
const FRANJA: i32 = 2;
const LOGO: &[u8] = include_bytes!("../assets/logo/apps/png/vantel-vantel-1024.png");
const PAPELERA: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

// Menu contextual
const M_ANCLAR: usize = 1;
const M_DESANCLAR: usize = 2;
const M_CERRAR: usize = 3;
const M_NUEVA: usize = 4;
const M_SEPARADOR: usize = 5;
const M_QUITAR_SEP: usize = 6;
const M_ABRIR_PAPELERA: usize = 7;
const M_VACIAR: usize = 8;
const M_CONFIGURAR: usize = 9;
const M_ACTIVO: usize = 10;
const M_INICIO: usize = 11;
const M_ICONO: usize = 12;
/// Archivos recientes de la app (lista de salto): M_RECIENTE + indice.
const M_RECIENTE: usize = 100;

/// Avisos del shell (ventanas que piden atencion o se activan).
const HSHELL_FLASH: u32 = 0x8006;
const HSHELL_RUDEAPPACTIVATED: u32 = 0x8004;
static SHELLHOOK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Icono que se esta arrastrando con el mouse.
#[derive(Clone, Copy)]
struct Arrastre {
    indice: usize,
    x0: f32,
    y0: f32,
    x: f32,
    y: f32,
    /// Ya se movio lo suficiente para ser un arrastre (si no, es un clic).
    activo: bool,
}

#[derive(Clone, PartialEq)]
enum Tipo {
    Inicio,
    App,
    Separador,
    Papelera,
}

/// Un elemento del dock tal como se dibuja.
#[derive(Clone)]
struct Elem {
    /// Clave unica (para animaciones e iconos).
    clave: String,
    tipo: Tipo,
    nombre: String,
    /// Lo que se abre al hacer clic si no hay ventanas.
    ruta: String,
    /// Clave del grupo de apps abiertas (ruta del programa en minusculas).
    grupo: String,
    ventanas: Vec<isize>,
    minimizadas: usize,
    /// Indice en la lista de anclados de la config, si esta anclado.
    anclado: Option<usize>,
    /// Ya no esta: se esta achicando hasta desaparecer.
    saliendo: bool,
}

#[derive(Default, Clone)]
struct Anim {
    /// 0 = sin espacio, 1 = ocupa su lugar completo.
    aparecer: f32,
    /// Cuanto esta el mouse sobre este icono (0 a 1, suavizado).
    hover: f32,
    /// Segundos desde que empezo la animacion de apertura.
    apertura: Option<f32>,
    /// Segundos desde que empezo el rebote al pasar el mouse.
    rebote_hover: Option<f32>,
    /// Segundos desde que se minimizo una ventana.
    minimizar: Option<f32>,
    /// Segundos desde que se lanzo la app desde el dock (rebota hasta que abre).
    lanzado: Option<f32>,
    abiertas: usize,
    minimizadas: usize,
    /// Segundos desde que la app pidio atencion (rebota unas veces).
    atencion: Option<f32>,
    /// Pedia atencion en el cuadro anterior.
    atento: bool,
}

struct Dock {
    hwnd: HWND,
    /// Monitor donde esta este dock.
    hmon: isize,
    surface: Option<Surface>,
    dpi: f32,
    /// Mouse dentro de la ventana, si esta sobre el dock.
    mouse: Option<(f32, f32)>,
    /// Posicion x del mouse suavizada (para que el agrandado se mueva sin saltos).
    mx: f32,
    /// Fuerza del agrandado (0 a 1).
    k: f32,
    oculta: bool,
    /// Icono de cada elemento y el recuadro donde tiene dibujo (sin borde transparente).
    iconos: HashMap<String, Option<(ID2D1Bitmap1, D2D_RECT_F)>>,
    elems: Vec<Elem>,
    anims: HashMap<String, Anim>,
    /// Tramo horizontal de cada elemento: (x0, x1, indice).
    zonas: Vec<(f32, f32, usize)>,
    fondo: D2D_RECT_F,
    sobre: Option<usize>,
    ultimo: Instant,
    animando: bool,
    primera: bool,
    region: (i32, i32, i32, i32),
    fmt: Option<(String, f32, IDWriteTextFormat)>,
    /// Iconos elegidos en la config cuando se cargaron (si cambian, se recargan).
    firma_iconos: String,
    /// Giro del logo de Inicio (1 = menu abierto), como el logo de la barra superior.
    giro: f32,
    /// Tamano con que se cargaron los iconos (si cambia el alto del dock, se recargan).
    tam_cargado: i32,
    /// Quedan iconos por cargar (se sigue animando hasta tenerlos todos).
    faltan_iconos: bool,
    /// Formato del logo de Inicio (se crea una vez por tamano de dock).
    fmt_logo: Option<(f32, IDWriteTextFormat)>,
    appbar: bool,
    /// Ultimo espacio reservado (para no volver a reservar lo mismo y avisar a las otras barras sin fin).
    reserva: (i32, i32, i32, i32),
    /// Tamano y reserva con que se creo la ventana (si cambian, se recrea: la reserva de una ventana registrada no cambia).
    firma_tam: String,
    ticks: u32,
    /// Rectangulo de pantalla del elemento con vista previa pendiente.
    espera: Option<String>,
    /// Formato del numero de las insignias (se crea una vez por tamano).
    fmt_insignia: Option<(f32, IDWriteTextFormat)>,
    /// Cuanto esta escondido (0 = visible, 1 = oculto). Solo con "ocultar solo".
    escondido: f32,
    /// Hacia donde va: true = esconderse.
    esconder: bool,
    /// Ultima vez que el mouse estuvo sobre el dock visible.
    visto: Instant,
}

thread_local! {
    /// Un dock por monitor.
    static DOCK: RefCell<Vec<Dock>> = const { RefCell::new(Vec::new()) };
    /// Dock con el que se esta trabajando (el de la ventana que recibio el mensaje).
    static ACTUAL: Cell<isize> = const { Cell::new(0) };
    /// El bucle de animacion esta corriendo.
    static BUCLE: Cell<bool> = const { Cell::new(false) };
    /// Tiempo de calculo y dibujo del cuadro actual (para el diagnostico).
    static DIBUJO: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
    static VISTA: RefCell<Option<Vista>> = const { RefCell::new(None) };
    /// Ventanas que pidieron atencion (parpadean en la barra de tareas de Windows).
    static ATENCION: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    /// Identificador de app (AUMID) de cada ventana, para unirla con sus notificaciones y recientes.
    static AUMIDS: RefCell<HashMap<isize, Option<String>>> = RefCell::new(HashMap::new());
    static ARRASTRE: Cell<Option<Arrastre>> = const { Cell::new(None) };
    /// El menu del clic derecho del dock esta abierto (el dock oculto no se esconde mientras tanto).
    static MENU: Cell<bool> = const { Cell::new(false) };
    /// Ultima vez (hora de Windows) que cada app del dock estuvo en primer plano: sus notificaciones
    /// anteriores ya se vieron y no cuentan en la insignia.
    static VISTAS: RefCell<HashMap<String, i64>> = RefCell::new(HashMap::new());
}

fn ahora_ft() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

fn en_atencion(h: isize) -> bool {
    ATENCION.with(|a| a.borrow().contains(&h))
}

/// Aviso del shell: una ventana pide atencion, o se activo (y deja de pedirla).
fn aviso_shell(codigo: u32, h: isize) {
    match codigo {
        HSHELL_FLASH => {
            if unsafe { GetForegroundWindow() }.0 as isize != h {
                ATENCION.with(|a| a.borrow_mut().insert(h));
            }
        }
        HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED => {
            ATENCION.with(|a| a.borrow_mut().remove(&h));
            marcar_vista(h);
            // Al abrirse el menu Inicio o el buscador de Windows sobre un juego, el dock vuelve.
            pantalla_completa();
        }
        _ => return,
    }
    despertar();
}

/// Identificador de app (AUMID) de una ventana, si lo tiene. Se guarda por ventana.
fn aumid_ventana(h: isize) -> Option<String> {
    if let Some(v) = AUMIDS.with(|m| m.borrow().get(&h).cloned()) {
        return v;
    }
    let v = unsafe {
        use windows::Win32::System::Com::StructuredStorage::PropVariantToBSTR;
        use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
        (|| {
            let ps: IPropertyStore = SHGetPropertyStoreForWindow(HWND(h as *mut _)).ok()?;
            let clave = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
            let pv = ps.GetValue(&clave).ok()?;
            let s = PropVariantToBSTR(&pv).ok()?.to_string();
            (!s.is_empty()).then_some(s)
        })()
    };
    AUMIDS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 400 {
            m.clear();
        }
        m.insert(h, v.clone());
    });
    v
}

/// Identificador de app de un elemento del dock: el de su acceso de la Store o el de sus ventanas.
fn aumid_de(e: &Elem) -> Option<String> {
    if let Some(a) = e.ruta.strip_prefix("shell:AppsFolder\\") {
        return Some(a.to_string());
    }
    e.ventanas.iter().find_map(|h| aumid_ventana(*h))
}

/// Cuantas notificaciones tiene una app en el centro de notificaciones (para su insignia).
/// Solo cuentan las que llegaron despues de la ultima vez que la app estuvo en primer plano.
fn insignia(e: &Elem, conteo: &HashMap<String, Vec<i64>>) -> usize {
    if e.tipo != Tipo::App {
        return 0;
    }
    let visto = VISTAS.with(|v| v.borrow().get(&e.clave).copied()).unwrap_or(0);
    let nuevas = |l: Option<&Vec<i64>>| l.map(|l| l.iter().filter(|t| **t > visto).count()).unwrap_or(0);
    let por_id = aumid_de(e).map(|a| nuevas(conteo.get(&a.to_lowercase()))).unwrap_or(0);
    let por_nombre = nuevas(conteo.get(&format!("nombre:{}", e.nombre.to_lowercase())));
    por_id.max(por_nombre)
}

/// Marca como vistas las notificaciones de la app que esta en primer plano.
fn marcar_vista(fg: isize) {
    let Some(clave) = con_dock(|k| k.elems.iter().find(|e| e.ventanas.contains(&fg)).map(|e| e.clave.clone())).flatten() else { return };
    let t = ahora_ft();
    VISTAS.with(|v| v.borrow_mut().insert(clave, t));
}

/// Archivos recientes de una app (su lista de salto): (nombre, ruta).
fn recientes(aumid: &str) -> Vec<(String, String)> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::IObjectArray;
    let mut v = Vec::new();
    unsafe {
        let Ok(l): windows::core::Result<IApplicationDocumentLists> = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else { return v };
        if l.SetAppID(&HSTRING::from(aumid)).is_err() {
            return v;
        }
        let Ok(arr): windows::core::Result<IObjectArray> = l.GetList(ADLT_RECENT, 10) else { return v };
        let n = arr.GetCount().unwrap_or(0).min(10);
        let texto = |it: &IShellItem, s: SIGDN| -> Option<String> {
            let p = it.GetDisplayName(s).ok()?;
            let t = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            t
        };
        for i in 0..n {
            let Ok(it): windows::core::Result<IShellItem> = arr.GetAt(i) else { continue };
            if let (Some(nombre), Some(ruta)) = (texto(&it, SIGDN_NORMALDISPLAY), texto(&it, SIGDN_DESKTOPABSOLUTEPARSING)) {
                v.push((nombre, ruta));
            }
        }
    }
    v
}

fn fijar(h: HWND) {
    ACTUAL.with(|a| a.set(h.0 as isize));
}

/// Trabaja con el dock actual.
fn con_dock<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    let h = ACTUAL.with(|a| a.get());
    DOCK.with(|d| d.try_borrow_mut().ok().and_then(|mut v| v.iter_mut().find(|k| k.hwnd.0 as isize == h).map(f)))
}

fn hwnd_dock() -> Option<HWND> {
    con_dock(|k| k.hwnd)
}

fn docks() -> Vec<HWND> {
    DOCK.with(|d| d.try_borrow().map(|v| v.iter().map(|k| k.hwnd).collect()).unwrap_or_default())
}

/// Monitores: (identificador, es el principal, nombre de Windows como DISPLAY2).
fn monitores() -> Vec<(isize, bool, String)> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let v = &mut *(data.0 as *mut Vec<(isize, bool, String)>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hm, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            let n = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
            let nombre = String::from_utf16_lossy(&mi.szDevice[..n]).trim_start_matches("\\\\.\\").to_string();
            v.push((hm.0 as isize, mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0, nombre));
        }
        TRUE
    }
    let mut v: Vec<(isize, bool, String)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by(|a, b| a.2.cmp(&b.2));
    v
}

/// Monitores para elegir en Ajustes: (nombre de Windows, es el principal), en orden.
pub fn lista_monitores() -> Vec<(String, bool)> {
    monitores().into_iter().map(|(_, p, n)| (n, p)).collect()
}

struct Medidas {
    s: f32,
    pad: f32,
    borde: f32,
    alto: f32,
    margen: f32,
    sep: f32,
    /// Alto de la ventana sobre el fondo, para que los iconos crezcan y quepa el nombre.
    extra: f32,
}

fn medidas(t: &BarraTareas, d: f32) -> Medidas {
    let alto = t.alto.clamp(32, 96) as f32 * d;
    let s = alto - 14.0 * d;
    let aum = t.aumento.clamp(1.0, 2.2);
    Medidas { s, pad: t.espacio_iconos.min(40) as f32 * d, borde: 10.0 * d, alto, margen: t.distancia_borde.min(80) as f32 * d, sep: 14.0 * d, extra: s * (aum - 1.0) + 60.0 * d }
}

fn velocidad(app: &crate::App) -> f32 {
    match app.cfg.animacion.velocidad.as_str() {
        "suave" => 0.7,
        "rapida" => 1.5,
        _ => 1.0,
    }
}

fn suave(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    1.0 - (1.0 - v).powi(3)
}

/// Rebote que se va apagando: dos saltos en `dur` segundos.
fn salto(t: f32, dur: f32, alto: f32) -> f32 {
    if t >= dur {
        return 0.0;
    }
    let p = t / dur;
    alto * (p * std::f32::consts::PI * 2.0).sin().abs() * (1.0 - p)
}

// ---------------------------------------------------------------------------------------------
// Crear, ubicar y quitar
// ---------------------------------------------------------------------------------------------

/// Crea, ubica o quita el dock segun la configuracion. Se llama al iniciar y al cambiar la config.
/// Lo que define el tamano y la reserva del dock: si cambia, hay que recrear la ventana.
fn firma_tamano() -> String {
    crate::con_app(|a| {
        let t = &a.cfg.barra_tareas;
        format!("{}|{}|{}|{}", t.alto, t.distancia_borde, t.reservar_espacio, t.ocultar_auto)
    })
    .unwrap_or_default()
}

pub fn sincronizar() {
    sincronizar_con(false);
}

/// Al arrancar: lo que habla con la barra de Windows (recuperarla si quedo oculta y volver a
/// ocultarla) tarda cientos de milisegundos porque espera al Explorador, asi que va en otro
/// hilo y el dock aparece sin esperar.
pub fn sincronizar_inicio() {
    let ocultar = crate::con_app(|a| a.cfg.barra_tareas.activa && a.cfg.barra_tareas.ocultar_windows).unwrap_or(false);
    std::thread::spawn(move || {
        recuperar();
        barra_windows(ocultar);
    });
    sincronizar_con(true);
}

fn sincronizar_con(sin_barra_windows: bool) {
    let (activa, ocultar, todos, elegido) = crate::con_app(|a| {
        let t = &a.cfg.barra_tareas;
        // El dock es gratis (perfiles Vantel y Minima sin cuenta).
        let activa = t.activa;
        (activa, activa && t.ocultar_windows, t.todos_los_monitores, t.monitor_dock.clone())
    })
    .unwrap_or((false, false, false, String::new()));
    if !sin_barra_windows {
        barra_windows(ocultar);
    }
    if !activa {
        quitar_docks();
        return;
    }
    importar_anclados_windows();
    // Monitores donde tiene que haber dock: todos, el elegido o el principal
    // (si el elegido no esta conectado, va al principal).
    let mons = monitores();
    let mut queridos: Vec<isize> = if todos {
        mons.iter().map(|(h, _, _)| *h).collect()
    } else {
        let el = mons.iter().find(|(_, _, n)| !elegido.is_empty() && *n == elegido).or_else(|| mons.iter().find(|(_, p, _)| *p));
        el.map(|(h, _, _)| *h).into_iter().collect()
    };
    if queridos.is_empty() {
        queridos = mons.iter().take(1).map(|(h, _, _)| *h).collect();
    }
    let mut actuales: Vec<isize> = DOCK.with(|d| d.try_borrow().map(|v| v.iter().map(|k| k.hmon).collect()).unwrap_or_default());
    queridos.sort_unstable();
    actuales.sort_unstable();
    if queridos != actuales {
        quitar_docks();
        for m in queridos {
            crear(m);
        }
        return;
    }
    // Si cambio el tamano o la reserva, se recrean las ventanas: la reserva de una ventana
    // ya registrada no cambia (comprobado); solo un hwnd nuevo la fija.
    let firma = firma_tamano();
    let cambia = DOCK.with(|d| d.try_borrow().map(|v| v.iter().any(|k| k.firma_tam != firma)).unwrap_or(false));
    if cambia {
        quitar_docks();
        for m in queridos {
            crear(m);
        }
        return;
    }
    for h in docks() {
        fijar(h);
        refrescar();
        ubicar();
        pedir_cuadro();
    }
}

/// La primera vez que se usa el dock trae lo que la persona tenia anclado en la barra de tareas
/// de Windows (en el orden en que lo anclo), para que no tenga que armarlo de nuevo. Se hace
/// una sola vez: despues el dock es independiente.
fn importar_anclados_windows() {
    if crate::con_app(|a| a.cfg.barra_tareas.anclados_importados).unwrap_or(true) {
        return;
    }
    let lista = anclados_de_windows();
    crate::con_app(|a| {
        let l = &mut a.cfg.barra_tareas.anclados;
        for (nombre, ruta, clave) in lista {
            let repetido = l.iter().any(|x| (!clave.is_empty() && x.clave == clave) || x.ruta.eq_ignore_ascii_case(&ruta) || (!x.nombre.is_empty() && x.nombre.eq_ignore_ascii_case(&nombre)));
            if repetido {
                continue;
            }
            let p = if l.last().is_some_and(|x| x.tipo == "papelera") { l.len() - 1 } else { l.len() };
            l.insert(p, Anclado { tipo: "app".into(), nombre, ruta, clave, ..Default::default() });
        }
        a.cfg.barra_tareas.anclados_importados = true;
        crate::guardar_cfg(a);
    });
}

/// Accesos anclados a la barra de tareas de Windows: (nombre, acceso .lnk, programa en minusculas).
fn anclados_de_windows() -> Vec<(String, String, String)> {
    let Ok(appdata) = std::env::var("APPDATA") else { return Vec::new() };
    let carpeta = std::path::Path::new(&appdata).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    let Ok(lista) = std::fs::read_dir(carpeta) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, std::path::PathBuf)> = lista
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.created()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    // Mas o menos el orden en que se anclaron.
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter()
        .map(|(_, p)| {
            let nombre = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ruta = p.to_string_lossy().to_string();
            let clave = destino_lnk(&ruta).map(|d| d.to_lowercase()).filter(|d| d.ends_with(".exe")).unwrap_or_default();
            (nombre, ruta, clave)
        })
        .collect()
}

/// Programa al que apunta un acceso directo (.lnk).
fn destino_lnk(lnk: &str) -> Option<String> {
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    unsafe {
        let enlace: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let archivo: IPersistFile = enlace.cast().ok()?;
        archivo.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        enlace.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
    }
}

fn quitar_docks() {
    for h in docks() {
        destruir(h);
    }
}

/// Quita los docks y devuelve la barra de Windows (al salir de Vantel o al recrear las barras).
pub fn quitar() {
    quitar_docks();
    barra_windows(false);
}

fn destruir(h: HWND) {
    if VISTA.with(|v| v.try_borrow().ok().and_then(|g| g.as_ref().map(|x| x.dock == h)).unwrap_or(false)) {
        cerrar_vista();
    }
    fijar(h);
    quitar_appbar(h);
    DOCK.with(|d| {
        if let Ok(mut v) = d.try_borrow_mut() {
            v.retain(|k| k.hwnd != h);
        }
    });
    unsafe {
        let _ = DestroyWindow(h);
    }
}

fn registrar(clase: PCWSTR, proc_: WNDPROC) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc_,
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: clase,
            ..Default::default()
        };
        // Si la clase ya existe, falla sin problema.
        RegisterClassExW(&wc);
    }
}

fn crear(hmon: isize) {
    registrar(CLASE, Some(wndproc));
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        // Se crea ya dentro de su monitor para que tome la escala (DPI) correcta desde el inicio.
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(HMONITOR(hmon as *mut _), &mut mi);
        let (x0, y0) = (mi.rcWork.left + 10, mi.rcWork.bottom - 20);
        match CreateWindowExW(ex, CLASE, w!("Vantel dock"), WS_POPUP, x0, y0, 10, 10, None, None, hinst, None) {
            Ok(h) => h,
            Err(_) => {
                crate::config::log(crate::i18n::tr("No se pudo crear el dock."));
                return;
            }
        }
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    let auto = crate::con_app(|a| a.cfg.barra_tareas.ocultar_auto).unwrap_or(false);
    DOCK.with(|d| {
        d.borrow_mut().push(Dock {
            hwnd,
            hmon,
            surface: None,
            dpi: if dpi > 0.0 { dpi } else { 1.0 },
            mouse: None,
            mx: 0.0,
            k: 0.0,
            oculta: false,
            iconos: HashMap::new(),
            elems: Vec::new(),
            anims: HashMap::new(),
            zonas: Vec::new(),
            fondo: rect(0.0, 0.0, 0.0, 0.0),
            sobre: None,
            ultimo: Instant::now(),
            animando: false,
            primera: true,
            region: (0, 0, 0, 0),
            fmt: None,
            fmt_logo: None,
            faltan_iconos: false,
            tam_cargado: 0,
            giro: 0.0,
            firma_iconos: String::new(),
            appbar: false,
            reserva: (0, 0, 0, 0),
            firma_tam: firma_tamano(),
            ticks: 0,
            espera: None,
            fmt_insignia: None,
            escondido: if auto { 1.0 } else { 0.0 },
            esconder: auto,
            visto: Instant::now(),
        })
    });
    unsafe {
        // Avisos de ventanas que piden atencion.
        let m = RegisterWindowMessageW(w!("SHELLHOOK"));
        if m != 0 && RegisterShellHookWindow(hwnd).as_bool() {
            SHELLHOOK.store(m, std::sync::atomic::Ordering::Relaxed);
        }
        // Soltar archivos o programas sobre el dock para anclarlos.
        DragAcceptFiles(hwnd, true);
        for m in [WM_DROPFILES, WM_COPYDATA, 0x0049] {
            let _ = ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, None);
        }
    }
    fijar(hwnd);
    crate::con_app(|a| a.apps.forzar());
    refrescar();
    unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
    ubicar();
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TIMER_TICK, 400, None);
        if auto {
            SetTimer(hwnd, TIMER_OCULTO, 60, None);
        }
    }
    pedir_cuadro();
}

/// Monitor del dock actual: (pantalla completa, area de trabajo).
fn monitor() -> (RECT, RECT) {
    let h = con_dock(|k| k.hmon).unwrap_or(0);
    unsafe {
        let hm = if h != 0 { HMONITOR(h as *mut _) } else { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        (mi.rcMonitor, mi.rcWork)
    }
}

/// Ubica la ventana: todo el ancho del monitor y alto fijo. Si se reserva espacio, se registra
/// como barra de Windows (appbar) abajo para que las ventanas maximizadas no queden debajo.
fn ubicar() {
    let Some((hwnd, dpi, t, ya_appbar, escondido)) = crate::con_app(|a| con_dock(|k| (k.hwnd, k.dpi, a.cfg.barra_tareas.clone(), k.appbar, k.escondido))).flatten() else { return };
    let m = medidas(&t, dpi);
    let (mon, work) = monitor();
    let alto_dock = (m.margen + m.alto).round() as i32;
    let alto_v = (m.margen + m.alto + m.extra).round() as i32;
    // Oculto solo: no reserva espacio y aparece encima de las ventanas, sin empujarlas.
    let abajo = if t.ocultar_auto {
        quitar_appbar(hwnd);
        work.bottom
    } else if t.reservar_espacio {
        unsafe {
            let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_DOCK_APPBAR, uEdge: ABE_BOTTOM, ..Default::default() };
            let mut registrado = ya_appbar;
            if !ya_appbar {
                if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                    registrado = true;
                    con_dock(|k| k.appbar = true);
                } else {
                    crate::config::log(&format!("dock reserva: Windows no acepto registrar el dock del monitor {:?}", (mon.left, mon.top, mon.right, mon.bottom)));
                }
            }
            if registrado {
                abd.rc = RECT { left: mon.left, top: mon.bottom - alto_dock, right: mon.right, bottom: mon.bottom };
                SHAppBarMessage(ABM_QUERYPOS, &mut abd);
                abd.rc.top = abd.rc.bottom - alto_dock;
                let r = (abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
                // La reserva se pide a Windows solo cuando cambia. Si despues Windows no la aplica
                // (pasa en un monitor donde tiene su propia barra, aunque este oculta), se fija el
                // area de trabajo de ese monitor a mano, sin volver a pedirla: pedirla de nuevo hacia
                // que Windows rehiciera todo y las ventanas saltaran. Como maximo cada 5 segundos.
                if con_dock(|k| std::mem::replace(&mut k.reserva, r) != r).unwrap_or(true) {
                    SHAppBarMessage(ABM_SETPOS, &mut abd);
                    crate::pedir_revision_iconos();
                }
                let (_, ahora) = monitor();
                if ahora.bottom > abd.rc.top + 1 {
                    thread_local!(static ULTIMA: Cell<Option<Instant>> = const { Cell::new(None) });
                    let toca = ULTIMA.with(|u| u.get().map(|t| t.elapsed().as_secs_f32() > 5.0).unwrap_or(true));
                    if toca {
                        ULTIMA.with(|u| u.set(Some(Instant::now())));
                        let area = RECT { left: ahora.left, top: ahora.top, right: ahora.right, bottom: abd.rc.top };
                        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&area as *const RECT as *mut _), SPIF_SENDCHANGE);
                        crate::pedir_revision_iconos();
                    }
                }
                abd.rc.bottom
            } else {
                work.bottom
            }
        }
    } else {
        quitar_appbar(hwnd);
        work.bottom
    };
    let (x, w, mut y) = (mon.left, mon.right - mon.left, abajo - alto_v);
    if t.ocultar_auto {
        // Escondido baja hasta dejar solo la franja del borde.
        y += ((alto_v - FRANJA) as f32 * escondido).round() as i32;
    }
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        if r.left != x || r.top != y || r.right - r.left != w || r.bottom - r.top != alto_v {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, alto_v, SWP_NOACTIVATE);
        }
    }
}

/// Verifica que la reserva del dock exista y tenga la medida pedida; si no, reubica
/// (ubicar ya re-registra cuando toca achicar). Corre cada ~5 s desde main.rs.
pub(crate) fn verificar_reserva() {
    let Some((hwnd, dpi, t, ya)) = crate::con_app(|a| con_dock(|k| (k.hwnd, k.dpi, a.cfg.barra_tareas.clone(), k.appbar))).flatten() else { return };
    if !t.reservar_espacio || t.ocultar_auto || !ya {
        return;
    }
    let m = medidas(&t, dpi);
    let (mon, _) = monitor();
    let alto_dock = (m.margen + m.alto).round() as i32;
    // El registro sigue existiendo y con la medida pedida:
    let sano = unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_DOCK_APPBAR, uEdge: ABE_BOTTOM, rc: RECT { left: mon.left, top: mon.bottom - alto_dock, right: mon.right, bottom: mon.bottom }, ..Default::default() };
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.bottom - abd.rc.top > 0
    };
    // En el monitor principal, la workarea debe calzar con el tope del dock.
    let wa_mal = mon.left == 0 && mon.top == 0 && unsafe {
        let mut wa = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        wa.bottom != mon.bottom - alto_dock
    };
    thread_local!(static REPAROS: Cell<u32> = const { Cell::new(0) });
    if sano && !wa_mal {
        REPAROS.with(|c| c.set(0));
        RECREACIONES_DOCK.with(|c| c.set((0, None)));
        return;
    }
    // la pasada 1 ya no marca appbar=false (eso hacia fallar ABM_NEW sobre
    // un hwnd aun registrado y dejaba un registro huerfano al destruirlo); solo fuerza a pedir
    // de nuevo la posicion. La recreacion va por el bucle de mensajes (nunca dentro de un
    // wndproc, por ejemplo con el menu del dock abierto) y tiene tope: el contador ya no vuelve
    // a 0 al recrear, asi que no se repite para siempre.
    let pasada = REPAROS.with(|c| { let p = c.get() + 1; c.set(p); p });
    if pasada == 1 {
        con_dock(|k| k.reserva = (0, 0, 0, 0));
        ubicar();
    } else {
        REPAROS.with(|c| c.set(0));
        if crate::permitir_recreacion(&RECREACIONES_DOCK, crate::i18n::tr("barra de tareas (dock)")) {
            crate::pedir_recrear_barras();
        }
    }
}

thread_local! {
    /// Recreaciones seguidas del dock sin que la reserva quede bien, y desde cuando se espera.
    static RECREACIONES_DOCK: Cell<(u32, Option<Instant>)> = const { Cell::new((0, None)) };
}

fn quitar_appbar(hwnd: HWND) {
    con_dock(|k| k.reserva = (0, 0, 0, 0));
    if con_dock(|k| std::mem::replace(&mut k.appbar, false)).unwrap_or(false) {
        unsafe {
            let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
            // Puede haber mas de un registro pegado para este hwnd: se quitan todas las capas.
            for _ in 0..4 {
                if SHAppBarMessage(ABM_REMOVE, &mut abd) == 0 {
                    break;
                }
            }
        }
        crate::pedir_revision_iconos();
    }
}

// ---------------------------------------------------------------------------------------------
// Barra de tareas de Windows
// ---------------------------------------------------------------------------------------------

fn archivo_estado() -> std::path::PathBuf {
    crate::config::carpeta().join("barra_windows.txt")
}

fn barras_windows() -> Vec<HWND> {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        let mut c = [0u16; 64];
        let n = GetClassNameW(h, &mut c);
        let clase = String::from_utf16_lossy(&c[..n.max(0) as usize]);
        // La ventana de la bandeja de Vantel tiene la misma clase: no es la barra de Windows.
        if (clase == "Shell_TrayWnd" || clase == "Shell_SecondaryTrayWnd") && h.0 as isize != crate::bandeja::ventana() {
            (*(lp.0 as *mut Vec<HWND>)).push(h);
        }
        TRUE
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Oculta o devuelve la barra de tareas de Windows. Al ocultarla se pone en "ocultar
/// automaticamente" para que libere su espacio; el estado anterior se guarda en un archivo
/// para devolverlo aunque Vantel se cierre de golpe (se revisa al iniciar).
/// "Mostrar mi barra de tareas en todas las pantallas" de Windows. Mientras esta encendida, Windows
/// le guarda el borde de abajo de cada monitor secundario a su barra (aunque este oculta) y no aplica
/// el espacio que reserva el dock. Se apaga mientras el dock reemplaza a la barra de Windows y se
/// devuelve como estaba al desactivarlo (el valor anterior queda en un archivo, como el del ocultamiento).
fn barras_en_todas(ocultar: bool) {
    use windows::Win32::System::Registry::*;
    const CLAVE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    const VALOR: PCWSTR = w!("MMTaskbarEnabled");
    let ruta = crate::config::carpeta().join("barras_monitores.txt");
    let leer = || -> u32 {
        let (mut v, mut tam) = (1u32, 4u32);
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, CLAVE, VALOR, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut tam)) };
        // Sin el valor, Windows la muestra en todas las pantallas.
        if r.is_ok() { v } else { 1 }
    };
    let escribir = |v: u32| unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, CLAVE, VALOR, REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
        // Avisa al Explorador para que lo aplique sin reiniciar.
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("TraySettings").as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None);
    };
    if ocultar {
        if !ruta.exists() {
            let antes = leer();
            let _ = std::fs::write(&ruta, antes.to_string());
            if antes != 0 {
                escribir(0);
            }
        }
    } else if let Ok(t) = std::fs::read_to_string(&ruta) {
        let antes: u32 = t.trim().parse().unwrap_or(1);
        if leer() != antes {
            escribir(antes);
        }
        let _ = std::fs::remove_file(&ruta);
    }
}

fn barra_windows(ocultar: bool) {
    barras_en_todas(ocultar);
    let ruta = archivo_estado();
    let barras = barras_windows();
    let Some(principal) = barras.iter().copied().find(|h| unsafe {
        let mut c = [0u16; 32];
        let n = GetClassNameW(*h, &mut c);
        String::from_utf16_lossy(&c[..n.max(0) as usize]) == "Shell_TrayWnd"
    }) else {
        return;
    };
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: principal, ..Default::default() };
        if ocultar {
            if !ruta.exists() {
                let mut estado = SHAppBarMessage(ABM_GETSTATE, &mut abd);
                // si el autoocultar lo dejo puesto Vantel (marca sin archivo),
                // no se guarda como "lo que tenia la persona": eso la dejaba pegada para siempre.
                if marca_autoocultar() {
                    estado &= !(ABS_AUTOHIDE as usize);
                }
                // Escritura atomica: nunca queda un archivo a medias.
                let tmp = ruta.with_extension("tmp");
                if std::fs::write(&tmp, estado.to_string()).is_ok() {
                    let _ = std::fs::rename(&tmp, &ruta);
                }
                fijar_marca_autoocultar(true);
                abd.lParam = LPARAM(ABS_AUTOHIDE as isize);
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
            for h in &barras {
                if IsWindowVisible(*h).as_bool() {
                    let _ = ShowWindow(*h, SW_HIDE);
                }
            }
        } else {
            // Devolver: el estado que tenia (por ejemplo, sin ocultarse sola) y mostrarla siempre,
            // aunque no exista el archivo, para que nunca quede el escritorio sin barra.
            if let Ok(t) = std::fs::read_to_string(&ruta) {
                let estado: isize = t.trim().parse().unwrap_or(ABS_ALWAYSONTOP as isize);
                abd.lParam = LPARAM(estado);
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
                let _ = std::fs::remove_file(&ruta);
                fijar_marca_autoocultar(false);
            } else if marca_autoocultar() {
                // Sin archivo pero Vantel habia puesto el autoocultar: se quita. Sin la marca no
                // se toca, por si la persona usa autoocultar por su cuenta.
                abd.lParam = LPARAM(ABS_ALWAYSONTOP as isize);
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
                fijar_marca_autoocultar(false);
            }
            for h in &barras {
                if !IsWindowVisible(*h).as_bool() {
                    let _ = ShowWindow(*h, SW_SHOW);
                }
            }
        }
    }
}

/// Marca en el registro (HKCU\Software\Vantel) de que el autoocultar de la barra de Windows lo
/// puso Vantel. Vive fuera de la carpeta de datos para sobrevivir a limpiezas.
fn marca_autoocultar() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut tam) = (0u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Vantel"), w!("AutoocultarPuesto"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut tam)) };
    r.is_ok() && v != 0
}

fn fijar_marca_autoocultar(si: bool) {
    use windows::Win32::System::Registry::*;
    unsafe {
        if si {
            let v = 1u32;
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\Vantel"), w!("AutoocultarPuesto"), REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Software\\Vantel"), w!("AutoocultarPuesto"));
        }
    }
}

/// Al iniciar Vantel: si quedo la barra de Windows oculta por un cierre inesperado, se devuelve.
pub fn recuperar() {
    if archivo_estado().exists() || marca_autoocultar() || crate::config::carpeta().join("barras_monitores.txt").exists() {
        barra_windows(false);
    }
}

/// Devuelve la barra de tareas de Windows tal como estaba (tambien lo usa el boton de
/// Configurar, que corre en otro proceso).
pub fn restaurar_barra_windows() {
    barra_windows(false);
}

// ---------------------------------------------------------------------------------------------
// Elementos
// ---------------------------------------------------------------------------------------------

fn minimizadas(v: &[isize]) -> usize {
    v.iter().filter(|h| unsafe { IsIconic(HWND(**h as *mut _)) }.as_bool()).count()
}

fn elem_app(clave: String, nombre: String, ruta: String, grupo: String, ventanas: Vec<isize>, anclado: Option<usize>) -> Elem {
    let minimizadas = minimizadas(&ventanas);
    Elem { clave, tipo: Tipo::App, nombre, ruta, grupo, ventanas, minimizadas, anclado, saliendo: false }
}

fn separador(clave: String, anclado: Option<usize>) -> Elem {
    Elem { clave, tipo: Tipo::Separador, nombre: String::new(), ruta: String::new(), grupo: String::new(), ventanas: Vec::new(), minimizadas: 0, anclado, saliendo: false }
}

/// Arma la lista del dock: anclados en su orden y despues las apps abiertas sin anclar
/// (antes de la papelera si esta al final), con separadores automaticos entre los grupos.
fn armar(app: &crate::App, hmon: isize) -> Vec<Elem> {
    let t = &app.cfg.barra_tareas;
    // Con "solo sus apps", cada dock muestra solo las ventanas que estan en su monitor.
    let filtrar = t.todos_los_monitores && t.solo_su_monitor;
    let en_monitor = |v: &Vec<isize>| -> Vec<isize> {
        if !filtrar {
            return v.clone();
        }
        v.iter().copied().filter(|h| unsafe { MonitorFromWindow(HWND(*h as *mut _), MONITOR_DEFAULTTONEAREST) }.0 as isize == hmon).collect()
    };
    let mut v: Vec<Elem> = Vec::new();
    let mut usados: HashSet<String> = HashSet::new();
    for (i, a) in t.anclados.iter().enumerate() {
        match a.tipo.as_str() {
            "separador" => v.push(separador(format!("sep:{i}"), Some(i))),
            "inicio" => v.push(Elem { clave: "inicio".into(), tipo: Tipo::Inicio, nombre: "Inicio".into(), ruta: String::new(), grupo: if a.icono.is_empty() { "logo_vantel".into() } else { a.icono.clone() }, ventanas: Vec::new(), minimizadas: 0, anclado: Some(i), saliendo: false }),
            "papelera" => v.push(Elem { clave: "papelera".into(), tipo: Tipo::Papelera, nombre: crate::i18n::tr("Papelera de reciclaje").into(), ruta: "shell:RecycleBinFolder".into(), grupo: String::new(), ventanas: Vec::new(), minimizadas: 0, anclado: Some(i), saliendo: false }),
            _ => {
                let g = app.apps.grupos.iter().find(|g| !a.clave.is_empty() && g.exe == a.clave);
                if let Some(g) = g {
                    usados.insert(g.exe.clone());
                }
                let nombre = if a.nombre.is_empty() { g.map(|g| g.nombre.clone()).unwrap_or_else(|| a.ruta.clone()) } else { a.nombre.clone() };
                let clave = format!("app:{}", if a.clave.is_empty() { a.ruta.to_lowercase() } else { a.clave.clone() });
                v.push(elem_app(clave, nombre, a.ruta.clone(), a.clave.clone(), g.map(|g| en_monitor(&g.ventanas)).unwrap_or_default(), Some(i)));
            }
        }
    }
    if t.mostrar_abiertas {
        let extra: Vec<Elem> = app
            .apps
            .grupos
            .iter()
            .filter(|g| !usados.contains(&g.exe))
            .map(|g| (g, en_monitor(&g.ventanas)))
            .filter(|(_, v)| !v.is_empty())
            .map(|(g, v)| elem_app(format!("app:{}", g.exe), g.nombre.clone(), String::new(), g.exe.clone(), v, None))
            .collect();
        if !extra.is_empty() {
            let pos = if v.last().is_some_and(|e| e.tipo == Tipo::Papelera) { v.len() - 1 } else { v.len() };
            let mut bloque = Vec::new();
            if pos > 0 && v[pos - 1].tipo == Tipo::App {
                bloque.push(separador("sep:auto1".into(), None));
            }
            bloque.extend(extra);
            if pos < v.len() && (pos == 0 || v[pos - 1].tipo != Tipo::Separador) {
                bloque.push(separador("sep:auto2".into(), None));
            }
            v.splice(pos..pos, bloque);
        }
    }
    v
}

/// Mezcla la lista nueva con la anterior: lo que ya no esta queda como "saliendo" hasta achicarse.
fn fusionar(viejos: &[Elem], mut nuevos: Vec<Elem>, anims: &HashMap<String, Anim>) -> Vec<Elem> {
    for (i, e) in viejos.iter().enumerate() {
        if nuevos.iter().any(|n| n.clave == e.clave) {
            continue;
        }
        let vivo = anims.get(&e.clave).map(|a| a.aparecer > 0.01).unwrap_or(false);
        if vivo {
            let mut g = e.clone();
            g.saliendo = true;
            g.anclado = None;
            let pos = i.min(nuevos.len());
            nuevos.insert(pos, g);
        }
    }
    nuevos
}

/// Vuelve a armar la lista de todos los docks (despues de anclar o quitar algo).
fn refrescar_todos() {
    let actual = ACTUAL.with(|a| a.get());
    for h in docks() {
        fijar(h);
        refrescar();
        pedir_cuadro();
    }
    ACTUAL.with(|a| a.set(actual));
}

/// Vuelve a armar la lista del dock actual con las apps abiertas y la config.
fn refrescar() {
    let hmon = con_dock(|k| k.hmon).unwrap_or(0);
    crate::con_app(|a| {
        let nuevos = armar(a, hmon);
        con_dock(|k| {
            k.elems = fusionar(&k.elems, nuevos, &k.anims);
            // Los separadores siempre aparecen al instante.
            let primera = k.primera;
            for e in &k.elems {
                let an = k.anims.entry(e.clave.clone()).or_insert_with(|| Anim { aparecer: if primera || e.tipo != Tipo::App { 1.0 } else { 0.0 }, ..Default::default() });
                let abiertas = e.ventanas.len();
                if !primera && !e.saliendo {
                    if an.abiertas == 0 && abiertas > 0 {
                        an.apertura = Some(0.0);
                        an.lanzado = None;
                    }
                    if e.minimizadas > an.minimizadas {
                        an.minimizar = Some(0.0);
                    }
                }
                an.abiertas = abiertas;
                an.minimizadas = e.minimizadas;
            }
            k.primera = false;
            let vivas: HashSet<String> = k.elems.iter().map(|e| e.clave.clone()).collect();
            k.anims.retain(|c, _| vivas.contains(c));
        });
    });
}

// ---------------------------------------------------------------------------------------------
// Iconos
// ---------------------------------------------------------------------------------------------

/// Icono en alta calidad del tamano pedido, desde el shell de Windows (programas, carpetas,
/// archivos, apps de la Store con "shell:AppsFolder\..." y la papelera).
/// Bitmap con su recuadro completo.
fn completo(bm: ID2D1Bitmap1) -> (ID2D1Bitmap1, D2D_RECT_F) {
    let t = unsafe { bm.GetSize() };
    (bm, rect(0.0, 0.0, t.width, t.height))
}

/// Icono del shell recortado a su dibujo, para que todos ocupen lo mismo en el dock.
fn icono_ajustado(dc: &ID2D1DeviceContext, nombre: &str, tam: i32) -> Option<(ID2D1Bitmap1, D2D_RECT_F)> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(nombre), None::<&IBindCtx>).ok()?;
        // Se pide siempre la imagen grande (256) y Direct2D la achica con buena calidad. Pedir el
        // tamano exacto del dock (que no es uno estandar) hacia que Windows entregara la de 32 o 48
        // agrandada, y varios iconos se veian pixelados.
        let pedido = tam.max(256);
        let hbm = f.GetImage(SIZE { cx: pedido, cy: pedido }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let r = render::bitmap_hbitmap_ajustado(dc, hbm);
        let _ = DeleteObject(hbm);
        r
    }
}

pub(crate) fn icono_shell(dc: &ID2D1DeviceContext, nombre: &str, tam: i32) -> Option<ID2D1Bitmap1> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(nombre), None::<&IBindCtx>).ok()?;
        let hbm = f.GetImage(SIZE { cx: tam, cy: tam }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let bm = render::bitmap_hbitmap(dc, hbm);
        let _ = DeleteObject(hbm);
        bm
    }
}

/// Clave con que se guarda el icono elegido para una app.
pub(crate) fn clave_icono(grupo: &str, ruta: &str) -> String {
    if grupo.is_empty() { ruta.to_lowercase() } else { grupo.to_string() }
}

/// Icono elegido por el usuario: otro icono del mismo programa o una imagen propia.
fn icono_propio(dc: &ID2D1DeviceContext, propio: &str, tam: i32) -> Option<(ID2D1Bitmap1, D2D_RECT_F)> {
    if let Some(r) = propio.strip_prefix("archivo:") {
        let bajo = r.to_lowercase();
        if bajo.ends_with(".exe") || bajo.ends_with(".dll") || bajo.ends_with(".lnk") {
            return icono_ajustado(dc, r, tam);
        }
        let datos = std::fs::read(r).ok()?;
        return render::bitmap_bytes(dc, &datos).map(completo);
    }
    if let Some(r) = propio.strip_prefix("exe:") {
        let (ruta, n) = r.rsplit_once('|')?;
        let n: i32 = n.parse().ok()?;
        unsafe {
            let mut grande = HICON::default();
            if SHDefExtractIconW(&HSTRING::from(ruta), n, 0, Some(&mut grande), None, (tam as u32 & 0xFFFF) | (16 << 16)).is_err() || grande.is_invalid() {
                return None;
            }
            let bm = render::bitmap_icono(dc, grande);
            let _ = DestroyIcon(grande);
            return bm.map(completo);
        }
    }
    None
}

/// Icono de la ventana, el grande primero (el chico es de 16 px y en el dock se ve pixelado).
fn icono_ventana_grande(h: HWND) -> Option<HICON> {
    unsafe {
        let mut res = 0usize;
        let _ = SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 50, Some(&mut res));
        if res == 0 {
            res = GetClassLongPtrW(h, GCLP_HICON);
        }
        if res != 0 {
            return Some(HICON(res as *mut _));
        }
    }
    crate::icono_ventana(h)
}

fn cargar_icono(dc: &ID2D1DeviceContext, e: &Elem, tam: i32, propio: Option<&str>) -> Option<(ID2D1Bitmap1, D2D_RECT_F)> {
    if let Some(b) = propio.and_then(|p| icono_propio(dc, p, tam)) {
        return Some(b);
    }
    match e.tipo {
        Tipo::Separador | Tipo::Inicio => None,
        Tipo::Papelera => icono_ajustado(dc, PAPELERA, tam),
        Tipo::App => {
            let primera = e.ventanas.first().copied();
            let exe = primera.and_then(crate::apps::ruta_ventana).or_else(|| e.grupo.ends_with(".exe").then(|| e.grupo.clone()));
            // Vantel y cada app de su suite (Archivos, Notas, PDF, Tareas…) con su propio icono.
            if let Some(px) = exe.as_deref().and_then(crate::asociaciones::rgba_de_exe) {
                if exe.as_deref().is_some_and(|r| r.to_lowercase().ends_with("\\vantel.exe")) {
                    return render::bitmap_bytes(dc, LOGO).map(completo);
                }
                return render::bitmap_bgra(dc, 96, 96, &crate::asociaciones::rgba_premultiplicado(px, true)).map(completo);
            }
            // Apps de la Store y empaquetadas (WhatsApp, Configuracion...): su icono va por el AUMID.
            if let Some(id) = primera.and_then(|h| crate::apps::aumid(crate::apps::pid_ventana(h))) {
                if let Some(b) = icono_ajustado(dc, &format!("shell:AppsFolder\\{id}"), tam) {
                    return Some(b);
                }
            }
            if e.ruta.starts_with("shell:") {
                if let Some(b) = icono_ajustado(dc, &e.ruta, tam) {
                    return Some(b);
                }
            }
            if let Some(b) = exe.as_deref().and_then(|r| icono_ajustado(dc, r, tam)) {
                return Some(b);
            }
            if !e.ruta.is_empty() {
                if let Some(b) = icono_ajustado(dc, &e.ruta, tam) {
                    return Some(b);
                }
            }
            primera.and_then(|h| icono_ventana_grande(HWND(h as *mut _))).and_then(|ic| render::bitmap_icono(dc, ic)).map(completo)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Animacion y dibujo
// ---------------------------------------------------------------------------------------------

/// Arranca la animacion del dock actual. Un solo bucle mueve todos los docks y espera una
/// vez por cuadro al refresco de pantalla.
fn pedir_cuadro() {
    let Some(h) = hwnd_dock() else { return };
    con_dock(|k| {
        if !k.animando {
            k.animando = true;
            k.ultimo = Instant::now();
        }
    });
    if !BUCLE.with(|b| b.replace(true)) {
        // Solo para despertar al bucle principal si estaba esperando mensajes.
        unsafe {
            let _ = PostMessageW(h, WM_CUADRO, WPARAM(0), LPARAM(0));
        }
    }
}

/// Pide un cuadro a todos los docks (por ejemplo, para animar el logo al abrir el menu Inicio).
pub fn despertar() {
    let antes = ACTUAL.with(|a| a.get());
    for h in docks() {
        fijar(h);
        pedir_cuadro();
    }
    ACTUAL.with(|a| a.set(antes));
}

/// Algun dock se esta animando (el bucle principal dibuja un cuadro por vuelta).
pub fn animando() -> bool {
    BUCLE.with(|b| b.get())
}

/// Un cuadro de todos los docks que se estan moviendo. Lo llama el bucle principal despues
/// de atender todos los mensajes pendientes.
pub fn bucle() {
    let antes = ACTUAL.with(|a| a.get());
    let mut alguno = false;
    let lista = docks();
    for h in &lista {
        fijar(*h);
        if con_dock(|k| k.animando).unwrap_or(false) {
            let t0 = Instant::now();
            alguno |= cuadro();
            DIBUJO.with(|x| x.set(x.get() + t0.elapsed()));
        }
    }
    ACTUAL.with(|a| a.set(antes));
    if alguno {
        unsafe {
            // Una sola espera al refresco de pantalla por cuadro, para todos los docks.
            let t0 = Instant::now();
            let _ = DwmFlush();
            crate::diag::cuadro(DIBUJO.with(|x| x.replace(std::time::Duration::ZERO)), t0.elapsed());
        }
    } else {
        BUCLE.with(|b| b.set(false));
    }
}

/// Avanza las animaciones `dt` segundos. Devuelve true si algo se sigue moviendo.
fn paso(k: &mut Dock, t: &BarraTareas, dt: f32, vel: f32) -> bool {
    let mut sigue = false;
    let a = 1.0 - (-dt * 24.0 * vel).exp();
    let objetivo_k = if k.mouse.is_some() { 1.0 } else { 0.0 };
    k.k += (objetivo_k - k.k) * a;
    if (objetivo_k - k.k).abs() < 0.002 {
        k.k = objetivo_k;
    } else {
        sigue = true;
    }
    if let Some((x, _)) = k.mouse {
        // Sin retraso: los iconos crecen justo donde esta el mouse.
        k.mx = x;
    }
    let dur_ap = 0.34 / vel;
    for (i, e) in k.elems.iter().enumerate() {
        let Some(an) = k.anims.get_mut(&e.clave) else { continue };
        let obj = if e.saliendo { 0.0 } else { 1.0 };
        if an.aparecer != obj {
            let paso = dt / dur_ap;
            an.aparecer = if obj > an.aparecer { (an.aparecer + paso).min(1.0) } else { (an.aparecer - paso).max(0.0) };
            sigue = true;
        }
        let obj_h = if k.sobre == Some(i) && k.mouse.is_some() { 1.0 } else { 0.0 };
        if obj_h > 0.5 && an.hover < 0.05 && t.animacion_hover == "rebote" {
            an.rebote_hover = Some(0.0);
        }
        an.hover += (obj_h - an.hover) * (1.0 - (-dt * 16.0 * vel).exp());
        if (obj_h - an.hover).abs() < 0.002 {
            an.hover = obj_h;
        } else {
            sigue = true;
        }
        // Los tiempos avanzan segun la velocidad elegida; las duraciones son fijas.
        for (campo, dur) in [(&mut an.apertura, 0.9), (&mut an.rebote_hover, 0.5), (&mut an.minimizar, 0.45)] {
            let nuevo = campo.map(|x| x + dt * vel);
            *campo = nuevo.filter(|x| *x < dur);
            if campo.is_some() {
                sigue = true;
            }
        }
        // Atencion: al empezar a pedirla rebota tres veces; despues queda la marca de color.
        let atento = e.ventanas.iter().any(|h| en_atencion(*h));
        if atento && !an.atento {
            an.atencion = Some(0.0);
        }
        an.atento = atento;
        an.atencion = an.atencion.map(|x| x + dt).filter(|x| *x < 2.4 && atento);
        if an.atencion.is_some() {
            sigue = true;
        }
        let lanzado = an.lanzado.map(|x| x + dt);
        an.lanzado = lanzado.filter(|x| *x <= 8.0 && e.ventanas.is_empty());
        if an.lanzado.is_some() {
            sigue = true;
        }
    }
    if k.faltan_iconos {
        sigue = true;
    }
    let obj_e = if t.ocultar_auto && k.esconder { 1.0 } else { 0.0 };
    if k.escondido != obj_e {
        let d = dt * 7.0 * vel;
        k.escondido = if obj_e > k.escondido { (k.escondido + d).min(1.0) } else { (k.escondido - d).max(0.0) };
        sigue = true;
    }
    let objetivo_giro = if crate::menu_inicio::abierto() { 1.0 } else { 0.0 };
    k.giro += (objetivo_giro - k.giro) * (1.0 - (-dt * 16.0 * vel).exp());
    if (objetivo_giro - k.giro).abs() < 0.002 {
        k.giro = objetivo_giro;
    } else {
        sigue = true;
    }
    let antes = k.elems.len();
    let anims = &k.anims;
    k.elems.retain(|e| !e.saliendo || anims.get(&e.clave).map(|a| a.aparecer > 0.0).unwrap_or(false));
    if k.elems.len() != antes {
        sigue = true;
    }
    sigue
}

/// Avanza y dibuja el dock actual. Devuelve true si sigue moviendose.
fn cuadro() -> bool {
    let sigue = crate::con_app(|app| {
        let t = app.cfg.barra_tareas.clone();
        let vel = velocidad(app);
        con_dock(|k| {
            let dt = k.ultimo.elapsed().as_secs_f32().clamp(0.001, 0.05);
            k.ultimo = Instant::now();
            let antes = k.escondido;
            let sigue = paso(k, &t, dt, vel);
            dibujar(app, k);
            (sigue, antes != k.escondido)
        })
        .unwrap_or((false, false))
    })
    .unwrap_or((false, false));
    let (sigue, mover) = sigue;
    if mover {
        ubicar();
    }
    // Primero se marca si sigue: asi, al terminar, la region de clic vuelve a ser solo el dock.
    con_dock(|k| k.animando = sigue);
    actualizar_region();
    sigue
}

/// Solo la parte visible del dock recibe clics; mientras el mouse esta encima, tambien el
/// espacio de arriba donde crecen los iconos.
fn actualizar_region() {
    // Borde de abajo del monitor: lo que baja de ahi (dock escondiendose) no se ve ni recibe clics,
    // asi no asoma en un monitor que este debajo.
    let (mon, _) = monitor();
    let Some((hwnd, r)) = crate::con_app(|a| {
        let m_t = a.cfg.barra_tareas.clone();
        con_dock(|k| {
            let _ = medidas(&m_t, k.dpi);
            let f = k.fondo;
            let alta = k.mouse.is_some() || k.k > 0.01 || k.animando;
            let mut rc = RECT::default();
            let mut wr = RECT::default();
            unsafe {
                let _ = GetClientRect(k.hwnd, &mut rc);
                let _ = GetWindowRect(k.hwnd, &mut wr);
            }
            // Oculto del todo: solo la franja del borde recibe el mouse.
            if m_t.ocultar_auto && k.escondido >= 1.0 {
                let r = (0, 0, rc.right, FRANJA);
                return if r == k.region { None } else { k.region = r; Some((k.hwnd, r)) };
            }
            // Con el mouse encima, toda la ventana: asi la region no cambia en cada cuadro
            // (cambiarla mientras el mouse se mueve hacia que Windows lo diera por salido y el dock saltaba).
            let r = if alta {
                (0, 0, rc.right, rc.bottom)
            } else {
                (f.left as i32 - 1, f.top as i32 - 1, f.right as i32 + 1, f.bottom as i32 + 1)
            };
            let r = (r.0, r.1, r.2, r.3.min(mon.bottom - wr.top).max(r.1));
            if r == k.region {
                None
            } else {
                k.region = r;
                Some((k.hwnd, r))
            }
        })
        .flatten()
    })
    .flatten() else {
        return;
    };
    unsafe {
        let rgn = CreateRectRgn(r.0, r.1, r.2, r.3);
        SetWindowRgn(hwnd, rgn, false);
    }
}

fn dibujar(app: &mut crate::App, k: &mut Dock) {
    let hwnd = k.hwnd;
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
    if k.surface.is_none() {
        match Surface::new(&app.gpu, hwnd, w, h) {
            Ok(s) => k.surface = Some(s),
            Err(e) => {
                crate::config::log(&format!("No se pudo crear la superficie del dock: {e}"));
                return;
            }
        }
    }
    let dc = {
        let Some(surf) = k.surface.as_mut() else { return };
        if surf.resize(w, h).is_err() {
            return;
        }
        surf.dc.clone()
    };
    let d = k.dpi;
    let t = &app.cfg.barra_tareas;
    let m = medidas(t, d);
    let aum = t.aumento.clamp(1.0, 2.2);
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let b = &app.cfg.barra;
    let (r, g, bl, op) = if tm.id.starts_with("vantel") {
        let (r, g, bl) = crate::config::color(&b.color);
        (r, g, bl, b.opacidad.clamp(0.35, 1.0))
    } else {
        (tm.barra.r, tm.barra.g, tm.barra.b, tm.barra.a.clamp(0.35, 1.0))
    };
    let tinta = if tm.id.starts_with("vantel") {
        let (r, g, bl) = crate::config::color(&b.color_texto);
        rgba(r, g, bl, 1.0)
    } else {
        tm.texto
    };

    // Iconos que faltan (se piden una vez, en el tamano mas grande que pueden tener).
    // Se cargan de a dos por cuadro, asi el dock (y el del otro monitor) aparece enseguida.
    let tam = (m.s * aum).ceil().max(32.0) as i32;
    let firma = format!("{:?}", t.iconos_apps);
    if k.tam_cargado != tam || k.firma_iconos != firma {
        k.iconos.clear();
        k.tam_cargado = tam;
        k.firma_iconos = firma;
    }
    let mut cargados = 0;
    let mut faltan = false;
    for e in &k.elems {
        if e.tipo != Tipo::Separador && e.tipo != Tipo::Inicio && !k.iconos.contains_key(&e.clave) {
            if cargados >= 2 {
                faltan = true;
                break;
            }
            let propio = t.iconos_apps.get(&clave_icono(&e.grupo, &e.ruta)).map(|s| s.as_str());
            let bm = cargar_icono(&dc, e, tam, propio);
            k.iconos.insert(e.clave.clone(), bm);
            cargados += 1;
        }
    }
    k.faltan_iconos = faltan;

    // Ancho de cada lugar segun su animacion de aparicion y el agrandado.
    let wf = w as f32;
    let slots: Vec<f32> = k
        .elems
        .iter()
        .map(|e| {
            let a = suave(k.anims.get(&e.clave).map(|a| a.aparecer).unwrap_or(1.0));
            (if e.tipo == Tipo::Separador { m.sep } else { m.s }) * a
        })
        .collect();
    let n = k.elems.len();
    let gaps = |i: usize| if i + 1 < n { m.pad } else { 0.0 };
    let base: f32 = slots.iter().enumerate().map(|(i, s)| s + gaps(i)).sum::<f32>() + 2.0 * m.borde;
    let agrandar = t.animacion_hover == "agrandar";
    let rango = m.s * 2.6;
    let mut x = wf / 2.0 - base / 2.0 + m.borde;
    let mut escalas = Vec::with_capacity(n);
    for (i, e) in k.elems.iter().enumerate() {
        let c = x + slots[i] / 2.0;
        let mut esc = 1.0;
        if agrandar && e.tipo != Tipo::Separador {
            let dist = (c - k.mx).abs();
            let f = if dist < rango { (dist / rango * std::f32::consts::FRAC_PI_2).cos() } else { 0.0 };
            esc = 1.0 + (aum - 1.0) * k.k * f;
        }
        escalas.push(esc);
        x += slots[i] + gaps(i);
    }
    let anchos: Vec<f32> = slots.iter().zip(&escalas).map(|(s, e)| s * e).collect();
    let total = anchos.iter().enumerate().map(|(i, a)| a + gaps(i)).sum::<f32>() + 2.0 * m.borde;
    // Sin anclar, el dock creceria parejo desde el centro de la pantalla y el icono bajo el mouse
    // se correria al mover el puntero (se sentia resbaloso). Se busca en que punto de la fila
    // esta el mouse y se ubica la fila agrandada para que ese mismo punto quede bajo el puntero.
    let centrado = wf / 2.0 - total / 2.0;
    let mut izq = centrado;
    if agrandar && k.k > 0.0 && n > 0 {
        let inicio_base = wf / 2.0 - base / 2.0 + m.borde;
        let (mut xb, mut xm) = (inicio_base, 0.0f32);
        let mut punto_m = None;
        for i in 0..n {
            let (wb, wm) = (slots[i] + gaps(i), anchos[i] + gaps(i));
            if k.mx < xb + wb || i + 1 == n {
                let f = ((k.mx - xb) / wb.max(0.001)).clamp(0.0, 1.0);
                punto_m = Some(xm + f * wm);
                break;
            }
            xb += wb;
            xm += wm;
        }
        if let Some(pm) = punto_m {
            let mx = k.mx.clamp(inicio_base, inicio_base + base - 2.0 * m.borde);
            let anclado = mx - pm - m.borde;
            izq = centrado + (anclado - centrado) * k.k;
        }
    }
    let abajo = h as f32 - m.margen;
    let fondo = rect(izq, abajo - m.alto, izq + total, abajo);
    k.fondo = fondo;

    // Formato de texto para el nombre (se guarda mientras no cambie la letra).
    let tam_txt = 12.5 * d;
    if k.fmt.as_ref().map(|(f, s, _)| f != &b.fuente || *s != tam_txt).unwrap_or(true) {
        k.fmt = render::text_format(&app.gpu.dwrite, &b.fuente, tam_txt, false).ok().map(|f| (b.fuente.clone(), tam_txt, f));
    }

    let fg = unsafe { GetForegroundWindow() }.0 as isize;
    let conteo = crate::notificaciones::llegadas_por_app();
    let arrastre = ARRASTRE.with(|a| a.get());
    let tam_ins = 11.0 * d;
    if k.fmt_insignia.as_ref().map(|(s, _)| *s != tam_ins).unwrap_or(true) {
        k.fmt_insignia = render::text_format(&app.gpu.dwrite, "Segoe UI Variable Text", tam_ins, true).ok().map(|f| (tam_ins, f));
    }
    let radio = (16.0 * tm.radio).clamp(4.0, 24.0) * d;
    let rr = |q: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F| {
        if let Ok(br) = render::pincel(&dc, &c) {
            unsafe {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: rad, radiusY: rad }, &br);
            }
        }
    };
    let mut zonas = Vec::with_capacity(n);
    let mut globo: Option<(String, D2D_RECT_F)> = None;
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        if tm.sombra_dura {
            let o = (4.0 * d).round();
            rr(rect(fondo.left + o, fondo.top + o, fondo.right + o, fondo.bottom + o), radio, D2D1_COLOR_F { a: 1.0, ..tm.texto });
        }
        rr(fondo, radio, rgba(r * op, g * op, bl * op, op));
        let borde_c = match tm.barra_borde {
            crate::tema::Borde::Color(c) => c,
            _ => rgba(1.0, 1.0, 1.0, 0.10),
        };
        if let Ok(br) = render::pincel(&dc, &borde_c) {
            let gr = (tm.grosor * d).round().max(1.0);
            let q = rect(fondo.left + gr / 2.0, fondo.top + gr / 2.0, fondo.right - gr / 2.0, fondo.bottom - gr / 2.0);
            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: radio, radiusY: radio }, &br, gr, None);
        }
        let mut x = fondo.left + m.borde;
        let pie = fondo.bottom - 9.0 * d;
        for (i, e) in k.elems.iter().enumerate() {
            let wi = anchos[i];
            let an = k.anims.get(&e.clave).cloned().unwrap_or_default();
            let ap = suave(an.aparecer);
            zonas.push((x - m.pad / 2.0, x + wi + m.pad / 2.0, i));
            if e.tipo == Tipo::Separador {
                let cx = x + wi / 2.0;
                let alto_s = m.alto * 0.55 * ap;
                rr(rect(cx - 0.75 * d, fondo.top + (m.alto - alto_s) / 2.0, cx + 0.75 * d, fondo.top + (m.alto + alto_s) / 2.0), 0.75 * d, D2D1_COLOR_F { a: 0.28, ..tinta });
                x += wi + gaps(i);
                continue;
            }
            // Efectos: levantar, rebote, brillo, apertura y minimizar.
            let mut lado = wi;
            let mut sube = 0.0f32;
            let mut alfa = ap;
            match t.animacion_hover.as_str() {
                "levantar" => {
                    sube += 10.0 * d * suave(an.hover);
                    lado *= 1.0 + 0.06 * an.hover;
                }
                "brillo" => lado *= 1.0 + 0.05 * an.hover,
                "rebote" => sube += an.rebote_hover.map(|x| salto(x, 0.5, 12.0 * d)).unwrap_or(0.0),
                _ => {}
            }
            if let Some(p) = an.apertura {
                let dur = 0.9;
                let q = (p / (dur * 0.6)).min(1.0);
                match t.animacion_apertura.as_str() {
                    "rebote" => sube += salto(p, dur, 16.0 * d),
                    "crecer" => lado *= 0.3 + 0.7 * suave(q),
                    "deslizar" => sube -= (1.0 - suave(q)) * m.alto,
                    "aparecer" => alfa *= suave(q),
                    _ => {}
                }
            }
            if let Some(p) = an.lanzado {
                sube += salto(p % 0.6, 0.6, 14.0 * d);
            }
            if let Some(p) = an.atencion {
                sube += salto(p % 0.8, 0.8, 12.0 * d);
            }
            // El icono que se arrastra queda como un hueco tenue en su lugar.
            if arrastre.map(|a| a.activo && a.indice == i).unwrap_or(false) {
                alfa *= 0.25;
            }
            if let Some(p) = an.minimizar {
                let curva = (p / 0.45 * std::f32::consts::PI).sin().max(0.0);
                match t.animacion_minimizar.as_str() {
                    "hundir" => sube -= curva * 7.0 * d,
                    "achicar" => lado *= 1.0 - 0.25 * curva,
                    _ => {}
                }
            }
            let cx = x + wi / 2.0;
            let lado = lado * if e.tipo == Tipo::App || e.tipo == Tipo::Papelera { 1.0 } else { ap };
            let ir = rect(cx - lado / 2.0, pie - lado - sube, cx + lado / 2.0, pie - sube);
            if t.animacion_hover == "brillo" && an.hover > 0.01 {
                let e2 = 6.0 * d;
                rr(rect(ir.left - e2, ir.top - e2, ir.right + e2, ir.bottom + e2), lado * 0.3, D2D1_COLOR_F { a: 0.30 * an.hover, ..tm.acento });
            }
            // Estilo de los iconos: original, sobre una placa o en un circulo.
            let interior = match t.estilo_iconos.as_str() {
                "placa" | "placa_color" => {
                    let c = if t.estilo_iconos == "placa" { rgba(1.0, 1.0, 1.0, 0.14 * alfa) } else { D2D1_COLOR_F { a: 0.40 * alfa, ..tm.acento } };
                    rr(ir, lado * 0.24, c);
                    0.16
                }
                "circulo" => {
                    if let Ok(br) = render::pincel(&dc, &rgba(1.0, 1.0, 1.0, 0.14 * alfa)) {
                        dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: (ir.top + ir.bottom) / 2.0 }, radiusX: lado / 2.0, radiusY: lado / 2.0 }, &br);
                    }
                    0.2
                }
                _ => 0.0,
            };
            let ins = lado * interior;
            let ii = rect(ir.left + ins, ir.top + ins, ir.right - ins, ir.bottom - ins);
            if e.tipo == Tipo::Inicio {
                // Boton Inicio: el logo elegido, del mismo tamano que los demas iconos. Se dibuja a
                // tamano base y se escala (crear el formato en cada cuadro era lento).
                let base = m.s;
                if k.fmt_logo.as_ref().map(|(t, _)| *t != base).unwrap_or(true) {
                    k.fmt_logo = render::icon_format(&app.gpu, "vantel", base * 1.12).ok().map(|f| (base, f));
                }
                if let Some((_, f)) = &k.fmt_logo {
                    let s = crate::iconos::glifo("vantel", &e.grupo).to_string();
                    let (cx, cy) = ((ii.left + ii.right) / 2.0, (ii.top + ii.bottom) / 2.0);
                    // Con el menu abierto el logo gira un cuarto de vuelta y crece, igual que arriba.
                    let esc = (ii.bottom - ii.top) / base * (1.0 + 0.12 * k.giro);
                    let (sn, cs) = (-k.giro * std::f32::consts::FRAC_PI_2).sin_cos();
                    dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: esc * cs, M12: esc * sn, M21: -esc * sn, M22: esc * cs, M31: cx - esc * (cs * cx - sn * cy), M32: cy - esc * (sn * cx + cs * cy) });
                    render::draw_icono(&dc, &app.gpu.dwrite, f, &s, rect(cx - base / 2.0, cy - base / 2.0, cx + base / 2.0, cy + base / 2.0), D2D1_COLOR_F { a: alfa, ..tinta });
                    dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
                }
            } else {
            let simbolo = t.iconos_apps.get(&clave_icono(&e.grupo, &e.ruta)).and_then(|p| p.strip_prefix("glifo:")).and_then(|p| p.split_once(':'));
            if let Some((estilo, clave_g)) = simbolo {
                // Simbolo de Vantel en el color del tema, sobre una placa suave.
                if t.estilo_iconos == "original" {
                    rr(ii, lado * 0.24, D2D1_COLOR_F { a: 0.22 * alfa, ..tm.acento });
                }
                if let Ok(f) = render::icon_format(&app.gpu, estilo, (ii.bottom - ii.top) * 0.62) {
                    let s = crate::iconos::glifo(estilo, clave_g).to_string();
                    render::draw_icono(&dc, &app.gpu.dwrite, &f, &s, ii, D2D1_COLOR_F { a: alfa, ..tinta });
                }
            } else {
            match k.iconos.get(&e.clave) {
                Some(Some((bm, src))) => {
                    // Solo la parte con dibujo, encajada sin deformar: todos los iconos quedan del mismo tamano.
                    let (sw, sh) = ((src.right - src.left).max(1.0), (src.bottom - src.top).max(1.0));
                    let (dw, dh) = (ii.right - ii.left, ii.bottom - ii.top);
                    let esc = (dw / sw).min(dh / sh);
                    let (fw, fh) = (sw * esc, sh * esc);
                    let dest = rect(ii.left + (dw - fw) / 2.0, ii.top + (dh - fh) / 2.0, ii.left + (dw + fw) / 2.0, ii.top + (dh + fh) / 2.0);
                    dc.DrawBitmap(bm, Some(&dest), alfa, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(src), None);
                }
                _ => {
                    // Sin icono: placa con la inicial del nombre.
                    rr(ii, lado * 0.22, D2D1_COLOR_F { a: 0.45 * alfa, ..tm.acento });
                    if let Some((_, _, f)) = &k.fmt {
                        let ini: String = e.nombre.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        render::draw_text(&dc, f, &ini, rect(ii.left, ii.top + (ii.bottom - ii.top) * 0.3, ii.right, ii.bottom), tinta, DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }
            }
            }
            // Punto bajo las apps abiertas; pastilla del color del tema en la app activa; marca de
            // aviso (mas ancha y del color de alerta) en la que pide atencion.
            if !e.ventanas.is_empty() {
                let activa = e.ventanas.contains(&fg);
                let (pw, pc) = if an.atento {
                    (16.0 * d, crate::tema::estado(crate::tema::Estado::Alerta))
                } else if activa {
                    (12.0 * d, tm.acento)
                } else {
                    (4.0 * d, D2D1_COLOR_F { a: 0.7 * ap, ..tinta })
                };
                rr(rect(cx - pw / 2.0, fondo.bottom - 6.0 * d, cx + pw / 2.0, fondo.bottom - 3.0 * d), 1.5 * d, pc);
            }
            // Insignia con el numero de notificaciones de la app.
            let cuantas = insignia(e, &conteo);
            if cuantas > 0 && !e.saliendo {
                let r_i = 8.5 * d;
                let txt = if cuantas > 9 { "9+".to_string() } else { cuantas.to_string() };
                let ancho_i = if cuantas > 9 { r_i * 2.6 } else { r_i * 2.0 };
                let (bx, by) = (ir.right - ancho_i * 0.35, ir.top + r_i * 0.35);
                let q = rect(bx - ancho_i / 2.0, by - r_i, bx + ancho_i / 2.0, by + r_i);
                rr(rect(q.left - 1.5 * d, q.top - 1.5 * d, q.right + 1.5 * d, q.bottom + 1.5 * d), r_i + 1.5 * d, rgba(r * op, g * op, bl * op, 1.0));
                rr(q, r_i, D2D1_COLOR_F { a: alfa, ..crate::tema::estado(crate::tema::Estado::Peligro) });
                if let Some((_, f)) = &k.fmt_insignia {
                    render::draw_text(&dc, f, &txt, rect(q.left, q.top + 1.5 * d, q.right, q.bottom), rgba(1.0, 1.0, 1.0, alfa), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            if k.sobre == Some(i) && (an.hover > 0.5 || k.k > 0.5) && !e.saliendo {
                globo = Some((e.nombre.clone(), ir));
            }
            x += wi + gaps(i);
        }
        if let Some(a) = arrastre.filter(|a| a.activo) {
            if let Some(e) = k.elems.get(a.indice) {
                let fuera = a.y < fondo.top - 60.0 * d;
                // Marca de destino (si se suelta dentro del dock).
                if !fuera {
                    let xm = zonas.iter().find(|(x0, x1, _)| a.x < (x0 + x1) / 2.0).map(|z| z.0).unwrap_or_else(|| zonas.last().map(|z| z.1).unwrap_or(fondo.right));
                    rr(rect(xm - 1.5 * d, fondo.top + 8.0 * d, xm + 1.5 * d, fondo.bottom - 8.0 * d), 1.5 * d, tm.acento);
                }
                let lado = m.s * 1.05;
                let q = rect(a.x - lado / 2.0, pie - lado - 14.0 * d - (a.y0 - a.y).max(0.0).min(60.0 * d), a.x + lado / 2.0, pie - 14.0 * d - (a.y0 - a.y).max(0.0).min(60.0 * d));
                let alfa_a = if fuera { 0.45 } else { 1.0 };
                match k.iconos.get(&e.clave) {
                    Some(Some((bm, src))) => dc.DrawBitmap(bm, Some(&q), alfa_a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(src), None),
                    _ => rr(q, lado * 0.22, D2D1_COLOR_F { a: 0.6 * alfa_a, ..tm.acento }),
                }
                if fuera && e.anclado.is_some() {
                    globo = Some((crate::i18n::tr("Soltar para quitar del dock").into(), q));
                }
            }
        }
        // Nombre sobre el icono bajo el mouse.
        if let (Some((nombre, ir)), Some((_, _, f))) = (globo, &k.fmt) {
            let tw = render::medir(&app.gpu.dwrite, f, &nombre) + 24.0 * d;
            let th = 26.0 * d;
            let cx = (ir.left + ir.right) / 2.0;
            let left = (cx - tw / 2.0).clamp(0.0, (wf - tw).max(0.0));
            let q = rect(left, ir.top - 10.0 * d - th, left + tw, ir.top - 10.0 * d);
            rr(q, th / 2.0, rgba(r * 0.95, g * 0.95, bl * 0.95, 0.96));
            render::draw_text(&dc, f, &nombre, rect(q.left, q.top + 4.0 * d, q.right, q.bottom), tinta, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        let _ = dc.EndDraw(None, None);
    }
    k.zonas = zonas;
    if let Some(s) = k.surface.as_ref() {
        let _ = s.present();
    }
}

// ---------------------------------------------------------------------------------------------
// Mouse, clics y menu
// ---------------------------------------------------------------------------------------------

/// El mouse esta sobre el dock o sobre un icono agrandado (no en el espacio vacio de arriba).
fn dentro_dock(k: &Dock, x: f32, y: f32, aum: f32) -> bool {
    let f = k.fondo;
    let alto = f.bottom - f.top;
    if k.mouse.is_some() {
        // Ya esta encima: zona generosa y fija, para no entrar y salir mientras los iconos crecen.
        let lado = alto;
        x >= f.left - lado && x <= f.right + lado && y >= f.top - alto * (aum - 1.0) - 24.0 * k.dpi
    } else {
        x >= f.left && x <= f.right && y >= f.top - 2.0 * k.dpi
    }
}

fn indice_en(k: &Dock, x: f32) -> Option<usize> {
    k.zonas.iter().find(|(a, b, _)| x >= *a && x < *b).map(|z| z.2)
}

fn clic(x: f32) {
    let Some(e) = con_dock(|k| indice_en(k, x).and_then(|i| k.elems.get(i).cloned())).flatten() else { return };
    if e.saliendo {
        return;
    }
    cerrar_vista();
    match e.tipo {
        Tipo::Separador => {}
        Tipo::Inicio => {
            // El menu Inicio de Vantel se abre al centro del monitor, encima del dock
            // (la ventana del dock ocupa todo el ancho del monitor).
            let ancla = con_dock(|k| {
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(k.hwnd, &mut r);
                }
                crate::menu_inicio::Ancla::Abajo((r.left + r.right) / 2, r.top + k.fondo.top as i32 - (6.0 * k.dpi) as i32)
            });
            crate::menu_inicio::alternar(ancla);
        }
        Tipo::Papelera => crate::abrir("shell:RecycleBinFolder", ""),
        Tipo::App => match e.ventanas.as_slice() {
            [] => {
                if !e.ruta.is_empty() {
                    crate::abrir(&e.ruta, "");
                    con_dock(|k| {
                        if let Some(a) = k.anims.get_mut(&e.clave) {
                            a.lanzado = Some(0.0);
                        }
                    });
                }
            }
            [h] => crate::apps::alternar(*h),
            v => {
                let fg = unsafe { GetForegroundWindow() }.0 as isize;
                let siguiente = v.iter().position(|h| *h == fg).map(|p| v[(p + 1) % v.len()]).unwrap_or(v[0]);
                crate::apps::activar(siguiente);
            }
        },
    }
    pedir_cuadro();
}

/// Posicion en la lista de anclados donde cae algo soltado en la x dada (antes del elemento anclado
/// mas cercano a la derecha); None si cae despues de todos los anclados.
fn pos_en(k: &Dock, x: f32) -> Option<usize> {
    k.zonas.iter().filter(|(x0, x1, _)| x < (x0 + x1) / 2.0).find_map(|z| k.elems.get(z.2).and_then(|e| e.anclado))
}

/// Termina un arrastre: reordena, ancla una app abierta, o la quita si se solto lejos del dock.
fn soltar(a: Arrastre) {
    let Some((e, destino, fuera)) = con_dock(|k| {
        let fuera = a.y < k.fondo.top - 60.0 * k.dpi;
        k.elems.get(a.indice).cloned().map(|e| (e, pos_en(k, a.x), fuera))
    })
    .flatten() else {
        return;
    };
    if e.saliendo {
        return;
    }
    let cambio = crate::con_app(|app| {
        let l = &mut app.cfg.barra_tareas.anclados;
        let fin = pos_nueva(l);
        match (e.anclado, fuera) {
            // Arrastrado lejos del dock: se quita (las apps abiertas siguen ahi hasta cerrarse).
            (Some(i), true) if i < l.len() && e.tipo != Tipo::Inicio => {
                l.remove(i);
            }
            (Some(i), false) if i < l.len() => {
                let d = destino.unwrap_or(fin).min(l.len());
                if d == i || d == i + 1 {
                    return false;
                }
                let item = l.remove(i);
                let d = if d > i { d - 1 } else { d };
                l.insert(d.min(l.len()), item);
            }
            // Una app abierta sin anclar que se arrastra dentro del dock queda anclada ahi.
            (None, false) if e.tipo == Tipo::App => {
                let ruta = e.ventanas.first().and_then(|h| crate::apps::destino(*h)).unwrap_or_default();
                let d = destino.unwrap_or(fin).min(l.len());
                l.insert(d, Anclado { tipo: "app".into(), nombre: e.nombre.clone(), ruta, clave: e.grupo.clone(), ..Default::default() });
            }
            _ => return false,
        }
        crate::guardar_cfg(app);
        true
    })
    .unwrap_or(false);
    if cambio {
        refrescar_todos();
    }
}

/// Archivos, carpetas o programas soltados sobre el dock: se anclan donde cayeron.
fn soltar_archivos(rutas: Vec<String>, x: f32) {
    let destino = con_dock(|k| pos_en(k, x)).flatten();
    let cambio = crate::con_app(|app| {
        let l = &mut app.cfg.barra_tareas.anclados;
        let mut d = destino.unwrap_or_else(|| pos_nueva(l)).min(l.len());
        let mut algo = false;
        for ruta in rutas {
            if l.iter().any(|a| a.ruta.eq_ignore_ascii_case(&ruta)) {
                continue;
            }
            let p = std::path::Path::new(&ruta);
            let nombre = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| ruta.clone());
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            // La clave une el anclado con las ventanas de su programa (ruta del .exe en minusculas).
            let clave = match ext.as_str() {
                "exe" => ruta.to_lowercase(),
                "lnk" => destino_lnk(&ruta).map(|r| r.to_lowercase()).filter(|r| r.ends_with(".exe")).unwrap_or_default(),
                _ => String::new(),
            };
            l.insert(d, Anclado { tipo: "app".into(), nombre, ruta, clave, ..Default::default() });
            d += 1;
            algo = true;
        }
        if algo {
            crate::guardar_cfg(app);
        }
        algo
    })
    .unwrap_or(false);
    if cambio {
        refrescar_todos();
    }
}

/// Donde abrir el menu Inicio si se abre con la tecla Windows: encima del dock del monitor
/// principal (al centro), si el dock esta activo.
pub(crate) fn ancla_inicio() -> Option<crate::menu_inicio::Ancla> {
    let primario = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }.0 as isize;
    DOCK.with(|d| {
        let v = d.try_borrow().ok()?;
        let k = v.iter().find(|k| k.hmon == primario).or_else(|| v.first())?;
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(k.hwnd, &mut r);
        }
        // Con el dock oculto la ventana esta corrida hacia abajo; el menu va donde quedara el dock
        // ya visible (aparece al abrir el menu), no encima.
        let alto = r.bottom - r.top;
        let top = r.top - ((alto - FRANJA) as f32 * k.escondido).round() as i32;
        Some(crate::menu_inicio::Ancla::Abajo((r.left + r.right) / 2, top + k.fondo.top as i32 - (6.0 * k.dpi) as i32))
    })
}

/// Posicion en la lista de anclados donde va algo nuevo: antes de la papelera si esta al final.
fn pos_nueva(l: &[Anclado]) -> usize {
    if l.last().is_some_and(|a| a.tipo == "papelera") {
        l.len() - 1
    } else {
        l.len()
    }
}

fn menu(hwnd: HWND, x: f32) {
    let Some(e) = con_dock(|k| indice_en(k, x).and_then(|i| k.elems.get(i).cloned())).flatten() else { return };
    cerrar_vista();
    // Archivos recientes de la app (los mismos de su lista de salto en Windows).
    let recientes_app: Vec<(String, String)> = if e.tipo == Tipo::App { aumid_de(&e).map(|a| recientes(&a)).unwrap_or_default() } else { Vec::new() };
    let cmd = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str| {
            let _ = AppendMenuW(m, MF_STRING, id, &HSTRING::from(t));
        };
        match e.tipo {
            Tipo::App => {
                // Lo primero: abrir otra ventana de la app.
                if !e.ruta.is_empty() || !e.ventanas.is_empty() {
                    item(M_NUEVA, if e.ventanas.is_empty() { "Abrir" } else { crate::i18n::tr("Abrir otra ventana") });
                    let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                }
                if e.anclado.is_some() {
                    item(M_DESANCLAR, crate::i18n::tr("Quitar del dock"));
                } else {
                    item(M_ANCLAR, crate::i18n::tr("Anclar al dock"));
                }
                if !e.ruta.is_empty() || !e.ventanas.is_empty() {
                    item(M_INICIO, crate::i18n::tr("Anclar al menú Inicio"));
                }
                item(M_ICONO, crate::i18n::tr("Cambiar ícono…"));
                if !recientes_app.is_empty() {
                    if let Ok(sub) = CreatePopupMenu() {
                        for (i, (nombre, _)) in recientes_app.iter().enumerate() {
                            let _ = AppendMenuW(sub, MF_STRING, M_RECIENTE + i, &HSTRING::from(nombre.as_str()));
                        }
                        let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, w!("Recientes"));
                    }
                }
                if !e.ventanas.is_empty() {
                    item(M_CERRAR, if e.ventanas.len() > 1 { crate::i18n::tr("Cerrar todas las ventanas") } else { crate::i18n::tr("Cerrar ventana") });
                }
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                item(M_SEPARADOR, crate::i18n::tr("Agregar un separador aquí"));
            }
            Tipo::Separador => {
                if e.anclado.is_some() {
                    item(M_QUITAR_SEP, crate::i18n::tr("Quitar este separador"));
                }
            }
            Tipo::Inicio => {
                item(M_DESANCLAR, crate::i18n::tr("Quitar del dock"));
            }
            Tipo::Papelera => {
                item(M_ABRIR_PAPELERA, crate::i18n::tr("Abrir la papelera"));
                item(M_VACIAR, crate::i18n::tr("Vaciar la papelera"));
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
                item(M_DESANCLAR, crate::i18n::tr("Quitar del dock"));
            }
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let marca = if crate::mantener_activo() { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(m, MF_STRING | marca, M_ACTIVO, crate::i18n::w("Mantener el equipo activo"));
        item(M_CONFIGURAR, crate::i18n::tr("Configurar el dock…"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        MENU.with(|x| x.set(true));
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        MENU.with(|x| x.set(false));
        con_dock(|k| k.visto = Instant::now());
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        c.0 as usize
    };
    let mut guardar = false;
    match cmd {
        M_ANCLAR => {
            let destino = e.ventanas.first().and_then(|h| crate::apps::destino(*h)).unwrap_or_default();
            crate::con_app(|a| {
                let l = &mut a.cfg.barra_tareas.anclados;
                let p = pos_nueva(l);
                l.insert(p, Anclado { tipo: "app".into(), nombre: e.nombre.clone(), ruta: destino.clone(), clave: e.grupo.clone(), ..Default::default() });
            });
            guardar = true;
        }
        M_DESANCLAR | M_QUITAR_SEP => {
            if let Some(i) = e.anclado {
                crate::con_app(|a| {
                    if i < a.cfg.barra_tareas.anclados.len() {
                        a.cfg.barra_tareas.anclados.remove(i);
                    }
                });
                guardar = true;
            }
        }
        M_SEPARADOR => {
            crate::con_app(|a| {
                let l = &mut a.cfg.barra_tareas.anclados;
                let p = e.anclado.map(|i| i + 1).unwrap_or_else(|| pos_nueva(l));
                l.insert(p.min(l.len()), Anclado::separador());
            });
            guardar = true;
        }
        M_NUEVA => {
            let ruta = if e.ruta.is_empty() { e.ventanas.first().and_then(|h| crate::apps::destino(*h)).unwrap_or_default() } else { e.ruta.clone() };
            if !ruta.is_empty() {
                crate::abrir(&ruta, "");
            }
        }
        M_CERRAR => {
            for h in &e.ventanas {
                crate::apps::cerrar(*h);
            }
        }
        M_ABRIR_PAPELERA => crate::abrir("shell:RecycleBinFolder", ""),
        M_VACIAR => unsafe {
            // Windows pide confirmacion antes de vaciar.
            let _ = SHEmptyRecycleBinW(hwnd, PCWSTR::null(), 0);
            con_dock(|k| {
                k.iconos.remove("papelera");
            });
        },
        M_ACTIVO => crate::alternar_activo(),
        M_ICONO => {
            // Abre Configurar en la pagina del dock, con la app elegida a la vista.
            if let Ok(exe) = std::env::current_exe() {
                crate::abrir(&exe.to_string_lossy(), &format!("--configurar --dock \"{}\"", clave_icono(&e.grupo, &e.ruta)));
            }
        }
        M_INICIO => {
            let ruta = if e.ruta.is_empty() { e.ventanas.first().and_then(|h| crate::apps::destino(*h)).unwrap_or_default() } else { e.ruta.clone() };
            if !ruta.is_empty() {
                crate::con_app(|a| {
                    if !a.cfg.inicio.ancladas.iter().any(|x| x.ruta.eq_ignore_ascii_case(&ruta)) {
                        a.cfg.inicio.ancladas.push(crate::config::Entrada { nombre: e.nombre.clone(), ruta: ruta.clone(), icono: String::new() });
                        a.cfg.inicio.ancladas_iniciadas = true;
                        crate::guardar_cfg(a);
                    }
                });
            }
        }
        M_CONFIGURAR => {
            if let Ok(exe) = std::env::current_exe() {
                crate::abrir(&exe.to_string_lossy(), "--configurar");
            }
        }
        c if c >= M_RECIENTE && c < M_RECIENTE + recientes_app.len() => {
            crate::abrir(&recientes_app[c - M_RECIENTE].1, "");
        }
        _ => {}
    }
    if guardar {
        crate::con_app(crate::guardar_cfg);
        refrescar_todos();
    }
    pedir_cuadro();
}

/// Revision periodica: apps abiertas, papelera, pantalla completa y barra de Windows.
fn tick() {
    // Con el mouse encima no se revisan las ventanas: recorrerlas toma tiempo y el dock se trababa.
    if con_dock(|k| k.mouse.is_some() || k.k > 0.01).unwrap_or(false) {
        return;
    }
    let (cambio, ocultar) = crate::con_app(|a| (a.apps.actualizar(), a.cfg.barra_tareas.ocultar_windows)).unwrap_or((false, false));
    // Ventanas que ya no piden atencion: la activa y las que se cerraron.
    let fg = unsafe { GetForegroundWindow() }.0 as isize;
    ATENCION.with(|a| a.borrow_mut().retain(|h| *h != fg && unsafe { IsWindow(HWND(*h as *mut _)) }.as_bool()));
    marcar_vista(fg);
    let ticks = con_dock(|k| {
        k.ticks = k.ticks.wrapping_add(1);
        // El icono de la papelera cambia si esta vacia o llena.
        if k.ticks % 15 == 0 {
            k.iconos.remove("papelera");
        }
        k.ticks
    })
    .unwrap_or(0);
    refrescar();
    let _ = cambio;
    // Por si el monitor cambio de escala o de lugar (cada 4 segundos; preguntarle a Windows es lento).
    if ticks % 10 == 0 {
        ubicar();
    }
    pantalla_completa();
    if ocultar && ticks % 5 == 0 {
        // Explorer a veces vuelve a mostrar su barra: se oculta de nuevo.
        barra_windows(true);
    }
    pedir_cuadro();
}

/// Dock que se oculta solo: aparece al tocar el borde de abajo y se esconde poco despues de que
/// el mouse se va. No se esconde con el menu, la vista previa, el menu Inicio o un arrastre abiertos.
fn revisar_oculto() {
    let Some((hwnd, fondo, esconder, auto)) = crate::con_app(|a| con_dock(|k| (k.hwnd, k.fondo, k.esconder, a.cfg.barra_tareas.ocultar_auto))).flatten() else { return };
    if !auto {
        return;
    }
    let (mon, _) = monitor();
    let (mut p, mut wr) = (POINT::default(), RECT::default());
    unsafe {
        if GetCursorPos(&mut p).is_err() || GetWindowRect(hwnd, &mut wr).is_err() {
            return;
        }
    }
    let en_monitor = p.x >= mon.left && p.x < mon.right;
    if esconder {
        // Escondido: aparece al llegar a la franja del borde, o al abrir el buscador (tecla Windows),
        // para poder cerrar desde el dock las apps abiertas.
        if (en_monitor && p.y >= wr.top && p.y < mon.bottom) || crate::menu_inicio::abierto() {
            con_dock(|k| {
                k.esconder = false;
                k.visto = Instant::now();
            });
            pedir_cuadro();
        }
        return;
    }
    // Visible: cuenta como encima todo el ancho del monitor desde un poco arriba del fondo.
    let tope = wr.top + fondo.top as i32 - 12;
    let encima = en_monitor && p.y >= tope && p.y < mon.bottom;
    let ocupado = MENU.with(|m| m.get()) || vista_abierta().is_some() || ARRASTRE.with(|a| a.get()).is_some() || crate::menu_inicio::abierto();
    if encima || ocupado || con_dock(|k| k.mouse.is_some()).unwrap_or(false) {
        con_dock(|k| k.visto = Instant::now());
        return;
    }
    if con_dock(|k| k.visto.elapsed().as_secs_f32() > 0.6).unwrap_or(false) {
        con_dock(|k| k.esconder = true);
        pedir_cuadro();
    }
}

/// Oculta el dock si una app ocupa todo el monitor (juegos, videos).
pub(crate) fn pantalla_completa() {
    let Some(h) = hwnd_dock() else { return };
    let (mon, _) = monitor();
    // Con el menu Inicio de Vantel abierto el dock se muestra siempre (para cerrar apps desde ahi).
    let tapa = !crate::menu_inicio::abierto() && unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        // Las ventanas de Vantel (buscador, paneles) no son un juego en pantalla completa.
        if fg.is_invalid() || fg == h || pid == std::process::id() {
            false
        } else {
            let mut c = [0u16; 64];
            let n = GetClassNameW(fg, &mut c);
            let clase = String::from_utf16_lossy(&c[..n.max(0) as usize]);
            let mut r = RECT::default();
            // Maximizada no cuenta (no es un juego o video en pantalla completa).
            // El menu Inicio, el buscador y la barra de Windows tampoco (tapan todo el monitor).
            let shell = ["Progman", "WorkerW", "Windows.UI.Core.CoreWindow", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "XamlExplorerHostIslandWindow", "TopLevelWindowForOverflowXamlIsland", "MultitaskingViewFrame", "ForegroundStaging"];
            !shell.contains(&clase.as_str()) && !IsZoomed(fg).as_bool() && GetWindowRect(fg, &mut r).is_ok() && r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom
        }
    };
    let cambiar = con_dock(|k| std::mem::replace(&mut k.oculta, tapa) != tapa).unwrap_or(false);
    if cambiar {
        unsafe {
            let _ = ShowWindow(h, if tapa { SW_HIDE } else { SW_SHOWNOACTIVATE });
            if !tapa {
                // Encima del juego, que puede estar tambien siempre visible.
                let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    fijar(hwnd);
    match msg {
        // Solo despierta al bucle principal, que es el que dibuja.
        WM_CUADRO => LRESULT(0),
        WM_TIMER if wp.0 == TIMER_TICK => {
            tick();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_OCULTO => {
            revisar_oculto();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ESPERA => {
            let _ = KillTimer(hwnd, TIMER_ESPERA);
            abrir_vista_pendiente();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_VISTA => {
            revisar_vista(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            if let Some(mut a) = ARRASTRE.with(|a| a.get()) {
                a.x = x;
                a.y = y;
                if !a.activo && ((x - a.x0).abs() > 6.0 || (y - a.y0).abs() > 6.0) {
                    a.activo = true;
                    cerrar_vista();
                }
                ARRASTRE.with(|c| c.set(Some(a)));
                if a.activo {
                    pedir_cuadro();
                    return LRESULT(0);
                }
            }
            let aum = crate::con_app(|a| a.cfg.barra_tareas.aumento.clamp(1.0, 2.2)).unwrap_or(1.6);
            let vista = crate::con_app(|a| a.cfg.barra_tareas.vista_previa).unwrap_or(true);
            let nuevo = con_dock(|k| {
                let dentro = dentro_dock(k, x, y, aum);
                if dentro && k.mouse.is_none() && k.k < 0.05 {
                    k.mx = x;
                }
                k.mouse = dentro.then_some((x, y));
                let antes = k.sobre;
                k.sobre = if dentro { indice_en(k, x) } else { None };
                // Vista previa: solo de apps con ventanas, tras una espera corta.
                let clave = k.sobre.and_then(|i| k.elems.get(i)).filter(|e| e.tipo == Tipo::App && !e.ventanas.is_empty() && !e.saliendo).map(|e| e.clave.clone());
                let cambio = antes != k.sobre;
                if cambio {
                    k.espera = clave.clone();
                }
                (cambio, clave)
            });
            if let Some((cambio, clave)) = nuevo {
                if cambio && vista {
                    match clave {
                        Some(c) if vista_abierta().is_some() && vista_abierta().as_deref() != Some(c.as_str()) => abrir_vista_pendiente(),
                        Some(_) => {
                            SetTimer(hwnd, TIMER_ESPERA, 450, None);
                        }
                        None => {}
                    }
                }
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            actualizar_region();
            pedir_cuadro();
            LRESULT(0)
        }
        WM_SALIDA_MOUSE => {
            con_dock(|k| {
                k.mouse = None;
                k.sobre = None;
                k.espera = None;
            });
            pedir_cuadro();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
            if let Some(i) = con_dock(|k| indice_en(k, x)).flatten() {
                ARRASTRE.with(|a| a.set(Some(Arrastre { indice: i, x0: x, y0: y, x, y, activo: false })));
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let a = ARRASTRE.with(|a| a.take());
            let _ = ReleaseCapture();
            match a {
                Some(a) if a.activo => {
                    soltar(a);
                    pedir_cuadro();
                }
                _ => clic(x),
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if ARRASTRE.with(|a| a.take()).is_some_and(|a| a.activo) {
                pedir_cuadro();
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wp.0 as *mut _);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            let mut pt = POINT::default();
            let _ = DragQueryPoint(hdrop, &mut pt);
            let mut rutas = Vec::new();
            for i in 0..n.min(20) {
                let mut buf = [0u16; 1024];
                let largo = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                if largo > 0 {
                    rutas.push(String::from_utf16_lossy(&buf[..largo.min(buf.len())]));
                }
            }
            DragFinish(hdrop);
            soltar_archivos(rutas, pt.x as f32);
            LRESULT(0)
        }
        m if m != 0 && m == SHELLHOOK.load(std::sync::atomic::Ordering::Relaxed) => {
            aviso_shell(wp.0 as u32, lp.0);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu(hwnd, (lp.0 & 0xFFFF) as i16 as f32);
            LRESULT(0)
        }
        WM_DOCK_APPBAR => {
            if wp.0 as u32 == ABN_POSCHANGED {
                ubicar();
            } else if wp.0 as u32 == ABN_FULLSCREENAPP {
                let _ = SetWindowPos(hwnd, if lp.0 != 0 { HWND_BOTTOM } else { HWND_TOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            pedir_cuadro();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xFFFF) as f32 / 96.0;
            con_dock(|k| {
                k.dpi = dpi;
                k.iconos.clear();
                k.fmt = None;
                k.fmt_logo = None;
            });
            ubicar();
            pedir_cuadro();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            ubicar();
            pedir_cuadro();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_CONTEXTMENU => LRESULT(0),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------------------------
// Vista previa de ventanas
// ---------------------------------------------------------------------------------------------

struct Vista {
    hwnd: HWND,
    /// Dock que la abrio.
    dock: HWND,
    surface: Option<Surface>,
    clave: String,
    ventanas: Vec<isize>,
    miniaturas: Vec<(isize, isize)>,
    zonas: Vec<(String, D2D_RECT_F)>,
    hover: Option<String>,
    dpi: f32,
    fuera: u32,
}

fn vista_abierta() -> Option<String> {
    VISTA.with(|v| v.try_borrow().ok().and_then(|g| g.as_ref().map(|x| x.clave.clone())))
}

fn cerrar_vista() {
    let h = VISTA.with(|v| {
        v.try_borrow_mut().ok().and_then(|mut g| {
            g.take().map(|x| {
                for (_, th) in &x.miniaturas {
                    unsafe {
                        let _ = DwmUnregisterThumbnail(*th);
                    }
                }
                (x.hwnd, x.dock)
            })
        })
    });
    if let Some((h, d)) = h {
        unsafe {
            let _ = DestroyWindow(h);
            let _ = KillTimer(d, TIMER_VISTA);
        }
    }
}

const TARJETA_W: f32 = 230.0;
const TARJETA_H: f32 = 160.0;

/// Abre la vista previa del elemento que esta bajo el mouse.
fn abrir_vista_pendiente() {
    let Some((dock, clave, ventanas, icono, d, fondo_top)) = con_dock(|k| {
        let clave = k.espera.clone()?;
        let i = k.sobre?;
        let e = k.elems.get(i).filter(|e| e.clave == clave)?;
        let z = k.zonas.iter().find(|z| z.2 == i)?;
        Some((k.hwnd, clave, e.ventanas.clone(), (z.0 + z.1) / 2.0, k.dpi, k.fondo.top))
    })
    .flatten() else {
        return;
    };
    if vista_abierta().as_deref() == Some(clave.as_str()) {
        return;
    }
    cerrar_vista();
    let n = ventanas.len().clamp(1, 6);
    let (w, h) = ((n as f32 * (TARJETA_W + 10.0) + 10.0) * d, (TARJETA_H + 20.0) * d);
    let mut wr = RECT::default();
    unsafe {
        let _ = GetWindowRect(dock, &mut wr);
    }
    let (mon, _) = monitor();
    let x = (wr.left as f32 + icono - w / 2.0).clamp(mon.left as f32 + 6.0 * d, mon.right as f32 - w - 6.0 * d);
    let y = wr.top as f32 + fondo_top - h - 14.0 * d;
    registrar(CLASE_VISTA, Some(proc_vista));
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        match CreateWindowExW(ex, CLASE_VISTA, crate::i18n::w("Vantel vista previa"), WS_POPUP, x as i32, y as i32, w as i32, h as i32, None, None, hinst, None) {
            Ok(h) => h,
            Err(_) => return,
        }
    };
    VISTA.with(|v| *v.borrow_mut() = Some(Vista { hwnd, dock, surface: None, clave, ventanas, miniaturas: Vec::new(), zonas: Vec::new(), hover: None, dpi: d, fuera: 0 }));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(dock, TIMER_VISTA, 150, None);
    }
    pintar_vista();
}

/// Cierra la vista previa si el mouse no esta ni sobre ella ni sobre su icono del dock.
fn revisar_vista(dock: HWND) {
    let Some((vh, clave)) = VISTA.with(|v| v.try_borrow().ok().and_then(|g| g.as_ref().map(|x| (x.hwnd, x.clave.clone())))) else {
        unsafe {
            let _ = KillTimer(dock, TIMER_VISTA);
        }
        return;
    };
    let mut pt = POINT::default();
    let mut rv = RECT::default();
    let mut rd = RECT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = GetWindowRect(vh, &mut rv);
        let _ = GetWindowRect(dock, &mut rd);
    }
    let en_vista = pt.x >= rv.left && pt.x < rv.right && pt.y >= rv.top - 20 && pt.y < rv.bottom + 30;
    let en_icono = con_dock(|k| k.sobre.and_then(|i| k.elems.get(i)).is_some_and(|e| e.clave == clave) && k.mouse.is_some()).unwrap_or(false);
    let fuera = VISTA
        .with(|v| {
            v.try_borrow_mut().ok().and_then(|mut g| {
                g.as_mut().map(|x| {
                    if en_vista || en_icono {
                        x.fuera = 0;
                    } else {
                        x.fuera += 1;
                    }
                    x.fuera
                })
            })
        })
        .unwrap_or(0);
    if fuera >= 2 {
        cerrar_vista();
    }
}

fn pintar_vista() {
    crate::con_app(|app| {
        VISTA.with(|v| {
            let Ok(mut g) = v.try_borrow_mut() else { return };
            let Some(x) = g.as_mut() else { return };
            dibujar_vista(app, x);
        })
    });
}

fn dibujar_vista(app: &mut crate::App, v: &mut Vista) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(v.hwnd, &mut rc);
    }
    let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
    if v.surface.is_none() {
        v.surface = Surface::new(&app.gpu, v.hwnd, w, h).ok();
    }
    let Some(surf) = v.surface.as_mut() else { return };
    if surf.resize(w, h).is_err() {
        return;
    }
    let dc = surf.dc.clone();
    let d = v.dpi;
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let b = &app.cfg.barra;
    let tinta = if tm.id.starts_with("vantel") {
        let (r, g, bl) = crate::config::color(&b.color_texto);
        rgba(r, g, bl, 1.0)
    } else {
        tm.texto
    };
    let fondo_c = D2D1_COLOR_F { a: tm.panel_arriba.a.max(0.92), ..tm.panel_arriba };
    let fmt = render::text_format(&app.gpu.dwrite, &b.fuente, 12.0 * d, true).ok();
    let mut zonas = Vec::new();
    let mut pedidas: Vec<(isize, D2D_RECT_F)> = Vec::new();
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let rr = |q: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F| {
            if let Ok(br) = render::pincel(&dc, &c) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: rad, radiusY: rad }, &br);
            }
        };
        rr(rect(0.0, 0.0, w as f32, h as f32), 14.0 * d, fondo_c);
        for (i, hw) in v.ventanas.iter().take(6).enumerate() {
            let x0 = (10.0 + i as f32 * (TARJETA_W + 10.0)) * d;
            let y0 = 10.0 * d;
            let tarjeta = rect(x0, y0, x0 + TARJETA_W * d, y0 + TARJETA_H * d);
            let (ki, kc) = (format!("ir:{hw}"), format!("cerrar:{hw}"));
            let sobre = v.hover.as_deref() == Some(ki.as_str()) || v.hover.as_deref() == Some(kc.as_str());
            rr(tarjeta, 10.0 * d, rgba(1.0, 1.0, 1.0, if sobre { 0.12 } else { 0.05 }));
            if let Some(f) = &fmt {
                let titulo = crate::apps::titulo(*hw);
                render::draw_text(&dc, f, &titulo, rect(x0 + 10.0 * d, y0 + 7.0 * d, x0 + (TARJETA_W - 40.0) * d, y0 + 26.0 * d), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let bx = rect(x0 + (TARJETA_W - 32.0) * d, y0 + 4.0 * d, x0 + (TARJETA_W - 6.0) * d, y0 + 28.0 * d);
            if v.hover.as_deref() == Some(kc.as_str()) {
                rr(bx, 7.0 * d, rgba(0.9, 0.3, 0.3, 0.75));
            }
            if let Some(f) = &fmt {
                render::draw_text(&dc, f, "✕", rect(bx.left, bx.top + 3.0 * d, bx.right, bx.bottom), D2D1_COLOR_F { a: if sobre { 0.95 } else { 0.5 }, ..tinta }, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            let mini = rect(x0 + 8.0 * d, y0 + 32.0 * d, x0 + (TARJETA_W - 8.0) * d, y0 + (TARJETA_H - 8.0) * d);
            rr(mini, 6.0 * d, rgba(0.0, 0.0, 0.0, 0.25));
            pedidas.push((*hw, mini));
            zonas.push((kc, bx));
            zonas.push((ki, tarjeta));
        }
        let _ = dc.EndDraw(None, None);
    }
    let _ = surf.present();
    v.zonas = zonas;
    // Miniaturas en vivo de DWM encima de cada recuadro.
    v.miniaturas.retain(|(src, th)| {
        let sigue = pedidas.iter().any(|(h, _)| h == src);
        if !sigue {
            unsafe {
                let _ = DwmUnregisterThumbnail(*th);
            }
        }
        sigue
    });
    for (src, r) in pedidas {
        let th = match v.miniaturas.iter().find(|(s, _)| *s == src) {
            Some((_, t)) => *t,
            None => match unsafe { DwmRegisterThumbnail(v.hwnd, HWND(src as *mut _)) } {
                Ok(t) => {
                    v.miniaturas.push((src, t));
                    t
                }
                Err(_) => continue,
            },
        };
        let Ok(tam) = (unsafe { DwmQueryThumbnailSourceSize(th) }) else { continue };
        let (aw, ah) = (r.right - r.left, r.bottom - r.top);
        if tam.cx <= 0 || tam.cy <= 0 {
            continue;
        }
        let esc = (aw / tam.cx as f32).min(ah / tam.cy as f32).min(1.0);
        let (tw, th_) = (tam.cx as f32 * esc, tam.cy as f32 * esc);
        let (x, y) = (r.left + (aw - tw) / 2.0, r.top + (ah - th_) / 2.0);
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: x as i32, top: y as i32, right: (x + tw) as i32, bottom: (y + th_) as i32 },
            opacity: 255,
            fVisible: TRUE,
            fSourceClientAreaOnly: FALSE,
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(th, &props);
        }
    }
}

unsafe extern "system" fn proc_vista(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let punto = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    let zona = |x: f32, y: f32| VISTA.with(|v| v.try_borrow().ok().and_then(|g| g.as_ref().and_then(|s| s.zonas.iter().find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(k, _)| k.clone()))));
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let z = zona(x, y);
            let cambio = VISTA.with(|v| v.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(|s| std::mem::replace(&mut s.hover, z.clone()) != z))).unwrap_or(false);
            if cambio {
                pintar_vista();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto();
            if let Some(z) = zona(x, y) {
                if let Some(h) = z.strip_prefix("cerrar:").and_then(|s| s.parse::<isize>().ok()) {
                    crate::apps::cerrar(h);
                    // Se quita de la vista; si no queda ninguna, se cierra.
                    let vacia = VISTA
                        .with(|v| {
                            v.try_borrow_mut().ok().and_then(|mut g| {
                                g.as_mut().map(|s| {
                                    s.ventanas.retain(|x| *x != h);
                                    s.ventanas.is_empty()
                                })
                            })
                        })
                        .unwrap_or(true);
                    if vacia {
                        cerrar_vista();
                    } else {
                        pintar_vista();
                    }
                } else if let Some(h) = z.strip_prefix("ir:").and_then(|s| s.parse::<isize>().ok()) {
                    cerrar_vista();
                    crate::apps::activar(h);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

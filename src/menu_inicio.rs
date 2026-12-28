//! Menu Inicio propio de Vantel.
//!
//! Diseno: buscador en pildora arriba; al abrir muestra tus apps ancladas y tus archivos
//! recientes; "Todas las apps" muestra la lista completa ordenada con su letra; al escribir
//! aparece la mejor coincidencia en grande y el resto agrupado (Apps, Ajustes, Archivos).
//! Abajo: tu usuario, accesos rapidos (Mantener activo, Configurar Vantel, Configuracion,
//! Archivos) y el boton de energia con su menu (Bloquear, Suspender, Cerrar sesion,
//! Reiniciar, Apagar). Se abre con una animacion suave.
//!
//! Se abre con la tecla Windows (si se reemplaza el menu de Windows), con el boton Inicio
//! del dock o desde la barra superior.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::indice::{self, Clase, Entrada};
use crate::render::{self, rect, rgba, Surface};

const CLASE_V: PCWSTR = w!("Vantel_MenuInicio");
const TIMER_CURSOR: usize = 1;
const TIMER_INDICE: usize = 2;
const TIMER_ANIM: usize = 3;
/// Sigue cargando iconos de a poco.
const TIMER_CARGA: usize = 4;
/// Mensaje al hilo principal: abrir o cerrar el menu (lo manda el gancho de la tecla Windows).
pub const WM_ABRIR_INICIO: u32 = WM_APP + 21;

const ANCHO: f32 = 760.0;
const ALTO: f32 = 760.0;
/// Margen lateral.
const M: f32 = 28.0;
const COLUMNAS: usize = 6;
const BALDOSA_H: f32 = 104.0;
/// Alto de la franja de la suite de Vantel.
const SUITE_H: f32 = 112.0;
/// Separacion entre las dos filas de la suite en Mapple.
const FILA_SUITE: f32 = 98.0;
const FILA_H: f32 = 48.0;
const RECIENTE_H: f32 = 58.0;
/// Donde empieza el contenido (bajo el buscador).
const ARRIBA: f32 = 150.0;
/// Alto de la franja de abajo.
const PIE: f32 = 72.0;
/// Duracion de la animacion de apertura.
const APERTURA_S: f32 = 0.20;

/// Donde se abre el menu.
#[derive(Clone, Copy)]
pub enum Ancla {
    /// Centrado en x, con su borde de abajo en y (encima del dock).
    Abajo(i32, i32),
    /// Centrado en x, con su borde de arriba en y (debajo de la barra superior).
    Arriba(i32, i32),
}

#[derive(Clone, Copy, PartialEq)]
enum Vista {
    Inicio,
    Todas,
}

struct Menu {
    hwnd: HWND,
    surface: Option<Surface>,
    dpi: f32,
    texto: String,
    resultados: Vec<Entrada>,
    apps: Vec<Entrada>,
    /// Version del indice con que se armo `apps`.
    version: u64,
    ancladas: Vec<Entrada>,
    recientes: Vec<(Entrada, String)>,
    vista: Vista,
    sel: usize,
    scroll: f32,
    zonas: Vec<(String, D2D_RECT_F)>,
    hover: Option<String>,
    iconos: HashMap<String, Option<ID2D1Bitmap1>>,
    confirmar: Option<String>,
    energia: bool,
    cursor: bool,
    abierto_en: Instant,
    /// Zona con desplazamiento (lo que queda fuera de ella no recibe clics).
    area: D2D_RECT_F,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
    /// Iconos ya cargados, guardados entre una apertura y otra (abrir el menu es instantaneo).
    static ICONOS: RefCell<HashMap<String, Option<ID2D1Bitmap1>>> = RefCell::new(HashMap::new());
}

fn con_menu<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn abierto() -> bool {
    MENU.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(false))
}

// ---------------------------------------------------------------------------------------------
// Tecla Windows
// ---------------------------------------------------------------------------------------------

static REEMPLAZAR: AtomicBool = AtomicBool::new(false);
/// Las teclas de volumen las atiende Vantel (el notch muestra el volumen y no sale el aviso de Windows).
static VOLUMEN_PROPIO: AtomicBool = AtomicBool::new(false);
/// Windows + Shift + S e Imprimir pantalla abren el recorte de Vantel.
static RECORTE: AtomicBool = AtomicBool::new(false);
/// La S (o Imp Pant) ya se trago al bajar: su soltada tambien se traga.
static TRAGAR_ARRIBA: AtomicU32 = AtomicU32::new(0);
/// Combinacion elegida para la lista de atajos (indice en `atajos::OPCIONES`).
static ATAJO_LISTA: AtomicU32 = AtomicU32::new(0);
static WIN_ABAJO: AtomicBool = AtomicBool::new(false);
static COMBINADA: AtomicBool = AtomicBool::new(false);
static HILO: AtomicU32 = AtomicU32::new(0);
/// Tecla sin uso que se manda para que Windows no abra su menu (tecnica de PowerToys).
const TECLA_MUDA: u16 = 0xE8;

/// Instala el gancho de teclado (una vez, desde el hilo principal). Solo actua si se eligio
/// reemplazar el menu de Windows; los atajos como Win+E siguen funcionando.
///
/// Corre en su propio hilo, que no hace nada mas: Windows espera a que el gancho responda, y si el
/// hilo esta ocupado (la barra dibujando o leyendo algo lento) se lo salta, y tras varias demoras lo
/// quita sin avisar. Por eso a veces se abria el menu de Windows.
pub fn instalar_gancho() {
    unsafe { HILO.store(windows::Win32::System::Threading::GetCurrentThreadId(), Ordering::Relaxed) };
    let _ = std::thread::Builder::new().name("teclado".into()).spawn(|| unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let poner = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), hinst, 0);
        let mut h = poner();
        if h.is_err() {
            crate::config::log("No se pudo instalar el gancho de la tecla Windows.");
        }
        // Se renueva cada minuto, por si Windows lo quito (al suspender el equipo, por ejemplo).
        SetTimer(None, 0, 60_000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_TIMER && !WIN_ABAJO.load(Ordering::Relaxed) {
                let nuevo = poner();
                if nuevo.is_ok() {
                    if let Ok(v) = std::mem::replace(&mut h, nuevo) {
                        let _ = UnhookWindowsHookEx(v);
                    }
                }
            }
        }
    });
}

/// Combinacion elegida para la lista de atajos (se puede pedir desde cualquier hilo).
pub fn atajo_lista() -> &'static str {
    crate::atajos::OPCIONES[(ATAJO_LISTA.load(Ordering::Relaxed) as usize).min(crate::atajos::OPCIONES.len() - 1)].0
}

/// Apretar la tecla Windows empieza de cero si no estaba apretada, o si la ultima vez se uso en una
/// combinacion: manteniendola no se repite despues de otra tecla, asi que es una pulsacion nueva. Al
/// bloquear con Win+L, Windows no avisa que se solto, y la siguiente abria el menu de Windows.
fn empieza_de_nuevo(estaba_abajo: bool, combinada: bool) -> bool {
    !estaba_abajo || combinada
}

/// Lee de la config si la tecla Windows abre el menu de Vantel.
pub fn sincronizar() {
    let r = crate::con_app(|a| a.cfg.inicio.reemplazar_tecla_windows).unwrap_or(false);
    REEMPLAZAR.store(r, Ordering::Relaxed);
    let v = crate::con_app(|a| a.cfg.notch.activo && a.cfg.notch.volumen).unwrap_or(false);
    VOLUMEN_PROPIO.store(v, Ordering::Relaxed);
    let r = crate::con_app(|a| a.cfg.inicio.recorte_propio).unwrap_or(false);
    RECORTE.store(r, Ordering::Relaxed);
    let l = crate::con_app(|a| a.cfg.inicio.atajo_lista.clone()).unwrap_or_default();
    let i = crate::atajos::OPCIONES.iter().position(|o| o.0 == l).unwrap_or(0);
    ATAJO_LISTA.store(i as u32, Ordering::Relaxed);
}

unsafe extern "system" fn gancho(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let abajo = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if abajo && k.flags.0 & LLKHF_INJECTED.0 == 0 {
            let pulsada = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0;
            let win = pulsada(VK_LWIN) || pulsada(VK_RWIN);
            let eleccion = atajo_lista();
            if crate::atajos::coincide(eleccion, k.vkCode, win, pulsada(VK_SHIFT), pulsada(VK_CONTROL), pulsada(VK_MENU)) {
                TRAGAR_ARRIBA.store(k.vkCode, Ordering::Relaxed);
                if win {
                    COMBINADA.store(true, Ordering::Relaxed);
                    let t = |arriba: bool| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(TECLA_MUDA), dwFlags: if arriba { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
                    };
                    SendInput(&[t(false), t(true)], std::mem::size_of::<INPUT>() as i32);
                }
                crate::atajos::abrir();
                return LRESULT(1);
            }
        }
        // Win+E: el explorador de Vantel, si reemplaza al de Windows.
        if abajo && k.vkCode == 'E' as u32 && crate::explorador_windows::win_e() {
            let pulsada = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0;
            if (pulsada(VK_LWIN) || pulsada(VK_RWIN)) && !pulsada(VK_SHIFT) && !pulsada(VK_CONTROL) && !pulsada(VK_MENU) {
                // Manteniendola apretada no se abren mas ventanas.
                if TRAGAR_ARRIBA.swap(k.vkCode, Ordering::Relaxed) != k.vkCode {
                    COMBINADA.store(true, Ordering::Relaxed);
                    let t = |arriba: bool| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(TECLA_MUDA), dwFlags: if arriba { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
                    };
                    SendInput(&[t(false), t(true)], std::mem::size_of::<INPUT>() as i32);
                    crate::explorador_windows::abrir_por_win_e();
                }
                return LRESULT(1);
            }
        }
        if !abajo && TRAGAR_ARRIBA.load(Ordering::Relaxed) == k.vkCode && !RECORTE.load(Ordering::Relaxed) {
            TRAGAR_ARRIBA.store(0, Ordering::Relaxed);
            return LRESULT(1);
        }
    }
    if code >= 0 && RECORTE.load(Ordering::Relaxed) {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let vk = k.vkCode;
        let abajo = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if !abajo && TRAGAR_ARRIBA.load(Ordering::Relaxed) == vk && vk != 0 {
            TRAGAR_ARRIBA.store(0, Ordering::Relaxed);
            return LRESULT(1);
        }
        if abajo && k.flags.0 & LLKHF_INJECTED.0 == 0 {
            let pulsada = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0;
            let win = pulsada(VK_LWIN) || pulsada(VK_RWIN);
            let es_s = vk == 'S' as u32 && win && pulsada(VK_SHIFT);
            let es_imp = vk == VK_SNAPSHOT.0 as u32 && !win;
            if es_s || es_imp {
                TRAGAR_ARRIBA.store(vk, Ordering::Relaxed);
                if es_s {
                    // Windows no debe tomar la combinacion como suya ni abrir Inicio al soltar.
                    COMBINADA.store(true, Ordering::Relaxed);
                    let t = |arriba: bool| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(TECLA_MUDA), dwFlags: if arriba { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
                    };
                    SendInput(&[t(false), t(true)], std::mem::size_of::<INPUT>() as i32);
                }
                crate::recorte::abrir();
                return LRESULT(1);
            }
        }
    }
    if code >= 0 && VOLUMEN_PROPIO.load(Ordering::Relaxed) {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let vk = k.vkCode as u16;
        // Las teclas que manda el propio Vantel (o un programa) no se tocan.
        if k.flags.0 & LLKHF_INJECTED.0 == 0 && (vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0) {
            if matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                if vk == VK_VOLUME_MUTE.0 {
                    crate::audio::alternar_silencio(false);
                } else if let Some((v, _)) = crate::audio::leer(false) {
                    let paso = if vk == VK_VOLUME_UP.0 { 2.0 } else { -2.0 };
                    // Al bajar a 0 queda en 0 (fijar solo quita el silencio si es mayor que 0).
                    crate::audio::fijar(false, ((v / 2.0).round() * 2.0 + paso).clamp(0.0, 100.0));
                }
            }
            return LRESULT(1);
        }
    }
    if code >= 0 && REEMPLAZAR.load(Ordering::Relaxed) {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let vk = k.vkCode as u16;
        let abajo = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let es_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
        if es_win && abajo {
            if empieza_de_nuevo(WIN_ABAJO.swap(true, Ordering::Relaxed), COMBINADA.load(Ordering::Relaxed)) {
                COMBINADA.store(false, Ordering::Relaxed);
            }
        } else if es_win {
            if WIN_ABAJO.swap(false, Ordering::Relaxed) && !COMBINADA.load(Ordering::Relaxed) {
                // Sola: se manda una tecla muda antes de soltar Windows (asi Windows no abre su
                // menu) y se pide abrir el de Vantel.
                let t = |arriba: bool| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(TECLA_MUDA), dwFlags: if arriba { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
                };
                SendInput(&[t(false), t(true)], std::mem::size_of::<INPUT>() as i32);
                let _ = PostThreadMessageW(HILO.load(Ordering::Relaxed), WM_ABRIR_INICIO, WPARAM(0), LPARAM(0));
            }
        } else if abajo && WIN_ABAJO.load(Ordering::Relaxed) {
            COMBINADA.store(true, Ordering::Relaxed);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

// ---------------------------------------------------------------------------------------------
// Contenido: ancladas y recientes
// ---------------------------------------------------------------------------------------------

/// Apps de la suite de Vantel: (ruta, nombre, icono). Se anclan de fabrica, siempre van primero
/// y se pueden desanclar como cualquier otra.
const SUITE: [(&str, &str, &str); 11] = [
    ("vantel:archivos", "Vantel Archivos", "carpeta"),
    ("vantel:notas", "Vantel Notas", "nota"),
    ("vantel:pdf", "Vantel PDF", "documento"),
    ("vantel:tareas", "Vantel Monitor", "tareas"),
    ("vantel:cleaner", "Vantel Cleaner", "hoja"),
    ("vantel:descargas", "Vantel Descargas", "bajada"),
    ("vantel:video", "Vantel Video", "video"),
    ("vantel:imagenes", "Vantel Imágenes", "imagen"),
    ("vantel:musica", "Vantel Música", "musica"),
    ("vantel:mail", "Vantel Mail", "campana"),
    ("vantel:configurar", "Vantel Ajustes", "deslizadores"),
];

/// Una sola vez: la suite de Vantel se ancla arriba (tambien en configuraciones antiguas).
pub(crate) fn asegurar_suite(a: &mut crate::App) {
    // Nombre anterior, guardado en las configuraciones viejas.
    if let Some(e) = a.cfg.inicio.ancladas.iter_mut().find(|e| e.ruta == "vantel:pdf" && e.nombre != "Vantel PDF") {
        e.nombre = "Vantel PDF".into();
        crate::guardar_cfg(a);
    }
    if a.cfg.inicio.suite_iniciada {
        // Las apps que llegaron despues se anclan una vez (si se desanclan, no vuelven).
        // Vantel Connect paso a ser Vantel Mail: lo que estaba anclado cambia en su mismo lugar.
        if a.cfg.inicio.ancladas.iter().any(|x| x.ruta == "vantel:connect") {
            let l = &mut a.cfg.inicio.ancladas;
            let ya = l.iter().any(|x| x.ruta == "vantel:mail");
            l.retain(|x| !ya || x.ruta != "vantel:connect");
            for x in l.iter_mut().filter(|x| x.ruta == "vantel:connect") {
                *x = crate::config::Entrada { nombre: crate::i18n::tr("Vantel Mail").into(), ruta: "vantel:mail".into(), icono: "campana".into() };
            }
            a.cfg.inicio.suite_mail = true;
            crate::guardar_cfg(a);
        }
        let nuevas: Vec<&str> = [(a.cfg.inicio.suite_medios, &["vantel:descargas", "vantel:video", "vantel:musica"][..]), (a.cfg.inicio.suite_mail, &["vantel:mail"]), (a.cfg.inicio.suite_imagenes, &["vantel:imagenes"])].iter().filter(|x| !x.0).flat_map(|x| x.1.iter().copied()).collect();
        if !nuevas.is_empty() {
            a.cfg.inicio.suite_medios = true;
            a.cfg.inicio.suite_mail = true;
            a.cfg.inicio.suite_imagenes = true;
            for (r, n, ic) in SUITE.iter().filter(|s| nuevas.contains(&s.0) && crate::modulos::activa(s.0)) {
                let l = &mut a.cfg.inicio.ancladas;
                if !l.iter().any(|x| x.ruta == *r) {
                    let i = l.iter().rposition(|x| x.ruta.starts_with("vantel:")).map(|i| i + 1).unwrap_or(0);
                    l.insert(i, crate::config::Entrada { nombre: crate::i18n::tr(n).into(), ruta: r.to_string(), icono: ic.to_string() });
                }
            }
            crate::guardar_cfg(a);
        }
        return;
    }
    let l = &mut a.cfg.inicio.ancladas;
    for (i, (r, n, ic)) in SUITE.iter().enumerate() {
        if crate::modulos::activa(r) && !l.iter().any(|x| x.ruta == *r) {
            l.insert(i.min(l.len()), crate::config::Entrada { nombre: crate::i18n::tr(n).into(), ruta: r.to_string(), icono: ic.to_string() });
        }
    }
    a.cfg.inicio.suite_iniciada = true;
    a.cfg.inicio.suite_actualizador = true;
    a.cfg.inicio.suite_medios = true;
    a.cfg.inicio.suite_mail = true;
    a.cfg.inicio.suite_imagenes = true;
    crate::guardar_cfg(a);
}

/// Apps de la suite que siguen ancladas, en su orden: (ruta, nombre, icono).
pub(crate) fn suite_ancladas(cfg: &crate::config::Inicio) -> Vec<(&'static str, &'static str, &'static str)> {
    SUITE.iter().filter(|s| crate::modulos::activa(s.0) && cfg.ancladas.iter().any(|x| x.ruta == s.0)).map(|s| (s.0, crate::i18n::tr(s.1), s.2)).collect()
}

/// Desancla una app de la suite (desde el desplegable de la barra).
pub(crate) fn desanclar(a: &mut crate::App, ruta: &str) {
    a.cfg.inicio.ancladas.retain(|x| x.ruta != ruta);
    crate::guardar_cfg(a);
}

/// Vuelve a anclar toda la suite.
pub(crate) fn restaurar_suite(a: &mut crate::App) {
    a.cfg.inicio.suite_iniciada = false;
    asegurar_suite(a);
}

/// Icono de marca de cada app de la suite (los de assets/logo/apps).
pub(crate) fn png_suite(ruta: &str) -> &'static [u8] {
    match ruta {
        "vantel:archivos" => include_bytes!("../assets/logo/apps/png/vantel-explorador-256.png"),
        "vantel:notas" => include_bytes!("../assets/logo/apps/png/vantel-notas-256.png"),
        "vantel:pdf" => include_bytes!("../assets/logo/apps/png/vantel-pdf-256.png"),
        "vantel:tareas" => include_bytes!("../assets/logo/apps/png/vantel-tareas-256.png"),
        "vantel:cleaner" => include_bytes!("../assets/logo/apps/png/vantel-cleaner-256.png"),
        "vantel:configurar" => include_bytes!("../assets/logo/apps/png/vantel-ajustes-256.png"),
        "vantel:descargas" => include_bytes!("../assets/logo/apps/png/vantel-descargas-256.png"),
        "vantel:video" => include_bytes!("../assets/logo/apps/png/vantel-video-256.png"),
        "vantel:imagenes" => include_bytes!("../assets/logo/apps/png/vantel-imagenes-256.png"),
        "vantel:musica" => include_bytes!("../assets/logo/apps/png/vantel-musica-256.png"),
        "vantel:mail" => include_bytes!("../assets/logo/apps/png/vantel-mail-256.png"),
        _ => include_bytes!("../assets/logo/apps/png/vantel-vantel-256.png"),
    }
}

thread_local! {
    /// Iconos de la suite ya convertidos, por contexto de dibujo (cada ventana tiene el suyo).
    static SUITE_BM: RefCell<HashMap<(usize, String), Option<ID2D1Bitmap1>>> = RefCell::new(HashMap::new());
}

/// Dibuja el icono de marca de una app de la suite en `q` (lo decodifica una vez por ventana).
pub(crate) fn dibujar_icono_suite(dc: &ID2D1DeviceContext, ruta: &str, q: D2D_RECT_F) -> bool {
    let clave = (dc.as_raw() as usize, ruta.to_string());
    SUITE_BM.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 64 {
            c.clear();
        }
        let bm = c.entry(clave).or_insert_with(|| render::bitmap_bytes(dc, png_suite(ruta)));
        match bm {
            Some(b) => {
                unsafe { dc.DrawBitmap(&*b, Some(&q), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
                true
            }
            None => false,
        }
    })
}

pub(crate) fn es_suite(ruta: &str) -> bool {
    ruta.starts_with("vantel:") && !ruta.starts_with(crate::buscar_mas::PREFIJO)
}

pub(crate) fn icono_suite(ruta: &str) -> &'static str {
    SUITE.iter().find(|s| s.0 == ruta).map(|s| s.2).unwrap_or("estrella")
}

/// Abre una app de la suite en su propio proceso.
pub(crate) fn abrir_suite(ruta: &str) {
    let arg = match ruta {
        "vantel:configurar" => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--configurar").spawn();
            }
            return;
        }
        "vantel:archivos" => "--explorador",
        "vantel:notas" => "--notas",
        "vantel:pdf" => "--pdf",
        "vantel:tareas" => "--tareas",
        "vantel:cleaner" => "--cleaner",
        "vantel:descargas" => "--descargas",
        "vantel:video" => "--video",
        "vantel:imagenes" => "--imagenes",
        "vantel:musica" => "--musica",
        "vantel:mail" => "--mail",
        _ => return,
    };
    crate::asociaciones::lanzar(arg, &[]);
}

/// Apps conocidas que se anclan de fabrica si estan instaladas.
const CONOCIDAS: [&str; 14] = [
    "explorador de archivos",
    "configuración",
    "google chrome",
    "microsoft edge",
    "firefox",
    "whatsapp",
    "spotify",
    "visual studio code",
    "terminal",
    "bloc de notas",
    "calculadora",
    "fotos",
    "microsoft store",
    "discord",
];

fn ruta_usos() -> std::path::PathBuf {
    crate::config::carpeta().join("usos_inicio.json")
}

/// Cuantas veces se abrio cada cosa desde el menu Inicio.
pub(crate) fn usos() -> HashMap<String, u32> {
    std::fs::read_to_string(ruta_usos()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub(crate) fn registrar_uso(ruta: &str) {
    let mut u = usos();
    *u.entry(ruta.to_lowercase()).or_insert(0) += 1;
    if let Ok(t) = serde_json::to_string(&u) {
        let _ = crate::config::escribir_entero(&ruta_usos(), t.as_bytes());
    }
}

/// Apps ancladas al menu Inicio, de la mas usada a la menos usada. La primera vez se arma
/// con las apps del dock y apps conocidas que esten instaladas.
fn ancladas(apps: &[Entrada]) -> Vec<Entrada> {
    let iniciadas = crate::con_app(|a| a.cfg.inicio.ancladas_iniciadas).unwrap_or(true);
    if !iniciadas && !apps.is_empty() {
        let mut v: Vec<crate::config::Entrada> = crate::con_app(|a| {
            a.cfg
                .barra_tareas
                .anclados
                .iter()
                .filter(|x| x.tipo == "app" && !x.ruta.is_empty())
                .map(|x| crate::config::Entrada { nombre: x.nombre.clone(), ruta: x.ruta.clone(), icono: String::new() })
                .collect()
        })
        .unwrap_or_default();
        for c in CONOCIDAS {
            if let Some(e) = apps.iter().find(|e| e.nombre.to_lowercase() == c) {
                if !v.iter().any(|x| x.ruta.eq_ignore_ascii_case(&e.ruta)) {
                    v.push(crate::config::Entrada { nombre: e.nombre.clone(), ruta: e.ruta.clone(), icono: String::new() });
                }
            }
        }
        v.truncate(18);
        crate::con_app(|a| {
            a.cfg.inicio.ancladas = v;
            a.cfg.inicio.ancladas_iniciadas = true;
            crate::guardar_cfg(a);
        });
    }
    crate::con_app(asegurar_suite);
    let lista: Vec<crate::config::Entrada> = crate::con_app(|a| a.cfg.inicio.ancladas.clone()).unwrap_or_default();
    let u = usos();
    let mut v: Vec<(u32, usize, Entrada)> = lista
        .iter()
        .enumerate()
        // Lo desinstalado no se muestra, pero sigue guardado: si se reinstala, vuelve a su lugar.
        .filter(|(_, x)| !crate::indice::desinstalada(&x.ruta))
        .map(|(i, x)| {
            // El nombre real de la app (por ejemplo "WhatsApp" y no "Whatsapp.root").
            let nombre = if let Some(s) = SUITE.iter().find(|s| s.0 == x.ruta) {
                crate::i18n::tr(s.1).to_string()
            } else {
                apps.iter().find(|a| a.ruta.eq_ignore_ascii_case(&x.ruta)).map(|a| a.nombre.clone()).unwrap_or_else(|| x.nombre.clone())
            };
            let clase = if es_suite(&x.ruta) || x.ruta.starts_with("shell:") || x.ruta.to_lowercase().ends_with(".exe") || x.ruta.to_lowercase().ends_with(".lnk") { Clase::App } else { Clase::Archivo };
            (*u.get(&x.ruta.to_lowercase()).unwrap_or(&0), i, Entrada { nombre, ruta: x.ruta.clone(), detalle: "App".into(), clase })
        })
        .collect();
    // La suite de Vantel primero, en su orden; despues las mas usadas (entre iguales, el orden
    // en que se anclaron).
    let pos_suite = |r: &str| SUITE.iter().position(|s| s.0 == r).unwrap_or(usize::MAX);
    v.sort_by(|a, b| pos_suite(&a.2.ruta).cmp(&pos_suite(&b.2.ruta)).then(b.0.cmp(&a.0)).then(a.1.cmp(&b.1)));
    v.into_iter().map(|x| x.2).collect()
}

fn esta_anclada(ruta: &str) -> bool {
    crate::con_app(|a| a.cfg.inicio.ancladas.iter().any(|x| x.ruta.eq_ignore_ascii_case(ruta))).unwrap_or(false)
}

fn anclar_inicio(e: &Entrada) {
    crate::con_app(|a| {
        if !a.cfg.inicio.ancladas.iter().any(|x| x.ruta.eq_ignore_ascii_case(&e.ruta)) {
            a.cfg.inicio.ancladas.push(crate::config::Entrada { nombre: e.nombre.clone(), ruta: e.ruta.clone(), icono: String::new() });
            a.cfg.inicio.ancladas_iniciadas = true;
            crate::guardar_cfg(a);
        }
    });
    refrescar_ancladas();
}

fn quitar_inicio(ruta: &str) {
    crate::con_app(|a| {
        a.cfg.inicio.ancladas.retain(|x| !x.ruta.eq_ignore_ascii_case(ruta));
        crate::guardar_cfg(a);
    });
    refrescar_ancladas();
}

fn anclar_dock(e: &Entrada) {
    crate::con_app(|a| {
        let l = &mut a.cfg.barra_tareas.anclados;
        if !l.iter().any(|x| x.ruta.eq_ignore_ascii_case(&e.ruta)) {
            let p = if l.last().is_some_and(|x| x.tipo == "papelera") { l.len() - 1 } else { l.len() };
            l.insert(p, crate::config::Anclado { tipo: "app".into(), nombre: e.nombre.clone(), ruta: e.ruta.clone(), ..Default::default() });
            crate::guardar_cfg(a);
        }
    });
    crate::dock::sincronizar();
}

fn refrescar_ancladas() {
    let apps = con_menu(|m| m.apps.clone()).unwrap_or_default();
    let v = ancladas(&apps);
    con_menu(|m| m.ancladas = v);
    pintar();
}

/// Menu del clic derecho sobre una app, una anclada o un resultado.
fn menu_contextual(hwnd: HWND, zona: &str) {
    let Some(e) = entrada_de(zona) else { return };
    // Una cuenta o una busqueda en la web no se anclan.
    if matches!(e.clase, Clase::Calculo | Clase::Web | Clase::Mas) {
        return;
    }
    let es_anclada = esta_anclada(&e.ruta);
    let es_archivo = matches!(e.clase, Clase::Archivo | Clase::Carpeta);
    const ABRIR: usize = 1;
    const UBICACION: usize = 2;
    const ANCLAR: usize = 3;
    const QUITAR: usize = 4;
    const DOCK: usize = 5;
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str| {
            let _ = AppendMenuW(menu, MF_STRING, id, &windows::core::HSTRING::from(t));
        };
        item(ABRIR, crate::i18n::tr("Abrir"));
        if es_archivo {
            item(UBICACION, crate::i18n::tr("Abrir ubicación"));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        if es_anclada {
            item(QUITAR, if es_suite(&e.ruta) { crate::i18n::tr("Desanclar de Inicio") } else { crate::i18n::tr("Quitar de Ancladas") });
        } else if e.clase != Clase::Ajuste {
            item(ANCLAR, crate::i18n::tr("Anclar a Inicio"));
        }
        if e.clase == Clase::App && !es_suite(&e.ruta) {
            item(DOCK, crate::i18n::tr("Anclar al dock"));
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        c.0 as usize
    };
    match cmd {
        ABRIR => abrir_entrada(&e, false),
        UBICACION => abrir_entrada(&e, true),
        ANCLAR => anclar_inicio(&e),
        QUITAR => quitar_inicio(&e.ruta),
        DOCK => {
            anclar_dock(&e);
            pintar();
        }
        _ => {}
    }
}

/// Archivos usados hace poco (la carpeta "Recientes" de Windows), con cuanto hace.
fn recientes() -> Vec<(Entrada, String)> {
    let Ok(appdata) = std::env::var("APPDATA") else { return Vec::new() };
    let carpeta = std::path::Path::new(&appdata).join("Microsoft\\Windows\\Recent");
    let Ok(lista) = std::fs::read_dir(carpeta) else { return Vec::new() };
    let mut v: Vec<(std::time::SystemTime, std::path::PathBuf)> = lista
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| e.metadata().ok().and_then(|m| m.modified().ok()).map(|t| (t, e.path())))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    // Fuera los accesos a paginas web y comandos internos (ms-screenclip, https--...).
    let basura = |p: &std::path::PathBuf| {
        let n = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        n.starts_with("http") || n.starts_with("ms-") || n.contains("--") || n.contains('=') || n.starts_with("www.")
    };
    v.into_iter()
        .filter(|(_, p)| !basura(p))
        .take(6)
        .map(|(t, p)| {
            let nombre = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            // (el filtro de basura esta antes del take)
            let hace = t.elapsed().map(|d| hace(d.as_secs())).unwrap_or_default();
            (Entrada { nombre, ruta: p.to_string_lossy().to_string(), detalle: String::new(), clase: Clase::Archivo }, hace)
        })
        .collect()
}

fn hace(s: u64) -> String {
    match s {
        0..=59 => crate::i18n::tr("Hace un momento").into(),
        60..=3599 => crate::i18n::fmt("Hace {} min", &[&(s / 60)]),
        3600..=86399 => crate::i18n::fmt("Hace {} h", &[&(s / 3600)]),
        86400..=172799 => crate::i18n::tr("Ayer").into(),
        _ => crate::i18n::fmt("Hace {} días", &[&(s / 86400)]),
    }
}

// ---------------------------------------------------------------------------------------------
// Abrir y cerrar
// ---------------------------------------------------------------------------------------------

/// Abre el menu (o lo cierra si ya estaba abierto). Sin ancla, va encima del dock si esta
/// activo, o debajo de la barra superior.
pub fn alternar(ancla: Option<Ancla>) {
    if abierto() {
        cerrar();
        return;
    }
    indice::iniciar();
    indice::fijar_usos(usos());
    let ancla = ancla.or_else(crate::dock::ancla_inicio).unwrap_or_else(|| {
        let (_, work) = primario();
        // Sin dock: igual desde abajo, al centro del monitor principal.
        Ancla::Abajo((work.left + work.right) / 2, work.bottom - 8)
    });
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASE_V,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let (x0, y0) = match ancla {
            Ancla::Abajo(x, y) => (x, y - 10),
            Ancla::Arriba(x, y) => (x, y),
        };
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(hwnd) = CreateWindowExW(ex, CLASE_V, crate::i18n::w("Inicio de Vantel"), WS_POPUP, x0, y0, 10, 10, None, None, hinst, None) else { return };
        let d = (GetDpiForWindow(hwnd) as f32 / 96.0).max(1.0);
        let mon = monitor_de(hwnd);
        let d = escala_para(d, mon);
        let (w, h) = ((ANCHO * d) as i32, (ALTO * d) as i32);
        let (x, y) = match ancla {
            Ancla::Abajo(x, y) => (x - w / 2, y - h),
            Ancla::Arriba(x, y) => (x - w / 2, y),
        };
        let x = entre(x, mon.left + 8, mon.right - w - 8);
        let y = entre(y, mon.top + 8, mon.bottom - h - 8);
        let version = indice::version();
        let apps = indice::apps();
        MENU.with(|m| {
            *m.borrow_mut() = Some(Menu {
                hwnd,
                surface: None,
                dpi: d,
                texto: String::new(),
                resultados: Vec::new(),
                ancladas: ancladas(&apps),
                apps,
                version,
                recientes: recientes(),
                vista: Vista::Inicio,
                sel: 0,
                scroll: 0.0,
                zonas: Vec::new(),
                hover: None,
                iconos: ICONOS.with(|c| std::mem::take(&mut *c.borrow_mut())),
                confirmar: None,
                energia: false,
                cursor: true,
                abierto_en: Instant::now(),
                area: rect(0.0, 0.0, 0.0, 0.0),
            })
        });
        // Antes de mostrarse espera (hasta 150 ms) a que esten los iconos de lo que se ve al
        // abrir: casi siempre ya estan precargados, y asi el menu aparece completo de una vez.
        let visibles: Vec<String> = con_menu(|m| m.ancladas.iter().filter(|e| !es_suite(&e.ruta)).map(|e| e.ruta.clone()).chain(m.recientes.iter().map(|e| e.0.ruta.clone())).collect()).unwrap_or_default();
        precarga::pedir(visibles.clone(), true);
        let t0 = Instant::now();
        while t0.elapsed().as_millis() < 150 && visibles.iter().any(|r| precarga::tomar(r).is_none()) {
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        if crate::con_app(|a| crate::tema::vidrio_paneles(&a.cfg.barra.estilo)).unwrap_or(false) {
            render::desenfoque(hwnd, true);
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        crate::dock::pantalla_completa();
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        SetTimer(hwnd, TIMER_INDICE, 700, None);
        SetTimer(hwnd, TIMER_ANIM, 10, None);
    }
    pintar();
    crate::dock::despertar();
}

pub fn cerrar() {
    let h = MENU.with(|m| {
        m.try_borrow_mut().ok().and_then(|mut g| {
            g.take().map(|x| {
                ICONOS.with(|c| *c.borrow_mut() = x.iconos);
                // Los recientes cambian: se dejan listos para la proxima vez.
                std::thread::spawn(|| precarga::pedir(recientes().into_iter().map(|e| e.0.ruta).collect(), false));
                x.hwnd
            })
        })
    });
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
        crate::dock::despertar();
    }
}

fn primario() -> (RECT, RECT) {
    unsafe {
        let hm = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        (mi.rcMonitor, mi.rcWork)
    }
}

/// Area de trabajo del monitor de la ventana.
/// Escala del menu: la de la pantalla, o la que haga falta para que quepa entero (1080p al 150 %).
fn escala_para(d: f32, mon: RECT) -> f32 {
    let (w, h) = ((mon.right - mon.left - 16) as f32, (mon.bottom - mon.top - 16) as f32);
    d.min(w / ANCHO).min(h / ALTO).max(0.5)
}

/// `v` entre los dos limites; si no hay espacio manda el primero (con `clamp`, Vantel se cerraba).
fn entre(v: i32, min: i32, max: i32) -> i32 {
    v.min(max).max(min)
}

fn monitor_de(h: HWND) -> RECT {
    unsafe {
        let hm = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        mi.rcWork
    }
}

// ---------------------------------------------------------------------------------------------
// Acciones
// ---------------------------------------------------------------------------------------------

fn abrir_entrada(e: &Entrada, ubicacion: bool) {
    // Resultado de una cuenta: se copia y el menu queda abierto para seguir.
    if let Some(n) = e.ruta.strip_prefix("vantel:calc:") {
        crate::portapapeles::copiar_texto(n);
        cerrar();
        return;
    }
    if e.clase == Clase::Mas {
        cerrar();
        crate::buscar_mas::hacer(&e.ruta);
        return;
    }
    if es_suite(&e.ruta) {
        cerrar();
        abrir_suite(&e.ruta);
        return;
    }
    if !ubicacion && e.clase != Clase::Web {
        registrar_uso(&e.ruta);
    }
    let explorador = crate::con_app(|a| a.cfg.inicio.explorador.clone()).unwrap_or_default();
    cerrar();
    if ubicacion && matches!(e.clase, Clase::Archivo | Clase::Carpeta) {
        // Abre la carpeta con el archivo marcado.
        crate::abrir_ubicacion(&e.ruta);
    } else {
        crate::inicio::abrir(&e.ruta, &explorador);
    }
}

fn buscar() {
    con_menu(|m| {
        m.resultados = indice::buscar(&m.texto, 40);
        m.sel = 0;
        m.scroll = 0.0;
        m.energia = false;
    });
    pintar();
}

/// Entrada de una zona ("anc:3", "rec:1", "app:10", "res:0").
fn entrada_de(z: &str) -> Option<Entrada> {
    let (tipo, i) = z.split_once(':')?;
    let i: usize = i.parse().ok()?;
    con_menu(|m| match tipo {
        "anc" => m.ancladas.get(i).cloned(),
        "rec" => m.recientes.get(i).map(|x| x.0.clone()),
        "app" => m.apps.get(i).cloned(),
        "res" => m.resultados.get(i).cloned(),
        _ => None,
    })
    .flatten()
}

fn clic(zona: &str) {
    if let Some(e) = entrada_de(zona) {
        abrir_entrada(&e, false);
        return;
    }
    if zona == "ubicacion:0" {
        if let Some(e) = con_menu(|m| m.resultados.first().cloned()).flatten() {
            abrir_entrada(&e, true);
        }
        return;
    }
    match zona {
        "ver:todas" => {
            con_menu(|m| {
                m.vista = Vista::Todas;
                m.scroll = 0.0;
            });
            pintar();
            return;
        }
        "ver:inicio" => {
            con_menu(|m| {
                m.vista = Vista::Inicio;
                m.scroll = 0.0;
            });
            pintar();
            return;
        }
        "energia" => {
            con_menu(|m| {
                m.energia = !m.energia;
                m.confirmar = None;
            });
            pintar();
            return;
        }
        _ => {}
    }
    // Apagado con temporizador: no cierra el menu, asi se ve que quedo programado.
    if let Some(m) = zona.strip_prefix("ener:t").and_then(|x| x.parse::<u32>().ok()) {
        crate::con_app(|a| crate::desplegables::programar_apagado(a, m));
        crate::pintar_todo();
        pintar();
        return;
    }
    if zona == "ener:cancelar" {
        crate::con_app(|a| {
            if a.apagado_en.take().is_some() {
                crate::inicio::cancelar_apagado();
            }
        });
        crate::pintar_todo();
        pintar();
        return;
    }
    use crate::inicio::Energia;
    // Reiniciar, apagar y cerrar sesion piden un segundo clic para confirmar.
    let peligrosa = matches!(zona, "ener:reiniciar" | "ener:apagar" | "ener:salir");
    if peligrosa && con_menu(|m| m.confirmar.as_deref() != Some(zona)).unwrap_or(true) {
        con_menu(|m| m.confirmar = Some(zona.to_string()));
        pintar();
        return;
    }
    let accion = match zona {
        "ener:bloquear" => Some(Energia::Bloquear),
        "ener:suspender" => Some(Energia::Suspender),
        "ener:reiniciar" => Some(Energia::Reiniciar),
        "ener:apagar" => Some(Energia::Apagar),
        "ener:salir" => Some(Energia::CerrarSesion),
        _ => None,
    };
    if let Some(a) = accion {
        cerrar();
        crate::inicio::energia(a);
        return;
    }
    match zona {
        "sis:activo" => {
            // No cierra el menu: se ve al instante si quedo encendido.
            crate::alternar_activo();
            pintar();
        }
        "sis:ajustes" => {
            cerrar();
            crate::abrir("ms-settings:", "");
        }
        "sis:archivos" => {
            cerrar();
            crate::inicio::abrir("{Personal}", &crate::con_app(|a| a.cfg.inicio.explorador.clone()).unwrap_or_default());
        }
        "sis:vantel" => {
            cerrar();
            if let Ok(exe) = std::env::current_exe() {
                crate::abrir(&exe.to_string_lossy(), "--configurar");
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

fn pintar() {
    crate::con_app(|app| {
        MENU.with(|m| {
            let Ok(mut g) = m.try_borrow_mut() else { return };
            let Some(x) = g.as_mut() else { return };
            dibujar(app, x);
        })
    });
}

/// Alto del contenido de la vista actual (para desplazarse con la rueda).
fn alto_contenido(m: &Menu) -> f32 {
    if !m.texto.trim().is_empty() {
        return 130.0 + m.resultados.len() as f32 * FILA_H + 3.0 * 36.0;
    }
    match m.vista {
        Vista::Inicio => {
            let suite = m.ancladas.iter().filter(|e| es_suite(&e.ruta)).count();
            let otras = m.ancladas.len() - suite;
            (if suite > 0 { 40.0 + SUITE_H + 18.0 } else { 0.0 }) + if dos_filas(crate::tema::t().refinado, suite) { FILA_SUITE } else { 0.0 } + 44.0 + otras.max(1).div_ceil(COLUMNAS) as f32 * BALDOSA_H + 56.0 + m.recientes.len().div_ceil(2) as f32 * RECIENTE_H
        }
        Vista::Todas => {
            let letras = m.apps.iter().map(|e| inicial(&e.nombre)).collect::<std::collections::BTreeSet<_>>().len();
            44.0 + m.apps.len() as f32 * FILA_H + letras as f32 * 34.0
        }
    }
}

fn inicial(s: &str) -> char {
    s.chars().next().map(|c| c.to_uppercase().next().unwrap_or(c)).filter(|c| c.is_alphabetic()).unwrap_or('#')
}

fn suave(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    1.0 - (1.0 - v).powi(3)
}

/// Herramientas de dibujo de una pasada.
struct Lienzo<'a> {
    dc: &'a ID2D1DeviceContext,
    dw: &'a windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    d: f32,
}

impl Lienzo<'_> {
    fn caja(&self, q: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F) {
        if let Ok(br) = render::pincel(self.dc, &c) {
            unsafe {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: rad * self.d, radiusY: rad * self.d }, &br);
            }
        }
    }
    fn borde(&self, q: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F, ancho: f32) {
        if let Ok(br) = render::pincel(self.dc, &c) {
            unsafe {
                self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: rad * self.d, radiusY: rad * self.d }, &br, ancho * self.d, None);
            }
        }
    }
    fn texto(&self, f: &Option<IDWriteTextFormat>, s: &str, q: D2D_RECT_F, c: D2D1_COLOR_F, al: DWRITE_TEXT_ALIGNMENT) {
        if let Some(f) = f {
            render::draw_text(self.dc, f, s, q, c, al);
        }
    }
    fn imagen(&self, bm: &ID2D1Bitmap1, q: D2D_RECT_F) {
        unsafe {
            self.dc.DrawBitmap(bm, Some(&q), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
    }
    fn medir(&self, f: &Option<IDWriteTextFormat>, s: &str) -> f32 {
        f.as_ref().map(|f| render::medir(self.dw, f, s)).unwrap_or(0.0)
    }
    /// El texto acortado con "…" para que quepa en `ancho` (asi no se encima con lo de al lado).
    fn cabe(&self, f: &Option<IDWriteTextFormat>, s: &str, ancho: f32) -> String {
        if self.medir(f, s) <= ancho {
            return s.to_string();
        }
        let mut v: Vec<char> = s.chars().collect();
        while !v.is_empty() {
            v.pop();
            let t: String = v.iter().collect::<String>().trim_end().to_string() + "…";
            if self.medir(f, &t) <= ancho {
                return t;
            }
        }
        "…".into()
    }
}

/// La suite en dos filas de seis, para que los nombres se lean enteros (Mapple).
fn dos_filas(refinado: bool, suite: usize) -> bool {
    refinado && suite > 7
}

fn dibujar(app: &mut crate::App, m: &mut Menu) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(m.hwnd, &mut rc);
    }
    let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
    if m.surface.is_none() {
        m.surface = Surface::new(&app.gpu, m.hwnd, w, h).ok();
    }
    let dc = {
        let Some(s) = m.surface.as_mut() else { return };
        if s.resize(w, h).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = m.dpi;
    let (wf, hf) = (w as f32, h as f32);
    let px = |v: f32| v * d;
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let b = &app.cfg.barra;
    let tinta = if crate::tema::colores_propios(tm.id) {
        let (r, g, bl) = crate::config::color(&b.color_texto);
        rgba(r, g, bl, 1.0)
    } else {
        tm.texto
    };
    let t = |a: f32| D2D1_COLOR_F { a: if tm.refinado && (0.4..tm.tenue).contains(&a) { tm.tenue } else { a }, ..tinta };
    let acento = tm.acento;
    // Letra sobre el acento.
    let blanco = if tm.refinado { crate::tema::sobre(acento) } else { rgba(1.0, 1.0, 1.0, 1.0) };
    let ac = |a: f32| D2D1_COLOR_F { a, ..acento };
    // Fondo en degradado vertical, con el color del tema.
    let (arriba_c, abajo_c) = if crate::tema::colores_propios(tm.id) {
        let (r, g, bl) = crate::config::color(&b.color);
        (rgba((r + 0.06).min(1.0), (g + 0.06).min(1.0), (bl + 0.07).min(1.0), 1.0), rgba(r, g, bl, 1.0))
    } else {
        // Siempre solido: que no se vea lo que hay detras del menu.
        (D2D1_COLOR_F { a: 1.0, ..tm.panel_arriba }, D2D1_COLOR_F { a: 1.0, ..tm.panel_abajo })
    };
    let fuente = crate::tema::letra(&b.estilo, &b.fuente);
    let ft = |tam: f32, negrita: bool| render::text_format(&app.gpu.dwrite, &fuente, px(tam), negrita).ok();
    let (f_busca, f_seccion, f_nombre, f_nombre_n, f_chico, f_grande, f_letra) = (ft(16.0, false), ft(13.0, true), ft(12.0, false), ft(13.0, true), ft(11.0, false), ft(19.0, true), ft(14.0, true));
    let f_ico = render::icon_format(&app.gpu, &app.cfg.iconos.estilo, px(17.0)).ok();
    let estilo = app.cfg.iconos.estilo.clone();
    let glifo = |k: &str| crate::iconos::glifo(&estilo, k).to_string();
    let l = Lienzo { dc: &dc, dw: &app.gpu.dwrite, d };
    let mut zonas: Vec<(String, D2D_RECT_F)> = Vec::new();
    let hover = m.hover.clone();
    let sobre = |k: &str| hover.as_deref() == Some(k);
    let buscando = !m.texto.trim().is_empty();

    // Iconos de lo visible (se piden una vez cada uno).
    let tam_icono = px(48.0) as i32;
    let mut pedir: Vec<String> = Vec::new();
    if buscando {
        pedir.extend(m.resultados.iter().take(20).filter(|e| matches!(e.clase, Clase::App | Clase::Archivo | Clase::Carpeta)).map(|e| e.ruta.clone()));
    } else if m.vista == Vista::Inicio {
        pedir.extend(m.ancladas.iter().filter(|e| !es_suite(&e.ruta)).map(|e| e.ruta.clone()));
        pedir.extend(m.recientes.iter().map(|e| e.0.ruta.clone()));
    } else {
        let primero = ((m.scroll / px(FILA_H)) as usize).saturating_sub(4);
        pedir.extend(m.apps.iter().skip(primero).take(18).map(|e| e.ruta.clone()));
    }
    // Los iconos se piden a Windows en un hilo aparte (y se precargan al arrancar Vantel): aqui
    // solo se convierten los pixeles ya listos en bitmaps, que es inmediato. Asi el menu nunca
    // espera, ni siquiera durante la animacion de apertura.
    let _ = tam_icono;
    let mut faltan = false;
    let mut pendientes = Vec::new();
    for r in pedir {
        if !m.iconos.contains_key(&r) {
            match precarga::tomar(&r) {
                Some(Some((w, h, px))) => {
                    let bm = render::bitmap_bgra(&dc, w, h, &px);
                    m.iconos.insert(r, bm);
                }
                Some(None) => {
                    m.iconos.insert(r, None);
                }
                None => {
                    pendientes.push(r);
                    faltan = true;
                }
            }
        }
    }
    precarga::pedir(pendientes, true);
    if faltan {
        unsafe {
            SetTimer(m.hwnd, TIMER_CARGA, 16, None);
        }
    }
    if m.iconos.len() > 800 {
        m.iconos.clear();
    }
    let iconos = &m.iconos;
    let icono = |q: D2D_RECT_F, e: &Entrada| match (e.clase, iconos.get(&e.ruta)) {
        _ if es_suite(&e.ruta) && dibujar_icono_suite(&dc, &e.ruta, q) => {}
        _ if es_suite(&e.ruta) => {
            l.caja(q, 12.0, ac(0.95));
            l.caja(rect(q.left, q.top, q.right, (q.top + q.bottom) / 2.0), 12.0, rgba(1.0, 1.0, 1.0, 0.10));
            if let Ok(f) = render::icon_format(&app.gpu, &app.cfg.iconos.estilo, (q.bottom - q.top) * 0.46) {
                render::draw_icono(&dc, &app.gpu.dwrite, &f, &glifo(icono_suite(&e.ruta)), q, rgba(1.0, 1.0, 1.0, 0.97));
            }
        }
        (_, Some(Some(bm))) => l.imagen(bm, q),
        (Clase::Ajuste, _) => {
            l.caja(q, 10.0, ac(0.22));
            if let Some(f) = &f_ico {
                render::draw_icono(&dc, &app.gpu.dwrite, f, &glifo("ajustes"), q, acento);
            }
        }
        (Clase::Calculo, _) => {
            l.caja(q, 10.0, ac(0.22));
            l.texto(&f_nombre_n, "=", q, acento, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        (Clase::Mas, _) => {
            l.caja(q, 10.0, ac(0.22));
            if let Some(f) = &f_ico {
                render::draw_icono(&dc, &app.gpu.dwrite, f, &glifo(crate::buscar_mas::simbolo(&e.ruta)), q, acento);
            }
        }
        (Clase::Web, _) => {
            l.caja(q, 10.0, t(0.1));
            if let Some(f) = &f_ico {
                render::draw_icono(&dc, &app.gpu.dwrite, f, &glifo("red"), q, t(0.85));
            }
        }
        _ => {
            l.caja(q, 10.0, ac(0.30));
            let ini = inicial(&e.nombre).to_string();
            l.texto(&f_nombre_n, &ini, q, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    };

    // Animacion de apertura: sube un poco y aparece.
    let p = suave(m.abierto_en.elapsed().as_secs_f32() / APERTURA_S);
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let capa = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect(-10000.0, -10000.0, 10000.0, 10000.0),
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
            opacity: p,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&capa, None::<&ID2D1Layer>);
        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: (1.0 - p) * px(18.0) });

        // Fondo
        let radio = (16.0 * tm.radio).clamp(6.0, 24.0);
        let todo = rect(0.0, 0.0, wf, hf);
        let mut pintado = false;
        if let Ok(rt) = dc.cast::<ID2D1RenderTarget>() {
            let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: arriba_c }, D2D1_GRADIENT_STOP { position: 1.0, color: abajo_c }];
            if let Ok(col) = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: hf } };
                if let Ok(br) = rt.CreateLinearGradientBrush(&props, None, &col) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: todo, radiusX: px(radio), radiusY: px(radio) }, &br);
                    pintado = true;
                }
            }
        }
        if !pintado {
            l.caja(todo, radio, abajo_c);
        }
        l.borde(rect(0.5, 0.5, wf - 0.5, hf - 0.5), radio, t(0.10), 1.0);

        // Saludo y fecha.
        {
            let st = windows::Win32::System::SystemInformation::GetLocalTime();
            let saludo = match st.wHour {
                5..=11 => crate::i18n::tr("Buenos días"),
                12..=19 => crate::i18n::tr("Buenas tardes"),
                _ => crate::i18n::tr("Buenas noches"),
            };
            let usuario = std::env::var("USERNAME").unwrap_or_default();
            l.texto(&f_grande, &format!("{saludo}, {usuario}"), rect(px(M + 4.0), px(22.0), wf - px(M + 220.0), px(54.0)), t(0.96), DWRITE_TEXT_ALIGNMENT_LEADING);
            let dia = crate::i18n::fecha_larga((st.wDayOfWeek as usize + 6) % 7, st.wDay as u32, st.wMonth as usize - 1, st.wYear as i32);
            l.texto(&f_chico, &dia, rect(px(M + 4.0), px(52.0), wf - px(M), px(70.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            let hora = format!("{:02}:{:02}", st.wHour, st.wMinute);
            l.texto(&f_grande, &hora, rect(wf - px(M + 200.0), px(22.0), wf - px(M + 4.0), px(54.0)), t(0.85), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
        // Buscador en pildora; el borde toma el color del tema al escribir.
        let caja = rect(px(M), px(80.0), wf - px(M), px(80.0 + 50.0));
        l.caja(caja, 25.0, t(0.07));
        l.borde(caja, 25.0, if buscando { ac(0.85) } else { t(0.12) }, if buscando { 1.5 } else { 1.0 });
        if let Ok(br) = render::pincel(&dc, &t(0.55)) {
            let (cx, cy) = (caja.left + px(26.0), (caja.top + caja.bottom) / 2.0 - px(1.5));
            let r = px(7.0);
            dc.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &br, px(1.8), None);
            dc.DrawLine(D2D_POINT_2F { x: cx + r * 0.7, y: cy + r * 0.7 }, D2D_POINT_2F { x: cx + r * 1.5, y: cy + r * 1.5 }, &br, px(1.8), None);
        }
        let zona_txt = rect(caja.left + px(50.0), caja.top, caja.right - px(20.0), caja.bottom);
        if m.texto.is_empty() {
            l.texto(&f_busca, crate::i18n::tr("Busca apps, ajustes y archivos"), rect(zona_txt.left + px(5.0), zona_txt.top, zona_txt.right, zona_txt.bottom), t(0.42), DWRITE_TEXT_ALIGNMENT_LEADING);
        } else {
            l.texto(&f_busca, &m.texto, zona_txt, t(0.96), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if m.cursor {
            let cx = zona_txt.left + if m.texto.is_empty() { 0.0 } else { l.medir(&f_busca, &m.texto) } + px(1.0);
            l.caja(rect(cx, caja.top + px(15.0), cx + px(1.6), caja.bottom - px(15.0)), 0.8, acento);
        }

        // Contenido con desplazamiento
        let area = rect(px(M), px(ARRIBA), wf - px(M), hf - px(PIE) - px(6.0));
        let aw = area.right - area.left;
        let _ = dc.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let mut y = area.top - m.scroll;
        let encabezado = |y: f32, titulo: &str, boton: Option<(&str, &str)>, zonas: &mut Vec<(String, D2D_RECT_F)>| {
            l.texto(&f_seccion, titulo, rect(area.left + px(4.0), y, area.right - px(160.0), y + px(32.0)), t(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
            if let Some((k, txt)) = boton {
                let tw = l.medir(&f_nombre, txt) + px(28.0);
                let q = rect(area.right - tw, y + px(2.0), area.right, y + px(30.0));
                l.caja(q, 14.0, if sobre(k) { t(0.16) } else { t(0.08) });
                l.texto(&f_nombre, txt, q, t(0.88), DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((k.to_string(), q));
            }
        };
        if buscando {
            if m.resultados.is_empty() {
                l.texto(&f_nombre_n, crate::i18n::tr("Sin resultados"), rect(area.left, y + px(30.0), area.right, y + px(54.0)), t(0.7), DWRITE_TEXT_ALIGNMENT_CENTER);
                l.texto(&f_chico, crate::i18n::tr("Prueba con otra palabra o revisa cómo está escrita."), rect(area.left, y + px(56.0), area.right, y + px(76.0)), t(0.45), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            // Mejor coincidencia en grande.
            if let Some(e) = m.resultados.first() {
                let q = rect(area.left, y, area.right, y + px(104.0));
                l.caja(q, 16.0, if m.sel == 0 { ac(0.20) } else { t(0.06) });
                l.borde(q, 16.0, if m.sel == 0 { ac(0.55) } else { t(0.08) }, 1.0);
                l.texto(&f_chico, crate::i18n::tr("MEJOR COINCIDENCIA"), rect(q.left + px(18.0), q.top + px(8.0), q.right, q.top + px(30.0)), ac(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                let iq = rect(q.left + px(18.0), q.top + px(36.0), q.left + px(18.0 + 52.0), q.top + px(36.0 + 52.0));
                icono(iq, e);
                let ancho_t = q.right - px(230.0) - (iq.right + px(16.0));
                l.texto(&f_grande, &l.cabe(&f_grande, &e.nombre, ancho_t), rect(iq.right + px(16.0), iq.top, q.right - px(230.0), iq.top + px(30.0)), t(0.97), DWRITE_TEXT_ALIGNMENT_LEADING);
                let det = match e.clase {
                    Clase::App => "App".to_string(),
                    Clase::Ajuste => crate::i18n::tr("Ajuste de Windows").to_string(),
                    Clase::Carpeta => crate::i18n::fmt("Carpeta · {}", &[&e.detalle]),
                    Clase::Archivo => e.detalle.clone(),
                    Clase::Calculo => crate::i18n::fmt("{} · Enter para copiar el resultado", &[&e.detalle]),
                    Clase::Web | Clase::Mas => e.detalle.clone(),
                };
                l.texto(&f_chico, &l.cabe(&f_chico, &det, ancho_t), rect(iq.right + px(16.0), iq.top + px(30.0), q.right - px(230.0), iq.bottom), t(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                let mut bx = q.right - px(18.0);
                let mut boton = |k: &str, txt: &str, principal: bool, zonas: &mut Vec<(String, D2D_RECT_F)>| {
                    let tw = l.medir(&f_nombre_n, txt) + px(30.0);
                    let r = rect(bx - tw, q.top + px(46.0), bx, q.top + px(80.0));
                    l.caja(r, 17.0, if principal { ac(if sobre(k) { 1.0 } else { 0.85 }) } else if sobre(k) { t(0.16) } else { t(0.09) });
                    l.texto(&f_nombre_n, txt, r, if principal { blanco } else { t(0.9) }, DWRITE_TEXT_ALIGNMENT_CENTER);
                    zonas.push((k.to_string(), r));
                    bx = r.left - px(8.0);
                };
                boton("res:0", match e.clase {
                    Clase::Calculo => crate::i18n::tr("Copiar"),
                    Clase::Web => crate::i18n::tr("Buscar"),
                    _ => crate::i18n::tr("Abrir"),
                }, true, &mut zonas);
                if matches!(e.clase, Clase::Archivo | Clase::Carpeta) {
                    boton("ubicacion:0", crate::i18n::tr("Abrir ubicación"), false, &mut zonas);
                }
                zonas.push(("res:0".to_string(), q));
                y += px(118.0);
            }
            // El resto, agrupado.
            let grupos: [(&str, &dyn Fn(Clase) -> bool); 5] = [
                (crate::i18n::tr("Apps"), &|c: Clase| c == Clase::App),
                (crate::i18n::tr("Ventanas, acciones y lo tuyo"), &|c: Clase| c == Clase::Mas),
                (crate::i18n::tr("Ajustes"), &|c: Clase| c == Clase::Ajuste),
                (crate::i18n::tr("Archivos y carpetas"), &|c: Clase| matches!(c, Clase::Archivo | Clase::Carpeta)),
                (crate::i18n::tr("En la web"), &|c: Clase| c == Clase::Web),
            ];
            for (titulo, es) in grupos {
                let idx: Vec<usize> = (1..m.resultados.len()).filter(|&i| es(m.resultados[i].clase)).collect();
                if idx.is_empty() {
                    continue;
                }
                encabezado(y, titulo, None, &mut zonas);
                y += px(34.0);
                for i in idx {
                    let e = &m.resultados[i];
                    let q = rect(area.left, y, area.right, y + px(FILA_H - 4.0));
                    y += px(FILA_H);
                    if q.top > area.bottom || q.bottom < area.top {
                        continue;
                    }
                    let k = format!("res:{i}");
                    if i == m.sel {
                        l.caja(q, 12.0, ac(0.22));
                    } else if sobre(&k) {
                        l.caja(q, 12.0, t(0.07));
                    }
                    let iq = rect(q.left + px(12.0), q.top + px(7.0), q.left + px(12.0 + 30.0), q.top + px(37.0));
                    icono(iq, e);
                    let ancho_t = q.right - px(12.0) - (iq.right + px(14.0));
                    l.texto(&f_nombre_n, &l.cabe(&f_nombre_n, &e.nombre, ancho_t), rect(iq.right + px(14.0), q.top + px(3.0), q.right - px(12.0), q.top + px(23.0)), t(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                    let det = match e.clase {
                        Clase::App => "App".to_string(),
                        Clase::Ajuste => crate::i18n::tr("Ajuste de Windows").to_string(),
                        _ => e.detalle.clone(),
                    };
                    l.texto(&f_chico, &l.cabe(&f_chico, &det, ancho_t), rect(iq.right + px(14.0), q.top + px(23.0), q.right - px(12.0), q.bottom - px(3.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                    zonas.push((k, q));
                }
                y += px(8.0);
            }
        } else if m.vista == Vista::Inicio {
            let bw = aw / COLUMNAS as f32;
            let suite: Vec<usize> = (0..m.ancladas.len()).filter(|&i| es_suite(&m.ancladas[i].ruta)).collect();
            let otras: Vec<usize> = (0..m.ancladas.len()).filter(|&i| !es_suite(&m.ancladas[i].ruta)).collect();
            // Suite de Vantel: una franja destacada con el color del tema.
            if !suite.is_empty() {
                encabezado(y, "Vantel", Some(("ver:todas", crate::i18n::tr("Todas las apps  ›"))), &mut zonas);
                y += px(40.0);
                let dos = dos_filas(tm.refinado, suite.len());
                let alto = if dos { SUITE_H + FILA_SUITE } else { SUITE_H };
                let franja = rect(area.left, y, area.right, y + px(alto));
                l.caja(franja, 18.0, tm.tarjeta.unwrap_or(t(0.045)));
                l.borde(franja, 18.0, t(0.08), 1.0);
                let sw = (aw - px(12.0)) / if dos { 6.0 } else { suite.len().max(COLUMNAS) as f32 };
                for (n, &i) in suite.iter().enumerate() {
                    let e = &m.ancladas[i];
                    let (n, arriba) = if dos { (n % 6, franja.top + px(6.0) + (n / 6) as f32 * px(FILA_SUITE)) } else { (n, franja.top + px(6.0)) };
                    let q = rect(franja.left + px(6.0) + n as f32 * sw + px(3.0), arriba, franja.left + px(6.0) + (n + 1) as f32 * sw - px(3.0), arriba + px(SUITE_H - 12.0));
                    let k = format!("anc:{i}");
                    if sobre(&k) {
                        l.caja(q, 14.0, t(0.09));
                    }
                    let lado = px(52.0);
                    let iq = rect((q.left + q.right - lado) / 2.0, q.top + px(10.0), (q.left + q.right + lado) / 2.0, q.top + px(10.0) + lado);
                    icono(iq, e);
                    l.texto(&f_nombre_n, // La franja ya se titula «Vantel»: basta la segunda palabra, que cabe entera.
                        &l.cabe(&f_nombre_n, e.nombre.strip_prefix("Vantel ").unwrap_or(&e.nombre), q.right - q.left - px(8.0)), rect(q.left + px(2.0), iq.bottom + px(8.0), q.right - px(2.0), iq.bottom + px(30.0)), t(0.94), DWRITE_TEXT_ALIGNMENT_CENTER);
                    zonas.push((k, q));
                }
                y += px(alto) + px(18.0);
            }
            // Ancladas (las demas), en tarjetas.
            encabezado(y, crate::i18n::tr("Ancladas"), if suite.is_empty() { Some(("ver:todas", crate::i18n::tr("Todas las apps  ›"))) } else { None }, &mut zonas);
            y += px(40.0);
            if otras.is_empty() {
                l.texto(&f_chico, crate::i18n::tr("Clic derecho en una app de «Todas las apps» para anclarla aquí."), rect(area.left + px(4.0), y, area.right, y + px(20.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += px(30.0);
            }
            for (n, &i) in otras.iter().enumerate() {
                let e = &m.ancladas[i];
                let (col, fila) = (n % COLUMNAS, n / COLUMNAS);
                let q = rect(area.left + col as f32 * bw + px(4.0), y + fila as f32 * px(BALDOSA_H), area.left + (col + 1) as f32 * bw - px(4.0), y + fila as f32 * px(BALDOSA_H) + px(BALDOSA_H - 10.0));
                let k = format!("anc:{i}");
                l.caja(q, 16.0, if sobre(&k) { t(0.11) } else { t(0.045) });
                let lado = px(44.0);
                let iq = rect((q.left + q.right - lado) / 2.0, q.top + px(12.0), (q.left + q.right + lado) / 2.0, q.top + px(12.0) + lado);
                icono(iq, e);
                l.texto(&f_nombre, &l.cabe(&f_nombre, &e.nombre, q.right - q.left - px(12.0)), rect(q.left + px(4.0), iq.bottom + px(6.0), q.right - px(4.0), iq.bottom + px(28.0)), t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((k, q));
            }
            y += otras.len().div_ceil(COLUMNAS) as f32 * px(BALDOSA_H) + px(14.0);
            // Recientes
            encabezado(y, crate::i18n::tr("Recientes"), None, &mut zonas);
            y += px(40.0);
            if m.recientes.is_empty() {
                l.texto(&f_chico, crate::i18n::tr("Los archivos que abras van a aparecer aquí."), rect(area.left + px(4.0), y, area.right, y + px(20.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let cw = aw / 2.0;
            for (i, (e, cuando)) in m.recientes.iter().enumerate() {
                let (col, fila) = (i % 2, i / 2);
                let q = rect(area.left + col as f32 * cw + px(2.0), y + fila as f32 * px(RECIENTE_H), area.left + (col + 1) as f32 * cw - px(6.0), y + fila as f32 * px(RECIENTE_H) + px(RECIENTE_H - 6.0));
                let k = format!("rec:{i}");
                l.caja(q, 12.0, if sobre(&k) { t(0.10) } else { t(0.035) });
                let iq = rect(q.left + px(10.0), q.top + px(10.0), q.left + px(42.0), q.top + px(42.0));
                icono(iq, e);
                let ancho_t = q.right - px(10.0) - (iq.right + px(12.0));
                l.texto(&f_nombre_n, &l.cabe(&f_nombre_n, &e.nombre, ancho_t), rect(iq.right + px(12.0), q.top + px(6.0), q.right - px(10.0), q.top + px(26.0)), t(0.94), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&f_chico, cuando, rect(iq.right + px(12.0), q.top + px(26.0), q.right - px(10.0), q.bottom - px(6.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((k, q));
            }
        } else {
            // Todas las apps, con su letra.
            encabezado(y, crate::i18n::tr("Todas las apps"), Some(("ver:inicio", crate::i18n::tr("‹  Volver"))), &mut zonas);
            y += px(44.0);
            if m.apps.is_empty() {
                l.texto(&f_nombre, crate::i18n::tr("Cargando tus apps…"), rect(area.left + px(4.0), y, area.right, y + px(22.0)), t(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let mut letra = ' ';
            for (i, e) in m.apps.iter().enumerate() {
                let c = inicial(&e.nombre);
                if c != letra {
                    letra = c;
                    if y + px(34.0) > area.top && y < area.bottom {
                        let q = rect(area.left + px(8.0), y + px(4.0), area.left + px(36.0), y + px(30.0));
                        l.caja(q, 8.0, ac(0.18));
                        l.texto(&f_letra, &c.to_string(), q, acento, DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                    y += px(34.0);
                }
                let q = rect(area.left, y, area.right, y + px(FILA_H - 4.0));
                y += px(FILA_H);
                if q.top > area.bottom || q.bottom < area.top {
                    continue;
                }
                let k = format!("app:{i}");
                if sobre(&k) {
                    l.caja(q, 12.0, t(0.08));
                }
                let iq = rect(q.left + px(12.0), q.top + px(7.0), q.left + px(42.0), q.top + px(37.0));
                icono(iq, e);
                l.texto(&f_nombre_n, &l.cabe(&f_nombre_n, &e.nombre, q.right - iq.right - px(28.0)), rect(iq.right + px(14.0), q.top, q.right - px(12.0), q.bottom), t(0.94), DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((k, q));
            }
        }
        let _ = dc.PopAxisAlignedClip();

        // Franja de abajo: usuario, accesos rapidos y energia.
        let pie = rect(0.0, hf - px(PIE), wf, hf);
        l.caja(rect(pie.left + 1.0, pie.top, pie.right - 1.0, pie.bottom - 1.0), radio, t(0.05));
        l.caja(rect(pie.left + 1.0, pie.top, pie.right - 1.0, pie.top + 1.0), 0.0, t(0.10));
        let usuario = std::env::var("USERNAME").unwrap_or_default();
        let av = rect(px(M), pie.top + px(PIE / 2.0 - 18.0), px(M + 36.0), pie.top + px(PIE / 2.0 + 18.0));
        if let Ok(br) = render::pincel(&dc, &ac(0.9)) {
            dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: (av.left + av.right) / 2.0, y: (av.top + av.bottom) / 2.0 }, radiusX: px(18.0), radiusY: px(18.0) }, &br);
        }
        l.texto(&f_letra, &inicial(&usuario).to_string(), av, blanco, DWRITE_TEXT_ALIGNMENT_CENTER);
        let (napps, nar, indexando, contados) = indice::estado();
        let estado = if buscando && indexando {
            crate::i18n::fmt("Buscando en tus archivos… {} revisados", &[&miles(contados)])
        } else if buscando {
            crate::i18n::fmt("{} apps · {} archivos", &[&miles(napps), &miles(nar)])
        } else {
            String::new()
        };
        if estado.is_empty() {
            l.texto(&f_nombre_n, &usuario, rect(av.right + px(12.0), av.top, wf / 2.0, av.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
        } else {
            l.texto(&f_nombre_n, &usuario, rect(av.right + px(12.0), av.top - px(2.0), wf / 2.0, av.top + px(18.0)), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.texto(&f_chico, &estado, rect(av.right + px(12.0), av.top + px(18.0), wf / 2.0 + px(80.0), av.bottom + px(2.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let botones: [(&str, &str, &str); 5] = [
            ("sis:activo", "sol", crate::i18n::tr("Mantener activo")),
            ("sis:vantel", "estrella", crate::i18n::tr("Vantel Ajustes")),
            ("sis:ajustes", "ajustes", crate::i18n::tr("Configuración")),
            ("sis:archivos", "carpeta", crate::i18n::tr("Archivos")),
            ("energia", "apagar", crate::i18n::tr("Energía")),
        ];
        let lado = px(40.0);
        let mut x = wf - px(M) - botones.len() as f32 * (lado + px(6.0)) + px(6.0);
        let mut aviso: Option<String> = None;
        for (k, ico, nombre) in botones {
            let q = rect(x, pie.top + px(PIE / 2.0) - lado / 2.0, x + lado, pie.top + px(PIE / 2.0) + lado / 2.0);
            let activo = (k == "sis:activo" && crate::mantener_activo()) || (k == "energia" && m.energia);
            if activo {
                l.caja(q, 12.0, ac(0.45));
            } else if sobre(k) {
                l.caja(q, 12.0, t(0.10));
            }
            if let Some(f) = &f_ico {
                render::draw_icono(&dc, &app.gpu.dwrite, f, &glifo(ico), q, t(0.88));
            }
            if sobre(k) {
                aviso = Some(if k == "sis:activo" { crate::i18n::fmt("Mantener activo: {}", &[&if crate::mantener_activo() { "encendido" } else { "apagado" }]) } else { nombre.to_string() });
            }
            zonas.push((k.to_string(), q));
            x += lado + px(6.0);
        }
        if let Some(a) = aviso {
            let ancho = l.medir(&f_chico, &a) + px(20.0);
            let q = rect(wf - px(M) - ancho, pie.top - px(30.0), wf - px(M), pie.top - px(6.0));
            l.caja(q, 12.0, rgba(0.0, 0.0, 0.0, 0.6));
            l.texto(&f_chico, &a, q, rgba(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        }

        // Menu de energia, sobre el boton.
        if m.energia {
            // Apagado con temporizador (el mismo de la barra superior): si ya hay uno, se puede cancelar.
            let programado = crate::con_app(|a| a.apagado_en.as_ref().map(|x| x.1.clone())).flatten();
            let mut opciones: Vec<(&str, &str, String)> = vec![
                ("ener:bloquear", "candado", crate::i18n::tr("Bloquear").into()),
                ("ener:suspender", "luna", crate::i18n::tr("Suspender").into()),
                ("ener:salir", "salir", crate::i18n::tr("Cerrar sesión").into()),
                ("ener:reiniciar", "reiniciar", crate::i18n::tr("Reiniciar").into()),
                ("ener:apagar", "apagar", crate::i18n::tr("Apagar").into()),
            ];
            match &programado {
                Some(hora) => opciones.push(("ener:cancelar", "reloj_arena", crate::i18n::fmt("Cancelar apagado de las {}", &[hora]))),
                None => {
                    opciones.push(("ener:t30", "reloj_arena", crate::i18n::tr("Apagar en 30 minutos").into()));
                    opciones.push(("ener:t60", "reloj_arena", crate::i18n::tr("Apagar en 1 hora").into()));
                    opciones.push(("ener:t120", "reloj_arena", crate::i18n::tr("Apagar en 2 horas").into()));
                }
            }
            let (ow, oh) = (px(250.0), px(42.0));
            let caja_e = rect(wf - px(M) - ow, pie.top - px(12.0) - oh * opciones.len() as f32 - px(16.0), wf - px(M), pie.top - px(12.0));
            l.caja(rect(caja_e.left, caja_e.top + px(4.0), caja_e.right, caja_e.bottom + px(4.0)), 16.0, rgba(0.0, 0.0, 0.0, 0.25));
            l.caja(caja_e, 16.0, abajo_c);
            l.borde(caja_e, 16.0, t(0.12), 1.0);
            let mut y = caja_e.top + px(8.0);
            for (i, (k, ico, nombre)) in opciones.iter().enumerate() {
                let (k, ico) = (*k, *ico);
                // Linea antes del temporizador
                if i == 5 {
                    l.caja(rect(caja_e.left + px(14.0), y + px(2.0), caja_e.right - px(14.0), y + px(3.0)), 0.0, t(0.10));
                }
                let q = rect(caja_e.left + px(8.0), y, caja_e.right - px(8.0), y + oh);
                let conf = m.confirmar.as_deref() == Some(k);
                if conf {
                    l.caja(q, 10.0, rgba(0.9, 0.3, 0.3, 0.5));
                } else if sobre(k) {
                    l.caja(q, 10.0, t(0.09));
                }
                if let Some(f) = &f_ico {
                    render::draw_icono(&dc, &app.gpu.dwrite, f, &glifo(ico), rect(q.left + px(8.0), q.top, q.left + px(38.0), q.bottom), t(0.85));
                }
                let txt = if conf { crate::i18n::fmt("Clic de nuevo para {}", &[&nombre.to_lowercase()]) } else { nombre.to_string() };
                l.texto(&f_nombre_n, &txt, rect(q.left + px(46.0), q.top, q.right - px(8.0), q.bottom), t(0.93), DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((k.to_string(), q));
                y += oh;
            }
        }
        let _ = DWRITE_TEXT_ALIGNMENT_TRAILING;

        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        dc.PopLayer();
        let _ = dc.EndDraw(None, None);
    }
    crate::lector::cuadro(m.hwnd, || {
        use crate::lector::Tipo;
        let buscando = !m.texto.trim().is_empty();
        crate::lector::de_zonas(&zonas, |k| {
            let i = k.strip_prefix("res:").and_then(|i| i.parse::<usize>().ok());
            Some(match i {
                Some(i) => (m.resultados.get(i).map(|e| if e.detalle.is_empty() { e.nombre.clone() } else { format!("{}, {}", e.nombre, e.detalle) }).unwrap_or_default(), Tipo::Opcion, buscando && i == m.sel),
                None => (String::new(), Tipo::Boton, false),
            })
        })
    });
    m.zonas = zonas;
    m.area = rect(px(M), px(ARRIBA), wf - px(M), hf - px(PIE) - px(6.0));
    if let Some(s) = m.surface.as_ref() {
        let _ = s.present();
    }
}

fn recortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

fn miles(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Ventana
// ---------------------------------------------------------------------------------------------

fn zona_en(x: f32, y: f32) -> Option<String> {
    con_menu(|m| {
        // Con el menu de energia abierto, sus opciones van primero (estan encima).
        // Lo que se desplaza solo cuenta dentro de su zona (no debajo del buscador ni del pie).
        let a = m.area;
        let en_area = x >= a.left && x <= a.right && y >= a.top && y <= a.bottom;
        let desplazable = |k: &str| ["anc:", "rec:", "app:", "res:", "ubicacion:", "ver:"].iter().any(|p| k.starts_with(p));
        let mut it = m.zonas.iter().filter(|(k, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom && (en_area || !desplazable(k)));
        if m.energia {
            if let Some((k, _)) = m.zonas.iter().find(|(k, r)| k.starts_with("ener:") && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
                return Some(k.clone());
            }
        }
        // Los botones (agregados antes que su tarjeta) tienen prioridad sobre la tarjeta.
        it.next().map(|(k, _)| k.clone())
    })
    .flatten()
}

fn alto_visible(m: &Menu) -> f32 {
    (ALTO - ARRIBA - PIE - 6.0) * m.dpi
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
    let punto = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_ACTIVATE => {
            // Al hacer clic fuera (o cambiar de ventana) el menu se cierra.
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            cerrar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let listo = con_menu(|m| m.abierto_en.elapsed().as_secs_f32() >= APERTURA_S).unwrap_or(true);
            pintar();
            if listo {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CARGA => {
            let _ = KillTimer(hwnd, TIMER_CARGA);
            // Se vuelve a pintar solo si llego algo nuevo.
            if precarga::hay_nuevos() {
                pintar();
            } else {
                SetTimer(hwnd, TIMER_CARGA, 30, None);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            con_menu(|m| m.cursor = !m.cursor);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_INDICE => {
            // Mientras esta abierto: lo que se instala o desinstala se muestra al momento, y los
            // resultados siguen al indice mientras se arma.
            indice::refrescar_apps();
            let version = indice::version();
            let (_, _, indexando, _) = indice::estado();
            let cambio = con_menu(|m| {
                if m.version == version {
                    return false;
                }
                m.version = version;
                m.apps = indice::apps();
                m.ancladas = ancladas(&m.apps);
                true
            })
            .unwrap_or(false);
            if (indexando || cambio) && con_menu(|m| !m.texto.trim().is_empty()).unwrap_or(false) {
                let sel = con_menu(|m| m.sel).unwrap_or(0);
                con_menu(|m| m.resultados = indice::buscar(&m.texto, 40));
                con_menu(|m| m.sel = sel.min(m.resultados.len().saturating_sub(1)));
            }
            pintar();
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let cambio = con_menu(|m| {
                m.cursor = true;
                match c {
                    8 => m.texto.pop().is_some(),
                    // Ctrl+Retroceso: borra la ultima palabra.
                    127 => {
                        let t = m.texto.trim_end().to_string();
                        m.texto = t.rsplit_once(' ').map(|x| format!("{} ", x.0)).unwrap_or_default();
                        true
                    }
                    13 | 27 | 9 => false,
                    c if c >= 32 => match char::from_u32(c) {
                        Some(ch) => {
                            m.texto.push(ch);
                            true
                        }
                        None => false,
                    },
                    _ => false,
                }
            })
            .unwrap_or(false);
            if cambio {
                buscar();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            match vk {
                VK_ESCAPE => {
                    // Esc: primero cierra el menu de energia, despues borra la busqueda, despues cierra.
                    let paso = con_menu(|m| {
                        if m.energia {
                            m.energia = false;
                            1
                        } else if !m.texto.is_empty() {
                            m.texto.clear();
                            2
                        } else if m.vista == Vista::Todas {
                            m.vista = Vista::Inicio;
                            m.scroll = 0.0;
                            1
                        } else {
                            0
                        }
                    })
                    .unwrap_or(0);
                    match paso {
                        0 => cerrar(),
                        2 => buscar(),
                        _ => pintar(),
                    }
                }
                VK_RETURN => {
                    let e = con_menu(|m| m.resultados.get(m.sel).cloned()).flatten();
                    if let Some(e) = e {
                        abrir_entrada(&e, ctrl);
                    }
                }
                VK_DOWN | VK_UP => {
                    con_menu(|m| {
                        let n = m.resultados.len();
                        if n > 0 {
                            m.sel = if vk == VK_DOWN { (m.sel + 1).min(n - 1) } else { m.sel.saturating_sub(1) };
                            // Que la fila elegida quede a la vista (aproximado: la primera es la tarjeta grande).
                            let fila = FILA_H * m.dpi;
                            let top = if m.sel == 0 { 0.0 } else { 118.0 * m.dpi + 34.0 * m.dpi + (m.sel - 1) as f32 * fila };
                            let vista = alto_visible(m);
                            if top < m.scroll {
                                m.scroll = top;
                            } else if top + fila > m.scroll + vista {
                                m.scroll = top + fila - vista;
                            }
                        }
                    });
                    pintar();
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            con_menu(|m| {
                let max = (alto_contenido(m) * m.dpi - alto_visible(m)).max(0.0);
                m.scroll = (m.scroll - delta * 96.0 * m.dpi).clamp(0.0, max);
            });
            pintar();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let z = zona_en(x, y);
            let cambio = con_menu(|m| {
                if let Some(i) = z.as_deref().and_then(|k| k.strip_prefix("res:")).and_then(|s| s.parse::<usize>().ok()) {
                    m.sel = i;
                }
                std::mem::replace(&mut m.hover, z.clone()) != z
            })
            .unwrap_or(false);
            if cambio {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto();
            match zona_en(x, y) {
                Some(z) => clic(&z),
                None => {
                    con_menu(|m| {
                        m.confirmar = None;
                        m.energia = false;
                    });
                    pintar();
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // Clic derecho: menu con Abrir, Anclar a Inicio o Quitar de Ancladas, y Anclar al dock.
            let (x, y) = punto();
            if let Some(z) = zona_en(x, y) {
                menu_contextual(hwnd, &z);
            }
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Iconos del menu Inicio cargados en segundo plano.
///
/// Un hilo le pide a Windows el icono de cada app (con COM, fuera del hilo de la ventana) y
/// guarda los pixeles. Al arrancar Vantel se precargan las ancladas, los recientes y todas
/// las apps, asi al apretar la tecla Windows ya estan listos.
pub mod precarga {
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex, OnceLock};

    type Px = Option<(u32, u32, Vec<u8>)>;
    /// Lado en pixeles de los iconos (alcanza para 48 puntos al 200 %).
    const TAM: i32 = 96;

    struct Estado {
        listos: HashMap<String, Px>,
        cola: VecDeque<String>,
    }

    fn estado() -> &'static (Mutex<Estado>, Condvar) {
        static E: OnceLock<(Mutex<Estado>, Condvar)> = OnceLock::new();
        E.get_or_init(|| {
            for _ in 0..3 {
                std::thread::spawn(trabajar);
            }
            (Mutex::new(Estado { listos: HashMap::new(), cola: VecDeque::new() }), Condvar::new())
        })
    }

    static NUEVOS: AtomicBool = AtomicBool::new(false);

    /// ¿Llego algun icono desde la ultima vez que se pregunto?
    pub fn hay_nuevos() -> bool {
        NUEVOS.swap(false, Ordering::Relaxed)
    }

    /// Pixeles de un icono si ya esta (Some(None) = no tiene icono).
    pub fn tomar(ruta: &str) -> Option<Px> {
        estado().0.lock().ok()?.listos.get(ruta).cloned()
    }

    /// Pide iconos. `primero`: van adelante de la cola (es lo que se esta viendo).
    pub fn pedir(rutas: Vec<String>, primero: bool) {
        if rutas.is_empty() {
            return;
        }
        let (m, cv) = estado();
        if let Ok(mut e) = m.lock() {
            for r in rutas {
                if e.listos.contains_key(&r) {
                    continue;
                }
                if primero {
                    e.cola.retain(|x| x != &r);
                    e.cola.push_front(r);
                } else if !e.cola.contains(&r) {
                    e.cola.push_back(r);
                }
            }
            cv.notify_one();
        }
    }

    /// Precarga al arrancar: espera a que el indice tenga las apps y pide todas.
    pub fn iniciar() {
        // La configuracion solo se lee en este hilo (el de la app); lo demas, en otro.
        let mut primero: Vec<String> = crate::con_app(|a| {
            a.cfg.inicio.ancladas.iter().map(|x| x.ruta.clone()).chain(a.cfg.barra_tareas.anclados.iter().filter(|x| x.tipo == "app" && !x.ruta.is_empty()).map(|x| x.ruta.clone())).collect()
        })
        .unwrap_or_default();
        std::thread::spawn(move || {
            primero.extend(super::recientes().into_iter().map(|e| e.0.ruta));
            pedir(primero, false);
            for _ in 0..40 {
                let apps = crate::indice::apps();
                if !apps.is_empty() {
                    // Primero las que el menu muestra ancladas (mismo calculo que el menu).
                    pedir(apps.into_iter().map(|e| e.ruta).collect(), false);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
    }

    fn trabajar() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        loop {
            let r = {
                let (m, cv) = estado();
                let mut e = m.lock().unwrap();
                while e.cola.is_empty() {
                    e = cv.wait(e).unwrap();
                }
                e.cola.pop_front().unwrap()
            };
            let px = crate::explorador::iconos::icono_app(&r, TAM);
            if let Ok(mut e) = estado().0.lock() {
                e.listos.insert(r, px);
            }
            NUEVOS.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con menos alto que el menu (1080p al 150 %, 1366x768) Vantel se cerraba al abrirlo.
    #[test]
    fn cabe_en_cualquier_pantalla() {
        for (w, h, d) in [(1920, 1032, 1.5), (1366, 720, 1.0), (1920, 1032, 2.0), (2560, 1392, 2.0), (1280, 672, 1.25), (1920, 1032, 1.0)] {
            let mon = RECT { left: 100, top: 50, right: 100 + w, bottom: 50 + h };
            let e = escala_para(d, mon);
            let (an, al) = ((ANCHO * e) as i32, (ALTO * e) as i32);
            let (x, y) = (entre(5000, mon.left + 8, mon.right - an - 8), entre(-5000, mon.top + 8, mon.bottom - al - 8));
            assert!(e <= d && x >= mon.left + 8 && y >= mon.top + 8 && x + an <= mon.right && y + al <= mon.bottom, "{w}x{h} a {d}");
        }
        assert_eq!(escala_para(1.5, RECT { left: 0, top: 0, right: 2560, bottom: 1392 }), 1.5);
        assert_eq!(entre(5, 8, 0), 8);
    }
}

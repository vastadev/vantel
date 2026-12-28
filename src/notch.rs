//! Notch: una isla negra pegada al borde de arriba, al centro de cada pantalla.
//!
//! En reposo muestra la hora (y la caratula y ondas si suena musica). Por un momento se estira
//! para avisos, volumen o cambio de cancion. Abierto, adentro viven los widgets de Vantel que la
//! persona eligio, en pestañas.
//!
//! Cada medida (ancho, alto, radio de abajo, orejas) es un resorte fisico propio con su rigidez:
//! como no llegan al mismo tiempo, la forma se deforma un poco mientras cambia y se lee como un
//! liquido. El contenido entra y sale con fundido y desenfoque. Todo se dibuja un cuadro por
//! refresco de pantalla y solo mientras algo se mueve: quieto no gasta nada.
//!
//! La ventana es fija y grande (cabe el widget mas grande); la region de Windows se recorta a la
//! forma, asi fuera de ella los clics pasan a lo que este debajo.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::anim::Resorte;
use crate::render::{self, rect, rgba, Surface};
use crate::App;

const CLASE: PCWSTR = w!("Vantel_Notch");
const T_ESPERA: usize = 1;
const T_FUERA: usize = 2;
const T_CERRAR: usize = 3;
const T_CURSOR: usize = 4;
/// Ventana (logica): cabe el widget mas grande con su escala.
const VENTANA_W: f32 = 820.0;
const VENTANA_H: f32 = 960.0;
/// Alto de la fila de grupos y, si el grupo abierto tiene varias pestañas, el de la segunda fila.
const PESTANAS: f32 = 60.0;
const SUBPESTANAS: f32 = 30.0;

static SOLO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn fijar_solo(s: bool) {
    SOLO.store(s, std::sync::atomic::Ordering::Relaxed);
}

/// Con "solo notch" no hay barra: ni se ve ni reserva espacio.
pub fn solo() -> bool {
    SOLO.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, PartialEq, Debug)]
enum Vista {
    Reposo,
    Volumen,
    Cancion,
    Aviso,
    Brillo,
    Dispositivo,
    Abierto,
}

struct Isla {
    hwnd: HWND,
    monitor: RECT,
    d: f32,
    surface: Option<Surface>,
    // La forma: cada medida con su propio resorte.
    w: Resorte,
    h: Resorte,
    rb: Resorte,
    oreja: Resorte,
    /// 0 a 1: hover (crece un poco).
    sobre_k: Resorte,
    /// Contenido: la vista actual entra (0 a 1) y la anterior se va.
    vista: Vista,
    anterior: Option<Vista>,
    mezcla: Resorte,
    /// Indicador de la pestaña elegida (x del centro).
    tab_x: Resorte,
    tab_w: Resorte,
    abierto: bool,
    pestana: String,
    sobre: bool,
    zona: Option<String>,
    zonas: Vec<(String, D2D_RECT_F)>,
    imagenes: HashMap<String, ID2D1Bitmap1>,
    lienzo: Option<(ID2D1Bitmap1, u32, u32)>,
    zonas_widget: Vec<(String, D2D_RECT_F)>,
    /// Lo escrito en el widget, para el lector de pantalla: se dibuja aparte y no en cada cuadro.
    escritos: Vec<crate::lector::Escrito>,
    blur: Option<ID2D1Effect>,
    sombra: Option<ID2D1Effect>,
    region: (i32, i32, i32, i32),
    ultimo: Instant,
    sucio: bool,
    /// Slider que se esta arrastrando y donde va.
    arrastre: crate::notch_vistas::Arrastre,
    vistas: crate::notch_vistas::Cache,
    /// Hay miniaturas de ventanas puestas por Windows sobre esta ventana.
    minis: bool,
    /// La fila de arriba se dibuja aparte y quieta: el aviso o la cancion crecen por debajo de ella.
    fila_fija: bool,
}

/// Estas vistas comparten la fila del reposo (caratula, hora y ondas) tal cual.
fn con_fila(v: &Vista) -> bool {
    matches!(v, Vista::Reposo | Vista::Aviso | Vista::Cancion)
}

/// Lo momentaneo es igual en todas las pantallas.
#[derive(Default)]
struct Sondeo {
    volumen: Option<(f32, bool)>,
    vol_hasta: Option<Instant>,
    cancion: String,
    suena: bool,
    can_hasta: Option<Instant>,
    /// Turno del ultimo aviso mostrado (`notificaciones::turno`).
    aviso: u64,
    aviso_hasta: Option<Instant>,
    brillo: Option<u32>,
    bri_hasta: Option<Instant>,
    /// Dispositivo que se conecto o desconecto: (icono, titulo, detalle).
    disp: (String, String, String),
    disp_hasta: Option<Instant>,
    bt: Vec<String>,
    usb: Vec<String>,
    hora: String,
    iniciado: bool,
}

thread_local! {
    static ISLAS: RefCell<Vec<Isla>> = const { RefCell::new(Vec::new()) };
    static SONDEO: RefCell<Sondeo> = RefCell::new(Sondeo::default());
}

fn con_islas<R>(f: impl FnOnce(&mut Vec<Isla>) -> R) -> Option<R> {
    ISLAS.with(|i| i.try_borrow_mut().ok().map(|mut g| f(&mut g)))
}

// ---------------------------------------------------------------------------------------------
// Crear y quitar

fn registrar() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

/// Crea o quita los notch segun la config (al iniciar y cada vez que cambia).
pub fn sincronizar() {
    let Some((activo, solo_cfg, monitores)) = crate::con_app(|a| {
        let mons: Vec<RECT> = a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.monitor).collect();
        (a.cfg.notch.activo, a.cfg.notch.barra == "solo", mons)
    }) else {
        return;
    };
    SOLO.store(activo && solo_cfg, std::sync::atomic::Ordering::Relaxed);
    if activo {
        migrar();
        crate::brillo::vigilar_interno();
    }
    let actuales: Vec<RECT> = con_islas(|v| v.iter().map(|i| i.monitor).collect()).unwrap_or_default();
    let objetivo: Vec<RECT> = if activo { monitores } else { Vec::new() };
    if actuales == objetivo {
        pintar_todo();
        return;
    }
    quitar();
    if objetivo.is_empty() {
        return;
    }
    registrar();
    for m in objetivo {
        crear(m);
    }
    actualizar_vistas();
    pintar_todo();
}

/// Una sola vez: las listas guardadas antes suman las pestañas nuevas (centro de control, musica,
/// ventanas y "todo lo de la barra"); "media" pasa a ser el reproductor propio del notch.
fn migrar() {
    crate::con_app(|a| {
        if sumar_pestanas(&mut a.cfg.notch) {
            crate::guardar_cfg(a);
        }
    });
}

/// Version de la lista de pestañas. Al agregar una pestaña nueva se sube y se suma su paso abajo.
const PESTANAS_V: u32 = 5;

fn sumar_pestanas(n: &mut crate::config::Notch) -> bool {
    if n.widgets_v >= PESTANAS_V {
        return false;
    }
    if n.widgets_v < 3 {
        hasta_la_3(n);
    }
    if n.widgets_v < 4 {
        con_portapapeles(n);
    }
    // 5: el espejo de la camara, antes de «Todo lo de la barra».
    if !n.widgets.iter().any(|x| x == "espejo") {
        let i = n.widgets.iter().position(|x| x == "mas").unwrap_or(n.widgets.len());
        n.widgets.insert(i, "espejo".into());
    }
    n.widgets_v = PESTANAS_V;
    true
}

fn con_portapapeles(n: &mut crate::config::Notch) {
    // 4: el portapapeles, junto al estante. Si alguien habia puesto el panel de la barra, lo reemplaza.
    let w = &mut n.widgets;
    w.retain(|x| x != "portapapeles_nt");
    let lugar = w.iter().position(|x| x == "portapapeles").inspect(|i| drop(w.remove(*i)));
    let i = lugar.or_else(|| w.iter().position(|x| x == "estante")).or_else(|| w.iter().position(|x| x == "mas")).unwrap_or(w.len());
    w.insert(i, "portapapeles_nt".into());
}

fn hasta_la_3(n: &mut crate::config::Notch) {
    // Dispositivos Bluetooth (una vez; si se quita, no vuelve).
    if !n.widgets.iter().any(|w| w == "bluetooth_nt") {
        let i = n.widgets.iter().position(|w| w == "interruptores" || w == "control").map(|i| i + 1).unwrap_or(0);
        n.widgets.insert(i, "bluetooth_nt".into());
    }
    if n.widgets_v == 1 {
        // Escritorios virtuales en el notch (una vez; si se quitan, no vuelven).
        if !n.widgets.iter().any(|w| w == "escritorios_nt") {
            let i = n.widgets.iter().position(|w| w == "selector").map(|i| i + 1).unwrap_or(n.widgets.len());
            n.widgets.insert(i, "escritorios_nt".into());
        }
    }
    if n.widgets_v >= 1 {
        n.widgets_v = 3;
        return;
    }
    for w in n.widgets.iter_mut() {
        if w == "media" {
            *w = "musica".into();
        }
    }
    if !n.widgets.iter().any(|w| w == "control") {
        n.widgets.insert(0, "control".into());
    }
    if !n.widgets.iter().any(|w| w == "musica") {
        n.widgets.insert(1.min(n.widgets.len()), "musica".into());
    }
    if !n.widgets.iter().any(|w| w == "selector") {
        n.widgets.insert(2.min(n.widgets.len()), "selector".into());
    }
    if !n.widgets.iter().any(|w| w == "escritorios_nt") {
        n.widgets.insert(3.min(n.widgets.len()), "escritorios_nt".into());
    }
    if !n.widgets.iter().any(|w| w == "mas") {
        n.widgets.push("mas".into());
    }
    n.widgets_v = 3;
}

/// El aviso de un dispositivo Bluetooth esta a la vista en esta isla (tiene boton para silenciarlo).
fn aviso_bt(isla: &Isla) -> bool {
    isla.vista == Vista::Dispositivo && SONDEO.with(|s| s.try_borrow().is_ok_and(|s| s.disp.0 == "bluetooth"))
}

/// Hay una notificacion a la vista en esta isla: un clic abre el programa que la mando.
fn aviso_noti(isla: &Isla) -> bool {
    !isla.abierto && isla.vista == Vista::Aviso
}

/// Silencia (o vuelve a activar) los avisos de conexion de un dispositivo Bluetooth.
fn alternar_avisos_bt(nombre: &str) {
    crate::con_app(|a| {
        let v = &mut a.cfg.notch.disp_silenciados;
        match v.iter().position(|x| x == nombre) {
            Some(i) => {
                v.remove(i);
            }
            None => v.push(nombre.to_string()),
        }
        crate::guardar_cfg(a);
    });
}

/// Siempre encima de la barra (la barra se reordena sola y podria taparlo) y escondido junto con
/// ella cuando hay una app en pantalla completa en ese monitor.
/// Un menu de Windows (clase #32768) o el propio de Vantel.
unsafe fn es_menu(h: HWND) -> bool {
    let mut c = [0u16; 32];
    let n = GetClassNameW(h, &mut c);
    matches!(String::from_utf16_lossy(&c[..n.max(0) as usize]).as_str(), "#32768" | "Vantel_Menu")
}

/// ¿Hay alguna ventana visible y siempre-encima por delante de `h` que la toque?
unsafe fn encima_de_todo(h: HWND) -> bool {
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    let mut w = GetWindow(h, GW_HWNDPREV).unwrap_or_default();
    while !w.0.is_null() {
        // Un desplegable o menu nuestro va encima del notch: subir el notch lo taparia, y el clic
        // siguiente contaria como «fuera» y lo cerraria.
        if IsWindowVisible(w).as_bool() && !crate::es_panel(w) && !es_menu(w) {
            let mut q = RECT::default();
            let _ = GetWindowRect(w, &mut q);
            let toca = q.left < r.right && q.right > r.left && q.top < r.bottom && q.bottom > r.top;
            if toca {
                return false;
            }
        }
        w = GetWindow(w, GW_HWNDPREV).unwrap_or_default();
    }
    true
}

pub fn monitores() -> Vec<RECT> {
    con_islas(|v| v.iter().map(|i| i.monitor).collect()).unwrap_or_default()
}

pub fn ventanas() -> Vec<HWND> {
    con_islas(|v| v.iter().map(|i| i.hwnd).collect()).unwrap_or_default()
}

pub fn ordenar_ya() {
    ordenar();
}

fn ordenar() {
    // Se compara por la esquina: el rect del monitor de la barra y el del notch pueden no ser
    // identicos (area de trabajo vs monitor) y antes nunca coincidian.
    let mut ocultos: Vec<RECT> = crate::LLENOS.lock().map(|l| l.clone()).unwrap_or_default();
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    // Ademas, la ventana activa: si tapa entero el monitor (video, juego, presentacion), el
    // notch de ese monitor se esconde aunque la revision general no lo haya visto.
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if !fg.0.is_null() && pid != std::process::id() && !IsIconic(fg).as_bool() {
            let mut clase = [0u16; 64];
            let n = GetClassNameW(fg, &mut clase);
            let clase = String::from_utf16_lossy(&clase[..n.max(0) as usize]);
            let mut r = RECT::default();
            if !matches!(clase.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") && GetWindowRect(fg, &mut r).is_ok() {
                let hm = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(hm, &mut mi).as_bool() {
                    let m = mi.rcMonitor;
                    // Chrome y otros dejan la ventana "maximizada" al pasar a pantalla completa: lo que
                    // la distingue es que ya no tiene barra de titulo.
                    let estilo = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
                    let sin_titulo = estilo & WS_CAPTION.0 != WS_CAPTION.0;
                    if r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom && (!IsZoomed(fg).as_bool() || sin_titulo) {
                        ocultos.push(m);
                    }
                }
            }
        }
    }
    let v: Vec<(HWND, bool)> = con_islas(|v| v.iter().map(|i| (i.hwnd, ocultos.iter().any(|m| m.left == i.monitor.left && m.top == i.monitor.top))).collect()).unwrap_or_default();
    for (h, oculto) in v {
        unsafe {
            let visible = IsWindowVisible(h).as_bool();
            if oculto && visible {
                let _ = ShowWindow(h, SW_HIDE);
            } else if !oculto {
                if !visible {
                    // Vuelve como una gota: parte chica y los resortes la llevan a su tamaño.
                    con_islas(|v| {
                        if let Some(i) = v.iter_mut().find(|i| i.hwnd == h) {
                            i.w.x *= 0.35;
                            i.h.x = (i.h.x * 0.2).max(2.0);
                            i.w.v = 0.0;
                            i.h.v = 0.0;
                            i.ultimo = Instant::now();
                            i.sucio = true;
                        }
                    });
                    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                    pintar(h);
                }
                // Solo si algo quedo encima (antes se reafirmaba en cada vuelta y peleaba con la
                // barra: el notch parpadeaba delante y detras).
                if !encima_de_todo(h) {
                    let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW);
                    crate::barras_bajo_notch();
                }
            }
        }
    }
}

fn crear(m: RECT) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let Ok(hwnd) = CreateWindowExW(ex, CLASE, w!("Vantel notch"), WS_POPUP, m.left, m.top, 10, 10, None, None, hinst, None) else { return };
        let d = GetDpiForWindow(hwnd) as f32 / 96.0;
        let ww = (VENTANA_W * d) as i32;
        let wh = ((VENTANA_H * d) as i32).min(m.bottom - m.top);
        let x = (m.left + m.right) / 2 - ww / 2;
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, m.top, ww, wh, SWP_NOACTIVATE);
        let alto = crate::con_app(|a| alto_barra(a, d)).unwrap_or(32.0 * d);
        let ancho = 110.0 * d;
        let isla = Isla {
            hwnd,
            monitor: m,
            d,
            surface: None,
            // Aparece desde un punto chico, como una gota que cae del borde.
            // El alto llega primero y con firmeza; el ancho lo sigue mas blando y se pasa un poco:
            // esa diferencia es lo que se lee como liquido.
            w: Resorte::en(ancho * 0.3, 230.0, 19.0),
            h: Resorte::en(alto * 0.2, 380.0, 26.0),
            rb: Resorte::en(alto / 2.0, 520.0, 30.0),
            oreja: Resorte::en(0.0, 260.0, 18.0),
            sobre_k: Resorte::en(0.0, 500.0, 30.0),
            vista: Vista::Reposo,
            anterior: None,
            // Arranca en 0 y va a 1: el contenido (la hora) aparece al nacer, sin esperar al mouse.
            mezcla: {
                let mut m = Resorte::en(0.0, 260.0, 26.0);
                m.ir(1.0);
                m
            },
            tab_x: Resorte::en(0.0, 600.0, 38.0),
            tab_w: Resorte::en(0.0, 600.0, 38.0),
            abierto: false,
            pestana: String::new(),
            sobre: false,
            zona: None,
            zonas: Vec::new(),
            imagenes: HashMap::new(),
            lienzo: None,
            zonas_widget: Vec::new(),
            escritos: Vec::new(),
            blur: None,
            sombra: None,
            region: (0, 0, 0, 0),
            ultimo: Instant::now(),
            sucio: true,
            arrastre: Default::default(),
            vistas: Default::default(),
            minis: false, fila_fija: true,
        };
        con_islas(|v| v.push(isla));
        crate::estante::registrar(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    pintar_todo();
}

/// Quita todos los notch (al apagarlo o al salir).
pub fn quitar() {
    let hs: Vec<HWND> = con_islas(|v| v.drain(..).map(|i| i.hwnd).collect()).unwrap_or_default();
    for h in hs {
        crate::estante::quitar_registro(h);
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Medidas

/// Alto de la franja de la barra (el notch en reposo calza con ella).
fn alto_barra(a: &App, d: f32) -> f32 {
    ((a.cfg.barra.margen_arriba + a.cfg.barra.alto) as f32 * d).max(24.0 * d)
}

/// Tamaño propio del widget (1 = normal).
fn propio(a: &App, id: &str) -> f32 {
    a.cfg.tamanos.get(crate::config::clave_panel(id)).copied().unwrap_or(1.0).clamp(crate::config::PANEL_MIN, crate::config::PANEL_MAX)
}

fn escala_panel(a: &App, id: &str, d: f32) -> f32 {
    d * a.cfg.escala_panel(id)
}

fn texto_hora(a: &App) -> String {
    let mut r = a.cfg.reloj.clone();
    r.mostrar_segundos = a.cfg.notch.segundos;
    r.fecha = a.cfg.notch.fecha;
    r.dia_semana = a.cfg.notch.fecha;
    r.anio = false;
    // Actividad en vivo (como Atoll): lo que hacen las apps de Vantel, la cuenta atras del temporizador,
    // pomodoro o cronometro.
    let rl = &a.reloj;
    let vivo = if let Some((t, _)) = crate::notch_vivo::resumen().filter(|_| a.cfg.notch.en_vivo) {
        Some(t)
    } else if let Some(t) = rl.temporizador.as_ref() {
        Some(crate::alarmas::reloj_mm_ss(t.restante()))
    } else if let Some((_, c, _)) = rl.pomodoro.as_ref().filter(|p| !p.1.pausada()) {
        Some(format!("{} {}", crate::i18n::tr("Foco"), crate::alarmas::reloj_mm_ss(c.restante())))
    } else if rl.crono_corriendo() {
        Some(crate::alarmas::crono_txt(rl.crono()))
    } else if let Some((p, true)) = a.sis.d.bateria {
        // Cargando: el porcentaje junto a la hora, hasta que se llena.
        (p < 100).then(|| format!("{} {p} %", crate::i18n::tr("Cargando")))
    } else {
        None
    };
    match vivo {
        Some(v) => format!("{v}  ·  {}", crate::hora(&r)),
        None => crate::hora(&r),
    }
}

pub(crate) fn fmt(a: &App, tam: f32, peso: i32) -> Option<IDWriteTextFormat> {
    let f = if crate::tema::t().refinado { crate::tema::INTER } else if a.cfg.notch.fuente.trim().is_empty() { "Inter" } else { a.cfg.notch.fuente.trim() };
    let f = render::text_format_peso(&a.gpu.dwrite, f, tam, peso).ok()?;
    // Lo que no cabe termina en «…». El signo se crea una vez por formato (vienen de una cache).
    thread_local!(static SIGNOS: RefCell<HashMap<usize, IDWriteInlineObject>> = RefCell::new(HashMap::new()));
    let clave = windows::core::Interface::as_raw(&f) as usize;
    SIGNOS.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() > 200 {
            s.clear();
        }
        if !s.contains_key(&clave) {
            if let Ok(o) = unsafe { a.gpu.dwrite.CreateEllipsisTrimmingSign(&f) } {
                s.insert(clave, o);
            }
        }
        unsafe {
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, s.get(&clave));
        }
    });
    Some(f)
}

fn sonando(a: &App) -> Option<crate::media::Media> {
    de_interes(a).filter(|m| m.reproduciendo)
}

/// Lo que suena, si le toca al notch mostrarlo (con «Solo música», los videos de redes no).
fn de_interes(a: &App) -> Option<crate::media::Media> {
    a.media.leer().filter(|m| m.musica || !a.cfg.notch.solo_musica)
}

/// Los puntos de camara (verde) y microfono (naranjo) en uso.
fn puntos(a: &App) -> Vec<D2D1_COLOR_F> {
    if !a.cfg.notch.uso {
        return Vec::new();
    }
    let u = crate::notch_vivo::en_uso();
    [(!u.camara.is_empty(), crate::tema::Estado::Bien), (!u.microfono.is_empty(), crate::tema::Estado::Aviso)].into_iter().filter(|x| x.0).map(|x| crate::tema::estado(x.1)).collect()
}
/// Lo que ocupan, con su separacion.
fn ancho_puntos(n: usize, d: f32) -> f32 {
    if n == 0 { 0.0 } else { (n as f32 * 10.0 + 6.0) * d }
}

/// Ancho y alto que debe tener la forma en cada vista.
/// Ancho del notch en reposo: la hora y, si algo suena, la caratula y las ondas.
fn ancho_reposo(a: &App, d: f32) -> f32 {
    let h0 = alto_barra(a, d);
    let n = &a.cfg.notch;
    {
        let mut w = 0.0;
        if n.hora {
            if let Some(f) = fmt(a, 14.0 * d, 600) {
                let t = texto_hora(a);
                let plantilla: String = t.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
                w += render::medir(&a.gpu.dwrite, &f, &plantilla);
            }
        }
        // La hora queda al centro: se deja el mismo lugar a los dos lados.
        w += ancho_puntos(puntos(a).len(), d) * if sonando(a).is_some() { 2.0 } else { 1.0 };
        if sonando(a).is_some() {
            let lado = h0 - 12.0 * d;
            if n.caratula {
                w += lado + 12.0 * d;
            }
            if n.ondas {
                w += 22.0 * d + 12.0 * d;
            }
        }
        (w + 36.0 * d).max(96.0 * d)
    }
}

fn objetivo(a: &App, isla: &Isla) -> (f32, f32) {
    let d = isla.d;
    let h0 = alto_barra(a, d);
    let n = &a.cfg.notch;
    let reposo_w = ancho_reposo(a, d);
    match isla.vista {
        // Escondido: queda una franja invisible de 2 px, justo para sentir el mouse en el borde.
        Vista::Reposo if n.ocultar && !isla.sobre => (reposo_w, 2.0 * d),
        Vista::Reposo => {
            let s = if isla.sobre { 1.0 } else { 0.0 };
            (reposo_w + 18.0 * d * s, h0 + 5.0 * d * s)
        }
        Vista::Volumen | Vista::Brillo => (reposo_w.max(270.0 * d), h0),
        Vista::Dispositivo => (reposo_w.max(if aviso_bt(isla) { 450.0 } else { 330.0 } * d), h0),
        Vista::Cancion => (380.0 * d, h0 + 78.0 * d),
        Vista::Aviso => (400.0 * d, h0 + 66.0 * d),
        Vista::Abierto => {
            let (ww, wh) = tamano_tab(a, &isla.pestana, d, cabe_tab(a, isla, h0, d)).0;
            (ww, (h0 + alto_pestanas(a, &isla.pestana, d) + wh).min(alto_ventana(isla, d) - 20.0 * d))
        }
    }
}

/// Tamaño del contenido de una pestaña: las vistas propias del notch o el widget de Vantel.
/// Si el widget no cabe en el alto disponible, se achica su escala para que se vea entero.
/// Devuelve el tamaño y la escala con la que hay que dibujarlo.
fn tamano_tab(a: &App, id: &str, d: f32, cabe: f32) -> ((f32, f32), f32) {
    // El contenido ocupa todo el ancho del notch (que al menos mide lo que sus pestañas): asi el
    // margen es el mismo a los lados y abajo.
    let tabs = ancho_pestanas(a, id, d) + 24.0 * d;
    let ancho = |w: f32| w.max(tabs).min(VENTANA_W * d - 60.0 * d);
    let base = if id == "selector" { 440.0 } else { 420.0 };
    let propia = |k: f32| {
        let dv = d * k;
        crate::notch_vistas::alto(a, id, ancho(base * dv), dv).map(|h| ((ancho(base * dv), h), dv))
    };
    let k = propio(a, id);
    if let Some(v) = propia(k) {
        let alto = v.0 .1;
        return if alto > cabe && cabe > 50.0 { propia(k * cabe / alto).unwrap_or(v) } else { v };
    }
    let panel = |dp: f32| {
        let (w, h) = crate::desplegables::tamano(a, id, dp);
        // Ya dibujado una vez: se usa el alto real de su contenido mas su margen lateral.
        (ancho(w), crate::desplegables::medido(id).map(|(abajo, margen)| (abajo + margen) * dp).unwrap_or(h))
    };
    let dp = escala_panel(a, id, d);
    let (w, h) = panel(dp);
    if h > cabe && cabe > 50.0 {
        let dp2 = dp * cabe / h;
        return (panel(dp2), dp2);
    }
    ((w, h), dp)
}

fn alto_ventana(isla: &Isla, d: f32) -> f32 {
    (VENTANA_H * d).min((isla.monitor.bottom - isla.monitor.top) as f32)
}

/// Alto libre para el contenido de una pestaña (bajo la barra y las pestañas).
fn cabe_tab(a: &App, isla: &Isla, h0: f32, d: f32) -> f32 {
    alto_ventana(isla, d) - 20.0 * d - h0 - alto_pestanas(a, &isla.pestana, d)
}

// ---------------------------------------------------------------------------------------------
// Estado: que vista toca

fn vista_global(a: &App) -> Vista {
    let ahora = Instant::now();
    let vivo = |t: Option<Instant>| t.is_some_and(|t| t > ahora);
    SONDEO.with(|s| {
        let s = s.borrow();
        if vivo(s.aviso_hasta) && a.cfg.notch.avisos {
            Vista::Aviso
        } else if vivo(s.vol_hasta) && a.cfg.notch.volumen {
            Vista::Volumen
        } else if vivo(s.bri_hasta) && a.cfg.notch.brillo {
            Vista::Brillo
        } else if vivo(s.disp_hasta) && a.cfg.notch.dispositivos {
            Vista::Dispositivo
        } else if vivo(s.can_hasta) && a.cfg.notch.cancion {
            Vista::Cancion
        } else {
            Vista::Reposo
        }
    })
}

/// Revisa (cada ~150 ms) volumen, cancion, avisos y la hora. Cambia de vista o repinta si hace falta.
/// Algun notch esta abierto.
pub fn hay_abierto() -> bool {
    con_islas(|v| v.iter().any(|i| i.abierto)).unwrap_or(false)
}

pub fn tic() {
    if con_islas(|v| v.is_empty()).unwrap_or(true) {
        return;
    }
    let Some((n, media, hora, bt, usb)) = crate::con_app(|a| {
        let bt: Vec<String> = a.bt.leer().into_iter().filter(|d| d.conectado).map(|d| d.nombre).collect();
        let usb: Vec<String> = a.sis.d.discos.iter().filter(|k| k.tipo == 2).map(|k| format!("{}|{}", k.letra, k.nombre)).collect();
        (a.cfg.notch.clone(), de_interes(a), texto_hora(a), bt, usb)
    }) else {
        return;
    };
    let dur = Duration::from_secs_f32(n.duracion.clamp(1.0, 10.0));
    thread_local! { static VUELTAS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    if VUELTAS.with(|c| {
        let v = c.get().wrapping_add(1);
        c.set(v);
        v % 8 == 0
    }) && {
        crate::colores_auto::revisar(n.colores_auto, n.auto_notch || n.auto_barra || n.auto_dock);
        true
    } || crate::LLENOS.lock().map(|l| !l.is_empty()).unwrap_or(false)
    {
        ordenar();
    }
    let espejo = con_islas(|v| v.iter().any(|i| i.abierto && i.pestana == "espejo")).unwrap_or(false);
    let mut repintar = crate::notch_vivo::tic(espejo);
    // Con el mouse encima, el aviso de Bluetooth se queda (para alcanzar a tocar su boton).
    let retenido = con_islas(|v| v.iter().any(|i| i.sobre && aviso_bt(i))).unwrap_or(false);
    // Y una notificacion tambien, mientras se lee.
    let leyendo = con_islas(|v| v.iter().any(|i| i.sobre && aviso_noti(i))).unwrap_or(false);
    if leyendo {
        crate::notificaciones::retener_capsula();
    }
    SONDEO.with(|s| {
        let mut g = s.borrow_mut();
        let s = &mut *g;
        let ahora = Instant::now();
        if n.volumen {
            let v = crate::audio::leer(false);
            if s.iniciado && v.is_some() && v != s.volumen {
                s.vol_hasta = Some(ahora + dur);
                repintar = true;
            }
            s.volumen = v;
        }
        let clave = media.as_ref().map(|m| format!("{}|{}", m.titulo, m.artista)).unwrap_or_default();
        if clave != s.cancion {
            if s.iniciado && !clave.is_empty() && n.cancion {
                s.can_hasta = Some(ahora + dur + Duration::from_millis(600));
            }
            s.cancion = clave;
            repintar = true;
        }
        // Pausar o seguir la misma cancion tambien cambia el ancho (caratula y ondas). Sin esto se
        // dibujaban encima de la fecha hasta que algo mas hiciera medir de nuevo.
        let suena = media.as_ref().is_some_and(|m| m.reproduciendo);
        if suena != s.suena {
            s.suena = suena;
            repintar = true;
        }
        if n.avisos {
            let segs = crate::con_app(|a| a.cfg.notificaciones.segundos).unwrap_or(6);
            if crate::notificaciones::capsula(segs).is_some() {
                let turno = crate::notificaciones::turno();
                if turno != s.aviso {
                    s.aviso = turno;
                    s.aviso_hasta = Some(ahora + dur + Duration::from_millis(1500));
                    repintar = true;
                }
            }
        }
        if n.brillo {
            let b = crate::brillo::interno();
            if s.iniciado && b.is_some() && s.brillo.is_some() && b != s.brillo {
                s.bri_hasta = Some(ahora + dur);
                repintar = true;
            }
            s.brillo = b;
        }
        if n.dispositivos {
            // Bluetooth: alguno se conecto o se desconecto.
            if s.iniciado {
                let avisa = |x: &String| !n.disp_silenciados.contains(x);
                if let Some(nuevo) = bt.iter().find(|x| !s.bt.contains(x) && avisa(x)) {
                    s.disp = ("bluetooth".into(), nuevo.clone(), crate::i18n::tr("Conectado").into());
                    s.disp_hasta = Some(ahora + dur + Duration::from_millis(500));
                    repintar = true;
                } else if let Some(ido) = s.bt.iter().find(|x| !bt.contains(x) && avisa(x)) {
                    s.disp = ("bluetooth".into(), ido.clone(), crate::i18n::tr("Desconectado").into());
                    s.disp_hasta = Some(ahora + dur);
                    repintar = true;
                }
                if let Some(nuevo) = usb.iter().find(|x| !s.usb.contains(x)) {
                    let (letra, nombre) = nuevo.split_once('|').unwrap_or((nuevo.as_str(), ""));
                    let titulo = if nombre.is_empty() { format!("USB ({letra})") } else { format!("{nombre} ({letra})") };
                    s.disp = ("usb".into(), titulo, crate::i18n::tr("Conectado").into());
                    s.disp_hasta = Some(ahora + dur + Duration::from_millis(500));
                    repintar = true;
                }
            }
            s.bt = bt;
            s.usb = usb;
        }
        if hora != s.hora {
            s.hora = hora;
            repintar = true;
        }
        if retenido {
            s.disp_hasta = s.disp_hasta.map(|t| t.max(ahora + Duration::from_millis(900)));
        }
        if leyendo {
            s.aviso_hasta = s.aviso_hasta.map(|t| t.max(ahora + Duration::from_millis(900)));
        }
        // Lo momentaneo que vencio vuelve a reposo.
        for t in [&mut s.vol_hasta, &mut s.can_hasta, &mut s.aviso_hasta, &mut s.bri_hasta, &mut s.disp_hasta] {
            if t.is_some_and(|x| x <= ahora) {
                *t = None;
                repintar = true;
            }
        }
        s.iniciado = true;
    });
    if repintar {
        actualizar_vistas();
        pintar_todo();
        return;
    }
    // Abierto: el widget de adentro se refresca (sus datos cambian) sin mover la forma.
    let abiertos: Vec<HWND> = con_islas(|v| {
        v.iter_mut()
            .filter(|i| i.abierto)
            .map(|i| {
                i.sucio = true;
                i.hwnd
            })
            .collect()
    })
    .unwrap_or_default();
    for h in abiertos {
        pintar(h);
    }
}

/// Pone a cada isla su vista y el objetivo de sus resortes.
fn actualizar_vistas() {
    let Some(()) = crate::con_app(|a| {
        let global = vista_global(a);
        con_islas(|v| {
            for isla in v.iter_mut() {
                let nueva = if isla.abierto { Vista::Abierto } else { global.clone() };
                if nueva != isla.vista {
                    isla.anterior = Some(std::mem::replace(&mut isla.vista, nueva));
                    isla.mezcla.fijar(0.0);
                    isla.mezcla.ir(1.0);
                }
                let (w, h) = objetivo(a, isla);
                isla.w.ir(w);
                isla.h.ir(h);
                // Mas liquido = menos amortiguacion (se pasa y rebota mas); 0 = sin rebote.
                let lq = a.cfg.notch.liquido.clamp(0.0, 2.0);
                let am = |critico: f32| critico * (1.25 - 0.42 * lq).max(0.42);
                isla.w.amort = am(2.0 * isla.w.rigidez.sqrt());
                isla.h.amort = am(2.0 * isla.h.rigidez.sqrt()) * 1.15;
                isla.rb.amort = am(2.0 * isla.rb.rigidez.sqrt());
                let d = isla.d;
                let abierto = isla.vista == Vista::Abierto;
                let grande = matches!(isla.vista, Vista::Abierto | Vista::Aviso | Vista::Cancion);
                isla.rb.ir(if abierto { 26.0 * d } else if grande { 22.0 * d } else { alto_barra(a, d) / 2.0 });
                isla.oreja.ir(if grande { 16.0 * d } else { 10.0 * d });
                isla.sucio = true;
            }
        });
    }) else {
        return;
    };
}

// ---------------------------------------------------------------------------------------------
// Cuadros

/// Hay algo moviendose (el ciclo principal sigue dibujando a ritmo de pantalla).
pub fn animando() -> bool {
    let musica = crate::con_app(|a| a.cfg.notch.ondas && !a.cfg.notch.ocultar && sonando(a).is_some()).unwrap_or(false);
    // Con el espejo prendido el dibujo sigue a la camara.
    let espejo = crate::notch_vivo::espejo_encendido();
    con_islas(|v| {
        v.iter().any(|i| {
            !(i.w.quieto() && i.h.quieto() && i.rb.quieto() && i.oreja.quieto() && i.mezcla.quieto() && i.sobre_k.quieto() && i.tab_x.quieto() && i.tab_w.quieto())
                || (musica && i.vista == Vista::Reposo)
                || (espejo && i.abierto)
        })
    })
    .unwrap_or(false)
}

/// Un cuadro: avanza los resortes y dibuja lo que se mueve. Devuelve true si dibujo algo.
pub fn cuadro() -> bool {
    if !animando() {
        return false;
    }
    let hs: Vec<HWND> = con_islas(|v| {
        let liquido = crate::con_app(|a| a.cfg.notch.liquido).unwrap_or(1.0);
        let _ = liquido;
        v.iter_mut()
            .map(|i| {
                let dt = i.ultimo.elapsed().as_secs_f32();
                i.ultimo = Instant::now();
                for r in [&mut i.w, &mut i.h, &mut i.rb, &mut i.oreja] {
                    r.paso(dt, 0.05);
                }
                for r in [&mut i.mezcla, &mut i.sobre_k] {
                    r.paso(dt, 0.002);
                }
                i.tab_x.paso(dt, 0.05);
                i.tab_w.paso(dt, 0.05);
                i.sucio |= i.abierto && crate::notch_vivo::espejo_encendido();
                if i.mezcla.quieto() {
                    i.anterior = None;
                }
                i.hwnd
            })
            .collect()
    })
    .unwrap_or_default();
    for h in &hs {
        pintar(*h);
    }
    !hs.is_empty()
}

fn actualizar_objetivos() {
    crate::con_app(|a| {
        con_islas(|v| {
            for isla in v.iter_mut() {
                let (w, h) = objetivo(a, isla);
                isla.w.ir(w);
                isla.h.ir(h);
            }
        })
    });
}

pub fn pintar_todo() {
    let hs: Vec<HWND> = con_islas(|v| {
        for i in v.iter_mut() {
            i.ultimo = Instant::now();
        }
        v.iter().map(|i| i.hwnd).collect()
    })
    .unwrap_or_default();
    actualizar_objetivos();
    for h in hs {
        pintar(h);
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo

const ID: windows::Foundation::Numerics::Matrix3x2 = windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

fn mover(x: f32, y: f32) -> windows::Foundation::Numerics::Matrix3x2 {
    windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: x, M32: y }
}

fn escalar_en(s: f32, cx: f32, cy: f32) -> windows::Foundation::Numerics::Matrix3x2 {
    windows::Foundation::Numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: cx * (1.0 - s), M32: cy * (1.0 - s) }
}

fn capa(dc: &ID2D1DeviceContext, mascara: Option<&ID2D1Geometry>, opacidad: f32) {
    unsafe {
        let p = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect(-10000.0, -10000.0, 10000.0, 10000.0),
            geometricMask: std::mem::ManuallyDrop::new(mascara.cloned()),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: ID,
            opacity: opacidad,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&p, None::<&ID2D1Layer>);
        drop(std::mem::ManuallyDrop::into_inner(p.geometricMask));
    }
}

/// Dibuja `f` con opacidad y desenfoque (el desenfoque pasa por una lista de comandos y un
/// efecto de Direct2D; solo se usa durante las transiciones).
fn con_efecto(dc: &ID2D1DeviceContext, efecto: &mut Option<ID2D1Effect>, alfa: f32, sd: f32, f: impl FnOnce(&ID2D1DeviceContext)) {
    if alfa <= 0.004 {
        return;
    }
    unsafe {
        if sd < 0.35 {
            capa(dc, None, alfa.min(1.0));
            f(dc);
            dc.PopLayer();
            return;
        }
        let (Ok(cl), Ok(prev)) = (dc.CreateCommandList(), dc.GetTarget()) else {
            f(dc);
            return;
        };
        let t = {
            let mut m = ID;
            dc.GetTransform(&mut m);
            m
        };
        dc.SetTarget(&cl);
        f(dc);
        dc.SetTransform(&t);
        let _ = cl.Close();
        dc.SetTarget(&prev);
        if efecto.is_none() {
            *efecto = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
        }
        if let Some(e) = efecto.as_ref() {
            e.SetInput(0, &cl, true);
            let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes());
            if let Ok(img) = e.GetOutput() {
                dc.SetTransform(&ID);
                capa(dc, None, alfa.min(1.0));
                dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                dc.PopLayer();
                dc.SetTransform(&t);
            }
        }
    }
}

fn texto(dc: &ID2D1DeviceContext, f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, c: D2D1_COLOR_F, alin: DWRITE_TEXT_ALIGNMENT) {
    render::draw_text(dc, f, s, r, c, alin);
}

fn pintar(hwnd: HWND) {
    let Some(()) = crate::con_app(|a| {
        con_islas(|v| {
            if let Some(isla) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                pintar_isla(a, isla);
                // Ventanas: Windows pone las miniaturas en vivo encima, recien cuando el notch
                // termino de abrirse (no se pueden recortar con la forma mientras se mueve).
                let mostrar = isla.vista == Vista::Abierto && isla.pestana == "selector" && isla.mezcla.x > 0.7 && (isla.w.x - isla.w.objetivo).abs() < 6.0 * isla.d && (isla.h.x - isla.h.objetivo).abs() < 6.0 * isla.d;
                if mostrar {
                    let minis: Vec<(String, D2D_RECT_F)> = isla.zonas.iter().filter(|(k, _)| k.starts_with("mini:")).cloned().collect();
                    a.apps.miniaturas(isla.hwnd, &minis);
                    isla.minis = true;
                } else if isla.minis {
                    a.apps.miniaturas(isla.hwnd, &[]);
                    isla.minis = false;
                }
            }
        })
    })
    .flatten() else {
        return;
    };
}

fn pintar_isla(a: &App, isla: &mut Isla) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(isla.hwnd, &mut rc);
    }
    let (ww, wh) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
    if isla.surface.is_none() {
        isla.surface = Surface::new(&a.gpu, isla.hwnd, ww, wh).ok();
    }
    let Some(mut surf) = isla.surface.take() else { return };
    if surf.resize(ww, wh).is_err() {
        return;
    }
    crate::tema::en_notch(&a.cfg.barra.estilo, || pintar_en(a, isla, &mut surf, ww, wh));
    isla.surface = Some(surf);
}

fn pintar_en(a: &App, isla: &mut Isla, surf: &mut Surface, ww: u32, wh: u32) {
    let _ = wh;
    let dc = surf.dc.clone();
    let d = isla.d;
    let n = &a.cfg.notch;
    let h0 = alto_barra(a, d);
    let liquido = n.liquido.clamp(0.0, 2.0);
    // Forma: el ancho se estira un poco con la velocidad del alto (la gota se aplasta al caer).
    let estira = (isla.h.v.abs() * 0.035 * liquido).min(40.0 * d);
    let bw = (isla.w.x + estira).max(20.0 * d);
    let bh = isla.h.x.max(4.0 * d);
    let bx = ww as f32 / 2.0 - bw / 2.0;
    let rb = isla.rb.x.clamp(0.0, bw.min(bh) / 2.0);
    let er = isla.oreja.x.max(0.0);

    // 1) El widget abierto se dibuja primero en su propio lienzo (fuera del cuadro principal).
    let mut zonas: Vec<(String, D2D_RECT_F)> = Vec::new();
    let en_abierto = isla.vista == Vista::Abierto || isla.anterior == Some(Vista::Abierto);
    let ((cw, ch), dp) = tamano_tab(a, &isla.pestana, d, cabe_tab(a, isla, h0, d));
    let mut remedir = false;
    let redibujar = isla.sucio || isla.lienzo.is_none();
    if en_abierto && !isla.pestana.is_empty() && !redibujar {
        // El widget no cambio: se reusa su lienzo y sus zonas (no se redibuja en cada cuadro).
        let ox = ww as f32 / 2.0 - cw / 2.0;
        let oy = h0 + alto_pestanas(a, &isla.pestana, d);
        zonas.extend(isla.zonas_widget.iter().map(|(k, r)| (k.clone(), rect(r.left + ox, r.top + oy, r.right + ox, r.bottom + oy))));
    }
    if en_abierto && !isla.pestana.is_empty() && redibujar {
        let (pw, ph) = (cw.max(1.0) as u32, ch.max(1.0) as u32);
        if isla.lienzo.as_ref().is_none_or(|l| l.1 != pw || l.2 != ph) {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            isla.lienzo = unsafe { dc.CreateBitmap(D2D_SIZE_U { width: pw, height: ph }, None, 0, &props).ok() }.map(|b| (b, pw, ph));
        }
        if let Some((bmp, _, _)) = isla.lienzo.as_ref() {
            unsafe { dc.SetTarget(bmp) };
            let z = if crate::notch_vistas::es_especial(&isla.pestana) {
                crate::notch_vistas::dibujar(a, &dc, &isla.pestana, cw, ch, dp, isla.zona.as_deref(), &isla.arrastre.clone(), &mut isla.vistas)
            } else {
                crate::desplegables::dibujar_incrustado(a, &dc, &isla.pestana, cw, ch, dp, isla.zona.as_deref())
            };
            isla.escritos = crate::lector::tomar();
            isla.zonas_widget = z.clone();
            let ox = ww as f32 / 2.0 - cw / 2.0;
            let oy = h0 + alto_pestanas(a, &isla.pestana, d);
            zonas.extend(z.into_iter().map(|(k, r)| (k, rect(r.left + ox, r.top + oy, r.right + ox, r.bottom + oy))));
            let _ = surf.bind();
        }
        // Al dibujarlo se supo su alto real: si cambio, la forma va hacia el y se redibuja.
        let ((nw, nh), _) = tamano_tab(a, &isla.pestana, d, cabe_tab(a, isla, h0, d));
        remedir = (nw - cw).abs() > 0.5 || (nh - ch).abs() > 0.5;
        // (Siempre: tambien cambia si llega o se borra algo con el notch abierto.)
        if isla.vista == Vista::Abierto {
            let (ow, oh) = objetivo(a, isla);
            isla.w.ir(ow);
            isla.h.ir(oh);
        }
    }

    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        dc.SetTransform(&ID);
        // Al bajar rapido el borde de abajo se combea como una gota; al subir, se recoge hacia adentro.
        let comba = (isla.h.v * 0.018 * liquido).clamp(-10.0 * d, 16.0 * d);
        let Some(geo) = forma(&dc, bx, bw, bh, er, rb, comba) else {
            let _ = dc.EndDraw(None, None);
            return;
        };
        // Sombra suave debajo cuando esta grande (desenfoque de la misma forma).
        let grande = ((bh - h0) / (40.0 * d)).clamp(0.0, 1.0);
        if grande > 0.02 {
            if let Ok(cl) = dc.CreateCommandList() {
                if let Ok(prev) = dc.GetTarget() {
                    dc.SetTarget(&cl);
                    if let Ok(b) = render::pincel(&dc, &rgba(0.0, 0.0, 0.0, if crate::tema::t().refinado { 0.28 } else { 0.55 } * grande * crate::aspecto::fuerza_sombra())) {
                        dc.SetTransform(&mover(0.0, 6.0 * d));
                        dc.FillGeometry(&geo, &b, None);
                        dc.SetTransform(&ID);
                    }
                    let _ = cl.Close();
                    dc.SetTarget(&prev);
                    if isla.sombra.is_none() {
                        isla.sombra = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
                    }
                    if let Some(e) = isla.sombra.as_ref() {
                        e.SetInput(0, &cl, true);
                        let sd = 14.0 * d;
                        let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes());
                        if let Ok(img) = e.GetOutput() {
                            dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                        }
                    }
                }
            }
        }
        // La forma negra.
        if let Ok(b) = render::pincel(&dc, &color_fondo(a)) {
            dc.FillGeometry(&geo, &b, None);
        }
        // Borde de luz muy sutil (se nota al estar abierto).
        if let Ok(b) = render::pincel(&dc, &crate::notch_vistas::blanco(if crate::tema::fuerte() { 0.7 } else { 0.035 + 0.05 * grande })) {
            dc.DrawGeometry(&geo, &b, 1.0, None);
        }

        // 2) El contenido, recortado por la forma: lo de antes se va y lo nuevo llega.
        capa(&dc, Some(&geo), 1.0);
        let m = isla.mezcla.x.clamp(0.0, 1.0);
        isla.fila_fija = con_fila(&isla.vista) && isla.anterior.as_ref().is_none_or(|v| m >= 1.0 || con_fila(v));
        if isla.fila_fija {
            fila_reposo(a, isla, &dc, &isla.vista.clone(), bx, bw, h0);
        }
        let sd_max = 9.0 * d * liquido.max(0.2);
        let mut blur = isla.blur.take();
        if let Some(ant) = isla.anterior.clone() {
            let k = 1.0 - m;
            con_efecto(&dc, &mut blur, k * k, sd_max * m, |dc| {
                dc.SetTransform(&escalar_en(0.96 + 0.04 * k, ww as f32 / 2.0, 0.0));
                contenido(a, isla, dc, &ant, bx, bw, bh, h0, ww as f32, &mut Vec::new(), cw, ch);
                dc.SetTransform(&ID);
            });
        }
        let vista = isla.vista.clone();
        let mut zs = Vec::new();
        con_efecto(&dc, &mut blur, m, sd_max * (1.0 - m), |dc| {
            let e = 0.94 + 0.06 * m;
            dc.SetTransform(&escalar_en(e, ww as f32 / 2.0, 0.0));
            contenido(a, isla, dc, &vista, bx, bw, bh, h0, ww as f32, &mut zs, cw, ch);
            dc.SetTransform(&ID);
        });
        isla.blur = blur;
        dc.PopLayer();
        // Escondido del todo: no se ve nada, pero la franja del borde sigue sintiendo el mouse.
        if isla.h.objetivo <= 2.5 * d && isla.h.x <= 6.0 * d {
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        }
        let _ = dc.EndDraw(None, None);
        // Zonas: el cuerpo entero (abre) y lo que dibujo la vista.
        zonas.extend(zs);
        if isla.vista == Vista::Abierto {
            crate::lector::reponer(&isla.escritos, ww as f32 / 2.0 - cw / 2.0, h0 + alto_pestanas(a, &isla.pestana, d));
        }
        crate::lector::cuadro(isla.hwnd, || para_leer(isla, &zonas, rect(bx, 0.0, bx + bw, h0)));
        let _ = surf.present();
        zonas.push(("nt:cuerpo".into(), rect(bx, 0.0, bx + bw, bh)));
        isla.zonas = zonas;
        // Region: la caja de la forma (con orejas), asi fuera de ella los clics pasan.
        // Recortar la ventana es lento (Windows recompone todo): se recorta a la caja mas grande entre
        // la forma actual y la de destino, redondeada a pasos de 48 px. Asi durante una animacion
        // cambia una o dos veces, no en cada cuadro.
        let paso = 48;
        let wmax = bw.max(isla.w.objetivo) + 2.0 * er.max(isla.oreja.objetivo) + 60.0 * d;
        let hmax = bh.max(isla.h.objetivo) + 30.0 * d;
        let medio = ww as i32 / 2;
        let mitad = ((wmax / 2.0).ceil() as i32 + paso - 1) / paso * paso;
        let alto_r = ((hmax.ceil() as i32 + paso - 1) / paso * paso).min(wh as i32);
        // Quieto: la region es la forma misma (cuerpo redondeado + franja de las orejas), asi los
        // clics cerca del borde llegan a la ventana de atras.
        let quieto = (isla.w.x - isla.w.objetivo).abs() < 0.5 && (isla.h.x - isla.h.objetivo).abs() < 0.5 && isla.w.v.abs() < 1.0 && isla.h.v.abs() < 1.0;
        let reg = if quieto {
            let (l, r) = ((bx - er).floor() as i32, (bx + bw + er).ceil() as i32);
            (l.max(0), 0, r.min(ww as i32), (bh.ceil() as i32 + 1).min(wh as i32))
        } else {
            ((medio - mitad).max(0), 0, (medio + mitad).min(ww as i32), alto_r)
        };
        if reg != isla.region {
            isla.region = reg;
            let rgn = if quieto {
                let (x0, x1) = (bx.floor() as i32, (bx + bw).ceil() as i32);
                let cuerpo = CreateRoundRectRgn(x0, -(2.0 * rb) as i32, x1 + 1, reg.3 + 1, (2.0 * rb) as i32, (2.0 * rb) as i32);
                let orejas = CreateRectRgn(reg.0, 0, reg.2, er.ceil() as i32);
                let _ = CombineRgn(cuerpo, cuerpo, orejas, RGN_OR);
                let _ = DeleteObject(orejas);
                cuerpo
            } else {
                CreateRectRgn(reg.0, reg.1, reg.2, reg.3)
            };
            let _ = SetWindowRgn(isla.hwnd, rgn, false);
        }
    }
    isla.sucio = remedir;
}

/// La forma del notch: orejas concavas que lo unen al borde, costados, esquinas de abajo y un
/// borde inferior que puede combearse (`comba`, en pixeles, positivo hacia abajo).
/// Color de relleno del notch (el dock con forma de notch usa el mismo para que combinen).
/// Notch y dock van casi solidos: Windows desenfoca la ventana entera y no su forma, y sin
/// desenfoque lo de atras estorba para leer.
/// Las partes del notch para un lector de pantalla.
fn para_leer(isla: &Isla, zonas: &[(String, D2D_RECT_F)], arriba: D2D_RECT_F) -> Vec<crate::lector::Pieza> {
    use crate::lector::{Pieza, Tipo};
    let mut v = vec![Pieza { marcada: Some(isla.abierto), ..Pieza::nueva(arriba, Tipo::Boton) }];
    v.extend(crate::lector::de_zonas(zonas, |k| {
        let id = k.rsplit(':').next().unwrap_or("");
        Some(match k.as_str() {
            k if k.starts_with("mini:") || k == "nt:cuerpo" => return None,
            "slider:nt:vol" => (crate::i18n::tr("Volumen").into(), Tipo::Deslizador, false),
            "slider:nt:bri" => (crate::i18n::tr("Brillo").into(), Tipo::Deslizador, false),
            "slider:nt:seek" => (crate::i18n::tr("Línea de tiempo").into(), Tipo::Deslizador, false),
            "media:prev" => (crate::i18n::tr("Anterior").into(), Tipo::Boton, false),
            "media:play" => (crate::i18n::tr("Reproducir o pausar").into(), Tipo::Boton, false),
            "media:next" => (crate::i18n::tr("Siguiente").into(), Tipo::Boton, false),
            k if k.starts_with("nt:tab:") => (crate::notch_vistas::corto(id), Tipo::Pestana, isla.pestana == id),
            k if k.starts_with("noti:borrar:") => (crate::i18n::tr("Borrar").into(), Tipo::Boton, false),
            k if k.starts_with("ven:cerrar:") => (crate::i18n::tr("Cerrar").into(), Tipo::Boton, false),
            _ => (String::new(), Tipo::Boton, false),
        })
    }));
    v
}

pub(crate) fn sin_vidrio(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a.max(0.96), ..c }
}

pub(crate) fn color_fondo(a: &App) -> D2D1_COLOR_F {
    let n = &a.cfg.notch;
    let tm = crate::tema::por_id(&a.cfg.barra.estilo);
    if tm.refinado {
        return sin_vidrio(tm.barra);
    }
    let op = n.opacidad.clamp(0.3, 1.0);
    // Tinte automatico: negro con un toque del color del fondo de pantalla.
    if n.auto_notch {
        if let Some(c) = crate::colores_auto::oscuro(op) {
            return c;
        }
    }
    let (r, g, b) = crate::config::color(if n.color.is_empty() { "#000000" } else { &n.color });
    rgba(r * op, g * op, b * op, op)
}

pub(crate) fn forma(dc: &ID2D1DeviceContext, x0: f32, w: f32, h: f32, r: f32, rb: f32, comba: f32) -> Option<ID2D1Geometry> {
    unsafe {
        let fab = dc.GetFactory().ok()?;
        let geo = fab.CreatePathGeometry().ok()?;
        let s = geo.Open().ok()?;
        let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let k = 0.5523;
        let (izq, der) = (x0, x0 + w);
        s.BeginFigure(p(izq - r, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        // Oreja izquierda (concava).
        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(izq - r + r * k, 0.0), point2: p(izq, r - r * k), point3: p(izq, r) });
        s.AddLine(p(izq, (h - rb).max(r)));
        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(izq, h - rb + rb * k), point2: p(izq + rb - rb * k, h), point3: p(izq + rb, h) });
        // Borde de abajo: curva suave con la comba al centro.
        let (a, b) = (izq + rb, der - rb);
        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(a + (b - a) * 0.3, h + comba), point2: p(a + (b - a) * 0.7, h + comba), point3: p(b, h) });
        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(der - rb + rb * k, h), point2: p(der, h - rb + rb * k), point3: p(der, (h - rb).max(r)) });
        s.AddLine(p(der, r));
        // Oreja derecha.
        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(der, r - r * k), point2: p(der + r - r * k, 0.0), point3: p(der + r, 0.0) });
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close().ok()?;
        geo.cast().ok()
    }
}

/// Lo que va dentro de la forma en cada vista.
/// La fila de arriba: [caratula] hora [ondas]. Con un aviso o una cancion debajo conserva el ancho del
/// reposo, asi nada de lo que ya estaba se mueve de su lugar.
fn fila_reposo(a: &App, isla: &mut Isla, dc: &ID2D1DeviceContext, vista: &Vista, bx: f32, bw: f32, h0: f32) {
    let d = isla.d;
    let n = &a.cfg.notch;
    let blanco = crate::notch_vistas::blanco;
    let cx = bx + bw / 2.0;
    let bw = if *vista == Vista::Abierto { bw } else { bw.min(ancho_reposo(a, d) + 18.0 * d * isla.sobre_k.x.clamp(0.0, 1.0) * (*vista == Vista::Reposo) as u8 as f32) };
    let bx = cx - bw / 2.0;
    let y_barra = a.cfg.barra.margen_arriba as f32 * d;
    let fila = rect(bx, y_barra, bx + bw, h0);
    let estilo = a.cfg.iconos.estilo.clone();
    let icono = |tam: f32| render::icon_format(&a.gpu, &estilo, tam).ok();
    let media = de_interes(a);
    // Fila: [caratula] hora [ondas], centrada.
    let mut piezas = 0.0;
    let f = fmt(a, 14.0 * d, 600);
    let hora = texto_hora(a);
    let hw = if n.hora { f.as_ref().map(|f| render::medir(&a.gpu.dwrite, f, &hora)).unwrap_or(0.0) } else { 0.0 };
    piezas += hw;
    let ptos = puntos(a);
    let wp = ancho_puntos(ptos.len(), d);
    piezas += wp;
    let suena = media.as_ref().filter(|m| m.reproduciendo);
    let lado = (h0 - y_barra - 12.0 * d).max(12.0 * d);
    // Mientras la forma crece no caben: aparecen cuando hay lugar, nunca sobre la hora.
    let cabe = |art: bool, on: bool| *vista == Vista::Abierto || hw + if art { 2.0 * (lado + 18.0 * d) } else if on { 2.0 * 40.0 * d } else { 0.0 } <= bw;
    let con_art = suena.is_some() && n.caratula && cabe(true, false);
    let con_ondas = suena.is_some() && n.ondas && cabe(n.caratula, true);
    if con_art {
        piezas += lado + 12.0 * d;
    }
    if con_ondas {
        piezas += 22.0 * d + 12.0 * d;
    }
    // En reposo la caratula y las ondas van a los extremos (como un notch de verdad).
    let extremos = *vista != Vista::Abierto && piezas > 0.0;
    let mut x = if extremos && (con_art || con_ondas) { bx + 14.0 * d } else { cx - piezas / 2.0 };
    let ym = (fila.top + fila.bottom) / 2.0;
    if con_art {
        if let Some((k, datos)) = suena.and_then(|m| m.portada.clone()) {
            if !isla.imagenes.contains_key(&k) {
                if isla.imagenes.len() > 8 {
                    isla.imagenes.clear();
                }
                if let Some(b) = render::bitmap_bytes(dc, &datos) {
                    isla.imagenes.insert(k.clone(), b);
                }
            }
            if let Some(b) = isla.imagenes.get(&k) {
                render::dibujar_imagen(dc, b, rect(x, ym - lado / 2.0, x + lado, ym + lado / 2.0), 6.0 * d);
            }
        } else if let Some(fi) = icono(lado * 0.7) {
            render::draw_icono(dc, &a.gpu.dwrite, &fi, &crate::iconos::glifo(&estilo, "musica").to_string(), rect(x, ym - lado / 2.0, x + lado, ym + lado / 2.0), blanco(0.8));
        }
        x += lado + 12.0 * d;
    }
    if n.hora {
        if let Some(f) = f.as_ref() {
            let hx = if extremos && (con_art || con_ondas) { cx - hw / 2.0 } else { x };
            texto(dc, f, &hora, rect(hx - 2.0, fila.top, hx + hw + 2.0, fila.bottom), blanco(0.96), DWRITE_TEXT_ALIGNMENT_CENTER);
            x = hx + hw + 12.0 * d;
        }
    }
    // Camara o microfono en uso.
    for (i, c) in ptos.iter().enumerate() {
        let px = x - if n.hora { 2.0 * d } else { 0.0 } + (i as f32 * 10.0 + 3.0) * d;
        if let Ok(b) = render::pincel(dc, c) {
            unsafe { dc.FillEllipse(&D2D1_ELLIPSE { point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: px, y: ym }, radiusX: 3.2 * d, radiusY: 3.2 * d }, &b) };
        }
    }
    x += wp;
    // Lo que va de una copia, una descarga o una conversion: un hilo al pie.
    if let Some((_, Some(f))) = crate::notch_vivo::resumen().filter(|_| n.en_vivo && *vista != Vista::Abierto) {
        let (x0, x1, y) = (bx + 16.0 * d, bx + bw - 16.0 * d, h0 - 3.0 * d);
        crate::medida::barra(dc, rect(x0, y - 1.0 * d, x1, y + 1.0 * d), f, blanco(0.16), crate::medida::relleno());
    }
    if con_ondas {
        let ox = if extremos { bx + bw - 14.0 * d - 22.0 * d } else { x };
        ondas(a, dc, ox, ym, 22.0 * d, lado * 0.7, d);
    }
}

#[allow(clippy::too_many_arguments)]
fn contenido(a: &App, isla: &mut Isla, dc: &ID2D1DeviceContext, vista: &Vista, bx: f32, bw: f32, bh: f32, h0: f32, ancho_v: f32, zonas: &mut Vec<(String, D2D_RECT_F)>, cw: f32, ch: f32) {
    let d = isla.d;
    let n = &a.cfg.notch;
    let blanco = crate::notch_vistas::blanco;
    let y_barra = a.cfg.barra.margen_arriba as f32 * d;
    let fila = rect(bx, y_barra, bx + bw, h0);
    let cx = bx + bw / 2.0;
    let estilo = a.cfg.iconos.estilo.clone();
    let icono = |tam: f32| render::icon_format(&a.gpu, &estilo, tam).ok();
    let media = de_interes(a);
    if *vista == Vista::Abierto || (con_fila(vista) && !isla.fila_fija) {
        fila_reposo(a, isla, dc, vista, bx, bw, h0);
    }
    match vista {
        Vista::Reposo => {}
        Vista::Abierto => {
            pestanas(a, isla, dc, h0, ancho_v, zonas);
            // El widget elegido, ya dibujado en su lienzo.
            if let Some((bmp, _, _)) = isla.lienzo.as_ref() {
                let ox = ancho_v / 2.0 - cw / 2.0;
                let oy = h0 + alto_pestanas(a, &isla.pestana, d);
                let r = rect(ox, oy, ox + cw, oy + ch);
                unsafe {
                    dc.DrawBitmap(bmp, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                }
            }
        }
        Vista::Dispositivo => {
            let (ic, titulo, detalle) = SONDEO.with(|s| s.borrow().disp.clone());
            let ym = (fila.top + fila.bottom) / 2.0;
            placa(dc, bx + 25.0 * d, ym, ((fila.bottom - fila.top) / 2.0 - 3.0 * d).min(13.0 * d));
            if let Some(fi) = icono(15.0 * d) {
                render::draw_icono(dc, &a.gpu.dwrite, &fi, &crate::iconos::glifo(&estilo, &ic).to_string(), rect(bx + 14.0 * d, ym - 10.0 * d, bx + 36.0 * d, ym + 10.0 * d), crate::tema::acento_a(1.0));
            }
            // Bluetooth: boton para que ese dispositivo no avise mas.
            let mut der = bx + bw - 14.0 * d;
            if ic == "bluetooth" {
                let r = rect(der - 116.0 * d, ym - 11.0 * d, der, ym + 11.0 * d);
                let enc = isla.zona.as_deref() == Some("nt:btno");
                if let Ok(b) = render::pincel(dc, &blanco(if enc { 0.26 } else { 0.14 })) {
                    unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 11.0 * d, radiusY: 11.0 * d }, &b) };
                }
                if let Some(f) = fmt(a, 11.5 * d, 600) {
                    texto(dc, &f, crate::i18n::tr("No mostrar más"), rect(r.left + 6.0 * d, r.top, r.right - 6.0 * d, r.bottom), blanco(0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push(("nt:btno".into(), r));
                der = r.left - 10.0 * d;
            }
            let det_w = if ic == "campana" { 150.0 * d } else { 96.0 * d };
            if let Some(f) = fmt(a, 13.0 * d, 650) {
                texto(dc, &f, &titulo, rect(bx + 44.0 * d, fila.top, der - det_w - 4.0 * d, fila.bottom), blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = fmt(a, 12.0 * d, 500) {
                texto(dc, &f, &detalle, rect(der - det_w, fila.top, der, fila.bottom), blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        Vista::Volumen | Vista::Brillo => {
            let (v, mudo) = if *vista == Vista::Brillo {
                (SONDEO.with(|s| s.borrow().brillo).unwrap_or(0) as f32 / 100.0, false)
            } else {
                SONDEO.with(|s| s.borrow().volumen).map(|(v, m)| (v / 100.0, m)).unwrap_or((0.0, false))
            };
            let ym = (fila.top + fila.bottom) / 2.0;
            let ic = if *vista == Vista::Brillo { "brillo" } else if mudo { "volumen_mute" } else { "volumen" };
            if let Some(fi) = icono(16.0 * d) {
                render::draw_icono(dc, &a.gpu.dwrite, &fi, &crate::iconos::glifo(&estilo, ic).to_string(), rect(bx + 14.0 * d, ym - 10.0 * d, bx + 36.0 * d, ym + 10.0 * d), if mudo { crate::tema::estado(crate::tema::Estado::Peligro) } else { blanco(0.95) });
            }
            let (x0, x1) = (bx + 46.0 * d, bx + bw - 54.0 * d);
            let relleno = if mudo { blanco(0.35) } else { crate::medida::relleno() };
            crate::medida::barra(dc, rect(x0, ym - 4.0 * d, x1, ym + 4.0 * d), v, blanco(0.18), relleno);
            if let Some(f) = fmt(a, 12.5 * d, 600) {
                texto(dc, &f, &format!("{} %", (v.clamp(0.0, 1.0) * 100.0).round()), rect(x1 + 2.0 * d, fila.top, bx + bw - 12.0 * d, fila.bottom), blanco(0.8), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        Vista::Cancion => {
            let Some(m) = media.as_ref() else { return };
            let lado = 56.0 * d;
            let (x, y) = (bx + 16.0 * d, h0 + 4.0 * d);
            if let Some((k, datos)) = m.portada.clone() {
                if !isla.imagenes.contains_key(&k) {
                    if let Some(b) = render::bitmap_bytes(dc, &datos) {
                        isla.imagenes.insert(k.clone(), b);
                    }
                }
                if let Some(b) = isla.imagenes.get(&k) {
                    render::dibujar_imagen(dc, b, rect(x, y, x + lado, y + lado), 10.0 * d);
                }
            }
            let tx = x + lado + 14.0 * d;
            if let Some(f) = fmt(a, 15.0 * d, 650) {
                texto(dc, &f, &m.titulo, rect(tx, y + 4.0 * d, bx + bw - 16.0 * d, y + 26.0 * d), blanco(0.97), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = fmt(a, 12.5 * d, 450) {
                let quien = if m.app.is_empty() { m.artista.clone() } else if m.artista.is_empty() { m.app.clone() } else { format!("{} · {}", m.artista, m.app) };
                texto(dc, &f, &quien, rect(tx, y + 28.0 * d, bx + bw - 16.0 * d, y + 48.0 * d), blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
        Vista::Aviso => {
            let Some(noti) = crate::notificaciones::ultima_capsula() else { return };
            // Todo va debajo de la fila de siempre: la hora y lo que suena no se mueven.
            let y = h0 + 8.0 * d;
            placa(dc, bx + 36.0 * d, y + 21.0 * d, 18.0 * d);
            if let Some(fi) = icono(17.0 * d) {
                render::draw_icono(dc, &a.gpu.dwrite, &fi, &crate::iconos::glifo(&estilo, "campana").to_string(), rect(bx + 20.0 * d, y + 5.0 * d, bx + 52.0 * d, y + 37.0 * d), crate::tema::acento_a(1.0));
            }
            let (tx, der) = (bx + 66.0 * d, bx + bw - 20.0 * d);
            let mut fin = der;
            if let Some(f) = fmt(a, 11.5 * d, 550) {
                let quien = format!("{} · {}", noti.app, crate::i18n::tr("ahora"));
                let w = render::medir(&a.gpu.dwrite, &f, &quien).min((der - tx) * 0.5) + 2.0 * d;
                texto(dc, &f, &quien, rect(der - w, y, der, y + 22.0 * d), blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
                fin = der - w - 10.0 * d;
            }
            let (titulo, cuerpo) = if noti.titulo.trim().is_empty() { (noti.cuerpo.as_str(), "") } else { (noti.titulo.as_str(), noti.cuerpo.as_str()) };
            if let Some(f) = fmt(a, 14.5 * d, 650) {
                texto(dc, &f, titulo, rect(tx, y, fin, y + 22.0 * d), blanco(0.97), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = fmt(a, 12.5 * d, 450) {
                texto(dc, &f, &cuerpo.replace(['\r', '\n'], " "), rect(tx, y + 23.0 * d, der, y + 43.0 * d), blanco(0.65), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let _ = bh;
        }
    }
}

/// Circulo tenue del acento detras del icono de lo que acaba de pasar.
fn placa(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32) {
    if let Ok(b) = render::pincel(dc, &crate::tema::acento_a(0.18)) {
        unsafe { dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &b) };
    }
}

/// Ondas de musica: cuatro barras que respiran, cada una a su ritmo.
fn ondas(a: &App, dc: &ID2D1DeviceContext, x: f32, ym: f32, ancho: f32, alto: f32, d: f32) {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t = T0.get_or_init(Instant::now).elapsed().as_secs_f32();
    let n = 4;
    let paso = ancho / n as f32;
    let gw = (paso * 0.55).max(2.0 * d);
    let color = crate::tema::acento_a(1.0);
    let _ = a;
    let Ok(b) = render::pincel(dc, &color) else { return };
    for i in 0..n {
        let f = i as f32;
        let k = 0.5 + 0.5 * ((t * (5.1 + f * 1.7)) + f * 1.3).sin() * ((t * (2.3 + f * 0.9)) + f).cos().abs();
        let hb = (alto * (0.25 + 0.75 * k)).max(gw);
        let xx = x + f * paso + (paso - gw) / 2.0;
        unsafe {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(xx, ym - hb / 2.0, xx + gw, ym + hb / 2.0), radiusX: gw / 2.0, radiusY: gw / 2.0 }, &b);
        }
    }
}

/// Medidas de un grupo en la primera fila y de una pestaña en la segunda.
const G_TAM: f32 = 11.0;
const G_AIRE: f32 = 28.0;
/// Lo minimo de un grupo: que los de nombre corto se puedan tocar igual.
const G_MIN: f32 = 62.0;
const S_TAM: f32 = 11.5;
const S_AIRE: f32 = 20.0;

fn anchos(a: &App, nombres: &[String], tam: f32, aire: f32, d: f32) -> Vec<f32> {
    let Some(f) = fmt(a, tam * d, 600) else { return vec![60.0 * d; nombres.len()] };
    nombres.iter().map(|n| render::medir(&a.gpu.dwrite, &f, n) + aire * d).collect()
}

fn anchos_grupo(a: &App, nombres: &[String], d: f32) -> Vec<f32> {
    anchos(a, nombres, G_TAM, G_AIRE, d).into_iter().map(|w| w.max(G_MIN * d)).collect()
}

/// Las pestañas del grupo abierto, si son varias (una sola no necesita segunda fila).
fn hermanas(a: &App, id: &str) -> Vec<String> {
    let g = crate::notch_vistas::grupo(id);
    crate::notch_vistas::grupos(&a.cfg.notch.widgets).into_iter().find(|x| x.0 == g).map(|x| x.1).filter(|l| l.len() > 1).unwrap_or_default()
}

fn alto_pestanas(a: &App, id: &str, d: f32) -> f32 {
    (PESTANAS + if hermanas(a, id).is_empty() { 0.0 } else { SUBPESTANAS }) * d
}

fn ancho_pestanas(a: &App, id: &str, d: f32) -> f32 {
    let g: Vec<String> = crate::notch_vistas::grupos(&a.cfg.notch.widgets).iter().map(|x| crate::i18n::tr(x.0).to_string()).collect();
    let s: Vec<String> = hermanas(a, id).iter().map(|x| crate::notch_vistas::corto(x)).collect();
    anchos_grupo(a, &g, d).iter().sum::<f32>().max(anchos(a, &s, S_TAM, S_AIRE, d).iter().sum())
}

/// Pestañas del notch abierto: arriba los grupos por su nombre (el indicador se desliza como una
/// gota entre ellos) y, debajo, lo que hay dentro del grupo abierto.
fn pestanas(a: &App, isla: &mut Isla, dc: &ID2D1DeviceContext, h0: f32, ancho_v: f32, zonas: &mut Vec<(String, D2D_RECT_F)>) {
    let d = isla.d;
    let grupos = crate::notch_vistas::grupos(&a.cfg.notch.widgets);
    if grupos.is_empty() {
        return;
    }
    let abierto = crate::notch_vistas::grupo(&isla.pestana);
    let nombres: Vec<String> = grupos.iter().map(|g| crate::i18n::tr(g.0).to_string()).collect();
    let an = anchos_grupo(a, &nombres, d);
    let total: f32 = an.iter().sum();
    let x0 = ancho_v / 2.0 - total / 2.0;
    let (y, alto) = (h0 + 6.0 * d, 44.0 * d);
    let pastilla = |r: D2D_RECT_F, al: f32| {
        if let Ok(b) = render::pincel(dc, &crate::notch_vistas::blanco(al)) {
            let rad = ((r.bottom - r.top) / 2.0).min(14.0 * d);
            unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b) };
        }
    };
    if let Some(i) = grupos.iter().position(|g| g.0 == abierto) {
        let centro = x0 + an[..i].iter().sum::<f32>() + an[i] / 2.0;
        if isla.tab_x.x == 0.0 {
            isla.tab_x.fijar(centro);
            isla.tab_w.fijar(an[i]);
        }
        isla.tab_x.ir(centro);
        isla.tab_w.ir(an[i]);
        // Mientras viaja se alarga y se afina un poco: se lee como liquido.
        let v = isla.tab_x.v.abs();
        let (w, h) = (isla.tab_w.x + (v * 0.025).min(20.0 * d), alto - (v * 0.004).min(6.0 * d));
        let (cx, cy) = (isla.tab_x.x, y + alto / 2.0);
        pastilla(rect((cx - w / 2.0).max(x0), cy - h / 2.0, (cx + w / 2.0).min(x0 + total), cy + h / 2.0), 0.12);
    }
    let sobre = isla.zona.clone().unwrap_or_default();
    let tinte = |elegida: bool, k: &str| crate::notch_vistas::blanco(if elegida { 1.0 } else if sobre == k { 0.9 } else { 0.58 });
    let mut x = x0;
    for ((g, n), w) in grupos.iter().zip(&nombres).zip(&an) {
        let r = rect(x, y, x + w, y + alto);
        let k = format!("nt:grupo:{}", g.0);
        let elegida = g.0 == abierto;
        // Icono arriba y nombre debajo: se reconoce de reojo y no hay que adivinar.
        if let Ok(f) = render::icon_format(&a.gpu, &a.cfg.iconos.estilo, 17.0 * d) {
            let c = if elegida { crate::tema::acento_a(1.0) } else { tinte(false, &k) };
            render::draw_icono(dc, &a.gpu.dwrite, &f, &crate::iconos::glifo(&a.cfg.iconos.estilo, crate::notch_vistas::icono_grupo(g.0)).to_string(), rect(r.left, r.top + 4.0 * d, r.right, r.top + 25.0 * d), c);
        }
        if let Some(f) = fmt(a, G_TAM * d, 600) {
            texto(dc, &f, n, rect(r.left, r.top + 25.0 * d, r.right, r.bottom - 4.0 * d), tinte(elegida, &k), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        zonas.push((k, r));
        x += w;
    }
    let subs = hermanas(a, &isla.pestana);
    let nombres: Vec<String> = subs.iter().map(|s| crate::notch_vistas::corto(s)).collect();
    let an = anchos(a, &nombres, S_TAM, S_AIRE, d);
    let mut x = ancho_v / 2.0 - an.iter().sum::<f32>() / 2.0;
    let y = h0 + (PESTANAS - 2.0) * d;
    for ((id, n), w) in subs.iter().zip(&nombres).zip(&an) {
        let r = rect(x, y, x + w, y + 24.0 * d);
        let k = format!("nt:tab:{id}");
        let elegida = *id == isla.pestana;
        if let Some(f) = fmt(a, S_TAM * d, 600) {
            texto(dc, &f, n, r, tinte(elegida, &k), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        if elegida {
            if let Ok(b) = render::pincel(dc, &crate::tema::acento_a(1.0)) {
                let (cx, m) = ((r.left + r.right) / 2.0, (w - S_AIRE * d) / 2.0);
                unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - m, r.bottom - 2.0 * d, cx + m, r.bottom), radiusX: d, radiusY: d }, &b) };
            }
        }
        zonas.push((k, r));
        x += w;
    }
}

// ---------------------------------------------------------------------------------------------
// Mouse

fn zona_en(isla: &Isla, x: f32, y: f32) -> Option<String> {
    // Como en la barra: gana la primera que calza. El cuerpo (fondo) y las miniaturas no toman clics.
    let dentro = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    isla.zonas
        .iter()
        .find(|(k, r)| k != "nt:cuerpo" && !k.starts_with("mini:") && dentro(r))
        .map(|(k, _)| k.clone())
        .or_else(|| isla.zonas.iter().find(|(k, r)| k == "nt:cuerpo" && dentro(r)).map(|(k, _)| k.clone()))
}

fn rect_zona(hwnd: HWND, zona: &str) -> Option<D2D_RECT_F> {
    con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| i.zonas.iter().find(|(k, _)| k == zona).map(|(_, r)| *r))).flatten()
}

/// Redibuja ya (el contenido cambio por algo que hizo la persona).
fn refrescar(hwnd: HWND) {
    con_islas(|v| {
        if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
            i.sucio = true;
        }
    });
    pintar(hwnd);
}

/// Aplica el slider que se arrastra. `fin`: se solto (lo que se aplica solo al final, como saltar
/// en la cancion, va recien ahi).
fn aplicar_arrastre(hwnd: HWND, x: f32, fin: bool) {
    let Some(zona) = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| i.arrastre.zona.clone())).flatten() else { return };
    let Some(r) = rect_zona(hwnd, &zona) else { return };
    let frac = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
    con_islas(|v| {
        if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
            i.arrastre.frac = frac;
        }
    });
    thread_local! { static ULTIMO_BRILLO: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; }
    match zona.as_str() {
        "slider:nt:vol" => crate::audio::fijar(false, frac * 100.0),
        "slider:nt:bri" => {
            // El brillo por WMI o DDC es lento: mientras se arrastra se manda cada 120 ms y al soltar.
            let toca = fin || ULTIMO_BRILLO.with(|u| u.get().is_none_or(|t| t.elapsed() > Duration::from_millis(120)));
            if toca {
                ULTIMO_BRILLO.with(|u| u.set(Some(Instant::now())));
                if crate::brillo::interno().is_some() {
                    crate::brillo::fijar_interno((frac * 100.0).round() as u32);
                } else {
                    crate::con_app(|a| {
                        for n in 0..a.brillo.leer().len() {
                            a.brillo.fijar(n, frac * 100.0);
                        }
                    });
                }
            }
        }
        "slider:nt:seek" => {
            if fin {
                crate::con_app(|a| {
                    if let Some(m) = a.media.leer() {
                        a.media.orden(crate::media::Orden::Ir(m.duracion * frac as f64));
                    }
                });
            }
        }
        // Sliders de los widgets de Vantel: los atiende su propio codigo en cada movimiento.
        _ => {
            crate::con_app(|a| crate::desplegables::clic(a, &zona, frac));
        }
    }
    refrescar(hwnd);
}

/// Si quedo un campo de texto activo (notas, tareas), el notch toma el teclado.
fn tomar_teclado(hwnd: HWND) {
    if crate::con_app(|a| a.campo.is_some()).unwrap_or(false) {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
            SetTimer(hwnd, T_CURSOR, 265, None);
        }
    }
}

fn abrir(hwnd: HWND) {
    let primera = crate::con_app(|a| a.cfg.notch.widgets.first().cloned()).flatten();
    // Sin widgets elegidos no hay nada que abrir.
    if primera.is_none() {
        return;
    }
    con_islas(|v| {
        if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
            if i.abierto {
                return;
            }
            i.abierto = true;
            if i.pestana.is_empty() || !crate::con_app(|a| a.cfg.notch.widgets.contains(&i.pestana)).unwrap_or(false) {
                i.pestana = primera.clone().unwrap_or_default();
            }
            i.tab_x.fijar(0.0);
        }
    });
    // El clic que lo abrio ya paso: no cuenta como uno de afuera.
    let _ = hubo_clic();
    unsafe {
        SetTimer(hwnd, T_FUERA, 60, None);
    }
    actualizar_vistas();
    pintar(hwnd);
}

/// Abre el notch en una pestaña (y le da el teclado si hay algo que escribir). False si no se puede: esta
/// apagado, no tiene esa pestaña o lo tapa una app en pantalla completa.
pub fn abrir_pestana(id: &str) -> bool {
    if !crate::con_app(|a| a.cfg.notch.activo && a.cfg.notch.widgets.iter().any(|w| w == id)).unwrap_or(false) {
        return false;
    }
    let Some(h) = con_islas(|v| v.first_mut().map(|i| (i.hwnd, i.pestana = id.to_string(), i.sucio = true).0)).flatten().filter(|h| unsafe { IsWindowVisible(*h) }.as_bool()) else { return false };
    abrir(h);
    actualizar_vistas();
    pintar(h);
    tomar_teclado(h);
    true
}

fn cerrar(hwnd: HWND) {
    con_islas(|v| {
        if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
            i.abierto = false;
        }
    });
    unsafe {
        let _ = KillTimer(hwnd, T_FUERA);
    }
    actualizar_vistas();
    pintar(hwnd);
}

thread_local! {
    /// El notch que esta recibiendo algo arrastrado (0 = ninguno). Mientras, no se recoge solo.
    static RECIBE: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

pub fn es_notch(hwnd: HWND) -> bool {
    con_islas(|v| v.iter().any(|i| i.hwnd == hwnd)).unwrap_or(false)
}

/// Hay algo arrastrandose encima: se abre en el estante, este en la pestaña que este.
pub fn recibir_arrastre(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(hwnd, T_ESPERA);
        let _ = KillTimer(hwnd, T_CERRAR);
    }
    RECIBE.with(|r| r.set(hwnd.0 as isize));
    let cambio = con_islas(|v| {
        let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) else { return false };
        if i.abierto && i.pestana == "estante" {
            return false;
        }
        i.abierto = true;
        i.pestana = "estante".into();
        i.tab_x.fijar(0.0);
        i.sucio = true;
        true
    })
    .unwrap_or(false);
    if cambio {
        unsafe {
            SetTimer(hwnd, T_FUERA, 60, None);
        }
        actualizar_vistas();
        pintar(hwnd);
    }
}

/// El arrastre salio o se solto: se recoge en `ms` si el mouse ya no esta encima.
pub fn fin_arrastre(hwnd: HWND, ms: u32) {
    if RECIBE.with(|r| r.get()) == hwnd.0 as isize {
        unsafe {
            SetTimer(hwnd, T_CERRAR, ms, None);
        }
        actualizar_objetivos();
        refrescar(hwnd);
    }
}

fn arrastrando(hwnd: HWND) -> bool {
    con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).is_some_and(|i| i.arrastre.zona.is_some())).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// Tamaño de cada widget: se arrastra el borde de abajo del notch abierto

struct Tiron {
    hwnd: HWND,
    id: String,
    esquina: bool,
    /// Tamaño y medidas del contenido al empezar, y donde se tomo.
    k: f32,
    ancho: f32,
    alto: f32,
    x: f32,
    y: f32,
}

thread_local! {
    static TIRON: RefCell<Option<Tiron>> = const { RefCell::new(None) };
    static ULTIMO_TIRON: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// El punto esta en el borde que se arrastra: Some(-1 | 1) en una esquina, Some(0) en el medio.
fn en_borde(hwnd: HWND, x: f32, y: f32) -> Option<i32> {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    con_islas(|v| {
        let i = v.iter().find(|i| i.hwnd == hwnd && i.abierto && i.vista == Vista::Abierto && !i.pestana.is_empty())?;
        let (dx, d) = (x - r.right as f32 / 2.0, i.d);
        if dx.abs() > i.w.x / 2.0 || y > i.h.x + 4.0 * d {
            return None;
        }
        if y > i.h.x - 20.0 * d && dx.abs() > i.w.x / 2.0 - 20.0 * d {
            Some(dx.signum() as i32)
        } else {
            (y > i.h.x - 8.0 * d).then_some(0)
        }
    })
    .flatten()
}

fn empezar_tiron(hwnd: HWND, lado: i32, x: f32, y: f32) {
    let Some((id, d, h0)) = crate::con_app(|a| con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| (i.pestana.clone(), i.d, alto_barra(a, i.d)))).flatten()).flatten() else { return };
    let ahora = unsafe { GetMessageTime() } as u32;
    let antes = ULTIMO_TIRON.with(|u| u.replace(ahora));
    if ahora.wrapping_sub(antes) < unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } {
        // Doble clic: vuelve a su tamaño normal.
        fijar_tamano(hwnd, &id, 1.0, false);
        crate::con_app(crate::guardar_cfg);
        return;
    }
    let t = crate::con_app(|a| {
        let cabe = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| cabe_tab(a, i, h0, d))).flatten()?;
        let ((w, h), dp) = tamano_tab(a, &id, d, cabe);
        // Si no cabia entero ya se estaba viendo mas chico de lo pedido.
        let pedido = if crate::notch_vistas::es_especial(&id) { d * propio(a, &id) } else { escala_panel(a, &id, d) };
        Some(Tiron { hwnd, esquina: lado != 0, k: propio(a, &id) * dp / pedido, ancho: w, alto: h.max(1.0), x, y, id: id.clone() })
    })
    .flatten();
    if t.is_some() {
        TIRON.with(|x| *x.borrow_mut() = t);
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
        }
    }
}

fn mover_tiron(x: f32, y: f32) -> bool {
    let Some((hwnd, id, k)) = TIRON.with(|t| {
        t.borrow().as_ref().map(|t| {
            let dy = y - t.y;
            let crece = if t.esquina {
                // La esquina sigue al mouse sobre la diagonal, sin deformar el contenido.
                let (m, dx) = (t.ancho / 2.0, (x - t.x) * if t.x > centro(t.hwnd) { 1.0 } else { -1.0 });
                (dx * m + dy * t.alto) / (m * m + t.alto * t.alto)
            } else {
                dy / t.alto
            };
            (t.hwnd, t.id.clone(), t.k * (1.0 + crece))
        })
    }) else {
        return false;
    };
    fijar_tamano(hwnd, &id, k, true);
    true
}

fn centro(hwnd: HWND) -> f32 {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    r.right as f32 / 2.0
}

fn soltar_tiron() -> bool {
    if TIRON.with(|t| t.borrow_mut().take()).is_none() {
        return false;
    }
    crate::con_app(crate::guardar_cfg);
    true
}

/// `pegado`: la forma va justo con el mouse (arrastrando); si no, llega con su resorte.
fn fijar_tamano(hwnd: HWND, id: &str, k: f32, pegado: bool) {
    let k = (k.clamp(crate::config::PANEL_MIN, crate::config::PANEL_MAX) * 100.0).round() / 100.0;
    crate::con_app(|a| {
        let clave = crate::config::clave_panel(id).to_string();
        if (k - 1.0).abs() < 0.005 {
            a.cfg.tamanos.remove(&clave);
        } else {
            a.cfg.tamanos.insert(clave, k);
        }
        con_islas(|v| {
            if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                i.sucio = true;
                let (w, h) = objetivo(a, i);
                if pegado {
                    i.w.fijar(w);
                    i.h.fijar(h);
                } else {
                    i.w.ir(w);
                    i.h.ir(h);
                }
            }
        });
    });
    pintar(hwnd);
}

/// Ctrl+V en la app que se estaba usando: el notch nunca le quita el foco.
pub fn pegar_atras() {
    std::thread::spawn(|| unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        std::thread::sleep(Duration::from_millis(90));
        let t = |vk: VIRTUAL_KEY, arriba: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if arriba { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
        let v = VIRTUAL_KEY(b'V' as u16);
        SendInput(&[t(VK_CONTROL, false), t(v, false), t(v, true), t(VK_CONTROL, true)], std::mem::size_of::<INPUT>() as i32);
    });
}

/// El boton esta apretado, o se apreto desde la ultima vez que se pregunto: un clic corto cabe entero entre
/// dos vueltas del reloj y el notch se quedaba abierto.
fn hubo_clic() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8001 != 0 }
}

fn cursor_dentro(hwnd: HWND) -> bool {
    if arrastrando(hwnd) || TIRON.with(|t| t.borrow().is_some()) {
        return true;
    }
    let mut p = POINT::default();
    let mut r = RECT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let reg = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| i.region)).flatten().unwrap_or((0, 0, 0, 0));
    let (x, y) = (p.x - r.left, p.y - r.top);
    x >= reg.0 && x < reg.2 && y >= reg.1 && y < reg.3
}

fn clic(hwnd: HWND, zona: &str, x: f32) {
    if let Some(g) = zona.strip_prefix("nt:grupo:") {
        // El grupo que ya esta abierto se queda donde esta.
        let actual = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| i.pestana.clone())).flatten().unwrap_or_default();
        let destino = crate::con_app(|a| crate::notch_vistas::grupos(&a.cfg.notch.widgets).into_iter().find(|x| x.0 == g).and_then(|x| if x.1.contains(&actual) { None } else { x.1.first().cloned() })).flatten();
        if let Some(id) = destino {
            clic(hwnd, &format!("nt:tab:{id}"), x);
        }
        return;
    }
    if let Some(id) = zona.strip_prefix("nt:tab:") {
        con_islas(|v| {
            if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                i.pestana = id.to_string();
            }
        });
        actualizar_vistas();
        pintar(hwnd);
        return;
    }
    // Aviso de Bluetooth: «No mostrar más» para ese dispositivo.
    if zona == "nt:btno" {
        let nombre = SONDEO.with(|s| s.borrow().disp.1.clone());
        if !crate::con_app(|a| a.cfg.notch.disp_silenciados.contains(&nombre)).unwrap_or(true) {
            alternar_avisos_bt(&nombre);
        }
        SONDEO.with(|s| {
            let mut s = s.borrow_mut();
            s.disp = ("campana".into(), nombre, crate::i18n::tr("Ya no avisará").into());
            s.disp_hasta = Some(Instant::now() + Duration::from_millis(1800));
        });
        actualizar_vistas();
        pintar_todo();
        return;
    }
    if let Some(nombre) = zona.strip_prefix("nt:btav:") {
        alternar_avisos_bt(nombre);
        refrescar(hwnd);
        return;
    }
    if zona == "nt:cuerpo" && con_islas(|v| v.iter().any(|i| i.hwnd == hwnd && aviso_noti(i))).unwrap_or(false) {
        // Clic en una notificacion: a su programa, no al notch. Solo si no se sabe cual es se abre el notch.
        let noti = crate::notificaciones::ultima_capsula();
        SONDEO.with(|s| s.borrow_mut().aviso_hasta = None);
        crate::notificaciones::cerrar_capsula();
        if noti.is_some_and(|n| crate::notificaciones::abrir_programa(&n)) {
            actualizar_vistas();
            pintar_todo();
            return;
        }
    }
    if zona == "nt:cuerpo" {
        // Clic en el aviso de Bluetooth: se abre en la pestaña de dispositivos.
        con_islas(|v| {
            if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                if !i.abierto && aviso_bt(i) {
                    i.pestana = "bluetooth_nt".into();
                }
            }
        });
        let (abierto, modo) = (con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| i.abierto)).flatten().unwrap_or(false), crate::con_app(|a| a.cfg.notch.abrir.clone()).unwrap_or_default());
        if !abierto {
            abrir(hwnd);
        } else if modo == "clic" {
            // Clic en la franja de arriba (la hora) lo recoge.
            cerrar(hwnd);
        }
        return;
    }
    // Escritorios virtuales: «×» de una tarjeta.
    if let Some(i) = zona.strip_prefix("nt:escx:").and_then(|i| i.parse::<usize>().ok()) {
        crate::escritorios::cerrar(i);
        std::thread::sleep(Duration::from_millis(250));
        refrescar(hwnd);
        return;
    }
    if let Some(k) = zona.strip_prefix("nt:esc:") {
        match k {
            "nuevo" => crate::escritorios::crear(),
            "cerrar" => crate::escritorios::cerrar_actual(),
            i => {
                if let Ok(i) = i.parse::<usize>() {
                    crate::escritorios::ir(i);
                }
            }
        }
        // El registro tarda un momento en anotar el cambio.
        std::thread::sleep(Duration::from_millis(250));
        refrescar(hwnd);
        return;
    }
    if let Some(k) = zona.strip_prefix("nt:vivo:") {
        if k != "--convertir" && k != "--explorador" {
            crate::notch_vivo::abrir(k);
            cerrar(hwnd);
        }
        return;
    }
    if let Some(k) = zona.strip_prefix("nt:aco:") {
        if k == "volver" { crate::acomodar::volver() } else { crate::acomodar::de_la_pantalla(k) }
        refrescar(hwnd);
        return;
    }
    if zona == "nt:espejo" {
        crate::notch_vivo::espejo(!crate::notch_vivo::espejo_encendido());
        refrescar(hwnd);
        return;
    }
    // Interruptores rapidos.
    if let Some(k) = zona.strip_prefix("nt:sw:") {
        let cerrar_pedido = crate::con_app(|a| crate::interruptores::alternar(a, k)).unwrap_or(false);
        if cerrar_pedido {
            cerrar(hwnd);
        } else {
            refrescar(hwnd);
        }
        return;
    }
    // Portapapeles.
    if let Some(k) = zona.strip_prefix("nt:pp:") {
        if crate::con_app(|a| crate::notch_vistas::clic_copias(a, k)).unwrap_or(false) {
            cerrar(hwnd);
            pegar_atras();
        } else {
            refrescar(hwnd);
        }
        return;
    }
    // Centro de control.
    if let Some(k) = zona.strip_prefix("nt:cc:") {
        match k {
            "wifi" => {
                crate::con_app(|a| {
                    let on = a.radios.leer().wifi;
                    a.radios.wifi(!on);
                });
            }
            "bt" => {
                crate::con_app(|a| {
                    let on = a.radios.leer().bt;
                    a.radios.bt(!on);
                });
            }
            "mic" => crate::audio::alternar_silencio(true),
            "nomolestar" => crate::clic_widget("nomolestar"),
            "activo" => crate::alternar_activo(),
            "captura" => {
                cerrar(hwnd);
                crate::recorte::abrir_con_demora();
                return;
            }
            "grabar" => {
                if crate::grabar::grabando() {
                    crate::grabar::parar();
                } else {
                    cerrar(hwnd);
                    crate::recorte::grabar_con_demora();
                    return;
                }
            }
            "lanzador" => {
                cerrar(hwnd);
                crate::clic_widget("lanzador");
                return;
            }
            "ajustes" => {
                cerrar(hwnd);
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", "notch"]).spawn();
                }
                return;
            }
            _ => {}
        }
        // Las radios cambian en otro hilo: se vuelve a mirar un poco despues.
        crate::con_app(|a| a.radios.actualizar());
        refrescar(hwnd);
        return;
    }
    // "Todo lo de la barra": un widget con panel se abre aqui mismo; el resto hace lo de la barra.
    if let Some(id) = zona.strip_prefix("nt:item:") {
        if let Some(k) = id.strip_prefix("bandeja:") {
            crate::bandeja::clic(k, false);
            return;
        }
        if crate::desplegables::tiene(id) {
            con_islas(|v| {
                if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                    i.pestana = id.to_string();
                }
            });
            actualizar_vistas();
            pintar(hwnd);
        } else {
            crate::clic_widget(id);
            refrescar(hwnd);
        }
        return;
    }
    // Un widget de Vantel: lo atiende su propio codigo, igual que en su desplegable.
    let r = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| i.zonas.iter().find(|(k, _)| k == zona).map(|(_, r)| *r))).flatten();
    let frac = r.map(|r| ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0)).unwrap_or(0.0);
    let (_, cerrar_pedido) = crate::con_app(|a| crate::desplegables::clic(a, zona, frac)).unwrap_or((false, false));
    if cerrar_pedido {
        cerrar(hwnd);
    } else {
        actualizar_vistas();
        pintar(hwnd);
        tomar_teclado(hwnd);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
    let xy = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
            let Some(lado) = en_borde(hwnd, p.x as f32, p.y as f32) else { return DefWindowProcW(hwnd, msg, wp, lp) };
            if let Ok(c) = LoadCursorW(None, if lado == 0 { IDC_SIZENS } else if lado < 0 { IDC_SIZENESW } else { IDC_SIZENWSE }) {
                SetCursor(c);
            }
            LRESULT(1)
        }
        // Rueda sobre las notificaciones: pasa a las anteriores.
        WM_MOUSEWHEEL if wp.0 & 0x0008 == 0 && con_islas(|v| v.iter().any(|i| i.hwnd == hwnd && i.zona.as_deref().is_some_and(|z| z.starts_with("noti:")))).unwrap_or(false) => {
            crate::notificaciones::desplazar(if ((wp.0 >> 16) & 0xFFFF) as i16 > 0 { -1 } else { 1 });
            refrescar(hwnd);
            LRESULT(0)
        }
        // Rueda en el portapapeles: lo mas antiguo.
        WM_MOUSEWHEEL if wp.0 & 0x0008 == 0 && con_islas(|v| v.iter().any(|i| i.hwnd == hwnd && i.abierto && i.pestana == "portapapeles_nt")).unwrap_or(false) => {
            let paso = if ((wp.0 >> 16) & 0xFFFF) as i16 > 0 { -1 } else { 1 };
            crate::con_app(|a| crate::notch_vistas::desplazar_copias(a, paso));
            refrescar(hwnd);
            LRESULT(0)
        }
        // Ctrl + rueda: agranda o achica el widget abierto.
        WM_MOUSEWHEEL if wp.0 & 0x0008 != 0 => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let id = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd && i.abierto).map(|i| i.pestana.clone())).flatten().filter(|p| !p.is_empty());
            if let Some((id, k)) = id.and_then(|id| crate::con_app(|a| propio(a, &id)).map(|k| (id, k))) {
                fijar_tamano(hwnd, &id, k + 0.05 * delta, false);
                crate::con_app(crate::guardar_cfg);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let _ = soltar_tiron();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            if let Some(lado) = en_borde(hwnd, x, y) {
                empezar_tiron(hwnd, lado, x, y);
                return LRESULT(0);
            }
            let z = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| zona_en(i, x, y))).flatten();
            // Fila del estante: puede ser un clic o el comienzo de un arrastre hacia otra ventana.
            let _ = crate::estante::tras_arrastre();
            if let Some(i) = z.as_deref().and_then(|z| z.strip_prefix("es:abrir:")).and_then(|i| i.parse::<usize>().ok()) {
                crate::estante::tomar(i, x as i32, y as i32);
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
            }
            if let Some(z) = z.filter(|z| z.starts_with("slider:")) {
                con_islas(|v| {
                    if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                        i.arrastre.zona = Some(z.clone());
                    }
                });
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                aplicar_arrastre(hwnd, x, false);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = xy();
            match con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| zona_en(i, x, y))).flatten() {
                Some(z) if z.starts_with("nt:item:bandeja:") => crate::bandeja::clic(&z["nt:item:bandeja:".len()..], true),
                _ => {
                    // El notch se recoge para no quedar delante del menu.
                    let m = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).map(|i| i.monitor)).flatten().unwrap_or_default();
                    let _ = KillTimer(hwnd, T_ESPERA);
                    cerrar(hwnd);
                    crate::abrir_menu_barra(m);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if crate::con_app(|a| a.campo.is_some()).unwrap_or(false) {
                crate::tecla_campo(wp.0 as u16);
                refrescar(hwnd);
            } else if wp.0 as u16 == windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0 {
                cerrar(hwnd);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let u = wp.0 as u16;
            let usado = crate::con_app(|a| {
                if let Some(c) = a.campo.as_mut() {
                    c.caracter(u);
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if usado {
                refrescar(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            if mover_tiron(x, y) {
                return LRESULT(0);
            }
            if crate::estante::mover(hwnd, x as i32, y as i32) {
                SetTimer(hwnd, T_CERRAR, 380, None);
                refrescar(hwnd);
                return LRESULT(0);
            }
            // Arrastrando un slider: sigue al mouse aunque salga del notch, y se ve al instante.
            if con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).is_some_and(|i| i.arrastre.zona.is_some())).unwrap_or(false) {
                aplicar_arrastre(hwnd, x, false);
                return LRESULT(0);
            }
            let modo = crate::con_app(|a| a.cfg.notch.abrir.clone()).unwrap_or_default();
            let (entro, cambio, aviso) = con_islas(|v| {
                let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) else { return (false, false, false) };
                // Escondido, la franja del borde cuenta como el notch.
                let z = zona_en(i, x, y).or_else(|| (y <= 3.0 * i.d).then(|| "nt:cuerpo".to_string()));
                let entro = !i.sobre && z.is_some();
                if z.is_some() {
                    i.sobre = true;
                    i.sobre_k.ir(1.0);
                }
                let cambio = z != i.zona;
                if cambio {
                    // El hover del widget de adentro cambia: hay que redibujarlo.
                    i.sucio = true;
                }
                i.zona = z;
                (entro, cambio, aviso_bt(i) || aviso_noti(i))
            })
            .unwrap_or((false, false, false));
            let _ = KillTimer(hwnd, T_CERRAR);
            RECIBE.with(|r| r.set(0));
            // Sobre un aviso no se abre solo: taparia el boton «No mostrar más» del Bluetooth o la
            // notificacion que se va a tocar.
            if entro && !aviso {
                match modo.as_str() {
                    "hover" => abrir(hwnd),
                    "espera" => {
                        SetTimer(hwnd, T_ESPERA, 260, None);
                    }
                    _ => {}
                }
            }
            if cambio || entro {
                actualizar_objetivos();
                pintar(hwnd);
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            con_islas(|v| {
                if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                    i.sobre = false;
                    i.zona = None;
                    i.sobre_k.ir(0.0);
                }
            });
            let _ = KillTimer(hwnd, T_ESPERA);
            let modo = crate::con_app(|a| a.cfg.notch.abrir.clone()).unwrap_or_default();
            if modo != "clic" {
                SetTimer(hwnd, T_CERRAR, 380, None);
            }
            actualizar_objetivos();
            pintar(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            if soltar_tiron() {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                return LRESULT(0);
            }
            if crate::estante::soltar_toma() {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            }
            if crate::estante::tras_arrastre() || en_borde(hwnd, x, y).is_some() {
                return LRESULT(0);
            }
            if con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).is_some_and(|i| i.arrastre.zona.is_some())).unwrap_or(false) {
                aplicar_arrastre(hwnd, x, true);
                con_islas(|v| {
                    if let Some(i) = v.iter_mut().find(|i| i.hwnd == hwnd) {
                        i.arrastre = Default::default();
                    }
                });
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                refrescar(hwnd);
                return LRESULT(0);
            }
            if let Some(z) = con_islas(|v| v.iter().find(|i| i.hwnd == hwnd).and_then(|i| zona_en(i, x, y))).flatten() {
                clic(hwnd, &z, x);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                T_ESPERA => {
                    let _ = KillTimer(hwnd, T_ESPERA);
                    let aviso = con_islas(|v| v.iter().any(|i| i.hwnd == hwnd && aviso_noti(i))).unwrap_or(false);
                    if cursor_dentro(hwnd) && !aviso {
                        abrir(hwnd);
                    }
                }
                T_CERRAR => {
                    let _ = KillTimer(hwnd, T_CERRAR);
                    RECIBE.with(|r| r.set(0));
                    if !cursor_dentro(hwnd) {
                        cerrar(hwnd);
                    }
                }
                T_CURSOR => {
                    if crate::con_app(|a| a.campo.is_some()).unwrap_or(false) {
                        refrescar(hwnd);
                    } else {
                        let _ = KillTimer(hwnd, T_CURSOR);
                    }
                }
                T_FUERA => {
                    // Abierto: un clic fuera de la forma lo recoge (el boton apretado de un arrastre no cuenta).
                    if RECIBE.with(|r| r.get()) != hwnd.0 as isize && hubo_clic() && !cursor_dentro(hwnd) {
                        cerrar(hwnd);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            crate::pedir_recrear_barras();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn pestanas_nuevas_una_sola_vez() {
        let con = |v: u32, w: &[&str]| crate::config::Notch { widgets_v: v, widgets: w.iter().map(|x| x.to_string()).collect(), ..Default::default() };
        // Quien ya estaba en la 3 (lo que paso con la primera version de esto).
        let mut n = con(3, &["control", "reloj", "estante", "mas"]);
        assert!(sumar_pestanas(&mut n));
        assert_eq!(n.widgets, ["control", "reloj", "portapapeles_nt", "estante", "espejo", "mas"]);
        // Si despues la quita, no vuelve.
        n.widgets.retain(|x| x != "portapapeles_nt");
        assert!(!sumar_pestanas(&mut n));
        assert!(!n.widgets.contains(&"portapapeles_nt".to_string()));
        // El panel de la barra se reemplaza en su lugar.
        let mut n = con(3, &["portapapeles", "control"]);
        sumar_pestanas(&mut n);
        assert_eq!(n.widgets, ["portapapeles_nt", "control", "espejo"]);
        // Alguien nuevo y alguien de una version vieja reciben todo, sin repetidos.
        for mut n in [crate::config::Notch::default(), con(1, &["control", "selector"]), con(0, &["media"])] {
            sumar_pestanas(&mut n);
            for x in ["portapapeles_nt", "escritorios_nt", "bluetooth_nt", "control"] {
                assert_eq!(n.widgets.iter().filter(|w| *w == x).count(), 1, "{x} en {:?}", n.widgets);
            }
        }
    }
    use windows::Win32::Graphics::Direct2D::{D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ};

    /// Un archivo arrastrado sobre el notch lo abre en el estante, no se cierra con el boton apretado
    /// y al soltarlo queda guardado. APPDATA=<carpeta> cargo test notch_recibe -- --ignored
    #[test]
    #[ignore]
    fn notch_recibe_arrastre() {
        assert!(std::env::var("APPDATA").unwrap().contains("vantel-prueba"), "usa un APPDATA de prueba");
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        crate::app_de_prueba(crate::config::cargar());
        registrar();
        crear(RECT { left: -30000, top: -30000, right: -28000, bottom: -28500 });
        let h = con_islas(|v| v[0].hwnd).unwrap();
        let estado = || con_islas(|v| (v[0].abierto, v[0].pestana.clone())).unwrap();
        assert!(!estado().0);
        let archivo = std::env::current_exe().unwrap().display().to_string();
        crate::estante::simular(h, &archivo, false);
        assert_eq!(estado(), (true, "estante".to_string()));
        // El mouse esta lejos de este notch: sin la proteccion, el reloj lo cerraria.
        assert_eq!(RECIBE.with(|r| r.get()), h.0 as isize);
        unsafe { SendMessageW(h, WM_TIMER, WPARAM(T_FUERA), LPARAM(0)) };
        assert!(estado().0);
        // Sale sin soltar: pasado el momento de gracia, se recoge.
        fin_arrastre(h, 900);
        assert!(estado().0);
        unsafe { SendMessageW(h, WM_TIMER, WPARAM(T_CERRAR), LPARAM(0)) };
        assert!(!estado().0);
        assert_eq!(crate::estante::cantidad(), 0);
        // Ahora se suelta encima.
        crate::estante::simular(h, &archivo, true);
        assert!(estado().0);
        assert_eq!(crate::estante::lista()[0].archivos, [archivo]);
        quitar();
    }

    /// Dibuja las pestañas del notch en PNG, para mirarlas sin abrir Vantel. Con APPDATA en otra
    /// carpeta no toca los datos de verdad:
    /// APPDATA=<carpeta> VANTEL_FOTOS=<carpeta> cargo test foto_del_notch -- --ignored
    #[test]
    #[ignore]
    fn foto_del_notch() {
        let Some(sale) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) else { return };
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        let cfg = crate::config::cargar();
        let mas = ["control", "bluetooth_nt", "interruptores", "reloj", "alarmas", "tareas", "selector", "escritorios_nt", "estante", "cpu", "ram", "discos", "sonido", "musica", "mas"];
        crate::app_de_prueba(cfg);
        // VANTEL_TEMA=nord_oscuro: el mismo notch con otro tema.
        if let Ok(t) = std::env::var("VANTEL_TEMA") {
            crate::con_app(|a| a.cfg.barra.estilo = t.clone());
            crate::tema::fijar(&t);
        }
        crate::con_app(|a| {
            a.cfg.notch.widgets = mas.iter().map(|s| s.to_string()).collect();
            a.apps.forzar();
            a.tareas.escribir(None, "Llamar al contador");
            a.cfg.horas = [("Tokio", "Tokyo Standard Time"), ("Madrid", "Romance Standard Time")].map(|(n, z)| crate::config::Horas { nombre: n.into(), zona: z.into() }).to_vec();
            crate::avances::poner(crate::avances::Avance { clave: "x".into(), app: "--descargas".into(), titulo: "ubuntu-26.04.iso".into(), detalle: "12,4 MB/s".into(), fraccion: Some(0.43), ..Default::default() });
            let _ = a.cfg.alarmas.alarmas.pop();
            a.cfg.alarmas.alarmas.push(crate::config::Alarma { nombre: "Trabajo".into(), ..Default::default() });
            std::thread::sleep(Duration::from_millis(4000));
            let d = 1.5;
            let (w, h) = (900u32, 900u32);
            let dc = unsafe { a.gpu.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }.unwrap();
            let hoja = |w: u32, h: u32, op: D2D1_BITMAP_OPTIONS| {
                let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: op, colorContext: std::mem::ManuallyDrop::new(None) };
                unsafe { dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &p) }.unwrap()
            };
            registrar();
            crear(RECT { left: -30000, top: -30000, right: -28000, bottom: -28500 });
            let mut isla = con_islas(|v| v.pop()).flatten().unwrap();
            isla.d = d;
            a.portapapeles.lista = [
                (crate::portapapeles::Tipo::Texto, "Nos juntamos a las 10 en la oficina, lleva el contrato firmado.", "", true),
                (crate::portapapeles::Tipo::Enlace, "https://github.com/files-community/Files", "", false),
                (crate::portapapeles::Tipo::Imagen, "", "assets/logo/logo_1024.png", false),
                (crate::portapapeles::Tipo::Archivos, "", "README.md", false),
                (crate::portapapeles::Tipo::Texto, "cargo build --release", "", false),
                (crate::portapapeles::Tipo::Archivos, "", "C:/no/existe.docx", false),
                (crate::portapapeles::Tipo::Texto, "Séptimo", "", false),
            ]
            .map(|(tipo, t, f, fijada)| crate::portapapeles::Entrada { tipo, texto: t.into(), archivos: if f.is_empty() { vec![] } else { vec![std::env::current_dir().unwrap().join(f).display().to_string()] }, fijada })
            .to_vec();
            // Las miniaturas se hacen en otro hilo: se piden antes de la foto.
            for e in a.portapapeles.lista.clone() {
                let _ = a.portapapeles.miniatura(&dc, &e);
            }
            std::thread::sleep(Duration::from_millis(1500));
            {
                // Un equipo inventado: los graficos con algo que mostrar.
                let s = &mut a.sis.d;
                let onda = |b: f32, k: f32| (0..60).map(|i| (b + 18.0 * (i as f32 * k).sin() + 11.0 * (i as f32 * k * 2.7).cos()).clamp(1.0, 98.0)).collect::<std::collections::VecDeque<f32>>();
                (s.hist_cpu, s.hist_gpu, s.hist_ram) = (onda(34.0, 0.31), onda(52.0, 0.19), onda(61.0, 0.07));
                (s.cpu, s.gpu, s.ram_pct, s.ram_usada_gb, s.ram_total_gb) = (37.0, Some(58.0), 46.0, 14.7, 32.0);
                (s.cpu_nombre, s.gpu_nombre) = ("AMD Ryzen 5 3600".into(), "NVIDIA GeForce RTX 2060 SUPER".into());
                (s.cpu_temp, s.gpu_temp, s.cpu_ghz) = (Some(61.0), Some(52.0), 3.9);
                s.discos = [("C:", "Sistema", 465.0, 318.0), ("D:", "Programas", 447.0, 39.0), ("E:", "Datos", 931.0, 601.0)].map(|(l, n, t, li)| crate::sistema::Disco { letra: l.into(), nombre: n.into(), total_gb: t, libre_gb: li, tipo: 3 }).to_vec();
                a.sis.red.hist_bajada = onda(40.0, 0.4).iter().map(|v| *v as f64 * 90_000.0).collect();
                a.sis.red.hist_subida = onda(20.0, 0.5).iter().map(|v| *v as f64 * 40_000.0).collect();
            }
            // VANTEL_TAM=0.6: el mismo dibujo con otro tamaño de widget.
            if let Some(k) = std::env::var("VANTEL_TAM").ok().and_then(|k| k.parse::<f32>().ok()) {
                for id in ["control", "interruptores", "reloj", "musica", "mas"] {
                    a.cfg.tamanos.insert(id.into(), k);
                }
            }
            for (id, zona) in [("control", "nt:cc:grabar"), ("interruptores", ""), ("reloj", ""), ("musica", "nt:grupo:Agenda"), ("mas", ""), ("portapapeles_nt", "nt:pp:usar:1"), ("cpu", ""), ("gpu", ""), ("ram", ""), ("discos", ""), ("red", ""), ("sonido", ""), ("bluetooth_nt", ""), ("espejo", ""), ("horas", ""), ("selector", "")] {
                isla.pestana = id.into();
                isla.zona = Some(zona.into());
                isla.tab_x.fijar(0.0);
                let ((cw, ch), dp) = tamano_tab(a, id, d, 800.0);
                let (bw, bh) = (cw as u32, ch as u32);
                let lienzo = hoja(bw, bh, D2D1_BITMAP_OPTIONS_TARGET);
                unsafe { dc.SetTarget(&lienzo) };
                let estilo = a.cfg.barra.estilo.clone();
                crate::tema::en_notch(&estilo, || {
                if crate::notch_vistas::es_especial(id) {
                    crate::notch_vistas::dibujar(a, &dc, id, cw, ch, dp, Some(zona), &Default::default(), &mut Default::default());
                } else {
                    crate::desplegables::dibujar_incrustado(a, &dc, id, cw, ch, dp, None);
                }
                });
                let todo = hoja(w, h, D2D1_BITMAP_OPTIONS_TARGET);
                let y = alto_pestanas(a, id, d);
                unsafe {
                    dc.SetTarget(&todo);
                    dc.BeginDraw();
                    dc.Clear(Some(&D2D1_COLOR_F { a: 1.0, ..color_fondo(a) }));
                    pestanas(a, &mut isla, &dc, 0.0, w as f32, &mut Vec::new());
                    let x = (w as f32 - cw) / 2.0;
                    dc.DrawBitmap(&lienzo, Some(&rect(x, y, x + cw, y + ch)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    dc.EndDraw(None, None).unwrap();
                    let lee = hoja(w, h, D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
                    lee.CopyFromBitmap(None, &todo, None).unwrap();
                    let m = lee.Map(D2D1_MAP_OPTIONS_READ).unwrap();
                    let px: Vec<u8> = (0..h).flat_map(|f| std::slice::from_raw_parts(m.bits.add((f * m.pitch) as usize), w as usize * 4).to_vec()).collect();
                    let _ = lee.Unmap();
                    crate::imagenes::guardar_png(&sale.join(format!("{id}.png")), w, h, &px).unwrap();
                }
            }
            // Lo momentaneo: el aviso y la cancion crecen debajo de la fila, que no se mueve.
            crate::notificaciones::notificar_propio("Marcela Soto", "¿Nos juntamos a las 10? Llevo el contrato firmado.");
            isla.zona = None;
            for (n, v) in [("reposo", Vista::Reposo), ("aviso", Vista::Aviso), ("cancion", Vista::Cancion), ("volumen", Vista::Volumen)] {
                isla.vista = v;
                isla.anterior = None;
                isla.abierto = false;
                let (ow, oh) = objetivo(a, &isla);
                isla.w.fijar(ow);
                isla.h.fijar(oh);
                isla.rb.fijar(20.0 * d);
                isla.oreja.fijar(12.0 * d);
                isla.mezcla.fijar(1.0);
                pintar_isla(a, &mut isla);
                let (w, h, px) = render::FOTO.with(|f| f.borrow_mut().take()).unwrap();
                crate::imagenes::guardar_png(&sale.join(format!("isla-{n}.png")), w, h, &px).unwrap();
            }
        });
    }
}

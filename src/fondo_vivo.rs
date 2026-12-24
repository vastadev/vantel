//! Fondo vivo: una ventana propia detras de los iconos del escritorio que dibuja el fondo de Vantel.
//!
//! La escena se arma en capas:
//! 1. Base: una imagen, un cuadro del video, o un color (fondo "generado").
//! 2. Formas en movimiento generadas por Vantel (aurora, burbujas, ondas, particulas o un
//!    degradado que se mueve), opcionales sobre cualquier base.
//! 3. Desenfoque gaussiano de toda la escena y una capa negra para oscurecer.
//!
//! Todo se dibuja con Direct2D en la tarjeta grafica. Para que sea liviano: la escena se arma a
//! media resolucion cuando hay desenfoque (no se nota, porque se difumina igual), los cuadros por
//! segundo se eligen en Configurar, un fondo quieto se dibuja una sola vez, y el movimiento se
//! pausa mientras una app ocupa toda la pantalla.
//!
//! La ventana se cuelga del escritorio de Windows (la capa "WorkerW" que el Explorador crea entre
//! el fondo y los iconos; en Windows 11 24H2 esa capa es hija de "Progman"). El video se reproduce
//! con Media Foundation (aceleracion por hardware), sin sonido y en bucle.
//!
//! Si Vantel se cierra, la ventana desaparece y vuelve a verse el fondo normal de Windows.

use std::cell::RefCell;
use std::time::Instant;

use windows::core::{implement, w, Interface, Result, BSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::Fondos;

const CLASE: PCWSTR = w!("Vantel_FondoVivo");
const TIMER_CUADRO: usize = 1;
/// Version de Media Foundation que se pide al iniciarla (MF_SDK_VERSION << 16 | MF_API_VERSION).
const MF_VER: u32 = 0x0002_0070;

/// Extensiones que se tratan como video.
pub const VIDEOS: [&str; 7] = ["mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm"];

pub fn es_video(ruta: &str) -> bool {
    std::path::Path::new(ruta).extension().and_then(|x| x.to_str()).map(|x| VIDEOS.contains(&x.to_lowercase().as_str())).unwrap_or(false)
}

/// Animaciones disponibles: (clave, nombre visible).
pub const ANIMACIONES: [(&str, &str, &str); 9] = [
    ("ninguna", "Sin formas", "Solo la imagen, el video o el color, sin nada encima."),
    ("capas", "Capas de olas", "Olas apiladas que se mecen, de oscuro a claro. Tranquilo y elegante."),
    ("aurora", "Aurora", "Manchas de luz grandes y suaves que se pasean. Queda muy bien con desenfoque."),
    ("degradado", "Degradado", "Un degradado que gira despacio y pasa por tus colores."),
    ("ondas", "Ondas", "Ondas translúcidas que avanzan por la parte de abajo."),
    ("burbujas", "Burbujas", "Burbujas que suben y se balancean."),
    ("particulas", "Partículas", "Puntos que flotan y se unen con líneas cuando se acercan."),
    ("anillos", "Anillos", "Círculos que nacen en el centro y se expanden."),
    ("neon", "Neón", "Líneas de luz que fluyen y resplandecen."),
];

/// Estilos listos: (clave, nombre, descripcion). Al elegir uno se cargan sus valores con `aplicar_estilo`.
pub const ESTILOS: [(&str, &str, &str); 9] = [
    ("vantel", "Vantel", "Capas de olas en los verdes de Vantel"),
    ("oceano", "Océano", "Capas de olas en azules"),
    ("atardecer", "Atardecer", "Capas de olas naranja y violeta"),
    ("aurora", "Aurora boreal", "Luces verdes y violeta, difuminadas"),
    ("medianoche", "Medianoche", "Degradado azul y morado que gira"),
    ("neon", "Neón", "Líneas de luz cian y rosa"),
    ("pastel", "Algodón", "Nubes pastel suaves y difuminadas"),
    ("hipnosis", "Ondas de radio", "Anillos que se expanden"),
    ("lava", "Lava", "Manchas cálidas que se mezclan"),
];

/// Carga los valores de un estilo listo (no toca la carpeta, el archivo ni los ajustes de rendimiento).
pub fn aplicar_estilo(f: &mut Fondos, clave: &str) {
    let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // (animacion, colores, color de fondo, cantidad, rapidez, tamano, intensidad, desenfoque, oscuridad)
    let (anim, colores, fondo, cant, vel, tam, op, des, osc) = match clave {
        "oceano" => ("capas", c(&["#021B5E", "#0F4FA8", "#3B8FD9", "#8BD3F5"]), "#021B5E", 5, 0.6, 1.0, 1.0, 0.0, 0.0),
        "atardecer" => ("capas", c(&["#2B1055", "#7A2C8F", "#E0566F", "#FFB86B"]), "#2B1055", 5, 0.6, 1.0, 1.0, 0.0, 0.0),
        "vantel" | "bosque" => ("capas", c(&["#0B2B1E", "#1F5E3A", "#4E9A5B", "#A8D98A"]), "#0B2B1E", 5, 0.5, 1.0, 1.0, 0.0, 0.0),
        "aurora" => ("aurora", c(&["#22E3A6", "#7C5CFF", "#00B3FF"]), "#050B16", 6, 1.0, 1.2, 0.7, 40.0, 0.1),
        "medianoche" => ("degradado", c(&["#0D1B4C", "#3A1C71", "#1B4F8F"]), "#0D1B4C", 3, 1.0, 1.0, 1.0, 0.0, 0.0),
        "neon" => ("neon", c(&["#00F0FF", "#FF2E97", "#8A5CFF"]), "#04040A", 5, 1.0, 1.0, 1.0, 0.0, 0.0),
        "pastel" => ("aurora", c(&["#FFB3CF", "#B3D9FF", "#D4B3FF", "#FFE3B3"]), "#FFF4EC", 7, 0.6, 1.5, 0.9, 50.0, 0.0),
        "hipnosis" => ("anillos", c(&["#7C5CFF", "#00C2A8"]), "#0A0A12", 10, 1.0, 1.0, 0.7, 2.0, 0.0),
        "lava" => ("aurora", c(&["#FF4E00", "#EC9F05", "#B5179E"]), "#1A0505", 7, 0.7, 1.4, 0.8, 30.0, 0.0),
        _ => return,
    };
    f.tipo = "generado".into();
    f.estilo = clave.into();
    f.animacion = anim.into();
    f.colores = colores;
    f.color_fondo = fondo.into();
    f.cantidad = cant;
    f.velocidad = vel;
    f.tamano = tam;
    f.opacidad = op;
    f.desenfoque = des;
    f.oscuridad = osc;
}

/// El motor de video exige un objeto que reciba sus avisos; no se usa ninguno.
#[implement(IMFMediaEngineNotify)]
struct Avisos;

impl IMFMediaEngineNotify_Impl for Avisos_Impl {
    fn EventNotify(&self, _evento: u32, _p1: usize, _p2: u32) -> Result<()> {
        Ok(())
    }
}

struct Grafica {
    d3d: ID3D11Device,
    dc: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    /// Bufer de la pantalla (destino final).
    pantalla: Option<ID2D1Bitmap1>,
    /// Donde se arma la escena antes del desenfoque, con su escala (1 o 0.5).
    escena: Option<(ID2D1Bitmap1, f32)>,
    w: u32,
    h: u32,
}

struct Video {
    motor: IMFMediaEngine,
    /// Textura donde el motor deja cada cuadro, y la misma vista como mapa de bits de Direct2D.
    textura: Option<(ID3D11Texture2D, ID2D1Bitmap1, u32, u32)>,
}

struct Fondo {
    hwnd: HWND,
    g: Grafica,
    ruta: String,
    cfg: Fondos,
    imagen: Option<ID2D1Bitmap1>,
    video: Option<Video>,
    efecto: Option<ID2D1Effect>,
    /// Fondo anterior mientras se funde con el nuevo (imagen o video), y cuando empezo el cambio.
    saliente: Option<(Option<ID2D1Bitmap1>, Option<Video>, Instant)>,
    inicio: Instant,
    /// Tiempo de animacion acumulado (se detiene mientras esta en pausa).
    t: f32,
    ultimo: Instant,
}

thread_local! {
    static FONDO: RefCell<Option<Fondo>> = const { RefCell::new(None) };
}

// ---------------------------------------------------------------------------------------------
// Hilo propio del fondo
// ---------------------------------------------------------------------------------------------
//
// El fondo vive entero en un hilo aparte (su ventana, su tarjeta grafica, su video). Asi su ritmo
// no depende de la barra: puede ir a 60, 120 o 144 cuadros por segundo sincronizado con la
// pantalla, y la barra nunca espera por el. Desde afuera solo se dejan pedidos.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

static PEDIDO: Mutex<Option<(String, Fondos)>> = Mutex::new(None);
static NUEVO: AtomicBool = AtomicBool::new(false);
static SALIR: AtomicBool = AtomicBool::new(false);
static VIVO: AtomicBool = AtomicBool::new(false);
static HILO: AtomicU32 = AtomicU32::new(0);
const WM_DESPERTAR: u32 = WM_APP + 1;

fn despertar() {
    let h = HILO.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostThreadMessageW(h, WM_DESPERTAR, WPARAM(0), LPARAM(0));
        }
    }
}

/// Muestra el fondo: `ruta` es la imagen o el video de base (vacia = solo color y formas).
pub fn mostrar(ruta: &str, cfg: &Fondos) {
    *PEDIDO.lock().unwrap_or_else(|e| e.into_inner()) = Some((ruta.to_string(), cfg.clone()));
    NUEVO.store(true, Ordering::SeqCst);
    SALIR.store(false, Ordering::SeqCst);
    if !VIVO.swap(true, Ordering::SeqCst) {
        std::thread::spawn(hilo);
    } else {
        despertar();
    }
}

/// Quita el fondo vivo (vuelve a verse el de Windows).
pub fn quitar() {
    SALIR.store(true, Ordering::SeqCst);
    despertar();
}

/// El hilo se encarga solo de volver a crear la ventana si el Explorador se reinicia.
pub fn perdido() -> bool {
    false
}

fn hilo() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        HILO.store(windows::Win32::System::Threading::GetCurrentThreadId(), Ordering::SeqCst);
        let mut msg = MSG::default();
        // Crea la cola de mensajes del hilo antes de que alguien le escriba.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let mut reintento: Option<Instant> = None;
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if SALIR.load(Ordering::SeqCst) {
                break;
            }
            // El Explorador se reinicio y se llevo la ventana: se vuelve a crear con lo ultimo pedido.
            let muerta = FONDO.with(|f| f.borrow().as_ref().map(|x| !IsWindow(x.hwnd).as_bool()).unwrap_or(false));
            if muerta {
                soltar();
                NUEVO.store(true, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(800));
            }
            if NUEVO.load(Ordering::SeqCst) && reintento.map(|t| t.elapsed().as_secs() >= 2).unwrap_or(true) {
                NUEVO.store(false, Ordering::SeqCst);
                let pedido = PEDIDO.lock().ok().and_then(|g| g.clone());
                if let Some((ruta, cfg)) = pedido {
                    if !aplicar(&ruta, &cfg) {
                        // El escritorio todavia no esta listo (por ejemplo, recien iniciado Windows).
                        NUEVO.store(true, Ordering::SeqCst);
                        reintento = Some(Instant::now());
                    }
                }
            }
            let (mueve, fps, pausa) = FONDO.with(|f| f.borrow().as_ref().map(|x| (se_mueve(x), x.cfg.fps.clamp(10, 240), x.cfg.pausar_completa)).unwrap_or((false, 60, false)));
            if mueve && pausa && descansa() {
                // Una app ocupa la pantalla: el fondo descansa y solo se revisa cada tanto.
                std::thread::sleep(std::time::Duration::from_millis(250));
            } else if mueve {
                let inicio = Instant::now();
                pintar();
                // Present ya espera a la pantalla; si se pidieron menos cuadros, se espera lo que falte.
                let cuadro = std::time::Duration::from_secs_f32(1.0 / fps as f32);
                if let Some(resto) = cuadro.checked_sub(inicio.elapsed()) {
                    std::thread::sleep(resto);
                }
            } else if NUEVO.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(500));
            } else {
                // Nada se mueve: el hilo duerme hasta el proximo pedido o mensaje.
                let _ = WaitMessage();
            }
        }
        soltar();
        HILO.store(0, Ordering::SeqCst);
        VIVO.store(false, Ordering::SeqCst);
        // Si llego un pedido justo mientras se cerraba, se vuelve a empezar.
        if NUEVO.load(Ordering::SeqCst) && !SALIR.load(Ordering::SeqCst) && !VIVO.swap(true, Ordering::SeqCst) {
            std::thread::spawn(hilo);
        }
    }
}

/// Destruye la ventana y suelta el video (dentro del hilo del fondo).
fn soltar() {
    let x = FONDO.with(|f| f.borrow_mut().take());
    if let Some(x) = x {
        unsafe {
            if let Some(v) = x.video {
                let _ = v.motor.Shutdown();
            }
            if let Some((_, Some(v), _)) = x.saliente {
                let _ = v.motor.Shutdown();
            }
            let _ = DestroyWindow(x.hwnd);
        }
    }
}

/// Aplica un pedido dentro del hilo del fondo. Devuelve false si no se pudo crear la ventana.
fn aplicar(ruta: &str, cfg: &Fondos) -> bool {
    if FONDO.with(|f| f.borrow().is_none()) {
        match crear() {
            Ok(x) => FONDO.with(|f| *f.borrow_mut() = Some(x)),
            Err(e) => {
                crate::config::log(&format!("Fondo vivo: no se pudo crear la ventana ({e})."));
                return false;
            }
        }
    }
    FONDO.with(|f| {
        let mut g = f.borrow_mut();
        let Some(x) = g.as_mut() else { return };
        x.cfg = cfg.clone();
        if x.ruta != ruta {
            // Lo que se veia queda de "saliente" y se funde con lo nuevo (si habia algo que fundir).
            let habia = x.imagen.is_some() || x.video.is_some();
            if let Some((_, Some(v), _)) = x.saliente.take() {
                unsafe {
                    let _ = v.motor.Shutdown();
                }
            }
            if habia {
                x.saliente = Some((x.imagen.take(), x.video.take(), Instant::now()));
            }
            x.ruta = ruta.to_string();
            if !ruta.is_empty() {
                if es_video(ruta) {
                    match abrir_video(&x.g.d3d, ruta) {
                        Ok(v) => x.video = Some(v),
                        Err(e) => crate::config::log(&format!("Fondo vivo: no se pudo abrir el video ({e}).")),
                    }
                } else {
                    x.imagen = crate::render::bitmap_archivo(&x.g.dc, ruta);
                    if x.imagen.is_none() {
                        crate::config::log(&format!("Fondo vivo: no se pudo abrir la imagen {ruta}."));
                    }
                }
            }
        }
    });
    pintar();
    true
}

fn se_mueve(x: &Fondo) -> bool {
    x.video.is_some() || x.cfg.animacion != "ninguna" || x.saliente.is_some()
}

/// Duracion del fundido entre un fondo y el siguiente.
const FUNDIDO_S: f32 = 1.4;

/// Avance del fundido (0 a 1), con una curva suave al entrar y al salir.
fn avance_fundido(x: &Fondo) -> f32 {
    match x.saliente.as_ref() {
        Some((_, _, t)) => {
            let p = (t.elapsed().as_secs_f32() / FUNDIDO_S).clamp(0.0, 1.0);
            p * p * (3.0 - 2.0 * p)
        }
        None => 1.0,
    }
}

/// Dibuja una imagen cubriendo cada monitor (escala hasta llenar y recorta lo que sobra).
unsafe fn cubrir(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap1, opacidad: f32) {
    let tam = bmp.GetSize();
    for m in monitores() {
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        if tam.width <= 0.0 || tam.height <= 0.0 || mw <= 0.0 || mh <= 0.0 {
            continue;
        }
        let s = (mw / tam.width).max(mh / tam.height);
        let (dx, dy) = (m.left + (mw - tam.width * s) / 2.0, m.top + (mh - tam.height * s) / 2.0);
        dc.PushAxisAlignedClip(&m, D2D1_ANTIALIAS_MODE_ALIASED);
        let destino = D2D_RECT_F { left: dx, top: dy, right: dx + tam.width * s, bottom: dy + tam.height * s };
        dc.DrawBitmap(bmp, Some(&destino), opacidad, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        dc.PopAxisAlignedClip();
    }
}

/// Muestra u oculta los iconos del escritorio. No cambia ningun ajuste guardado de Windows:
/// solo esconde la lista de iconos mientras Vantel esta abierto.
pub fn iconos(visibles: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    /// Vantel escondio los iconos. Solo entonces los vuelve a mostrar: antes se mostraban en cada
    /// cambio de configuracion aunque el usuario los tuviera ocultos desde Windows (Ver > Mostrar
    /// iconos del escritorio), y Windows quedaba desfasado (habia que tocar su opcion dos veces).
    static ESCONDIDOS: AtomicBool = AtomicBool::new(false);
    if visibles && (!ESCONDIDOS.swap(false, Ordering::Relaxed) || ocultos_en_windows()) {
        return;
    }
    if !visibles {
        ESCONDIDOS.store(true, Ordering::Relaxed);
    }
    unsafe {
        let Some((padre, defview)) = contenedor_iconos() else { return };
        let _ = padre;
        let Ok(lista) = FindWindowExW(defview, None, w!("SysListView32"), PCWSTR::null()) else { return };
        if IsWindowVisible(lista).as_bool() != visibles {
            let _ = ShowWindow(lista, if visibles { SW_SHOW } else { SW_HIDE });
        }
    }
}

/// El usuario oculto los iconos del escritorio desde Windows.
pub fn ocultos_en_windows() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (mut v, mut tam) = (0u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("HideIcons"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut tam)) };
    r.is_ok() && v != 0
}

/// Windows a veces vuelve a mostrar la lista de iconos al cambiar el area de trabajo (al
/// reservar espacio la barra o el dock) aunque esten ocultos en su ajuste: se esconde otra vez.
pub fn respetar_iconos_ocultos() {
    if !ocultos_en_windows() {
        return;
    }
    unsafe {
        let Some((_, defview)) = contenedor_iconos() else { return };
        if let Ok(lista) = FindWindowExW(defview, None, w!("SysListView32"), PCWSTR::null()) {
            if IsWindowVisible(lista).as_bool() {
                let _ = ShowWindow(lista, SW_HIDE);
            }
        }
    }
}

/// Ventana que contiene los iconos del escritorio (SHELLDLL_DefView) y su padre.
unsafe fn contenedor_iconos() -> Option<(HWND, HWND)> {
    if let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) {
        if let Ok(dv) = FindWindowExW(progman, None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
            return Some((progman, dv));
        }
    }
    unsafe extern "system" fn buscar(h: HWND, lp: LPARAM) -> BOOL {
        if let Ok(dv) = FindWindowExW(h, None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
            *(lp.0 as *mut (HWND, HWND)) = (h, dv);
            return FALSE;
        }
        TRUE
    }
    let mut r = (HWND::default(), HWND::default());
    let _ = EnumWindows(Some(buscar), LPARAM(&mut r as *mut _ as isize));
    (!r.1 .0.is_null()).then_some(r)
}

/// La capa del escritorio donde colgar la ventana, y la ventana de los iconos (para quedar debajo de ella).
unsafe fn contenedor() -> Option<(HWND, Option<HWND>)> {
    let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
    // Pide al Explorador que cree la capa entre el fondo y los iconos.
    let mut r = 0usize;
    let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, Some(&mut r));
    let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1000, Some(&mut r));
    // Windows 11 24H2 y posteriores: todo queda dentro de Progman.
    if FindWindowExW(progman, None, w!("WorkerW"), PCWSTR::null()).is_ok() {
        let iconos = FindWindowExW(progman, None, w!("SHELLDLL_DefView"), PCWSTR::null()).ok();
        return Some((progman, iconos));
    }
    // Antes: la capa es la WorkerW que sigue a la ventana que tiene los iconos.
    unsafe extern "system" fn buscar(h: HWND, lp: LPARAM) -> BOOL {
        if FindWindowExW(h, None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
            if let Ok(ww) = FindWindowExW(None, h, w!("WorkerW"), PCWSTR::null()) {
                *(lp.0 as *mut HWND) = ww;
            }
        }
        TRUE
    }
    let mut ww = HWND::default();
    let _ = EnumWindows(Some(buscar), LPARAM(&mut ww as *mut HWND as isize));
    (!ww.0.is_null()).then_some((ww, None))
}

fn crear() -> Result<Fondo> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: CLASE, ..Default::default() };
        RegisterClassExW(&wc);
        let Some((padre, iconos)) = contenedor() else { return Err(E_FAIL.into()) };
        let mut rc = RECT::default();
        let _ = GetClientRect(padre, &mut rc);
        let (w, h) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), CLASE, crate::i18n::w("Fondo de Vantel"), WS_CHILD | WS_VISIBLE, 0, 0, w, h, padre, None, hinst, None)?;
        // Justo debajo de los iconos (en 24H2 comparten padre).
        if let Some(i) = iconos {
            let _ = SetWindowPos(hwnd, i, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let g = grafica(hwnd, w as u32, h as u32)?;
        Ok(Fondo { hwnd, g, ruta: String::new(), cfg: Fondos::default(), imagen: None, video: None, efecto: None, saliente: None, inicio: Instant::now(), t: 0.0, ultimo: Instant::now() })
    }
}

fn grafica(hwnd: HWND, w: u32, h: u32) -> Result<Grafica> {
    unsafe {
        let mut d3d: Option<ID3D11Device> = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
        let d3d = d3d.ok_or(windows::core::Error::from(E_FAIL))?;
        // El motor de video usa el dispositivo desde sus propios hilos.
        if let Ok(mt) = d3d.cast::<ID3D11Multithread>() {
            let _ = mt.SetMultithreadProtected(true);
        }
        let dxgi: IDXGIDevice = d3d.cast()?;
        let fab: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        let swap = fab.CreateSwapChainForHwnd(&d3d, hwnd, &desc, None, None)?;
        let d2f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dc = d2f.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let mut g = Grafica { d3d, dc, swap, pantalla: None, escena: None, w, h };
        enlazar(&mut g)?;
        Ok(g)
    }
}

fn props(opciones: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: opciones,
        colorContext: std::mem::ManuallyDrop::new(None),
    }
}

/// Mapa de bits del bufer de la pantalla.
fn enlazar(g: &mut Grafica) -> Result<()> {
    unsafe {
        let surf: IDXGISurface = g.swap.GetBuffer(0)?;
        let mut p = props(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW);
        p.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
        g.pantalla = Some(g.dc.CreateBitmapFromDxgiSurface(&surf, Some(&p))?);
        g.escena = None;
    }
    Ok(())
}

/// Lienzo intermedio de la escena (a media resolucion si se va a desenfocar).
fn escena(g: &mut Grafica, escala: f32) -> Option<ID2D1Bitmap1> {
    if g.escena.as_ref().map(|e| e.1 != escala).unwrap_or(true) {
        let tam = D2D_SIZE_U { width: ((g.w as f32 * escala) as u32).max(1), height: ((g.h as f32 * escala) as u32).max(1) };
        let b = unsafe { g.dc.CreateBitmap(tam, None, 0, &props(D2D1_BITMAP_OPTIONS_TARGET)) }.ok()?;
        g.escena = Some((b, escala));
    }
    g.escena.as_ref().map(|e| e.0.clone())
}

fn abrir_video(d3d: &ID3D11Device, ruta: &str) -> Result<Video> {
    unsafe {
        MFStartup(MF_VER, MFSTARTUP_FULL)?;
        let mut token = 0u32;
        let mut man: Option<IMFDXGIDeviceManager> = None;
        MFCreateDXGIDeviceManager(&mut token, &mut man)?;
        let man = man.ok_or(windows::core::Error::from(E_FAIL))?;
        man.ResetDevice(d3d, token)?;
        let mut attr: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attr, 3)?;
        let attr = attr.ok_or(windows::core::Error::from(E_FAIL))?;
        let avisos: IMFMediaEngineNotify = Avisos.into();
        attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &avisos)?;
        attr.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &man)?;
        attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        let fabrica: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let motor = fabrica.CreateInstance(0, &attr)?;
        motor.SetSource(&BSTR::from(ruta))?;
        motor.SetMuted(true)?;
        motor.SetLoop(true)?;
        motor.Play()?;
        Ok(Video { motor, textura: None })
    }
}

/// Trae el cuadro actual del video a su textura. Devuelve el mapa de bits listo para dibujar.
fn cuadro(g: &Grafica, v: &mut Video) -> Option<ID2D1Bitmap1> {
    unsafe {
        let (mut vw, mut vh) = (0u32, 0u32);
        v.motor.GetNativeVideoSize(Some(&mut vw as *mut u32), Some(&mut vh as *mut u32)).ok()?;
        if vw == 0 || vh == 0 {
            return None;
        }
        if v.textura.as_ref().map(|t| (t.2, t.3) != (vw, vh)).unwrap_or(true) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: vw,
                Height: vh,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut t: Option<ID3D11Texture2D> = None;
            g.d3d.CreateTexture2D(&desc, None, Some(&mut t)).ok()?;
            let t = t?;
            let mut p = props(D2D1_BITMAP_OPTIONS_NONE);
            p.pixelFormat.alphaMode = D2D1_ALPHA_MODE_IGNORE;
            let bmp = g.dc.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>().ok()?, Some(&p)).ok()?;
            v.textura = Some((t, bmp, vw, vh));
        }
        let (t, bmp, _, _) = v.textura.as_ref()?;
        // Solo hay que copiar cuando el motor tiene un cuadro nuevo.
        if v.motor.OnVideoStreamTick().is_ok() {
            let destino = RECT { left: 0, top: 0, right: vw as i32, bottom: vh as i32 };
            let _ = v.motor.TransferVideoFrame(t, None, &destino, None);
        }
        Some(bmp.clone())
    }
}

/// Monitores en coordenadas de la ventana del fondo (que cubre toda la pantalla virtual).
fn monitores() -> Vec<D2D_RECT_F> {
    unsafe extern "system" fn cb(_: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<RECT>)).push(*r);
        TRUE
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
        let (ox, oy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        v.iter().map(|r| D2D_RECT_F { left: (r.left - ox) as f32, top: (r.top - oy) as f32, right: (r.right - ox) as f32, bottom: (r.bottom - oy) as f32 }).collect()
    }
}

/// Hay una app ocupando toda la pantalla (juego, video): no vale la pena mover el fondo.
fn tapado() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut cls = [0u16; 32];
        let n = GetClassNameW(fg, &mut cls) as usize;
        let c = String::from_utf16_lossy(&cls[..n]);
        if c == "Progman" || c == "WorkerW" {
            return false;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(fg, &mut r);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Ventanas maximizadas cubren el escritorio en todos los monitores: nadie ve moverse el fondo.
fn cubierto() -> bool {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        if IsWindowVisible(h).as_bool() && IsZoomed(h).as_bool() && !IsIconic(h).as_bool() {
            let mut oculta = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut oculta as *mut _ as *mut _, 4);
            if oculta == 0 {
                let v = &mut *(lp.0 as *mut Vec<isize>);
                let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize;
                if !v.contains(&m) {
                    v.push(m);
                }
            }
        }
        true.into()
    }
    let mut v: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
        !v.is_empty() && v.len() as i32 >= GetSystemMetrics(SM_CMONITORS)
    }
}

/// El fondo puede descansar. Se averigua cuatro veces por segundo, no en cada cuadro.
fn descansa() -> bool {
    thread_local!(static ULTIMO: std::cell::Cell<Option<(Instant, bool)>> = const { std::cell::Cell::new(None) });
    ULTIMO.with(|u| match u.get() {
        Some((t, r)) if t.elapsed().as_millis() < 240 => r,
        _ => {
            let r = tapado() || cubierto();
            u.set(Some((Instant::now(), r)));
            r
        }
    })
}

fn pintar() {
    FONDO.with(|f| {
        let Ok(mut g) = f.try_borrow_mut() else { return };
        let Some(x) = g.as_mut() else { return };
        dibujar(x);
    });
}

// ---------------------------------------------------------------------------------------------
// Formas en movimiento
// ---------------------------------------------------------------------------------------------

/// Numero "al azar" pero fijo para cada forma (asi no hace falta guardar estado entre cuadros).
pub fn azar(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x as f32) / (u32::MAX as f32)
}

fn color(hex: &str, a: f32) -> D2D1_COLOR_F {
    let (r, g, b) = crate::config::color(hex);
    D2D1_COLOR_F { r, g, b, a }
}

fn mezclar(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

/// Color en la posicion `p` (0 a 1) recorriendo los colores elegidos de punta a punta.
pub fn paleta(colores: &[String], p: f32) -> (f32, f32, f32) {
    if colores.is_empty() {
        return (0.3, 0.3, 0.8);
    }
    if colores.len() == 1 {
        return crate::config::color(&colores[0]);
    }
    let x = p.clamp(0.0, 1.0) * (colores.len() - 1) as f32;
    let i = (x.floor() as usize).min(colores.len() - 2);
    let fr = x - i as f32;
    let (a, b) = (crate::config::color(&colores[i]), crate::config::color(&colores[i + 1]));
    (a.0 + (b.0 - a.0) * fr, a.1 + (b.1 - a.1) * fr, a.2 + (b.2 - a.2) * fr)
}

/// Color de las capas de olas. En oscuro, el cielo queda casi negro y cada ola se aclara de a poco.
pub fn paleta_olas(f: &Fondos, p: f32) -> (f32, f32, f32) {
    let (r, g, b) = paleta(&f.colores, p);
    let k = if f.olas_oscuras { 0.14 + 0.36 * p } else { 1.0 };
    (r * k, g * k, b * k)
}

/// Altura (0 a 1) de la ola de la capa `i` de `k` en la posicion horizontal `u` (0 a 1).
/// Suma de dos curvas suaves para que no se vea como una onda perfecta.
pub fn onda_capa(i: u32, k: u32, u: f32, t: f32, tam: f32) -> f32 {
    let base = 0.16 + 0.80 * i as f32 / k as f32;
    let amp = 0.035 * tam;
    let f1 = 0.7 + azar(i, 11) * 0.6;
    let f2 = 1.6 + azar(i, 12) * 0.9;
    let fase = azar(i, 13) * std::f32::consts::TAU + t * 0.045 * (0.6 + azar(i, 14));
    let fase2 = azar(i, 15) * std::f32::consts::TAU - t * 0.03 * (0.6 + azar(i, 16));
    base + amp * (0.65 * (u * std::f32::consts::TAU * f1 + fase).sin() + 0.35 * (u * std::f32::consts::TAU * f2 + fase2).sin())
}

/// Altura (0 a 1) de la linea de neon `i` de `k` en la posicion horizontal `u`.
pub fn linea_neon(i: u32, k: u32, u: f32, t: f32, tam: f32) -> f32 {
    let base = 0.2 + 0.6 * (i as f32 + 0.5) / k as f32;
    let amp = 0.12 * tam;
    let f1 = 0.5 + azar(i, 21) * 0.8;
    let fase = azar(i, 22) * std::f32::consts::TAU + t * 0.05 * (0.5 + azar(i, 23));
    let fase2 = azar(i, 24) * std::f32::consts::TAU - t * 0.035;
    base + amp * (0.7 * (u * std::f32::consts::TAU * f1 + fase).sin() + 0.3 * (u * std::f32::consts::TAU * 2.3 + fase2).sin())
}

/// Cuantos tramos tiene cada curva segun la calidad (mas tramos = olas mas suaves, algo mas de trabajo).
fn pasos_curva(f: &Fondos) -> u32 {
    match f.calidad.as_str() {
        "baja" => 32,
        "media" => 64,
        "ultra" => 200,
        _ => 110,
    }
}

/// Mancha de luz: un circulo con degradado radial que se apaga hacia el borde.
unsafe fn mancha(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: c }, D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { a: 0.0, ..c } }];
    let Ok(col) = (**dc).CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
    let centro = D2D_POINT_2F { x: cx, y: cy };
    let Ok(b) = dc.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: centro, gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 }, radiusX: r, radiusY: r }, None, &col) else { return };
    dc.FillEllipse(&D2D1_ELLIPSE { point: centro, radiusX: r, radiusY: r }, &b);
}

unsafe fn formas(dc: &ID2D1DeviceContext, f: &Fondos, t: f32, w: f32, h: f32) {
    let colores: Vec<&str> = if f.colores.is_empty() { vec!["#7C5CFF"] } else { f.colores.iter().map(|s| s.as_str()).collect() };
    let col = |i: u32| colores[i as usize % colores.len()];
    let n = f.cantidad.clamp(1, 120);
    let op = f.opacidad.clamp(0.0, 1.0);
    let tam = f.tamano.clamp(0.2, 4.0);
    let lado = w.min(h);
    match f.animacion.as_str() {
        "capas" => {
            // Capas de olas apiladas, de la mas lejana (arriba, oscura) a la mas cercana (abajo, clara).
            let Ok(fab) = dc.GetFactory() else { return };
            let k = n.clamp(2, 10);
            let (r0, g0, b0) = paleta_olas(f, 0.0);
            let (r1, g1, b1) = paleta_olas(f, 0.18);
            let paradas = [
                D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: r0, g: g0, b: b0, a: 1.0 } },
                D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: r1, g: g1, b: b1, a: 1.0 } },
            ];
            if let Ok(colec) = (**dc).CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let pr = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: h * 0.5 } };
                if let Ok(b) = dc.CreateLinearGradientBrush(&pr, None, &colec) {
                    dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
                }
            }
            for i in 0..k {
                let Ok(geo) = fab.CreatePathGeometry() else { continue };
                let Ok(s) = geo.Open() else { continue };
                s.BeginFigure(D2D_POINT_2F { x: 0.0, y: h }, D2D1_FIGURE_BEGIN_FILLED);
                let pasos = pasos_curva(f);
                for j in 0..=pasos {
                    let u = j as f32 / pasos as f32;
                    s.AddLine(D2D_POINT_2F { x: u * w, y: onda_capa(i, k, u, t, tam) * h });
                }
                s.AddLine(D2D_POINT_2F { x: w, y: h });
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = s.Close();
                let (r, g, b) = paleta_olas(f, (i + 1) as f32 / k as f32);
                if let Ok(br) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: op.max(0.35) }, None) {
                    dc.FillGeometry(&geo, &br, None);
                }
            }
        }
        "anillos" => {
            // Anillos que nacen en el centro y se expanden hasta desvanecerse.
            let (cx, cy) = (w / 2.0, h / 2.0);
            let max = (w * w + h * h).sqrt() / 2.0;
            for i in 0..n.min(24) {
                let p = (t * 0.012 + i as f32 / n.min(24) as f32).rem_euclid(1.0);
                let r = p * max;
                if let Ok(b) = dc.CreateSolidColorBrush(&color(col(i), op * (1.0 - p)), None) {
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &b, lado * 0.012 * tam, None);
                }
            }
        }
        "neon" => {
            // Lineas de luz que fluyen: cada una se dibuja varias veces, de ancha y tenue a fina y
            // brillante, para que parezca que resplandece.
            let Ok(fab) = dc.GetFactory() else { return };
            let k = n.clamp(1, 12);
            let pasos = pasos_curva(f);
            for i in 0..k {
                let Ok(geo) = fab.CreatePathGeometry() else { continue };
                let Ok(s) = geo.Open() else { continue };
                for j in 0..=pasos {
                    let u = j as f32 / pasos as f32;
                    let p = D2D_POINT_2F { x: u * w, y: linea_neon(i, k, u, t, tam) * h };
                    if j == 0 {
                        s.BeginFigure(p, D2D1_FIGURE_BEGIN_HOLLOW);
                    } else {
                        s.AddLine(p);
                    }
                }
                s.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = s.Close();
                let c = color(col(i), 1.0);
                for (ancho, a) in [(18.0, 0.05), (9.0, 0.12), (4.0, 0.3), (1.6, 1.0)] {
                    if let Ok(b) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { a: a * op, ..c }, None) {
                        dc.DrawGeometry(&geo, &b, ancho * tam.sqrt(), None);
                    }
                }
            }
        }
        "aurora" => {
            // Manchas grandes y suaves que se pasean en curvas lentas.
            for i in 0..n {
                let (fx, fy) = (0.05 + azar(i, 1) * 0.08, 0.04 + azar(i, 2) * 0.07);
                let cx = w * (0.5 + 0.42 * (t * fx + azar(i, 3) * std::f32::consts::TAU).sin());
                let cy = h * (0.5 + 0.40 * (t * fy + azar(i, 4) * std::f32::consts::TAU).cos());
                let r = lado * (0.25 + azar(i, 5) * 0.25) * tam;
                mancha(dc, cx, cy, r, color(col(i), op * 0.8));
            }
        }
        "burbujas" => {
            for i in 0..n {
                let vel = 0.015 + azar(i, 1) * 0.03;
                let r = lado * (0.01 + azar(i, 2) * 0.035) * tam;
                // Suben y al salir por arriba vuelven a aparecer abajo.
                let y = h + r - ((t * vel + azar(i, 3)) % 1.0) * (h + 2.0 * r);
                let x = w * azar(i, 4) + (t * 0.6 + azar(i, 5) * std::f32::consts::TAU).sin() * r * 1.5;
                let c = color(col(i), op);
                if let Ok(b) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { a: op * 0.25, ..c }, None) {
                    dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: r, radiusY: r }, &b);
                }
                if let Ok(b) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { a: op * 0.7, ..c }, None) {
                    dc.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: r, radiusY: r }, &b, (r * 0.08).max(1.0), None);
                }
            }
        }
        "ondas" => {
            // Varias capas de ondas rellenas, de atras hacia adelante.
            let Ok(fab) = dc.GetFactory() else { return };
            let capas = n.clamp(1, 8);
            for i in 0..capas {
                let base = h * (0.45 + 0.5 * (i as f32 + 1.0) / (capas as f32 + 1.0));
                let amp = h * 0.05 * tam * (0.6 + azar(i, 1));
                let largo = w / (1.0 + azar(i, 2) * 1.5);
                let fase = t * (0.3 + azar(i, 3) * 0.4) * if i % 2 == 0 { 1.0 } else { -1.0 };
                let Ok(geo) = fab.CreatePathGeometry() else { continue };
                let Ok(s) = geo.Open() else { continue };
                s.BeginFigure(D2D_POINT_2F { x: 0.0, y: h }, D2D1_FIGURE_BEGIN_FILLED);
                let pasos = pasos_curva(f);
                for k in 0..=pasos {
                    let x = w * k as f32 / pasos as f32;
                    let y = base + amp * (x / largo * std::f32::consts::TAU + fase).sin();
                    s.AddLine(D2D_POINT_2F { x, y });
                }
                s.AddLine(D2D_POINT_2F { x: w, y: h });
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = s.Close();
                if let Ok(b) = dc.CreateSolidColorBrush(&color(col(i), op * 0.55), None) {
                    dc.FillGeometry(&geo, &b, None);
                }
            }
        }
        "particulas" => {
            // Puntos que flotan y se unen con una linea cuando estan cerca.
            let n = n.max(10);
            let pts: Vec<(f32, f32)> = (0..n)
                .map(|i| {
                    let vx = (azar(i, 1) - 0.5) * 0.02;
                    let vy = (azar(i, 2) - 0.5) * 0.02;
                    let x = ((azar(i, 3) + t * vx).rem_euclid(1.0)) * w;
                    let y = ((azar(i, 4) + t * vy).rem_euclid(1.0)) * h;
                    (x, y)
                })
                .collect();
            let alcance = lado * 0.16 * tam;
            if let Ok(b) = dc.CreateSolidColorBrush(&color(col(0), op), None) {
                for (i, a) in pts.iter().enumerate() {
                    for c in pts.iter().skip(i + 1) {
                        let d = ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt();
                        if d < alcance {
                            b.SetOpacity((1.0 - d / alcance) * 0.6);
                            dc.DrawLine(D2D_POINT_2F { x: a.0, y: a.1 }, D2D_POINT_2F { x: c.0, y: c.1 }, &b, 1.0, None);
                        }
                    }
                }
            }
            for (i, p) in pts.iter().enumerate() {
                if let Ok(b) = dc.CreateSolidColorBrush(&color(col(i as u32), op), None) {
                    let r = (2.0 + azar(i as u32, 5) * 2.5) * tam;
                    dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: p.0, y: p.1 }, radiusX: r, radiusY: r }, &b);
                }
            }
        }
        "degradado" => {
            // Un degradado que gira despacio y va pasando por los colores elegidos.
            let k = colores.len().max(1) as f32;
            let u = (t * 0.05).rem_euclid(k);
            let (i0, fr) = (u.floor() as u32, u.fract());
            let c0 = mezclar(color(col(i0), op), color(col(i0 + 1), op), fr);
            let c1 = mezclar(color(col(i0 + 1), op), color(col(i0 + 2), op), fr);
            let ang = t * 0.08;
            let (cx, cy, r) = (w / 2.0, h / 2.0, (w * w + h * h).sqrt() / 2.0);
            let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: c0 }, D2D1_GRADIENT_STOP { position: 1.0, color: c1 }];
            if let Ok(colec) = (**dc).CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let pr = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: cx - r * ang.cos(), y: cy - r * ang.sin() },
                    endPoint: D2D_POINT_2F { x: cx + r * ang.cos(), y: cy + r * ang.sin() },
                };
                if let Ok(b) = dc.CreateLinearGradientBrush(&pr, None, &colec) {
                    dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

const IDENTIDAD: windows::Foundation::Numerics::Matrix3x2 = windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

fn escalar(s: f32, dx: f32, dy: f32) -> windows::Foundation::Numerics::Matrix3x2 {
    windows::Foundation::Numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: dx, M32: dy }
}

fn dibujar(x: &mut Fondo) {
    // Reloj de la animacion: no avanza mientras esta en pausa, asi al volver sigue donde quedo.
    let dt = x.ultimo.elapsed().as_secs_f32().min(0.25);
    x.ultimo = Instant::now();
    let pausa = se_mueve(x) && x.cfg.pausar_completa && descansa() && x.inicio.elapsed().as_secs_f32() > 1.0;
    if pausa {
        return;
    }
    x.t += dt * x.cfg.velocidad.clamp(0.05, 5.0) * 10.0;
    let base = match x.video.as_mut() {
        Some(v) => cuadro(&x.g, v),
        None => x.imagen.clone(),
    };
    let fundido = avance_fundido(x);
    let vieja = if fundido < 1.0 {
        match x.saliente.as_mut() {
            Some((_, Some(v), _)) => cuadro(&x.g, v),
            Some((img, None, _)) => img.clone(),
            None => None,
        }
    } else {
        // Termino el fundido: se suelta lo anterior.
        if let Some((_, Some(v), _)) = x.saliente.take() {
            unsafe {
                let _ = v.motor.Shutdown();
            }
        }
        x.saliente = None;
        None
    };
    let desenfoque = x.cfg.desenfoque.clamp(0.0, 120.0);
    // Resolucion de la escena segun la calidad. Con desenfoque se puede bajar sin que se note.
    let borroso = desenfoque > 3.0;
    let esc = match x.cfg.calidad.as_str() {
        "baja" => 0.5,
        "media" => if borroso { 0.5 } else { 0.75 },
        "ultra" => 1.0,
        _ => if borroso { 0.5 } else { 1.0 },
    };
    let Some(escena) = escena(&mut x.g, esc) else { return };
    let Some(pantalla) = x.g.pantalla.clone() else { return };
    let (w, h) = (x.g.w as f32, x.g.h as f32);
    let dc = x.g.dc.clone();
    unsafe {
        // 1 y 2: base y formas, en el lienzo de la escena.
        dc.SetTarget(&escena);
        dc.SetAntialiasMode(if x.cfg.calidad == "baja" { D2D1_ANTIALIAS_MODE_ALIASED } else { D2D1_ANTIALIAS_MODE_PER_PRIMITIVE });
        dc.BeginDraw();
        dc.SetTransform(&escalar(esc, 0.0, 0.0));
        dc.Clear(Some(&color(&x.cfg.color_fondo, 1.0)));
        // Fundido: primero lo que se va, encima lo nuevo apareciendo.
        if let Some(b) = vieja.as_ref() {
            cubrir(&dc, b, 1.0);
        }
        if let Some(bmp) = base.as_ref() {
            cubrir(&dc, bmp, fundido);
        }
        // Las formas van por monitor, para que cada pantalla tenga su escena completa.
        for m in monitores() {
            dc.PushAxisAlignedClip(&m, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.SetTransform(&escalar(esc, m.left * esc, m.top * esc));
            formas(&dc, &x.cfg, x.t, m.right - m.left, m.bottom - m.top);
            dc.SetTransform(&escalar(esc, 0.0, 0.0));
            dc.PopAxisAlignedClip();
        }
        dc.SetTransform(&IDENTIDAD);
        let _ = dc.EndDraw(None, None);

        // 3: la escena a la pantalla, desenfocada si se pidio, y la capa negra encima.
        dc.SetTarget(&pantalla);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        if desenfoque > 0.3 {
            if x.efecto.is_none() {
                x.efecto = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            }
            if let Some(e) = x.efecto.as_ref() {
                e.SetInput(0, &escena, true);
                let sd = (desenfoque * esc).max(0.1);
                let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes());
                // Borde duro: sin esto las orillas se aclaran hacia transparente.
                let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes());
                dc.SetTransform(&escalar(1.0 / esc, 0.0, 0.0));
                if let Ok(img) = e.GetOutput() {
                    dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                }
                dc.SetTransform(&IDENTIDAD);
            }
        } else {
            dc.DrawBitmap(&escena, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        }
        let osc = x.cfg.oscuridad.clamp(0.0, 0.95);
        if osc > 0.005 {
            if let Ok(b) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: osc }, None) {
                dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
            }
        }
        let _ = dc.EndDraw(None, None);
        let _ = x.g.swap.Present(1, DXGI_PRESENT(0));
    }
}

/// Cambio de resolucion o de monitores: la ventana se ajusta al nuevo tamano de la pantalla virtual.
fn ajustar() {
    FONDO.with(|f| {
        let Ok(mut g) = f.try_borrow_mut() else { return };
        let Some(x) = g.as_mut() else { return };
        unsafe {
            let Ok(padre) = GetParent(x.hwnd) else { return };
            let mut rc = RECT::default();
            let _ = GetClientRect(padre, &mut rc);
            let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
            if (w, h) == (x.g.w, x.g.h) {
                return;
            }
            let _ = SetWindowPos(x.hwnd, None, 0, 0, w as i32, h as i32, SWP_NOZORDER | SWP_NOACTIVATE);
            x.g.dc.SetTarget(None);
            x.g.pantalla = None;
            x.g.escena = None;
            if x.g.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).is_ok() {
                x.g.w = w;
                x.g.h = h;
                let _ = enlazar(&mut x.g);
            }
        }
    });
    pintar();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == TIMER_CUADRO => {
            pintar();
            // Si ya no se mueve nada (por ejemplo, termino el fundido entre dos imagenes), se detiene.
            if !FONDO.with(|f| f.try_borrow().ok().and_then(|g| g.as_ref().map(se_mueve)).unwrap_or(true)) {
                let _ = KillTimer(hwnd, TIMER_CUADRO);
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            ajustar();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
            pintar();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

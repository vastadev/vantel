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
pub const ANIMACIONES: [(&str, &str, &str); 10] = [
    ("ninguna", "Sin formas", "Solo la imagen, el video o el color, sin nada encima."),
    ("capas", "Capas de olas", "Olas apiladas que se mecen, de oscuro a claro. Tranquilo y elegante."),
    ("aurora", "Aurora", "Manchas de luz grandes y suaves que se pasean. Queda muy bien con desenfoque."),
    ("degradado", "Degradado", "Un degradado que gira despacio y pasa por tus colores."),
    ("ondas", "Ondas", "Ondas translúcidas que avanzan por la parte de abajo."),
    ("burbujas", "Burbujas", "Burbujas que suben y se balancean."),
    ("particulas", "Partículas", "Puntos que flotan y se unen con líneas cuando se acercan."),
    ("anillos", "Anillos", "Círculos que nacen en el centro y se expanden."),
    ("neon", "Neón", "Líneas de luz que fluyen y resplandecen."),
    ("lineas", "Líneas verticales", "Columnas de luz, como un vidrio acanalado, por donde pasa una onda lenta."),
];

/// Estilos listos: (clave, nombre, descripcion). Al elegir uno se cargan sus valores con `aplicar_estilo`.
pub const ESTILOS: [(&str, &str, &str); 20] = [
    ("vantel", "Vantel", "Capas de olas en los verdes de Vantel"),
    ("grafito", "Grafito", "Olas en negro y grises"),
    ("tinta", "Tinta", "Olas casi negras con un filo de luz"),
    ("perla", "Perla", "Olas en blancos y grises claros"),
    ("oceano", "Océano", "Capas de olas en azules"),
    ("atardecer", "Atardecer", "Capas de olas naranja y violeta"),
    ("duna", "Duna", "Olas en arena y terracota"),
    ("ciruela", "Ciruela", "Olas profundas en violeta y rosa"),
    ("lineas", "Columnas", "Líneas verticales de luz en grises"),
    ("lineas_vantel", "Cortina", "Líneas verticales en los verdes de Vantel"),
    ("prisma", "Prisma", "Líneas verticales que cambian de color"),
    ("lineas_noche", "Noche", "Líneas verticales azules, casi negras"),
    ("aurora", "Aurora boreal", "Luces verdes y violeta, difuminadas"),
    ("medianoche", "Medianoche", "Degradado azul y morado que gira"),
    ("neon", "Neón", "Líneas de luz cian y rosa"),
    ("brasa", "Brasa", "Líneas de luz rojas y ámbar"),
    ("seda", "Seda", "Líneas de luz blancas sobre negro"),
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
        "grafito" => ("capas", c(&["#0B0C0E", "#1D1F23", "#3A3D43", "#6B6F77"]), "#0B0C0E", 6, 0.5, 1.15, 1.0, 0.0, 0.0),
        "tinta" => ("capas", c(&["#050506", "#0D0E10", "#17181B", "#242629"]), "#050506", 6, 0.4, 1.4, 1.0, 0.0, 0.0),
        "perla" => ("capas", c(&["#F6F7F8", "#E6E8EB", "#D2D5DA", "#B4B9C1"]), "#F6F7F8", 6, 0.4, 1.2, 1.0, 0.0, 0.0),
        "duna" => ("capas", c(&["#F3D9B8", "#E3A877", "#B96A4B", "#5E2F2B"]), "#F3D9B8", 6, 0.4, 1.3, 1.0, 0.0, 0.0),
        "ciruela" => ("capas", c(&["#140A24", "#3B1A57", "#7D2F7F", "#D9629A"]), "#140A24", 6, 0.5, 1.2, 1.0, 0.0, 0.0),
        "lineas" => ("lineas", c(&["#2A2C31", "#8D929B", "#3C3F46", "#C9CDD4"]), "#08090A", 44, 0.8, 1.0, 1.0, 0.0, 0.0),
        "lineas_vantel" => ("lineas", c(&["#0E3B2B", "#2FA866", "#0F5A45", "#A8E6B0"]), "#04100B", 44, 0.8, 1.0, 1.0, 0.0, 0.0),
        "prisma" => ("lineas", c(&["#3A5BFF", "#A04BFF", "#FF4F8B", "#FF9A4B", "#37C8B0"]), "#0A0712", 36, 0.8, 1.0, 1.0, 0.0, 0.0),
        "lineas_noche" => ("lineas", c(&["#0B1E3F", "#2B62B8", "#10284F", "#6FA8F0"]), "#03060C", 60, 0.6, 1.0, 0.9, 0.0, 0.15),
        "brasa" => ("neon", c(&["#FF3B2F", "#FF9F1C", "#FF5E62"]), "#0B0403", 5, 0.8, 1.2, 1.0, 0.0, 0.0),
        "seda" => ("neon", c(&["#FFFFFF", "#8F96A3", "#D5DAE2"]), "#060607", 5, 0.6, 1.4, 0.8, 0.0, 0.0),
        "aurora" => ("aurora", c(&["#22E3A6", "#7C5CFF", "#00B3FF"]), "#050B16", 6, 1.0, 1.2, 0.7, 40.0, 0.1),
        "medianoche" => ("degradado", c(&["#0D1B4C", "#3A1C71", "#1B4F8F"]), "#0D1B4C", 3, 1.0, 1.0, 1.0, 0.0, 0.0),
        "neon" => ("neon", c(&["#22E1FF", "#FF3DA5", "#8A5CFF"]), "#05040C", 5, 0.8, 1.2, 1.0, 0.0, 0.0),
        "pastel" => ("aurora", c(&["#FFB9D2", "#B9CCFF", "#DDC2FF", "#FFD9B8", "#BFE9E0"]), "#FBEFF0", 9, 0.5, 1.7, 0.85, 60.0, 0.0),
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
    let amp = 0.046 * tam;
    let f1 = 0.55 + azar(i, 11) * 0.5;
    let f2 = 1.3 + azar(i, 12) * 0.8;
    let fase = azar(i, 13) * std::f32::consts::TAU + t * 0.045 * (0.6 + azar(i, 14));
    let fase2 = azar(i, 15) * std::f32::consts::TAU - t * 0.03 * (0.6 + azar(i, 16));
    let tau = std::f32::consts::TAU;
    // La tercera curva, larga y lenta, hace que unas olas se junten y otras se abran.
    base + amp * (0.72 * (u * tau * f1 + fase).sin() + 0.30 * (u * tau * f2 + fase2).sin() + 0.45 * (u * tau * 0.33 + fase * 0.6).cos())
}

/// Altura (0 a 1) de la onda `i` de `k` del dibujo «Ondas» (mas agitadas que las capas).
pub fn onda_suelta(i: u32, k: u32, u: f32, t: f32, tam: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let base = 0.42 + 0.5 * (i as f32 + 1.0) / (k as f32 + 1.0);
    let amp = 0.055 * tam * (0.6 + azar(i, 1));
    let largo = 0.8 + azar(i, 2) * 1.2;
    let fase = t * (0.10 + azar(i, 3) * 0.12) * if i % 2 == 0 { 1.0 } else { -1.0 } + azar(i, 4) * tau;
    base + amp * (0.75 * (u * tau * largo + fase).sin() + 0.35 * (u * tau * largo * 2.1 - fase * 0.7).sin())
}

/// Altura (0 a 1) de una hebra del haz de neon `i`: la 0 es la principal y las demas se abren de ella.
pub fn hebra_neon(i: u32, k: u32, hebra: u32, u: f32, t: f32, tam: f32) -> f32 {
    let y = linea_neon(i, k, u, t, tam);
    if hebra == 0 {
        return y;
    }
    let abre = (u * std::f32::consts::TAU * (0.6 + 0.3 * azar(i, 51)) + t * 0.04 + azar(i, 52) * 6.0).sin();
    y + (hebra as f32 - 2.5) * 0.013 * tam * abre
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

/// Luz (0 a 1) de la columna `i` de `k`: dos ondas lentas que se cruzan.
pub fn luz_columna(i: u32, k: u32, t: f32) -> f32 {
    let u = i as f32 / k.max(1) as f32;
    let tau = std::f32::consts::TAU;
    let a = 0.5 + 0.5 * (u * tau * 1.15 - t * 0.055).sin();
    let b = 0.5 + 0.5 * (u * tau * 0.45 + t * 0.032 + 1.3).cos();
    // Un poco de variacion fija entre vecinas: el vidrio acanalado nunca es parejo.
    (0.10 + 0.90 * (0.62 * a * a + 0.38 * b) - 0.10 * azar(i, 41)).clamp(0.04, 1.0)
}

/// Cuantas columnas caben con el tamano elegido.
pub fn columnas(f: &Fondos) -> u32 {
    ((f.cantidad.clamp(4, 120) as f32 / f.tamano.clamp(0.2, 4.0)) as u32).clamp(4, 160)
}

/// Color de una columna: recorre los colores elegidos y se corre muy despacio.
pub fn color_columna(f: &Fondos, i: u32, k: u32, t: f32) -> (f32, f32, f32) {
    let u = (i as f32 / k.max(1) as f32 + t * 0.0015).rem_euclid(1.0);
    // Ida y vuelta: el ultimo color empalma con el primero sin un corte.
    paleta(&f.colores, 1.0 - (2.0 * u - 1.0).abs())
}

/// Degradado recto entre dos puntos.
unsafe fn recto(dc: &ID2D1DeviceContext, p0: (f32, f32), p1: (f32, f32), paradas: &[(f32, D2D1_COLOR_F)]) -> Option<ID2D1LinearGradientBrush> {
    let v: Vec<D2D1_GRADIENT_STOP> = paradas.iter().map(|(position, color)| D2D1_GRADIENT_STOP { position: *position, color: *color }).collect();
    let col = (**dc).CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
    dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: p0.0, y: p0.1 }, endPoint: D2D_POINT_2F { x: p1.0, y: p1.1 } }, None, &col).ok()
}

/// Mas claro (k > 0) o mas oscuro (k < 0).
fn luz(c: D2D1_COLOR_F, k: f32) -> D2D1_COLOR_F {
    let m = if k > 0.0 { 1.0 } else { 0.0 };
    let f = |v: f32| v + (m - v) * k.abs();
    D2D1_COLOR_F { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
}

// Las curvas se dibujan con tiras de textura y no con trazos: Direct2D calcula los trazos en el procesador,
// y con sombra y resplandor en 4K se llevaban un nucleo entero. Aqui el perfil (sombra, luz, cuerpo) se
// pinta una vez en una textura angosta y la tarjeta grafica la repite, inclinada, a lo largo de la curva.

/// Cuantos tramos lleva una curva hecha de tiras.
const TIRAS: usize = 96;

/// Textura de un perfil, guardada mientras no cambien sus datos. `px(i)` da el color premultiplicado (RGBA
/// de 0 a 1) del punto `i` de `n`. Vertical (`de_pie`) o a lo ancho.
unsafe fn perfil(dc: &ID2D1DeviceContext, clave: u64, n: u32, de_pie: bool, px: impl Fn(f32) -> [f32; 4]) -> Option<ID2D1Bitmap1> {
    thread_local!(static PERFILES: RefCell<std::collections::HashMap<(usize, u64, u32), ID2D1Bitmap1>> = RefCell::new(Default::default()));
    let k = (dc.as_raw() as usize, clave, n);
    if let Some(b) = PERFILES.with(|p| p.borrow().get(&k).cloned()) {
        return Some(b);
    }
    let fila = |i: u32| {
        let c = px(i as f32 + 0.5);
        [c[2], c[1], c[0], c[3]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let datos: Vec<u8> = if de_pie { (0..n).flat_map(|i| fila(i).repeat(4)).collect() } else { (0..n).flat_map(fila).collect::<Vec<u8>>().repeat(4) };
    let b = if de_pie { crate::render::bitmap_bgra(dc, 4, n, &datos) } else { crate::render::bitmap_bgra(dc, n, 4, &datos) }?;
    PERFILES.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 48 {
            p.clear();
        }
        p.insert(k, b.clone());
    });
    Some(b)
}

fn clave_de(tipo: u64, c: D2D1_COLOR_F, extra: f32) -> u64 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u64;
    tipo << 56 | q(c.r) << 48 | q(c.g) << 40 | q(c.b) << 32 | extra.to_bits() as u64
}

/// Una pieza de textura: donde va (antes de inclinarla), que parte se usa, su tinte y su inclinacion.
type Tira = (D2D_RECT_F, D2D_RECT_U, D2D1_COLOR_F, windows::Foundation::Numerics::Matrix3x2);

unsafe fn pegar(dc: &ID2D1DeviceContext, tex: &ID2D1Bitmap1, tiras: &[Tira]) -> bool {
    let Ok(d3) = dc.cast::<ID2D1DeviceContext3>() else { return false };
    let Ok(lote) = d3.CreateSpriteBatch() else { return false };
    let Some(t) = tiras.first() else { return true };
    let paso = std::mem::size_of::<Tira>() as u32;
    if lote.AddSprites(tiras.len() as u32, &t.0, Some(&t.1), Some(&t.2), Some(&t.3), paso, paso, paso, paso).is_err() {
        return false;
    }
    // Los lotes se dibujan sin suavizado: aqui no hace falta, el borde suave viene en la textura.
    let antes = dc.GetAntialiasMode();
    dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    d3.DrawSpriteBatch(&lote, 0, tiras.len() as u32, tex, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_SPRITE_OPTIONS_CLAMP_TO_SOURCE_RECTANGLE);
    dc.SetAntialiasMode(antes);
    true
}

/// Tiras que siguen la curva `alturas` (en pixeles): cada una va de `arriba` a `abajo` respecto de ella y
/// toma las filas `src` de la textura.
fn a_lo_largo(alturas: &[f32], w: f32, arriba: f32, abajo: f32, src: (u32, u32), tinte: impl Fn(f32) -> D2D1_COLOR_F) -> Vec<Tira> {
    let n = alturas.len() - 1;
    // En pasos de 4 pixeles enteros: dos tiras vecinas comparten el borde exacto.
    let x = |j: usize| if j == n { w } else { (j as f32 / n as f32 * w / 4.0).round() * 4.0 };
    (0..n)
        .map(|j| {
            let (x0, x1) = (x(j), x(j + 1));
            let cae = (alturas[j + 1] - alturas[j]) / (x1 - x0).max(1.0);
            (
                D2D_RECT_F { left: 0.0, top: arriba, right: x1 - x0, bottom: abajo },
                D2D_RECT_U { left: 1, top: src.0, right: 3, bottom: src.1 },
                tinte((j as f32 + 0.5) / n as f32),
                windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: cae, M21: 0.0, M22: 1.0, M31: x0, M32: alturas[j] },
            )
        })
        .collect()
}

/// Una ola rellena con volumen: sombra sobre la de atras, un filo de luz en la cresta y un degradado que
/// se oscurece hacia abajo. `alturas` en pixeles.
unsafe fn ola(dc: &ID2D1DeviceContext, alturas: &[f32], w: f32, h: f32, c: D2D1_COLOR_F, op: f32) {
    const SOMBRA: f32 = 0.070;
    const CUERPO: f32 = 0.42;
    let n = ((SOMBRA + CUERPO) * h).ceil().max(8.0) as u32;
    let cresta = SOMBRA * h;
    let filo_g = (h / 1080.0).max(0.8) * 1.6;
    // Sobre olas claras la sombra pesa menos, o se veria sucia.
    let claridad = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let fuerza = 0.24 - 0.13 * claridad;
    let tex = perfil(dc, clave_de(1, c, h), n, true, |y| {
        let dentro = (y - cresta + 0.5).clamp(0.0, 1.0);
        let baja = ((y - cresta) / h).max(0.0);
        let cuerpo = if baja < 0.147 { mezclar(luz(c, 0.10), c, baja / 0.147) } else { mezclar(c, luz(c, -0.30), ((baja - 0.147) / (CUERPO - 0.147)).min(1.0)) };
        let brillo = 0.34 * (-((y - cresta).max(0.0) / filo_g)).exp();
        let m = luz(cuerpo, brillo);
        let s = fuerza * (y / cresta).min(1.0).powf(2.4) * (1.0 - dentro);
        [m.r * dentro, m.g * dentro, m.b * dentro, dentro + s]
    });
    let parejo = D2D1_COLOR_F { r: op, g: op, b: op, a: op };
    let listo = tex.is_some_and(|t| {
        let mut v = a_lo_largo(alturas, w, -cresta, n as f32 - cresta, (0, n), |_| parejo);
        // De ahi al borde de abajo, el ultimo color.
        v.extend(a_lo_largo(alturas, w, n as f32 - cresta, h, (n - 2, n - 1), |_| parejo));
        pegar(dc, &t, &v)
    });
    if listo {
        return;
    }
    // Windows sin lotes de texturas: la ola lisa, con su contorno.
    let Ok(fab) = dc.GetFactory() else { return };
    let Ok(area) = fab.CreatePathGeometry() else { return };
    let Ok(s) = area.Open() else { return };
    s.BeginFigure(D2D_POINT_2F { x: 0.0, y: h + 2.0 }, D2D1_FIGURE_BEGIN_FILLED);
    for (j, y) in alturas.iter().enumerate() {
        s.AddLine(D2D_POINT_2F { x: j as f32 / (alturas.len() - 1) as f32 * w, y: *y });
    }
    s.AddLine(D2D_POINT_2F { x: w, y: h + 2.0 });
    s.EndFigure(D2D1_FIGURE_END_CLOSED);
    let _ = s.Close();
    if let Ok(b) = dc.CreateSolidColorBrush(&D2D1_COLOR_F { a: op, ..c }, None) {
        dc.FillGeometry(&area, &b, None);
    }
}

/// Una linea de luz: nucleo fino casi blanco, color alrededor y un resplandor ancho que se apaga.
/// `color(u)` da el color y la opacidad a lo largo. Una hebra es la misma linea sin resplandor.
unsafe fn linea_de_luz(dc: &ID2D1DeviceContext, alturas: &[f32], w: f32, grosor: f32, hebra: bool, color: impl Fn(f32) -> D2D1_COLOR_F) {
    let radio = if hebra { grosor * 1.5 } else { grosor * 26.0 };
    let n = (radio * 2.0).ceil().max(6.0) as u32;
    let medio = n as f32 / 2.0;
    let blanco = D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    // Todo lo que lleva color sale de un perfil blanco teñido; el nucleo claro va aparte, encima.
    let halo = perfil(dc, clave_de(if hebra { 3 } else { 2 }, blanco, grosor), n, true, |y| {
        let r = (y - medio).abs();
        let a = if hebra {
            0.36 * (1.0 - r / (grosor * 0.9)).clamp(0.0, 1.0)
        } else {
            let g = |s: f32| (-(r / (grosor * s)).powi(2)).exp();
            let borde = (1.0 - r / radio).clamp(0.0, 1.0);
            (0.13 * g(13.0) + 0.20 * g(5.0) + 0.85 * g(1.15)) * borde.sqrt()
        };
        [a; 4]
    });
    let tinte = |u: f32| {
        let c = color(u);
        D2D1_COLOR_F { r: c.r * c.a, g: c.g * c.a, b: c.b * c.a, a: c.a }
    };
    if let Some(t) = halo {
        pegar(dc, &t, &a_lo_largo(alturas, w, -medio, medio, (0, n), tinte));
    }
    if hebra {
        return;
    }
    let m = (grosor * 3.0).ceil().max(4.0) as u32;
    let mm = m as f32 / 2.0;
    if let Some(t) = perfil(dc, clave_de(4, blanco, grosor), m, true, |y| [0.60 * (-((y - mm) / (grosor * 0.55)).powi(2)).exp(); 4]) {
        pegar(dc, &t, &a_lo_largo(alturas, w, -mm, mm, (0, m), |u| {
            let a = color(u).a;
            D2D1_COLOR_F { r: a, g: a, b: a, a }
        }));
    }
}

/// Alturas en pixeles de una curva, para hacerla de tiras.
fn muestrear(h: f32, y: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..=TIRAS).map(|j| y(j as f32 / TIRAS as f32) * h).collect()
}

/// Un grano finisimo encima. En los degradados oscuros la pantalla no tiene tonos intermedios y se ven
/// franjas; con esto se funden.
unsafe fn grano(dc: &ID2D1DeviceContext, w: f32, h: f32) {
    thread_local!(static GRANO: RefCell<Option<(usize, ID2D1BitmapBrush1)>> = const { RefCell::new(None) });
    let de = dc.as_raw() as usize;
    let b = GRANO.with(|g| g.borrow().as_ref().filter(|x| x.0 == de).map(|x| x.1.clone())).or_else(|| {
        const L: u32 = 128;
        // Blanco o negro con una opacidad de 0 a 4 sobre 255: no se ve como textura, solo rompe la franja.
        let px: Vec<u8> = (0..L * L)
            .flat_map(|i| {
                let a = (azar(i, 61) * 5.0) as u8;
                let c = if azar(i, 62) > 0.5 { a } else { 0 };
                [c, c, c, a]
            })
            .collect();
        let bmp = crate::render::bitmap_bgra(dc, L, L, &px)?;
        let p = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
        let b = dc.CreateBitmapBrush(&bmp, Some(&p), None).ok()?;
        GRANO.with(|g| *g.borrow_mut() = Some((de, b.clone())));
        Some(b)
    });
    if let Some(b) = b {
        dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
    }
}

/// Mancha de luz: un circulo con degradado radial que se apaga hacia el borde.
unsafe fn mancha(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    // Cae como una campana y no en linea recta: sin eso se nota el borde del circulo.
    let en = |position: f32, a: f32| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { a: c.a * a, ..c } };
    let paradas = [en(0.0, 1.0), en(0.30, 0.78), en(0.60, 0.30), en(0.82, 0.07), en(1.0, 0.0)];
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
                let alturas = muestrear(h, |u| onda_capa(i, k, u, t, tam));
                let (r, g, b) = paleta_olas(f, (i + 1) as f32 / k as f32);
                ola(dc, &alturas, w, h, D2D1_COLOR_F { r, g, b, a: 1.0 }, op.max(0.35));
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
            // Haces de luz: cada uno es una linea que resplandece y cuatro hebras finas que se abren y
            // se juntan con ella. El color pasa al siguiente a lo largo y se apaga en las puntas.
            let k = n.clamp(1, 12);
            let grosor = ((h / 1080.0).max(0.6) * tam.sqrt() * 1.7).max(1.2);
            for i in 0..k {
                let (a, b) = (color(col(i), 1.0), color(col(i + 1), 1.0));
                let tono = |u: f32| {
                    let punta = ((u * 3.2).min((1.0 - u) * 3.2)).clamp(0.0, 1.0);
                    D2D1_COLOR_F { a: op * punta * punta * (3.0 - 2.0 * punta), ..mezclar(a, b, u) }
                };
                for hebra in (0..5u32).rev() {
                    let alturas = muestrear(h, |u| hebra_neon(i, k, hebra, u, t, tam));
                    linea_de_luz(dc, &alturas, w, grosor, hebra > 0, tono);
                }
            }
        }
        "lineas" => {
            let k = columnas(f);
            let ancho = w / k as f32;
            let fondo = color(&f.color_fondo, 1.0);
            if let Ok(b) = dc.CreateSolidColorBrush(&fondo, None) {
                dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
            }
            // Cada columna es un canto de vidrio pulido: arista limpia a la izquierda, un reflejo fino, el
            // cuerpo que se apaga y una junta oscura de un pixel. La textura tiene los mismos pixeles que la
            // columna: agrandada se veia lavada.
            let n = (ancho.round() as u32).clamp(4, 512);
            let canto = perfil(dc, clave_de(5, D2D1_COLOR_F::default(), ancho.round()), n, false, |x| {
                let (px, u) = (x, x / n as f32);
                let campana = |c: f32, a: f32| (-((u - c) / a).powi(2)).exp();
                let cuerpo = 0.20 + 0.66 * campana(0.30, 0.22) + 0.24 * campana(0.74, 0.14);
                let reflejo = 0.55 * (-((px - 0.17 * n as f32) / (0.012 * n as f32).max(0.9)).powi(2)).exp();
                let borde = (px / 1.6).min(1.0) * ((n as f32 - px) / 1.6).min(1.0);
                [((cuerpo + reflejo).min(1.0) * borde).clamp(0.0, 1.0); 4]
            });
            let tiras: Vec<Tira> = (0..k)
                .map(|i| {
                    let (r, g, b) = color_columna(f, i, k, t);
                    let a = (luz_columna(i, k, t).powf(0.52) * op).clamp(0.0, 1.0);
                    // En pixeles enteros: una columna a medio pixel sale con las aristas borrosas.
                    let (x0, x1) = ((i as f32 * ancho).round(), ((i + 1) as f32 * ancho).round());
                    (D2D_RECT_F { left: x0, top: 0.0, right: x1, bottom: h }, D2D_RECT_U { left: 0, top: 1, right: n, bottom: 3 }, D2D1_COLOR_F { r: r * a, g: g * a, b: b * a, a }, IDENTIDAD)
                })
                .collect();
            if let Some(c) = canto {
                pegar(dc, &c, &tiras);
            }
            // La luz cae desde arriba y se pierde abajo.
            let en = |a: f32| D2D1_COLOR_F { a, ..fondo };
            if let Some(br) = recto(dc, (0.0, 0.0), (0.0, h), &[(0.0, en(0.22)), (0.30, en(0.0)), (0.58, en(0.12)), (0.82, en(0.52)), (1.0, en(0.84))]) {
                dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &br);
            }
            grano(dc, w, h);
        }
        "aurora" => {
            // Un cielo en degradado con los mismos colores y, encima, manchas grandes que se pasean.
            let base = color(&f.color_fondo, 1.0);
            let (c0, c1) = (color(col(0), 1.0), color(col(1), 1.0));
            if f.tipo == "generado" {
                if let Some(b) = recto(dc, (0.0, 0.0), (w * 0.35, h), &[(0.0, mezclar(base, c1, 0.22 * op)), (0.55, base), (1.0, mezclar(base, c0, 0.26 * op))]) {
                    dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, &b);
                }
            }
            for i in 0..n {
                let (fx, fy) = (0.05 + azar(i, 1) * 0.08, 0.04 + azar(i, 2) * 0.07);
                let cx = w * (0.5 + 0.42 * (t * fx + azar(i, 3) * std::f32::consts::TAU).sin());
                let cy = h * (0.5 + 0.40 * (t * fy + azar(i, 4) * std::f32::consts::TAU).cos());
                let r = lado * (0.30 + azar(i, 5) * 0.28) * tam;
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
            // Varias capas de ondas con volumen, translucidas, de atras hacia adelante.
            let capas = n.clamp(1, 8);
            for i in 0..capas {
                let alturas = muestrear(h, |u| onda_suelta(i, capas, u, t, tam));
                ola(dc, &alturas, w, h, color(col(i), 1.0), op * 0.72);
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

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Cada estilo, dibujado con lo mismo que usa el escritorio. Ninguno queda liso ni quieto.
    #[test]
    fn foto_fondos() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(gpu) = crate::render::Gpu::con_video() else { return eprintln!("saltada: sin tarjeta gráfica") };
        let (w, h) = (960u32, 540u32);
        for (k, _, _) in ESTILOS {
            let mut f = Fondos::default();
            aplicar_estilo(&mut f, k);
            assert_eq!(f.estilo, k, "{k} no carga nada");
            assert!(ANIMACIONES.iter().any(|a| a.0 == f.animacion), "{k}");
            let foto = |t: f32| {
                crate::video::pintar_aparte(&gpu, w, h, |dc| unsafe {
                    dc.Clear(Some(&color(&f.color_fondo, 1.0)));
                    let destino = dc.GetTarget().unwrap();
                    let lista = dc.CreateCommandList().unwrap();
                    dc.SetTarget(&lista);
                    let p = dc.CreateSolidColorBrush(&color(&f.color_fondo, 1.0), None).unwrap();
                    dc.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 }, &p);
                    formas(dc, &f, t, w as f32, h as f32);
                    lista.Close().unwrap();
                    dc.SetTarget(&destino);
                    if f.desenfoque > 0.3 {
                        let e = dc.CreateEffect(&CLSID_D2D1GaussianBlur).unwrap();
                        e.SetInput(0, &lista, true);
                        let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(f.desenfoque / 2.0).to_le_bytes());
                        dc.DrawImage(&e.GetOutput().unwrap(), None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    } else {
                        dc.DrawImage(&lista, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    }
                })
                .unwrap()
            };
            let (a, b) = (foto(40.0), foto(90.0));
            let luces: std::collections::HashSet<u8> = a.chunks_exact(4).step_by(97).map(|p| p[1]).collect();
            assert!(luces.len() > 6, "{k} quedo liso");
            assert!(a != b, "{k} no se mueve");
            if let Some(dir) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) {
                crate::imagenes::guardar_png(&dir.join(format!("fondo-{k}.png")), w, h, &a).unwrap();
            }
        }
    }

    /// Lo que le cuesta al procesador cada cuadro en 4K, por estilo. Con 30 cuadros por segundo, 1 ms es
    /// un 3 % de un nucleo. cargo test --release cuesta_poco -- --ignored --nocapture
    #[test]
    #[ignore]
    fn cuesta_poco() {
        use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
        let Ok(gpu) = crate::render::Gpu::con_video() else { return };
        let (w, h) = (3840u32, 2160u32);
        let cpu = || unsafe {
            let (mut a, mut b, mut k, mut u) = Default::default();
            let _ = GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut k, &mut u);
            let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 10_000.0;
            f(k) + f(u)
        };
        for (k, _, _) in ESTILOS {
            let mut f = Fondos::default();
            aplicar_estilo(&mut f, k);
            let mut ms = 0.0;
            crate::video::pintar_aparte(&gpu, w, h, |dc| unsafe {
                formas(dc, &f, 1.0, w as f32, h as f32);
                let _ = dc.Flush(None, None);
                let t0 = cpu();
                for n in 0..40 {
                    formas(dc, &f, n as f32 * 0.2, w as f32, h as f32);
                    let _ = dc.Flush(None, None);
                }
                ms = (cpu() - t0) / 40.0;
            })
            .unwrap();
            println!("{k}: {ms:.2} ms");
            assert!(ms < 12.0, "{k} le cuesta demasiado al procesador");
        }
    }
}

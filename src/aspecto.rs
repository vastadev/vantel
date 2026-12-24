//! Apariencia global: lo que la persona ajusta por encima del tema (acento, transparencia, efectos,
//! densidad, tamano y movimiento) y el aviso a las ventanas abiertas cuando algo de eso cambia.
//!
//! Cada app de Vantel es un proceso aparte. Antes leian el tema al abrirse y se quedaban con el: al
//! cambiarlo en Ajustes, la barra cambiaba y Archivos, PDF o Musica no. Ahora cada proceso espera
//! (dormido, sin consultar nada cada tanto) a que cambie `config.toml` o el modo claro u oscuro de
//! Windows, y se vuelve a pintar.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Aspecto {
    /// Color de acento para cualquier tema moderno (#RRGGBB). Vacio = el del tema.
    pub acento: String,
    /// Cuanta de la transparencia del tema se usa: 1 = toda, 0 = todo solido.
    pub transparencia: f32,
    /// "completo", "sobrio" (sin halos, sombras cortas) o "minimo" (sin sombras ni desenfoque).
    pub efectos: String,
    /// "compacta", "normal" o "comoda".
    pub densidad: String,
    /// Tamano de las ventanas de Vantel (1 = el de Windows).
    pub escala: f32,
    /// "sistema" (lo que diga Windows) o "reducido" (nada se mueve).
    pub movimiento: String,
    /// Color de las barras deslizables y de lo encendido en la barra, el notch y los widgets: "tema" (el
    /// acento), "tinta" (blanco en los temas oscuros, negro en los claros) o un #RRGGBB.
    pub controles: String,
}

impl Default for Aspecto {
    fn default() -> Self {
        Self { acento: String::new(), transparencia: 1.0, efectos: "completo".into(), densidad: "normal".into(), escala: 1.0, movimiento: "sistema".into(), controles: "tema".into() }
    }
}

pub const ESCALA_MIN: f32 = 0.9;
pub const ESCALA_MAX: f32 = 1.3;

/// 0 = el del tema, 0x01RRGGBB = elegido.
static ACENTO: AtomicU32 = AtomicU32::new(0);
/// En milesimas.
static TRANSPARENCIA: AtomicU32 = AtomicU32::new(1000);
static EFECTOS: AtomicU8 = AtomicU8::new(0);
static DENSIDAD: AtomicU8 = AtomicU8::new(1);
static ESCALA: AtomicU32 = AtomicU32::new(1000);
static QUIETO: AtomicBool = AtomicBool::new(false);
/// 0 = el acento del tema, 1 = la tinta, 0x01RRGGBB = elegido.
static CONTROLES: AtomicU32 = AtomicU32::new(0);

/// De que color van los controles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Controles {
    Tema,
    Tinta,
    Color(u32),
}

pub fn controles() -> Controles {
    match CONTROLES.load(Ordering::Relaxed) {
        0 => Controles::Tema,
        1 => Controles::Tinta,
        c => Controles::Color(c & 0x00FF_FFFF),
    }
}

/// «#RRGGBB» como numero, o None si no es un color.
pub fn leer_hex(v: &str) -> Option<u32> {
    v.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).and_then(|h| u32::from_str_radix(h, 16).ok())
}

/// Deja estos valores para todo el proceso (los usan `tema`, `diseno` y `kit`).
pub fn fijar(a: &Aspecto) {
    let milesimas = |v: f32, de: f32, a: f32| if v.is_finite() { (v.clamp(de, a) * 1000.0).round() as u32 } else { 1000 };
    ACENTO.store(leer_hex(&a.acento).map_or(0, |h| 0x0100_0000 | h), Ordering::Relaxed);
    TRANSPARENCIA.store(milesimas(a.transparencia, 0.0, 1.0), Ordering::Relaxed);
    EFECTOS.store(match a.efectos.as_str() { "sobrio" => 1, "minimo" => 2, _ => 0 }, Ordering::Relaxed);
    DENSIDAD.store(match a.densidad.as_str() { "compacta" => 0, "comoda" => 2, _ => 1 }, Ordering::Relaxed);
    ESCALA.store(milesimas(a.escala, ESCALA_MIN, ESCALA_MAX), Ordering::Relaxed);
    QUIETO.store(a.movimiento == "reducido", Ordering::Relaxed);
    CONTROLES.store(if a.controles == "tinta" { 1 } else { leer_hex(&a.controles).map_or(0, |h| 0x0100_0000 | h) }, Ordering::Relaxed);
}

pub fn acento() -> Option<u32> {
    let v = ACENTO.load(Ordering::Relaxed);
    (v != 0).then_some(v & 0x00FF_FFFF)
}

pub fn transparencia() -> f32 {
    TRANSPARENCIA.load(Ordering::Relaxed) as f32 / 1000.0
}

/// Halos alrededor de lo activo.
pub fn con_halos() -> bool {
    EFECTOS.load(Ordering::Relaxed) == 0
}

/// Vidrio detras de barras y paneles.
pub fn con_desenfoque() -> bool {
    EFECTOS.load(Ordering::Relaxed) < 2
}

/// Fuerza de las sombras (1, 0,5 o 0).
pub fn fuerza_sombra() -> f32 {
    match EFECTOS.load(Ordering::Relaxed) {
        0 => 1.0,
        1 => 0.5,
        _ => 0.0,
    }
}

/// Lo que se suma al alto de controles y filas segun la densidad.
pub fn holgura() -> f32 {
    match DENSIDAD.load(Ordering::Relaxed) {
        0 => -4.0,
        2 => 4.0,
        _ => 0.0,
    }
}

pub fn escala() -> f32 {
    ESCALA.load(Ordering::Relaxed) as f32 / 1000.0
}

pub fn sin_movimiento() -> bool {
    QUIETO.load(Ordering::Relaxed)
}

/// Escala de una ventana dibujada con Direct2D: la del monitor por la elegida en Ajustes.
pub fn dpi(h: HWND) -> f32 {
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(h) as f32 / 96.0 * escala() }
}

// ---------------------------------------------------------------------------------------------
// Aviso de cambios
// ---------------------------------------------------------------------------------------------

/// Mensaje que recibe una ventana Direct2D cuando cambio la apariencia.
pub const WM_ASPECTO: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 90;

/// Llama a `f` cada vez que cambia `config.toml` o el modo claro u oscuro de Windows. Un hilo por
/// proceso, dormido hasta que Windows avisa.
fn vigilar(f: impl Fn() + Send + 'static) {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE};
    use windows::Win32::System::Registry::{RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET};
    use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};
    static UNA: AtomicBool = AtomicBool::new(false);
    if cfg!(test) || UNA.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::hilo("aspecto", move || unsafe {
        let Ok(archivos) = FindFirstChangeNotificationW(&HSTRING::from(crate::config::carpeta().as_os_str()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME) else { return };
        let Ok(modo) = CreateEventW(None, false, false, None) else { return };
        let mut clave = HKEY::default();
        let hay_clave = RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), 0, KEY_NOTIFY, &mut clave).is_ok();
        let armar = || {
            if hay_clave {
                let _ = RegNotifyChangeKeyValue(clave, false, REG_NOTIFY_CHANGE_LAST_SET, modo, true);
            }
        };
        armar();
        let mut visto = crate::config::modificado();
        loop {
            let r = WaitForMultipleObjects(&[archivos, modo], false, INFINITE);
            if r == WAIT_FAILED {
                return;
            }
            // Un guardado son varios avisos seguidos: se espera a que termine.
            std::thread::sleep(std::time::Duration::from_millis(60));
            if r == WAIT_OBJECT_0 {
                let _ = FindNextChangeNotification(archivos);
                // En esa carpeta se guardan mas cosas; solo interesa la configuracion.
                let ahora = crate::config::modificado();
                if ahora.is_none() || ahora == visto {
                    continue;
                }
                visto = ahora;
            } else {
                armar();
                // El modo de Windows se lee como mucho una vez por segundo (ver `accesible`).
                std::thread::sleep(std::time::Duration::from_millis(1050));
            }
            f();
        }
    });
}

/// Ventana Direct2D: recibe `WM_ASPECTO` cuando hay que volver a pintar.
pub fn seguir_ventana(h: HWND) {
    let h = h.0 as isize;
    vigilar(move || unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(HWND(h as *mut _), WM_ASPECTO, WPARAM(0), LPARAM(0));
    });
}

/// La configuracion cambio en el disco desde la ultima vez que se pregunto.
pub fn cambio_afuera() -> bool {
    AFUERA.swap(false, Ordering::Relaxed)
}

static AFUERA: AtomicBool = AtomicBool::new(false);

/// Ventana egui: vuelve a aplicar el tema en su propio hilo, al comienzo del cuadro siguiente.
pub fn seguir_egui(ctx: &eframe::egui::Context) {
    static CAMBIO: AtomicBool = AtomicBool::new(false);
    static UNA: OnceLock<()> = OnceLock::new();
    if UNA.set(()).is_err() {
        return;
    }
    let c = ctx.clone();
    vigilar(move || {
        CAMBIO.store(true, Ordering::Relaxed);
        AFUERA.store(true, Ordering::Relaxed);
        c.request_repaint();
    });
    ctx.on_begin_pass("aspecto", std::sync::Arc::new(|ctx: &mut eframe::egui::Ui| {
        if CAMBIO.swap(false, Ordering::Relaxed) {
            crate::ajustes::reestilo(ctx.ctx());
        }
    }));
}

/// Marco de Windows (oscuro o claro) de una ventana Direct2D, segun el tema.
pub fn marco(h: HWND, claro: bool) {
    let oscuro = !claro as i32;
    unsafe {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn hex() {
        assert_eq!(leer_hex("#3DD68C"), Some(0x3DD68C));
        assert_eq!(leer_hex(" #ffffff "), Some(0xFFFFFF));
        for malo in ["", "3DD68C", "#3DD68", "#3DD68CFF", "#GGGGGG", "#+12345", "#ñññ"] {
            assert_eq!(leer_hex(malo), None, "{malo}");
        }
    }

    /// Una configuracion de antes (sin la seccion) o con valores raros queda como de fabrica.
    #[test]
    fn valores_por_defecto() {
        let a: Aspecto = toml::from_str("").unwrap();
        assert_eq!(a, Aspecto::default());
        let a: Aspecto = toml::from_str("densidad = \"compacta\"").unwrap();
        assert_eq!((a.densidad.as_str(), a.escala), ("compacta", 1.0));
    }
}

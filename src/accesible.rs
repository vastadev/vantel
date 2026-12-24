//! Lo que la persona eligio en Windows y Vantel respeta: modo claro u oscuro, efectos de
//! transparencia y animaciones. Se lee como mucho una vez por segundo.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

const CLARO: u8 = 1;
const LISO: u8 = 2;
const QUIETO: u8 = 4;

static ESTADO: AtomicU8 = AtomicU8::new(0);
/// Milisegundos desde el arranque de la ultima lectura (0 = nunca).
static LEIDO: AtomicU64 = AtomicU64::new(0);

fn estado() -> u8 {
    static T0: OnceLock<Instant> = OnceLock::new();
    let ahora = T0.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    let antes = LEIDO.load(Ordering::Relaxed);
    if antes == 0 || ahora > antes + 1000 {
        ESTADO.store(leer(), Ordering::Relaxed);
        LEIDO.store(ahora, Ordering::Relaxed);
    }
    ESTADO.load(Ordering::Relaxed)
}

/// Las pruebas no dependen de como tenga Windows quien las corre.
#[cfg(test)]
fn leer() -> u8 {
    CLARO
}

#[cfg(not(test))]
fn leer() -> u8 {
    use windows::core::w;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let numero = |n| {
        let (mut v, mut t) = (0u32, 4u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), n, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut t)) }.is_ok().then_some(v)
    };
    let mut anima = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut anima as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    let mut e = 0;
    if numero(w!("AppsUseLightTheme")) != Some(0) {
        e |= CLARO;
    }
    if numero(w!("EnableTransparency")) == Some(0) {
        e |= LISO;
    }
    if !anima.as_bool() {
        e |= QUIETO;
    }
    e
}

pub fn windows_claro() -> bool {
    estado() & CLARO != 0
}

pub fn sin_transparencia() -> bool {
    estado() & LISO != 0
}

/// «Efectos de animacion» apagado en Windows, o movimiento reducido en Ajustes: todo llega a su lugar sin moverse.
pub fn sin_animacion() -> bool {
    crate::aspecto::sin_movimiento() || estado() & QUIETO != 0
}

//! Interruptores rapidos (idea de OnlySwitch): ajustes de Windows que se prenden y apagan con un
//! toque desde el notch. Cada uno lee su estado real del sistema, asi nunca queda desfasado.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// (id, nombre, icono, es_accion). Las acciones no tienen estado: se ejecutan y listo.
pub const LISTA: [(&str, &str, &str, bool); 12] = [
    ("despierto", "Mantener despierto", "rayo", false),
    ("nomolestar", "No molestar", "luna", false),
    ("mic", "Silenciar micrófono", "microfono_mute", false),
    ("oscuro", "Modo oscuro", "bombilla", false),
    ("escritorio", "Ocultar escritorio", "casa", false),
    ("ocultos", "Archivos ocultos", "documento", false),
    ("extensiones", "Extensiones", "nota", false),
    ("autoocultar", "Ocultar barra de tareas", "ventana", false),
    ("captura", "Captura", "camara", true),
    ("portapapeles", "Vaciar portapapeles", "portapapeles", true),
    ("papelera", "Vaciar papelera", "basura", true),
    ("bloquear", "Bloquear", "candado", true),
];

const AVANZADO: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
const TEMA: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

fn leer_dword(sub: PCWSTR, valor: PCWSTR) -> Option<u32> {
    let mut v: u32 = 0;
    let mut tam = 4u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, sub, valor, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut tam)) };
    r.is_ok().then_some(v)
}

fn fijar_dword(sub: PCWSTR, valor: PCWSTR, v: u32) {
    let b = v.to_le_bytes();
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, sub, valor, REG_DWORD.0, Some(b.as_ptr() as *const _), 4);
    }
}

/// Avisa a Explorer y a las apps que algo cambio (para que se note sin reiniciar).
fn avisar(que: PCWSTR) {
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(que.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
        windows::Win32::UI::Shell::SHChangeNotify(windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED, windows::Win32::UI::Shell::SHCNF_IDLIST, None, None);
    }
}

/// La vista de iconos del escritorio (SHELLDLL_DefView dentro de Progman o de un WorkerW).
fn vista_escritorio() -> Option<HWND> {
    unsafe {
        if let Ok(p) = FindWindowW(w!("Progman"), None) {
            if let Ok(v) = FindWindowExW(p, None, w!("SHELLDLL_DefView"), None) {
                return Some(v);
            }
        }
        let mut w = FindWindowExW(None, None, w!("WorkerW"), None).ok();
        while let Some(h) = w {
            if let Ok(v) = FindWindowExW(h, None, w!("SHELLDLL_DefView"), None) {
                return Some(v);
            }
            w = FindWindowExW(None, h, w!("WorkerW"), None).ok();
        }
        None
    }
}

fn barra_autoocultar() -> bool {
    use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA};
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    (unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) } as u32) & ABS_AUTOHIDE != 0
}

/// Estado actual de un interruptor (las acciones siempre dan false).
pub fn estado(a: &crate::App, id: &str) -> bool {
    match id {
        "despierto" => crate::mantener_activo(),
        "nomolestar" => crate::notificaciones::no_molestar(a.cfg.notificaciones.no_molestar),
        "mic" => crate::audio::leer(true).is_some_and(|m| m.1),
        "oscuro" => leer_dword(TEMA, w!("AppsUseLightTheme")) == Some(0),
        "escritorio" => leer_dword(AVANZADO, w!("HideIcons")) == Some(1),
        "ocultos" => leer_dword(AVANZADO, w!("Hidden")) == Some(1),
        "extensiones" => leer_dword(AVANZADO, w!("HideFileExt")) == Some(0),
        "autoocultar" => barra_autoocultar(),
        _ => false,
    }
}

/// Prende/apaga o ejecuta. Devuelve true si el notch debe cerrarse (la accion abre otra cosa).
pub fn alternar(a: &crate::App, id: &str) -> bool {
    let on = estado(a, id);
    match id {
        "despierto" => crate::alternar_activo(),
        "nomolestar" => crate::clic_widget("nomolestar"),
        "mic" => crate::audio::alternar_silencio(true),
        "oscuro" => {
            let v = if on { 1 } else { 0 };
            fijar_dword(TEMA, w!("AppsUseLightTheme"), v);
            fijar_dword(TEMA, w!("SystemUsesLightTheme"), v);
            avisar(w!("ImmersiveColorSet"));
        }
        "escritorio" => {
            // El mismo comando que "Mostrar iconos del escritorio" del menu del escritorio.
            if let Some(v) = vista_escritorio() {
                unsafe {
                    let _ = SendMessageW(v, WM_COMMAND, WPARAM(0x7402), LPARAM(0));
                }
            } else {
                fijar_dword(AVANZADO, w!("HideIcons"), if on { 0 } else { 1 });
            }
        }
        "ocultos" => {
            fijar_dword(AVANZADO, w!("Hidden"), if on { 2 } else { 1 });
            avisar(w!("ShellState"));
        }
        "extensiones" => {
            fijar_dword(AVANZADO, w!("HideFileExt"), if on { 1 } else { 0 });
            avisar(w!("ShellState"));
        }
        "autoocultar" => {
            use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA};
            let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, lParam: LPARAM(if on { ABS_ALWAYSONTOP } else { ABS_AUTOHIDE } as isize), ..Default::default() };
            unsafe {
                SHAppBarMessage(ABM_SETSTATE, &mut d);
            }
        }
        "captura" => {
            crate::recorte::abrir_con_demora();
            return true;
        }
        "portapapeles" => unsafe {
            use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
            if OpenClipboard(None).is_ok() {
                let _ = EmptyClipboard();
                let _ = CloseClipboard();
            }
        },
        "papelera" => unsafe {
            use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
            let _ = SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
        },
        "bloquear" => unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
            return true;
        },
        _ => {}
    }
    false
}

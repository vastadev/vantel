//! Escritorios virtuales de Windows.
//!
//! Se leen del registro, donde el Explorador anota la lista de escritorios, sus nombres y cual
//! esta en uso. Para cambiar, crear o cerrar se usan los mismos atajos de teclado de Windows
//! (Ctrl + Win + flechas, D y F4). Asi no depende de interfaces internas que cambian en cada
//! version de Windows: funciona igual en Windows 10 y 11.
//!
//! Un hilo aparte espera los cambios del registro y deja una marca; la barra la revisa en su
//! ciclo rapido y recien ahi vuelve a leer, asi que no hay sondeo constante.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::HSTRING;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const EXPLORADOR: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

#[derive(Clone, Default, PartialEq)]
pub struct Estado {
    /// Nombre de cada escritorio (vacio si el usuario no le puso uno).
    pub nombres: Vec<String>,
    /// Indice del escritorio en uso.
    pub actual: usize,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);
static CAMBIO: AtomicBool = AtomicBool::new(true);
static VIGILANDO: AtomicBool = AtomicBool::new(false);

/// Lee un valor binario del registro (HKCU).
fn binario(clave: &str, valor: &str) -> Option<Vec<u8>> {
    unsafe {
        let (k, v) = (HSTRING::from(clave), HSTRING::from(valor));
        let mut tam = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, None, Some(&mut tam)).is_err() || tam == 0 {
            return None;
        }
        let mut buf = vec![0u8; tam as usize];
        RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut tam)).ok().ok()?;
        buf.truncate(tam as usize);
        Some(buf)
    }
}

fn texto(clave: &str, valor: &str) -> Option<String> {
    unsafe {
        let (k, v) = (HSTRING::from(clave), HSTRING::from(valor));
        let mut buf = [0u16; 260];
        let mut tam = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut tam)).ok().ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// GUID de 16 bytes (como lo guarda Windows) en su forma de texto {XXXXXXXX-XXXX-...}.
fn guid_texto(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// Sesion de Windows de este proceso (Windows 10 guarda el escritorio actual por sesion).
fn sesion() -> u32 {
    let mut s = 0u32;
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut s);
    }
    s
}

fn leer() -> Estado {
    let base = format!(r"{EXPLORADOR}\VirtualDesktops");
    let ids = binario(&base, "VirtualDesktopIDs").unwrap_or_default();
    let ids: Vec<&[u8]> = ids.chunks_exact(16).collect();
    // Windows 11 lo guarda junto a la lista; Windows 10, por sesion.
    let actual = binario(&base, "CurrentVirtualDesktop")
        .or_else(|| binario(&format!(r"{EXPLORADOR}\SessionInfo\{}\VirtualDesktops", sesion()), "CurrentVirtualDesktop"));
    if ids.is_empty() {
        // Nunca se creo un segundo escritorio: hay uno solo.
        return Estado { nombres: vec![String::new()], actual: 0 };
    }
    let nombres = ids.iter().map(|g| texto(&format!(r"{base}\Desktops\{}", guid_texto(g)), "Name").unwrap_or_default()).collect();
    let actual = actual.and_then(|a| ids.iter().position(|g| *g == a.as_slice())).unwrap_or(0);
    Estado { nombres, actual }
}

/// Hilo que despierta cuando cambia algo bajo la clave del Explorador.
fn vigilar() {
    if VIGILANDO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(EXPLORADOR), 0, KEY_NOTIFY, &mut k).is_err() {
            VIGILANDO.store(false, Ordering::SeqCst);
            return;
        }
        loop {
            // Sin evento: la llamada se bloquea hasta el siguiente cambio.
            if RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, windows::Win32::Foundation::HANDLE::default(), false).is_err() {
                break;
            }
            CAMBIO.store(true, Ordering::SeqCst);
        }
        let _ = RegCloseKey(k);
        VIGILANDO.store(false, Ordering::SeqCst);
    });
}

/// Estado actual (lo vuelve a leer solo si algo cambio).
pub fn estado() -> Estado {
    vigilar();
    let mut g = ESTADO.lock().unwrap_or_else(|e| e.into_inner());
    if CAMBIO.swap(false, Ordering::SeqCst) || g.is_none() {
        *g = Some(leer());
    }
    g.clone().unwrap_or_default()
}

/// True si cambio el escritorio o la lista desde la ultima vez (para repintar la barra).
pub fn hubo_cambio() -> bool {
    if !CAMBIO.load(Ordering::SeqCst) {
        return false;
    }
    let antes = ESTADO.lock().ok().and_then(|g| g.clone());
    Some(estado()) != antes
}

/// Texto de cada escritorio en la barra: su nombre si lo tiene, si no su numero.
pub fn etiqueta(e: &Estado, i: usize, con_nombres: bool) -> String {
    match e.nombres.get(i) {
        Some(n) if con_nombres && !n.is_empty() => n.clone(),
        _ => (i + 1).to_string(),
    }
}

fn tecla(vk: VIRTUAL_KEY, arriba: bool) -> INPUT {
    let mut flags = if arriba { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if matches!(vk, VK_LEFT | VK_RIGHT) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } } }
}

/// Ctrl + Win + `teclas` (cada una se presiona y se suelta), de una sola vez.
fn atajo(teclas: &[VIRTUAL_KEY]) {
    let mut v = vec![tecla(VK_LCONTROL, false), tecla(VK_LWIN, false)];
    for t in teclas {
        v.push(tecla(*t, false));
        v.push(tecla(*t, true));
    }
    v.push(tecla(VK_LWIN, true));
    v.push(tecla(VK_LCONTROL, true));
    unsafe {
        SendInput(&v, std::mem::size_of::<INPUT>() as i32);
    }
    CAMBIO.store(true, Ordering::SeqCst);
}

/// Va al escritorio `i` dando los pasos necesarios hacia la izquierda o la derecha.
pub fn ir(i: usize) {
    let e = estado();
    if i >= e.nombres.len() || i == e.actual {
        return;
    }
    let (vk, n) = if i > e.actual { (VK_RIGHT, i - e.actual) } else { (VK_LEFT, e.actual - i) };
    atajo(&vec![vk; n]);
}

/// Escritorio siguiente o anterior (para la rueda del mouse).
pub fn mover(paso: i32) {
    let e = estado();
    let i = e.actual as i32 + paso;
    if i >= 0 && (i as usize) < e.nombres.len() {
        ir(i as usize);
    }
}

pub fn crear() {
    atajo(&[VK_D]);
}

pub fn cerrar_actual() {
    if estado().nombres.len() > 1 {
        atajo(&[VK_F4]);
    }
}

/// Cierra el escritorio `i` sin quedarse en el: Windows solo deja cerrar el actual, asi que se
/// va hasta el, se cierra (sus ventanas pasan al vecino) y se vuelve al que estabas.
pub fn cerrar(i: usize) {
    let e = estado();
    let n = e.nombres.len();
    if n <= 1 || i >= n {
        return;
    }
    if i == e.actual {
        cerrar_actual();
        return;
    }
    let orig = e.actual;
    std::thread::spawn(move || {
        let pausa = || std::thread::sleep(std::time::Duration::from_millis(260));
        let pasos = |desde: usize, hasta: usize| {
            let (vk, k) = if hasta > desde { (VK_RIGHT, hasta - desde) } else { (VK_LEFT, desde - hasta) };
            for _ in 0..k {
                atajo(&[vk]);
                pausa();
            }
        };
        pasos(orig, i);
        atajo(&[VK_F4]);
        pausa();
        // Al cerrar, Windows pasa al de la izquierda (o al nuevo primero si era el primero).
        let ahora = i.saturating_sub(1);
        let destino = if orig < i { orig } else { orig - 1 };
        pasos(ahora, destino);
        CAMBIO.store(true, Ordering::SeqCst);
    });
}

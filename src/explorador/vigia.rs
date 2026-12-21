//! Vigia de las carpetas que se ven: cuando algo se crea, borra, renombra o cambia en ellas
//! (una descarga que termina, un archivo copiado desde otro programa), avisa a la ventana para
//! que las recargue sin esperar a que el usuario vuelva a la ventana.
//!
//! Un solo hilo espera con `FindFirstChangeNotificationW` sobre cada carpeta visible (sin
//! subcarpetas). Junta los avisos que llegan seguidos (una descarga escribe muchas veces) y manda
//! uno solo por carpeta.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Algo cambio en una carpeta vigilada; la lista de cuales se saca con `cambiadas()`.
pub const WM_CARPETA: u32 = WM_APP + 46;

/// Tiempo de calma antes de avisar (para juntar rafagas de cambios).
const CALMA: Duration = Duration::from_millis(400);
/// Aunque no haya calma (una descarga escribe sin parar), se avisa a lo mas cada este tiempo:
/// si no, el archivo nuevo no aparecia hasta que la descarga terminaba.
const TOPE: Duration = Duration::from_millis(1000);

struct Estado {
    hwnd: isize,
    rutas: Vec<PathBuf>,
    cambiadas: Vec<PathBuf>,
    /// Evento para que el hilo relea `rutas` (handle como isize: HANDLE no es Send).
    despertar: isize,
}

fn estado() -> &'static Mutex<Estado> {
    static E: OnceLock<Mutex<Estado>> = OnceLock::new();
    E.get_or_init(|| {
        let ev = unsafe { CreateEventW(None, false, false, None) }.map(|h| h.0 as isize).unwrap_or(0);
        if ev != 0 {
            std::thread::spawn(hilo);
        }
        Mutex::new(Estado { hwnd: 0, rutas: Vec::new(), cambiadas: Vec::new(), despertar: ev })
    })
}

/// Vigila estas carpetas (reemplaza a las anteriores). Las que no existen se ignoran.
pub fn seguir(hwnd: HWND, mut rutas: Vec<PathBuf>) {
    rutas.retain(|r| r.is_dir());
    rutas.dedup();
    let Ok(mut e) = estado().lock() else { return };
    e.hwnd = hwnd.0 as isize;
    if e.rutas == rutas {
        return;
    }
    e.rutas = rutas;
    if e.despertar != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(e.despertar as *mut _));
        }
    }
}

/// Carpetas que cambiaron desde la ultima vez (se vacia al leer).
pub fn cambiadas() -> Vec<PathBuf> {
    estado().lock().map(|mut e| std::mem::take(&mut e.cambiadas)).unwrap_or_default()
}

fn hilo() {
    // Espera a que `estado()` termine de inicializarse.
    std::thread::sleep(Duration::from_millis(50));
    let despertar = loop {
        if let Ok(e) = estado().lock() {
            break HANDLE(e.despertar as *mut _);
        }
    };
    loop {
        let rutas = estado().lock().map(|e| e.rutas.clone()).unwrap_or_default();
        let mut abiertas: Vec<(PathBuf, HANDLE)> = Vec::new();
        for r in rutas {
            let filtro = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_ATTRIBUTES;
            if let Ok(h) = unsafe { FindFirstChangeNotificationW(&HSTRING::from(r.as_os_str()), false, filtro) } {
                abiertas.push((r, h));
            }
        }
        let mut esperar: Vec<HANDLE> = vec![despertar];
        esperar.extend(abiertas.iter().map(|(_, h)| *h));
        // Carpetas con cambios aun no avisados, y desde cuando hay calma.
        let mut sucias: Vec<usize> = Vec::new();
        let (mut ultimo, mut desde) = (Instant::now(), Instant::now());
        loop {
            let espera = if sucias.is_empty() { INFINITE } else { CALMA.saturating_sub(ultimo.elapsed()).min(TOPE.saturating_sub(desde.elapsed())).as_millis() as u32 };
            let r = unsafe { WaitForMultipleObjects(&esperar, false, espera) };
            if r == WAIT_TIMEOUT {
                avisar(sucias.drain(..).map(|i| abiertas[i].0.clone()).collect());
                continue;
            }
            let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if i == 0 {
                // Cambio la lista de carpetas: avisa lo pendiente y vuelve a abrir.
                avisar(sucias.drain(..).map(|i| abiertas[i].0.clone()).collect());
                break;
            }
            if i >= esperar.len() {
                // Fallo la espera: se reabre todo tras una pausa.
                std::thread::sleep(Duration::from_millis(500));
                break;
            }
            let k = i - 1;
            if sucias.is_empty() {
                desde = Instant::now();
            }
            if !sucias.contains(&k) {
                sucias.push(k);
            }
            ultimo = Instant::now();
            if unsafe { FindNextChangeNotification(abiertas[k].1) }.is_err() {
                // La carpeta ya no existe (se borro o se desconecto la unidad).
                avisar(sucias.drain(..).map(|i| abiertas[i].0.clone()).collect());
                std::thread::sleep(Duration::from_millis(500));
                break;
            }
        }
        for (_, h) in abiertas {
            unsafe {
                let _ = FindCloseChangeNotification(h);
            }
        }
    }
}

/// Una carpeta cambio mientras se estaba recargando: se vuelve a avisar en un momento, para no
/// perder el cambio (si no, lo nuevo no aparecia hasta el siguiente cambio).
pub fn reavisar(rutas: Vec<PathBuf>) {
    if rutas.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        avisar(rutas);
    });
}

fn avisar(rutas: Vec<PathBuf>) {
    if rutas.is_empty() {
        return;
    }
    let hwnd = {
        let Ok(mut e) = estado().lock() else { return };
        for r in rutas {
            if !e.cambiadas.contains(&r) {
                e.cambiadas.push(r);
            }
        }
        e.hwnd
    };
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_CARPETA, WPARAM(0), LPARAM(0));
        }
    }
}

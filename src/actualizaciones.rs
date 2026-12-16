//! Actualizaciones de Windows pendientes.
//!
//! Pregunta al agente de Windows Update (la misma API que usa Configuracion) cuantas
//! actualizaciones hay sin instalar. La busqueda puede tardar varios segundos, asi que corre en un
//! hilo propio al iniciar y despues cada 4 horas; la barra solo lee el ultimo resultado.
//! Tambien revisa si Windows esta esperando un reinicio para terminar de instalar.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{BSTR, HSTRING};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegOpenKeyExW, RegCloseKey, HKEY, HKEY_LOCAL_MACHINE, KEY_READ};
use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};

/// -1 = todavia no se sabe.
static PENDIENTES: AtomicI32 = AtomicI32::new(-1);
static REINICIO: AtomicBool = AtomicBool::new(false);
static INICIADO: AtomicBool = AtomicBool::new(false);
static TITULOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ULTIMA: Mutex<Option<Instant>> = Mutex::new(None);

const CADA: Duration = Duration::from_secs(4 * 3600);

/// Arranca el hilo de busqueda (una vez).
pub fn iniciar() {
    if INICIADO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        revisar();
        std::thread::sleep(CADA);
    });
}

/// Vuelve a buscar ya (por ejemplo, al hacer clic en el widget).
pub fn buscar_ahora() {
    // Evita repetir si se busco hace menos de un minuto.
    let reciente = ULTIMA.lock().ok().and_then(|u| *u).map(|t| t.elapsed() < Duration::from_secs(60)).unwrap_or(false);
    if !reciente {
        std::thread::spawn(revisar);
    }
}

fn revisar() {
    if let Ok(mut u) = ULTIMA.lock() {
        *u = Some(Instant::now());
    }
    REINICIO.store(reinicio_pendiente(), Ordering::Relaxed);
    match buscar() {
        Some(t) => {
            PENDIENTES.store(t.len() as i32, Ordering::Relaxed);
            if let Ok(mut g) = TITULOS.lock() {
                *g = t;
            }
        }
        None => crate::config::log(crate::i18n::tr("Actualizaciones: no se pudo consultar Windows Update.")),
    }
}

fn buscar() -> Option<Vec<String>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let sesion: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER).ok()?;
        let buscador = sesion.CreateUpdateSearcher().ok()?;
        let r = buscador.Search(&BSTR::from("IsInstalled=0 and IsHidden=0")).ok()?;
        let lista = r.Updates().ok()?;
        let n = lista.Count().ok()?;
        let mut v = Vec::new();
        for i in 0..n {
            if let Ok(u) = lista.get_Item(i) {
                if let Ok(t) = u.Title() {
                    v.push(t.to_string());
                }
            }
        }
        Some(v)
    }
}

/// Windows deja esta clave mientras espera un reinicio para terminar de instalar.
fn reinicio_pendiente() -> bool {
    unsafe {
        let mut k = HKEY::default();
        let clave = HSTRING::from(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired");
        let hay = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &clave, 0, KEY_READ, &mut k).is_ok();
        if hay {
            let _ = RegCloseKey(k);
        }
        hay
    }
}

/// Cantidad pendiente (None si todavia no termino la primera busqueda).
pub fn pendientes() -> Option<usize> {
    iniciar();
    let n = PENDIENTES.load(Ordering::Relaxed);
    (n >= 0).then_some(n as usize)
}

pub fn reinicio() -> bool {
    REINICIO.load(Ordering::Relaxed)
}

/// Hay algo que hacer: actualizaciones pendientes o un reinicio.
pub fn hay_algo() -> bool {
    reinicio() || pendientes().unwrap_or(0) > 0
}

/// Texto del widget en la barra.
pub fn texto() -> String {
    if reinicio() {
        return crate::i18n::tr("Reiniciar").into();
    }
    match pendientes() {
        None => "…".into(),
        Some(0) => crate::i18n::tr("Al día").into(),
        Some(n) => n.to_string(),
    }
}

/// Nombres de las actualizaciones pendientes (para la ayuda emergente o un desplegable).
#[allow(dead_code)]
pub fn titulos() -> Vec<String> {
    TITULOS.lock().map(|g| g.clone()).unwrap_or_default()
}

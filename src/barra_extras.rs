//! Lo demas de la barra: esconderse sola, los widgets propios (un texto o el resultado de una orden) y la
//! hora de otras ciudades.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{Horas, Propio};

// ------------------------------------------------------------------------------ esconderse sola

struct Escondida {
    /// 0 a la vista, 1 afuera.
    pos: f32,
    va: f32,
    visto: Instant,
    paso: Instant,
}

thread_local! {
    static BARRAS: RefCell<HashMap<isize, Escondida>> = RefCell::new(HashMap::new());
}

/// Monitores (izquierda, arriba) con una ventana maximizada delante.
static MAXIMIZADOS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

/// True si cambio.
pub fn poner_maximizados(v: Vec<(i32, i32)>) -> bool {
    let mut m = MAXIMIZADOS.lock().unwrap_or_else(|e| e.into_inner());
    let c = *m != v;
    *m = v;
    c
}

pub fn maximizada(m: &RECT) -> bool {
    MAXIMIZADOS.lock().unwrap_or_else(|e| e.into_inner()).contains(&(m.left, m.top))
}

/// Mira el mouse y decide si la barra entra o sale. `m`: su monitor; `ocupada`: tiene un panel o un aviso.
pub fn revisar(h: HWND, m: RECT, modo: &str, ocupada: bool) {
    let toca = match modo {
        "siempre" => true,
        "maximizada" => maximizada(&m),
        _ => false,
    };
    BARRAS.with(|b| {
        let mut b = b.borrow_mut();
        let clave = h.0 as isize;
        if !toca && !b.contains_key(&clave) {
            return;
        }
        let ahora = Instant::now();
        let e = b.entry(clave).or_insert(Escondida { pos: 0.0, va: 0.0, visto: ahora, paso: ahora });
        let (mut p, mut r) = (POINT::default(), RECT::default());
        unsafe {
            let _ = GetCursorPos(&mut p);
            let _ = GetWindowRect(h, &mut r);
        }
        let dentro = p.x >= m.left && p.x < m.right && p.y >= m.top && p.y < if e.va > 0.5 { m.top + 2 } else { m.top + (r.bottom - r.top) + 10 };
        if !toca || dentro || ocupada {
            e.visto = ahora;
            if e.va > 0.5 {
                e.paso = ahora;
            }
            e.va = 0.0;
        } else if e.visto.elapsed() > Duration::from_millis(700) && e.va < 0.5 {
            e.paso = ahora;
            e.va = 1.0;
        }
        // Algo la devolvio a su lugar (cambio la configuracion): vuelve a donde estaba.
        let y = m.top - (e.pos * (r.bottom - r.top) as f32).round() as i32;
        if r.top != y {
            mover(h, r.left, y);
        }
        if !toca && e.pos == 0.0 {
            b.remove(&clave);
        }
    });
}

fn mover(h: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// A la vista de inmediato: va a salir un panel o un aviso desde ella.
pub fn mostrar_ya(h: HWND, m: RECT) {
    BARRAS.with(|b| {
        if let Some(e) = b.borrow_mut().get_mut(&(h.0 as isize)) {
            (e.pos, e.va, e.visto) = (0.0, 0.0, Instant::now());
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(h, &mut r);
            }
            mover(h, r.left, m.top);
        }
    });
}

pub fn animando() -> bool {
    BARRAS.with(|b| b.borrow().values().any(|e| e.pos != e.va))
}

/// Un cuadro. True si movio algo.
pub fn cuadro() -> bool {
    BARRAS.with(|b| {
        let mut b = b.borrow_mut();
        let mut algo = false;
        b.retain(|h, _| unsafe { IsWindow(HWND(*h as *mut _)) }.as_bool());
        for (h, e) in b.iter_mut().filter(|x| x.1.pos != x.1.va) {
            let dt = e.paso.elapsed().as_secs_f32().min(0.05);
            e.paso = Instant::now();
            e.pos = if crate::accesible::sin_animacion() { e.va } else { avanzar(e.pos, e.va, dt) };
            let h = HWND(*h as *mut _);
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(h, &mut r);
            }
            let m = crate::monitor_de_barra(h).unwrap_or(r);
            mover(h, r.left, m.top - (e.pos * (r.bottom - r.top) as f32).round() as i32);
            algo = true;
        }
        algo
    })
}

fn avanzar(pos: f32, va: f32, dt: f32) -> f32 {
    let p = pos + (va - pos) * (1.0 - (-dt * 16.0).exp());
    if (va - p).abs() < 0.01 { va } else { p }
}

// ------------------------------------------------------------------------------- widgets propios

pub const PROPIOS: [&str; 3] = ["propio", "propio2", "propio3"];

struct Salida {
    orden: String,
    texto: String,
    cuando: Instant,
    corre: bool,
}
static SALIDAS: Mutex<Vec<(usize, Salida)>> = Mutex::new(Vec::new());

/// Lo que muestra el widget propio numero `i`.
pub fn propio(i: usize, p: &Propio) -> String {
    if !p.es_orden {
        return p.texto.clone();
    }
    if p.orden.trim().is_empty() {
        return String::new();
    }
    let mut v = SALIDAS.lock().unwrap_or_else(|e| e.into_inner());
    let lugar = v.iter().position(|x| x.0 == i);
    let toca = lugar.is_none_or(|k| {
        let s = &v[k].1;
        !s.corre && (s.orden != p.orden || s.cuando.elapsed() > Duration::from_secs(p.cada.max(2) as u64))
    });
    if toca {
        let k = lugar.unwrap_or_else(|| {
            v.push((i, Salida { orden: String::new(), texto: "…".into(), cuando: Instant::now(), corre: false }));
            v.len() - 1
        });
        let s = &mut v[k].1;
        if s.orden != p.orden {
            s.texto = "…".into();
        }
        (s.orden, s.corre, s.cuando) = (p.orden.clone(), true, Instant::now());
        let orden = p.orden.clone();
        std::thread::spawn(move || {
            let t = correr(&orden, Duration::from_secs(15)).unwrap_or_else(|| "—".into());
            let mut v = SALIDAS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(s) = v.iter_mut().find(|x| x.0 == i).map(|x| &mut x.1) {
                (s.texto, s.corre, s.cuando) = (t, false, Instant::now());
            }
        });
    }
    v.iter().find(|x| x.0 == i).map(|x| x.1.texto.clone()).unwrap_or_default()
}

/// Corre una orden sin ventana y devuelve la primera linea que escriba. Si se demora mas de `tope`, se corta.
fn correr(orden: &str, tope: Duration) -> Option<String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    let mut h = std::process::Command::new("cmd").raw_arg(format!("/D /S /C \"{orden}\"")).creation_flags(0x0800_0000).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut sal = h.stdout.take()?;
    let lee = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = sal.by_ref().take(64 << 10).read_to_end(&mut b);
        b
    });
    let ini = Instant::now();
    while h.try_wait().ok()?.is_none() {
        if ini.elapsed() > tope {
            // Con lo que haya abierto adentro.
            let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &h.id().to_string()]).creation_flags(0x0800_0000).output();
            let _ = h.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let b = lee.join().ok()?;
    let t = String::from_utf8(b).unwrap_or_else(|e| de_consola(e.as_bytes()));
    Some(t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect())
}

/// Las ordenes viejas escriben en el idioma de la consola, no en UTF-8.
fn de_consola(b: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut v = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut v));
        String::from_utf16_lossy(&v)
    }
}

// --------------------------------------------------------------------------- la hora en otra parte

/// Las zonas de Windows: (clave, nombre en el idioma del equipo), de oeste a este.
pub fn zonas() -> &'static [(String, String)] {
    static Z: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    Z.get_or_init(|| {
        use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
        let txt = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
        let mut v = Vec::new();
        for i in 0..400 {
            let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 {
                break;
            }
            let k = txt(&z.TimeZoneKeyName);
            let min = -z.Bias;
            let nombre = nombre_de_zona(&k).unwrap_or_else(|| txt(&z.StandardName));
            // «(UTC-04:00) Santiago» o, si no trae la hora, se le agrega.
            v.push((min, k, if nombre.starts_with('(') { nombre } else { format!("(UTC{}{:02}:{:02}) {nombre}", if min < 0 { '-' } else { '+' }, min.abs() / 60, min.abs() % 60) }));
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v.into_iter().map(|x| (x.1, x.2)).collect()
    })
}

fn nombre_de_zona(clave: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::System::Registry::*;
    let ruta = HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\{clave}"));
    unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &ruta, 0, KEY_READ, &mut k).ok().ok()?;
        let mut b = [0u16; 400];
        // Traducido al idioma de Windows.
        let r = RegLoadMUIStringW(k, windows::core::w!("MUI_Display"), PWSTR(b.as_mut_ptr()), 800, None, 0, PCWSTR::null());
        let _ = RegCloseKey(k);
        r.ok().ok()?;
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))
    }
}

/// (hora, minuto, dias de diferencia con aqui, minutos de diferencia con aqui)
pub fn hora_en(clave: &str) -> Option<(u32, u32, i32, i32)> {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    use windows::Win32::System::Time::{EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION};
    thread_local!(static INFO: RefCell<HashMap<String, Option<DYNAMIC_TIME_ZONE_INFORMATION>>> = RefCell::new(HashMap::new()));
    let z = INFO.with(|m| {
        *m.borrow_mut().entry(clave.to_string()).or_insert_with(|| {
            let k: Vec<u16> = clave.encode_utf16().collect();
            (0..400).map_while(|i| {
                let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
                (unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } == 0).then_some(z)
            }).find(|z| z.TimeZoneKeyName.starts_with(&k) && z.TimeZoneKeyName[k.len()] == 0)
        })
    })?;
    let (utc, aqui) = unsafe { (GetSystemTime(), GetLocalTime()) };
    let mut alla = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&z), &utc, &mut alla) }.ok()?;
    let m = |t: &SYSTEMTIME| crate::dias_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 1440 + t.wHour as i64 * 60 + t.wMinute as i64;
    let d = |t: &SYSTEMTIME| crate::dias_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64);
    Some((alla.wHour as u32, alla.wMinute as u32, (d(&alla) - d(&aqui)) as i32, (m(&alla) - m(&aqui)) as i32))
}

/// «14:05» o «2:05 p. m.», como se ve el reloj de la barra.
pub fn texto_hora(h: u32, m: u32, de_24: bool) -> String {
    if de_24 {
        return format!("{h:02}:{m:02}");
    }
    let x = if h % 12 == 0 { 12 } else { h % 12 };
    crate::i18n::hora_12(&format!("{x}:{m:02}"), h >= 12)
}

/// Lo que dice el widget en la barra: la primera ciudad.
pub fn horas(l: &[Horas], de_24: bool) -> String {
    l.first().and_then(|z| hora_en(&z.zona).map(|t| format!("{} {}", z.nombre, texto_hora(t.0, t.1, de_24)))).unwrap_or_else(|| "--:--".into())
}

/// «mañana, +16 h» o «−3 h 30 min».
pub fn diferencia(dias: i32, min: i32) -> String {
    let (h, r) = (min.abs() / 60, min.abs() % 60);
    let mut t = if min == 0 { crate::i18n::tr("misma hora").to_string() } else { format!("{}{h} h{}", if min < 0 { '−' } else { '+' }, if r > 0 { format!(" {r} min") } else { String::new() }) };
    if dias != 0 {
        t = format!("{} · {t}", if dias > 0 { crate::i18n::tr("mañana") } else { crate::i18n::tr("ayer") });
    }
    t
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn corre_una_orden() {
        assert_eq!(correr("echo.&echo hola mundo&echo otra", Duration::from_secs(10)).as_deref(), Some("hola mundo"));
        assert_eq!(correr("exit 1", Duration::from_secs(10)).as_deref(), Some(""));
        let t = Instant::now();
        assert_eq!(correr("ping -n 20 127.0.0.1 >nul", Duration::from_millis(400)), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(de_consola(b"abc"), "abc");
    }

    #[test]
    fn horas_de_otras_partes() {
        assert!(zonas().len() > 100 && zonas().iter().all(|z| z.1.starts_with('(')));
        let (t, u) = (hora_en("Tokyo Standard Time").unwrap(), hora_en("UTC").unwrap());
        // Japon no cambia la hora: siempre nueve mas.
        assert_eq!((t.3 - u.3).rem_euclid(1440), 540);
        assert_eq!(hora_en("No existe"), None);
        assert_eq!((texto_hora(4, 5, true), diferencia(0, -210), diferencia(1, 960)), ("04:05".into(), "−3 h 30 min".into(), format!("{} · +16 h", crate::i18n::tr("mañana"))));
    }

    #[test]
    fn llega_sin_pasarse() {
        let mut p = 0.0;
        for _ in 0..60 {
            let n = avanzar(p, 1.0, 0.016);
            assert!(n >= p && n <= 1.0);
            p = n;
        }
        assert_eq!(p, 1.0);
    }
}

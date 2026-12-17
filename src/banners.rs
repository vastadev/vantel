//! Que cada notificacion se vea una sola vez: mientras Vantel las muestra, Windows guarda las suyas
//! en el centro de notificaciones pero no saca su aviso en la esquina.
//!
//! Es el mismo interruptor «Mostrar banners de notificacion» que Windows tiene para cada app
//! (`ShowBanner` en `Notifications\Settings\<app>`), asi que no se pierde ninguna y Vantel las sigue
//! recibiendo. Lo que habia antes se anota y se devuelve al apagarlo, al salir o al desinstalar.

use std::sync::atomic::{AtomicU8, Ordering};

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;

const APPS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings";
/// Lo que tenia cada app antes: «banner|sonido», donde «-» es que no habia nada.
const ANTES: &str = "Software\\Vantel\\Avisos";

/// 0 = apagado, 1 = sin banner, 2 = sin banner ni sonido de Windows.
static MODO: AtomicU8 = AtomicU8::new(0);

/// Avisos con botones que solo Windows puede atender: llamadas del telefono, seguridad, permisos.
fn reservada(app: &str) -> bool {
    let a = app.to_lowercase();
    a.starts_with("windows.") || a.contains("yourphonecalling") || a.contains("immersivecontrolpanel")
}

fn abrir(sub: &str, permiso: REG_SAM_FLAGS) -> Option<HKEY> {
    let mut k = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), 0, permiso, &mut k) }.is_ok().then_some(k)
}

fn numero(sub: &str, n: &str) -> Option<u32> {
    let (mut v, mut t) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(sub), &HSTRING::from(n), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut t)) }.is_ok().then_some(v)
}

fn texto(sub: &str, n: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut t = std::mem::size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(sub), &HSTRING::from(n), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut t)) }.is_ok().then(|| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]))
}

fn poner(sub: &str, n: &str, tipo: REG_VALUE_TYPE, datos: &[u8]) -> bool {
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
            return false;
        }
        let ok = RegSetValueExW(k, &HSTRING::from(n), 0, tipo, Some(datos)).is_ok();
        let _ = RegCloseKey(k);
        ok
    }
}

fn poner_texto(sub: &str, n: &str, v: &str) -> bool {
    let b: Vec<u8> = v.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect();
    poner(sub, n, REG_SZ, &b)
}

fn quitar(sub: &str, n: &str) {
    if let Some(k) = abrir(sub, KEY_SET_VALUE) {
        unsafe {
            let _ = RegDeleteValueW(k, &HSTRING::from(n));
            let _ = RegCloseKey(k);
        }
    }
}

/// Subclaves (o valores) de una clave.
fn nombres(sub: &str, valores: bool) -> Vec<String> {
    let Some(k) = abrir(sub, KEY_READ) else { return Vec::new() };
    let mut v = Vec::new();
    unsafe {
        for i in 0.. {
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            let p = PWSTR(b.as_mut_ptr());
            let r = if valores { RegEnumValueW(k, i, p, &mut n, None, None, None, None) } else { RegEnumKeyExW(k, i, p, &mut n, None, PWSTR::null(), None, None) };
            if r != ERROR_SUCCESS {
                break;
            }
            v.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    v
}

/// Apps que alguna vez mandaron avisos. El identificador de los programas clasicos es una ruta, y
/// Windows la guarda como claves una dentro de otra.
fn conocidas() -> Vec<String> {
    let mut pila = nombres(APPS, false);
    let mut v = Vec::new();
    while let Some(a) = pila.pop() {
        let sub = format!("{APPS}\\{a}");
        if !nombres(&sub, true).is_empty() {
            v.push(a.clone());
        }
        pila.extend(nombres(&sub, false).into_iter().map(|h| format!("{a}\\{h}")));
    }
    v
}

fn callar(app: &str, sonido: bool) {
    let sub = format!("{APPS}\\{app}");
    let visto = texto(ANTES, app).is_some();
    // Si la persona ya lo tenia apagado, es decision suya: ni se toca ni se devuelve.
    if app.is_empty() || reservada(app) || (!visto && numero(&sub, "ShowBanner") == Some(0)) {
        return;
    }
    if !visto {
        let b = numero(&sub, "ShowBanner").map_or("-".to_string(), |n| n.to_string());
        let s = texto(&sub, "SoundFile").map_or("-".to_string(), |s| format!("={s}"));
        // Sin poder anotar lo anterior no se cambia nada.
        if !poner_texto(ANTES, app, &format!("{b}|{s}")) {
            return;
        }
    }
    if numero(&sub, "ShowBanner") != Some(0) {
        poner(&sub, "ShowBanner", REG_DWORD, &0u32.to_le_bytes());
    }
    if sonido && texto(&sub, "SoundFile").as_deref() != Some("") {
        poner_texto(&sub, "SoundFile", "");
    } else if !sonido {
        devolver_sonido(app, &sub);
    }
}

fn devolver_sonido(app: &str, sub: &str) {
    // Solo si sigue como lo dejo Vantel.
    if texto(sub, "SoundFile").as_deref() != Some("") {
        return;
    }
    match texto(ANTES, app).and_then(|a| a.split_once('|').map(|x| x.1.to_string())) {
        Some(s) if s.starts_with('=') => {
            poner_texto(sub, "SoundFile", &s[1..]);
        }
        Some(_) => quitar(sub, "SoundFile"),
        None => {}
    }
}

/// Windows vuelve a mostrar sus avisos como antes.
pub fn devolver() {
    MODO.store(0, Ordering::SeqCst);
    for app in nombres(ANTES, true) {
        let sub = format!("{APPS}\\{app}");
        if numero(&sub, "ShowBanner") == Some(0) {
            match texto(ANTES, &app).and_then(|a| a.split('|').next().and_then(|b| b.parse::<u32>().ok())) {
                Some(b) => {
                    poner(&sub, "ShowBanner", REG_DWORD, &b.to_le_bytes());
                }
                None => quitar(&sub, "ShowBanner"),
            }
        }
        devolver_sonido(&app, &sub);
        quitar(ANTES, &app);
    }
}

/// Segun la configuracion. Solo se calla a Windows si Vantel va a mostrar el aviso.
pub fn sincronizar(c: &crate::config::Config) {
    let n = &c.notificaciones;
    let muestra = n.capsula || (c.notch.activo && c.notch.avisos);
    let modo = if !(n.solo_vantel && muestra) || crate::notificaciones::sin_acceso() { 0 } else if n.sonido == "ninguno" { 1 } else { 2 };
    if MODO.swap(modo, Ordering::SeqCst) == modo && modo != 0 {
        return;
    }
    if modo == 0 {
        devolver();
    } else {
        std::thread::spawn(move || conocidas().iter().for_each(|a| callar(a, modo == 2)));
    }
}

/// Llego un aviso de esta app: si es nueva, el proximo ya no sale doble.
pub fn vista(app: &str) {
    let modo = MODO.load(Ordering::SeqCst);
    if modo != 0 {
        callar(app, modo == 2);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn calla_y_devuelve() {
        let app = format!("Vantel.Prueba.{}\\sub\\app.exe", std::process::id());
        let sub = format!("{APPS}\\{app}");
        // Sin nada antes: al devolver no queda rastro.
        callar(&app, true);
        assert_eq!(numero(&sub, "ShowBanner"), Some(0));
        assert_eq!(texto(&sub, "SoundFile").as_deref(), Some(""));
        assert!(conocidas().contains(&app));
        // Otra vez no pisa lo anotado.
        callar(&app, true);
        assert_eq!(texto(ANTES, &app).as_deref(), Some("-|-"));
        let d = |app: &str| {
            let sub = format!("{APPS}\\{app}");
            match texto(ANTES, app).unwrap().split('|').next().unwrap().parse::<u32>() {
                Ok(b) => drop(poner(&sub, "ShowBanner", REG_DWORD, &b.to_le_bytes())),
                Err(_) => quitar(&sub, "ShowBanner"),
            }
            devolver_sonido(app, &sub);
            quitar(ANTES, app);
        };
        d(&app);
        assert_eq!((numero(&sub, "ShowBanner"), texto(&sub, "SoundFile")), (None, None));
        // Con un sonido propio: vuelve el mismo.
        poner_texto(&sub, "SoundFile", "ms-winsoundevent:Notification.Mail");
        callar(&app, true);
        d(&app);
        assert_eq!(texto(&sub, "SoundFile").as_deref(), Some("ms-winsoundevent:Notification.Mail"));
        // La persona ya lo habia apagado: no se anota ni se toca.
        poner(&sub, "ShowBanner", REG_DWORD, &0u32.to_le_bytes());
        callar(&app, true);
        assert_eq!(texto(ANTES, &app), None);
        let raiz = format!("{APPS}\\Vantel.Prueba.{}", std::process::id());
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(raiz.as_str()));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(raiz.as_str()));
        }
    }

    #[test]
    fn lo_que_necesita_botones_queda_en_windows() {
        assert!(reservada("Windows.SystemToast.PinConsent"));
        assert!(reservada("Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneCalling"));
        assert!(!reservada("com.squirrel.Discord.Discord"));
    }
}

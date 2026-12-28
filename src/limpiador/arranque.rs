//! Programas que parten con Windows. Apagar uno no lo borra: queda anotado igual que en el
//! Administrador de tareas (`StartupApproved`), y se vuelve a encender desde cualquiera de los dos.

use std::path::{Path, PathBuf};

use windows::core::{HSTRING, PWSTR};
use windows::Win32::System::Registry::*;

use super::Nivel;

pub struct Lugar {
    /// Clave de donde sale (vacia si es una carpeta).
    clave: &'static str,
    /// Donde anota Windows si esta apagado.
    aprobado: &'static str,
    /// De todo el equipo: cambiarlo pide permiso.
    pub admin: bool,
}

pub const LUGARES: [Lugar; 5] = [
    Lugar { clave: "Software\\Microsoft\\Windows\\CurrentVersion\\Run", aprobado: "Run", admin: false },
    Lugar { clave: "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run", aprobado: "Run", admin: true },
    Lugar { clave: "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run", aprobado: "Run32", admin: true },
    Lugar { clave: "", aprobado: "StartupFolder", admin: false },
    Lugar { clave: "", aprobado: "StartupFolder", admin: true },
];
const APROBADOS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

#[derive(Clone, Debug)]
pub struct Programa {
    pub lugar: usize,
    /// Nombre del valor o del acceso directo.
    pub clave: String,
    pub nombre: String,
    pub exe: Option<PathBuf>,
    pub editor: String,
    pub activo: bool,
    pub nivel: Nivel,
    pub aviso: &'static str,
}

fn raiz(l: usize) -> HKEY {
    if LUGARES[l].admin { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }
}

fn aprobado(l: usize) -> HSTRING {
    HSTRING::from(format!("{APROBADOS}\\{}", LUGARES[l].aprobado))
}

fn carpeta(l: usize) -> Option<PathBuf> {
    let base = std::env::var_os(if LUGARES[l].admin { "ProgramData" } else { "APPDATA" })?;
    Some(Path::new(&base).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"))
}

/// El primer byte: par, encendido; impar, apagado. Sin anotacion, encendido.
fn activo(l: usize, nombre: &str) -> bool {
    let (mut b, mut t) = ([0u8; 32], 32u32);
    let r = unsafe { RegGetValueW(raiz(l), &aprobado(l), &HSTRING::from(nombre), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut t)) };
    r.is_err() || t == 0 || b[0] % 2 == 0
}

pub fn poner(l: usize, nombre: &str, activo: bool) -> bool {
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    let mut b = [0u8; 12];
    b[0] = if activo { 2 } else { 3 };
    if !activo {
        let f = unsafe { GetSystemTimeAsFileTime() };
        b[4..8].copy_from_slice(&f.dwLowDateTime.to_le_bytes());
        b[8..].copy_from_slice(&f.dwHighDateTime.to_le_bytes());
    }
    unsafe { RegSetKeyValueW(raiz(l), &aprobado(l), &HSTRING::from(nombre), REG_BINARY.0, Some(b.as_ptr() as *const _), 12) }.is_ok()
}

fn valores(l: usize) -> Vec<(String, String)> {
    let mut v = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(raiz(l), &HSTRING::from(LUGARES[l].clave), 0, KEY_READ | KEY_WOW64_64KEY, &mut k).is_err() {
            return v;
        }
        for i in 0.. {
            let (mut n, mut ln) = ([0u16; 512], 512u32);
            let (mut d, mut ld, mut tipo) = (vec![0u8; 8192], 8192u32, 0u32);
            if RegEnumValueW(k, i, PWSTR(n.as_mut_ptr()), &mut ln, None, Some(&mut tipo), Some(d.as_mut_ptr()), Some(&mut ld)).is_err() {
                break;
            }
            if tipo == REG_SZ.0 || tipo == REG_EXPAND_SZ.0 {
                let t: Vec<u16> = d[..ld as usize & !1].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
                v.push((String::from_utf16_lossy(&n[..ln as usize]), String::from_utf16_lossy(&t)));
            }
        }
        let _ = RegCloseKey(k);
    }
    v
}

/// Que tan sano es apagarlo. Lo de sonido, mouse, teclado, pantalla o seguridad mejor se queda.
pub fn juzgar(nombre: &str, editor: &str, exe: &str) -> (Nivel, &'static str) {
    let t = format!("{nombre} {editor} {exe}").to_lowercase();
    let hay = |l: &[&str]| l.iter().any(|x| t.contains(x));
    if hay(&["securityhealth", "defender", "antivirus", "kaspersky", "bitdefender", "avast", "avg ", "eset", "malwarebytes", "norton", "mcafee", "sophos"]) {
        return (Nivel::Rojo, "Protege tu equipo. Apagado, no revisa nada desde que prendes.");
    }
    if hay(&["realtek", "rtkaud", "rthdv", "audio", "synaptics", "touchpad", "elan", "nahimic", "igfx", "nvidia", "radeon", "wacom", "logi", "razer", "corsair", "steelseries", "hotkey", "fingerprint", "vpn", "tailscale"]) {
        return (Nivel::Rojo, "Maneja un dispositivo o una conexión. Apagado, puede fallar el sonido, el mouse, las teclas o la red.");
    }
    if hay(&["update", "updater", "launcher", "helper", "steam", "epic", "discord", "spotify", "skype", "teams", "opera", "chrome", "edge", "ccleaner", "adobe", "itunes", "java", "quicktime", "zoom", "slack", "battle.net", "ubisoft", "ea desktop", "gog", "cortana", "utorrent", "bittorrent"]) {
        return (Nivel::Verde, "");
    }
    (Nivel::Naranja, "No lo conocemos. Si es algo que usas todo el día, déjalo.")
}

pub fn listar() -> Vec<Programa> {
    let mut v = Vec::new();
    for (l, lugar) in LUGARES.iter().enumerate() {
        let entradas: Vec<(String, Option<PathBuf>)> = if lugar.clave.is_empty() {
            let d = carpeta(l).and_then(|d| std::fs::read_dir(d).ok());
            d.into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().to_string(), Some(e.path()))).filter(|x| !x.0.eq_ignore_ascii_case("desktop.ini")).collect()
        } else {
            valores(l).into_iter().map(|(n, orden)| {
                let exe = crate::desinstalador::partir(&crate::desinstalador::expandir(&orden)).0;
                (n, (!exe.is_empty()).then(|| PathBuf::from(exe)))
            }).collect()
        };
        for (clave, exe) in entradas {
            // Vantel se maneja en Ajustes, con su propio interruptor.
            if exe.as_ref().and_then(|e| e.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("vantel.exe")) {
                continue;
            }
            let (desc, editor) = exe.as_deref().map(|e| crate::tareas::info_version(&e.display().to_string())).map(|x| (x.0, x.1)).unwrap_or_default();
            let sin_ext = clave.trim_end_matches(".lnk").trim_end_matches(".url").to_string();
            let nombre = if desc.trim().is_empty() { sin_ext } else { desc };
            let (nivel, aviso) = juzgar(&format!("{clave} {nombre}"), &editor, &exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default());
            v.push(Programa { lugar: l, activo: activo(l, &clave), clave, nombre, exe, editor, nivel, aviso });
        }
    }
    v.sort_by_key(|p| p.nombre.to_lowercase());
    v
}

/// Enciende o apaga uno. Los del equipo piden permiso.
pub fn cambiar(p: &Programa, activo: bool) -> super::admin::Fin {
    use super::admin::{pedir, Fin};
    if !LUGARES[p.lugar].admin {
        return if poner(p.lugar, &p.clave, activo) { Fin::Bien(0) } else { Fin::Fallo };
    }
    if p.clave.contains('"') {
        return Fin::Fallo;
    }
    pedir(&format!("arranque {} {} \"{}\"", p.lugar, activo as u8, p.clave))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn que_conviene_apagar() {
        assert_eq!(juzgar("Discord", "Discord Inc.", "Update.exe").0, Nivel::Verde);
        assert_eq!(juzgar("SecurityHealth", "Microsoft", "SecurityHealthSystray.exe").0, Nivel::Rojo);
        assert_eq!(juzgar("RtkAudUService", "Realtek", "").0, Nivel::Rojo);
        let (n, a) = juzgar("CosaRara", "", "");
        assert!(n == Nivel::Naranja && !a.is_empty());
    }

    #[test]
    fn lista_de_verdad() {
        for p in listar() {
            assert!(!p.nombre.is_empty() && p.lugar < LUGARES.len());
            assert!(p.nivel == Nivel::Verde || !p.aviso.is_empty());
        }
    }
}

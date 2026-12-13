//! Menu Inicio de Vantel: carpetas y apps propias, herramientas del sistema y energia.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::Shell::*;

/// Convierte "{Escritorio}", "{Descargas}"... y variables como %USERPROFILE% en rutas reales.
pub fn resolver(ruta: &str) -> String {
    let carpetas = [
        ("{Personal}", FOLDERID_Profile),
        ("{Escritorio}", FOLDERID_Desktop),
        ("{Descargas}", FOLDERID_Downloads),
        ("{Documentos}", FOLDERID_Documents),
        ("{Imagenes}", FOLDERID_Pictures),
        ("{Musica}", FOLDERID_Music),
        ("{Videos}", FOLDERID_Videos),
    ];
    let mut r = ruta.to_string();
    for (token, id) in carpetas {
        if r.contains(token) {
            let real = unsafe { SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|p| p.to_string().ok()) }.unwrap_or_default();
            r = r.replace(token, &real);
        }
    }
    // Variables de entorno: %VARIABLE%
    let mut salida = String::new();
    let mut resto = r.as_str();
    while let Some(i) = resto.find('%') {
        salida.push_str(&resto[..i]);
        let tras = &resto[i + 1..];
        match tras.find('%') {
            Some(j) => {
                let var = &tras[..j];
                salida.push_str(&std::env::var(var).unwrap_or_else(|_| format!("%{var}%")));
                resto = &tras[j + 1..];
            }
            None => {
                salida.push('%');
                resto = tras;
            }
        }
    }
    salida.push_str(resto);
    salida
}

fn leer_clave(raiz: HKEY, clave: &str) -> Option<String> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut tam = (buf.len() * 2) as u32;
        let r = RegGetValueW(raiz, &HSTRING::from(clave), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut tam));
        if r.is_err() {
            return None;
        }
        let fin = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..fin]))
    }
}

/// Comando del explorador de archivos predeterminado, o None si es el de Windows.
fn explorador_predeterminado() -> Option<String> {
    for (raiz, base) in [(HKEY_CURRENT_USER, "Software\\Classes\\Directory\\shell"), (HKEY_CLASSES_ROOT, "Directory\\shell")] {
        let verbo = leer_clave(raiz, base).filter(|v| !v.is_empty()).unwrap_or_else(|| "open".into());
        if let Some(cmd) = leer_clave(raiz, &format!("{base}\\{verbo}\\command")) {
            if !cmd.to_lowercase().contains("explorer.exe") && !cmd.is_empty() {
                return Some(cmd);
            }
        }
    }
    None
}

fn ejecutar(cmd: &str) {
    let mut c = std::process::Command::new("cmd.exe");
    c.arg("/c");
    #[cfg(windows)]
    {
        // raw_arg: cmd.exe recibe el comando tal cual, con sus comillas.
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
        c.raw_arg(cmd);
    }
    #[cfg(not(windows))]
    c.arg(cmd);
    let _ = c.spawn();
}

fn shell(archivo: &str, args: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(archivo), &HSTRING::from(args), None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

/// Abre una carpeta con el explorador que el usuario tenga como predeterminado (o el elegido),
/// y cualquier otra cosa (programa, archivo, enlace) con su programa asociado.
pub fn abrir(ruta: &str, explorador: &str) {
    // El Administrador de tareas de la busqueda abre el de Vantel.
    if ruta.eq_ignore_ascii_case("taskmgr") || ruta.eq_ignore_ascii_case("taskmgr.exe") {
        crate::abrir_tareas();
        return;
    }
    let r = resolver(ruta);
    if std::path::Path::new(&r).is_dir() {
        // Explorador de Vantel como predeterminado (solo Windows 11).
        // Desde Vantel las carpetas se abren en el Explorador de Vantel, salvo que el usuario
        // haya elegido otro programa en «Abrir carpetas con».
        let propio = explorador.trim().is_empty() || explorador == "vantel" || crate::con_app(|a| a.cfg.explorador.predeterminado).unwrap_or(false);
        if propio && crate::explorador::disponible() {
            if std::env::current_exe().is_ok() {
                let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&r).spawn();
                return;
            }
        }
        let cmd = if explorador.trim().is_empty() { explorador_predeterminado() } else { Some(explorador.to_string()) };
        if let Some(cmd) = cmd {
            let entre = format!("\"{r}\"");
            let final_ = if cmd.contains("{ruta}") {
                cmd.replace("\"{ruta}\"", &entre).replace("{ruta}", &entre)
            } else if ["%1", "%V", "%L", "%v", "%l"].iter().any(|t| cmd.contains(t)) {
                let mut c = cmd.clone();
                for t in ["\"%1\"", "\"%V\"", "\"%L\"", "\"%v\"", "\"%l\"", "%1", "%V", "%L", "%v", "%l"] {
                    c = c.replace(t, &entre);
                }
                c
            } else {
                format!("{cmd} {entre}")
            };
            ejecutar(&format!("start \"\" {final_}"));
            return;
        }
    }
    shell(&r, "");
}

pub enum Energia {
    Bloquear,
    Suspender,
    Reiniciar,
    Apagar,
    CerrarSesion,
}

pub fn energia(e: Energia) {
    match e {
        Energia::Bloquear => unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        },
        Energia::Suspender => unsafe {
            let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
        },
        Energia::Reiniciar => ejecutar("shutdown /r /t 0"),
        Energia::Apagar => ejecutar("shutdown /s /t 0"),
        Energia::CerrarSesion => ejecutar("shutdown /l"),
    }
}

/// Programa el apagado en `minutos` (lo cancela un nuevo llamado a `cancelar_apagado`).
pub fn apagar_en(minutos: u32) {
    // En un solo comando: si fueran dos procesos, el /a podria cancelar el /s recien programado.
    ejecutar(&format!("shutdown /a & shutdown /s /t {}", minutos as u64 * 60));
}

pub fn cancelar_apagado() {
    ejecutar("shutdown /a");
}

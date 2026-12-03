//! Codigo de soporte por instalacion (VNT-XXXX-XXXX), sin cuenta.
//!
//! Soporte pide un diagnostico desde /mod para ese codigo; la app lo ve en la revision de
//! version (cada 4 horas) y envia un reporte tecnico. El reporte nunca incluye notas, tareas,
//! portapapeles, calendario ni archivos; el servidor lo borra solo a las 24 horas y la app
//! avisa con una notificacion cuando lo envia. Hecho por Instinct (02/12/2026).

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS, SM_CXSCREEN, SM_CYSCREEN};

fn ruta_codigo() -> std::path::PathBuf {
    crate::config::carpeta().join("soporte.txt")
}

/// Codigo propio de esta instalacion; se crea la primera vez y no cambia.
pub fn codigo() -> String {
    if let Ok(t) = std::fs::read_to_string(ruta_codigo()) {
        let t = t.trim().to_string();
        if t.starts_with("VNT-") {
            return t;
        }
    }
    // Letras y numeros sin caracteres confundibles (sin 0/O ni 1/I).
    const ABC: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let semilla = {
        use std::time::{SystemTime, UNIX_EPOCH};
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() ^ ((d.subsec_nanos() as u64) << 32)).unwrap_or(0);
        let host = std::env::var("COMPUTERNAME").unwrap_or_default();
        ns ^ host.bytes().fold(0x9E3779B97F4A7C15u64, |a, b| a.wrapping_mul(1099511628211) ^ b as u64) ^ ((std::process::id() as u64) << 20)
    };
    let mut x = semilla.max(1);
    let mut s = String::from("VNT-");
    for i in 0..8 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.push(ABC[(x % 32) as usize] as char);
        if i == 3 {
            s.push('-');
        }
    }
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    let _ = std::fs::write(ruta_codigo(), &s);
    s
}

/// Lo llama la revision de version (cada 4 horas): si el servidor pide un reporte para este
/// codigo, se arma y se envia en segundo plano. El servidor marca el pedido como respondido
/// al recibirlo, asi que no se repite.
pub fn revisar(v: &serde_json::Value) {
    let pedido = v.get("support_requested").and_then(|x| x.as_bool()).unwrap_or(false);
    if !pedido {
        return;
    }
    static ENVIANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ENVIANDO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        enviar();
        ENVIANDO.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

fn enviar() {
    let cuerpo = reporte();
    let url = format!("{}/v1/soporte/reporte", crate::datos::BASE);
    let r = ureq::post(&url)
        .set("User-Agent", "Vantel")
        .timeout(std::time::Duration::from_secs(30))
        .send_json(ureq::json!({ "codigo": codigo(), "reporte": cuerpo }));
    match r {
        Ok(_) => {
            crate::config::log("Soporte: reporte enviado.");
            crate::notificaciones::notificar_propio(
                "Reporte enviado a soporte",
                "Vantel envio el diagnostico que soporte pidio para tu instalacion. Se borra solo en 24 horas y no incluye tus notas, tu portapapeles ni tus archivos.",
            );
        }
        Err(ureq::Error::Status(403, _)) => {
            // Instalacion sancionada: el servidor rechaza el reporte; queda en el log (02/12/2026).
            crate::config::log("Soporte: reporte no enviado (instalacion sancionada).");
        }
        Err(e) => crate::config::log(&format!("Soporte: no se pudo enviar el reporte ({e}).")),
    }
}

// ---------------------------------------------------------------------------------------------
// Datos del reporte (solo tecnicos, nada personal)
// ---------------------------------------------------------------------------------------------

fn leer_sz(clave: &str, valor: &str) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let mut tam = (buf.len() * 2) as u32;
        let r = RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(clave), &HSTRING::from(valor), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut tam));
        if r.is_err() {
            return String::new();
        }
        let fin = buf.iter().position(|&c| c == 0).unwrap_or(0);
        String::from_utf16_lossy(&buf[..fin])
    }
}

fn leer_dword(clave: &str, valor: &str) -> u32 {
    unsafe {
        let mut dato = 0u32;
        let mut tam = 4u32;
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(clave), &HSTRING::from(valor), RRF_RT_REG_DWORD, None, Some(&mut dato as *mut u32 as *mut _), Some(&mut tam));
        dato
    }
}

fn cpu_porciento() -> Option<f32> {
    unsafe {
        let (mut i1, mut k1, mut u1) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetSystemTimes(Some(&mut i1), Some(&mut k1), Some(&mut u1)).ok()?;
        std::thread::sleep(std::time::Duration::from_millis(200));
        let (mut i2, mut k2, mut u2) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetSystemTimes(Some(&mut i2), Some(&mut k2), Some(&mut u2)).ok()?;
        let v = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        let idle = v(&i2) - v(&i1);
        let total = (v(&k2) - v(&k1)) + (v(&u2) - v(&u1));
        if total == 0 {
            return None;
        }
        Some((1.0 - idle as f32 / total as f32) * 100.0)
    }
}

fn procesos_vantel() -> usize {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return 0 };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut n = 0;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let largo = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..largo]).eq_ignore_ascii_case("vantel.exe") {
                n += 1;
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
        n
    }
}

fn idioma() -> String {
    let l = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match l & 0x3FF {
        0x0A => format!("es (0x{l:04X})"),
        0x09 => format!("en (0x{l:04X})"),
        _ => format!("0x{l:04X}"),
    }
}

fn duracion(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}d {}h {}m", s / 86400, (s % 86400) / 3600, (s % 3600) / 60)
}

fn cola_registro(max: usize) -> String {
    let Ok(t) = std::fs::read_to_string(crate::config::carpeta().join("vantel.log")) else {
        return "(sin registro)".into();
    };
    let lineas: Vec<&str> = t.lines().collect();
    let desde = lineas.len().saturating_sub(60);
    let mut s = lineas[desde..].join("\n");
    if s.len() > max {
        // Revision 02/12/2026: cortar por bytes podia caer en medio de una letra con
        // tilde y cerrar Vantel (panic con panic = "abort"); ahora se corta en un limite de letra.
        let mut corte = s.len() - max;
        while !s.is_char_boundary(corte) {
            corte += 1;
        }
        s = s[corte..].to_string();
    }
    s
}

fn reporte() -> String {
    let mut r = String::with_capacity(4096);
    let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    r.push_str(&format!("Reporte de soporte Vantel (epoch {epoch})\n"));
    r.push_str(&format!("Codigo de instalacion: {}\n\n", codigo()));

    r.push_str("[App]\n");
    r.push_str(&format!("version: {}\n", env!("CARGO_PKG_VERSION")));
    r.push_str(&format!("procesos vantel.exe: {} (guardian + barra)\n\n", procesos_vantel()));

    r.push_str("[Windows]\n");
    let prod = leer_sz("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName");
    let disp = leer_sz("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "DisplayVersion");
    let build = leer_sz("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuild");
    let ubr = leer_dword("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "UBR");
    r.push_str(&format!("edicion: {} {} (compilacion {}.{})\n", prod, disp, build, ubr));
    r.push_str(&format!("idioma: {}\n", idioma()));
    unsafe {
        r.push_str(&format!(
            "pantalla: {}x{} · {} monitor(es) · {}% escala\n",
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
            GetSystemMetrics(SM_CMONITORS),
            GetDpiForSystem() * 100 / 96
        ));
    }
    r.push_str(&format!("encendido hace: {}\n", duracion(unsafe { GetTickCount64() })));
    let cpu = leer_sz("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString");
    r.push_str(&format!("procesador: {}\n\n", cpu.trim()));

    r.push_str("[Recursos]\n");
    unsafe {
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut m).is_ok() {
            r.push_str(&format!(
                "RAM: {:.1} de {:.1} GB en uso ({}%)\n",
                (m.ullTotalPhys - m.ullAvailPhys) as f64 / 1e9,
                m.ullTotalPhys as f64 / 1e9,
                m.dwMemoryLoad
            ));
        }
    }
    match cpu_porciento() {
        Some(c) => r.push_str(&format!("CPU: {:.0}%\n\n", c)),
        None => r.push_str("CPU: sin medicion\n\n"),
    }


    r.push_str("[Configuracion]\n");
    let cfg = crate::config::cargar();
    let activos: Vec<String> = cfg.widgets.iter().filter(|w| w.activo).map(|w| format!("{}({})", w.id, w.zona)).collect();
    r.push_str(&format!("widgets activos: {}\n", activos.join(", ")));
    r.push_str(&format!(
        "barra: reservar_espacio={} todos_los_monitores={} · barra_tareas: activa={} ocultar_windows={} posicion={}\n",
        cfg.barra.reservar_espacio, cfg.barra.todos_los_monitores, cfg.barra_tareas.activa, cfg.barra_tareas.ocultar_windows, cfg.barra_tareas.posicion
    ));
    r.push_str(&format!("notificaciones: capsula={} no_molestar={} · portapapeles: guardar={} max={}\n\n", cfg.notificaciones.capsula, cfg.notificaciones.no_molestar, cfg.portapapeles.guardar, cfg.portapapeles.max_entradas));

    r.push_str("[Red y sincronizacion]\n");
    r.push_str("servidor de Vantel: alcanzable (esta revision llego por red)
");

    r.push_str("[Registro reciente] (ultimas 60 lineas)\n");
    r.push_str(&cola_registro(8000));
    r.push('\n');
    r
}

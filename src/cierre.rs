//! Cerrar programas con las funciones de Windows, sin pasar por PowerShell ni `taskkill`.
//!
//! Lo usan el desinstalador de programas (antes de quitar uno, cierra lo que corra desde su carpeta)
//! y el de Vantel, que primero le pide a cada ventana que se cierre sola.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Ruta completa del programa de un proceso (None si es de otro usuario o del sistema).
fn programa(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = vec![0u16; 2048];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&b[..n as usize])))
    }
}

/// Procesos cuyo programa cumple `cual`, sin contar este.
fn procesos(cual: impl Fn(&Path) -> bool) -> Vec<u32> {
    let mut v = Vec::new();
    unsafe {
        let Ok(foto) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut hay = Process32FirstW(foto, &mut e).is_ok();
        while hay {
            let pid = e.th32ProcessID;
            if pid != 0 && pid != std::process::id() && programa(pid).is_some_and(|p| cual(&p)) {
                v.push(pid);
            }
            hay = Process32NextW(foto, &mut e).is_ok();
        }
        let _ = CloseHandle(foto);
    }
    v
}

fn terminar(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = WaitForSingleObject(h, 3000);
            let _ = CloseHandle(h);
        }
    }
}

/// ¿`p` esta dentro de `dir`? Sin importar mayusculas, como Windows.
fn dentro(p: &Path, dir: &str) -> bool {
    let dir = dir.trim_end_matches('\\').to_lowercase();
    // «C:» no: cerraria todo el equipo.
    dir.len() > 3 && p.to_string_lossy().to_lowercase().starts_with(&format!("{dir}\\"))
}

/// Cierra todo lo que corre desde esas carpetas.
pub fn cerrar_en(dirs: &[String]) {
    for pid in procesos(|p| dirs.iter().any(|d| dentro(p, d))) {
        terminar(pid);
    }
}

/// Las ventanas de las apps se cierran una a una; el dock, el notch y demas se van con la barra.
fn es_app(clase: &str) -> bool {
    !clase.starts_with("Vantel_") || matches!(clase, "Vantel_Notas" | "Vantel_PDF" | "Vantel_Video" | "Vantel_Explorador")
}

/// Cierra Vantel entero (la barra, su guardian y todas sus apps). Primero por las buenas, para que
/// cada una guarde lo suyo y la barra devuelva la de Windows.
pub fn cerrar_vantel() {
    let Some(carpeta) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return };
    // Solo los programas de Vantel: en esa carpeta tambien vive el desinstalador que nos llamo.
    let nuestros = || procesos(|p| p.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(carpeta.as_os_str())) && p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("vantel")));
    let pids = nuestros();
    if pids.is_empty() {
        return;
    }
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        let pids = &*(lp.0 as *const Vec<u32>);
        let mut pid = 0;
        let hilo = GetWindowThreadProcessId(h, Some(&mut pid));
        if pids.contains(&pid) {
            let mut c = [0u16; 64];
            let n = GetClassNameW(h, &mut c).max(0) as usize;
            let clase = String::from_utf16_lossy(&c[..n]);
            if clase == "Vantel_Barra" {
                // El guardian no la vuelve a abrir.
                crate::guardian::marcar_salida();
                // Termina el ciclo de la barra, igual que «Salir» en su menu.
                let _ = PostThreadMessageW(hilo, WM_QUIT, WPARAM(0), LPARAM(0));
            } else if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).unwrap_or_default().is_invalid() && es_app(&clase) {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&pids as *const _ as isize));
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) && !nuestros().is_empty() {
        std::thread::sleep(Duration::from_millis(150));
    }
    nuestros().into_iter().for_each(terminar);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_lo_de_adentro() {
        let p = Path::new("C:\\Apps\\Uno\\uno.exe");
        assert!(dentro(p, "c:\\apps\\uno") && dentro(p, "C:\\Apps\\Uno\\"));
        assert!(!dentro(p, "C:\\Apps\\Un") && !dentro(p, "C:\\") && !dentro(p, "C:") && !dentro(p, ""));
    }

    #[test]
    fn las_apps_se_cierran_por_las_buenas() {
        assert!(["Vantel_Notas", "Vantel_PDF", "Vantel_Video", "Vantel_Explorador", "Window Class"].into_iter().all(es_app));
        assert!(!["Vantel_Dock", "Vantel_Notch", "Vantel_FondoVivo"].into_iter().any(es_app));
    }

    #[test]
    fn cierra_lo_que_corre_en_la_carpeta() {
        let d = std::env::temp_dir().join(format!("vantel-cierre-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("espera.exe");
        std::fs::copy("C:\\Windows\\System32\\PING.EXE", &exe).unwrap();
        let mut h = std::process::Command::new(&exe).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(h.try_wait().unwrap().is_none());
        cerrar_en(&[d.to_string_lossy().to_string()]);
        assert!(h.try_wait().unwrap().is_some());
        let _ = std::fs::remove_dir_all(&d);
    }
}

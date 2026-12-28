//! Guardian: un proceso liviano, sin ventanas, que vigila la barra y la vuelve a abrir si se cae.
//!
//! Al iniciar Vantel normalmente, este proceso lanza una copia de si mismo con `--hijo` (la barra
//! de verdad) y espera a que termine. Si termino bien (Salir), el guardian tambien se va. Si termino
//! con error, espera un momento y la vuelve a abrir. Si se cae muchas veces seguidas se rinde, para no
//! quedar en un ciclo de reinicios, y lo deja anotado en el registro.

use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, ResetEvent, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE};

/// La barra avisa al guardian que se cierra porque el usuario eligio Salir (no reabrir).
pub fn marcar_salida() {
    unsafe {
        if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\Vantel_salir")) {
            let _ = SetEvent(e);
            let _ = windows::Win32::Foundation::CloseHandle(e);
        }
    }
}
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

/// Caidas permitidas dentro de la ventana de tiempo antes de rendirse.
const MAX_CAIDAS: usize = 4;
const VENTANA: Duration = Duration::from_secs(90);

/// True si este proceso debe hacer de guardian (y por lo tanto no abrir la barra).
pub fn corresponde() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Los procesos de ventanas sueltas (explorador, editores, dialogos, tareas) no son la barra.
    const PROPIOS: &[&str] = &["--hijo", "--configurar", "--explorador", "--pdf", "--notas", "--sin-guardian", "--propiedades", "--comprimir", "--tareas", "--cleaner", "--cleaner-admin", "--desinstalador", "--actualizador", "--espacio", "--descargas", "--video", "--imagenes", "--musica", "--mail", "--mail-fondo", "--convertir", "--extraer", "--recorrido", "--asistente"];
    if crate::asociaciones::modo_por_nombre().is_some() {
        return false;
    }
    !args.iter().any(|a| PROPIOS.contains(&a.as_str()))
}

/// Vigila la barra hasta que se cierre bien. Devuelve cuando el guardian ya no tiene nada que hacer.
pub fn ejecutar() {
    unsafe {
        // Un solo guardian a la vez; si ya hay uno, este no hace nada.
        let Ok(_m) = CreateMutexW(None, true, w!("Local\\Vantel_guardian")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        args.push("--hijo".into());
        // Senal "sali a proposito": la barra la marca al elegir Salir. No se confia solo en el codigo
        // de salida, porque un error al limpiar despues de Salir lo cambiaria y se volveria a abrir.
        let salida = CreateEventW(None, true, false, w!("Local\\Vantel_salir")).ok();
        let mut caidas: Vec<Instant> = Vec::new();
        loop {
            if let Some(e) = salida {
                let _ = ResetEvent(e);
            }
            let estado = match std::process::Command::new(&exe).args(&args).spawn() {
                Ok(mut hijo) => hijo.wait().ok(),
                Err(e) => {
                    crate::config::log(&format!("Guardian: no se pudo abrir la barra ({e})."));
                    return;
                }
            };
            let pidio_salir = salida.map(|e| WaitForSingleObject(e, 0) == WAIT_OBJECT_0).unwrap_or(false);
            let bien = estado.map(|s| s.success()).unwrap_or(false);
            // Se cerro a proposito, o Windows se esta apagando: no hay que volver a abrir nada.
            if pidio_salir || bien || GetSystemMetrics(SM_SHUTTINGDOWN) != 0 {
                return;
            }
            crate::explorador_windows::mostrar_todas();
            let ahora = Instant::now();
            caidas.retain(|t| ahora.duration_since(*t) < VENTANA);
            caidas.push(ahora);
            let codigo = estado.and_then(|s| s.code()).map(|c| format!("{:#X}", c as u32)).unwrap_or_else(|| "?".into());
            crate::config::log(&format!("Guardian: la barra se cerró con error ({codigo}). Caídas recientes: {}.", caidas.len()));
            if caidas.len() >= MAX_CAIDAS {
                crate::config::log("Guardian: demasiadas caídas seguidas, no se vuelve a abrir.");
                // Si la barra no logra quedar estable, el escritorio no puede quedar sin la
                // barra de tareas de Windows: se devuelve como estaba.
                crate::dock::restaurar_barra_windows();
                crate::banners::devolver();
                return;
            }
            // Cada caida espera un poco mas, por si el problema es pasajero (por ejemplo, el driver de video).
            std::thread::sleep(Duration::from_millis(800 * caidas.len() as u64));
        }
    }
}

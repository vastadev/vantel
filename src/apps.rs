//! Apps abiertas: un icono por programa (sin duplicados) y miniaturas en vivo de sus ventanas (DWM).

use std::time::{Duration, Instant};

use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Grupo {
    /// Ruta del ejecutable (clave para agrupar).
    pub exe: String,
    pub nombre: String,
    pub ventanas: Vec<isize>,
}

#[derive(Default)]
pub struct Apps {
    pub grupos: Vec<Grupo>,
    revisado: Option<Instant>,
    /// Miniaturas registradas: (ventana de origen, miniatura DWM).
    miniaturas: Vec<(isize, isize)>,
}

impl Apps {
    /// Vuelve a listar las ventanas (como mucho cada 700 ms). Devuelve true si cambio algo.
    pub fn actualizar(&mut self) -> bool {
        if self.revisado.map(|t| t.elapsed() < Duration::from_millis(700)).unwrap_or(false) {
            return false;
        }
        self.revisado = Some(Instant::now());
        let lista = ventanas();
        let mut nuevos: Vec<Grupo> = Vec::new();
        // Conserva el orden en que aparecieron las apps; las nuevas van al final.
        for g in &self.grupos {
            let v: Vec<isize> = lista.iter().filter(|(_, e, _)| *e == g.exe).map(|(h, _, _)| *h).collect();
            if !v.is_empty() {
                nuevos.push(Grupo { exe: g.exe.clone(), nombre: g.nombre.clone(), ventanas: v });
            }
        }
        for (h, e, n) in &lista {
            if !nuevos.iter().any(|g| g.exe == *e) {
                // Apps empaquetadas (WhatsApp, Spotify de la Store...): su nombre de verdad.
                let nombre = n.clone().or_else(|| aumid(pid_ventana(*h)).and_then(|id| crate::indice::nombre_de(&format!("shell:AppsFolder\\{id}")))).unwrap_or_else(|| nombre_app(e));
                nuevos.push(Grupo { exe: e.clone(), nombre, ventanas: vec![*h] });
            } else if let Some(g) = nuevos.iter_mut().find(|g| g.exe == *e) {
                if !g.ventanas.contains(h) {
                    g.ventanas.push(*h);
                }
            }
        }
        let igual = nuevos.len() == self.grupos.len() && nuevos.iter().zip(&self.grupos).all(|(a, b)| a.exe == b.exe && a.ventanas == b.ventanas);
        self.grupos = nuevos;
        !igual
    }

    pub fn forzar(&mut self) {
        self.revisado = None;
        self.actualizar();
    }

    /// Ubica las miniaturas en vivo sobre las zonas "mini:<ventana>" del desplegable.
    pub fn miniaturas(&mut self, destino: HWND, zonas: &[(String, D2D_RECT_F)]) {
        let pedidas: Vec<(isize, D2D_RECT_F)> = zonas.iter().filter_map(|(k, r)| k.strip_prefix("mini:").and_then(|h| h.parse::<isize>().ok()).map(|h| (h, *r))).collect();
        // Suelta las que ya no se muestran.
        self.miniaturas.retain(|(src, th)| {
            let sigue = pedidas.iter().any(|(h, _)| h == src);
            if !sigue {
                unsafe {
                    let _ = DwmUnregisterThumbnail(*th);
                }
            }
            sigue
        });
        for (src, r) in pedidas {
            let th = match self.miniaturas.iter().find(|(s, _)| *s == src) {
                Some((_, t)) => *t,
                None => match unsafe { DwmRegisterThumbnail(destino, HWND(src as *mut _)) } {
                    Ok(t) => {
                        self.miniaturas.push((src, t));
                        t
                    }
                    Err(_) => continue,
                },
            };
            let Ok(tam) = (unsafe { DwmQueryThumbnailSourceSize(th) }) else { continue };
            let (aw, ah) = (r.right - r.left, r.bottom - r.top);
            if tam.cx <= 0 || tam.cy <= 0 || aw <= 0.0 || ah <= 0.0 {
                continue;
            }
            // Encaja la ventana en el recuadro sin deformarla.
            let esc = (aw / tam.cx as f32).min(ah / tam.cy as f32).min(1.0);
            let (w, h) = (tam.cx as f32 * esc, tam.cy as f32 * esc);
            let (x, y) = (r.left + (aw - w) / 2.0, r.top + (ah - h) / 2.0);
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 },
                opacity: 255,
                fVisible: TRUE,
                fSourceClientAreaOnly: FALSE,
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(th, &props);
            }
        }
    }

    /// Quita todas las miniaturas (al cerrar el desplegable).
    pub fn soltar(&mut self) {
        for (_, th) in self.miniaturas.drain(..) {
            unsafe {
                let _ = DwmUnregisterThumbnail(th);
            }
        }
    }
}

/// Trae la ventana al frente; si ya estaba al frente, la minimiza (como la barra de tareas).
pub fn alternar(h: isize) {
    let h = HWND(h as *mut _);
    unsafe {
        if GetForegroundWindow() == h && !IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_MINIMIZE);
        } else {
            activar_hwnd(h);
        }
    }
}

pub fn activar(h: isize) {
    activar_hwnd(HWND(h as *mut _));
}

fn activar_hwnd(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
    }
    al_frente(h);
}

/// Pone una ventana delante de todas y con el teclado, aunque la haya abierto algo que no estaba al frente
/// (el dock, el notch, un aviso, otra app). Windows no lo permite a quien no recibio la ultima entrada de la
/// persona, y cualquier programa puede dejar ese bloqueo puesto para siempre: la app se abria atras.
pub fn al_frente(h: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        let esta = || GetForegroundWindow() == h;
        if esta() || !IsWindow(h).as_bool() {
            return;
        }
        // Una tecla sin uso cuenta como entrada propia y alcanza casi siempre.
        let t = |f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: f, ..Default::default() } } };
        SendInput(&[t(Default::default()), t(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
        if SetForegroundWindow(h).as_bool() && esta() {
            return;
        }
        // Si no, se pide desde la entrada del programa que esta al frente.
        let yo = GetCurrentThreadId();
        let otro = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let unido = otro != 0 && otro != yo && AttachThreadInput(yo, otro, true).as_bool();
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
        if unido {
            let _ = AttachThreadInput(yo, otro, false);
        }
        // Lo ultimo que queda: que al menos se vea encima, sin dejarla fija ahi.
        if !esta() && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
            for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
                let _ = SetWindowPos(h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

/// Por donde se llega al programa que mando un aviso.
#[derive(Debug, PartialEq)]
enum Origen {
    /// Una app de Vantel, por su bandera.
    Suite(&'static str),
    /// Ya tiene una ventana abierta.
    Ventana(isize),
    /// Se abre como desde el menu Inicio (las que estan en la bandeja se muestran solas).
    Inicio(String),
}

/// `abiertas`: (ventana, id de app, nombre), de la que esta mas adelante hacia atras.
fn origen(id: &str, app: &str, abiertas: &[(isize, Option<String>, String)], en_inicio: impl Fn(&str) -> bool) -> Option<Origen> {
    if !id.is_empty() {
        if let Some(x) = crate::asociaciones::APPS.iter().find(|x| x.3.eq_ignore_ascii_case(id)) {
            return Some(Origen::Suite(x.0));
        }
        if let Some(x) = abiertas.iter().find(|x| x.1.as_deref().is_some_and(|i| i.eq_ignore_ascii_case(id))) {
            return Some(Origen::Ventana(x.0));
        }
        if en_inicio(id) {
            return Some(Origen::Inicio(format!("shell:AppsFolder\\{id}")));
        }
    }
    // Sin un id que sirva queda el nombre, si es exactamente el de algo abierto.
    let app = app.trim().to_lowercase();
    abiertas.iter().find(|x| !app.is_empty() && x.2.trim().to_lowercase() == app).map(|x| Origen::Ventana(x.0))
}

/// Abre (o trae al frente) el programa que mando un aviso. False si no se sabe cual es: los avisos del
/// mismo Vantel y los de programas que no se identifican.
pub fn abrir_origen(n: &crate::notificaciones::Noti) -> bool {
    if n.aumid.is_empty() && n.app == "Vantel" {
        return false;
    }
    let abiertas: Vec<(isize, Option<String>, String)> = ventanas().into_iter().map(|(h, exe, titulo)| (h, crate::dock::aumid_ventana(h).or_else(|| aumid(pid_ventana(h))), titulo.unwrap_or_else(|| nombre_app(&exe)))).collect();
    let en_inicio = |id: &str| unsafe {
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
        SHCreateItemFromParsingName::<_, _, IShellItem>(&windows::core::HSTRING::from(format!("shell:AppsFolder\\{id}")), None).is_ok()
    };
    match origen(&n.aumid, &n.app, &abiertas, en_inicio) {
        Some(Origen::Suite(b)) => crate::asociaciones::lanzar(b, &[]),
        Some(Origen::Ventana(h)) => {
            activar(h);
            true
        }
        Some(Origen::Inicio(r)) => {
            crate::abrir(&r, "");
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod pruebas_origen {
    use super::*;

    #[test]
    fn el_aviso_lleva_a_su_programa() {
        let v = vec![(1, None, "Discord".to_string()), (2, Some("Chrome".into()), "Google Chrome".into()), (3, Some("chrome".into()), "Google Chrome".into())];
        let si = |_: &str| true;
        let no = |_: &str| false;
        assert_eq!(origen("Capataz.Vantel.Mail", "Vantel Mail", &v, si), Some(Origen::Suite("--mail")));
        // Con ventana abierta, la que esta mas adelante; si no, como desde Inicio.
        assert_eq!(origen("chrome", "Google Chrome", &v, si), Some(Origen::Ventana(2)));
        assert_eq!(origen("Spotify", "Spotify", &v, si), Some(Origen::Inicio("shell:AppsFolder\\Spotify".into())));
        // Un id que Windows no conoce, o ninguno: por el nombre exacto, y si no, nada.
        assert_eq!(origen("raro", "discord", &v, no), Some(Origen::Ventana(1)));
        assert_eq!(origen("", "Disco", &v, si), None);
        assert_eq!(origen("", "", &[(9, None, String::new())], si), None);
    }

    /// La comprobacion de Inicio con Windows de verdad: el Explorador esta siempre; lo inventado, no.
    #[test]
    fn inicio_reconoce_las_apps() {
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let hay = |id: &str| SHCreateItemFromParsingName::<_, _, IShellItem>(&windows::core::HSTRING::from(format!("shell:AppsFolder\\{id}")), None).is_ok();
            assert!(hay("Microsoft.Windows.Explorer"));
            assert!(!hay("Vantel.NoExiste.Nunca"));
        }
    }
}

pub fn cerrar(h: isize) {
    unsafe {
        let _ = PostMessageW(HWND(h as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn titulo(h: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(h as *mut _), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// "chrome.exe" -> "Chrome".
fn nombre_app(exe: &str) -> String {
    if let Some(n) = crate::asociaciones::nombre_app(exe) {
        return n.to_string();
    }
    let base = std::path::Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| exe.to_string());
    let mut c = base.chars();
    match c.next() {
        Some(p) => p.to_uppercase().collect::<String>() + c.as_str(),
        None => base,
    }
}

fn ruta_proceso(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// Las apps de la Store van dentro de una ventana de ApplicationFrameHost.exe; el proceso real
/// esta en una ventana hija. Devuelve ese proceso, o None si no se encuentra (app minimizada).
fn pid_real(marco: HWND, pid_marco: u32) -> Option<u32> {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        let d = &mut *(lp.0 as *mut (u32, u32));
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != 0 && pid != d.0 {
            d.1 = pid;
            return FALSE;
        }
        TRUE
    }
    let mut d: (u32, u32) = (pid_marco, 0);
    unsafe {
        let _ = EnumChildWindows(marco, Some(cada), LPARAM(&mut d as *mut _ as isize));
    }
    (d.1 != 0).then_some(d.1)
}

fn es_marco(exe: &str) -> bool {
    exe.to_lowercase().ends_with("\\applicationframehost.exe")
}

/// Ejecutable real de la ventana (para las apps de la Store, el de la app y no el del marco).
pub fn ruta_ventana(h: isize) -> Option<String> {
    let h = HWND(h as *mut _);
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    let ruta = ruta_proceso(pid)?;
    if es_marco(&ruta) {
        return pid_real(h, pid).and_then(ruta_proceso);
    }
    Some(ruta)
}

/// Proceso real de la ventana (para apps de la Store, el de la app y no el del marco).
pub fn pid_ventana(h: isize) -> u32 {
    let hw = HWND(h as *mut _);
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hw, Some(&mut pid));
    }
    match ruta_proceso(pid) {
        Some(r) if es_marco(&r) => pid_real(hw, pid).unwrap_or(pid),
        _ => pid,
    }
}

/// Identificador de app de la Store (AUMID) del proceso, si es una app empaquetada.
pub fn aumid(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let r = GetApplicationUserModelId(h, &mut n, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(h);
        if r != ERROR_SUCCESS || n <= 1 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..(n as usize - 1).min(buf.len())]))
    }
}

/// Lo que hay que abrir para lanzar de nuevo la app de esta ventana (para anclarla).
pub fn destino(h: isize) -> Option<String> {
    match aumid(pid_ventana(h)) {
        Some(id) => Some(format!("shell:AppsFolder\\{id}")),
        None => ruta_ventana(h),
    }
}

/// Ventanas que irian en la barra de tareas: (ventana, clave del programa, nombre a mostrar si no sale del exe).
/// Programa de una ventana. Se revisan todas cada 700 ms y abrir cada proceso para preguntarlo era
/// lo mas caro; una ventana no cambia de programa.
fn ruta_recordada(h: HWND, pid: u32) -> Option<String> {
    thread_local!(static RUTAS: std::cell::RefCell<std::collections::HashMap<(isize, u32), String>> = std::cell::RefCell::new(Default::default()));
    let k = (h.0 as isize, pid);
    if let Some(r) = RUTAS.with(|m| m.borrow().get(&k).cloned()) {
        return Some(r);
    }
    let r = ruta_proceso(pid)?;
    RUTAS.with(|m| {
        let mut m = m.borrow_mut();
        // Windows reusa los numeros: cada tanto se empieza de nuevo.
        if m.len() > 200 {
            m.clear();
        }
        m.insert(k, r.clone());
    });
    Some(r)
}

fn ventanas() -> Vec<(isize, String, Option<String>)> {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<HWND>);
        v.push(h);
        TRUE
    }
    let mut todas: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut todas as *mut _ as isize));
    }
    let propio = unsafe { GetCurrentProcessId() };
    let mut res = Vec::new();
    for h in todas {
        unsafe {
            if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
                continue;
            }
            if !GetWindow(h, GW_OWNER).unwrap_or_default().is_invalid() {
                continue;
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
                continue;
            }
            let mut oculta = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut oculta as *mut _ as *mut _, 4);
            if oculta != 0 {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == propio {
                continue;
            }
            if let Some(exe) = ruta_recordada(h, pid) {
                if es_marco(&exe) {
                    // App de la Store: se agrupa por su proceso real y se muestra con el titulo
                    // de la ventana (por ejemplo "Configuración"). Si esta minimizada y no se
                    // encuentra el proceso, se usa el titulo para no juntarla con otras apps.
                    let titulo = titulo(h.0 as isize);
                    let clave = pid_real(h, pid).and_then(ruta_proceso).map(|r| r.to_lowercase()).unwrap_or_else(|| format!("{}|{}", exe.to_lowercase(), titulo));
                    res.push((h.0 as isize, clave, Some(titulo)));
                } else {
                    res.push((h.0 as isize, exe.to_lowercase(), None));
                }
            }
        }
    }
    res
}

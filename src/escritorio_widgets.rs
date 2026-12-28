//! Widgets en el escritorio: los mismos paneles de la barra, siempre a la vista sobre el fondo de pantalla y
//! debajo de las ventanas. Se arrastran para moverlos; clic derecho para el tamaño o para quitarlos.

use std::cell::RefCell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::EnEscritorio;
use crate::render::Surface;

const CLASE: PCWSTR = w!("Vantel_Escritorio");
const RELOJ: usize = 1;

/// Los que tienen sentido a la vista todo el dia.
pub const POSIBLES: [&str; 17] = ["reloj", "clima", "horas", "tareas", "notas", "cuenta", "alarmas", "media", "cpu", "gpu", "ram", "discos", "red", "bateria", "procesos", "sonido", "portapapeles"];

struct Pieza {
    hwnd: HWND,
    id: String,
    /// Tamaño elegido (1 = el del panel).
    escala: f32,
    surface: Option<Surface>,
    zonas: Vec<(String, D2D_RECT_F)>,
    hover: Option<String>,
    /// Donde se tomo para moverlo (en la pantalla) y donde estaba.
    toma: Option<(POINT, POINT, bool)>,
}

thread_local! {
    static PIEZAS: RefCell<Vec<Pieza>> = const { RefCell::new(Vec::new()) };
}

fn con<R>(f: impl FnOnce(&mut Vec<Pieza>) -> R) -> Option<R> {
    PIEZAS.with(|p| p.try_borrow_mut().ok().map(|mut p| f(&mut p)))
}
fn una<R>(h: HWND, f: impl FnOnce(&mut Pieza) -> R) -> Option<R> {
    con(|v| v.iter_mut().find(|p| p.hwnd == h).map(f)).flatten()
}

/// Deja a la vista los que dice la configuracion.
pub fn sincronizar() {
    let l: Vec<EnEscritorio> = crate::con_app(|a| a.cfg.escritorio.clone()).unwrap_or_default().into_iter().filter(|e| POSIBLES.contains(&e.id.as_str())).collect();
    let sobran: Vec<HWND> = con(|v| v.iter().filter(|p| !l.iter().any(|e| e.id == p.id && e.escala == p.escala)).map(|p| p.hwnd).collect()).unwrap_or_default();
    for h in sobran {
        con(|v| v.retain(|p| p.hwnd != h));
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    for e in &l {
        if !con(|v| v.iter().any(|p| p.id == e.id)).unwrap_or(true) {
            crear(e);
        }
    }
}

pub fn quitar() {
    for h in con(|v| v.drain(..).map(|p| p.hwnd).collect::<Vec<_>>()).unwrap_or_default() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

fn crear(e: &EnEscritorio) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASE, ..Default::default() };
        RegisterClassExW(&wc);
        // El escritorio como dueño: «Mostrar el escritorio» no los esconde.
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).unwrap_or_default();
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let nombre = windows::core::HSTRING::from(crate::notch_vistas::nombre(&e.id));
        let Ok(h) = CreateWindowExW(ex, CLASE, &nombre, WS_POPUP, e.x, e.y, 10, 10, progman, None, hinst, None) else { return };
        con(|v| v.push(Pieza { hwnd: h, id: e.id.clone(), escala: e.escala, surface: None, zonas: Vec::new(), hover: None, toma: None }));
        medir(h);
        // Un monitor que ya no esta: se trae de vuelta.
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        if MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() {
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTOPRIMARY), &mut mi);
            let _ = SetWindowPos(h, HWND_BOTTOM, mi.rcWork.left + 40, mi.rcWork.top + 40, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SetTimer(h, RELOJ, 1000, None);
        pintar(h);
    }
}

fn escala_de(h: HWND) -> f32 {
    let d = unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0;
    d * una(h, |p| p.escala).unwrap_or(1.0).clamp(0.6, 2.0)
}

/// La ventana toma el tamaño del panel (cambia si hay mas pendientes, mas discos…).
fn medir(h: HWND) {
    let d = escala_de(h);
    let Some(id) = una(h, |p| p.id.clone()) else { return };
    let Some((w, a)) = crate::con_app(|x| crate::desplegables::tamano(x, &id, d)) else { return };
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        if (r.right - r.left, r.bottom - r.top) != (w as i32, a as i32) {
            let _ = SetWindowPos(h, None, 0, 0, w as i32, a as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

fn pintar(h: HWND) {
    let d = escala_de(h);
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    let (w, a) = (rc.right.max(1) as u32, rc.bottom.max(1) as u32);
    crate::con_app(|app| {
        una(h, |p| {
            if p.surface.is_none() {
                p.surface = Surface::new(&app.gpu, h, w, a).ok();
            }
            let Some(s) = p.surface.as_mut() else { return };
            if s.resize(w, a).is_err() {
                return;
            }
            p.zonas = crate::desplegables::dibujar_suelto(app, &s.dc, &p.id, w as f32, a as f32, d, p.hover.as_deref());
            crate::lector::cuadro(h, || crate::lector::de_zonas(&p.zonas, |_| Some((String::new(), crate::lector::Tipo::Boton, false))));
            let _ = s.present();
        });
    });
}

fn guardar_lugar(h: HWND) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    let Some(id) = una(h, |p| p.id.clone()) else { return };
    crate::con_app(|a| {
        if let Some(e) = a.cfg.escritorio.iter_mut().find(|e| e.id == id) {
            (e.x, e.y) = (r.left, r.top);
            crate::guardar_cfg(a);
        }
    });
}

fn menu(h: HWND) {
    let Some((id, escala)) = una(h, |p| (p.id.clone(), p.escala)) else { return };
    let tr = crate::i18n::tr;
    const TAM: [(f32, &str); 4] = [(0.8, "Chico"), (1.0, "Normal"), (1.25, "Grande"), (1.6, "Muy grande")];
    let r = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, (k, n)) in TAM.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING | if (*k - escala).abs() < 0.01 { MF_CHECKED } else { MF_UNCHECKED }, i + 1, &windows::core::HSTRING::from(tr(n)));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 10, &windows::core::HSTRING::from(tr("Quitar del escritorio")));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(h);
        let r = crate::menu::seguir(m, p.x, p.y, h, &[]);
        let _ = DestroyMenu(m);
        r
    };
    let cambio = crate::con_app(|a| {
        match r {
            10 => a.cfg.escritorio.retain(|e| e.id != id),
            i if (1..=TAM.len()).contains(&(i as usize)) => {
                if let Some(e) = a.cfg.escritorio.iter_mut().find(|e| e.id == id) {
                    e.escala = TAM[i as usize - 1].0;
                }
            }
            _ => return false,
        }
        crate::guardar_cfg(a);
        true
    });
    if cambio == Some(true) {
        sincronizar();
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(h, msg, wp, lp) {
        return r;
    }
    let punto = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    let zona = |x: f32, y: f32| una(h, |p| p.zonas.iter().find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).cloned()).flatten();
    match msg {
        // Siempre al fondo, aunque se le haga clic.
        WM_WINDOWPOSCHANGING => {
            let p = &mut *(lp.0 as *mut WINDOWPOS);
            p.hwndInsertAfter = HWND_BOTTOM;
            LRESULT(0)
        }
        WM_TIMER if wp.0 == RELOJ => {
            // Tapado por una ventana maximizada no se dibuja.
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
            if !crate::barra_extras::maximizada(&mi.rcMonitor) {
                medir(h);
                pintar(h);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let mut c = POINT::default();
            let _ = GetCursorPos(&mut c);
            let mueve = una(h, |p| {
                let t = p.toma.as_mut()?;
                t.2 |= (c.x - t.0.x).abs() > 5 || (c.y - t.0.y).abs() > 5;
                t.2.then_some((t.1.x + c.x - t.0.x, t.1.y + c.y - t.0.y))
            }).flatten();
            if let Some((x, y)) = mueve {
                let _ = SetWindowPos(h, HWND_BOTTOM, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            let z = zona(x, y).map(|z| z.0);
            if una(h, |p| std::mem::replace(&mut p.hover, z.clone()) != z) == Some(true) {
                pintar(h);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            LRESULT(0)
        }
        // WM_MOUSELEAVE
        0x02A3 => {
            una(h, |p| p.hover = None);
            pintar(h);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (mut c, mut r) = (POINT::default(), RECT::default());
            let _ = GetCursorPos(&mut c);
            let _ = GetWindowRect(h, &mut r);
            una(h, |p| p.toma = Some((c, POINT { x: r.left, y: r.top }, false)));
            SetCapture(h);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let movido = una(h, |p| p.toma.take()).flatten().is_some_and(|t| t.2);
            let _ = ReleaseCapture();
            if movido {
                guardar_lugar(h);
                return LRESULT(0);
            }
            let (x, y) = punto();
            if let Some((z, r)) = zona(x, y) {
                let f = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
                crate::con_app(|a| crate::desplegables::clic(a, &z, f));
                // Si quedo algo que escribir (una nota, un pendiente), toma el teclado.
                if crate::con_app(|a| a.campo.is_some()).unwrap_or(false) {
                    let _ = SetForegroundWindow(h);
                    let _ = SetFocus(h);
                }
                medir(h);
                pintar(h);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            una(h, |p| p.toma = None);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu(h);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_KEYDOWN => {
            if crate::con_app(|a| a.campo.is_some()).unwrap_or(false) {
                crate::tecla_campo(wp.0 as u16);
                medir(h);
                pintar(h);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let usado = crate::con_app(|a| a.campo.as_mut().map(|c| c.caracter(wp.0 as u16)).is_some()).unwrap_or(false);
            if usado {
                pintar(h);
            }
            LRESULT(0)
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            medir(h);
            pintar(h);
            LRESULT(0)
        }
        WM_CLOSE => LRESULT(0),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn todos_tienen_panel() {
        for id in super::POSIBLES {
            assert!(crate::desplegables::tiene(id), "{id}");
            assert!(crate::config::CATALOGO.iter().any(|c| c.id == id), "{id}");
        }
    }

    /// VANTEL_FOTOS=<carpeta> cargo test foto_del_escritorio -- --ignored
    #[test]
    #[ignore]
    fn foto_del_escritorio() {
        use super::*;
        let Some(sale) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) else { return };
        crate::app_de_prueba(crate::config::cargar());
        crate::con_app(|a| {
            a.tareas.escribir(None, "Llamar al contador");
            a.cfg.horas = [("Tokio", "Tokyo Standard Time"), ("Madrid", "Romance Standard Time")].map(|(n, z)| crate::config::Horas { nombre: n.into(), zona: z.into() }).to_vec();
        });
        std::thread::sleep(std::time::Duration::from_millis(2500));
        for id in ["reloj", "clima", "horas", "tareas", "cpu"] {
            let h = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, -30000, -30000, 10, 10, None, None, None, None) }.unwrap();
            con(|v| v.push(Pieza { hwnd: h, id: id.into(), escala: 1.25, surface: None, zonas: Vec::new(), hover: None, toma: None }));
            medir(h);
            pintar(h);
            let (w, a, px) = crate::render::FOTO.with(|f| f.borrow_mut().take()).unwrap();
            crate::imagenes::guardar_png(&sale.join(format!("esc-{id}.png")), w, a, &px).unwrap();
        }
    }
}

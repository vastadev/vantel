//! Menu propio del clic derecho en el escritorio (Configuracion > Escritorio; apagado de fabrica).
//!
//! Corre en un hilo propio con un gancho de mouse de bajo nivel que solo existe mientras la
//! opcion esta encendida:
//! 1. Un clic derecho sobre la lista de iconos del escritorio (SysListView32 dentro de
//!    SHELLDLL_DefView, en Progman o WorkerW) se retiene, junto con su soltar.
//! 2. En este hilo se mira (con accesibilidad) si debajo hay un icono. Si lo hay, el clic se
//!    reenvia marcado para que el gancho lo deje pasar y sale el menu de Windows de ese icono.
//! 3. Si es espacio vacio, se muestra el menu de Vantel. «Mostrar mas opciones» abre el menu de
//!    fondo de Windows completo (con lo que agregan los programas).
//!
//! Ver, Ordenar y Actualizar usan la interfaz oficial de la vista del escritorio (IFolderView2,
//! la misma que usa el Explorador); nada se toca por mensajes no documentados.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Marca de los clics reenviados (para que el gancho los deje pasar).
const MARCA: usize = 0x5641_4E54; // "VANT"
const WM_MOSTRAR: u32 = WM_APP + 1;

static HILO: AtomicU32 = AtomicU32::new(0);
static VENTANA: AtomicIsize = AtomicIsize::new(0);
static RETENIDO: AtomicBool = AtomicBool::new(false);

/// Enciende o apaga el menu segun la configuracion.
pub fn sincronizar(activo: bool) {
    let h = HILO.load(Ordering::Relaxed);
    if activo && h == 0 {
        std::thread::spawn(hilo);
    } else if !activo && h != 0 {
        unsafe {
            let _ = PostThreadMessageW(h, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn clase(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}

/// ¿Esta el punto sobre la lista de iconos del escritorio?
fn sobre_escritorio(pt: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(pt);
        if h.0.is_null() || clase(h) != "SysListView32" {
            return false;
        }
        let Ok(p) = GetParent(h) else { return false };
        if clase(p) != "SHELLDLL_DefView" {
            return false;
        }
        let Ok(a) = GetParent(p) else { return false };
        matches!(clase(a).as_str(), "Progman" | "WorkerW")
    }
}

unsafe extern "system" fn gancho(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let nuestro = info.dwExtraInfo == MARCA;
        match wp.0 as u32 {
            WM_RBUTTONDOWN if !nuestro && sobre_escritorio(info.pt) => {
                RETENIDO.store(true, Ordering::Relaxed);
                let v = VENTANA.load(Ordering::Relaxed);
                let _ = PostMessageW(HWND(v as *mut _), WM_MOSTRAR, WPARAM(info.pt.x as u32 as usize), LPARAM(info.pt.y as isize));
                return LRESULT(1);
            }
            WM_RBUTTONUP if !nuestro && RETENIDO.swap(false, Ordering::Relaxed) => return LRESULT(1),
            _ => {}
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

fn hilo() {
    unsafe {
        HILO.store(windows::Win32::System::Threading::GetCurrentThreadId(), Ordering::Relaxed);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: w!("Vantel_MenuEscritorio"), ..Default::default() };
        RegisterClassW(&wc);
        // Ventana invisible de herramientas: TrackPopupMenu necesita una ventana al frente.
        let v = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Vantel_MenuEscritorio"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, hinst, None).unwrap_or_default();
        VENTANA.store(v.0 as isize, Ordering::Relaxed);
        let g = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho), hinst, 0);
        if g.is_err() {
            crate::config::log("Menu del escritorio: no se pudo instalar el gancho del mouse.");
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if let Ok(g) = g {
            let _ = UnhookWindowsHookEx(g);
        }
        let _ = DestroyWindow(v);
        CoUninitialize();
        HILO.store(0, Ordering::Relaxed);
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOSTRAR {
        let pt = POINT { x: wp.0 as u32 as i32, y: lp.0 as i32 };
        if sobre_icono(pt) {
            reenviar_clic();
        } else {
            mostrar(h, pt);
        }
        return LRESULT(0);
    }
    if msg == WM_INITMENUPOPUP || msg == WM_DRAWITEM || msg == WM_MEASUREITEM {
        if let Some(cm) = MENU_WIN.with(|c| c.borrow().clone()) {
            let _ = cm.HandleMenuMsg(msg, wp, lp);
            return LRESULT(0);
        }
    }
    DefWindowProcW(h, msg, wp, lp)
}

thread_local! {
    static MENU_WIN: std::cell::RefCell<Option<IContextMenu2>> = const { std::cell::RefCell::new(None) };
}

/// ¿Hay un icono del escritorio en ese punto? (rol «elemento de lista» en accesibilidad).
fn sobre_icono(pt: POINT) -> bool {
    use windows::core::VARIANT;
    use windows::Win32::UI::Accessibility::{AccessibleObjectFromPoint, IAccessible};
    unsafe {
        let mut acc: Option<IAccessible> = None;
        let mut hijo = VARIANT::default();
        if AccessibleObjectFromPoint(pt, &mut acc, &mut hijo).is_err() {
            return false;
        }
        let Some(acc) = acc else { return false };
        let Ok(rol) = acc.get_accRole(&hijo) else { return false };
        // ROLE_SYSTEM_LISTITEM = 0x22
        i32::try_from(&rol).map(|r| r == 0x22).unwrap_or(false)
    }
}

/// Repite el clic derecho (ya marcado) para que Windows muestre el menu de ese icono.
fn reenviar_clic() {
    let ev = |f: MOUSE_EVENT_FLAGS| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, dwExtraInfo: MARCA, ..Default::default() } } };
    let v = [ev(MOUSEEVENTF_RIGHTDOWN), ev(MOUSEEVENTF_RIGHTUP)];
    unsafe {
        SendInput(&v, std::mem::size_of::<INPUT>() as i32);
    }
}

fn escritorio() -> PathBuf {
    let mut p = windows::core::PWSTR::null();
    unsafe {
        if let Ok(r) = SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None) {
            p = r;
        }
        if p.is_null() {
            return crate::explorador::datos::inicio().join("Desktop");
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        PathBuf::from(s)
    }
}

/// Vista de iconos del escritorio (IShellView y IFolderView2), por la via documentada.
unsafe fn vista() -> Option<(IShellView, IFolderView2)> {
    use windows::core::VARIANT;
    let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    let vacio = VARIANT::default();
    let loc = VARIANT::from(CSIDL_DESKTOP as i32);
    let mut hwnd = 0i32;
    let disp = sw.FindWindowSW(&loc, &vacio, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?;
    let sp: windows::Win32::System::Com::IServiceProvider = disp.cast().ok()?;
    let nav: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
    let sv = nav.QueryActiveShellView().ok()?;
    let fv: IFolderView2 = sv.cast().ok()?;
    Some((sv, fv))
}

fn item(m: HMENU, id: usize, t: &str, marcado: bool) {
    let mut f = MF_STRING;
    if marcado {
        f |= MF_CHECKED;
    }
    unsafe {
        let _ = AppendMenuW(m, f, id, &HSTRING::from(t));
    }
}
fn sep(m: HMENU) {
    unsafe {
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

unsafe fn mostrar(h: HWND, pt: POINT) {
    let tr = crate::i18n::tr;
    // Los menus siguen el tema de Vantel (oscuro o claro).
    let claro = crate::tema::por_id(&crate::config::cargar().barra.estilo).claro;
    crate::menus_segun_tema(!claro);
    let v = vista();
    let (modo, tam, flags) = v
        .as_ref()
        .and_then(|(_, fv)| {
            let mut modo = FOLDERVIEWMODE(0);
            let mut tam = 0i32;
            fv.GetViewModeAndIconSize(&mut modo, &mut tam).ok()?;
            let f = fv.GetCurrentFolderFlags().unwrap_or(0);
            Some((modo, tam, f))
        })
        .unwrap_or((FVM_ICON, 48, 0));
    let _ = modo;
    let Ok(m) = CreatePopupMenu() else { return };
    if let Ok(sv) = CreatePopupMenu() {
        item(sv, 11, tr("Íconos grandes"), tam >= 96);
        item(sv, 12, tr("Íconos medianos"), (40..96).contains(&tam));
        item(sv, 13, tr("Íconos pequeños"), tam < 40);
        sep(sv);
        item(sv, 14, tr("Organizar automáticamente"), flags & FWF_AUTOARRANGE.0 as u32 != 0);
        item(sv, 15, tr("Alinear a la cuadrícula"), flags & FWF_SNAPTOGRID.0 as u32 != 0);
        sep(sv);
        item(sv, 16, tr("Mostrar íconos del escritorio"), flags & FWF_NOICONS.0 as u32 == 0);
        let _ = AppendMenuW(m, MF_POPUP, sv.0 as usize, &HSTRING::from(tr("Ver")));
    }
    if let Ok(so) = CreatePopupMenu() {
        item(so, 21, tr("Nombre"), false);
        item(so, 22, tr("Tamaño"), false);
        item(so, 23, tr("Tipo"), false);
        item(so, 24, tr("Fecha de modificación"), false);
        let _ = AppendMenuW(m, MF_POPUP, so.0 as usize, &HSTRING::from(tr("Ordenar por")));
    }
    item(m, 30, tr("Actualizar"), false);
    sep(m);
    let hay_pegar = crate::explorador::ops::portapapeles_leer(h).is_some();
    let _ = AppendMenuW(m, if hay_pegar { MF_STRING } else { MF_STRING | MF_GRAYED }, 31, &HSTRING::from(tr("Pegar")));
    if let Ok(sn) = CreatePopupMenu() {
        item(sn, 41, tr("Carpeta"), false);
        item(sn, 42, tr("Documento de texto"), false);
        let _ = AppendMenuW(m, MF_POPUP, sn.0 as usize, &HSTRING::from(tr("Nuevo")));
    }
    sep(m);
    item(m, 50, tr("Abrir el escritorio en el explorador"), false);
    item(m, 51, tr("Abrir una terminal aquí"), false);
    sep(m);
    item(m, 60, tr("Fondo de escritorio de Vantel"), false);
    item(m, 61, tr("Configuración de pantalla"), false);
    item(m, 62, tr("Personalizar"), false);
    item(m, 63, tr("Vantel Ajustes"), false);
    sep(m);
    item(m, 70, tr("Mostrar más opciones"), false);
    al_frente(h);
    let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None);
    let _ = DestroyMenu(m);
    let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
    let id = r.0 as usize;
    let fv = v.as_ref().map(|x| &x.1);
    let dir = escritorio();
    let exe = std::env::current_exe().ok();
    let lanzar = |args: &[&str]| {
        if let Some(e) = &exe {
            // Las apps de la suite van con su propio lanzador (icono y nombre propios).
            let e = if args.first() == Some(&"--explorador") { crate::asociaciones::exe_para("--explorador") } else { e.clone() };
            let _ = std::process::Command::new(e).args(args).spawn();
        }
    };
    match id {
        11..=13 => {
            if let Some(fv) = fv {
                let t = [96, 48, 32][id - 11];
                let _ = fv.SetViewModeAndIconSize(FVM_ICON, t);
            }
        }
        14..=16 => {
            if let Some(fv) = fv {
                let bit = [FWF_AUTOARRANGE.0, FWF_SNAPTOGRID.0, FWF_NOICONS.0][id - 14] as u32;
                let on = flags & bit != 0;
                let _ = fv.SetCurrentFolderFlags(bit, if on { 0 } else { bit });
            }
        }
        21..=24 => {
            if let Some(fv) = fv {
                use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
                // System.ItemNameDisplay, System.Size, System.ItemTypeText y System.DateModified.
                let fmt = windows::core::GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC);
                let pid = [10u32, 12, 4, 14][id - 21];
                let k = PROPERTYKEY { fmtid: fmt, pid };
                let col = SORTCOLUMN { propkey: k, direction: if id == 21 || id == 23 { SORT_ASCENDING } else { SORT_DESCENDING } };
                let _ = fv.SetSortColumns(&[col]);
            }
        }
        30 => {
            if let Some((sv, _)) = &v {
                let _ = sv.Refresh();
            }
        }
        31 => {
            if let Some((lista, cortar)) = crate::explorador::ops::portapapeles_leer(h) {
                let d = dir.clone();
                std::thread::spawn(move || unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let _ = if cortar {
                        lista.iter().try_for_each(|a| crate::explorador::ops::mover_sin_dialogo(a, &d))
                    } else {
                        crate::explorador::ops::copiar_sin_dialogo(&lista, &d)
                    };
                    CoUninitialize();
                });
            }
        }
        41 => {
            let _ = crate::explorador::ops::nueva_carpeta(&dir);
        }
        42 => {
            let base = tr("Nuevo documento de texto");
            let mut p = dir.join(format!("{base}.txt"));
            let mut k = 2;
            while p.exists() {
                p = dir.join(format!("{base} ({k}).txt"));
                k += 1;
            }
            let _ = std::fs::write(&p, "");
        }
        50 => lanzar(&["--explorador", &dir.to_string_lossy()]),
        51 => {
            let wt = std::process::Command::new("wt.exe").arg("-d").arg(&dir).spawn();
            if wt.is_err() {
                let _ = std::process::Command::new("powershell.exe").current_dir(&dir).spawn();
            }
        }
        60 => lanzar(&["--configurar", "--seccion", "fondos"]),
        61 => crate::abrir("explorer.exe", "ms-settings:display"),
        62 => crate::abrir("explorer.exe", "ms-settings:personalization"),
        63 => lanzar(&["--configurar"]),
        70 => {
            if let Some((sv, _)) = &v {
                menu_windows(h, pt, sv);
            }
        }
        _ => {}
    }
}

/// El menu de fondo del escritorio de Windows, completo.
unsafe fn menu_windows(h: HWND, pt: POINT, sv: &IShellView) {
    let Ok(cm) = sv.GetItemObject::<IContextMenu>(SVGIO_BACKGROUND) else { return };
    let Ok(m) = CreatePopupMenu() else { return };
    if cm.QueryContextMenu(m, 0, 1, 0x7FFF, CMF_NORMAL).is_err() {
        let _ = DestroyMenu(m);
        return;
    }
    MENU_WIN.with(|c| *c.borrow_mut() = cm.cast::<IContextMenu2>().ok());
    al_frente(h);
    let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None);
    MENU_WIN.with(|c| *c.borrow_mut() = None);
    let id = r.0 as usize;
    if id > 0 {
        let info = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd: h, lpVerb: windows::core::PCSTR((id - 1) as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let _ = cm.InvokeCommand(&info);
    }
    let _ = DestroyMenu(m);
}

/// Trae al frente la ventana duena del menu. Sin eso Windows no cierra el menu al hacer clic
/// afuera. El clic derecho que lo abrio lo retuvo el gancho, asi que este proceso no tiene permiso
/// propio para pasar al frente: se une un momento a la entrada del hilo que esta al frente
/// (el Explorador, dueno del escritorio) y desde ahi se pide.
unsafe fn al_frente(h: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    let f = GetForegroundWindow();
    let yo = GetCurrentThreadId();
    let otro = if f.0.is_null() { 0 } else { GetWindowThreadProcessId(f, None) };
    let unido = otro != 0 && otro != yo && AttachThreadInput(yo, otro, true).as_bool();
    let _ = SetForegroundWindow(h);
    let _ = SetFocus(h);
    if unido {
        let _ = AttachThreadInput(yo, otro, false);
    }
}

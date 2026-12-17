//! Vantel en lugar del Explorador de Windows, sin que la ventana de Windows llegue a verse.
//!
//! Windows no tiene un ajuste para elegir otro explorador, asi que se cubre cada camino:
//!
//! - Abrir una carpeta, el boton de la barra de tareas y «Mostrar en la carpeta»: por el registro
//!   (`asociaciones::fijar_reemplazo`), como hace Files. La ventana de Windows ni se crea, y
//!   `explorador::responder` recibe que archivo marcar.
//! - Win+E: lo atiende el gancho de teclado de Vantel (`win_e`).
//! - Programas que ejecutan `explorer.exe` por su cuenta: no pasan por el registro. Se vigila
//!   cuando se crea una ventana `CabinetWClass` y se vuelve transparente antes de que se muestre;
//!   Vantel abre la misma carpeta y la cierra.
//!
//! Solo se toma lo que Vantel sabe mostrar (carpetas y la Papelera). El Panel de control, un telefono por
//! USB y demas se quedan en el Explorador de Windows. Si algo falla, su ventana vuelve a verse.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING, PWSTR, VARIANT};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Hilo que vigila (0 = apagado).
static HILO: AtomicU32 = AtomicU32::new(0);
/// Win+E abre Vantel (lo consulta el gancho de teclado).
static WIN_E: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Ventanas ya atendidas: las que se dejaron en Windows no se vuelven a tocar.
    static VISTAS: RefCell<HashSet<isize>> = RefCell::new(HashSet::new());
    static EXE: RefCell<PathBuf> = RefCell::new(PathBuf::new());
}

/// Prende o apaga el reemplazo segun la configuracion.
pub fn sincronizar(activo: bool) {
    let activo = activo && crate::explorador::disponible();
    crate::asociaciones::fijar_reemplazo(activo);
    WIN_E.store(activo, Ordering::Relaxed);
    if !activo {
        detener();
    } else if HILO.load(Ordering::SeqCst) == 0 {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::hilo("explorador-windows", move || vigilar(crate::asociaciones::exe_para("--explorador"), tx));
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

/// Deja de vigilar (al apagarlo o al salir de Vantel) y devuelve las ventanas de Windows.
pub fn detener() {
    let hilo = HILO.swap(0, Ordering::SeqCst);
    if hilo != 0 {
        unsafe {
            let _ = PostThreadMessageW(hilo, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        // Sus avisos pendientes podrian ocultar otra ventana despues de devolverlas.
        std::thread::sleep(Duration::from_millis(60));
        mostrar_todas();
    }
}

/// Ninguna ventana del Explorador de Windows queda transparente (tambien si Vantel se cayo).
pub fn mostrar_todas() {
    unsafe extern "system" fn cada(h: HWND, _: LPARAM) -> BOOL {
        if es_explorador(h) {
            mostrar(h);
        }
        true.into()
    }
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(0));
    }
}

pub fn win_e() -> bool {
    WIN_E.load(Ordering::Relaxed)
}

/// Abre una ventana nueva al frente, sin demorar el teclado.
pub fn abrir_por_win_e() {
    std::thread::spawn(|| unsafe {
        let mut cmd = std::process::Command::new(crate::asociaciones::exe_para("--explorador"));
        if let Some(h) = abrir(cmd.arg("--explorador")) {
            al_frente(h);
        }
    });
}

unsafe fn abrir(cmd: &mut std::process::Command) -> Option<HWND> {
    let pid = cmd.spawn().ok()?.id();
    esperar(5000, || ventana_de(pid))
}

fn vigilar(exe: PathBuf, listo: std::sync::mpsc::Sender<()>) {
    unsafe {
        // Crea la cola de mensajes antes de avisar que el hilo existe.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        EXE.with(|e| *e.borrow_mut() = exe);
        // Desde que se crean (no desde que se muestran): asi nunca se alcanzan a ver.
        let gancho = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, None, Some(evento), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if gancho.is_invalid() {
            crate::config::log("Explorador de Windows: no se pudo vigilar.");
            return;
        }
        let _ = EnumWindows(Some(ya_abiertas), LPARAM(0));
        HILO.store(GetCurrentThreadId(), Ordering::SeqCst);
        let _ = listo.send(());
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(gancho);
    }
}

unsafe fn es_explorador(h: HWND) -> bool {
    let mut b = [0u16; 32];
    let n = GetClassNameW(h, &mut b).max(0) as usize;
    String::from_utf16_lossy(&b[..n]) == "CabinetWClass"
}

unsafe extern "system" fn ya_abiertas(h: HWND, _: LPARAM) -> BOOL {
    if es_explorador(h) {
        if IsWindowVisible(h).as_bool() {
            // Lo que ya estaba abierto se respeta.
            mostrar(h);
            VISTAS.with(|v| v.borrow_mut().insert(h.0 as isize));
        } else {
            // Windows 11 guarda una ventana oculta ya lista para la proxima vez.
            ocultar(h);
        }
    }
    true.into()
}

unsafe extern "system" fn evento(_: HWINEVENTHOOK, ev: u32, h: HWND, objeto: i32, hijo: i32, _: u32, _: u32) {
    if objeto != OBJID_WINDOW.0 || hijo != 0 || h.is_invalid() {
        return;
    }
    let id = h.0 as isize;
    if ev == EVENT_OBJECT_DESTROY {
        VISTAS.with(|v| v.borrow_mut().remove(&id));
        return;
    }
    if !es_explorador(h) {
        return;
    }
    if ev != EVENT_OBJECT_SHOW {
        // Recien creada, o guardada por Windows para reusarla. El aviso llega un instante despues:
        // si ya se esta mostrando, de eso se encarga el aviso siguiente.
        if ev == EVENT_OBJECT_HIDE {
            VISTAS.with(|v| v.borrow_mut().remove(&id));
        }
        if !VISTAS.with(|v| v.borrow().contains(&id)) {
            ocultar(h);
        }
        return;
    }
    if !VISTAS.with(|v| v.borrow_mut().insert(id)) {
        return;
    }
    // Si no se puede ocultar (ventana de administrador) tampoco se podria cerrar.
    if crate::asociaciones::usar_permiso_windows() || !ocultar(h) {
        mostrar(h);
        return;
    }
    let exe = EXE.with(|e| e.borrow().clone());
    std::thread::spawn(move || {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        reemplazar(HWND(id as *mut _), &exe);
        CoUninitialize();
    });
}

/// Transparente y sin boton en la barra de tareas.
const OCULTA: isize = (WS_EX_LAYERED.0 | WS_EX_TOOLWINDOW.0) as isize;

unsafe fn ocultar(h: HWND) -> bool {
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    SetWindowLongPtrW(h, GWL_EXSTYLE, ex | OCULTA);
    SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_ok()
}

/// Deshace `ocultar` (no toca una ventana que no este transparente del todo).
unsafe fn mostrar(h: HWND) {
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    let (mut alfa, mut que) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    if ex & WS_EX_LAYERED.0 as isize != 0 && GetLayeredWindowAttributes(h, None, Some(&mut alfa), Some(&mut que)).is_ok() && que.contains(LWA_ALPHA) && alfa == 0 {
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !OCULTA);
        if IsWindowVisible(h).as_bool() {
            // La barra de tareas solo se entera del estilo nuevo si la ventana se vuelve a mostrar.
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            if let Ok(t) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER) {
                let _ = t.HrInit().and_then(|_| t.AddTab(h));
            }
        }
    }
}

/// Repite `f` hasta que de algo o se acabe el plazo.
fn esperar<T>(ms: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t = Instant::now();
    loop {
        if let Some(x) = f() {
            return Some(x);
        }
        if t.elapsed() > Duration::from_millis(ms) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

unsafe fn reemplazar(h: HWND, exe: &Path) {
    let destino = esperar(3000, || vista(h).and_then(|(_, v)| lugar(&v).map(|l| (v, l))));
    let Some((v, Some(carpeta))) = destino else {
        mostrar(h);
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--explorador");
    if let Some(c) = &carpeta {
        cmd.arg(c);
        // «explorer.exe /select» marca el archivo un instante despues de abrir la ventana.
        for n in esperar(300, || Some(seleccion(&v)).filter(|s| !s.is_empty())).unwrap_or_default() {
            cmd.arg("--marcar").arg(n);
        }
    }
    drop(v);
    let Some(nueva) = abrir(&mut cmd) else {
        crate::config::log("Explorador de Windows: el de Vantel no se abrió, se deja el de Windows.");
        mostrar(h);
        return;
    };
    al_frente(nueva);
    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    let cerrada = esperar(2000, || (!IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool()).then_some(()));
    if cerrada.is_none() {
        crate::config::log("Explorador de Windows: la ventana no se cerró.");
        mostrar(h);
    }
}

/// Las pestanas abiertas del Explorador de Windows: (ventana, navegador).
unsafe fn abiertas() -> Vec<(HWND, IShellBrowser)> {
    let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else { return Vec::new() };
    let uno = |i: i32| {
        let sp: IServiceProvider = sw.Item(&VARIANT::from(i)).ok()?.cast().ok()?;
        let b: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        // Con pestanas, el navegador de cada una es hijo de la ventana.
        Some((GetAncestor(b.GetWindow().ok()?, GA_ROOT), b))
    };
    (0..sw.Count().unwrap_or(0)).filter_map(uno).collect()
}

/// La vista de carpeta de una ventana del Explorador (None si aun no esta lista).
unsafe fn vista(h: HWND) -> Option<(IShellBrowser, IFolderView2)> {
    let (_, b) = abiertas().into_iter().find(|(w, _)| *w == h)?;
    let v = b.QueryActiveShellView().ok()?.cast().ok()?;
    Some((b, v))
}

/// Windows pidio abrir esta carpeta con Vantel. Some = que mostrar (None adentro es la pagina de
/// inicio); None = ya la abrio el Explorador de Windows y no hay nada mas que hacer.
#[allow(clippy::option_option)]
pub fn recibir(pedido: &str) -> Option<Option<PathBuf>> {
    let limpio = pedido.trim().trim_matches('"').trim_start_matches("shell:");
    if limpio.is_empty() || es_inicio(limpio) {
        return Some(None);
    }
    if es_papelera(limpio) {
        return Some(Some(crate::explorador::vistas::papelera()));
    }
    // Quien esta usando el Explorador de Windows a proposito sigue en la misma ventana.
    let seguida = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let s = seguir_ahi(limpio);
        CoUninitialize();
        s
    };
    if seguida {
        return None;
    }
    if !limpio.starts_with("::{") {
        return Some(Some(PathBuf::from(limpio)));
    }
    // Si Windows la devolviera otra vez a Vantel, no se entra en un ciclo.
    if crate::asociaciones::repetida(limpio) {
        return Some(None);
    }
    crate::asociaciones::permitir_explorador_windows();
    let _ = std::process::Command::new("explorer.exe").arg(format!("shell:{limpio}")).spawn();
    None
}

/// Si el pedido sale de una ventana del Explorador de Windows (esta al frente y muestra la carpeta
/// de arriba), la carpeta se abre en ella.
unsafe fn seguir_ahi(pedido: &str) -> bool {
    let frente = GetForegroundWindow();
    if !es_explorador(frente) {
        return false;
    }
    let Some((b, v)) = vista(frente) else { return false };
    let Ok(it) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(pedido), None) else { return false };
    let (Ok(arriba), Ok(actual)) = (it.GetParent(), v.GetFolder::<IShellItem>()) else { return false };
    if arriba.Compare(&actual, SICHINT_CANONICAL.0 as u32) != Ok(0) {
        return false;
    }
    let Ok(pidl) = SHGetIDListFromObject(&it) else { return false };
    let ok = b.BrowseObject(pidl, SBSP_SAMEBROWSER | SBSP_ABSOLUTE).is_ok();
    CoTaskMemFree(Some(pidl as *const _));
    ok
}

/// Que muestra: None = aun no se sabe, Some(None) = algo que Vantel no abre,
/// Some(Some(None)) = la pagina de inicio, Some(Some(Some(ruta))) = una carpeta.
#[allow(clippy::option_option)]
unsafe fn lugar(v: &IFolderView2) -> Option<Option<Option<PathBuf>>> {
    let it: IShellItem = v.GetFolder().ok()?;
    if let Some(p) = nombre(&it, SIGDN_FILESYSPATH).map(PathBuf::from) {
        return Some((p.is_dir() || crate::explorador::dentro::es_carpeta(&p)).then_some(Some(p)));
    }
    let id = nombre(&it, SIGDN_DESKTOPABSOLUTEPARSING)?;
    if es_papelera(&id) {
        return Some(Some(Some(crate::explorador::vistas::papelera())));
    }
    Some(es_inicio(&id).then_some(None))
}

fn es_papelera(id: &str) -> bool {
    let id = id.trim_start_matches("shell:");
    id.eq_ignore_ascii_case("::{645ff040-5081-101b-9f08-00aa002f954e}") || id.eq_ignore_ascii_case("RecycleBinFolder")
}

/// «Inicio», «Acceso rapido» y «Este equipo».
fn es_inicio(id: &str) -> bool {
    ["::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}", "::{679f85cb-0220-4080-b29b-5540cc05aab6}", "::{20d04fe0-3aea-1069-a2d8-08002b30309d}"].contains(&id.to_lowercase().trim_start_matches("shell:"))
}

unsafe fn nombre(it: &IShellItem, como: SIGDN) -> Option<String> {
    let p: PWSTR = it.GetDisplayName(como).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

unsafe fn seleccion(v: &IFolderView2) -> Vec<String> {
    let Ok(a) = v.GetSelection(false) else { return Vec::new() };
    // Con cientos de archivos la linea de ordenes no alcanza.
    (0..a.GetCount().unwrap_or(0).min(50)).filter_map(|i| nombre(&a.GetItemAt(i).ok()?, SIGDN_PARENTRELATIVEPARSING)).collect()
}

/// La ventana (visible) del explorador de Vantel que abrio ese proceso.
unsafe fn ventana_de(pid: u32) -> Option<HWND> {
    let mut h = HWND::default();
    while let Ok(s) = FindWindowExW(None, h, w!("Vantel_Explorador"), None) {
        h = s;
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p == pid && IsWindowVisible(h).as_bool() {
            return Some(h);
        }
    }
    None
}

/// Windows solo deja pasar al frente a quien recibio la ultima entrada: una tecla sin uso lo cumple.
pub unsafe fn al_frente(h: HWND) {
    if GetForegroundWindow() == h {
        return;
    }
    let t = |f| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: f, ..Default::default() } } };
    SendInput(&[t(Default::default()), t(KEYEVENTF_KEYUP)], std::mem::size_of::<INPUT>() as i32);
    let _ = SetForegroundWindow(h);
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn inicio() {
        assert!(super::es_inicio("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        assert!(!super::es_inicio("::{645FF040-5081-101B-9F08-00AA002F954E}"));
        assert!(!super::es_inicio("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\\?\\usb#vid"));
    }
}

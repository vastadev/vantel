//! Bandeja del sistema (los iconos de apps junto al reloj de Windows) dentro de la barra de Vantel.
//!
//! Sin leer la bandeja de Windows: Vantel crea una ventana invisible de la clase "Shell_TrayWnd"
//! y la mantiene encima de la de Windows en el orden de ventanas. Cuando una app agrega, cambia o
//! quita su icono (Shell_NotifyIcon), Windows le manda el aviso a la primera ventana de esa clase
//! que encuentra: la de Vantel. Vantel lo anota y se lo reenvia tal cual a la bandeja de Windows,
//! que sigue funcionando como siempre. Es lo mismo que hacen las barras alternativas para Windows.
//!
//! Para conocer los iconos que ya estaban, al empezar se avisa a todas las apps que "se creo la
//! barra de tareas" (el mismo aviso que manda Windows al reiniciar el Explorador) y cada app
//! vuelve a mandar su icono.
//!
//! Los clics se le pasan a la app igual que lo hace Windows: al mensaje que la app pidio, con la
//! version del protocolo que la app eligio.
//!
//! Las apps que usan la barra de tareas (ITaskbarList: progreso, miniaturas, botones) tambien buscan
//! la primera "Shell_TrayWnd" y le piden la propiedad "TaskbandHWND"; sin ella, HrInit falla con
//! E_NOTIMPL y algunas apps se cierran (los instaladores Squirrel, como el de Discord). Por eso la
//! ventana de Vantel lleva siempre una copia de esa propiedad, que apunta a la barra de Windows.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASE: PCWSTR = w!("Shell_TrayWnd");
/// Firma de los datos de la bandeja dentro de WM_COPYDATA.
const FIRMA: u32 = 0x3475_3423;
/// Propiedad de la barra de Windows con la ventana que atiende a ITaskbarList.
const PROP_BARRA: PCWSTR = w!("TaskbandHWND");
const TIMER_ENCIMA: usize = 1;
const TIMER_LIMPIEZA: usize = 2;
/// Aviso interno: algo cambio y hay que redibujar (se atiende despues, fuera del mensaje de la app).
const WM_CAMBIO: u32 = WM_APP + 41;

// Mensajes de Shell_NotifyIcon
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
// Campos validos
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_STATE: u32 = 0x08;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x01;
/// Clic con el protocolo nuevo (version 4): "se eligio el icono".
const NIN_SELECT: u32 = WM_USER;

/// NOTIFYICONDATAW tal como llega por WM_COPYDATA: las manijas vienen en 32 bits, tambien
/// desde apps de 64 bits.
#[repr(C)]
#[derive(Clone, Copy)]
struct Nid32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

/// Un icono de la bandeja.
#[derive(Clone)]
pub struct Icono {
    /// Identificador estable (GUID del icono, o ventana y numero).
    pub clave: String,
    /// Copia propia del icono (se destruye al cambiarlo o quitarlo).
    pub hicon: isize,
    /// Sube cada vez que cambia el dibujo (para recargar el mapa de bits).
    pub version: u32,
    pub tip: String,
    hwnd: isize,
    uid: u32,
    guid: Option<GUID>,
    callback: u32,
    protocolo: u32,
    oculto: bool,
}

thread_local! {
    static ICONOS: RefCell<Vec<Icono>> = const { RefCell::new(Vec::new()) };
}
static VENTANA: AtomicIsize = AtomicIsize::new(0);
static CONTADOR: AtomicU32 = AtomicU32::new(1);

/// Ventana propia de la bandeja (para que otras partes de Vantel no la confundan con la de Windows).
pub fn ventana() -> isize {
    VENTANA.load(Ordering::Relaxed)
}

/// Iconos visibles, en el orden en que llegaron.
pub fn iconos() -> Vec<Icono> {
    ICONOS.with(|v| v.try_borrow().map(|v| v.iter().filter(|i| !i.oculto && i.hicon != 0).cloned().collect()).unwrap_or_default())
}

/// Crea la ventana de la bandeja y pide a las apps que manden sus iconos.
pub fn iniciar() {
    if ventana() != 0 {
        return;
    }
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: CLASE, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASE, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, hinst, None) else {
            crate::config::log(crate::i18n::tr("No se pudo crear la ventana de la bandeja."));
            return;
        };
        VENTANA.store(h.0 as isize, Ordering::Relaxed);
        // Apps con otro nivel de permisos tambien pueden mandar sus iconos.
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
        encima();
        SetTimer(h, TIMER_ENCIMA, 250, None);
        SetTimer(h, TIMER_LIMPIEZA, 5000, None);
        // Cada app vuelve a mandar su icono (llegan a esta ventana, que ya esta primera).
        let m = RegisterWindowMessageW(w!("TaskbarCreated"));
        if m != 0 {
            let _ = PostMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
        }
    }
}

/// Quita la ventana (al apagar el widget o al cerrar Vantel). La bandeja de Windows nunca dejo
/// de recibir los avisos, asi que no queda nada que devolver.
pub fn detener() {
    let h = VENTANA.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(h as *mut _));
        }
    }
    ICONOS.with(|v| {
        if let Ok(mut v) = v.try_borrow_mut() {
            for i in v.drain(..) {
                destruir_icono(i.hicon);
            }
        }
    });
}

/// La ventana de botones de una barra, si la tiene y sigue viva.
fn botones_de(barra: HWND) -> Option<HWND> {
    unsafe {
        let h = HWND(GetPropW(barra, PROP_BARRA).0);
        (!h.is_invalid() && IsWindow(h).as_bool()).then_some(h)
    }
}

/// La bandeja de Windows: otra ventana "Shell_TrayWnd" que no es `propia`. Si hay varias (otra barra
/// alternativa abierta), se prefiere la que tiene los botones de la barra de tareas.
fn bandeja_windows(propia: HWND) -> Option<HWND> {
    let mut primera = None;
    let mut h = HWND::default();
    // Con tope: el orden de las ventanas puede cambiar mientras se recorren.
    for _ in 0..16 {
        h = match unsafe { FindWindowExW(None, h, CLASE, PCWSTR::null()) } {
            Ok(h) if !h.is_invalid() => h,
            _ => break,
        };
        if h == propia {
            continue;
        }
        if botones_de(h).is_some() {
            return Some(h);
        }
        primera = primera.or(Some(h));
    }
    primera
}

/// Copia en la ventana propia la "TaskbandHWND" de la barra de Windows, para que ITaskbarList
/// funcione en las demas apps. Se renueva al reiniciarse el Explorador y se quita si no hay barra.
fn copiar_botones(propia: HWND) {
    let real = bandeja_windows(propia).and_then(botones_de);
    unsafe {
        let actual = HWND(GetPropW(propia, PROP_BARRA).0);
        match real {
            Some(h) if h != actual => {
                let _ = SetPropW(propia, PROP_BARRA, HANDLE(h.0));
            }
            None if !actual.is_invalid() => {
                let _ = RemovePropW(propia, PROP_BARRA);
            }
            _ => {}
        }
    }
}

/// Mantiene la ventana propia primera entre las "Shell_TrayWnd" (el Explorador a veces vuelve a ponerse encima).
fn encima() {
    let propia = HWND(ventana() as *mut _);
    if propia.is_invalid() {
        return;
    }
    // Antes de quedar primera: nadie debe encontrarla sin la propiedad.
    copiar_botones(propia);
    unsafe {
        if FindWindowW(CLASE, PCWSTR::null()).ok() != Some(propia) {
            let _ = SetWindowPos(propia, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

fn destruir_icono(h: isize) {
    if h != 0 {
        unsafe {
            let _ = DestroyIcon(HICON(h as *mut _));
        }
    }
}

fn texto(v: &[u16]) -> String {
    let n = v.iter().position(|c| *c == 0).unwrap_or(v.len());
    String::from_utf16_lossy(&v[..n])
}

/// Manija de 32 bits a manija de Windows (se extiende el signo, como hace el sistema).
fn manija(v: u32) -> isize {
    v as i32 as isize
}

fn clave_de(n: &Nid32) -> (String, Option<GUID>) {
    if n.flags & NIF_GUID != 0 && n.guid != GUID::zeroed() {
        (format!("{:?}", n.guid), Some(n.guid))
    } else {
        (format!("{:x}-{}", manija(n.hwnd), n.uid), None)
    }
}

/// Atiende un aviso de Shell_NotifyIcon. Devuelve true si cambio algo visible.
fn atender(mensaje: u32, n: &Nid32) -> bool {
    let (clave, guid) = clave_de(n);
    ICONOS.with(|v| {
        let Ok(mut v) = v.try_borrow_mut() else { return false };
        // Por GUID, o por ventana y numero si el icono no tiene GUID.
        let pos = v.iter().position(|i| match (guid, i.guid) {
            (Some(g), Some(h)) => g == h,
            _ => i.hwnd == manija(n.hwnd) && i.uid == n.uid,
        });
        match mensaje {
            NIM_ADD | NIM_MODIFY => {
                let i = match pos {
                    Some(p) => p,
                    None if mensaje == NIM_ADD || n.flags & NIF_ICON != 0 => {
                        v.push(Icono { clave: clave.clone(), hicon: 0, version: 0, tip: String::new(), hwnd: manija(n.hwnd), uid: n.uid, guid, callback: 0, protocolo: 0, oculto: false });
                        v.len() - 1
                    }
                    None => return false,
                };
                let ic = &mut v[i];
                if n.hwnd != 0 {
                    ic.hwnd = manija(n.hwnd);
                }
                if n.flags & NIF_MESSAGE != 0 {
                    ic.callback = n.callback;
                }
                if n.flags & NIF_TIP != 0 {
                    ic.tip = texto(&n.tip);
                }
                if n.flags & NIF_STATE != 0 && n.state_mask & NIS_HIDDEN != 0 {
                    ic.oculto = n.state & NIS_HIDDEN != 0;
                }
                if n.flags & NIF_ICON != 0 && n.hicon != 0 {
                    // Copia propia: la app puede destruir el suyo en cualquier momento.
                    let copia = unsafe { CopyIcon(HICON(manija(n.hicon) as *mut _)) }.map(|h| h.0 as isize).unwrap_or(0);
                    if copia != 0 {
                        destruir_icono(ic.hicon);
                        ic.hicon = copia;
                        ic.version = CONTADOR.fetch_add(1, Ordering::Relaxed);
                    }
                }
                true
            }
            NIM_DELETE => match pos {
                Some(p) => {
                    let ic = v.remove(p);
                    destruir_icono(ic.hicon);
                    true
                }
                None => false,
            },
            NIM_SETVERSION => {
                if let Some(p) = pos {
                    v[p].protocolo = n.version;
                }
                false
            }
            _ => false,
        }
    })
}

/// Le pasa un clic a la app del icono, como lo hace la bandeja de Windows.
pub fn clic(clave: &str, derecho: bool) {
    let Some(ic) = ICONOS.with(|v| v.try_borrow().ok().and_then(|v| v.iter().find(|i| i.clave == clave).cloned())) else { return };
    if ic.callback == 0 {
        return;
    }
    let h = HWND(ic.hwnd as *mut _);
    unsafe {
        if !IsWindow(h).as_bool() {
            return;
        }
        // La app puede ponerse al frente (para abrir su ventana o su menu).
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let enviar = |wp: usize, lp: isize| {
            let _ = SendNotifyMessageW(h, ic.callback, WPARAM(wp), LPARAM(lp));
        };
        if ic.protocolo >= 4 {
            // Version 4: posicion del clic en wParam; mensaje y numero del icono en lParam.
            let wp = (pt.x as u16 as usize) | ((pt.y as u16 as usize) << 16);
            let lp = |m: u32| ((m & 0xFFFF) | ((ic.uid & 0xFFFF) << 16)) as isize;
            if derecho {
                for m in [WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU] {
                    enviar(wp, lp(m));
                }
            } else {
                for m in [WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT] {
                    enviar(wp, lp(m));
                }
            }
        } else {
            // Protocolo antiguo: numero del icono en wParam y el mensaje del mouse en lParam.
            let mensajes = if derecho { [WM_RBUTTONDOWN, WM_RBUTTONUP] } else { [WM_LBUTTONDOWN, WM_LBUTTONUP] };
            for m in mensajes {
                enviar(ic.uid as usize, m as isize);
            }
        }
    }
}

/// Texto de ayuda de un icono (lo que muestra Windows al pasar el mouse).
pub fn tip(clave: &str) -> Option<String> {
    ICONOS.with(|v| v.try_borrow().ok().and_then(|v| v.iter().find(|i| i.clave == clave).map(|i| i.tip.clone())))
}

/// Reenvia un mensaje a la bandeja de Windows y devuelve su respuesta.
fn reenviar(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let destino = bandeja_windows(HWND(ventana() as *mut _))?;
    let mut r: usize = 0;
    let ok = unsafe { SendMessageTimeoutW(destino, msg, wp, lp, SMTO_ABORTIFHUNG, 3000, Some(&mut r)) };
    (ok.0 != 0).then_some(LRESULT(r as isize))
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            copiar_botones(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = RemovePropW(hwnd, PROP_BARRA);
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = &*(lp.0 as *const COPYDATASTRUCT);
            let mut cambio = false;
            // 1 = Shell_NotifyIcon. Lo demas (por ejemplo SHAppBarMessage) solo se reenvia.
            if cds.dwData == 1 && !cds.lpData.is_null() && cds.cbData as usize >= 8 + 8 {
                let datos = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                let firma = u32::from_le_bytes([datos[0], datos[1], datos[2], datos[3]]);
                let mensaje = u32::from_le_bytes([datos[4], datos[5], datos[6], datos[7]]);
                if firma == FIRMA {
                    // Se copia lo que vino sobre una estructura en cero (las apps antiguas mandan menos campos).
                    let mut n: Nid32 = std::mem::zeroed();
                    let tam = (datos.len() - 8).min(std::mem::size_of::<Nid32>());
                    std::ptr::copy_nonoverlapping(datos[8..].as_ptr(), &mut n as *mut Nid32 as *mut u8, tam);
                    cambio = atender(mensaje, &n);
                }
            }
            if cambio {
                let _ = PostMessageW(hwnd, WM_CAMBIO, WPARAM(0), LPARAM(0));
            }
            // La respuesta para la app es la de la bandeja de Windows; si no esta, se acepta.
            reenviar(msg, wp, lp).unwrap_or(LRESULT(1))
        }
        WM_CAMBIO => {
            crate::bandeja_cambio();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ENCIMA => {
            encima();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_LIMPIEZA => {
            // Iconos de apps que se cerraron sin quitarlos (por ejemplo, si se colgaron).
            let quitados = ICONOS.with(|v| {
                let Ok(mut v) = v.try_borrow_mut() else { return false };
                let antes = v.len();
                v.retain(|i| {
                    let vivo = IsWindow(HWND(i.hwnd as *mut _)).as_bool();
                    if !vivo {
                        destruir_icono(i.hicon);
                    }
                    vivo
                });
                v.len() != antes
            });
            if quitados {
                crate::bandeja_cambio();
            }
            LRESULT(0)
        }
        // Otros mensajes para la barra de Windows (de apps que le hablan directo): se reenvian.
        m if m >= WM_USER => reenviar(m, wp, lp).unwrap_or(LRESULT(0)),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};

    #[link(name = "user32")]
    extern "system" {
        fn CreateDesktopW(nombre: PCWSTR, disp: *const u16, modo: *const u8, flags: u32, acceso: u32, sa: *const u8) -> isize;
        fn SetThreadDesktop(h: isize) -> i32;
    }

    unsafe extern "system" fn simple(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(h, m, w, l)
    }

    unsafe fn crear(clase: PCWSTR) -> HWND {
        CreateWindowExW(WS_EX_TOOLWINDOW, clase, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap()
    }

    /// ITaskbarList.HrInit, lo que llama WPF al mostrar una ventana con TaskbarItemInfo.
    fn hr_init() -> windows::core::Result<()> {
        unsafe {
            let t: ITaskbarList = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            t.HrInit()
        }
    }

    /// En un escritorio aparte, con una barra de Windows simulada: no toca la sesion del usuario.
    #[test]
    fn barra_de_tareas_disponible_para_otras_apps() {
        std::thread::spawn(|| unsafe {
            let esc = CreateDesktopW(w!("VantelPruebaBandeja"), std::ptr::null(), std::ptr::null(), 0, 0x1000_0000, std::ptr::null());
            assert!(esc != 0 && SetThreadDesktop(esc) != 0);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // La clase real la registra el Explorador en su proceso; aqui se simula con otro modulo.
            let otro = GetModuleHandleW(w!("ole32.dll")).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(simple), hInstance: otro.into(), lpszClassName: CLASE, ..Default::default() };
            assert!(RegisterClassW(&wc) != 0, "{:?}", GetLastError());
            let barra = || {
                let b = CreateWindowExW(WS_EX_TOOLWINDOW, CLASE, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, otro, None).unwrap();
                let botones = crear(w!("STATIC"));
                SetPropW(b, PROP_BARRA, HANDLE(botones.0)).unwrap();
                (b, botones)
            };
            let (b1, t1) = barra();
            iniciar();
            let propia = HWND(ventana() as *mut _);
            assert_eq!(FindWindowW(CLASE, PCWSTR::null()).unwrap(), propia, "la de Vantel queda primera");
            assert_eq!(botones_de(propia), Some(t1));
            hr_init().expect("HrInit con Vantel");

            // Sin la propiedad (como hasta la 2.0.0) falla: comprueba que la prueba detecta el error.
            let _ = RemovePropW(propia, PROP_BARRA);
            assert_eq!(hr_init().unwrap_err().code(), E_NOTIMPL);
            encima();
            hr_init().expect("HrInit tras renovar");

            // Otra barra alternativa sin botones, por delante de la de Windows: no confunde.
            let ajena = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASE, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, otro, None).unwrap();
            assert_eq!(bandeja_windows(propia), Some(b1));
            DestroyWindow(ajena).unwrap();

            // El Explorador se cierra y vuelve con ventanas nuevas.
            let _ = RemovePropW(b1, PROP_BARRA);
            DestroyWindow(b1).unwrap();
            DestroyWindow(t1).unwrap();
            encima();
            assert!(GetPropW(propia, PROP_BARRA).is_invalid());
            let (b2, t2) = barra();
            encima();
            assert_eq!(botones_de(propia), Some(t2));
            hr_init().expect("HrInit tras reiniciar el Explorador");

            detener();
            assert_eq!(FindWindowW(CLASE, PCWSTR::null()).unwrap(), b2);
            hr_init().expect("HrInit sin Vantel");
        })
        .join()
        .unwrap();
    }

    /// Con la sesion real: mantiene la ventana primera SEGUNDOS (VANTEL_SEGUNDOS, 30) para probar otras apps.
    /// cargo test bandeja_en_vivo -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bandeja_en_vivo() {
        let seg = std::env::var("VANTEL_SEGUNDOS").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            iniciar();
            println!("HrInit: {:?}", hr_init());
            let fin = std::time::Instant::now() + std::time::Duration::from_secs(seg);
            let mut m = MSG::default();
            while std::time::Instant::now() < fin {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                encima();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            println!("iconos: {}", iconos().len());
            for i in iconos() {
                println!("  {}", i.tip.replace('\n', " "));
            }
            detener();
            // Cualquier Vantel abierto recupera los iconos que cambiaron mientras tanto.
            let _ = PostMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        }
    }
}

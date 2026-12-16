//! Ventana con la pagina de donde se quiere bajar algo, para los sitios que esconden el archivo detras
//! de un boton. Usa el motor de Edge que trae Windows (WebView2).
//!
//! La persona hace clic en «descargar» dentro de la pagina; la descarga no la hace el navegador: se
//! corta ahi y sus datos (direccion, nombre, permisos) pasan al motor de Vantel. Las ventanas que el
//! sitio trate de abrir (publicidad) no se abren.

use std::cell::RefCell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::{fmt, tr};

/// Lo que se supo de una descarga que empezo en la pagina.
pub struct Captura {
    pub url: String,
    pub nombre: String,
    pub cookies: String,
    pub agente: String,
    pub pagina: String,
}

const CLASE: PCWSTR = w!("Vantel_Descargas_Pagina");
const FRANJA: i32 = 44;

#[derive(Default)]
struct Estado {
    control: Option<ICoreWebView2Controller>,
    aviso: String,
}

thread_local! {
    static E: RefCell<Estado> = RefCell::default();
}

fn texto(f: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut p = PWSTR::null();
    if f(&mut p).is_err() || p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Abre la pagina en su propio hilo. `tomar` recibe cada descarga; `fallo`, por que no se pudo abrir.
pub fn abrir(url: String, tomar: impl Fn(Captura) + Send + 'static, fallo: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = correr(&url, tomar) {
            fallo(format!("{} ({e})", tr("No se pudo abrir la página. Hace falta Microsoft Edge WebView2, que viene con Windows 11.")));
        }
    });
}

/// Lo que se leyo de una pagina sin mostrarla.
pub struct Leido {
    pub texto: String,
    pub cookies: String,
    pub agente: String,
}

/// Carga la pagina sin mostrarla y corre `js` cada medio segundo hasta que `listo` este conforme.
/// `al_empezar` corre antes que los programas de la pagina.
pub fn leer(url: &str, al_empezar: &str, js: &str, listo: impl Fn(&str) -> bool, parar: &dyn Fn() -> bool) -> std::result::Result<Leido, super::motor::Fallo> {
    use super::motor::Fallo;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let fin = std::sync::Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel::<std::result::Result<Leido, String>>();
    let (u, a, j, f) = (url.to_string(), al_empezar.to_string(), js.to_string(), fin.clone());
    let hilo = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = leer_oculta(&u, &a, &j, &tx, &f) {
            let _ = tx.send(Err(format!("{e}")));
        }
    });
    let t0 = std::time::Instant::now();
    let r = loop {
        if parar() {
            break Err(Fallo::Parada);
        }
        if t0.elapsed() > std::time::Duration::from_secs(25) {
            break Err(Fallo::Pagina);
        }
        match rx.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(Ok(l)) if listo(&l.texto) => break Ok(l),
            Ok(Ok(_)) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Err(e)) => {
                crate::config::log(&format!("Descargas: no se pudo leer la página: {e}"));
                break Err(Fallo::Pagina);
            }
            Err(_) => break Err(Fallo::Pagina),
        }
    };
    fin.store(true, Relaxed);
    let _ = hilo.join();
    r
}

unsafe fn leer_oculta(url: &str, al_empezar: &str, js: &str, tx: &std::sync::mpsc::Sender<std::result::Result<Leido, String>>, fin: &std::sync::atomic::AtomicBool) -> Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    let inst = GetModuleHandleW(None).map_err(Error::WindowsError)?;
    // Nunca se muestra: solo existe porque el navegador necesita una ventana.
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 1200, 800, None, None, inst, None).map_err(Error::WindowsError)?;
    let r = (|| -> Result<()> {
        let control = crear_control(h)?;
        let _ = control.SetBounds(RECT { left: 0, top: 0, right: 1200, bottom: 800 });
        let v = control.CoreWebView2().map_err(Error::WindowsError)?;
        let lista = || -> windows::core::Result<(ICoreWebView2_2, String)> {
            asegurar(&v)?;
            let mut ficha = Default::default();
            // Ni ventanas nuevas ni descargas: aqui solo se mira.
            v.add_NewWindowRequested(&NewWindowRequestedEventHandler::create(Box::new(|_, a| a.map_or(Ok(()), |a| a.SetHandled(true)))), &mut ficha)?;
            v.cast::<ICoreWebView2_4>()?.add_DownloadStarting(&DownloadStartingEventHandler::create(Box::new(|_, a| a.map_or(Ok(()), |a| a.SetCancel(true)))), &mut ficha)?;
            // Sin sonido: hay paginas que reproducen solas.
            if let Ok(m) = v.cast::<ICoreWebView2_8>() {
                let _ = m.SetIsMuted(true);
            }
            let agente = v.Settings()?.cast::<ICoreWebView2Settings2>().map(|s| texto(|p| s.UserAgent(p))).unwrap_or_default();
            if al_empezar.is_empty() {
                v.Navigate(&HSTRING::from(url))?;
            } else {
                let (v2, u) = (v.clone(), HSTRING::from(url));
                v.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(al_empezar), &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, _| v2.Navigate(&u))))?;
            }
            Ok((v.cast()?, agente))
        };
        let (v2, agente) = lista().map_err(Error::WindowsError)?;
        let mut m = MSG::default();
        let mut ultimo = std::time::Instant::now();
        while !fin.load(Relaxed) {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if ultimo.elapsed() > std::time::Duration::from_millis(500) {
                ultimo = std::time::Instant::now();
                let (tx, v2, u, agente) = (tx.clone(), v2.clone(), HSTRING::from(url), agente.clone());
                let _ = v.ExecuteScript(
                    &HSTRING::from(js),
                    &ExecuteScriptCompletedHandler::create(Box::new(move |_, r| {
                        let t: String = serde_json::from_str(&r.to_string()).unwrap_or_default();
                        if t.is_empty() {
                            return Ok(());
                        }
                        v2.CookieManager()?.GetCookies(
                            &u,
                            &GetCookiesCompletedHandler::create(Box::new(move |_, l| {
                                let _ = tx.send(Ok(Leido { texto: t.clone(), cookies: cookies(l)?, agente: agente.clone() }));
                                Ok(())
                            })),
                        )
                    })),
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let _ = control.Close();
        Ok(())
    })();
    let _ = DestroyWindow(h);
    r
}

/// «a=1; b=2»
unsafe fn cookies(l: Option<ICoreWebView2CookieList>) -> windows::core::Result<String> {
    let mut v = Vec::new();
    if let Some(l) = l {
        let mut n = 0;
        l.Count(&mut n)?;
        for i in 0..n {
            let c = l.GetValueAtIndex(i)?;
            v.push(format!("{}={}", texto(|p| c.Name(p)), texto(|p| c.Value(p))));
        }
    }
    Ok(v.join("; "))
}

unsafe fn asegurar(v: &ICoreWebView2) -> windows::core::Result<()> {
    let s = v.Settings()?;
    s.SetAreDevToolsEnabled(false)?;
    s.SetAreHostObjectsAllowed(false)?;
    s.SetIsWebMessageEnabled(false)
}

unsafe fn correr(url: &str, tomar: impl Fn(Captura) + 'static) -> Result<()> {
    let inst = GetModuleHandleW(None).map_err(Error::WindowsError)?;
    let c = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hIcon: LoadIconW(inst, PCWSTR(8 as *const u16)).unwrap_or_default(), lpszClassName: CLASE, ..Default::default() };
    RegisterClassExW(&c);
    let h = CreateWindowExW(WINDOW_EX_STYLE(0), CLASE, &HSTRING::from(tr("Elige qué descargar")), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1100, 760, None, None, inst, None).map_err(Error::WindowsError)?;
    let (oscuro, negro) = (1i32, 0x0014_1414u32);
    for (k, v) in [(20, &oscuro as *const _ as *const _), (35, &negro as *const _ as *const _)] {
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(k), v, 4);
    }
    crate::asociaciones::nombrar_ventana(h);
    E.with(|e| e.borrow_mut().aviso = tr("Haz clic en el botón de descarga de la página: el archivo pasa a Vantel.").into());
    let _ = ShowWindow(h, SW_SHOW);
    let _ = SetForegroundWindow(h);
    let r = preparar(h, url, tomar);
    if r.is_err() {
        let _ = DestroyWindow(h);
        return r;
    }
    #[cfg(test)]
    for (i, t) in [(1, 8_000), (2, 11_000), (99, 18_000)] {
        SetTimer(h, i, t, None);
    }
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    E.with(|e| {
        if let Some(c) = e.borrow_mut().control.take() {
            let _ = c.Close();
        }
    });
    Ok(())
}

unsafe fn preparar(h: HWND, url: &str, tomar: impl Fn(Captura) + 'static) -> Result<()> {
    let control = crear_control(h)?;
    enlazar(h, &control, url, Rc::new(tomar)).map_err(Error::WindowsError)?;
    E.with(|e| e.borrow_mut().control = Some(control));
    acomodar(h);
    Ok(())
}

unsafe fn crear_control(h: HWND) -> Result<ICoreWebView2Controller> {
    // Perfil aparte del Edge de la persona: aqui no estan sus sesiones ni sus claves.
    let datos = HSTRING::from(crate::config::carpeta().join("navegador").as_os_str());
    let (tx, rx) = std::sync::mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |f| CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), PCWSTR(datos.as_ptr()), None, &f).map_err(Error::WindowsError)),
        Box::new(move |r, e| {
            r?;
            let _ = tx.send(e);
            Ok(())
        }),
    )?;
    let entorno = rx.recv().ok().flatten().ok_or(Error::WindowsError(E_POINTER.into()))?;
    let (tx, rx) = std::sync::mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |f| entorno.CreateCoreWebView2Controller(h, &f).map_err(Error::WindowsError)),
        Box::new(move |r, c| {
            r?;
            let _ = tx.send(c);
            Ok(())
        }),
    )?;
    rx.recv().ok().flatten().ok_or(Error::WindowsError(E_POINTER.into()))
}

unsafe fn enlazar(h: HWND, control: &ICoreWebView2Controller, url: &str, tomar: Rc<dyn Fn(Captura)>) -> windows::core::Result<()> {
    let v = control.CoreWebView2()?;
    asegurar(&v)?;
    let s = v.Settings()?;
    s.SetIsStatusBarEnabled(true)?;
    let mut ficha = Default::default();
    // Un boton de descarga suele abrir otra pestaña: se sigue aqui mismo si es del mismo sitio.
    let aqui = v.clone();
    v.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(move |_, a| {
            let Some(a) = a else { return Ok(()) };
            a.SetHandled(true)?;
            let mut pedido = BOOL(0);
            a.IsUserInitiated(&mut pedido)?;
            let u = texto(|p| a.Uri(p));
            let esta = texto(|p| aqui.Source(p));
            if pedido.as_bool() && sitio(&u) == sitio(&esta) {
                aqui.Navigate(&HSTRING::from(u))?;
            }
            Ok(())
        })),
        &mut ficha,
    )?;
    let (v2, v4): (ICoreWebView2_2, ICoreWebView2_4) = (v.cast()?, v.cast()?);
    let agente = s.cast::<ICoreWebView2Settings2>().map(|s| texto(|p| s.UserAgent(p))).unwrap_or_default();
    let pagina = v.clone();
    v4.add_DownloadStarting(
        &DownloadStartingEventHandler::create(Box::new(move |_, a| {
            let Some(a) = a else { return Ok(()) };
            let u = texto(|p| a.DownloadOperation()?.Uri(p));
            let ruta = texto(|p| a.ResultFilePath(p));
            let nombre = ruta.rsplit(['\\', '/']).next().unwrap_or("").to_string();
            if !super::nombres::es_enlace(&u) {
                // El archivo lo armo la misma pagina (blob): solo el navegador lo tiene.
                avisar(h, fmt("«{}» lo baja esta misma ventana: no la cierres hasta que termine.", &[&nombre]));
                return Ok(());
            }
            a.SetCancel(true)?;
            let (tomar, agente, pagina) = (tomar.clone(), agente.clone(), texto(|p| pagina.Source(p)));
            let (u2, n2) = (u.clone(), nombre.clone());
            v2.CookieManager()?.GetCookies(
                &HSTRING::from(&u),
                &GetCookiesCompletedHandler::create(Box::new(move |_, l| {
                    tomar(Captura { url: u2.clone(), nombre: n2.clone(), cookies: cookies(l)?, agente: agente.clone(), pagina: pagina.clone() });
                    avisar(h, fmt("«{}» ya va en la lista de descargas. Puedes elegir otro o cerrar esta ventana.", &[&n2]));
                    Ok(())
                })),
            )
        })),
        &mut ficha,
    )?;
    v.Navigate(&HSTRING::from(url))
}

/// El sitio de una direccion, sin el subdominio («store3.gofile.io» y «gofile.io» son el mismo).
fn sitio(u: &str) -> String {
    let host = u.split_once("://").map(|x| x.1).unwrap_or("").split(['/', '?', '#', ':']).next().unwrap_or("").to_lowercase();
    let p: Vec<&str> = host.rsplit('.').take(2).collect();
    p.into_iter().rev().collect::<Vec<_>>().join(".")
}

fn avisar(h: HWND, t: String) {
    E.with(|e| e.borrow_mut().aviso = t);
    unsafe {
        let _ = InvalidateRect(h, None, true);
    }
}

fn franja(h: HWND) -> i32 {
    FRANJA * unsafe { GetDpiForWindow(h) }.max(96) as i32 / 96
}

fn acomodar(h: HWND) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
        r.top = franja(h).min(r.bottom);
        E.with(|e| {
            if let Some(c) = &e.borrow().control {
                let _ = c.SetBounds(r);
            }
        });
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_SIZE => {
            acomodar(h);
            let _ = InvalidateRect(h, None, true);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let t = crate::tema::t();
            let col = |c: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F| COLORREF((c.r * 255.0) as u32 | ((c.g * 255.0) as u32) << 8 | ((c.b * 255.0) as u32) << 16);
            let b = CreateSolidBrush(col(t.panel_arriba));
            FillRect(dc, &r, b);
            let _ = DeleteObject(b);
            r.bottom = franja(h);
            r.left += r.bottom / 3;
            let f = CreateFontW(-franja(h) / 3, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI"));
            let antes = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, col(t.texto));
            let mut s: Vec<u16> = E.with(|e| e.borrow().aviso.encode_utf16().collect());
            DrawTextW(dc, &mut s, &mut r, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
            SelectObject(dc, antes);
            let _ = DeleteObject(f);
            let _ = EndPaint(h, &p);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        #[cfg(test)]
        WM_TIMER => {
            let _ = KillTimer(h, wp.0);
            if wp.0 == 99 {
                let _ = DestroyWindow(h);
                return LRESULT(0);
            }
            let js = std::env::var(if wp.0 == 1 { "VANTEL_JS" } else { "VANTEL_JS2" }).unwrap_or_default();
            let c = E.with(|e| e.borrow().control.clone());
            if let Some(v) = c.and_then(|c| c.CoreWebView2().ok()) {
                let _ = v.ExecuteScript(&HSTRING::from(js), &ExecuteScriptCompletedHandler::create(Box::new(|_, r| {
                    println!("JS: {r}");
                    Ok(())
                })));
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

#[cfg(test)]
mod pruebas {
    /// VANTEL_PAGINA=<enlace> VANTEL_JS=<que hacer en la pagina> cargo test pagina_de_verdad -- --ignored --nocapture
    #[test]
    #[ignore = "abre una ventana y necesita internet"]
    fn pagina_de_verdad() {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx2 = tx.clone();
        super::abrir(std::env::var("VANTEL_PAGINA").unwrap(), move |c| drop(tx.send(Ok(c))), move |e| drop(tx2.send(Err(e))));
        match rx.recv_timeout(std::time::Duration::from_secs(40)) {
            Ok(Ok(c)) => {
                println!("captura: {} «{}» cookies {} agente {}", c.url, c.nombre, c.cookies.len(), c.agente.len());
                let d = std::env::temp_dir().join(format!("vantel-pag-{}", std::process::id()));
                std::fs::create_dir_all(&d).unwrap();
                let m = super::super::motor::Motor::abrir(d.join("l.json"));
                m.poner_opciones(super::super::motor::Opciones { carpeta: d.clone(), ..Default::default() });
                m.agregar_captura(c);
                for _ in 0..40 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let t = m.lista()[0].clone();
                    let x = t.datos();
                    println!("{:?} «{}» {}/{} {}", x.estado, x.nombre, x.bajado, x.total, x.error);
                    if x.bajado > 1_000_000 || !matches!(x.estado, super::super::motor::Estado::Bajando | super::super::motor::Estado::EnCola) {
                        break;
                    }
                }
                m.cerrar();
                let _ = std::fs::remove_dir_all(&d);
            }
            Ok(Err(e)) => panic!("{e}"),
            Err(_) => println!("no hubo descarga"),
        }
    }

    #[test]
    fn mismo_sitio() {
        assert_eq!(super::sitio("https://store3.gofile.io/a?b"), super::sitio("https://gofile.io/d/x"));
        assert_ne!(super::sitio("https://anuncios.com/x"), super::sitio("https://gofile.io/"));
    }
}

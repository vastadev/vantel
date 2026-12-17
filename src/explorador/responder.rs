//! Le responde a Windows cuando otro programa pide «Mostrar en la carpeta».
//!
//! `SHOpenFolderAndSelectItems` abre la carpeta con el programa registrado y espera a que esa
//! ventana se anuncie en `IShellWindows` para decirle que archivo marcar. Sin respuesta, el programa
//! que lo pidio queda bloqueado unos 20 segundos. El metodo es el del lanzador de Files
//! (files-community/Files, licencia MIT), reescrito para Vantel: aqui la ventana se abre de
//! inmediato y lo que hay que marcar llega despues, como mensaje.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::Duration;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{IOleWindow_Impl, OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::InitVariantFromBuffer;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Hay que marcar un archivo: `lparam` es un `Box<String>` con su nombre.
pub const WM_MARCAR: u32 = WM_APP + 47;
/// Cuanto se queda anunciada la ventana. Quien pide «Mostrar en la carpeta» responde enseguida.
const PLAZO: Duration = Duration::from_secs(15);

/// El hilo que anuncia la ventana, para retirarla al cerrar.
static ANUNCIO: Mutex<Option<(u32, Receiver<()>)>> = Mutex::new(None);

#[implement(IWebBrowserApp, IServiceProvider, IShellView)]
struct Respuesta {
    ventana: isize,
    carpeta: *mut ITEMIDLIST,
}

/// Anuncia la ventana como la que abrio `carpeta` (en un hilo aparte, por un rato).
pub fn anunciar(ventana: HWND, carpeta: &Path) {
    let (h, carpeta) = (ventana.0 as isize, carpeta.to_path_buf());
    let (listo, espera) = channel();
    let (tx, rx) = channel::<()>();
    std::thread::spawn(move || unsafe {
        // Se suelta al terminar el hilo: asi `retirar` sabe que ya no queda nada anunciado.
        let _fin = tx;
        // Crea la cola de mensajes antes de que alguien le escriba.
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
        let _ = listo.send(GetCurrentThreadId());
        if OleInitialize(None).is_ok() {
            if let Err(e) = atender(h, carpeta) {
                crate::config::log(&format!("Explorador: no se pudo anunciar la carpeta ({e})."));
            }
            OleUninitialize();
        }
    });
    if let (Ok(hilo), Ok(mut a)) = (espera.recv(), ANUNCIO.lock()) {
        *a = Some((hilo, rx));
    }
}

/// Al cerrar la ventana. Si el proceso terminara anunciado, Windows creeria que la carpeta se esta
/// abriendo todavia, y el siguiente «Mostrar en la carpeta» en ella volveria a bloquearse.
pub fn retirar() {
    if let Some((hilo, rx)) = ANUNCIO.lock().ok().and_then(|mut a| a.take()) {
        unsafe {
            let _ = PostThreadMessageW(hilo, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

unsafe fn atender(h: isize, carpeta: PathBuf) -> Result<()> {
    let mut pidl = std::ptr::null_mut();
    SHParseDisplayName(&HSTRING::from(carpeta.as_os_str()), None, &mut pidl, 0, None)?;
    let r = registrar(h, pidl);
    CoTaskMemFree(Some(pidl as *const _));
    r
}

unsafe fn registrar(h: isize, pidl: *mut ITEMIDLIST) -> Result<()> {
    let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    let donde = InitVariantFromBuffer(pidl as *const _, ILGetSize(Some(pidl)))?;
    let app: IWebBrowserApp = Respuesta { ventana: h, carpeta: pidl }.into();
    let disp: IDispatch = app.cast()?;
    // Windows une la pendiente con la ventana por el hilo dueño de la ventana, no por este.
    let hilo = GetWindowThreadProcessId(HWND(h as *mut _), None);
    let pendiente = sw.RegisterPending(hilo as i32, &donde, &VARIANT::default(), SWC_BROWSER)?;
    let galleta = sw.Register(&disp, h as i32, SWC_BROWSER);
    if let Ok(g) = galleta {
        if sw.OnNavigate(g, &donde).is_ok() {
            let t = SetTimer(None, 0, PLAZO.as_millis() as u32, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_TIMER && m.hwnd.is_invalid() && m.wParam.0 == t {
                    break;
                }
                DispatchMessageW(&m);
            }
            let _ = KillTimer(None, t);
        }
        let _ = sw.Revoke(g);
    }
    // Al registrarse, la pendiente puede quedar con la misma galleta.
    if galleta.as_ref().map_or(true, |g| *g != pendiente) {
        let _ = sw.Revoke(pendiente);
    }
    // Nadie puede seguir usando la carpeta cuando se libere.
    let _ = CoDisconnectObject(&disp, 0);
    galleta.map(|_| ())
}

fn no<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

impl IShellView_Impl for Respuesta_Impl {
    /// Lo unico que importa: que archivo marcar.
    fn SelectItem(&self, pidl: *const ITEMIDLIST, que: u32) -> Result<()> {
        if pidl.is_null() || que & (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32 == 0 {
            return Ok(());
        }
        unsafe {
            let todo = ILCombine(Some(self.carpeta), Some(pidl));
            let it: Result<IShellItem> = SHCreateItemFromIDList(todo);
            ILFree(Some(todo));
            let p = it?.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?;
            let nombre = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            let caja = Box::into_raw(Box::new(nombre));
            if PostMessageW(HWND(self.ventana as *mut _), WM_MARCAR, WPARAM(0), LPARAM(caja as isize)).is_err() {
                drop(Box::from_raw(caja));
            }
        }
        Ok(())
    }
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        E_NOTIMPL
    }
    fn EnableModeless(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn UIActivate(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn CreateViewWindow(&self, _: Option<&IShellView>, _: *const FOLDERSETTINGS, _: Option<&IShellBrowser>, _: *const RECT) -> Result<HWND> {
        no()
    }
    fn DestroyViewWindow(&self) -> Result<()> {
        Ok(())
    }
    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }
    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Result<()> {
        no()
    }
    fn SaveViewState(&self) -> Result<()> {
        Ok(())
    }
    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut core::ffi::c_void) -> Result<()> {
        Err(E_NOINTERFACE.into())
    }
}

impl IOleWindow_Impl for Respuesta_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(HWND(self.ventana as *mut _))
    }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        no()
    }
}

impl IServiceProvider_Impl for Respuesta_Impl {
    fn QueryService(&self, _: *const GUID, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> Result<()> {
        unsafe { IUnknownImpl::QueryInterface(self, riid, ppv).ok() }
    }
}

impl IDispatch_Impl for Respuesta_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
        no()
    }
    fn GetIDsOfNames(&self, _: *const GUID, _: *const PCWSTR, _: u32, _: u32, _: *mut i32) -> Result<()> {
        Err(DISP_E_UNKNOWNNAME.into())
    }
    fn Invoke(&self, _: i32, _: *const GUID, _: u32, _: DISPATCH_FLAGS, _: *const DISPPARAMS, _: *mut VARIANT, _: *mut EXCEPINFO, _: *mut u32) -> Result<()> {
        Err(DISP_E_MEMBERNOTFOUND.into())
    }
}

// El resto de la interfaz de navegador no se usa: solo hay que existir con la forma que Windows
// espera.
impl IWebBrowser_Impl for Respuesta_Impl {
    fn Application(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
    fn Parent(&self) -> Result<IDispatch> {
        self.Application()
    }
    fn Container(&self) -> Result<IDispatch> {
        self.Application()
    }
    fn Document(&self) -> Result<IDispatch> {
        self.Application()
    }
    fn GoBack(&self) -> Result<()> {
        no()
    }
    fn GoForward(&self) -> Result<()> {
        no()
    }
    fn GoHome(&self) -> Result<()> {
        no()
    }
    fn GoSearch(&self) -> Result<()> {
        no()
    }
    fn Navigate(&self, _: &BSTR, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT, _: *const VARIANT) -> Result<()> {
        no()
    }
    fn Refresh(&self) -> Result<()> {
        Ok(())
    }
    fn Refresh2(&self, _: *const VARIANT) -> Result<()> {
        Ok(())
    }
    fn Stop(&self) -> Result<()> {
        Ok(())
    }
    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn Type(&self) -> Result<BSTR> {
        Ok("Vantel".into())
    }
    fn Left(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetLeft(&self, _: i32) -> Result<()> {
        no()
    }
    fn Top(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetTop(&self, _: i32) -> Result<()> {
        no()
    }
    fn Width(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetWidth(&self, _: i32) -> Result<()> {
        no()
    }
    fn Height(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetHeight(&self, _: i32) -> Result<()> {
        no()
    }
    fn LocationName(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }
    fn LocationURL(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }
    fn Busy(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
}

impl IWebBrowserApp_Impl for Respuesta_Impl {
    fn Quit(&self) -> Result<()> {
        unsafe { PostMessageW(HWND(self.ventana as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0)) }
    }
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.ventana))
    }
    fn FullName(&self) -> Result<BSTR> {
        Ok(std::env::current_exe().unwrap_or_default().to_string_lossy().as_ref().into())
    }
    fn Path(&self) -> Result<BSTR> {
        self.FullName()
    }
    fn Name(&self) -> Result<BSTR> {
        self.Type()
    }
    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Result<()> {
        Ok(())
    }
    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Result<()> {
        no()
    }
    fn GetProperty(&self, _: &BSTR) -> Result<VARIANT> {
        no()
    }
    fn Visible(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn SetVisible(&self, _: VARIANT_BOOL) -> Result<()> {
        no()
    }
    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Result<()> {
        no()
    }
    fn StatusText(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }
    fn SetStatusText(&self, _: &BSTR) -> Result<()> {
        no()
    }
    fn ToolBar(&self) -> Result<i32> {
        Ok(0)
    }
    fn SetToolBar(&self, _: i32) -> Result<()> {
        no()
    }
    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Result<()> {
        no()
    }
    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Result<()> {
        no()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// «Mostrar en la carpeta» de verdad: cargo test responde_a_windows -- --ignored
    #[test]
    #[ignore]
    fn responde_a_windows() {
        unsafe {
            OleInitialize(None).unwrap();
            let dir = std::env::temp_dir().join(format!("vantel-responder-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let archivo = dir.join("marcar ésta.txt");
            std::fs::write(&archivo, "").unwrap();
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("prueba"), WS_POPUP, 0, 0, 1, 1, None, None, None, None).unwrap();
            anunciar(h, &dir);
            std::thread::sleep(Duration::from_millis(1000));
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                OleInitialize(None).unwrap();
                let mut pidl = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(archivo.as_os_str()), None, &mut pidl, 0, None).unwrap();
                let t = std::time::Instant::now();
                let r = SHOpenFolderAndSelectItems(pidl, None, 0);
                tx.send((r, t.elapsed())).unwrap();
            });
            let fin = std::time::Instant::now() + Duration::from_secs(25);
            let (mut nombre, mut res) = (None, None);
            while std::time::Instant::now() < fin && (nombre.is_none() || res.is_none()) {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_MARCAR {
                        nombre = Some(*Box::from_raw(m.lParam.0 as *mut String));
                    }
                    DispatchMessageW(&m);
                }
                res = res.or(rx.try_recv().ok());
                std::thread::sleep(Duration::from_millis(5));
            }
            let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
            let con = sw.Count().unwrap();
            retirar();
            assert!(sw.Count().unwrap() < con, "quedó anunciada");
            let _ = std::fs::remove_dir_all(&dir);
            let (r, t) = res.expect("no respondió");
            println!("{r:?} en {t:?}, marcar {nombre:?}");
            r.unwrap();
            assert!(t < Duration::from_secs(3));
            assert_eq!(nombre.as_deref(), Some("marcar ésta.txt"));
        }
    }
}

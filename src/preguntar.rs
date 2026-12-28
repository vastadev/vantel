//! Una pregunta corta con un campo de texto (renombrar, un tamano, una direccion), con los colores del tema.

use std::cell::RefCell;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;

struct P {
    campo: HWND,
    respuesta: Option<String>,
    fondo: HBRUSH,
    caja: HBRUSH,
    c: [COLORREF; 3],
}

thread_local! {
    static E: RefCell<Option<P>> = const { RefCell::new(None) };
}

fn gdi(c: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F) -> COLORREF {
    let k = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
    COLORREF(k(c.r) | k(c.g) << 8 | k(c.b) << 16)
}

/// `elegido`: cuantas letras del comienzo quedan elegidas (todo, si es None). None si se arrepintio.
pub fn texto(duenio: HWND, titulo: &str, pregunta: &str, valor: &str, elegido: Option<usize>) -> Option<String> {
    unsafe {
        let s = (windows::Win32::UI::HiDpi::GetDpiForWindow(duenio).max(96)) as f32 / 96.0 * crate::aspecto::escala();
        let px = |v: f32| (v * s) as i32;
        let hinst = GetModuleHandleW(None).ok()?;
        let clase = w!("VantelPregunta");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let t = crate::tema::t();
        let fondo = crate::tema::lleno(t.panel_arriba);
        let mezcla = |a: f32| windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: fondo.r + (t.texto.r - fondo.r) * a, g: fondo.g + (t.texto.g - fondo.g) * a, b: fondo.b + (t.texto.b - fondo.b) * a, a: 1.0 };
        let c = [gdi(fondo), gdi(mezcla(0.08)), gdi(mezcla(0.95))];
        let (an, al) = (px(420.0), px(150.0));
        let mut r = RECT::default();
        let _ = GetWindowRect(duenio, &mut r);
        let (mut x, mut y) = ((r.left + r.right - an) / 2, (r.top + r.bottom - al) / 2);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromWindow(duenio, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            x = x.clamp(mi.rcWork.left, (mi.rcWork.right - an).max(mi.rcWork.left));
            y = y.clamp(mi.rcWork.top, (mi.rcWork.bottom - al).max(mi.rcWork.top));
        }
        let h = CreateWindowExW(WS_EX_DLGMODALFRAME, clase, &HSTRING::from(titulo), WS_POPUP | WS_CAPTION | WS_SYSMENU, x, y, an, al, duenio, None, hinst, None).ok()?;
        crate::visor::pintar_marco(h);
        let mut cr = RECT::default();
        let _ = GetClientRect(h, &mut cr);
        let letra = CreateFontW(-px(13.5), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI"));
        let hijo = |cl: PCWSTR, t: &str, e: u32, x: i32, y: i32, w: i32, hh: i32, id: isize| {
            let k = CreateWindowExW(WINDOW_EX_STYLE(0), cl, &HSTRING::from(t), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(e), x, y, w, hh, h, HMENU(id as *mut _), hinst, None).unwrap_or_default();
            SendMessageW(k, WM_SETFONT, WPARAM(letra.0 as usize), LPARAM(1));
            k
        };
        let m = px(16.0);
        hijo(w!("STATIC"), pregunta, 0, m, px(12.0), cr.right - m * 2, px(20.0), 0);
        let campo = hijo(w!("EDIT"), valor, (ES_AUTOHSCROLL | WS_TABSTOP.0 as i32) as u32, m, px(38.0), cr.right - m * 2, px(24.0), 10);
        let bw = px(100.0);
        hijo(w!("BUTTON"), crate::i18n::tr("Aceptar"), BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0, cr.right - m - bw * 2 - px(8.0), cr.bottom - px(40.0), bw, px(28.0), 1);
        hijo(w!("BUTTON"), crate::i18n::tr("Cancelar"), WS_TABSTOP.0, cr.right - m - bw, cr.bottom - px(40.0), bw, px(28.0), 2);
        E.with(|e| *e.borrow_mut() = Some(P { campo, respuesta: None, fondo: CreateSolidBrush(c[0]), caja: CreateSolidBrush(c[1]), c }));
        let hasta = elegido.map_or(-1, |n| valor.chars().take(n).map(|c| c.len_utf16()).sum::<usize>() as isize);
        // 0x00B1: EM_SETSEL.
        SendMessageW(campo, 0x00B1, WPARAM(0), LPARAM(hasta));
        let _ = EnableWindow(duenio, false);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetFocus(campo);
        let mut msg = MSG::default();
        while IsWindow(h).as_bool() && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_KEYDOWN && (msg.hwnd == h || IsChild(h, msg.hwnd).as_bool()) {
                match msg.wParam.0 as u16 {
                    k if k == VK_RETURN.0 => {
                        SendMessageW(h, WM_COMMAND, WPARAM(1), LPARAM(0));
                        continue;
                    }
                    k if k == VK_ESCAPE.0 => {
                        SendMessageW(h, WM_COMMAND, WPARAM(2), LPARAM(0));
                        continue;
                    }
                    _ => {}
                }
            }
            if !IsDialogMessageW(h, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Se cerro el programa con la pregunta abierta: que el bucle de afuera tambien se entere.
        if msg.message == WM_QUIT {
            PostQuitMessage(msg.wParam.0 as i32);
        }
        let _ = DeleteObject(letra);
        let p = E.with(|e| e.borrow_mut().take())?;
        let _ = DeleteObject(p.fondo);
        let _ = DeleteObject(p.caja);
        p.respuesta
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let ok = E.with(|e| e.borrow().as_ref().map(|p| FillRect(HDC(wp.0 as *mut _), &r, p.fondo)));
            return LRESULT(ok.is_some() as isize);
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
            let r = E.with(|e| {
                e.borrow().as_ref().map(|p| {
                    let edit = msg == WM_CTLCOLOREDIT;
                    SetTextColor(HDC(wp.0 as *mut _), p.c[2]);
                    SetBkColor(HDC(wp.0 as *mut _), p.c[edit as usize]);
                    if edit { p.caja } else { p.fondo }
                })
            });
            if let Some(b) = r {
                return LRESULT(b.0 as isize);
            }
        }
        WM_COMMAND if (wp.0 & 0xFFFF) == 1 || (wp.0 & 0xFFFF) == 2 => {
            if wp.0 & 0xFFFF == 1 {
                let campo = E.with(|e| e.borrow().as_ref().map(|p| p.campo)).unwrap_or_default();
                let mut b = vec![0u16; GetWindowTextLengthW(campo) as usize + 1];
                let n = GetWindowTextW(campo, &mut b) as usize;
                E.with(|e| {
                    if let Some(p) = e.borrow_mut().as_mut() {
                        p.respuesta = Some(String::from_utf16_lossy(&b[..n]));
                    }
                });
            }
            let _ = SendMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        WM_CLOSE => {
            // Primero se habilita la de atras: si no, Windows le da el foco a otro programa.
            if let Ok(d) = GetWindow(h, GW_OWNER) {
                let _ = EnableWindow(d, true);
            }
            let _ = DestroyWindow(h);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

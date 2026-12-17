//! Lista de atajos de teclado (idea de la «cheatsheet» de end-4): una hoja en pantalla con todos
//! los atajos de Vantel y los de Windows que vale la pena saber. Se abre con la combinacion
//! elegida en Ajustes (de fabrica Windows + ⇧ Shift + K, que Windows no usa) y se cierra con
//! cualquier tecla o clic.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ABIERTA: AtomicBool = AtomicBool::new(false);

/// Combinaciones que se pueden elegir: (clave, texto visible).
pub const OPCIONES: [(&str, &str); 3] = [("ctrl_alt_k", "Ctrl + Alt + K"), ("win_f1", "Windows + F1"), ("ninguno", "Ninguna")];

/// Combinaciones para el buscador flotante: (clave, texto visible, modificadores, tecla).
pub const BUSCADOR: [(&str, &str, HOT_KEY_MODIFIERS, VIRTUAL_KEY); 6] = [
    ("alt_espacio", "Alt + Espacio", MOD_ALT, VK_SPACE),
    ("ctrl_espacio", "Ctrl + Espacio", MOD_CONTROL, VK_SPACE),
    ("ctrl_shift_espacio", "Ctrl + Shift + Espacio", HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0), VK_SPACE),
    ("ctrl_alt_espacio", "Ctrl + Alt + Espacio", HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0), VK_SPACE),
    ("alt_shift_espacio", "Alt + Shift + Espacio", HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0), VK_SPACE),
    ("ninguno", "Ninguna", HOT_KEY_MODIFIERS(0), VIRTUAL_KEY(0)),
];

/// La que esta puesta (lugar en `BUSCADOR`): la lista de atajos se pide desde otros hilos.
pub static BUSCADOR_PUESTO: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// La combinacion elegida (una clave desconocida cuenta como la de fabrica).
pub fn buscador(eleccion: &str) -> &'static (&'static str, &'static str, HOT_KEY_MODIFIERS, VIRTUAL_KEY) {
    BUSCADOR.iter().find(|b| b.0 == eleccion).unwrap_or(&BUSCADOR[0])
}

/// ¿La tecla `vk` (recien apretada) con los modificadores actuales es la combinacion elegida?
pub fn coincide(eleccion: &str, vk: u32, win: bool, shift: bool, ctrl: bool, alt: bool) -> bool {
    match eleccion {
        "ctrl_alt_k" => !win && ctrl && alt && !shift && vk == 'K' as u32,
        "win_f1" => win && !shift && !ctrl && !alt && vk == VK_F1.0 as u32,
        _ => false,
    }
}

pub fn texto_combinacion(eleccion: &str) -> &'static str {
    OPCIONES.iter().find(|o| o.0 == eleccion).map(|o| o.1).unwrap_or("Ctrl + Alt + K")
}

fn grupos() -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let tr = crate::i18n::tr;
    let lista = crate::menu_inicio::atajo_lista().to_string();
    vec![
        (
            "Vantel",
            vec![
                (tr(BUSCADOR[BUSCADOR_PUESTO.load(Ordering::Relaxed)].1).into(), tr("Buscador de apps y archivos")),
                ("Windows".into(), tr("Menú Inicio de Vantel")),
                ("Windows + ⇧ Shift + S".into(), tr("Recorte de pantalla")),
                ("Imp Pant".into(), tr("Recorte de pantalla")),
                (texto_combinacion(&lista).into(), tr("Esta lista de atajos")),
                ("Ctrl + Alt + B".into(), tr("Traer la barra al frente")),
            ],
        ),
        (
            crate::i18n::tr("Recorte"),
            vec![
                (tr("Arrastrar").into(), tr("Elegir una zona")),
                (tr("Clic").into(), tr("Tomar la ventana bajo el mouse")),
                ("F".into(), tr("Pantalla entera")),
                ("1 – 5".into(), tr("Mover, lápiz, rectángulo, flecha, marcador")),
                ("Enter".into(), tr("Copiar (y guardar)")),
                ("Ctrl + S".into(), tr("Guardar y mostrar el archivo")),
                ("Ctrl + T".into(), tr("Copiar el texto de la imagen")),
                ("Ctrl + P".into(), tr("Fijar encima de todo")),
                ("Ctrl + Z".into(), tr("Deshacer")),
                ("Esc".into(), tr("Salir")),
            ],
        ),
        (
            "Windows",
            vec![
                ("Windows + Ctrl + D".into(), tr("Escritorio nuevo")),
                ("Windows + Ctrl + ← →".into(), tr("Cambiar de escritorio")),
                ("Windows + Ctrl + F4".into(), tr("Cerrar el escritorio")),
                ("Windows + Tab".into(), tr("Todas las ventanas")),
                ("Windows + V".into(), tr("Historial del portapapeles")),
                ("Windows + .".into(), tr("Emojis y símbolos")),
                ("Windows + E".into(), tr("Explorador de archivos")),
                ("Windows + L".into(), tr("Bloquear")),
                ("Windows + D".into(), tr("Mostrar el escritorio")),
                ("Windows + ← → ↑".into(), tr("Acomodar la ventana")),
                ("Windows + ⇧ Shift + ← →".into(), tr("Ventana al otro monitor")),
                ("Alt + Tab".into(), tr("Cambiar de ventana")),
            ],
        ),
    ]
}

/// Abre la hoja (o la cierra si ya estaba abierta).
pub fn abrir() {
    if ABIERTA.swap(true, Ordering::SeqCst) {
        return;
    }
    let datos = grupos();
    std::thread::spawn(move || {
        unsafe { hilo(datos) };
        ABIERTA.store(false, Ordering::SeqCst);
    });
}

thread_local! {
    static DATOS: std::cell::RefCell<Vec<(&'static str, Vec<(String, &'static str)>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

unsafe fn hilo(datos: Vec<(&'static str, Vec<(String, &'static str)>)>) {
    DATOS.with(|d| *d.borrow_mut() = datos);
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let hm = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(hm, &mut mi);
    let m = mi.rcMonitor;
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let clase = w!("VantelAtajos");
    let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, clase, w!("Atajos de Vantel"), WS_POPUP, m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, hinst, None) else { return };
    // Velo oscuro: la ventana entera semitransparente, con la hoja dibujada encima.
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 242, LWA_ALPHA);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe fn fuente(tam: f32, peso: i32) -> HFONT {
    CreateFontW(-(tam as i32), 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI Variable Text"))
}

unsafe fn texto(dc: HDC, t: &str, mut r: RECT, color: COLORREF, f: HFONT, fl: DRAW_TEXT_FORMAT) {
    let vf = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT);
    let mut w: Vec<u16> = t.encode_utf16().collect();
    DrawTextW(dc, &mut w, &mut r, fl | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
    SelectObject(dc, vf);
}

unsafe fn caja(dc: HDC, r: RECT, radio: i32, fondo: COLORREF) {
    let b = CreateSolidBrush(fondo);
    let p = CreatePen(PS_NULL, 0, COLORREF(0));
    let vb = SelectObject(dc, b);
    let vp = SelectObject(dc, p);
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radio, radio);
    SelectObject(dc, vb);
    SelectObject(dc, vp);
    let _ = DeleteObject(b);
    let _ = DeleteObject(p);
}

unsafe fn pintar(hwnd: HWND, hdc: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let (w, h) = (rc.right, rc.bottom);
    let s = GetDpiForWindow(hwnd) as f32 / 96.0;
    let px = |v: f32| (v * s) as i32;
    let dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let viejo = SelectObject(dc, bmp);
    caja(dc, rect(-10, -10, w + 10, h + 10), 0, COLORREF(0x00080808));
    let titulo = fuente(30.0 * s, 700);
    let grupo = fuente(13.0 * s, 700);
    let tecla = fuente(13.5 * s, 600);
    let desc = fuente(14.0 * s, 400);
    let acento = COLORREF(0x0099D631); // verde menta (BGR)
    texto(dc, crate::i18n::tr("Atajos de teclado"), rect(0, px(48.0), w, px(96.0)), COLORREF(0x00FFFFFF), titulo, DT_CENTER);
    texto(dc, crate::i18n::tr("Cualquier tecla o clic para cerrar"), rect(0, px(96.0), w, px(122.0)), COLORREF(0x00909090), desc, DT_CENTER);
    DATOS.with(|d| {
        let d = d.borrow();
        let cols = d.len().max(1) as i32;
        let cw = px(400.0).min((w - px(80.0)) / cols);
        let x0 = (w - cw * cols - px(24.0) * (cols - 1)) / 2;
        for (i, (nombre, filas)) in d.iter().enumerate() {
            let x = x0 + i as i32 * (cw + px(24.0));
            let alto = px(54.0) + filas.len() as i32 * px(40.0) + px(14.0);
            let top = px(150.0);
            caja(dc, rect(x, top, x + cw, top + alto), px(28.0), COLORREF(0x001C1B1A));
            texto(dc, &crate::i18n::tr(nombre).to_uppercase(), rect(x + px(22.0), top + px(14.0), x + cw - px(22.0), top + px(40.0)), acento, grupo, DT_LEFT);
            for (j, (t, dsc)) in filas.iter().enumerate() {
                let y = top + px(52.0) + j as i32 * px(40.0);
                // La combinacion en una pastilla, como las teclas del Mac.
                let vf = SelectObject(dc, tecla);
                let wt: Vec<u16> = t.encode_utf16().collect();
                let mut sz = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &wt, &mut sz);
                SelectObject(dc, vf);
                let tw = (sz.cx + px(20.0)).min(cw / 2);
                caja(dc, rect(x + px(18.0), y + px(5.0), x + px(18.0) + tw, y + px(33.0)), px(10.0), COLORREF(0x00302E2C));
                texto(dc, t, rect(x + px(18.0), y + px(5.0), x + px(18.0) + tw, y + px(33.0)), COLORREF(0x00F5F5F5), tecla, DT_CENTER);
                texto(dc, dsc, rect(x + px(30.0) + tw, y, x + cw - px(16.0), y + px(38.0)), COLORREF(0x00C8C8C8), desc, DT_LEFT);
            }
        }
    });
    let _ = BitBlt(hdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    for f in [titulo, grupo, tecla, desc] {
        let _ = DeleteObject(f);
    }
    SelectObject(dc, viejo);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(dc);
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            pintar(hwnd, hdc);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            // Las teclas de la propia combinacion se ignoran (siguen apretadas al abrir).
            let vk = wp.0 as u16;
            let es_mod = matches!(vk, x if x == VK_LWIN.0 || x == VK_RWIN.0 || x == VK_SHIFT.0 || x == VK_CONTROL.0 || x == VK_MENU.0);
            if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || !es_mod {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) == 0 => {
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

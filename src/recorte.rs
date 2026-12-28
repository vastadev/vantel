//! Recorte de pantalla de Vantel (reemplaza Windows + Shift + S e Imprimir pantalla).
//!
//! - La pantalla se congela al abrir: lo que se ve es lo que se captura (menus y avisos incluidos).
//! - Arrastrar elige una zona; un clic sin arrastrar toma la ventana bajo el mouse; F toma la
//!   pantalla entera donde esta el mouse. Arrastrar dentro de la zona la mueve.
//! - Anotar sobre la zona: lapiz, rectangulo, flecha, marcador, texto y numeros, en siete colores y
//!   tres grosores; difuminar o tapar lo privado. Ctrl+Z deshace.
//! - Color: copia el color de un punto de la pantalla. Larga: baja sola por la ventana. Esperar: da
//!   unos segundos para abrir un menu antes de congelar la pantalla.
//! - Copiar (Enter / Ctrl+C), Guardar (Ctrl+S, en Imagenes\Capturas de pantalla), Copiar texto
//!   (OCR de Windows, sin internet) y Fijar (la captura queda flotando encima de todo).
//! - Grabar (G, o desde el notch): la misma zona, en video. Ver `grabar.rs`.
//! - Toda copia tambien se guarda en Imagenes\Capturas de pantalla, como hace Windows.
//!
//! Corre en un hilo propio con su ventana y su bucle de mensajes, todo con GDI: abre al instante.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ABIERTO: AtomicBool = AtomicBool::new(false);

fn tr(s: &'static str) -> &'static str {
    crate::i18n::tr(s)
}

/// Abre el recorte (desde el atajo de teclado).
pub fn abrir() {
    abrir_en(false);
}

fn abrir_en(video: bool) {
    if ABIERTO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        unsafe { hilo(video) };
        ABIERTO.store(false, Ordering::SeqCst);
    });
}

/// Abre el recorte despues de que se cierre el panel o el notch desde donde se pidio.
pub fn abrir_con_demora() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(250));
        abrir();
    });
}

/// Lo mismo, para grabar: se elige la zona y sale en video.
pub fn grabar_con_demora() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(250));
        abrir_en(true);
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Herr {
    Zona,
    Lapiz,
    Rect,
    Flecha,
    Marcador,
    Letras,
    Numero,
    /// Mosaico que ya no deja leer lo de abajo.
    Difuminar,
    Tapar,
    /// Copiar el color de un punto.
    Gotas,
}

const HERRS: [(Herr, &str); 9] = [
    (Herr::Zona, "Mover"),
    (Herr::Lapiz, "Lápiz"),
    (Herr::Rect, "Rectángulo"),
    (Herr::Flecha, "Flecha"),
    (Herr::Marcador, "Marcador"),
    (Herr::Letras, "Texto"),
    (Herr::Numero, "Número"),
    (Herr::Difuminar, "Difuminar"),
    (Herr::Tapar, "Tapar"),
];

#[derive(Clone)]
struct Trazo {
    herr: Herr,
    color: COLORREF,
    pts: Vec<POINT>,
    /// 0 a 2.
    grosor: usize,
    /// Lo escrito, o el numero.
    texto: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Accion {
    Herr(Herr),
    Color(usize),
    Grosor(usize),
    Deshacer,
    Texto,
    Larga,
    Esperar,
    Sesenta,
    Gif,
    Clics,
    Fijar,
    Guardar,
    Copiar,
    Cerrar,
    /// Pasa a grabar (desde la foto) o empieza.
    Grabar,
    Sonido,
    Micro,
}

const COLORES: [COLORREF; 7] = [COLORREF(0x003B30FF), COLORREF(0x000A84FF), COLORREF(0x0000D7FF), COLORREF(0x0071D12E), COLORREF(0x00FF8A0A), COLORREF(0x00FFFFFF), COLORREF(0x00101010)];
const ACENTO: COLORREF = COLORREF(0x008DD658);

struct Estado {
    hwnd: HWND,
    /// Se elige la zona para grabarla, no para una foto.
    video: bool,
    /// Origen del escritorio virtual (las coordenadas de la ventana empiezan ahi).
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
    dc_full: HDC,
    dc_dim: HDC,
    bmp_full: HBITMAP,
    bmp_dim: HBITMAP,
    sel: Option<RECT>,
    /// Punto donde empezo el arrastre de la zona.
    desde: Option<POINT>,
    /// Moviendo la zona: desplazamiento del mouse respecto de la esquina.
    mover: Option<POINT>,
    herr: Herr,
    color: usize,
    grosor: usize,
    trazos: Vec<Trazo>,
    actual: Option<Trazo>,
    ventanas: Vec<RECT>,
    monitores: Vec<RECT>,
    mouse: POINT,
    botones: Vec<(Accion, RECT)>,
    s: f32,
    fuente: HFONT,
    fuente_chica: HFONT,
    aviso: Option<String>,
}

thread_local! {
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Estado) -> R) -> Option<R> {
    ESTADO.with(|e| e.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

fn normal(a: POINT, b: POINT) -> RECT {
    rect(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

fn dentro(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

unsafe fn hilo(video: bool) {
    let ox = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let oy = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if w <= 0 || h <= 0 {
        return;
    }
    // 1) Congelar la pantalla antes de mostrar nada.
    let pantalla = GetDC(None);
    let dc_full = CreateCompatibleDC(pantalla);
    let bmp_full = CreateCompatibleBitmap(pantalla, w, h);
    SelectObject(dc_full, bmp_full);
    let _ = BitBlt(dc_full, 0, 0, w, h, pantalla, ox, oy, SRCCOPY | CAPTUREBLT);
    // Copia oscurecida para el fondo.
    let dc_dim = CreateCompatibleDC(pantalla);
    let bmp_dim = CreateCompatibleBitmap(pantalla, w, h);
    SelectObject(dc_dim, bmp_dim);
    let _ = BitBlt(dc_dim, 0, 0, w, h, dc_full, 0, 0, SRCCOPY);
    {
        // Oscurecido a mano (AlphaBlend estirando un pixel no funcionaba en todos los equipos).
        let mut px = pixeles(bmp_full, w, h);
        for p in px.chunks_exact_mut(4) {
            p[0] = (p[0] as u32 * 9 / 20) as u8;
            p[1] = (p[1] as u32 * 9 / 20) as u8;
            p[2] = (p[2] as u32 * 9 / 20) as u8;
        }
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        SetDIBits(dc_dim, bmp_dim, 0, h as u32, px.as_ptr() as *const _, &bi, DIB_RGB_COLORS);
    }
    ReleaseDC(None, pantalla);

    let ventanas = listar_ventanas(ox, oy);
    let monitores = listar_monitores(ox, oy);

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let clase = w!("VantelRecorte");
    let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() };
    RegisterClassW(&wc);
    let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, clase, crate::i18n::w("Vantel Recorte"), WS_POPUP, ox, oy, w, h, None, None, hinst, None) else {
        return;
    };
    let s = GetDpiForWindow(hwnd) as f32 / 96.0;
    let fuente = |tam: f32, peso: i32| CreateFontW(-(tam * s) as i32, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI Variable Text"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    ESTADO.with(|e| {
        *e.borrow_mut() = Some(Estado {
            hwnd,
            video,
            ox,
            oy,
            w,
            h,
            dc_full,
            dc_dim,
            bmp_full,
            bmp_dim,
            sel: None,
            desde: None,
            mover: None,
            herr: Herr::Zona,
            color: 0,
            grosor: 1,
            trazos: Vec::new(),
            actual: None,
            ventanas,
            monitores,
            mouse: POINT { x: p.x - ox, y: p.y - oy },
            botones: Vec::new(),
            s,
            fuente: fuente(13.0, 600),
            fuente_chica: fuente(12.0, 400),
            aviso: None,
        })
    });
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    ESTADO.with(|e| {
        if let Some(e) = e.borrow_mut().take() {
            let _ = DeleteDC(e.dc_full);
            let _ = DeleteDC(e.dc_dim);
            let _ = DeleteObject(e.bmp_full);
            let _ = DeleteObject(e.bmp_dim);
            let _ = DeleteObject(e.fuente);
            let _ = DeleteObject(e.fuente_chica);
        }
    });
}

unsafe fn listar_ventanas(ox: i32, oy: i32) -> Vec<RECT> {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        let v = &mut *(lp.0 as *mut Vec<RECT>);
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return TRUE;
        }
        let mut oculta = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut oculta as *mut _ as *mut _, 4);
        if oculta != 0 {
            return TRUE;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TRANSPARENT.0 != 0 {
            return TRUE;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
        if r.right - r.left > 40 && r.bottom - r.top > 20 {
            v.push(r);
        }
        TRUE
    }
    let mut v: Vec<RECT> = Vec::new();
    let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
    v.into_iter().map(|r| rect(r.left - ox, r.top - oy, r.right - ox, r.bottom - oy)).collect()
}

unsafe fn listar_monitores(ox: i32, oy: i32) -> Vec<RECT> {
    unsafe extern "system" fn cada(_m: HMONITOR, _dc: HDC, r: *mut RECT, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<RECT>)).push(*r);
        TRUE
    }
    let mut v: Vec<RECT> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(cada), LPARAM(&mut v as *mut _ as isize));
    v.into_iter().map(|r| rect(r.left - ox, r.top - oy, r.right - ox, r.bottom - oy)).collect()
}

fn punto(lp: LPARAM) -> POINT {
    POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            con(|e| pintar(e, hdc));
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let sobre_boton = con(|e| e.botones.iter().any(|(_, r)| dentro(r, e.mouse))).unwrap_or(false);
            let mover = con(|e| e.herr == Herr::Zona && e.desde.is_none() && e.sel.is_some_and(|s| dentro(&s, e.mouse))).unwrap_or(false);
            let c = if sobre_boton { IDC_HAND } else if mover { IDC_SIZEALL } else { IDC_CROSS };
            SetCursor(LoadCursorW(None, c).unwrap_or_default());
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            let p = punto(lp);
            con(|e| {
                e.mouse = p;
                if let Some(d) = e.desde {
                    e.sel = Some(normal(d, p));
                } else if let (Some(m), Some(s)) = (e.mover, e.sel) {
                    let (sw, sh) = (s.right - s.left, s.bottom - s.top);
                    let x = (p.x - m.x).clamp(0, e.w - sw);
                    let y = (p.y - m.y).clamp(0, e.h - sh);
                    e.sel = Some(rect(x, y, x + sw, y + sh));
                } else if let Some(t) = e.actual.as_mut().filter(|t| t.herr != Herr::Letras && GetCapture() == hwnd) {
                    if matches!(t.herr, Herr::Lapiz | Herr::Marcador) {
                        t.pts.push(p);
                    } else if t.pts.len() >= 2 {
                        t.pts[1] = p;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_LBUTTONDOWN => {
            let p = punto(lp);
            let _ = SetCapture(hwnd);
            con(soltar_letras);
            if con(|e| e.herr == Herr::Gotas && !e.botones.iter().any(|(_, r)| dentro(r, p))).unwrap_or(false) {
                let c = con(|e| hex(GetPixel(e.dc_full, p.x, p.y))).unwrap_or_default();
                crate::portapapeles::copiar_texto(&c);
                crate::notificaciones::notificar_propio(tr("Color copiado"), &c);
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            let accion = con(|e| e.botones.iter().find(|(_, r)| dentro(r, p)).map(|b| b.0)).flatten();
            if let Some(a) = accion {
                hacer(hwnd, a);
                return LRESULT(0);
            }
            con(|e| {
                e.aviso = None;
                match (e.herr, e.sel) {
                    (Herr::Zona, Some(s)) if dentro(&s, p) => e.mover = Some(POINT { x: p.x - s.left, y: p.y - s.top }),
                    (Herr::Zona, _) => {
                        e.desde = Some(p);
                        e.sel = Some(normal(p, p));
                        e.trazos.clear();
                    }
                    (h, Some(s)) if dentro(&s, p) => {
                        let n = e.trazos.iter().filter(|t| t.herr == Herr::Numero).count() + 1;
                        e.actual = Some(Trazo { herr: h, color: COLORES[e.color], pts: vec![p, p], grosor: e.grosor, texto: if h == Herr::Numero { n.to_string() } else { String::new() } });
                    }
                    _ => {}
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let p = punto(lp);
            con(|e| {
                if let Some(d) = e.desde.take() {
                    // Clic sin arrastrar: la ventana bajo el mouse.
                    if (p.x - d.x).abs() < 4 && (p.y - d.y).abs() < 4 {
                        e.sel = e.ventanas.iter().find(|r| dentro(r, p)).copied().or_else(|| e.monitores.iter().find(|r| dentro(r, p)).copied());
                        if let Some(s) = e.sel.as_mut() {
                            s.left = s.left.max(0);
                            s.top = s.top.max(0);
                            s.right = s.right.min(e.w);
                            s.bottom = s.bottom.min(e.h);
                        }
                    }
                }
                e.mover = None;
                // El texto sigue abierto hasta Enter o hasta hacer clic en otra parte.
                if let Some(t) = e.actual.take_if(|t| t.herr != Herr::Letras) {
                    e.trazos.push(t);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
        }
        WM_RBUTTONDOWN => {
            let hay = con(|e| e.sel.is_some()).unwrap_or(false);
            if hay {
                con(|e| {
                    e.sel = None;
                    e.trazos.clear();
                    e.herr = Herr::Zona;
                });
                let _ = InvalidateRect(hwnd, None, false);
            } else {
                let _ = DestroyWindow(hwnd);
            }
        }
        WM_CHAR if con(|e| e.actual.as_ref().is_some_and(|t| t.herr == Herr::Letras)).unwrap_or(false) => {
            let c = wp.0 as u16;
            con(|e| {
                if let Some(t) = e.actual.as_mut() {
                    match c {
                        8 => {
                            t.texto.pop();
                        }
                        // Shift+Enter: otra linea.
                        13 if GetKeyState(VK_SHIFT.0 as i32) < 0 => t.texto.push('\n'),
                        // Los emojis llegan en dos mitades.
                        0xD800..=0xDBFF => MITAD.with(|m| m.set(c)),
                        0xDC00..=0xDFFF => t.texto.extend(char::decode_utf16([MITAD.with(|m| m.get()), c]).flatten()),
                        32.. if t.texto.chars().count() < 500 => t.texto.extend(char::from_u32(c as u32)),
                        _ => {}
                    }
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_KEYDOWN if con(|e| e.actual.as_ref().is_some_and(|t| t.herr == Herr::Letras)).unwrap_or(false) => {
            // Mientras se escribe, las teclas son letras y no atajos.
            let vk = wp.0 as u16;
            if vk == VK_ESCAPE.0 {
                con(|e| e.actual = None);
            } else if vk == VK_RETURN.0 && GetKeyState(VK_SHIFT.0 as i32) >= 0 {
                con(soltar_letras);
                // Que el Enter no llegue como letra ni copie la captura.
                let mut m = MSG::default();
                let _ = PeekMessageW(&mut m, hwnd, WM_CHAR, WM_CHAR, PM_REMOVE);
            }
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let vk = wp.0 as u16;
            match vk {
                x if x == VK_ESCAPE.0 => {
                    let _ = DestroyWindow(hwnd);
                }
                x if x == VK_RETURN.0 && con(|e| e.video).unwrap_or(false) => hacer(hwnd, Accion::Grabar),
                x if !ctrl && x == b'G' as u16 => hacer(hwnd, Accion::Grabar),
                x if x == VK_RETURN.0 => hacer(hwnd, Accion::Copiar),
                x if ctrl && x == b'C' as u16 => hacer(hwnd, Accion::Copiar),
                x if ctrl && x == b'S' as u16 => hacer(hwnd, Accion::Guardar),
                x if ctrl && x == b'Z' as u16 => hacer(hwnd, Accion::Deshacer),
                x if ctrl && x == b'T' as u16 => hacer(hwnd, Accion::Texto),
                x if ctrl && x == b'P' as u16 => hacer(hwnd, Accion::Fijar),
                x if x == b'F' as u16 => {
                    con(|e| {
                        let m = e.mouse;
                        e.sel = e.monitores.iter().find(|r| dentro(r, m)).copied();
                        e.trazos.clear();
                    });
                    let _ = InvalidateRect(hwnd, None, false);
                }
                x if !ctrl && x == b'C' as u16 => hacer(hwnd, Accion::Herr(Herr::Gotas)),
                x if !ctrl && x == b'E' as u16 => hacer(hwnd, Accion::Esperar),
                x if !ctrl && x == b'L' as u16 => hacer(hwnd, Accion::Larga),
                x if (b'1' as u16..=b'9' as u16).contains(&x) && !con(|e| e.video).unwrap_or(false) => {
                    hacer(hwnd, Accion::Herr(HERRS[(x - b'1' as u16) as usize].0));
                }
                _ => {}
            }
        }
        WM_DESTROY => {
            PostQuitMessage(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

thread_local! {
    /// La primera mitad de un signo que llega en dos.
    static MITAD: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

/// Lo que se estaba escribiendo queda puesto.
fn soltar_letras(e: &mut Estado) {
    if let Some(t) = e.actual.take_if(|t| t.herr == Herr::Letras) {
        if !t.texto.trim().is_empty() {
            e.trazos.push(t);
        }
    }
}

fn hex(c: COLORREF) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0 & 255, c.0 >> 8 & 255, c.0 >> 16 & 255)
}

/// Unos segundos para preparar la pantalla (abrir un menu, por ejemplo) y se vuelve a congelar.
fn esperar(segundos: u32) {
    std::thread::spawn(move || unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let Ok(h) = CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, mi.rcWork.right - 10, mi.rcWork.bottom - 10, 10, 10, None, None, hinst, None) else { return };
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 235, LWA_ALPHA);
        let lado = (84.0 * GetDpiForWindow(h) as f32 / 96.0) as i32;
        let _ = SetWindowPos(h, HWND_TOPMOST, mi.rcWork.right - lado - 24, mi.rcWork.bottom - lado - 24, lado, lado, SWP_NOACTIVATE);
        let _ = SetWindowRgn(h, CreateEllipticRgn(0, 0, lado + 1, lado + 1), false);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let f = CreateFontW(-lado / 2, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe UI"));
        for s in (1..=segundos).rev() {
            let fin = std::time::Instant::now() + std::time::Duration::from_secs(1);
            while std::time::Instant::now() < fin {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                let dc = GetDC(h);
                let r = rect(0, 0, lado, lado);
                let b = CreateSolidBrush(COLORREF(0x00201C1A));
                FillRect(dc, &r, b);
                let _ = DeleteObject(b);
                texto(dc, &s.to_string(), r, ACENTO, f, true);
                ReleaseDC(h, dc);
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        }
        let _ = DeleteObject(f);
        let _ = DestroyWindow(h);
        // Que la ventanita termine de irse antes de congelar.
        std::thread::sleep(std::time::Duration::from_millis(60));
        abrir();
    });
}

/// Un trozo de la pantalla ahora mismo.
unsafe fn foto_pantalla(r: RECT) -> Vec<u8> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (bmp, _) = dib(w, h);
    let pantalla = GetDC(None);
    let dc = CreateCompatibleDC(pantalla);
    let v = SelectObject(dc, bmp);
    let _ = BitBlt(dc, 0, 0, w, h, pantalla, r.left, r.top, SRCCOPY);
    SelectObject(dc, v);
    let _ = DeleteDC(dc);
    ReleaseDC(None, pantalla);
    let px = pixeles(bmp, w, h);
    let _ = DeleteObject(bmp);
    px
}

/// Baja por la zona (en pixeles de la pantalla) y guarda todo en una sola imagen. Esc termina antes.
fn larga(z: RECT) {
    use crate::recorte_largo::Rollo;
    use std::time::{Duration, Instant};
    std::thread::spawn(move || unsafe {
        let ms = Duration::from_millis;
        std::thread::sleep(ms(300));
        let (w, h) = (z.right - z.left, z.bottom - z.top);
        let antes = {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            p
        };
        let _ = SetCursorPos((z.left + z.right) / 2, (z.top + z.bottom) / 2);
        let _ = GetAsyncKeyState(VK_ESCAPE.0 as i32);
        // Quieta: dos fotos seguidas iguales (hay ventanas que se deslizan con suavidad).
        let quieta = || {
            let t = Instant::now();
            let mut a = foto_pantalla(z);
            loop {
                std::thread::sleep(ms(70));
                let b = foto_pantalla(z);
                if a == b || t.elapsed() > ms(1500) {
                    return b;
                }
                a = b;
            }
        };
        let mut rollo = Rollo::nuevo(quieta(), w as usize);
        let toques = (h / 2 / 120).clamp(1, 4);
        // Alto acotado: mas que esto no lo abren muchos programas.
        while rollo.alto() < 30_000 && GetAsyncKeyState(VK_ESCAPE.0 as i32) == 0 {
            for _ in 0..toques {
                let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: (-120i32) as u32, dwFlags: MOUSEEVENTF_WHEEL, ..Default::default() } } };
                SendInput(&[i], std::mem::size_of::<INPUT>() as i32);
            }
            std::thread::sleep(ms(120));
            if !rollo.sumar(quieta()) {
                break;
            }
        }
        let _ = SetCursorPos(antes.x, antes.y);
        let alto = rollo.alto() as i32;
        let px = rollo.terminar();
        let (bmp, bits) = dib(w, alto);
        if bits.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits, px.len());
        let ruta = guardar(bmp);
        copiar_imagen(bmp);
        let _ = DeleteObject(bmp);
        match ruta {
            Some(r) if alto > h => crate::notificaciones::notificar_archivo(tr("Captura larga copiada"), tr("Clic para abrirla o enviarla a otra app"), &r),
            Some(r) => crate::notificaciones::notificar_archivo(tr("Captura copiada"), tr("Esa ventana no se desplazó: quedó solo lo que se veía."), &r),
            None => crate::notificaciones::notificar_propio(tr("Captura larga"), tr("No se pudo guardar la captura.")),
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Acciones
// ---------------------------------------------------------------------------------------------

unsafe fn hacer(hwnd: HWND, a: Accion) {
    match a {
        Accion::Herr(h) => {
            con(|e| e.herr = h);
        }
        Accion::Color(i) => {
            con(|e| e.color = i);
        }
        Accion::Grosor(i) => {
            con(|e| e.grosor = i);
        }
        Accion::Sesenta => {
            crate::grabar::SESENTA.fetch_xor(true, Ordering::Relaxed);
        }
        Accion::Gif => {
            crate::grabar::GIF.fetch_xor(true, Ordering::Relaxed);
        }
        Accion::Clics => {
            crate::grabar::CLICS.fetch_xor(true, Ordering::Relaxed);
        }
        Accion::Larga => {
            let Some(z) = con(|e| e.sel.map(|s| rect(s.left + e.ox, s.top + e.oy, s.right + e.ox, s.bottom + e.oy))).flatten().filter(|z| z.right - z.left > 60 && z.bottom - z.top > 60) else { return };
            let _ = DestroyWindow(hwnd);
            larga(z);
            return;
        }
        Accion::Esperar => {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let Ok(m) = CreatePopupMenu() else { return };
            for s in [3usize, 5, 10] {
                let _ = AppendMenuW(m, MF_STRING, s, &windows::core::HSTRING::from(crate::i18n::fmt("Capturar en {} segundos", &[&s.to_string()])));
            }
            let s = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, hwnd, None).0;
            let _ = DestroyMenu(m);
            if s > 0 {
                let _ = DestroyWindow(hwnd);
                esperar(s as u32);
                return;
            }
        }
        Accion::Deshacer => {
            con(|e| {
                e.trazos.pop();
            });
        }
        Accion::Cerrar => {
            let _ = DestroyWindow(hwnd);
            return;
        }
        Accion::Sonido => {
            crate::grabar::SONIDO.fetch_xor(true, Ordering::Relaxed);
        }
        Accion::Micro => {
            crate::grabar::MICROFONO.fetch_xor(true, Ordering::Relaxed);
        }
        Accion::Grabar => {
            // Una grabacion a la vez: la que corre se detiene desde su pastilla.
            if crate::grabar::grabando() {
                return;
            }
            // Desde la foto primero cambia de modo: ahi se elige el sonido.
            let zona = con(|e| {
                if !e.video {
                    e.video = true;
                    e.herr = Herr::Zona;
                    e.trazos.clear();
                    return None;
                }
                e.sel.map(|s| rect(s.left + e.ox, s.top + e.oy, s.right + e.ox, s.bottom + e.oy))
            })
            .flatten();
            if let Some(z) = zona {
                let _ = DestroyWindow(hwnd);
                crate::grabar::empezar(z);
                return;
            }
        }
        Accion::Copiar | Accion::Guardar | Accion::Texto | Accion::Fijar => {
            let Some((bmp, w, h)) = con(|e| e.sel.filter(|s| s.right - s.left > 2 && s.bottom - s.top > 2).map(|s| componer(e, s))).flatten() else { return };
            let ruta = guardar(bmp);
            match a {
                Accion::Copiar => {
                    copiar_imagen(bmp);
                    if let Some(r) = &ruta {
                        crate::notificaciones::notificar_archivo(tr("Captura copiada"), tr("Clic para abrirla o enviarla a otra app"), r);
                    }
                }
                Accion::Guardar => {
                    if let Some(r) = &ruta {
                        crate::abrir("explorer.exe", &format!("/select,\"{r}\""));
                    }
                }
                Accion::Texto => {
                    let px = pixeles(bmp, w, h);
                    std::thread::spawn(move || {
                        let t = ocr(&px, w, h).unwrap_or_default();
                        if t.trim().is_empty() {
                            crate::notificaciones::notificar_propio(tr("Copiar texto"), tr("No se encontró texto en la captura."));
                        } else {
                            crate::portapapeles::copiar_texto(t.trim());
                            crate::notificaciones::notificar_propio(tr("Texto copiado"), &t.chars().take(120).collect::<String>());
                        }
                    });
                }
                Accion::Fijar => {
                    let (x, y) = con(|e| e.sel.map(|s| (s.left + e.ox, s.top + e.oy))).flatten().unwrap_or((100, 100));
                    let px = pixeles(bmp, w, h);
                    std::thread::spawn(move || fijar(px, w, h, x, y));
                }
                _ => {}
            }
            let _ = DeleteObject(bmp);
            let _ = DestroyWindow(hwnd);
            return;
        }
    }
    let _ = InvalidateRect(hwnd, None, false);
}

/// La zona elegida con sus anotaciones, como un bitmap nuevo.
unsafe fn componer(e: &Estado, s: RECT) -> (HBITMAP, i32, i32) {
    let (w, h) = (s.right - s.left, s.bottom - s.top);
    let bmp = dib(w, h).0;
    let dc = CreateCompatibleDC(e.dc_full);
    let viejo = SelectObject(dc, bmp);
    let _ = BitBlt(dc, 0, 0, w, h, e.dc_full, s.left, s.top, SRCCOPY);
    for t in &e.trazos {
        dibujar_trazo(dc, t, -s.left, -s.top, e.s, false);
    }
    SelectObject(dc, viejo);
    let _ = DeleteDC(dc);
    (bmp, w, h)
}

/// DIB de 32 bits de arriba hacia abajo y su memoria.
unsafe fn dib(w: i32, h: i32) -> (HBITMAP, *mut u8) {
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let bmp = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
    (bmp, bits as *mut u8)
}

unsafe fn pixeles(bmp: HBITMAP, w: i32, h: i32) -> Vec<u8> {
    let mut v = vec![0u8; (w * h * 4) as usize];
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let dc = GetDC(None);
    GetDIBits(dc, bmp, 0, h as u32, Some(v.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    for p in v.chunks_exact_mut(4) {
        p[3] = 255;
    }
    v
}

fn carpeta_capturas() -> std::path::PathBuf {
    let base = std::env::var("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Pictures");
    let d = base.join("Screenshots");
    let _ = std::fs::create_dir_all(&d);
    d
}

unsafe fn guardar(bmp: HBITMAP) -> Option<String> {
    let t = windows::Win32::System::SystemInformation::GetLocalTime();
    let ahora = format!("{:04}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let ruta = carpeta_capturas().join(format!("Captura {ahora}.png")).to_string_lossy().to_string();
    crate::portapapeles::guardar_png(bmp, &ruta).map(|_| ruta)
}

unsafe fn copiar_imagen(bmp: HBITMAP) {
    use windows::Win32::System::DataExchange::*;
    // El portapapeles se queda con su propia copia (CF_BITMAP de un DDB).
    let pantalla = GetDC(None);
    let src = CreateCompatibleDC(pantalla);
    let dst = CreateCompatibleDC(pantalla);
    let mut info = BITMAP::default();
    GetObjectW(bmp, std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _));
    let copia = CreateCompatibleBitmap(pantalla, info.bmWidth, info.bmHeight);
    let a = SelectObject(src, bmp);
    let b = SelectObject(dst, copia);
    let _ = BitBlt(dst, 0, 0, info.bmWidth, info.bmHeight, src, 0, 0, SRCCOPY);
    SelectObject(src, a);
    SelectObject(dst, b);
    let _ = DeleteDC(src);
    let _ = DeleteDC(dst);
    ReleaseDC(None, pantalla);
    if crate::portapapeles::abrir() {
        let _ = EmptyClipboard();
        let _ = SetClipboardData(2 /* CF_BITMAP */, HANDLE(copia.0));
        let _ = CloseClipboard();
    }
}

/// Texto de la imagen con el OCR de Windows (en el idioma del usuario).
pub(crate) fn ocr(px: &[u8], w: i32, h: i32) -> Option<String> {
    Some(palabras(px, w, h)?.iter().map(|l| l.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(" ") + "\n").collect())
}

/// Lo mismo, por lineas y con el lugar de cada palabra: [izquierda, arriba, derecha, abajo] en pixeles.
pub(crate) fn palabras(px: &[u8], w: i32, h: i32) -> Option<Vec<Vec<(String, [f32; 4])>>> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let dw = DataWriter::new().ok()?;
    dw.WriteBytes(px).ok()?;
    let buf = dw.DetachBuffer().ok()?;
    let sb = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, h, BitmapAlphaMode::Premultiplied).ok()?;
    let motor = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let r = motor.RecognizeAsync(&sb).ok()?.get().ok()?;
    let mut v = Vec::new();
    for l in r.Lines().ok()? {
        let mut fila = Vec::new();
        for p in l.Words().ok()? {
            let b = p.BoundingRect().ok()?;
            fila.push((p.Text().ok()?.to_string_lossy(), [b.X, b.Y, b.X + b.Width, b.Y + b.Height]));
        }
        v.push(fila);
    }
    Some(v)
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

/// Letra para escribir sobre la captura.
unsafe fn letra(alto: f32) -> HFONT {
    CreateFontW(-(alto as i32), 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe UI"))
}

/// Blanco o negro, lo que se lea mejor encima.
fn contraste(c: COLORREF) -> COLORREF {
    let l = (c.0 & 255) * 299 + (c.0 >> 8 & 255) * 587 + (c.0 >> 16 & 255) * 114;
    COLORREF(if l > 150_000 { 0x00101010 } else { 0x00FFFFFF })
}

/// `vivo`: se esta escribiendo ahora (con cursor).
unsafe fn dibujar_trazo(dc: HDC, t: &Trazo, dx: i32, dy: i32, s: f32, vivo: bool) {
    let pts: Vec<POINT> = t.pts.iter().map(|p| POINT { x: p.x + dx, y: p.y + dy }).collect();
    if pts.is_empty() {
        return;
    }
    match t.herr {
        Herr::Letras => {
            let f = letra([18.0, 26.0, 40.0][t.grosor.min(2)] * s);
            let vf = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT);
            let mut u: Vec<u16> = t.texto.encode_utf16().chain(vivo.then_some('|' as u16)).collect();
            let g = (1.5 * s).max(1.0) as i32;
            // Un borde del color contrario: se lee sobre cualquier fondo.
            for (x, y) in [(-g, 0), (g, 0), (0, -g), (0, g), (-g, -g), (g, g), (-g, g), (g, -g), (0, 0)] {
                SetTextColor(dc, if (x, y) == (0, 0) { t.color } else { contraste(t.color) });
                let mut r = rect(pts[0].x + x, pts[0].y + y, pts[0].x + x + 8000, pts[0].y + y + 8000);
                if !u.is_empty() {
                    DrawTextW(dc, &mut u, &mut r, DT_LEFT | DT_NOPREFIX | DT_NOCLIP);
                }
            }
            SelectObject(dc, vf);
            let _ = DeleteObject(f);
            return;
        }
        Herr::Numero => {
            let r = ([13.0, 17.0, 24.0][t.grosor.min(2)] * s) as i32;
            let c = pts[pts.len() - 1];
            caja(dc, rect(c.x - r - 2, c.y - r - 2, c.x + r + 3, c.y + r + 3), r * 2 + 5, contraste(t.color), None);
            caja(dc, rect(c.x - r, c.y - r, c.x + r + 1, c.y + r + 1), r * 2 + 1, t.color, None);
            let f = letra(r as f32 * 1.15);
            texto(dc, &t.texto, rect(c.x - r, c.y - r, c.x + r, c.y + r), contraste(t.color), f, true);
            let _ = DeleteObject(f);
            return;
        }
        Herr::Tapar if pts.len() >= 2 => {
            let b = CreateSolidBrush(t.color);
            FillRect(dc, &normal(pts[0], pts[1]), b);
            let _ = DeleteObject(b);
            return;
        }
        Herr::Difuminar if pts.len() >= 2 => {
            let r = normal(pts[0], pts[1]);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            if w < 2 || h < 2 {
                return;
            }
            // Cuadros grandes: con chicos, un texto se puede reconstruir.
            let lado = ([14.0, 20.0, 30.0][t.grosor.min(2)] * s) as i32;
            let (cw, ch) = ((w / lado).max(1), (h / lado).max(1));
            let m = CreateCompatibleDC(dc);
            let (b, _) = dib(cw, ch);
            let v = SelectObject(m, b);
            SetStretchBltMode(m, HALFTONE);
            let _ = StretchBlt(m, 0, 0, cw, ch, dc, r.left, r.top, w, h, SRCCOPY);
            SetStretchBltMode(dc, COLORONCOLOR);
            let _ = StretchBlt(dc, r.left, r.top, w, h, m, 0, 0, cw, ch, SRCCOPY);
            SelectObject(m, v);
            let _ = DeleteObject(b);
            let _ = DeleteDC(m);
            return;
        }
        _ => {}
    }
    let ancho = match t.herr {
        Herr::Marcador => ([10.0, 18.0, 30.0][t.grosor.min(2)] * s) as i32,
        _ => ([2.0, 3.5, 7.0][t.grosor.min(2)] * s).max(2.0) as i32,
    };
    let pluma = CreatePen(PS_SOLID, ancho, if t.herr == Herr::Marcador { COLORREF(0x0080FFFF) } else { t.color });
    let vieja = SelectObject(dc, pluma);
    let pincel_viejo = SelectObject(dc, GetStockObject(NULL_BRUSH));
    match t.herr {
        Herr::Lapiz => {
            let _ = Polyline(dc, &pts);
        }
        Herr::Marcador => {
            // Mezcla tipo resaltador: el amarillo multiplica lo de abajo (el texto sigue legible).
            let r = SetROP2(dc, R2_MASKPEN);
            let _ = Polyline(dc, &pts);
            SetROP2(dc, R2_MODE(r));
        }
        Herr::Rect if pts.len() >= 2 => {
            let r = normal(pts[0], pts[1]);
            let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, (6.0 * s) as i32, (6.0 * s) as i32);
        }
        Herr::Flecha if pts.len() >= 2 => {
            let (a, b) = (pts[0], pts[1]);
            let _ = MoveToEx(dc, a.x, a.y, None);
            let _ = LineTo(dc, b.x, b.y);
            let ang = ((b.y - a.y) as f32).atan2((b.x - a.x) as f32);
            let largo = [13.0, 18.0, 30.0][t.grosor.min(2)] * s;
            for d in [0.5f32, -0.5] {
                let x = b.x as f32 - largo * (ang + d).cos();
                let y = b.y as f32 - largo * (ang + d).sin();
                let _ = MoveToEx(dc, b.x, b.y, None);
                let _ = LineTo(dc, x as i32, y as i32);
            }
        }
        _ => {}
    }
    SelectObject(dc, pincel_viejo);
    SelectObject(dc, vieja);
    let _ = DeleteObject(pluma);
}

unsafe fn caja(dc: HDC, r: RECT, radio: i32, fondo: COLORREF, borde: Option<COLORREF>) {
    let b = CreateSolidBrush(fondo);
    let p = match borde {
        Some(c) => CreatePen(PS_SOLID, 1, c),
        None => CreatePen(PS_NULL, 0, COLORREF(0)),
    };
    let vb = SelectObject(dc, b);
    let vp = SelectObject(dc, p);
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radio, radio);
    SelectObject(dc, vb);
    SelectObject(dc, vp);
    let _ = DeleteObject(b);
    let _ = DeleteObject(p);
}

unsafe fn texto(dc: HDC, t: &str, mut r: RECT, color: COLORREF, f: HFONT, centro: bool) {
    let vf = SelectObject(dc, f);
    SetTextColor(dc, color);
    SetBkMode(dc, TRANSPARENT);
    let mut w: Vec<u16> = t.encode_utf16().collect();
    let fl = DT_SINGLELINE | DT_VCENTER | if centro { DT_CENTER } else { DT_LEFT } | DT_NOPREFIX;
    DrawTextW(dc, &mut w, &mut r, fl);
    SelectObject(dc, vf);
}

unsafe fn ancho_texto(dc: HDC, t: &str, f: HFONT) -> i32 {
    let vf = SelectObject(dc, f);
    let w: Vec<u16> = t.encode_utf16().collect();
    let mut sz = SIZE::default();
    let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
    SelectObject(dc, vf);
    sz.cx
}

unsafe fn pintar(e: &mut Estado, hdc: HDC) {
    let (w, h) = (e.w, e.h);
    let dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let viejo = SelectObject(dc, bmp);
    let _ = BitBlt(dc, 0, 0, w, h, e.dc_dim, 0, 0, SRCCOPY);
    let s = e.s;
    let px = |v: f32| (v * s) as i32;

    // Sin zona: resalta la ventana bajo el mouse.
    let sel = e.sel.or_else(|| if e.desde.is_none() { e.ventanas.iter().find(|r| dentro(r, e.mouse)).copied() } else { None });
    if let Some(z) = sel {
        let _ = BitBlt(dc, z.left, z.top, z.right - z.left, z.bottom - z.top, e.dc_full, z.left, z.top, SRCCOPY);
        let rg = CreateRectRgn(z.left, z.top, z.right, z.bottom);
        SelectClipRgn(dc, rg);
        for t in &e.trazos {
            dibujar_trazo(dc, t, 0, 0, s, false);
        }
        if let Some(t) = &e.actual {
            dibujar_trazo(dc, t, 0, 0, s, true);
        }
        SelectClipRgn(dc, None);
        let _ = DeleteObject(rg);
        // Borde de la zona.
        let pluma = CreatePen(if e.sel.is_some() { PS_SOLID } else { PS_DOT }, if e.sel.is_some() { px(2.0).max(1) } else { 1 }, ACENTO);
        let vp = SelectObject(dc, pluma);
        let vb = SelectObject(dc, GetStockObject(NULL_BRUSH));
        let _ = Rectangle(dc, z.left, z.top, z.right, z.bottom);
        SelectObject(dc, vp);
        SelectObject(dc, vb);
        let _ = DeleteObject(pluma);
        // Esquineros en L del acento: marcan la zona con precision sobre cualquier fondo.
        if e.sel.is_some() {
            let (l, g) = (px(16.0).min((z.right - z.left) / 3).max(4), px(4.0).max(2));
            for (x, y, dx, dy) in [(z.left, z.top, 1, 1), (z.right, z.top, -1, 1), (z.left, z.bottom, 1, -1), (z.right, z.bottom, -1, -1)] {
                let x0 = if dx > 0 { x - g / 2 } else { x - l + g / 2 };
                let y0 = if dy > 0 { y - g / 2 } else { y - g + g / 2 };
                caja(dc, rect(x0, y0, x0 + l, y0 + g), 0, ACENTO, None);
                let xv = if dx > 0 { x - g / 2 } else { x - g + g / 2 };
                let yv = if dy > 0 { y - g / 2 } else { y - l + g / 2 };
                caja(dc, rect(xv, yv, xv + g, yv + l), 0, ACENTO, None);
            }
        }
        // Medidas.
        let m = format!("{} × {}", z.right - z.left, z.bottom - z.top);
        let mw = ancho_texto(dc, &m, e.fuente_chica) + px(16.0);
        let my = if z.top > px(30.0) { z.top - px(28.0) } else { z.top + px(6.0) };
        let mr = rect(z.left, my, z.left + mw, my + px(22.0));
        caja(dc, mr, px(10.0), COLORREF(0x00201C1A), None);
        texto(dc, &m, mr, COLORREF(0x00F0F0F0), e.fuente_chica, true);
    } else {
        // Ayuda arriba al centro.
        let t = tr("Arrastra para elegir una zona · Clic: ventana · F: pantalla entera · C: copiar un color · E: esperar · Esc: salir");
        let t = &if e.video { format!("{}  ·  {t}", tr("Grabar pantalla")) } else { t.to_string() };
        let tw = ancho_texto(dc, t, e.fuente_chica) + px(32.0);
        let mon = e.monitores.iter().find(|r| dentro(r, e.mouse)).copied().unwrap_or(rect(0, 0, w, h));
        let cx = (mon.left + mon.right) / 2;
        let r = rect(cx - tw / 2, mon.top + px(24.0), cx + tw / 2, mon.top + px(60.0));
        caja(dc, r, px(18.0), COLORREF(0x00201C1A), Some(COLORREF(0x00403A36)));
        texto(dc, t, r, COLORREF(0x00F0F0F0), e.fuente_chica, true);
    }

    // Barra de herramientas bajo la zona elegida.
    e.botones.clear();
    if let (Some(z), None) = (e.sel, e.desde) {
        if z.right - z.left > 2 && z.bottom - z.top > 2 {
            let marca = |b: &AtomicBool, t: &str| format!("{} {t}", if b.load(Ordering::Relaxed) { "✓" } else { "✕" });
            let items: Vec<(Accion, String)> = if e.video {
                vec![
                    (Accion::Sonido, marca(&crate::grabar::SONIDO, tr("Sonido del equipo"))),
                    (Accion::Micro, marca(&crate::grabar::MICROFONO, tr("Micrófono"))),
                    (Accion::Clics, marca(&crate::grabar::CLICS, tr("Mostrar los clics"))),
                    (Accion::Sesenta, marca(&crate::grabar::SESENTA, tr("60 cuadros"))),
                    (Accion::Gif, marca(&crate::grabar::GIF, tr("Guardar como GIF"))),
                    (Accion::Grabar, format!("● {}", tr("Grabar"))),
                    (Accion::Cerrar, tr("Cancelar").into()),
                ]
            } else {
                let mut v: Vec<(Accion, String)> = HERRS.iter().map(|(h, n)| (Accion::Herr(*h), tr(n).to_string())).collect();
                v.extend((0..COLORES.len()).map(|i| (Accion::Color(i), String::new())));
                v.extend((0..3).map(|i| (Accion::Grosor(i), String::new())));
                v.extend([
                    (Accion::Deshacer, "↶".into()),
                    (Accion::Herr(Herr::Gotas), tr("Copiar un color").into()),
                    (Accion::Texto, tr("Copiar texto").into()),
                    (Accion::Larga, tr("Captura larga").into()),
                    (Accion::Esperar, tr("Esperar…").into()),
                    (Accion::Fijar, tr("Fijar").into()),
                    (Accion::Guardar, tr("Guardar").into()),
                    (Accion::Grabar, format!("● {}", tr("Grabar"))),
                    (Accion::Copiar, tr("Copiar").into()),
                    (Accion::Cerrar, "✕".into()),
                ]);
                v
            };
            let alto = px(36.0);
            let pad = px(6.0);
            let anchos: Vec<i32> = items.iter().map(|(a, t)| if matches!(a, Accion::Color(_) | Accion::Grosor(_)) { px(22.0) } else { ancho_texto(dc, t, e.fuente) + px(22.0) }).collect();
            let mon = e.monitores.iter().find(|r| dentro(r, POINT { x: (z.left + z.right) / 2, y: (z.top + z.bottom) / 2 })).copied().unwrap_or(rect(0, 0, w, h));
            // Las herramientas arriba y lo que se hace con la captura abajo; si no cabe, mas filas.
            let cabe = mon.right - mon.left - pad * 4;
            let mut filas: Vec<Vec<usize>> = vec![Vec::new()];
            let mut largo = pad;
            for (i, (a, _)) in items.iter().enumerate() {
                if largo + anchos[i] + pad > cabe || *a == Accion::Herr(Herr::Gotas) {
                    filas.push(Vec::new());
                    largo = pad;
                }
                largo += anchos[i] + pad;
                filas.last_mut().unwrap().push(i);
            }
            let mide = |f: &Vec<usize>| f.iter().map(|i| anchos[*i] + pad).sum::<i32>() + pad;
            let total = filas.iter().map(mide).max().unwrap_or(0);
            let alto_total = (alto + pad) * filas.len() as i32 + pad;
            let bx = ((z.left + z.right) / 2 - total / 2).min(mon.right - total - pad).max(mon.left + pad);
            let by = if z.bottom + alto_total + px(14.0) < mon.bottom {
                z.bottom + px(10.0)
            } else if z.top - alto_total - px(14.0) > mon.top {
                z.top - alto_total - px(10.0)
            } else {
                z.bottom.min(mon.bottom) - alto_total - px(10.0)
            };
            let fondo = rect(bx, by, bx + total, by + alto_total);
            caja(dc, fondo, px(16.0), COLORREF(0x00201C1A), Some(COLORREF(0x00403A36)));
            let lugares = filas.iter().enumerate().flat_map(|(k, f)| {
                let mut x = bx + (total - mide(f)) / 2 + pad;
                let y = by + pad + (alto + pad) * k as i32;
                f.iter().map(|i| { let r = rect(x, y, x + anchos[*i], y + alto); x += anchos[*i] + pad; (*i, r) }).collect::<Vec<_>>()
            });
            for (i, r) in lugares.collect::<Vec<_>>() {
                let (a, t) = &items[i];
                let sobre = dentro(&r, e.mouse);
                match a {
                    Accion::Color(i) => {
                        let c = px(9.0);
                        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        if *i == e.color {
                            caja(dc, rect(cx - c - px(3.0), cy - c - px(3.0), cx + c + px(3.0), cy + c + px(3.0)), c * 3, COLORREF(0x00F0F0F0), None);
                        }
                        caja(dc, rect(cx - c, cy - c, cx + c, cy + c), c * 2, COLORES[*i], Some(COLORREF(0x00606060)));
                    }
                    Accion::Grosor(i) => {
                        let c = px([2.5, 5.0, 8.0][*i]);
                        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        if *i == e.grosor {
                            caja(dc, rect(r.left, r.top + px(5.0), r.right, r.bottom - px(5.0)), px(12.0), COLORREF(0x00504842), None);
                        }
                        caja(dc, rect(cx - c, cy - c, cx + c, cy + c), c * 2, COLORREF(0x00F0F0F0), None);
                    }
                    _ => {
                        let activo = match a {
                            Accion::Herr(h) => *h == e.herr,
                            Accion::Sonido => crate::grabar::SONIDO.load(Ordering::Relaxed),
                            Accion::Micro => crate::grabar::MICROFONO.load(Ordering::Relaxed),
                            Accion::Sesenta => crate::grabar::SESENTA.load(Ordering::Relaxed),
                            Accion::Gif => crate::grabar::GIF.load(Ordering::Relaxed),
                            Accion::Clics => crate::grabar::CLICS.load(Ordering::Relaxed),
                            _ => false,
                        };
                        let principal = *a == Accion::Copiar;
                        if *a == Accion::Grabar && e.video {
                            caja(dc, r, px(12.0), if sobre { COLORREF(0x005560FF) } else { COLORREF(0x00303BFF) }, None);
                        } else if principal {
                            caja(dc, r, px(12.0), if sobre { COLORREF(0x009BE36A) } else { ACENTO }, None);
                        } else if activo {
                            caja(dc, r, px(12.0), COLORREF(0x00504842), None);
                        } else if sobre {
                            caja(dc, r, px(12.0), COLORREF(0x00383330), None);
                        }
                        texto(dc, t, r, if principal { COLORREF(0x00101010) } else { COLORREF(0x00F0F0F0) }, e.fuente, true);
                    }
                }
                e.botones.push((*a, r));
            }
        }
    }
    // El cuentagotas: una lupa junto al mouse con el color del centro.
    if e.herr == Herr::Gotas && !e.botones.iter().any(|(_, r)| dentro(r, e.mouse)) {
        let (n, k) = (11, px(11.0).max(4));
        let lado = n * k;
        let m = e.mouse;
        let x = if m.x + px(24.0) + lado > w { m.x - px(24.0) - lado } else { m.x + px(24.0) };
        let y = if m.y + px(24.0) + lado + px(30.0) > h { m.y - px(54.0) - lado } else { m.y + px(24.0) };
        caja(dc, rect(x - 3, y - 3, x + lado + 3, y + lado + px(30.0)), px(8.0), COLORREF(0x00201C1A), Some(COLORREF(0x00606060)));
        SetStretchBltMode(dc, COLORONCOLOR);
        let _ = StretchBlt(dc, x, y, lado, lado, e.dc_full, m.x - n / 2, m.y - n / 2, n, n, SRCCOPY);
        let c = GetPixel(e.dc_full, m.x, m.y);
        let q = rect(x + n / 2 * k, y + n / 2 * k, x + (n / 2 + 1) * k, y + (n / 2 + 1) * k);
        caja(dc, rect(q.left - 1, q.top - 1, q.right + 2, q.bottom + 2), 0, c, Some(contraste(c)));
        caja(dc, rect(x + px(6.0), y + lado + px(8.0), x + px(20.0), y + lado + px(22.0)), px(4.0), c, Some(COLORREF(0x00808080)));
        texto(dc, &hex(c), rect(x + px(28.0), y + lado, x + lado, y + lado + px(30.0)), COLORREF(0x00F0F0F0), e.fuente_chica, false);
    }
    if let Some(a) = &e.aviso {
        let r = rect(w / 2 - px(160.0), h - px(80.0), w / 2 + px(160.0), h - px(44.0));
        caja(dc, r, px(18.0), COLORREF(0x00201C1A), None);
        texto(dc, a, r, COLORREF(0x00F0F0F0), e.fuente_chica, true);
    }
    let _ = BitBlt(hdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, viejo);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(dc);
}

// ---------------------------------------------------------------------------------------------
// Fijar: la captura flotando encima de todo
// ---------------------------------------------------------------------------------------------

thread_local! {
    static FIJADA: RefCell<Option<(HDC, HBITMAP, i32, i32)>> = const { RefCell::new(None) };
}

fn fijar(px: Vec<u8>, w: i32, h: i32, x: i32, y: i32) {
    unsafe {
        let (bmp, bits) = dib(w, h);
        if bits.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits, px.len());
        let pantalla = GetDC(None);
        let dc = CreateCompatibleDC(pantalla);
        ReleaseDC(None, pantalla);
        SelectObject(dc, bmp);
        FIJADA.with(|f| *f.borrow_mut() = Some((dc, bmp, w, h)));
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let clase = w!("VantelRecorteFijado");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_fijada), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, clase, PCWSTR::null(), WS_POPUP | WS_BORDER, x, y, w + 2, h + 2, None, None, hinst, None) else { return };
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        FIJADA.with(|f| {
            if let Some((dc, bmp, _, _)) = f.borrow_mut().take() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bmp);
            }
        });
    }
}

unsafe extern "system" fn proc_fijada(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            FIJADA.with(|f| {
                if let Some((dc, _, w, h)) = *f.borrow() {
                    let mut r = RECT::default();
                    let _ = GetClientRect(hwnd, &mut r);
                    SetStretchBltMode(hdc, HALFTONE);
                    let _ = StretchBlt(hdc, 0, 0, r.right, r.bottom, dc, 0, 0, w, h, SRCCOPY);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        // Se arrastra desde cualquier parte.
        WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
        // Doble clic o clic derecho la cierran; la rueda cambia el tamano.
        WM_NCLBUTTONDBLCLK | WM_NCRBUTTONUP => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let f = if d > 0.0 { 1.1 } else { 1.0 / 1.1 };
            let (w, h) = (((r.right - r.left) as f32 * f) as i32, ((r.bottom - r.top) as f32 * f) as i32);
            if w > 40 && h > 30 {
                let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => {
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Guarda en PNG lo que dibuje `f` (para las pruebas).
#[cfg(test)]
pub(crate) unsafe fn foto(ruta: &std::path::Path, w: i32, h: i32, f: impl FnOnce(HDC)) {
    let (bmp, _) = dib(w, h);
    let dc = CreateCompatibleDC(None);
    let v = SelectObject(dc, bmp);
    f(dc);
    SelectObject(dc, v);
    crate::imagenes::guardar_png(ruta, w as u32, h as u32, &pixeles(bmp, w, h)).unwrap();
    let _ = DeleteDC(dc);
    let _ = DeleteObject(bmp);
}

/// El recorte con una zona elegida, como foto y como video, sin abrirlo.
#[cfg(test)]
pub(crate) unsafe fn foto_video(ruta: &std::path::Path) {
    let (w, h) = (1800, 900);
    let fuente = |tam: i32, peso: i32| CreateFontW(-tam, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI Variable Text"));
    let (dc_full, dc_dim) = (CreateCompatibleDC(None), CreateCompatibleDC(None));
    let (bmp_full, bmp_dim) = (dib(w, h).0, dib(w, h).0);
    SelectObject(dc_full, bmp_full);
    SelectObject(dc_dim, bmp_dim);
    let mut e = Estado { hwnd: HWND::default(), video: true, ox: 0, oy: 0, w, h, dc_full, dc_dim, bmp_full, bmp_dim, sel: Some(rect(400, 50, 1400, 330)), desde: None, mover: None, herr: Herr::Zona, color: 0, grosor: 1, trazos: Vec::new(), actual: None, ventanas: Vec::new(), monitores: vec![rect(0, 0, w, h)], mouse: POINT::default(), botones: Vec::new(), s: 1.5, fuente: fuente(19, 600), fuente_chica: fuente(18, 400), aviso: None };
    foto(ruta, w, h, |dc| {
        pintar(&mut e, dc);
        assert!(e.botones.iter().any(|b| b.0 == Accion::Micro));
        // Debajo, la de foto.
        let abajo = CreateCompatibleDC(None);
        let b = dib(w, h).0;
        SelectObject(abajo, b);
        e.video = false;
        pintar(&mut e, abajo);
        let _ = BitBlt(dc, 0, 450, w, 450, abajo, 0, 0, SRCCOPY);
        let _ = DeleteDC(abajo);
        let _ = DeleteObject(b);
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Cada anotacion hace lo suyo sobre un fondo a rayas; deja una foto en VANTEL_FOTOS.
    #[test]
    fn anotar_sobre_la_captura() {
        crate::i18n::fijar("es");
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let (w, h) = (1500, 760);
            let fuente = |tam: i32, peso: i32| CreateFontW(-tam, 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, 0, w!("Segoe UI Variable Text"));
            let (dc_full, dc_dim) = (CreateCompatibleDC(None), CreateCompatibleDC(None));
            let ((bmp_full, bits), bmp_dim) = (dib(w, h), dib(w, h).0);
            // Rayas verticales de 2 pixeles: el peor caso para esconder.
            let px = std::slice::from_raw_parts_mut(bits, (w * h * 4) as usize);
            px.chunks_exact_mut(4).enumerate().for_each(|(i, p)| p.copy_from_slice(&[if i as i32 % w / 2 % 2 == 0 { 0 } else { 255 }; 4]));
            SelectObject(dc_full, bmp_full);
            SelectObject(dc_dim, bmp_dim);
            let z = rect(200, 60, 1300, 560);
            let t = |herr, c: usize, a: (i32, i32), b: (i32, i32), grosor, texto: &str| Trazo { herr, color: COLORES[c], pts: vec![POINT { x: a.0, y: a.1 }, POINT { x: b.0, y: b.1 }], grosor, texto: texto.into() };
            let trazos = vec![
                t(Herr::Tapar, 6, (240, 100), (440, 200), 1, ""),
                t(Herr::Difuminar, 0, (480, 100), (680, 200), 1, ""),
                t(Herr::Letras, 0, (240, 260), (240, 260), 2, "Revisa esto\nantes del lunes"),
                t(Herr::Numero, 4, (900, 150), (900, 150), 2, "1"),
                t(Herr::Numero, 2, (980, 150), (980, 150), 0, "2"),
                t(Herr::Flecha, 0, (1200, 300), (960, 180), 2, ""),
                t(Herr::Rect, 3, (760, 320), (1100, 480), 0, ""),
                t(Herr::Marcador, 0, (760, 520), (1100, 520), 2, ""),
            ];
            let mut e = Estado { hwnd: HWND::default(), video: false, ox: 0, oy: 0, w, h, dc_full, dc_dim, bmp_full, bmp_dim, sel: Some(z), desde: None, mover: None, herr: Herr::Letras, color: 0, grosor: 1, trazos, actual: None, ventanas: Vec::new(), monitores: vec![rect(0, 0, w, h)], mouse: POINT { x: 30, y: 30 }, botones: Vec::new(), s: 1.0, fuente: fuente(13, 600), fuente_chica: fuente(12, 400), aviso: None };
            let (bmp, cw, ch) = componer(&e, z);
            let px = pixeles(bmp, cw, ch);
            let en = |x: i32, y: i32| &px[(((y - z.top) * cw + x - z.left) * 4) as usize..][..3];
            assert!((241..439).all(|x| en(x, 150) == [0x10, 0x10, 0x10]), "se ve algo por debajo de lo tapado");
            // Difuminado: cuadros lisos y las rayas ya no se distinguen.
            assert!((481..678).all(|x| en(x, 150)[0].abs_diff(en(x + 1, 150)[0]) < 40 && (60..200).contains(&en(x, 150)[0])));
            assert_eq!(en(900, 132), [0xFF, 0x8A, 0x0A]);
            assert_eq!(en(760, 400), [0x71, 0xD1, 0x2E]);
            let rojos = (240..500).flat_map(|x| (260..340).map(move |y| (x, y))).filter(|p| en(p.0, p.1) == [0x30, 0x3B, 0xFF] || en(p.0, p.1)[2] > 230 && en(p.0, p.1)[1] < 80).count();
            assert!(rojos > 800, "no se escribio: {rojos}");
            let _ = DeleteObject(bmp);
            assert_eq!(hex(COLORREF(0x000A84FF)), "#FF840A");
            // Todos los botones quedan dentro de la pantalla y ninguno encima de otro, tambien en una chica.
            for ancho in [1500, 900] {
                e.monitores = vec![rect(0, 0, ancho, h)];
                e.sel = Some(rect(100, 60, ancho - 100, 560));
                let dc = CreateCompatibleDC(None);
                let b = dib(w, h).0;
                let v = SelectObject(dc, b);
                pintar(&mut e, dc);
                assert!(e.botones.len() > 25);
                for (i, (_, r)) in e.botones.iter().enumerate() {
                    assert!(r.left >= 0 && r.right <= ancho && r.bottom <= h, "fuera de la pantalla");
                    assert!(e.botones[i + 1..].iter().all(|(_, q)| q.left >= r.right || q.right <= r.left || q.top >= r.bottom || q.bottom <= r.top), "botones encimados");
                }
                SelectObject(dc, v);
                if let Some(d) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) {
                    crate::imagenes::guardar_png(&d.join(format!("recorte-{ancho}.png")), w as u32, h as u32, &pixeles(b, w, h)).unwrap();
                }
                let _ = DeleteDC(dc);
                let _ = DeleteObject(b);
            }
        }
    }
}

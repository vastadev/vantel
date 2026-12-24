//! Recorte de pantalla de Vantel (reemplaza Windows + Shift + S e Imprimir pantalla).
//!
//! - La pantalla se congela al abrir: lo que se ve es lo que se captura (menus y avisos incluidos).
//! - Arrastrar elige una zona; un clic sin arrastrar toma la ventana bajo el mouse; F toma la
//!   pantalla entera donde esta el mouse. Arrastrar dentro de la zona la mueve.
//! - Anotar sobre la zona: lapiz, rectangulo, flecha y marcador, en cuatro colores. Ctrl+Z deshace.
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
}

#[derive(Clone)]
struct Trazo {
    herr: Herr,
    color: COLORREF,
    pts: Vec<POINT>,
}

#[derive(Clone, Copy, PartialEq)]
enum Accion {
    Herr(Herr),
    Color(usize),
    Deshacer,
    Texto,
    Fijar,
    Guardar,
    Copiar,
    Cerrar,
    /// Pasa a grabar (desde la foto) o empieza.
    Grabar,
    Sonido,
    Micro,
}

const COLORES: [COLORREF; 4] = [COLORREF(0x003B30FF), COLORREF(0x0000D7FF), COLORREF(0x0071D12E), COLORREF(0x00FF8A0A)];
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
                } else if let Some(t) = e.actual.as_mut() {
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
                    (h, Some(s)) if dentro(&s, p) => e.actual = Some(Trazo { herr: h, color: COLORES[e.color], pts: vec![p, p] }),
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
                if let Some(t) = e.actual.take() {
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
                x if (b'1' as u16..=b'5' as u16).contains(&x) && !con(|e| e.video).unwrap_or(false) => {
                    let h = [Herr::Zona, Herr::Lapiz, Herr::Rect, Herr::Flecha, Herr::Marcador][(x - b'1' as u16) as usize];
                    hacer(hwnd, Accion::Herr(h));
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
        dibujar_trazo(dc, t, -s.left, -s.top, e.s);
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
    let mut t = String::new();
    for l in r.Lines().ok()? {
        t.push_str(&l.Text().ok()?.to_string_lossy());
        t.push('\n');
    }
    Some(t)
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

unsafe fn dibujar_trazo(dc: HDC, t: &Trazo, dx: i32, dy: i32, s: f32) {
    let pts: Vec<POINT> = t.pts.iter().map(|p| POINT { x: p.x + dx, y: p.y + dy }).collect();
    if pts.is_empty() {
        return;
    }
    let ancho = match t.herr {
        Herr::Marcador => (18.0 * s) as i32,
        _ => (3.0 * s).max(2.0) as i32,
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
            let largo = 16.0 * s;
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
        for t in e.trazos.iter().chain(e.actual.iter()) {
            dibujar_trazo(dc, t, 0, 0, s);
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
        let t = tr("Arrastra para elegir una zona · Clic: ventana · F: pantalla entera · Esc: salir");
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
                    (Accion::Grabar, format!("● {}", tr("Grabar"))),
                    (Accion::Cerrar, tr("Cancelar").into()),
                ]
            } else { vec![
                (Accion::Herr(Herr::Zona), tr("Mover").into()),
                (Accion::Herr(Herr::Lapiz), tr("Lápiz").into()),
                (Accion::Herr(Herr::Rect), tr("Rectángulo").into()),
                (Accion::Herr(Herr::Flecha), tr("Flecha").into()),
                (Accion::Herr(Herr::Marcador), tr("Marcador").into()),
                (Accion::Color(0), String::new()),
                (Accion::Color(1), String::new()),
                (Accion::Color(2), String::new()),
                (Accion::Color(3), String::new()),
                (Accion::Deshacer, "↶".into()),
                (Accion::Texto, tr("Copiar texto").into()),
                (Accion::Fijar, tr("Fijar").into()),
                (Accion::Guardar, tr("Guardar").into()),
                (Accion::Grabar, format!("● {}", tr("Grabar"))),
                (Accion::Copiar, tr("Copiar").into()),
                (Accion::Cerrar, "✕".into()),
            ] };
            let alto = px(36.0);
            let pad = px(6.0);
            let anchos: Vec<i32> = items.iter().map(|(a, t)| if matches!(a, Accion::Color(_)) { px(22.0) } else { ancho_texto(dc, t, e.fuente) + px(22.0) }).collect();
            let total: i32 = anchos.iter().sum::<i32>() + pad * (items.len() as i32 + 1);
            let mon = e.monitores.iter().find(|r| dentro(r, POINT { x: (z.left + z.right) / 2, y: (z.top + z.bottom) / 2 })).copied().unwrap_or(rect(0, 0, w, h));
            let bx = ((z.left + z.right) / 2 - total / 2).min(mon.right - total - pad).max(mon.left + pad);
            let by = if z.bottom + alto + px(20.0) < mon.bottom {
                z.bottom + px(10.0)
            } else if z.top - alto - px(20.0) > mon.top {
                z.top - alto - px(2.0) - pad * 2 - px(8.0)
            } else {
                z.bottom - alto - pad * 2 - px(10.0)
            };
            let fondo = rect(bx, by, bx + total, by + alto + pad * 2);
            caja(dc, fondo, px(16.0), COLORREF(0x00201C1A), Some(COLORREF(0x00403A36)));
            let mut x = bx + pad;
            for ((a, t), aw) in items.iter().zip(anchos) {
                let r = rect(x, by + pad, x + aw, by + pad + alto);
                let sobre = dentro(&r, e.mouse);
                match a {
                    Accion::Color(i) => {
                        let c = px(9.0);
                        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        if *i == e.color {
                            caja(dc, rect(cx - c - px(3.0), cy - c - px(3.0), cx + c + px(3.0), cy + c + px(3.0)), c * 3, COLORREF(0x00F0F0F0), None);
                        }
                        caja(dc, rect(cx - c, cy - c, cx + c, cy + c), c * 2, COLORES[*i], None);
                    }
                    _ => {
                        let activo = match a {
                            Accion::Herr(h) => *h == e.herr,
                            Accion::Sonido => crate::grabar::SONIDO.load(Ordering::Relaxed),
                            Accion::Micro => crate::grabar::MICROFONO.load(Ordering::Relaxed),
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
                x += aw + pad;
            }
        }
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
    let mut e = Estado { hwnd: HWND::default(), video: true, ox: 0, oy: 0, w, h, dc_full, dc_dim, bmp_full, bmp_dim, sel: Some(rect(400, 50, 1400, 330)), desde: None, mover: None, herr: Herr::Zona, color: 0, trazos: Vec::new(), actual: None, ventanas: Vec::new(), monitores: vec![rect(0, 0, w, h)], mouse: POINT::default(), botones: Vec::new(), s: 1.5, fuente: fuente(19, 600), fuente_chica: fuente(18, 400), aviso: None };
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

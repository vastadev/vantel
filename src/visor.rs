//! Vantel Imágenes (`vantel.exe --imagenes [archivo]`): visor de imágenes liviano.
//!
//! Ideas de ImageGlass (GPL-3), escritas de nuevo en Rust y Direct2D: ni código C# ni WPF.
//! - Decodifica con el motor de Windows (WIC), en un hilo aparte: JPEG, PNG, GIF animado, WebP,
//!   HEIC, AVIF, JPEG XL, TIFF, BMP, ICO y RAW de cámara (con las extensiones de Windows).
//! - Pide la imagen al tamaño de la pantalla y la resolución completa solo al acercarse: una foto de
//!   50 megapíxeles no ocupa 200 MB hasta que hace falta. Los píxeles pasan a la tarjeta gráfica y se
//!   sueltan de la memoria.
//! - Precarga la anterior y la siguiente: pasar de una a otra es instantáneo.
//! - Rueda: zoom hacia el mouse. Arrastrar: mover. Doble clic: ajustar o 100 %. Flechas: pasar.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::{fmt, tr};
use crate::render::{self, rect, rgba, Gpu, Surface};

const CLASE: PCWSTR = w!("Vantel_Imagenes");
const WM_LISTO: u32 = WM_APP + 71;
const TIMER_GIF: usize = 1;
const TIMER_MIRAR: usize = 2;
const SIMBOLOS: &str = "Segoe Fluent Icons";
const OCULTAR: Duration = Duration::from_millis(2400);
/// Lado máximo de un mapa de bits de Direct2D en casi todas las tarjetas.
const MAX_LADO: u32 = 16384;
const MINI: u32 = 96;
const TIRA: f32 = 88.0;
const PANEL: f32 = 300.0;

/// Formatos que se ofrecen al abrir y en «Abrir con».
pub const EXTENSIONES: &[&str] = &["jpg", "jpeg", "jfif", "jpe", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl", "ico", "jxr", "wdp", "dds", "qoi", "arw", "cr2", "cr3", "nef", "dng", "orf", "rw2", "raf"];

fn es_imagen(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| EXTENSIONES.contains(&e.as_str()))
}

/// Formatos que pueden traer transparencia: llevan el damero detrás.
fn puede_transparencia(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| ["png", "gif", "webp", "tif", "tiff", "ico", "avif", "heic", "heif", "jxl", "dds", "qoi"].contains(&e.as_str()))
}

// ---------------------------------------------------------------------------------------------
// Decodificar (en otro hilo)
// ---------------------------------------------------------------------------------------------

/// Una imagen ya decodificada, lista para subir a la tarjeta gráfica.
struct Decod {
    ruta: PathBuf,
    /// Tamaño real de la imagen, ya girada según su EXIF.
    w: u32,
    h: u32,
    /// Tamaño de lo decodificado (igual o menor).
    bw: u32,
    bh: u32,
    /// Cuadros BGRA premultiplicados y su duración en ms (uno solo si no es animada).
    cuadros: Vec<(Vec<u8>, u32)>,
    completo: bool,
}

enum Pedido {
    /// (generación, ruta, lado máximo, es la que se mira)
    Imagen(u64, PathBuf, u32, bool),
    Mini(PathBuf),
}

enum Hecho {
    Imagen(u64, bool, Result<Decod, (PathBuf, String)>),
    Mini(PathBuf, Option<(u32, u32, Vec<u8>)>),
}

fn decodificar(ruta: &Path, lado: u32) -> Result<Decod, String> {
    if ruta.extension().is_some_and(|e| e.eq_ignore_ascii_case("qoi")) {
        let i = crate::convertir::imagen::abrir(ruta)?;
        let mut px = i.px;
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            let (r, g, b) = (p[0] as u32 * a / 255, p[1] as u32 * a / 255, p[2] as u32 * a / 255);
            p[0] = b as u8;
            p[1] = g as u8;
            p[2] = r as u8;
        }
        return Ok(Decod { ruta: ruta.into(), w: i.w, h: i.h, bw: i.w, bh: i.h, cuadros: vec![(px, 0)], completo: true });
    }
    let r = || -> windows::core::Result<Decod> {
        unsafe {
            let f = crate::imagenes::fabrica()?;
            let d = f.CreateDecoderFromFilename(&HSTRING::from(ruta.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let n = d.GetFrameCount()?;
            if n > 1 && d.GetContainerFormat()? == GUID_ContainerFormatGif {
                if let Some(a) = animada(&f, &d, ruta) {
                    return Ok(a);
                }
            }
            let c = d.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            c.GetSize(&mut w, &mut h)?;
            let gira = crate::convertir::imagen::orientacion(&c);
            let de_lado = [WICBitmapTransformRotate90.0, WICBitmapTransformRotate270.0].iter().any(|g| gira.0 & 3 == *g);
            let (rw, rh) = if de_lado { (h, w) } else { (w, h) };
            // Achicada a lo que se pide (o al máximo de la tarjeta), nunca agrandada.
            let tope = lado.min(MAX_LADO);
            let e = (tope as f64 / w.max(h) as f64).min(1.0);
            let (nw, nh) = (((w as f64 * e).round() as u32).max(1), ((h as f64 * e).round() as u32).max(1));
            let mut o: IWICBitmapSource = c.cast()?;
            // Si el formato sabe decodificar ya achicado (JPEG lo hace a 1/2, 1/4 y 1/8), se le pide
            // así: nunca se arma la foto entera en memoria solo para achicarla después.
            if (nw, nh) != (w, h) {
                if let Some(chica) = nativa(&f, &c, w, nw, nh) {
                    o = chica;
                }
            }
            let (mut ow, mut oh) = (0, 0);
            o.GetSize(&mut ow, &mut oh)?;
            if (nw, nh) != (ow, oh) {
                let s = f.CreateBitmapScaler()?;
                s.Initialize(&o, nw, nh, WICBitmapInterpolationModeHighQualityCubic)?;
                o = s.cast()?;
            }
            let k = f.CreateFormatConverter()?;
            k.Initialize(&o, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            o = k.cast()?;
            if gira != WICBitmapTransformRotate0 {
                let r = f.CreateBitmapFlipRotator()?;
                let m = f.CreateBitmapFromSource(&o, WICBitmapCacheOnLoad)?;
                r.Initialize(&m, gira)?;
                o = r.cast()?;
            }
            let (mut bw, mut bh) = (0, 0);
            o.GetSize(&mut bw, &mut bh)?;
            let paso = bw as usize * 4;
            let mut px = vec![0u8; paso * bh as usize];
            for (i, t) in px.chunks_mut(paso * 1024).enumerate() {
                let filas = (t.len() / paso) as i32;
                o.CopyPixels(&WICRect { X: 0, Y: i as i32 * 1024, Width: bw as i32, Height: filas }, paso as u32, t)?;
            }
            Ok(Decod { ruta: ruta.into(), w: rw, h: rh, bw, bh, cuadros: vec![(px, 0)], completo: e >= 1.0 })
        }
    };
    r().map_err(|e| {
        let ext = ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "heic" | "heif" => tr("Falta la «Extensión de imagen HEIF» de Microsoft Store.").into(),
            "avif" => tr("Falta la «Extensión AV1» de Microsoft Store.").into(),
            "jxl" => tr("Falta la «Extensión JPEG XL» de Microsoft Store.").into(),
            "arw" | "cr2" | "cr3" | "nef" | "dng" | "orf" | "rw2" | "raf" => tr("Falta la «Extensión de imagen RAW» de Microsoft Store.").into(),
            _ => fmt("No se pudo abrir: {}", &[&e.message()]),
        }
    })
}

/// Decodifica con el escalado propio del formato, al tamaño más chico que no baje de (nw, nh).
unsafe fn nativa(f: &IWICImagingFactory, c: &IWICBitmapFrameDecode, w: u32, nw: u32, nh: u32) -> Option<IWICBitmapSource> {
    let t: IWICBitmapSourceTransform = c.cast().ok()?;
    let (mut tw, mut th) = (nw, nh);
    t.GetClosestSize(&mut tw, &mut th).ok()?;
    // Solo si de verdad achica y no queda por debajo de lo pedido (se vería borrosa).
    if tw >= w || tw < nw || th < nh {
        return None;
    }
    let mut fmt = GUID_WICPixelFormat32bppPBGRA;
    t.GetClosestPixelFormat(&mut fmt).ok()?;
    let info: IWICPixelFormatInfo = f.CreateComponentInfo(&fmt).ok()?.cast().ok()?;
    let bpp = info.GetBitsPerPixel().ok()?;
    let paso = (tw * bpp).div_ceil(32) * 4;
    let mut buf = vec![0u8; (paso * th) as usize];
    t.CopyPixels(std::ptr::null(), tw, th, &fmt, WICBitmapTransformRotate0, paso, &mut buf).ok()?;
    f.CreateBitmapFromMemory(tw, th, &fmt, paso, &buf).ok()?.cast().ok()
}

/// Lee un número de los metadatos de un cuadro.
unsafe fn dato(m: &IWICMetadataQueryReader, q: &str) -> Option<u32> {
    let mut p = windows::core::PROPVARIANT::default();
    m.GetMetadataByName(&HSTRING::from(q), &mut p).ok()?;
    u32::try_from(&p).ok()
}

/// Un GIF animado: cada cuadro se compone sobre el lienzo como lo pide el archivo.
unsafe fn animada(f: &IWICImagingFactory, d: &IWICBitmapDecoder, ruta: &Path) -> Option<Decod> {
    let md = d.GetMetadataQueryReader().ok()?;
    let c0 = d.GetFrame(0).ok()?;
    let (mut fw, mut fh) = (0, 0);
    c0.GetSize(&mut fw, &mut fh).ok()?;
    let w = dato(&md, "/logscrdesc/Width").unwrap_or(fw).max(1);
    let h = dato(&md, "/logscrdesc/Height").unwrap_or(fh).max(1);
    let n = d.GetFrameCount().ok()?;
    // Tope de memoria: si no cabe, se muestra quieta.
    if (w as u64 * h as u64 * 4 * n as u64) > 400 << 20 || n > 1000 {
        return None;
    }
    let mut lienzo = vec![0u8; (w * h * 4) as usize];
    let mut cuadros = Vec::with_capacity(n as usize);
    for i in 0..n {
        let c = d.GetFrame(i).ok()?;
        let m = c.GetMetadataQueryReader().ok()?;
        let (x0, y0) = (dato(&m, "/imgdesc/Left").unwrap_or(0), dato(&m, "/imgdesc/Top").unwrap_or(0));
        // Centésimas de segundo; los navegadores suben los muy cortos a 100 ms.
        let demora = dato(&m, "/grctlext/Delay").map(|v| v * 10).filter(|v| *v >= 20).unwrap_or(100);
        let disposicion = dato(&m, "/grctlext/Disposal").unwrap_or(0);
        let (mut cw, mut ch) = (0, 0);
        c.GetSize(&mut cw, &mut ch).ok()?;
        let k = f.CreateFormatConverter().ok()?;
        k.Initialize(&c, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (cw * ch * 4) as usize];
        k.CopyPixels(std::ptr::null(), cw * 4, &mut px).ok()?;
        let antes = (disposicion == 3).then(|| lienzo.clone());
        for y in 0..ch.min(h.saturating_sub(y0)) {
            for x in 0..cw.min(w.saturating_sub(x0)) {
                let s = ((y * cw + x) * 4) as usize;
                let a = px[s + 3] as u32;
                if a == 0 {
                    continue;
                }
                let t = (((y + y0) * w + x + x0) * 4) as usize;
                for k in 0..4 {
                    lienzo[t + k] = (px[s + k] as u32 + lienzo[t + k] as u32 * (255 - a) / 255) as u8;
                }
            }
        }
        cuadros.push((lienzo.clone(), demora));
        match disposicion {
            2 => {
                for y in y0..(y0 + ch).min(h) {
                    let a = ((y * w + x0) * 4) as usize;
                    let b = ((y * w + (x0 + cw).min(w)) * 4) as usize;
                    lienzo[a..b].fill(0);
                }
            }
            3 => lienzo = antes.unwrap_or(lienzo),
            _ => {}
        }
    }
    Some(Decod { ruta: ruta.into(), w, h, bw: w, bh: h, cuadros, completo: true })
}

/// El hilo que decodifica. Lo viejo (de una imagen que ya se pasó) se salta.
fn obrero(rx: Receiver<Pedido>, hecho: Arc<Mutex<Vec<Hecho>>>, gen: Arc<AtomicU64>, hwnd: isize) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let avisar = |h: Hecho| {
        hecho.lock().unwrap_or_else(|e| e.into_inner()).push(h);
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_LISTO, WPARAM(0), LPARAM(0));
        }
    };
    while let Ok(p) = rx.recv() {
        // Primero lo que se mira; las miniaturas esperan.
        let mut cola = vec![p];
        cola.extend(rx.try_iter());
        cola.sort_by_key(|p| match p {
            Pedido::Imagen(_, _, _, true) => 0,
            Pedido::Imagen(..) => 1,
            Pedido::Mini(_) => 2,
        });
        for p in cola {
            match p {
                Pedido::Imagen(g, ruta, lado, mirada) => {
                    if g < gen.load(Relaxed) {
                        continue;
                    }
                    let r = decodificar(&ruta, lado).map_err(|e| (ruta, e));
                    avisar(Hecho::Imagen(g, mirada, r));
                }
                Pedido::Mini(ruta) => {
                    let m = crate::imagenes::mini_de_archivo(&ruta.to_string_lossy(), MINI).map(|m| {
                        // De RGBA a BGRA.
                        let mut px = m.px;
                        for p in px.chunks_exact_mut(4) {
                            p.swap(0, 2);
                        }
                        (m.w as u32, m.h as u32, px)
                    });
                    avisar(Hecho::Mini(ruta, m));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ventana
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zona {
    Enviar,
    Anterior,
    Siguiente,
    Alejar,
    Acercar,
    Ajustar,
    Real,
    Girar,
    Papelera,
    Info,
    Tira,
    Completa,
    Abrir,
    Carpeta,
    Copiar,
    Mini(usize),
}

struct Mostrada {
    ruta: PathBuf,
    w: u32,
    h: u32,
    bmps: Vec<(ID2D1Bitmap1, u32)>,
    completo: bool,
    bw: u32,
}

struct Visor {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    lista: Vec<PathBuf>,
    idx: usize,
    actual: Option<Mostrada>,
    cuadro: usize,
    /// Decodificada por adelantado (la que viene en la dirección en que se avanza), ya en la tarjeta.
    vecinas: Vec<Mostrada>,
    /// Hacia dónde se viene pasando: +1 adelante, -1 atrás.
    sentido: i32,
    error: Option<String>,
    cargando: bool,
    pedir: Sender<Pedido>,
    hecho: Arc<Mutex<Vec<Hecho>>>,
    gen: Arc<AtomicU64>,
    /// None = ajustada a la ventana.
    zoom: Option<f32>,
    /// Desplazamiento del centro de la imagen respecto del centro del área (px de pantalla).
    desp: (f32, f32),
    giro: u32,
    arrastre: Option<(f32, f32, f32, f32)>,
    raton: (f32, f32),
    movido: Instant,
    hover: Option<Zona>,
    zonas: Vec<(D2D_RECT_F, Zona)>,
    info: bool,
    tira: bool,
    minis: HashMap<PathBuf, Option<ID2D1Bitmap1>>,
    pedidas: std::collections::HashSet<PathBuf>,
    completa: Option<(WINDOWPLACEMENT, i32)>,
    aviso: Option<(String, Instant)>,
    damero: Option<ID2D1BitmapBrush>,
    detalles: Option<(PathBuf, Vec<(String, String)>)>,
}

thread_local! {
    static V: RefCell<Option<Visor>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Visor) -> R) -> Option<R> {
    V.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

fn nombre(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

/// Las imágenes de la misma carpeta, en orden natural de nombre.
fn vecinos(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = p.parent().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.flatten().map(|e| e.path()).filter(|p| es_imagen(p)).collect()).unwrap_or_default();
    v.sort_by(|a, b| crate::explorador::datos::natural(&nombre(a), &nombre(b)));
    if !v.iter().any(|x| x == p) {
        v.insert(0, p.to_path_buf());
    }
    v
}

/// Barra de titulo de Windows con los colores del tema.
unsafe fn pintar_marco(hwnd: HWND) {
    let t = crate::tema::t();
    let fondo = fondo_color(&t);
    let rgb = |c: D2D1_COLOR_F| (c.r * 255.0) as u32 | ((c.g * 255.0) as u32) << 8 | ((c.b * 255.0) as u32) << 16;
    let (oscuro, cap, txt) = (!t.claro as i32, rgb(fondo), rgb(t.texto));
    let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
    let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(35), &cap as *const _ as *const _, 4);
    let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(36), &txt as *const _ as *const _, 4);
}

pub fn ejecutar() {
    let cfg = crate::config::cargar();
    crate::tema::fijar(&cfg.barra.estilo);
    let pedido = std::env::args().skip(1).map(|a| a.trim_matches('"').to_string()).find(|a| !a.starts_with("--"));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        crate::menus_segun_tema(true);
        let Ok(gpu) = Gpu::new() else { return };
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(12 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_ACCEPTFILES, CLASE, crate::i18n::w("Vantel Imágenes"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1100, 720, None, None, hinst, None) else { return };
        pintar_marco(hwnd);
        DragAcceptFiles(hwnd, true);
        crate::asociaciones::nombrar_ventana(hwnd);
        let dpi = crate::aspecto::dpi(hwnd);
        let (tx, rx) = channel();
        let hecho: Arc<Mutex<Vec<Hecho>>> = Default::default();
        let gen = Arc::new(AtomicU64::new(0));
        {
            let (h2, g2, hw) = (hecho.clone(), gen.clone(), hwnd.0 as isize);
            std::thread::spawn(move || obrero(rx, h2, g2, hw));
        }
        let v = Visor {
            hwnd,
            gpu,
            surface: None,
            dpi,
            lista: Vec::new(),
            idx: 0,
            actual: None,
            cuadro: 0,
            vecinas: Vec::new(),
            sentido: 1,
            error: None,
            cargando: false,
            pedir: tx,
            hecho,
            gen,
            zoom: None,
            desp: (0.0, 0.0),
            giro: 0,
            arrastre: None,
            raton: (-1.0, -1.0),
            movido: Instant::now(),
            hover: None,
            zonas: Vec::new(),
            info: false,
            tira: false,
            minis: HashMap::new(),
            pedidas: Default::default(),
            completa: None,
            aviso: None,
            damero: None,
            detalles: None,
        };
        V.with(|c| *c.borrow_mut() = Some(v));
        let m = monitor(hwnd).rcWork;
        let (an, al) = ((1100.0 * dpi).min((m.right - m.left) as f32 * 0.9), (720.0 * dpi).min((m.bottom - m.top) as f32 * 0.9));
        let _ = SetWindowPos(hwnd, None, m.left + ((m.right - m.left) as f32 - an) as i32 / 2, m.top + ((m.bottom - m.top) as f32 - al) as i32 / 2, an as i32, al as i32, SWP_NOZORDER);
        if let Some(p) = pedido {
            abrir(PathBuf::from(p));
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        crate::aspecto::seguir_ventana(hwnd);
        SetTimer(hwnd, TIMER_MIRAR, 250, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    V.with(|v| *v.borrow_mut() = None);
}

fn fondo_color(t: &crate::tema::Tema) -> D2D1_COLOR_F {
    // El contenido manda: un fondo apenas más oscuro que la ventana del tema.
    let b = crate::tema::lleno(t.panel_abajo);
    if t.claro {
        b
    } else {
        rgba(b.r * 0.72, b.g * 0.72, b.b * 0.72, 1.0)
    }
}

fn monitor(h: HWND) -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi
}

/// Lado que se pide para mirar: el más largo de la pantalla.
fn lado_pantalla(h: HWND) -> u32 {
    let m = monitor(h).rcMonitor;
    (m.right - m.left).max(m.bottom - m.top).max(1024) as u32
}

fn tam(h: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    ((r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32)
}

fn repintar() {
    if let Some(h) = con(|v| v.hwnd) {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, false);
        }
    }
}

fn avisar(v: &mut Visor, t: impl Into<String>) {
    v.aviso = Some((t.into(), Instant::now()));
}

// ---------------------------------------------------------------------------------------------
// Abrir y pasar
// ---------------------------------------------------------------------------------------------

fn abrir(p: PathBuf) {
    let lista = vecinos(&p);
    let i = lista.iter().position(|x| *x == p).unwrap_or(0);
    con(|v| {
        v.lista = lista;
        v.minis.clear();
        v.pedidas.clear();
    });
    ir(i);
}

fn ir(i: usize) {
    con(|v| {
        if v.lista.is_empty() {
            return;
        }
        let i = i.min(v.lista.len() - 1);
        v.idx = i;
        v.zoom = None;
        v.desp = (0.0, 0.0);
        v.giro = 0;
        v.error = None;
        v.detalles = None;
        let ruta = v.lista[i].clone();
        let g = v.gen.fetch_add(1, Relaxed) + 1;
        unsafe {
            let _ = KillTimer(v.hwnd, TIMER_GIF);
            let _ = SetWindowTextW(v.hwnd, &HSTRING::from(format!("{} — {}", nombre(&ruta), tr("Vantel Imágenes"))));
        }
        // Ya decodificada por adelantado: se muestra al tiro.
        if let Some(k) = v.vecinas.iter().position(|d| d.ruta == ruta) {
            let m = v.vecinas.remove(k);
            poner(v, m);
        } else {
            v.actual = None;
            v.cargando = true;
            let _ = v.pedir.send(Pedido::Imagen(g, ruta, lado_pantalla(v.hwnd), true));
        }
        precargar(v, g);
    });
    repintar();
}

/// Pide la que viene (en la dirección en que se avanza) y suelta las demás: cada imagen en la
/// tarjeta gráfica reserva memoria, así que se precarga una sola.
fn precargar(v: &mut Visor, g: u64) {
    let n = v.lista.len();
    if n < 2 {
        return;
    }
    let k = (v.idx as i64 + v.sentido as i64).rem_euclid(n as i64) as usize;
    let cerca: Vec<PathBuf> = vec![v.lista[k].clone()];
    v.vecinas.retain(|d| cerca.contains(&d.ruta));
    for r in cerca {
        if !v.vecinas.iter().any(|d| d.ruta == r) && v.actual.as_ref().is_none_or(|a| a.ruta != r) {
            let _ = v.pedir.send(Pedido::Imagen(g, r, lado_pantalla(v.hwnd), false));
        }
    }
}

/// Sube los cuadros a la tarjeta gráfica; los píxeles se sueltan de la memoria al salir.
fn subir(v: &mut Visor, d: Decod) -> Option<Mostrada> {
    let s = superficie(v)?;
    let bmps: Vec<(ID2D1Bitmap1, u32)> = d.cuadros.iter().filter_map(|(px, ms)| render::bitmap_bgra(&s.dc, d.bw, d.bh, px).map(|b| (b, *ms))).collect();
    (!bmps.is_empty()).then(|| Mostrada { ruta: d.ruta, w: d.w, h: d.h, completo: d.completo, bw: d.bw.max(d.bh), bmps })
}

fn mostrar(v: &mut Visor, d: Decod) {
    match subir(v, d) {
        Some(m) => poner(v, m),
        None => v.error = Some(tr("La tarjeta gráfica no pudo mostrar esta imagen.").into()),
    }
}

fn poner(v: &mut Visor, m: Mostrada) {
    let animada = m.bmps.len() > 1;
    v.actual = Some(m);
    v.cuadro = 0;
    v.cargando = false;
    if animada {
        let ms = v.actual.as_ref().map_or(100, |a| a.bmps[0].1);
        unsafe {
            SetTimer(v.hwnd, TIMER_GIF, ms, None);
        }
    }
}

fn superficie(v: &mut Visor) -> Option<&Surface> {
    let (w, h) = tam(v.hwnd);
    if v.surface.is_none() {
        v.surface = Surface::new(&v.gpu, v.hwnd, w as u32, h as u32).ok();
    }
    let s = v.surface.as_mut()?;
    s.resize(w as u32, h as u32).ok()?;
    v.surface.as_ref()
}

/// Lo que terminó el hilo que decodifica.
fn recibir() {
    con(|v| {
        let hechos: Vec<Hecho> = std::mem::take(&mut *v.hecho.lock().unwrap_or_else(|e| e.into_inner()));
        let g = v.gen.load(Relaxed);
        for h in hechos {
            match h {
                Hecho::Imagen(gh, mirada, r) => {
                    let actual = v.lista.get(v.idx).cloned();
                    match r {
                        Ok(d) if Some(&d.ruta) == actual.as_ref() && (mirada || v.actual.is_none()) => {
                            // Una versión más nítida de la misma conserva el zoom y la posición.
                            mostrar(v, d);
                        }
                        Ok(d) if gh == g && !mirada => {
                            if v.vecinas.is_empty() {
                                if let Some(m) = subir(v, d) {
                                    v.vecinas.push(m);
                                }
                            }
                        }
                        Err((ruta, e)) if Some(&ruta) == actual.as_ref() && mirada => {
                            v.cargando = false;
                            v.actual = None;
                            v.error = Some(e);
                        }
                        _ => {}
                    }
                }
                Hecho::Mini(ruta, m) => {
                    let b = m.and_then(|(w, h, px)| superficie(v).and_then(|s| render::bitmap_bgra(&s.dc, w, h, &px)));
                    if v.minis.len() > 400 {
                        v.minis.clear();
                        v.pedidas.clear();
                    }
                    v.minis.insert(ruta, b);
                }
            }
        }
    });
    repintar();
}

/// Al acercarse más allá de lo decodificado, se pide la imagen completa.
fn pedir_nitida(v: &mut Visor, escala: f32) {
    let Some(a) = v.actual.as_ref() else { return };
    if a.completo || a.bmps.len() > 1 {
        return;
    }
    let necesita = (a.w.max(a.h) as f32 * escala) as u32;
    if necesita > a.bw + a.bw / 8 {
        let g = v.gen.load(Relaxed);
        let _ = v.pedir.send(Pedido::Imagen(g, a.ruta.clone(), MAX_LADO, true));
        if let Some(a) = v.actual.as_mut() {
            a.completo = true;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Geometría
// ---------------------------------------------------------------------------------------------

/// Área donde va la imagen (sin el panel de información ni la tira).
fn area(v: &Visor, w: f32, h: f32) -> D2D_RECT_F {
    let d = v.dpi;
    let der = if v.info { PANEL * d } else { 0.0 };
    let abajo = if v.tira { TIRA * d } else { 0.0 };
    rect(0.0, 0.0, w - der, h - abajo)
}

/// Tamaño de la imagen con el giro de la vista.
fn medidas(v: &Visor) -> Option<(f32, f32)> {
    let a = v.actual.as_ref()?;
    Some(if v.giro % 2 == 1 { (a.h as f32, a.w as f32) } else { (a.w as f32, a.h as f32) })
}

fn ajuste(v: &Visor, ar: D2D_RECT_F) -> f32 {
    let Some((iw, ih)) = medidas(v) else { return 1.0 };
    let m = 24.0 * v.dpi;
    // Las chicas no se agrandan: se ven a su tamaño real.
    ((ar.right - ar.left - m) / iw).min((ar.bottom - ar.top - m) / ih).min(1.0).max(0.01)
}

fn escala(v: &Visor, ar: D2D_RECT_F) -> f32 {
    v.zoom.unwrap_or_else(|| ajuste(v, ar))
}

/// Cambia el zoom dejando quieto el punto de la imagen que está bajo (px, py).
fn zoom_en(v: &mut Visor, nuevo: f32, px: f32, py: f32) {
    let (w, h) = tam(v.hwnd);
    let ar = area(v, w, h);
    let viejo = escala(v, ar);
    let nuevo = nuevo.clamp(0.02, 40.0);
    let (cx, cy) = ((ar.left + ar.right) / 2.0 + v.desp.0, (ar.top + ar.bottom) / 2.0 + v.desp.1);
    let k = nuevo / viejo;
    let (ncx, ncy) = (px - (px - cx) * k, py - (py - cy) * k);
    v.desp = (ncx - (ar.left + ar.right) / 2.0, ncy - (ar.top + ar.bottom) / 2.0);
    v.zoom = Some(nuevo);
    limitar(v);
    pedir_nitida(v, nuevo);
    avisar(v, format!("{:.0} %", nuevo * 100.0));
}

/// No deja que la imagen se vaya del todo fuera de la vista.
fn limitar(v: &mut Visor) {
    let (w, h) = tam(v.hwnd);
    let ar = area(v, w, h);
    let Some((iw, ih)) = medidas(v) else { return };
    let e = escala(v, ar);
    let (mx, my) = (((iw * e - (ar.right - ar.left)) / 2.0).max(0.0), ((ih * e - (ar.bottom - ar.top)) / 2.0).max(0.0));
    v.desp = (v.desp.0.clamp(-mx, mx), v.desp.1.clamp(-my, my));
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

fn caja(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b) };
    }
}

fn borde(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), radiusX: radio, radiusY: radio }, &b, 1.0, None) };
    }
}

fn texto(v: &Visor, dc: &ID2D1DeviceContext, s: &str, tam: f32, negrita: bool, r: D2D_RECT_F, c: D2D1_COLOR_F, al: DWRITE_TEXT_ALIGNMENT) {
    let letra = crate::tema::t().fuente;
    if let Ok(f) = render::text_format(&v.gpu.dwrite, letra, tam * v.dpi, negrita) {
        unsafe {
            if let Ok(signo) = v.gpu.dwrite.CreateEllipsisTrimmingSign(&f) {
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &signo);
            }
        }
        render::draw_text(dc, &f, s, r, c, al);
    }
}

fn simbolo(v: &Visor, dc: &ID2D1DeviceContext, s: char, tam: f32, r: D2D_RECT_F, c: D2D1_COLOR_F) {
    if let Ok(f) = render::text_format(&v.gpu.dwrite, SIMBOLOS, tam * v.dpi, false) {
        render::draw_text(dc, &f, &s.to_string(), r, c, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

/// Damero de 2×2 que se repite: muestra dónde la imagen es transparente.
fn damero(v: &mut Visor) -> Option<ID2D1BitmapBrush> {
    if v.damero.is_none() {
        let s = v.surface.as_ref()?;
        let claro = crate::tema::t().claro;
        let (a, b): (u8, u8) = if claro { (255, 232) } else { (58, 44) };
        let px: Vec<u8> = [a, b, b, a].iter().flat_map(|c| [*c, *c, *c, 255]).collect();
        let bmp = render::bitmap_bgra(&s.dc, 2, 2, &px)?;
        let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
        let br = unsafe { s.dc.CreateBitmapBrush(&bmp, Some(&props), None).ok()? };
        let k = 8.0 * v.dpi;
        unsafe { br.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 }) };
        v.damero = Some(br.cast().ok()?);
    }
    v.damero.clone()
}

fn pintar() {
    con(|v| {
        let (w, h) = tam(v.hwnd);
        let Some(s) = superficie(v) else { return };
        let dc = s.dc.clone();
        let damero = damero(v);
        unsafe {
            dc.BeginDraw();
            dibujar(v, &dc, w, h, damero);
            let _ = dc.EndDraw(None, None);
        }
        if let Some(s) = v.surface.as_ref() {
            let _ = s.present();
        }
    });
}

unsafe fn dibujar(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32, damero: Option<ID2D1BitmapBrush>) {
    let t = crate::tema::t();
    let d = v.dpi;
    let tinta = |a: f32| D2D1_COLOR_F { a, ..t.texto };
    dc.Clear(Some(&fondo_color(&t)));
    v.zonas.clear();
    let ar = area(v, w, h);

    // ---- La imagen ----
    if let (Some(a), Some((iw, ih))) = (v.actual.as_ref(), medidas(v)) {
        let e = v.zoom.unwrap_or_else(|| ajuste(v, ar));
        let (cx, cy) = ((ar.left + ar.right) / 2.0 + v.desp.0, (ar.top + ar.bottom) / 2.0 + v.desp.1);
        dc.PushAxisAlignedClip(&ar, D2D1_ANTIALIAS_MODE_ALIASED);
        let visto = rect(cx - iw * e / 2.0, cy - ih * e / 2.0, cx + iw * e / 2.0, cy + ih * e / 2.0);
        // Sombra suave: la foto se apoya sobre el fondo.
        if e < 1.0 || v.zoom.is_none() {
            crate::caracter::sombra(dc, visto, 2.0 * d, d, 1.0);
        }
        if let Some(b) = damero.filter(|_| puede_transparencia(&a.ruta)) {
            dc.FillRectangle(&visto, &b);
        }
        // Girada en la vista alrededor de su centro.
        let giro = windows::Foundation::Numerics::Matrix3x2::rotation(90.0 * v.giro as f32, cx, cy);
        dc.SetTransform(&giro);
        let (dw, dh) = (a.w as f32 * e, a.h as f32 * e);
        let dest = rect(cx - dw / 2.0, cy - dh / 2.0, cx + dw / 2.0, cy + dh / 2.0);
        // Muy cerca, los píxeles se ven como píxeles (para revisar detalles).
        let interp = if e >= 3.0 { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
        let (b, _) = &a.bmps[v.cuadro.min(a.bmps.len() - 1)];
        dc.DrawBitmap(b, Some(&dest), 1.0, interp, None, None);
        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2::identity());
        dc.PopAxisAlignedClip();
    } else if v.cargando {
        texto(v, dc, tr("Abriendo…"), 14.0, false, ar, tinta(0.55), DWRITE_TEXT_ALIGNMENT_CENTER);
    } else if let Some(e) = v.error.clone() {
        let cy = (ar.top + ar.bottom) / 2.0;
        simbolo(v, dc, '\u{E91B}', 40.0, rect(ar.left, cy - 70.0 * d, ar.right, cy - 20.0 * d), tinta(0.35));
        texto(v, dc, tr("No se puede mostrar esta imagen"), 16.0, true, rect(ar.left, cy - 12.0 * d, ar.right, cy + 12.0 * d), tinta(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        texto(v, dc, &e, 13.0, false, rect(ar.left + 24.0 * d, cy + 14.0 * d, ar.right - 24.0 * d, cy + 38.0 * d), tinta(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
    } else {
        // Vacío: qué hacer.
        let cy = (ar.top + ar.bottom) / 2.0;
        let placa = rect((ar.left + ar.right) / 2.0 - 40.0 * d, cy - 110.0 * d, (ar.left + ar.right) / 2.0 + 40.0 * d, cy - 30.0 * d);
        caja(dc, placa, crate::caracter::radio(22.0) * d, tinta(0.06));
        borde(dc, placa, crate::caracter::radio(22.0) * d, tinta(0.08));
        simbolo(v, dc, '\u{EB9F}', 34.0, placa, tinta(0.6));
        texto(v, dc, tr("Arrastra una imagen aquí"), 18.0, true, rect(ar.left, cy - 14.0 * d, ar.right, cy + 14.0 * d), tinta(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
        texto(v, dc, tr("O ábrela con Ctrl+O. Después, las flechas pasan por toda la carpeta."), 13.0, false, rect(ar.left, cy + 16.0 * d, ar.right, cy + 38.0 * d), tinta(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
        let bw = 150.0 * d;
        let rb = rect((ar.left + ar.right - bw) / 2.0, cy + 56.0 * d, (ar.left + ar.right + bw) / 2.0, cy + 92.0 * d);
        let letra = crate::caracter::principal(dc, rb, d, t.acento, t.acento2, v.hover == Some(Zona::Abrir));
        texto(v, dc, tr("Abrir imagen"), 14.0, true, rb, letra, DWRITE_TEXT_ALIGNMENT_CENTER);
        v.zonas.push((rb, Zona::Abrir));
    }

    let visible = v.movido.elapsed() < OCULTAR || v.hover.is_some() || v.actual.is_none();
    // ---- Nombre y posición, arriba a la izquierda ----
    if let Some(p) = v.lista.get(v.idx).cloned() {
        if visible {
            let n = nombre(&p);
            let pos = format!("{} / {}", v.idx + 1, v.lista.len());
            let medida = |s: &str, t: f32, b: bool| render::text_format(&v.gpu.dwrite, crate::tema::t().fuente, t * d, b).map(|f| render::medir(&v.gpu.dwrite, &f, s)).unwrap_or(100.0);
            let an = (medida(&n, 13.0, true) + medida(&pos, 12.0, false) + 44.0 * d).min(ar.right - ar.left - 32.0 * d);
            let r = rect(ar.left + 16.0 * d, ar.top + 14.0 * d, ar.left + 16.0 * d + an, ar.top + 46.0 * d);
            caja(dc, r, crate::caracter::radio(16.0) * d, D2D1_COLOR_F { a: 0.82, ..crate::tema::lleno(t.panel_arriba) });
            borde(dc, r, crate::caracter::radio(16.0) * d, tinta(0.08));
            let pw = medida(&pos, 12.0, false);
            texto(v, dc, &n, 13.0, true, rect(r.left + 14.0 * d, r.top, r.right - pw - 26.0 * d, r.bottom), tinta(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            texto(v, dc, &pos, 12.0, false, rect(r.right - pw - 16.0 * d, r.top, r.right - 12.0 * d, r.bottom), tinta(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    // ---- Barra de herramientas flotante ----
    if visible && !v.lista.is_empty() {
        let completa = v.completa.is_some();
        let botones: [(Zona, char, &str); 14] = [
            (Zona::Anterior, '\u{E76B}', tr("Anterior (←)")),
            (Zona::Siguiente, '\u{E76C}', tr("Siguiente (→)")),
            (Zona::Alejar, '\u{E71F}', tr("Alejar (−)")),
            (Zona::Acercar, '\u{E8A3}', tr("Acercar (+)")),
            (Zona::Ajustar, '\u{E9A6}', tr("Ajustar a la ventana (F)")),
            (Zona::Real, '\u{E71E}', tr("Tamaño real (1)")),
            (Zona::Girar, '\u{E7AD}', tr("Girar (R)")),
            (Zona::Tira, '\u{E8A9}', tr("Miniaturas (T)")),
            (Zona::Info, '\u{E946}', tr("Información (I)")),
            (Zona::Copiar, '\u{E8C8}', tr("Copiar (Ctrl+C)")),
            (Zona::Enviar, '\u{E72D}', tr("Enviar a…")),
            (Zona::Carpeta, '\u{E838}', tr("Mostrar en Vantel Archivos (E)")),
            (Zona::Papelera, '\u{E74D}', tr("A la papelera (Supr)")),
            (Zona::Completa, if completa { '\u{E73F}' } else { '\u{E740}' }, tr("Pantalla completa (F11)")),
        ];
        let lado = 36.0 * d;
        let sep = 10.0 * d;
        let zoom_an = 58.0 * d;
        let an = lado * botones.len() as f32 + zoom_an + sep * 3.0 + 16.0 * d;
        let cx = (ar.left + ar.right) / 2.0;
        let y = ar.bottom - 64.0 * d;
        let barra = rect(cx - an / 2.0, y, cx + an / 2.0, y + 48.0 * d);
        crate::caracter::sombra(dc, barra, crate::caracter::radio(24.0) * d, d, 1.0);
        caja(dc, barra, crate::caracter::radio(24.0) * d, D2D1_COLOR_F { a: 0.9, ..crate::tema::lleno(t.panel_arriba) });
        borde(dc, barra, crate::caracter::radio(24.0) * d, tinta(0.09));
        let mut x = barra.left + 8.0 * d;
        let ey = barra.top + 6.0 * d;
        let ajustado = v.zoom.is_none();
        for (i, (z, ch, _)) in botones.iter().enumerate() {
            if i == 2 || i == 6 || i == 12 {
                caja(dc, rect(x + sep / 2.0 - 0.5, barra.top + 14.0 * d, x + sep / 2.0 + 0.5, barra.bottom - 14.0 * d), 0.0, tinta(0.12));
                x += sep;
            }
            if i == 4 {
                // Porcentaje entre alejar y acercar.
                let e = escala(v, ar);
                let rz = rect(x, ey, x + zoom_an, ey + lado);
                texto(v, dc, &format!("{:.0} %", e * 100.0), 12.5, true, rz, tinta(0.8), DWRITE_TEXT_ALIGNMENT_CENTER);
                x += zoom_an;
            }
            let r = rect(x, ey, x + lado, ey + lado);
            let activo = match z {
                Zona::Ajustar => ajustado,
                Zona::Info => v.info,
                Zona::Tira => v.tira,
                Zona::Completa => completa,
                _ => false,
            };
            if v.hover == Some(*z) {
                caja(dc, r, crate::caracter::radio(10.0) * d, tinta(if *z == Zona::Papelera { 0.0 } else { 0.10 }));
                if *z == Zona::Papelera {
                    caja(dc, r, crate::caracter::radio(10.0) * d, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.18));
                }
            } else if activo {
                caja(dc, r, crate::caracter::radio(10.0) * d, tinta(0.08));
            }
            let col = if *z == Zona::Papelera && v.hover == Some(*z) { crate::tema::estado(crate::tema::Estado::Peligro) } else if activo { crate::caracter::tinta_acento() } else { tinta(0.86) };
            if *z == Zona::Real {
                texto(v, dc, "1:1", 12.5, true, r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
            } else {
                simbolo(v, dc, *ch, 14.0, r, col);
            }
            v.zonas.push((r, *z));
            x += lado;
        }
        // Globo con el nombre de la herramienta.
        if let Some((_, _, ayuda)) = botones.iter().find(|b| Some(b.0) == v.hover) {
            if let Some((r, _)) = v.zonas.iter().find(|(_, z)| Some(*z) == v.hover) {
                let f = render::text_format(&v.gpu.dwrite, t.fuente, 12.0 * d, false).ok();
                let an = f.map(|f| render::medir(&v.gpu.dwrite, &f, ayuda)).unwrap_or(120.0) + 20.0 * d;
                let c = (r.left + r.right) / 2.0;
                let g = rect((c - an / 2.0).max(ar.left + 8.0 * d), barra.top - 38.0 * d, (c + an / 2.0).max(ar.left + 8.0 * d + an), barra.top - 10.0 * d);
                caja(dc, g, crate::caracter::radio(8.0) * d, D2D1_COLOR_F { a: 0.96, ..crate::tema::lleno(t.panel_arriba) });
                borde(dc, g, crate::caracter::radio(8.0) * d, tinta(0.1));
                texto(v, dc, ayuda, 12.0, false, g, tinta(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
    }

    // ---- Aviso corto (zoom, papelera, copiado) ----
    if let Some((s, cuando)) = v.aviso.clone() {
        let pasado = cuando.elapsed().as_secs_f32();
        if pasado < 1.2 {
            let al = if pasado > 0.9 { (1.2 - pasado) / 0.3 } else { 1.0 };
            let f = render::text_format(&v.gpu.dwrite, t.fuente, 14.0 * d, true).ok();
            let an = f.map(|f| render::medir(&v.gpu.dwrite, &f, &s)).unwrap_or(80.0) + 32.0 * d;
            let c = ((ar.left + ar.right) / 2.0, (ar.top + ar.bottom) / 2.0);
            let r = rect(c.0 - an / 2.0, c.1 - 20.0 * d, c.0 + an / 2.0, c.1 + 20.0 * d);
            caja(dc, r, crate::caracter::radio(20.0) * d, rgba(0.0, 0.0, 0.0, 0.62 * al));
            texto(v, dc, &s, 14.0, true, r, rgba(1.0, 1.0, 1.0, al), DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = SetTimer(v.hwnd, TIMER_MIRAR, 30, None);
        } else {
            v.aviso = None;
            let _ = SetTimer(v.hwnd, TIMER_MIRAR, 250, None);
        }
    }

    // ---- Tira de miniaturas ----
    if v.tira {
        let r = rect(0.0, h - TIRA * d, ar.right, h);
        caja(dc, r, 0.0, D2D1_COLOR_F { a: 1.0, ..crate::tema::lleno(t.panel_abajo) });
        caja(dc, rect(0.0, r.top, ar.right, r.top + 1.0), 0.0, tinta(0.08));
        let celda = 72.0 * d;
        let paso = celda + 8.0 * d;
        let n = v.lista.len();
        let caben = ((r.right - r.left) / paso).floor().max(1.0) as usize;
        let desde = v.idx.saturating_sub(caben / 2).min(n.saturating_sub(caben));
        let x0 = (r.left + r.right - caben.min(n) as f32 * paso) / 2.0 + 4.0 * d;
        for k in desde..(desde + caben).min(n) {
            let x = x0 + (k - desde) as f32 * paso;
            let c = rect(x, r.top + 8.0 * d, x + celda, r.top + 8.0 * d + celda);
            let ruta = v.lista[k].clone();
            match v.minis.get(&ruta) {
                Some(Some(b)) => {
                    let s = b.GetSize();
                    let e = (celda / s.width).max(celda / s.height);
                    let (mw, mh) = (s.width * e, s.height * e);
                    dc.PushAxisAlignedClip(&c, D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawBitmap(b, Some(&rect((c.left + c.right - mw) / 2.0, (c.top + c.bottom - mh) / 2.0, (c.left + c.right + mw) / 2.0, (c.top + c.bottom + mh) / 2.0)), if k == v.idx { 1.0 } else { 0.78 }, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    dc.PopAxisAlignedClip();
                }
                Some(None) => {
                    caja(dc, c, crate::caracter::radio(6.0) * d, tinta(0.06));
                    simbolo(v, dc, '\u{EB9F}', 18.0, c, tinta(0.35));
                }
                None => {
                    caja(dc, c, crate::caracter::radio(6.0) * d, tinta(0.05));
                    if v.pedidas.insert(ruta.clone()) {
                        let _ = v.pedir.send(Pedido::Mini(ruta));
                    }
                }
            }
            if k == v.idx {
                let s = rect(c.left - 3.0 * d, c.top - 3.0 * d, c.right + 3.0 * d, c.bottom + 3.0 * d);
                if let Ok(b) = render::pincel(dc, &crate::tema::acento()) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: s, radiusX: crate::caracter::radio(8.0) * d, radiusY: crate::caracter::radio(8.0) * d }, &b, 2.0 * d, None);
                }
            } else if v.hover == Some(Zona::Mini(k)) {
                borde(dc, c, crate::caracter::radio(6.0) * d, tinta(0.4));
            }
            v.zonas.push((c, Zona::Mini(k)));
        }
    }

    // ---- Panel de información ----
    if v.info {
        let r = rect(w - PANEL * d, 0.0, w, h);
        caja(dc, r, 0.0, D2D1_COLOR_F { a: 1.0, ..crate::tema::lleno(t.panel_arriba) });
        caja(dc, rect(r.left, 0.0, r.left + 1.0, h), 0.0, tinta(0.08));
        let ruta = v.lista.get(v.idx).cloned();
        if let Some(p) = ruta {
            if v.detalles.as_ref().is_none_or(|(q, _)| *q != p) {
                let dims = v.actual.as_ref().map(|a| (a.w, a.h));
                v.detalles = Some((p.clone(), detalles(&p, dims)));
            }
            let x = r.left + 20.0 * d;
            texto(v, dc, tr("Información"), 17.0, true, rect(x, 18.0 * d, r.right - 20.0 * d, 46.0 * d), tinta(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            let mut y = 62.0 * d;
            let filas = v.detalles.as_ref().map(|x| x.1.clone()).unwrap_or_default();
            for (k, val) in filas {
                if k.is_empty() {
                    // Separador de grupo.
                    y += 8.0 * d;
                    caja(dc, rect(x, y, r.right - 20.0 * d, y + 1.0), 0.0, tinta(0.08));
                    y += 14.0 * d;
                    continue;
                }
                texto(v, dc, &k, 11.5, false, rect(x, y, r.right - 20.0 * d, y + 16.0 * d), tinta(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                texto(v, dc, &val, 13.5, false, rect(x, y + 16.0 * d, r.right - 20.0 * d, y + 36.0 * d), tinta(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += 46.0 * d;
            }
        }
    }
}

/// Datos del archivo y, si los trae, de la cámara.
fn detalles(p: &Path, dims: Option<(u32, u32)>) -> Vec<(String, String)> {
    let mut v = vec![(tr("Nombre").to_string(), nombre(p))];
    if let Some(dir) = p.parent() {
        v.push((tr("Carpeta").into(), dir.to_string_lossy().to_string()));
    }
    if let Ok(m) = std::fs::metadata(p) {
        v.push((tr("Tamaño").into(), crate::explorador::datos::tamano(m.len())));
        if let Ok(t) = m.modified() {
            v.push((tr("Modificada").into(), crate::explorador::datos::fecha(Some(t))));
        }
    }
    if let Some((w, h)) = dims {
        v.push((tr("Dimensiones").into(), format!("{w} × {h}  ·  {:.1} MP", (w as f64 * h as f64) / 1e6)));
    }
    v.push((tr("Formato").into(), p.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default()));
    let camara = unsafe { exif(p) };
    if !camara.is_empty() {
        v.push((String::new(), String::new()));
        v.extend(camara);
    }
    v
}

unsafe fn exif(p: &Path) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let Ok(f) = crate::imagenes::fabrica() else { return v };
    let Ok(d) = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) else { return v };
    let Ok(c) = d.GetFrame(0) else { return v };
    let Ok(m) = c.GetMetadataQueryReader() else { return v };
    let leer = |q: &str| -> Option<windows::core::PROPVARIANT> {
        let mut x = windows::core::PROPVARIANT::default();
        m.GetMetadataByName(&HSTRING::from(q), &mut x).ok()?;
        Some(x)
    };
    let cadena = |q: &str| leer(q).map(|x| x.to_string().trim().trim_matches('\0').to_string()).filter(|s| !s.is_empty());
    // Racionales: los 32 bits bajos son el numerador y los altos, el denominador.
    let racional = |q: &str| leer(q).and_then(|x| u64::try_from(&x).ok()).map(|r| ((r & 0xFFFF_FFFF) as f64, (r >> 32) as f64)).filter(|(_, d)| *d > 0.0);
    let marca = cadena("/app1/ifd/{ushort=271}").unwrap_or_default();
    let modelo = cadena("/app1/ifd/{ushort=272}").unwrap_or_default();
    let cam = if modelo.starts_with(&marca) { modelo } else { format!("{marca} {modelo}").trim().to_string() };
    if !cam.is_empty() {
        v.push((tr("Cámara").into(), cam));
    }
    if let Some(f) = cadena("/app1/ifd/exif/{ushort=36867}") {
        // «2024:05:09 16:30:00» a «2024-05-09 16:30».
        let s: String = f.chars().take(16).collect();
        v.push((tr("Tomada").into(), s.replacen(':', "-", 2)));
    }
    let mut toma = Vec::new();
    if let Some((n, dd)) = racional("/app1/ifd/exif/{ushort=33434}") {
        toma.push(if n / dd < 1.0 { format!("1/{:.0} s", dd / n.max(1.0)) } else { format!("{:.1} s", n / dd) });
    }
    if let Some((n, dd)) = racional("/app1/ifd/exif/{ushort=33437}") {
        toma.push(format!("f/{:.1}", n / dd));
    }
    if let Some(i) = leer("/app1/ifd/exif/{ushort=34855}").and_then(|x| u32::try_from(&x).ok()) {
        toma.push(format!("ISO {i}"));
    }
    if let Some((n, dd)) = racional("/app1/ifd/exif/{ushort=37386}") {
        toma.push(format!("{:.0} mm", n / dd));
    }
    if !toma.is_empty() {
        v.push((tr("Exposición").into(), toma.join("  ·  ")));
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Órdenes
// ---------------------------------------------------------------------------------------------

fn pasar(paso: i32) {
    let Some((i, n)) = con(|v| {
        v.sentido = paso.signum();
        (v.idx, v.lista.len())
    }) else {
        return;
    };
    if n == 0 {
        return;
    }
    ir(((i as i32 + paso).rem_euclid(n as i32)) as usize);
}

fn zoom_paso(acercar: bool) {
    con(|v| {
        let (w, h) = tam(v.hwnd);
        let ar = area(v, w, h);
        let e = escala(v, ar);
        let c = ((ar.left + ar.right) / 2.0, (ar.top + ar.bottom) / 2.0);
        zoom_en(v, if acercar { e * 1.25 } else { e / 1.25 }, c.0, c.1);
    });
    repintar();
}

fn hacer(z: Zona) {
    match z {
        Zona::Anterior => pasar(-1),
        Zona::Siguiente => pasar(1),
        Zona::Alejar => zoom_paso(false),
        Zona::Acercar => zoom_paso(true),
        Zona::Ajustar => {
            con(|v| {
                v.zoom = None;
                v.desp = (0.0, 0.0);
                avisar(v, tr("Ajustada"));
            });
        }
        Zona::Real => {
            con(|v| {
                v.desp = (0.0, 0.0);
                v.zoom = Some(1.0);
                pedir_nitida(v, 1.0);
                avisar(v, "100 %");
            });
        }
        Zona::Girar => {
            con(|v| {
                v.giro = (v.giro + 1) % 4;
                v.desp = (0.0, 0.0);
            });
        }
        Zona::Info => {
            con(|v| v.info = !v.info);
        }
        Zona::Tira => {
            con(|v| v.tira = !v.tira);
        }
        Zona::Completa => alternar_completa(),
        Zona::Abrir => elegir_archivo(),
        Zona::Carpeta => {
            if let Some(p) = con(|v| v.lista.get(v.idx).cloned()).flatten() {
                let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&p).spawn();
            }
        }
        Zona::Copiar => {
            con(|v| {
                if let Some(p) = v.lista.get(v.idx).cloned() {
                    let ok = crate::explorador::ops::portapapeles_poner(v.hwnd, &[p], false);
                    avisar(v, if ok { tr("Copiada") } else { tr("No se pudo copiar") });
                }
            });
        }
        Zona::Enviar => {
            let Some((h, Some(p))) = con(|v| (v.hwnd, v.lista.get(v.idx).cloned())) else { return };
            if crate::enviar::menu_en_cursor(h, &crate::enviar::Paquete::archivos(vec![p]), "imagenes") == Some(false) {
                con(|v| avisar(v, tr("No se pudo enviar. Revisa que Vantel esté abierto.")));
            }
        }
        Zona::Papelera => papelera(),
        Zona::Mini(k) => ir(k),
    }
    repintar();
}

/// A la papelera de Windows (se puede recuperar) y pasa a la siguiente.
fn papelera() {
    let Some((p, h)) = con(|v| v.lista.get(v.idx).cloned().map(|p| (p, v.hwnd))).flatten() else { return };
    let ok = unsafe { crate::explorador::ops::papelera_sin_dialogo(std::slice::from_ref(&p)).is_ok() } && !p.exists();
    let _ = h;
    con(|v| {
        if ok {
            v.lista.retain(|x| *x != p);
            v.vecinas.retain(|d| d.ruta != p);
            v.minis.remove(&p);
            avisar(v, tr("En la papelera"));
        } else {
            avisar(v, tr("No se pudo mover a la papelera"));
        }
    });
    if ok {
        let (i, n) = con(|v| (v.idx, v.lista.len())).unwrap_or((0, 0));
        if n == 0 {
            con(|v| {
                v.actual = None;
                v.error = None;
            });
        } else {
            ir(i.min(n - 1));
        }
    }
}

/// Clic derecho sobre la imagen.
fn menu(h: HWND) {
    let Some(p) = con(|v| v.lista.get(v.idx).cloned()).flatten() else { return };
    let paquete = crate::enviar::Paquete::archivos(vec![p]);
    let r = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str| {
            let _ = AppendMenuW(m, MF_STRING, id, &HSTRING::from(t));
        };
        item(1, tr("Copiar\tCtrl+C"));
        crate::enviar::submenu(m, &paquete, "imagenes");
        item(2, tr("Mostrar en la carpeta"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(3, &format!("{}\tR", tr("Girar")));
        item(4, &format!("{}\tF11", tr("Pantalla completa")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(5, tr("Mover a la papelera\tSupr"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let r = crate::menu::seguir(m, pt.x, pt.y, h, &[]);
        let _ = DestroyMenu(m);
        r
    };
    match r {
        1 => hacer(Zona::Copiar),
        2 => hacer(Zona::Carpeta),
        3 => hacer(Zona::Girar),
        4 => hacer(Zona::Completa),
        5 => hacer(Zona::Papelera),
        r => {
            if crate::enviar::elegido(r as i32, &paquete) == Some(false) {
                con(|v| avisar(v, tr("No se pudo enviar. Revisa que Vantel esté abierto.")));
            }
        }
    }
    pintar();
}

fn alternar_completa() {
    con(|v| unsafe {
        let h = v.hwnd;
        if let Some((wp, estilo)) = v.completa.take() {
            SetWindowLongW(h, GWL_STYLE, estilo);
            let _ = SetWindowPlacement(h, &wp);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        } else {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut wp);
            let estilo = GetWindowLongW(h, GWL_STYLE);
            v.completa = Some((wp, estilo));
            SetWindowLongW(h, GWL_STYLE, (estilo as u32 & !WS_OVERLAPPEDWINDOW.0 | WS_POPUP.0) as i32);
            let m = monitor(h).rcMonitor;
            let _ = SetWindowPos(h, HWND_TOP, m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED);
        }
        v.zoom = None;
        v.desp = (0.0, 0.0);
    });
    repintar();
}

fn elegir_archivo() {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    let h = con(|v| v.hwnd).unwrap_or_default();
    let filtro = HSTRING::from(EXTENSIONES.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
    let r = unsafe {
        (|| -> Option<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Imágenes"), pszSpec: PCWSTR(filtro.as_ptr()) }];
            let _ = d.SetFileTypes(&f);
            d.Show(h).ok()?;
            let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        })()
    };
    if let Some(r) = r {
        abrir(r.into());
    }
}

fn zona_en(x: f32, y: f32) -> Option<Zona> {
    con(|v| v.zonas.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|z| z.1)).flatten()
}

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
            pintar();
            let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            con(|v| limitar(v));
            repintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|v| {
                v.dpi = (wp.0 & 0xFFFF) as f32 / 96.0 * crate::aspecto::escala();
                v.damero = None;
            });
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        crate::aspecto::WM_ASPECTO => {
            crate::tema::fijar(&crate::config::cargar().barra.estilo);
            pintar_marco(h);
            con(|v| {
                v.dpi = crate::aspecto::dpi(h);
                v.damero = None;
            });
            repintar();
            LRESULT(0)
        }
        WM_LISTO => {
            recibir();
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_GIF => {
                    let ms = con(|v| {
                        let a = v.actual.as_ref()?;
                        v.cuadro = (v.cuadro + 1) % a.bmps.len();
                        Some(a.bmps[v.cuadro].1)
                    })
                    .flatten();
                    if let Some(ms) = ms {
                        SetTimer(h, TIMER_GIF, ms, None);
                    }
                    repintar();
                }
                _ => {
                    // Esconde los controles cuando el mouse se queda quieto, y mueve el aviso.
                    let cambia = con(|v| {
                        let ver = v.movido.elapsed() < OCULTAR;
                        let antes = v.zonas.iter().any(|(_, z)| *z == Zona::Siguiente);
                        v.aviso.is_some() || ver != antes
                    })
                    .unwrap_or(false);
                    if cambia {
                        repintar();
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            let z = zona_en(x, y);
            con(|v| {
                let movio = (x - v.raton.0).abs() + (y - v.raton.1).abs() > 2.0;
                v.raton = (x, y);
                if movio {
                    v.movido = Instant::now();
                }
                v.hover = z;
                if let Some((x0, y0, dx, dy)) = v.arrastre {
                    v.desp = (dx + x - x0, dy + y - y0);
                    limitar(v);
                }
            });
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            repintar();
            LRESULT(0)
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            con(|v| v.hover = None);
            repintar();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = punto(lp);
            if zona_en(x, y).is_none() {
                con(|v| {
                    // Solo se arrastra si la imagen es más grande que la vista.
                    if v.zoom.is_some() {
                        v.arrastre = Some((x, y, v.desp.0, v.desp.1));
                        let _ = SetCapture(h);
                    }
                });
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu(h);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            let estaba = con(|v| v.arrastre.take()).flatten();
            let _ = ReleaseCapture();
            if estaba.is_none() {
                if let Some(z) = zona_en(x, y) {
                    hacer(z);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = punto(lp);
            if zona_en(x, y).is_none() {
                let ajustada = con(|v| v.zoom.is_none()).unwrap_or(true);
                if ajustada {
                    con(|v| {
                        v.desp = (0.0, 0.0);
                        zoom_en(v, 1.0, x, y);
                    });
                } else {
                    hacer(Zona::Ajustar);
                }
                repintar();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let mut p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            con(|v| {
                let (w, hh) = tam(v.hwnd);
                let ar = area(v, w, hh);
                let e = escala(v, ar);
                zoom_en(v, e * 1.15f32.powf(delta), p.x as f32, p.y as f32);
            });
            repintar();
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let k = VIRTUAL_KEY(wp.0 as u16);
            match k {
                VK_RIGHT | VK_NEXT | VK_SPACE => pasar(1),
                VK_LEFT | VK_PRIOR | VK_BACK => pasar(-1),
                VK_HOME => ir(0),
                VK_END => ir(usize::MAX),
                VK_OEM_PLUS | VK_ADD => zoom_paso(true),
                VK_OEM_MINUS | VK_SUBTRACT => zoom_paso(false),
                VK_DELETE => papelera(),
                VK_F11 | VK_RETURN => alternar_completa(),
                VK_ESCAPE => {
                    if con(|v| v.completa.is_some()).unwrap_or(false) {
                        alternar_completa();
                    } else {
                        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                _ if ctrl && k.0 == b'O' as u16 => elegir_archivo(),
                _ if ctrl && k.0 == b'C' as u16 => hacer(Zona::Copiar),
                _ if ctrl && k.0 == b'W' as u16 => {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ if ctrl && k.0 == b'0' as u16 => hacer(Zona::Ajustar),
                _ if k.0 == b'F' as u16 || k.0 == b'0' as u16 => hacer(Zona::Ajustar),
                _ if k.0 == b'1' as u16 => hacer(Zona::Real),
                _ if k.0 == b'R' as u16 => {
                    let izq = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    con(|v| {
                        v.giro = (v.giro + if izq { 3 } else { 1 }) % 4;
                        v.desp = (0.0, 0.0);
                    });
                }
                _ if k.0 == b'I' as u16 => hacer(Zona::Info),
                _ if k.0 == b'T' as u16 => hacer(Zona::Tira),
                _ if k.0 == b'E' as u16 => hacer(Zona::Carpeta),
                _ => return DefWindowProcW(h, msg, wp, lp),
            }
            con(|v| v.movido = Instant::now());
            repintar();
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hd = HDROP(wp.0 as *mut _);
            let mut b = [0u16; 1024];
            let n = DragQueryFileW(hd, 0, Some(&mut b)) as usize;
            DragFinish(hd);
            if n > 0 {
                abrir(PathBuf::from(String::from_utf16_lossy(&b[..n])));
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

#[cfg(test)]
mod foto {
    use super::*;

    /// El visor con una imagen inventada, sin abrir ventana, en temas de caracter distinto.
    #[test]
    fn foto_visor() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        crate::i18n::fijar("es");
        for tema in ["premium_oscuro", "premium_claro", "graphite", "catppuccin_claro", "bruto"] {
            crate::tema::fijar(tema);
            let Ok(gpu) = Gpu::con_video() else { return eprintln!("saltada: sin tarjeta gráfica") };
            for vacio in [false, true] {
                let ruta = |n: &str| PathBuf::from(format!("C:\\Fotos\\{n}.jpg"));
                let mut v = Visor { hwnd: HWND::default(), gpu: gpu.clone(), surface: None, dpi: 1.0, lista: if vacio { vec![] } else { vec![ruta("cerro"), ruta("playa"), ruta("puerto")] }, idx: if vacio { 0 } else { 1 }, actual: None, cuadro: 0, vecinas: vec![], sentido: 1, error: None, cargando: false, pedir: std::sync::mpsc::channel().0, hecho: Default::default(), gen: Default::default(), zoom: None, desp: (0.0, 0.0), giro: 0, arrastre: None, raton: (-1.0, -1.0), movido: Instant::now(), hover: Some(if vacio { Zona::Abrir } else { Zona::Girar }), zonas: vec![], info: false, tira: !vacio, minis: HashMap::new(), pedidas: Default::default(), completa: None, aviso: None, damero: None, detalles: None };
                let (w, h) = (1000u32, 640u32);
                let px = crate::video::pintar_aparte(&gpu, w, h, |dc| unsafe {
                    if !vacio {
                        let img: Vec<u8> = (0..300u32 * 200).flat_map(|i| [(120 + i / 300 / 2) as u8, 150, (i % 300 / 2 + 60) as u8, 255]).collect();
                        v.actual = Some(Mostrada { ruta: ruta("playa"), w: 300, h: 200, bmps: vec![(render::bitmap_bgra(dc, 300, 200, &img).unwrap(), 0)], completo: true, bw: 300 });
                    }
                    dibujar(&mut v, dc, w as f32, h as f32, None);
                })
                .unwrap();
                let dir = std::env::var_os("VANTEL_FOTOS").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
                crate::imagenes::guardar_png(&dir.join(format!("visor-{}{tema}.png", if vacio { "vacio-" } else { "" })), w, h, &px).unwrap();
            }
        }
    }
}

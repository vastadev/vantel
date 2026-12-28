//! Iconos del explorador.
//!
//! - **Dibujados por Vantel** (vectoriales, nitidos a cualquier tamano y sin preguntarle nada a
//!   Windows): carpetas, documentos por tipo (imagen, video, musica, codigo, PDF, comprimidos...),
//!   y los simbolos del panel lateral. Es lo que se ve casi siempre: no cuesta nada dibujarlos.
//! - **De Windows, en segundo plano**: solo lo que tiene icono propio (.exe, accesos directos,
//!   .ico) y las miniaturas (fotos, videos, PDF). Dos hilos los piden al sistema y entregan los
//!   pixeles listos; la ventana solo crea el bitmap y vuelve a pintar. Asi la lista nunca espera.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};

use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::datos::Item;
use crate::render::{self, rect, rgba};

pub const WM_ICONOS: u32 = WM_APP + 44;

// ---------------------------------------------------------------------------------------------
// Carga en segundo plano
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
pub enum Pedido {
    /// Icono propio del archivo (exe, lnk, ico, unidades).
    Sistema { clave: String, ruta: PathBuf },
    /// Miniatura del tamano dado.
    Mini { clave: String, ruta: PathBuf, tam: i32 },
    /// Icono del tipo de archivo (el del programa que lo abre: Excel, Word, WinRAR...). Uno por
    /// extension y tamano; `ruta` es un archivo cualquiera de ese tipo.
    Tipo { clave: String, ruta: PathBuf, ext: String, tam: i32 },
}

impl Pedido {
    fn clave(&self) -> &str {
        match self {
            Pedido::Sistema { clave, .. } | Pedido::Mini { clave, .. } | Pedido::Tipo { clave, .. } => clave,
        }
    }
}

/// Pixeles listos: (clave, ancho, alto, BGRA premultiplicado, parte util).
pub type Listo = (String, u32, u32, Vec<u8>, D2D_RECT_F);

struct Cola {
    pedidos: VecDeque<Pedido>,
    hwnd: isize,
}

fn cola() -> &'static (Mutex<Cola>, Condvar) {
    static C: OnceLock<(Mutex<Cola>, Condvar)> = OnceLock::new();
    C.get_or_init(|| {
        for _ in 0..2 {
            std::thread::spawn(trabajar);
        }
        (Mutex::new(Cola { pedidos: VecDeque::new(), hwnd: 0 }), Condvar::new())
    })
}

fn listos() -> &'static Mutex<Vec<Listo>> {
    static L: OnceLock<Mutex<Vec<Listo>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Vec::new()))
}

/// Pide un icono o miniatura. Lo ultimo pedido se atiende primero (es lo que se esta viendo).
pub fn pedir(hwnd: HWND, p: Pedido) {
    let (m, cv) = cola();
    if let Ok(mut c) = m.lock() {
        c.hwnd = hwnd.0 as isize;
        if c.pedidos.iter().any(|x| x.clave() == p.clave()) {
            return;
        }
        c.pedidos.push_back(p);
        // Si se acumulan (desplazamiento rapido), lo viejo ya no se ve: se descarta.
        while c.pedidos.len() > 300 {
            c.pedidos.pop_front();
        }
        cv.notify_one();
    }
}

/// Olvida lo pedido (al cambiar de carpeta). Devuelve las claves descartadas.
pub fn vaciar() -> Vec<String> {
    cola().0.lock().map(|mut c| c.pedidos.drain(..).map(|p| p.clave().to_string()).collect()).unwrap_or_default()
}

/// Lo que ya esta listo para crear los bitmaps.
pub fn recoger() -> Vec<Listo> {
    listos().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

fn trabajar() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let Some(f) = wic() else { return };
    loop {
        let (p, hwnd) = {
            let (m, cv) = cola();
            let mut c = m.lock().unwrap();
            while c.pedidos.is_empty() {
                c = cv.wait(c).unwrap();
            }
            (c.pedidos.pop_back().unwrap(), c.hwnd)
        };
        let r = match &p {
            Pedido::Sistema { ruta, .. } => icono_sistema(&f, ruta),
            // Sin miniatura (una cancion sin caratula, un PDF), el icono de la app que lo abre.
            Pedido::Mini { ruta, tam, .. } => miniatura(&f, ruta, *tam).or_else(|| icono_tipo(&f, ruta, &ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default(), *tam)),
            Pedido::Tipo { ruta, ext, tam, .. } => icono_tipo(&f, ruta, ext, *tam),
        };
        // Aunque falle se avisa (con 0x0), para no volver a pedirlo.
        let (w, h, px, util) = r.unwrap_or((0, 0, Vec::new(), rect(0.0, 0.0, 0.0, 0.0)));
        if let Ok(mut l) = listos().lock() {
            l.push((p.clave().to_string(), w, h, px, util));
        }
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_ICONOS, WPARAM(0), LPARAM(0));
        }
    }
}

fn wic() -> Option<IWICImagingFactory> {
    unsafe { windows::Win32::System::Com::CoCreateInstance(&CLSID_WICImagingFactory, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).ok() }
}

/// Pixeles BGRA premultiplicados de una fuente WIC, con la caja de lo que no es transparente.
fn pixeles(f: &IWICImagingFactory, fuente: &IWICBitmapSource) -> Option<(u32, u32, Vec<u8>, D2D_RECT_F)> {
    unsafe {
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
        for y in 0..h {
            for x in 0..w {
                if px[((y * w + x) * 4 + 3) as usize] > 12 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        let caja = if x1 >= x0 && y1 >= y0 { rect(x0 as f32, y0 as f32, (x1 + 1) as f32, (y1 + 1) as f32) } else { rect(0.0, 0.0, w as f32, h as f32) };
        Some((w, h, px, caja))
    }
}

fn icono_sistema(f: &IWICImagingFactory, ruta: &Path) -> Option<(u32, u32, Vec<u8>, D2D_RECT_F)> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    unsafe {
        let n = HSTRING::from(ruta.as_os_str());
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(PCWSTR(n.as_ptr()), FILE_ATTRIBUTE_NORMAL, Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let b = f.CreateBitmapFromHICON(info.hIcon).ok();
        let _ = DestroyIcon(info.hIcon);
        pixeles(f, &b?.cast().ok()?)
    }
}

/// Icono de una app o archivo (solo el icono, sin miniatura) en pixeles BGRA. Bloquea: llamarla
/// desde un hilo aparte con COM iniciado. La usa la precarga del menu Inicio.
pub fn icono_app(ruta: &str, tam: i32) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};
    thread_local! {
        static F: Option<IWICImagingFactory> = wic();
    }
    unsafe {
        let fac: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta), None::<&IBindCtx>).ok()?;
        let hbm = fac.GetImage(SIZE { cx: tam, cy: tam }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let r = F.with(|f| {
            let f = f.as_ref()?;
            let b = f.CreateBitmapFromHBITMAP(hbm, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
            pixeles(f, &b.cast().ok()?)
        });
        let _ = DeleteObject(hbm);
        r.map(|(w, h, px, _)| (w, h, px))
    }
}

/// El icono de la app de Vantel que abre ese tipo, si es una de las nuestras. Sale de este mismo
/// programa: asi no depende de lo que Windows tenga guardado.
fn icono_vantel(f: &IWICImagingFactory, ext: &str, tam: i32) -> Option<(u32, u32, Vec<u8>, D2D_RECT_F)> {
    use crate::asociaciones::{app_que_abre, APPS, EXE_NOTAS, EXE_PDF};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTCOLOR};
    // Estos los abre el explorador con Vantel aunque Windows tenga otro (ver `ops::abrir`).
    let exe = match ext {
        "txt" | "log" if crate::modulos::activa("--notas") => EXE_NOTAS,
        "pdf" if crate::modulos::activa("--pdf") && crate::pdf::pdfium::disponible() => EXE_PDF,
        _ => app_que_abre(ext)?,
    };
    let recurso = APPS.iter().find(|a| a.1 == exe)?.2;
    unsafe {
        let yo = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let h = HICON(LoadImageW(yo, windows::core::PCWSTR(recurso as usize as *const u16), IMAGE_ICON, tam, tam, LR_DEFAULTCOLOR).ok()?.0);
        let b = f.CreateBitmapFromHICON(h).ok();
        let _ = DestroyIcon(h);
        pixeles(f, &b?.cast().ok()?)
    }
}

/// Icono del programa que abre ese tipo de archivo. None si ningun programa lo abre (Windows
/// daria una hoja en blanco: queda mejor el dibujo de Vantel).
fn icono_tipo(f: &IWICImagingFactory, ruta: &Path, ext: &str, tam: i32) -> Option<(u32, u32, Vec<u8>, D2D_RECT_F)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Shell::{AssocQueryStringW, IShellItemImageFactory, SHCreateItemFromParsingName, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_DEFAULTICON, ASSOCSTR_EXECUTABLE, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};
    if let Some(r) = icono_vantel(f, ext, tam) {
        return Some(r);
    }
    unsafe {
        let e = HSTRING::from(format!(".{ext}"));
        let asociado = |que| {
            let mut n = 0u32;
            AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, que, &e, None, windows::core::PWSTR::null(), &mut n).is_ok() && n > 1
        };
        if !asociado(ASSOCSTR_DEFAULTICON) && !asociado(ASSOCSTR_EXECUTABLE) {
            return None;
        }
        let fac: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta.as_os_str()), None::<&IBindCtx>).ok()?;
        let hbm = fac.GetImage(SIZE { cx: tam, cy: tam }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let b = f.CreateBitmapFromHBITMAP(hbm, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok();
        let _ = DeleteObject(hbm);
        pixeles(f, &b?.cast().ok()?)
    }
}

fn miniatura(f: &IWICImagingFactory, ruta: &Path, tam: i32) -> Option<(u32, u32, Vec<u8>, D2D_RECT_F)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};
    unsafe {
        let fac: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta.as_os_str()), None::<&IBindCtx>).ok()?;
        let hbm = fac.GetImage(SIZE { cx: tam, cy: tam }, SIIGBF(SIIGBF_RESIZETOFIT.0 | SIIGBF_BIGGERSIZEOK.0 | SIIGBF_THUMBNAILONLY.0)).ok()?;
        let b = f.CreateBitmapFromHBITMAP(hbm, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok();
        let _ = DeleteObject(hbm);
        pixeles(f, &b?.cast().ok()?)
    }
}

// ---------------------------------------------------------------------------------------------
// Que icono lleva cada cosa
// ---------------------------------------------------------------------------------------------

/// ¿El archivo tiene icono propio (distinto en cada archivo) que hay que pedirle a Windows?
fn icono_propio(it: &Item) -> bool {
    !it.dir && matches!(it.ext.as_str(), "exe" | "lnk" | "ico" | "url" | "appref-ms" | "msc" | "cpl" | "scr")
}

/// ¿Se le pide a Windows el icono (el propio del archivo, o el de su tipo)?
pub fn usa_icono_sistema(it: &Item) -> bool {
    !it.dir && (icono_propio(it) || !it.ext.is_empty())
}

/// Clave y pedido del icono de Windows de un archivo. Los de tipo se piden una vez por
/// extension y tamano (`tam` en pixeles reales: 64, 128 o 256).
pub fn pedido_sistema(it: &Item, tam: i32) -> (String, Pedido) {
    if icono_propio(it) {
        let clave = format!("s:{}", it.ruta.display());
        (clave.clone(), Pedido::Sistema { clave, ruta: it.ruta.clone() })
    } else {
        // Los iconos de Windows tienen dibujos distintos para chico: el de 32 se ve mejor en la lista.
        let tam = if tam <= 64 { 32 } else { tam };
        let clave = format!("t{tam}:{}", it.ext);
        (clave.clone(), Pedido::Tipo { clave, ruta: it.ruta.clone(), ext: it.ext.clone(), tam })
    }
}

/// ¿Vale la pena pedir una miniatura (en la vista de iconos y en el panel de detalles)?
pub fn tiene_miniatura(it: &Item) -> bool {
    !it.dir
        && matches!(
            it.ext.as_str(),
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "ico" | "jfif" | "svg" | "raw" | "cr2" | "nef" | "arw" | "dng" | "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "pdf" | "psd" | "mp3" | "flac" | "m4a"
        )
}

/// Categoria de un archivo: simbolo (Segoe Fluent Icons) y color.
pub fn categoria(ext: &str) -> (char, u32) {
    match ext {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "heif" | "avif" | "tif" | "tiff" | "ico" | "jfif" | "svg" | "raw" | "cr2" | "nef" | "arw" | "dng" | "psd" | "ai" => ('\u{EB9F}', 0x2FB67C),
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mpg" | "mpeg" | "3gp" => ('\u{E714}', 0x9B5CF6),
        "mp3" | "flac" | "wav" | "m4a" | "aac" | "ogg" | "opus" | "wma" | "mid" | "midi" => ('\u{EC4F}', 0xEC4899),
        "pdf" => ('\u{EA90}', 0xE5484D),
        "doc" | "docx" | "odt" | "rtf" => ('\u{E8A5}', 0x2B7CD3),
        "xls" | "xlsx" | "ods" | "csv" | "tsv" => ('\u{E80A}', 0x1F9D55),
        "ppt" | "pptx" | "odp" | "key" => ('\u{E8A1}', 0xE8743B),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "cab" | "iso" | "img" | "tgz" => ('\u{E7B8}', 0xD9A13B),
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "go" | "rb" | "php" | "swift" | "kt" | "lua" | "sh" | "ps1" | "bat" | "cmd" | "html" | "htm" | "css" | "scss" | "sql" | "vue" | "dart" => ('\u{E943}', 0x3B82F6),
        "json" | "jsonc" | "xml" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "reg" | "env" => ('\u{E90F}', 0x64748B),
        "txt" | "md" | "markdown" | "log" | "nfo" | "srt" | "vtt" => ('\u{E8A5}', 0x94A3B8),
        "ttf" | "otf" | "woff" | "woff2" | "fon" => ('\u{E8D2}', 0x0EA5E9),
        "dll" | "sys" | "drv" | "ocx" | "msi" | "msix" | "appx" => ('\u{E713}', 0x6B7280),
        "torrent" => ('\u{E896}', 0x16A34A),
        "eml" | "msg" => ('\u{E715}', 0x2563EB),
        "blend" | "obj" | "fbx" | "stl" | "glb" | "gltf" => ('\u{F158}', 0xF97316),
        _ => ('\u{E7C3}', 0x94A3B8),
    }
}

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    rgba(((rgb >> 16) & 0xFF) as f32 / 255.0, ((rgb >> 8) & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0, a)
}

fn relleno(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b);
        }
    }
}

/// Simbolo de la fuente de iconos, centrado en `r`, del tamano dado.
pub fn glifo(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, ch: char, r: D2D_RECT_F, tam: f32, col: D2D1_COLOR_F) {
    if let Ok(f) = render::text_format(dw, crate::iconos::simbolos(), tam.max(4.0), false) {
        unsafe {
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        render::draw_text(dc, &f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

/// Carpeta dibujada (pestana atras, cuerpo adelante), centrada en `r` (cuadrado).
pub fn carpeta(dc: &ID2D1DeviceContext, r: D2D_RECT_F, a: f32) {
    let l = (r.right - r.left).min(r.bottom - r.top);
    let cx = (r.left + r.right) / 2.0;
    let cy = (r.top + r.bottom) / 2.0;
    let w = l * 0.92;
    let h = l * 0.74;
    let (x0, y0) = (cx - w / 2.0, cy - h / 2.0);
    let rad = (l * 0.08).max(1.5);
    let atras = color(0xD99A2B, a);
    let frente = color(0xF6C453, a);
    relleno(dc, rect(x0, y0, x0 + w * 0.44, y0 + h * 0.36), rad, atras);
    relleno(dc, rect(x0, y0 + h * 0.12, x0 + w, y0 + h), rad, atras);
    relleno(dc, rect(x0, y0 + h * 0.26, x0 + w, y0 + h), rad, frente);
    if l >= 40.0 {
        // Brillo sutil arriba del cuerpo.
        relleno(dc, rect(x0 + rad, y0 + h * 0.26, x0 + w - rad, y0 + h * 0.26 + (l * 0.025).max(1.0)), 0.0, rgba(1.0, 1.0, 1.0, 0.35 * a));
    }
}

/// Hoja con la esquina doblada, el simbolo del tipo y (si cabe) la extension.
pub fn documento(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, r: D2D_RECT_F, ext: &str, a: f32, claro: bool) {
    let l = (r.right - r.left).min(r.bottom - r.top);
    let (ch, rgb) = categoria(ext);
    let cx = (r.left + r.right) / 2.0;
    let cy = (r.top + r.bottom) / 2.0;
    let h = l * 0.96;
    let w = h * 0.78;
    let (x0, y0, x1, y1) = (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
    let doblez = w * 0.30;
    let hoja = if claro { rgba(1.0, 1.0, 1.0, a) } else { rgba(0.93, 0.94, 0.96, a) };
    let sombra = if claro { rgba(0.0, 0.0, 0.0, 0.16 * a) } else { rgba(0.0, 0.0, 0.0, 0.25 * a) };
    unsafe {
        let Ok(fac) = dc.GetFactory() else { return };
        let Ok(fac1) = fac.cast::<ID2D1Factory1>() else { return };
        let pt = |x: f32, y: f32| D2D_POINT_2F { x, y };
        // Hoja.
        if let Ok(g) = fac1.CreatePathGeometry() {
            if let Ok(s) = g.Open() {
                s.BeginFigure(pt(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLines(&[pt(x1 - doblez, y0), pt(x1, y0 + doblez), pt(x1, y1), pt(x0, y1)]);
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = s.Close();
                if let Ok(b) = render::pincel(dc, &hoja) {
                    dc.FillGeometry(&g, &b, None);
                }
                if claro {
                    if let Ok(b) = render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.18 * a)) {
                        dc.DrawGeometry(&g, &b, (l * 0.02).max(0.8), None);
                    }
                }
            }
        }
        // Doblez.
        if let Ok(g) = fac1.CreatePathGeometry() {
            if let Ok(s) = g.Open() {
                s.BeginFigure(pt(x1 - doblez, y0), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLines(&[pt(x1 - doblez, y0 + doblez), pt(x1, y0 + doblez)]);
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = s.Close();
                if let Ok(b) = render::pincel(dc, &sombra) {
                    dc.FillGeometry(&g, &b, None);
                }
            }
        }
    }
    let col = color(rgb, a);
    if l < 22.0 {
        // Chico: una franja del color del tipo abajo.
        relleno(dc, rect(x0 + w * 0.18, y1 - h * 0.34, x1 - w * 0.18, y1 - h * 0.16), (l * 0.04).max(1.0), col);
        return;
    }
    let zona_g = rect(x0, y0 + h * 0.18, x1, y0 + h * 0.66);
    glifo(dc, dw, ch, zona_g, w * 0.48, col);
    if l >= 56.0 && !ext.is_empty() {
        let banda = rect(x0 + w * 0.10, y1 - h * 0.27, x1 - w * 0.10, y1 - h * 0.09);
        relleno(dc, banda, h * 0.04, col);
        if let Ok(f) = render::text_format(dw, "Segoe UI Variable Text", (h * 0.11).max(7.0), true) {
            unsafe {
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            let t: String = ext.to_uppercase().chars().take(5).collect();
            render::draw_text(dc, &f, &t, banda, rgba(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
}

/// Icono de un elemento de la lista: carpeta, documento o el bitmap de Windows si lo hay.
pub fn elemento(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, it: &Item, r: D2D_RECT_F, a: f32, claro: bool, bitmap: Option<&ID2D1Bitmap1>) {
    if let Some(bm) = bitmap {
        unsafe {
            let s = bm.GetSize();
            if s.width > 0.0 {
                let l = (r.right - r.left).min(r.bottom - r.top);
                let k = (l / s.width).min(l / s.height);
                let (w, h) = (s.width * k, s.height * k);
                let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                dc.DrawBitmap(bm, Some(&rect(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                return;
            }
        }
    }
    if it.dir {
        carpeta(dc, r, a);
    } else {
        documento(dc, dw, r, &it.ext, a, claro);
    }
}

/// Simbolo y color de un lugar del panel lateral.
pub fn de_lugar(clase: &str) -> (char, u32) {
    // Anclado con icono o color propios: "fijado|icono|color".
    if let Some(resto) = clase.strip_prefix("fijado|") {
        let mut it = resto.split('|').map(|x| x.parse::<u32>().unwrap_or(0));
        let (i, c) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
        let (ch0, c0) = de_lugar("fijado");
        let ch = if i == 0 { ch0 } else { char::from_u32(i).unwrap_or(ch0) };
        return (ch, if c == 0 { c0 } else { c });
    }
    match clase {
        "Escritorio" => ('\u{E7F4}', 0x3B82F6),
        "Descargas" => ('\u{E896}', 0x22C55E),
        "Documentos" => ('\u{E8A5}', 0x60A5FA),
        "Imágenes" => ('\u{EB9F}', 0x14B8A6),
        "Música" => ('\u{EC4F}', 0xF472B6),
        "Videos" => ('\u{E714}', 0xA78BFA),
        "casa" => ('\u{E80F}', 0xF59E0B),
        "equipo" => ('\u{E977}', 0x38BDF8),
        "sistema" => ('\u{E7F8}', 0x38BDF8),
        "disco" => ('\u{EDA2}', 0x94A3B8),
        "quitable" => ('\u{E88E}', 0xF59E0B),
        "red" => ('\u{E968}', 0x22D3EE),
        "nube" => ('\u{E753}', 0x60A5FA),
        "cd" => ('\u{E958}', 0x94A3B8),
        "fijado" => ('\u{E840}', 0xF6C453),
        "recientes" => ('\u{E823}', 0x60A5FA),
        "frecuentes" => ('\u{E734}', 0xFBBF24),
        "papelera" => ('\u{E74D}', 0x94A3B8),
        _ => ('\u{E8B7}', 0xF6C453),
    }
}

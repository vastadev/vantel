//! Dibujo con Direct2D sobre DirectComposition (fondo transparente y esquinas redondeadas reales).

use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Foundation::HMODULE;

#[derive(Clone)]
pub struct Gpu {
    pub iconos: Option<IDWriteFontCollection>,
    pub dxgi: IDXGIDevice,
    pub d2d: ID2D1Device,
    pub dwrite: IDWriteFactory,
    pub dcomp: IDCompositionDevice,
    factory: IDXGIFactory2,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        Self::con(D3D11_CREATE_DEVICE_BGRA_SUPPORT)
    }

    /// Para reproducir video: la tarjeta tambien lo decodifica.
    pub fn con_video() -> Result<Self> {
        Self::con(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
    }

    fn con(modo: D3D11_CREATE_DEVICE_FLAG) -> Result<Self> {
        unsafe {
            let mut d3d: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                // Sin esto el controlador de video abre una docena de hilos por cada dispositivo.
                modo | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let Some(d3d) = d3d else { return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL)) };
            let dxgi: IDXGIDevice = d3d.cast()?;
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let d2f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2f.CreateDevice(&dxgi)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let iconos = cargar_iconos(&dwrite).ok();
            Ok(Self { iconos, dxgi, d2d, dwrite, dcomp, factory })
        }
    }
}

pub struct Surface {
    pub dc: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    pub w: u32,
    pub h: u32,
}

impl Surface {
    pub fn new(gpu: &Gpu, hwnd: HWND, w: u32, h: u32) -> Result<Self> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w.max(1),
                Height: h.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = gpu.factory.CreateSwapChainForComposition(&gpu.dxgi, &desc, None)?;
            let dc = gpu.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let target = gpu.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = gpu.dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            gpu.dcomp.Commit()?;
            let s = Self { dc, swap, _target: target, _visual: visual, w: w.max(1), h: h.max(1) };
            s.bind()?;
            Ok(s)
        }
    }

    pub fn bind(&self) -> Result<()> {
        unsafe {
            let surf: IDXGISurface = self.swap.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bmp = self.dc.CreateBitmapFromDxgiSurface(&surf, Some(&props))?;
            self.dc.SetTarget(&bmp);
            self.dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Ok(())
    }

    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        if w == self.w && h == self.h {
            return Ok(());
        }
        unsafe {
            self.dc.SetTarget(None);
            self.swap.ResizeBuffers(0, w.max(1), h.max(1), DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.w = w.max(1);
        self.h = h.max(1);
        self.bind()
    }

    pub fn present(&self) -> Result<()> {
        #[cfg(test)]
        FOTO.with(|f| *f.borrow_mut() = leer(&self.dc));
        // Sin esperar el refresco de pantalla: DirectComposition ya muestra cada cuadro sincronizado.
        // Esperar aqui bloqueaba el hilo (una espera por cada ventana) y hacia todo lento.
        unsafe { self.swap.Present(0, DXGI_PRESENT(0)).ok() }
    }
}

// Solo en pruebas: el ultimo cuadro presentado, para fotografiar la barra, el dock y el notch sin verlos.
#[cfg(test)]
thread_local!(pub static FOTO: std::cell::RefCell<Option<(u32, u32, Vec<u8>)>> = const { std::cell::RefCell::new(None) });

/// Copia lo que hay dibujado en el destino de `dc` (BGRA).
#[cfg(test)]
pub fn leer(dc: &ID2D1DeviceContext) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let b: ID2D1Bitmap1 = dc.GetTarget().ok()?.cast().ok()?;
        let t = b.GetPixelSize();
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: b.GetPixelFormat(), dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, colorContext: std::mem::ManuallyDrop::new(None) };
        let l = dc.CreateBitmap(t, None, 0, &p).ok()?;
        l.CopyFromBitmap(None, &b, None).ok()?;
        let m = l.Map(D2D1_MAP_OPTIONS_READ).ok()?;
        let px = (0..t.height).flat_map(|f| std::slice::from_raw_parts(m.bits.add((f * m.pitch) as usize), t.width as usize * 4).to_vec()).collect();
        let _ = l.Unmap();
        Some((t.width, t.height, px))
    }
}

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

thread_local! {
    /// Formatos de texto ya creados (fuente, tamaño, negrita): crearlos es caro y se piden muchas veces por cuadro.
    static FORMATOS: std::cell::RefCell<std::collections::HashMap<(String, u32, bool), IDWriteTextFormat>> = Default::default();
    /// Un pincel por superficie: se le cambia el color en vez de crear uno nuevo en cada dibujo.
    static PINCELES: std::cell::RefCell<Vec<(usize, windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush)>> = Default::default();
}

/// Suelta el pincel de una superficie que se cierra: otra podria quedar en la misma direccion.
pub fn olvidar(dc: &ID2D1DeviceContext) {
    let clave = dc.as_raw() as usize;
    PINCELES.with(|p| p.borrow_mut().retain(|x| x.0 != clave));
}

/// Pincel de color reutilizado (mismo uso que CreateSolidColorBrush, sin crear uno nuevo cada vez).
pub fn pincel(dc: &ID2D1DeviceContext, color: &D2D1_COLOR_F) -> Result<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush> {
    let clave = dc.as_raw() as usize;
    PINCELES.with(|p| {
        let mut p = p.borrow_mut();
        if let Some((_, b)) = p.iter().find(|(k, _)| *k == clave) {
            unsafe { b.SetColor(color) };
            return Ok(b.clone());
        }
        let b = unsafe { dc.CreateSolidColorBrush(color, None)? };
        if p.len() > 24 {
            p.clear();
        }
        p.push((clave, b.clone()));
        Ok(b)
    })
}

pub fn text_format(dw: &IDWriteFactory, font: &str, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
    let clave = (font.to_string(), (size * 100.0).round() as u32, bold);
    if let Some(f) = FORMATOS.with(|m| m.borrow().get(&clave).cloned()) {
        // Se deja como recien creado: quien lo usa cambia alineacion o ajuste de lineas.
        unsafe {
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        return Ok(f);
    }
    let f = text_format_nuevo(dw, font, size, bold)?;
    FORMATOS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 300 {
            m.clear();
        }
        m.insert(clave, f.clone());
    });
    Ok(f)
}

/// Inter (OFL) viaja dentro del exe: se ve igual en todos los equipos, sin instalar nada.
pub const INTER: &[u8] = include_bytes!("../assets/fonts/InterVariable.ttf");

thread_local! {
    static COLECCION_INTER: std::cell::RefCell<Option<Option<IDWriteFontCollection>>> = const { std::cell::RefCell::new(None) };
}

/// Coleccion con Inter, creada una vez por hilo (None si DirectWrite no la acepta).
pub fn coleccion_inter(dw: &IDWriteFactory) -> Option<IDWriteFontCollection> {
    COLECCION_INTER.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| unsafe {
                coleccion_de(dw, INTER)
            })
            .clone()
    })
}

unsafe fn coleccion_de(dw: &IDWriteFactory, datos: &'static [u8]) -> Option<IDWriteFontCollection> {
    let f5: IDWriteFactory5 = dw.cast().ok()?;
    let loader = f5.CreateInMemoryFontFileLoader().ok()?;
    f5.RegisterFontFileLoader(&loader).ok()?;
    let file = loader.CreateInMemoryFontFileReference(&f5, datos.as_ptr() as *const _, datos.len() as u32, None).ok()?;
    let b = f5.CreateFontSetBuilder().ok()?;
    b.AddFontFile(&file).ok()?;
    let set = b.CreateFontSet().ok()?;
    f5.CreateFontCollectionFromFontSet(&set).ok()?.cast().ok()
}

/// Los simbolos de las apps en un estilo (`iconos::APPS`). None si no es una de esas familias.
fn coleccion_apps(dw: &IDWriteFactory, familia: &str) -> Option<IDWriteFontCollection> {
    thread_local!(static C: std::cell::RefCell<Vec<(&'static str, Option<IDWriteFontCollection>)>> = const { std::cell::RefCell::new(Vec::new()) });
    let a = crate::iconos::APPS.iter().find(|a| a.1 == familia)?;
    C.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(x) = c.iter().find(|x| x.0 == a.1) {
            return x.1.clone();
        }
        c.push((a.1, unsafe { coleccion_de(dw, a.2) }));
        c.last().and_then(|x| x.1.clone())
    })
}

/// Formato con peso exacto (100–900), para la tipografia del notch.
pub fn text_format_peso(dw: &IDWriteFactory, font: &str, size: f32, peso: i32) -> Result<IDWriteTextFormat> {
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<(String, u32, i32), IDWriteTextFormat>> = Default::default();
    }
    let clave = (font.to_string(), (size * 100.0).round() as u32, peso);
    if let Some(f) = CACHE.with(|c| c.borrow().get(&clave).cloned()) {
        return Ok(f);
    }
    let f = text_format_peso_nuevo(dw, font, size, peso)?;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 120 {
            c.clear();
        }
        c.insert(clave, f.clone());
    });
    Ok(f)
}

fn text_format_peso_nuevo(dw: &IDWriteFactory, font: &str, size: f32, peso: i32) -> Result<IDWriteTextFormat> {
    unsafe {
        let size = if font == crate::tema::INTER { size * crate::tema::INTER_ESCALA } else { size };
        let col = if font == "Inter" || font == crate::tema::INTER { coleccion_inter(dw) } else { None };
        let f = dw.CreateTextFormat(&HSTRING::from(font), col.as_ref(), DWRITE_FONT_WEIGHT(peso), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &HSTRING::from("es-cl"))?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

fn text_format_nuevo(dw: &IDWriteFactory, font: &str, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
    unsafe {
        let size = if font == crate::tema::INTER { size * crate::tema::INTER_ESCALA } else { size };
        let col = if font == "Inter" || font == crate::tema::INTER { coleccion_inter(dw) } else { coleccion_apps(dw, font) };
        let f = dw.CreateTextFormat(
            &HSTRING::from(font),
            col.as_ref(),
            if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("es-cl"),
        )?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

pub fn draw_text(dc: &ID2D1DeviceContext, fmt: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, color: D2D1_COLOR_F, align: DWRITE_TEXT_ALIGNMENT) {
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        if crate::lector::activo() {
            // Lo que ocupa de verdad, no toda la caja: asi se sabe de que boton es.
            let w = (s.chars().count() as f32 * fmt.GetFontSize() * 0.5).min(r.right - r.left);
            let x = if align == DWRITE_TEXT_ALIGNMENT_TRAILING { r.right - w } else if align == DWRITE_TEXT_ALIGNMENT_CENTER { (r.left + r.right - w) / 2.0 } else { r.left };
            crate::lector::anotar(dc, s, D2D_RECT_F { left: x, right: x + w, ..r }, s.chars().next().is_some_and(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)));
        }
        if let Ok(brush) = pincel(dc, &color) {
            let w: Vec<u16> = s.encode_utf16().collect();
            dc.DrawText(&w, fmt, &r, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

/// Coleccion con las fuentes de iconos incluidas en el ejecutable (Windows 10 1703 o superior).
fn cargar_iconos(dw: &IDWriteFactory) -> Result<IDWriteFontCollection> {
    unsafe {
        let f5: IDWriteFactory5 = dw.cast()?;
        let loader = f5.CreateInMemoryFontFileLoader()?;
        f5.RegisterFontFileLoader(&loader)?;
        let builder = f5.CreateFontSetBuilder()?;
        // Algunos estilos comparten fuente (MingCute linea y relleno): se agrega una sola vez.
        let mut vistas = std::collections::HashSet::new();
        for e in crate::iconos::ESTILOS.iter() {
            if !vistas.insert(e.familia) {
                continue;
            }
            let file = loader.CreateInMemoryFontFileReference(&f5, e.datos.as_ptr() as *const _, e.datos.len() as u32, None)?;
            builder.AddFontFile(&file)?;
        }
        let set = builder.CreateFontSet()?;
        let col = f5.CreateFontCollectionFromFontSet(&set)?;
        col.cast()
    }
}

thread_local! {
    /// Formatos de iconos ya creados (la barra se redibuja hasta 25 veces por segundo con la
    /// barra de sonido y antes creaba uno por estilo en cada cuadro).
    static FORMATOS_ICO: std::cell::RefCell<std::collections::HashMap<(String, u32), IDWriteTextFormat>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn icon_format(gpu: &Gpu, estilo: &str, size: f32) -> Result<IDWriteTextFormat> {
    let clave = (estilo.to_string(), (size * 100.0).round() as u32);
    if let Some(f) = FORMATOS_ICO.with(|m| m.borrow().get(&clave).cloned()) {
        return Ok(f);
    }
    let f = icon_format_nuevo(gpu, estilo, size)?;
    FORMATOS_ICO.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 200 {
            m.clear();
        }
        m.insert(clave, f.clone());
    });
    Ok(f)
}

fn icon_format_nuevo(gpu: &Gpu, estilo: &str, size: f32) -> Result<IDWriteTextFormat> {
    unsafe {
        let fam = crate::iconos::estilo(estilo).familia;
        let f = gpu.dwrite.CreateTextFormat(
            &HSTRING::from(fam),
            gpu.iconos.as_ref(),
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("es-cl"),
        )?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(f)
    }
}

/// Ancho del texto en pixeles.
/// Ancho de un icono: el mayor entre su avance y su tinta real, para que un glifo que sobresale de su caja no se pegue al vecino.
pub fn medir_icono(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str) -> f32 {
    let base = medir(dw, fmt, s);
    unsafe {
        let w: Vec<u16> = s.encode_utf16().collect();
        let caja = 1000.0;
        if let Ok(l) = dw.CreateTextLayout(&w, fmt, caja, caja) {
            if let Ok(o) = l.GetOverhangMetrics() {
                let tinta = caja + o.left + o.right;
                if tinta > base {
                    return tinta.ceil();
                }
            }
        }
    }
    base
}

pub fn medir(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str) -> f32 {
    unsafe {
        let w: Vec<u16> = s.encode_utf16().collect();
        match dw.CreateTextLayout(&w, fmt, 4000.0, 200.0) {
            Ok(l) => {
                let mut m = DWRITE_TEXT_METRICS::default();
                if l.GetMetrics(&mut m).is_ok() {
                    m.widthIncludingTrailingWhitespace
                } else {
                    0.0
                }
            }
            Err(_) => 0.0,
        }
    }
}

use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::WindowsAndMessaging::HICON;

fn wic() -> Option<IWICImagingFactory> {
    unsafe { windows::Win32::System::Com::CoCreateInstance(&CLSID_WICImagingFactory, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).ok() }
}

fn a_d2d(dc: &ID2D1DeviceContext, f: &IWICImagingFactory, fuente: &IWICBitmapSource) -> Option<ID2D1Bitmap1> {
    unsafe {
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        dc.CreateBitmapFromWicBitmap(&conv, None).ok()
    }
}

/// Imagen (PNG, JPG...) desde un archivo a mapa de bits de Direct2D.
pub fn bitmap_archivo(dc: &ID2D1DeviceContext, ruta: &str) -> Option<ID2D1Bitmap1> {
    unsafe {
        let f = wic()?;
        let dec = f.CreateDecoderFromFilename(&windows::core::HSTRING::from(ruta), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        a_d2d(dc, &f, &frame.cast().ok()?)
    }
}

/// Imagen (PNG, JPG...) en memoria a mapa de bits de Direct2D.
pub fn bitmap_bytes(dc: &ID2D1DeviceContext, datos: &[u8]) -> Option<ID2D1Bitmap1> {
    unsafe {
        let f = wic()?;
        let s = windows::Win32::UI::Shell::SHCreateMemStream(Some(datos))?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        a_d2d(dc, &f, &frame.cast().ok()?)
    }
}

/// Mapa de bits de Windows (con transparencia premultiplicada, como el que entrega el shell) a Direct2D.
pub fn bitmap_hbitmap(dc: &ID2D1DeviceContext, hbm: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<ID2D1Bitmap1> {
    unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromHBITMAP(hbm, windows::Win32::Graphics::Gdi::HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
        a_d2d(dc, &f, &b.cast().ok()?)
    }
}

/// Como `bitmap_hbitmap`, pero ademas devuelve el recuadro donde hay dibujo (sin el borde
/// transparente), para que todos los iconos se vean del mismo tamano.
pub fn bitmap_hbitmap_ajustado(dc: &ID2D1DeviceContext, hbm: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<(ID2D1Bitmap1, D2D_RECT_F)> {
    unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromHBITMAP(hbm, windows::Win32::Graphics::Gdi::HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        let fuente: IWICBitmapSource = b.cast().ok()?;
        conv.Initialize(&fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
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
        let bm = dc.CreateBitmapFromWicBitmap(&conv, None).ok()?;
        Some((bm, caja))
    }
}

/// Icono de Windows a mapa de bits de Direct2D.
pub fn bitmap_icono(dc: &ID2D1DeviceContext, icono: HICON) -> Option<ID2D1Bitmap1> {
    unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromHICON(icono).ok()?;
        a_d2d(dc, &f, &b.cast().ok()?)
    }
}

/// Dibuja la imagen ajustada a `r` (recortando para llenar) con esquinas redondeadas.
pub fn dibujar_imagen(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap1, r: D2D_RECT_F, radio: f32) {
    unsafe {
        let tam = bmp.GetSize();
        if tam.width <= 0.0 || tam.height <= 0.0 {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let esc = (w / tam.width).max(h / tam.height);
        let (dx, dy) = (r.left + (w - tam.width * esc) / 2.0, r.top + (h - tam.height * esc) / 2.0);
        let Ok(pincel) = dc.CreateBitmapBrush(bmp, None, None) else { return };
        pincel.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: esc, M12: 0.0, M21: 0.0, M22: esc, M31: dx, M32: dy });
        let _ = pincel.cast::<ID2D1BitmapBrush1>().map(|b| b.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC));
        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &pincel);
    }
}

/// Dibuja un icono centrado segun su tinta real (no segun la caja de la fuente),
/// para que quede perfectamente centrado en `r` sin importar el estilo de iconos.
pub fn draw_icono(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, color: D2D1_COLOR_F) {
    unsafe {
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let w: Vec<u16> = s.encode_utf16().collect();
        let caja = 1000.0;
        let Ok(l) = dw.CreateTextLayout(&w, fmt, caja, caja) else { return };
        let Ok(o) = l.GetOverhangMetrics() else { return };
        let (il, it, ir, ib) = (-o.left, -o.top, caja + o.right, caja + o.bottom);
        let (cx, cy) = ((il + ir) / 2.0, (it + ib) / 2.0);
        let (rx, ry) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        crate::lector::anotar(dc, s, r, true);
        if let Ok(b) = dc.CreateSolidColorBrush(&color, None) {
            dc.DrawTextLayout(windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: (rx - cx).round(), y: (ry - cy).round() }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
}

/// Caratula como fondo de un elemento (estilo YASB): transparente y difuminada hacia los bordes.
pub fn dibujar_portada_fondo(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap1, r: D2D_RECT_F, radio: f32, opacidad: f32, fondo: D2D1_COLOR_F) {
    unsafe {
        let tam = bmp.GetSize();
        if tam.width <= 0.0 || tam.height <= 0.0 {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let esc = (w / tam.width).max(h / tam.height);
        let (dx, dy) = (r.left + (w - tam.width * esc) / 2.0, r.top + (h - tam.height * esc) / 2.0);
        let Ok(pincel) = dc.CreateBitmapBrush(bmp, None, None) else { return };
        pincel.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: esc, M12: 0.0, M21: 0.0, M22: esc, M31: dx, M32: dy });
        pincel.SetOpacity(opacidad.clamp(0.05, 1.0));
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio };
        dc.FillRoundedRectangle(&rr, &pincel);
        // Difuminado hacia los bordes izquierdo y derecho con el color de la barra.
        let paradas = [
            D2D1_GRADIENT_STOP { position: 0.0, color: fondo },
            D2D1_GRADIENT_STOP { position: 0.28, color: D2D1_COLOR_F { a: 0.0, ..fondo } },
            D2D1_GRADIENT_STOP { position: 0.72, color: D2D1_COLOR_F { a: 0.0, ..fondo } },
            D2D1_GRADIENT_STOP { position: 1.0, color: fondo },
        ];
        if let Ok(col) = dc.CreateGradientStopCollection(&paradas, D2D1_COLOR_SPACE_SRGB, D2D1_COLOR_SPACE_SRGB, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_EXTEND_MODE_CLAMP, D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: r.left, y: 0.0 },
                endPoint: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: r.right, y: 0.0 },
            };
            if let Ok(g) = dc.CreateLinearGradientBrush(&props, None, &col) {
                dc.FillRoundedRectangle(&rr, &g);
            }
        }
    }
}

/// Activa o quita el desenfoque real detras de la ventana (estilo Cristal).
/// Usa SetWindowCompositionAttribute de user32, el mismo que usan TranslucentTB y otras barras.
pub fn desenfoque(hwnd: windows::Win32::Foundation::HWND, activo: bool) {
    #[repr(C)]
    struct Acento {
        estado: u32,
        banderas: u32,
        color: u32,
        animacion: u32,
    }
    #[repr(C)]
    struct Datos {
        atributo: u32,
        datos: *mut std::ffi::c_void,
        tam: usize,
    }
    type Fn = unsafe extern "system" fn(windows::Win32::Foundation::HWND, *mut Datos) -> i32;
    unsafe {
        use windows::core::{s, w};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        let Ok(lib) = LoadLibraryW(w!("user32.dll")) else { return };
        let Some(p) = GetProcAddress(lib, s!("SetWindowCompositionAttribute")) else { return };
        let f: Fn = std::mem::transmute(p);
        // 4 = desenfoque acrilico; el tinte lo pone la barra al dibujar, por eso el color va transparente.
        let mut a = Acento { estado: if activo { 4 } else { 0 }, banderas: 0, color: 0x0100_0000, animacion: 0 };
        let mut d = Datos { atributo: 19, datos: &mut a as *mut _ as *mut _, tam: std::mem::size_of::<Acento>() };
        let _ = f(hwnd, &mut d);
    }
}

/// Pincel con el degradado de Hyprland (cian a verde, 45 grados) sobre un rectangulo.
pub fn pincel_hype(dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext, r: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, alfa: f32) -> Option<windows::Win32::Graphics::Direct2D::ID2D1LinearGradientBrush> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_GRADIENT_STOP, D2D_POINT_2F};
    use windows::Win32::Graphics::Direct2D::*;
    unsafe {
        let rt: ID2D1RenderTarget = dc.cast().ok()?;
        let paradas = [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgba(0.2, 0.8, 1.0, alfa) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(0.0, 1.0, 0.6, alfa) },
        ];
        let col = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        // 45 grados: de la esquina de abajo a la izquierda hacia la de arriba a la derecha, sobre un cuadrado.
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let m = ((r.right - r.left).max(r.bottom - r.top)) / 2.0;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: cx - m, y: cy + m }, endPoint: D2D_POINT_2F { x: cx + m, y: cy - m } };
        rt.CreateLinearGradientBrush(&props, None, &col).ok()
    }
}

/// Imagen BGRA opaca en memoria (por ejemplo, una pagina de PDF) a mapa de bits de Direct2D.
pub fn bitmap_bgra(dc: &ID2D1DeviceContext, w: u32, h: u32, datos: &[u8]) -> Option<ID2D1Bitmap1> {
    if w == 0 || h == 0 || datos.len() < (w * h * 4) as usize {
        return None;
    }
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(datos.as_ptr() as *const _), w * 4, &props).ok()
    }
}

/// Cuadrado de esquinas continuas (superelipse) de lado 1: la forma de los iconos «Vantel Mapple».
fn superelipse(dc: &ID2D1DeviceContext) -> Option<ID2D1PathGeometry> {
    thread_local!(static FORMA: std::cell::RefCell<Option<(usize, ID2D1PathGeometry)>> = const { std::cell::RefCell::new(None) });
    unsafe {
        let fab = dc.GetFactory().ok()?;
        let de = fab.as_raw() as usize;
        if let Some(g) = FORMA.with(|f| f.borrow().as_ref().filter(|x| x.0 == de).map(|x| x.1.clone())) {
            return Some(g);
        }
        let g = fab.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        let punto = |i: u32| {
            let (sn, cs) = (i as f32 / 96.0 * std::f32::consts::TAU).sin_cos();
            let e = |v: f32| v.signum() * v.abs().powf(2.0 / 5.0) / 2.0 + 0.5;
            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: e(cs), y: e(sn) }
        };
        s.BeginFigure(punto(0), D2D1_FIGURE_BEGIN_FILLED);
        for i in 1..96 {
            s.AddLine(punto(i));
        }
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close().ok()?;
        FORMA.with(|f| *f.borrow_mut() = Some((de, g.clone())));
        Some(g)
    }
}

fn a_unidad(r: D2D_RECT_F) -> windows::Foundation::Numerics::Matrix3x2 {
    windows::Foundation::Numerics::Matrix3x2 { M11: r.right - r.left, M12: 0.0, M21: 0.0, M22: r.bottom - r.top, M31: r.left, M32: r.top }
}

/// Base de un icono Mapple: sombra corta, degradado de arriba a abajo y un filo de luz.
pub fn base_mapple(dc: &ID2D1DeviceContext, r: D2D_RECT_F, arriba: D2D1_COLOR_F, abajo: D2D1_COLOR_F, alfa: f32) {
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_GRADIENT_STOP, D2D_POINT_2F};
    let Some(g) = superelipse(dc) else { return };
    let lado = (r.right - r.left).max(1.0);
    unsafe {
        let mut base = Default::default();
        dc.GetTransform(&mut base);
        for (baja, a) in [(0.030, 0.10), (0.016, 0.14)] {
            if let Ok(b) = pincel(dc, &D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: a * alfa }) {
                let y = lado * baja;
                dc.SetTransform(&crate::dock_lado::por(&a_unidad(D2D_RECT_F { top: r.top + y, bottom: r.bottom + y, ..r }), &base));
                dc.FillGeometry(&g, &b, None);
            }
        }
        dc.SetTransform(&crate::dock_lado::por(&a_unidad(r), &base));
        let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { a: alfa, ..arriba } }, D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { a: alfa, ..abajo } }];
        if let Ok(rt) = dc.cast::<ID2D1RenderTarget>() {
            if let Ok(b) = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|c| rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: 1.0 } }, None, &c)) {
                dc.FillGeometry(&g, &b, None);
            }
        }
        if let Ok(b) = pincel(dc, &D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.22 * alfa }) {
            dc.DrawGeometry(&g, &b, 1.0 / lado, None);
        }
        dc.SetTransform(&base);
    }
}

/// Un icono que ya llena su cuadro, recortado con la forma Mapple (sin poner una base detras).
pub fn icono_mapple(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap1, src: D2D_RECT_F, r: D2D_RECT_F, alfa: f32) {
    let Some(g) = superelipse(dc) else { return };
    unsafe {
        let Ok(b) = dc.CreateBitmapBrush(bmp, None, None) else { return };
        let mut base = Default::default();
        dc.GetTransform(&mut base);
        // Un poco mas grande que la forma: asi no asoman sus propias esquinas redondeadas.
        let k = 1.07;
        let (sw, sh) = ((src.right - src.left).max(1.0), (src.bottom - src.top).max(1.0));
        b.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: k / sw, M12: 0.0, M21: 0.0, M22: k / sh, M31: 0.5 - k / 2.0 - src.left * k / sw, M32: 0.5 - k / 2.0 - src.top * k / sh });
        b.SetOpacity(alfa);
        let _ = b.cast::<ID2D1BitmapBrush1>().map(|b| b.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC));
        dc.SetTransform(&crate::dock_lado::por(&a_unidad(r), &base));
        dc.FillGeometry(&g, &b, None);
        // Un pelo de luz: un icono negro no se pierde sobre un dock negro.
        if let Ok(b) = pincel(dc, &D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.16 * alfa }) {
            dc.DrawGeometry(&g, &b, 1.0 / (r.right - r.left).max(1.0), None);
        }
        dc.SetTransform(&base);
    }
}

/// El dibujo llena su cuadro (una placa con esquinas redondeadas) en vez de ser una figura suelta.
pub fn llena_cuadro(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap1, src: D2D_RECT_F) -> bool {
    let (sw, sh) = (src.right - src.left, src.bottom - src.top);
    if sw < 8.0 || sh < 8.0 || (sw / sh - 1.0).abs() > 0.08 {
        return false;
    }
    unsafe {
        let t = bmp.GetPixelSize();
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: bmp.GetPixelFormat(), dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, colorContext: std::mem::ManuallyDrop::new(None) };
        let Ok(lee) = dc.CreateBitmap(t, None, 0, &p) else { return false };
        if lee.CopyFromBitmap(None, bmp, None).is_err() {
            return false;
        }
        let Ok(m) = lee.Map(D2D1_MAP_OPTIONS_READ) else { return false };
        let (mut si, mut todos) = (0u32, 0u32);
        const N: u32 = 40;
        for j in 0..N {
            for i in 0..N {
                let x = ((src.left + sw * (i as f32 + 0.5) / N as f32) as u32).min(t.width - 1);
                let y = ((src.top + sh * (j as f32 + 0.5) / N as f32) as u32).min(t.height - 1);
                si += (*m.bits.add((y * m.pitch + x * 4 + 3) as usize) > 230) as u32;
                todos += 1;
            }
        }
        let _ = lee.Unmap();
        // Un circulo cubre 79 %; una placa redondeada, mas de 90 %.
        si as f32 / todos as f32 > 0.88
    }
}

//! Convertir, achicar, girar y limpiar imagenes.
//!
//! Abre todo lo que entiende Windows (tambien HEIC, WebP, AVIF y RAW si esta su extension). JPEG, PNG
//! y TIFF los escribe Windows; WebP y AVIF, codificadores en Rust. Al convertir no se copian los datos
//! ocultos (lugar, camara, fecha): la imagen nueva sale limpia.

use std::path::Path;

use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Foundation::{GENERIC_READ, HGLOBAL};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, IPropertyBag2, PROPBAG2};
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STREAM_SEEK_SET};

use crate::imagenes::fabrica;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Formato {
    Jpeg,
    Png,
    Webp,
    Avif,
    Tiff,
    Ico,
    Pdf,
    Gif,
    Bmp,
    Jxl,
    Qoi,
}

impl Formato {
    pub fn ext(self) -> &'static str {
        match self {
            Formato::Jpeg => "jpg",
            Formato::Png => "png",
            Formato::Webp => "webp",
            Formato::Avif => "avif",
            Formato::Tiff => "tif",
            Formato::Ico => "ico",
            Formato::Pdf => "pdf",
            Formato::Gif => "gif",
            Formato::Bmp => "bmp",
            Formato::Jxl => "jxl",
            Formato::Qoi => "qoi",
        }
    }
    /// Se puede elegir entre mas liviana y mejor calidad.
    pub fn con_calidad(self) -> bool {
        matches!(self, Formato::Jpeg | Formato::Webp | Formato::Avif | Formato::Pdf | Formato::Jxl)
    }
}

/// Pixeles RGBA sin premultiplicar.
#[derive(Clone)]
pub struct Imagen {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

pub const ABRE: &[&str] = &["jpg", "jpeg", "jfif", "png", "webp", "avif", "bmp", "gif", "tif", "tiff", "ico", "heic", "heif", "dng", "cr2", "nef", "arw", "jxl", "qoi", "jxr", "cr3", "orf", "rw2", "raf"];

pub fn es_imagen(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ABRE.contains(&e.as_str())
}

fn texto(e: windows::core::Error) -> String {
    match e.code().0 as u32 {
        // Falta el decodificador, o el archivo no es lo que dice.
        0x88982F50 | 0x88982F07 | 0x88982F60 | 0x88982F61 => crate::i18n::tr("Windows no puede abrir esta imagen. Puede estar dañada o faltar su extensión de la Microsoft Store.").into(),
        _ => e.message(),
    }
}

/// Una imagen que ya esta en memoria (las de adentro de un documento).
pub fn de_memoria(b: &[u8]) -> Option<Imagen> {
    unsafe {
        let s = windows::Win32::UI::Shell::SHCreateMemStream(Some(b))?;
        let f = fabrica().ok()?;
        let c = f.CreateFormatConverter().ok()?;
        c.Initialize(&f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        pixeles(&c.cast().ok()?).ok()
    }
}

/// QOI: un formato simple y sin perdida que usan algunos juegos. Windows no lo conoce.
fn de_qoi(b: &[u8]) -> Option<Imagen> {
    if b.get(..4)? != b"qoif" {
        return None;
    }
    let n = |i: usize| b.get(i..i + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()));
    let (w, h) = (n(4)?, n(8)?);
    let total = w as usize * h as usize;
    if total == 0 || total > 400_000_000 {
        return None;
    }
    let mut px = Vec::with_capacity(total.min(b.len() * 62) * 4);
    let (mut p, mut tabla, mut i) = ([0u8, 0, 0, 255], [[0u8; 4]; 64], 14);
    while px.len() < total * 4 {
        let t = *b.get(i)?;
        i += 1;
        let mut veces = 1;
        match t {
            0xFE | 0xFF => {
                let k = if t == 0xFF { 4 } else { 3 };
                p[..k].copy_from_slice(b.get(i..i + k)?);
                i += k;
            }
            0..=0x3F => p = tabla[t as usize],
            0x40..=0x7F => {
                for (c, d) in [(0, t >> 4), (1, t >> 2), (2, t)] {
                    p[c] = p[c].wrapping_add(d & 3).wrapping_sub(2);
                }
            }
            0x80..=0xBF => {
                let (g, x) = ((t & 0x3F).wrapping_sub(32), *b.get(i)?);
                i += 1;
                p[0] = p[0].wrapping_add(g).wrapping_add(x >> 4).wrapping_sub(8);
                p[1] = p[1].wrapping_add(g);
                p[2] = p[2].wrapping_add(g).wrapping_add(x & 15).wrapping_sub(8);
            }
            _ => veces = (t & 0x3F) as usize + 1,
        }
        tabla[lugar(p)] = p;
        for _ in 0..veces.min(total - px.len() / 4) {
            px.extend(p);
        }
    }
    Some(Imagen { w, h, px })
}

fn lugar(p: [u8; 4]) -> usize {
    (p[0] as usize * 3 + p[1] as usize * 5 + p[2] as usize * 7 + p[3] as usize * 11) % 64
}

fn a_qoi(i: &Imagen) -> Vec<u8> {
    let mut v = b"qoif".to_vec();
    v.extend(i.w.to_be_bytes());
    v.extend(i.h.to_be_bytes());
    v.extend([4, 0]);
    let (mut antes, mut tabla, mut igual) = ([0u8, 0, 0, 255], [[0u8; 4]; 64], 0u8);
    let ultimo = i.px.len() / 4;
    for (k, p) in i.px.chunks_exact(4).enumerate() {
        let p = [p[0], p[1], p[2], p[3]];
        if p == antes {
            igual += 1;
            if igual == 62 || k + 1 == ultimo {
                v.push(0xC0 | (igual - 1));
                igual = 0;
            }
            continue;
        }
        if igual > 0 {
            v.push(0xC0 | (igual - 1));
            igual = 0;
        }
        if tabla[lugar(p)] == p {
            v.push(lugar(p) as u8);
        } else if p[3] != antes[3] {
            v.push(0xFF);
            v.extend(p);
        } else {
            let d = [0, 1, 2].map(|c| p[c].wrapping_sub(antes[c]) as i8);
            let (r, b) = (d[0].wrapping_sub(d[1]), d[2].wrapping_sub(d[1]));
            if d.iter().all(|x| (-2..2).contains(x)) {
                v.push(0x40 | ((d[0] + 2) as u8) << 4 | ((d[1] + 2) as u8) << 2 | (d[2] + 2) as u8);
            } else if (-32..32).contains(&d[1]) && (-8..8).contains(&r) && (-8..8).contains(&b) {
                v.extend([0x80 | (d[1] + 32) as u8, ((r + 8) as u8) << 4 | (b + 8) as u8]);
            } else {
                v.extend([0xFE, p[0], p[1], p[2]]);
            }
        }
        tabla[lugar(p)] = p;
        antes = p;
    }
    v.extend([0, 0, 0, 0, 0, 0, 0, 1]);
    v
}

pub fn abrir(p: &Path) -> Result<Imagen, String> {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("qoi")) {
        let b = std::fs::read(p).map_err(|e| e.to_string())?;
        return de_qoi(&b).ok_or_else(|| crate::i18n::tr("Esta imagen está dañada.").into());
    }
    let r = || -> windows::core::Result<Imagen> {
        unsafe {
            let f = fabrica()?;
            let d = f.CreateDecoderFromFilename(&HSTRING::from(p.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            // En un icono, la primera no siempre es la mas grande.
            let mut mejor = d.GetFrame(0)?;
            if d.GetContainerFormat()? == GUID_ContainerFormatIco {
                let area = |c: &IWICBitmapFrameDecode| {
                    let (mut w, mut h) = (0, 0);
                    let _ = c.GetSize(&mut w, &mut h);
                    w * h
                };
                for i in 1..d.GetFrameCount()? {
                    let c = d.GetFrame(i)?;
                    if area(&c) > area(&mejor) {
                        mejor = c;
                    }
                }
            }
            let gira = orientacion(&mejor);
            let mut o: IWICBitmapSource = mejor.cast()?;
            let c = f.CreateFormatConverter()?;
            c.Initialize(&o, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            o = c.cast()?;
            if gira != WICBitmapTransformRotate0 {
                let r = f.CreateBitmapFlipRotator()?;
                // El giro lee la imagen a saltos: primero se pasa entera a memoria.
                let m = f.CreateBitmapFromSource(&o, WICBitmapCacheOnLoad)?;
                r.Initialize(&m, gira)?;
                o = r.cast()?;
            }
            pixeles(&o)
        }
    };
    r().map_err(texto)
}

unsafe fn pixeles(o: &IWICBitmapSource) -> windows::core::Result<Imagen> {
    let (mut w, mut h) = (0, 0);
    o.GetSize(&mut w, &mut h)?;
    let mut px = vec![0u8; w as usize * h as usize * 4];
    // Por franjas: una foto enorme no cabe en un solo pedido.
    let paso = w as usize * 4;
    for (i, t) in px.chunks_mut(paso * 1024).enumerate() {
        let n = (t.len() / paso) as i32;
        o.CopyPixels(&WICRect { X: 0, Y: i as i32 * 1024, Width: w as i32, Height: n }, paso as u32, t)?;
    }
    Ok(Imagen { w, h, px })
}

/// Las camaras guardan la foto acostada y anotan como hay que girarla.
pub(crate) unsafe fn orientacion(c: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let Ok(m) = c.GetMetadataQueryReader() else { return WICBitmapTransformRotate0 };
    let v = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"].iter().find_map(|q| {
        let mut p = windows::core::PROPVARIANT::default();
        m.GetMetadataByName(&HSTRING::from(*q), &mut p).ok()?;
        u32::try_from(&p).ok()
    });
    match v {
        Some(2) => WICBitmapTransformFlipHorizontal,
        Some(3) => WICBitmapTransformRotate180,
        Some(4) => WICBitmapTransformFlipVertical,
        Some(5) => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        Some(6) => WICBitmapTransformRotate90,
        Some(7) => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        Some(8) => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

impl Imagen {
    /// Un cuarto de vuelta a la derecha, `veces` veces.
    pub fn girar(self, veces: u32) -> Imagen {
        let mut i = self;
        for _ in 0..veces % 4 {
            let (w, h) = (i.w as usize, i.h as usize);
            let mut px = vec![0u8; i.px.len()];
            for y in 0..h {
                for x in 0..w {
                    let (a, b) = ((y * w + x) * 4, (x * h + (h - 1 - y)) * 4);
                    px[b..b + 4].copy_from_slice(&i.px[a..a + 4]);
                }
            }
            i = Imagen { w: i.h, h: i.w, px };
        }
        i
    }

    /// Achica para que el lado mas largo mida `lado`. Nunca agranda.
    pub fn achicar(self, lado: u32) -> Result<Imagen, String> {
        let m = self.w.max(self.h);
        if lado == 0 || m <= lado {
            return Ok(self);
        }
        let e = lado as f64 / m as f64;
        self.a_medida(((self.w as f64 * e).round() as u32).max(1), ((self.h as f64 * e).round() as u32).max(1))
    }

    /// Solo el trozo pedido (sin salirse).
    pub fn recortar(&self, x: u32, y: u32, w: u32, h: u32) -> Imagen {
        let (x, y) = (x.min(self.w - 1), y.min(self.h - 1));
        let (w, h) = (w.clamp(1, self.w - x), h.clamp(1, self.h - y));
        let px = (y..y + h).flat_map(|f| self.px[((f * self.w + x) * 4) as usize..((f * self.w + x + w) * 4) as usize].iter().copied()).collect();
        Imagen { w, h, px }
    }

    fn a_medida(&self, w: u32, h: u32) -> Result<Imagen, String> {
        unsafe {
            (|| {
                let f = fabrica()?;
                // Se achica premultiplicado: si no, los bordes transparentes toman color.
                let b = f.CreateBitmapFromMemory(self.w, self.h, &GUID_WICPixelFormat32bppRGBA, self.w * 4, &self.px)?;
                let conv = |o: &IWICBitmapSource, pf: &GUID| -> windows::core::Result<IWICBitmapSource> {
                    let c = f.CreateFormatConverter()?;
                    c.Initialize(o, pf, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
                    c.cast()
                };
                let s = f.CreateBitmapScaler()?;
                s.Initialize(&conv(&b.cast()?, &GUID_WICPixelFormat32bppPRGBA)?, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
                pixeles(&conv(&s.cast()?, &GUID_WICPixelFormat32bppRGBA)?)
            })()
            .map_err(texto)
        }
    }

    pub fn opaca(&self) -> bool {
        self.px.chunks_exact(4).all(|p| p[3] == 255)
    }

    /// RGB sobre fondo blanco, para los formatos sin transparencia.
    fn sobre_blanco(&self) -> Vec<u8> {
        self.px.chunks_exact(4).flat_map(|p| [0, 1, 2].map(|k| ((p[k] as u32 * p[3] as u32 + 255 * (255 - p[3] as u32) + 127) / 255) as u8)).collect()
    }
}

/// Escribe con un codificador de Windows. `px` en RGB (3) o RGBA (4).
fn con_windows(cont: &GUID, w: u32, h: u32, px: &[u8], calidad: Option<f32>) -> Result<Vec<u8>, String> {
    let r = || -> windows::core::Result<Vec<u8>> {
        unsafe {
            let f = fabrica()?;
            let s = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
            let e = f.CreateEncoder(cont, &GUID::zeroed())?;
            e.Initialize(&s, WICBitmapEncoderNoCache)?;
            let (mut c, mut bolsa) = (None, None::<IPropertyBag2>);
            e.CreateNewFrame(&mut c, &mut bolsa)?;
            let c = c.ok_or(windows::core::Error::empty())?;
            if let (Some(q), Some(b)) = (calidad, &bolsa) {
                let mut n: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
                let p = PROPBAG2 { pstrName: windows::core::PWSTR(n.as_mut_ptr()), ..Default::default() };
                b.Write(1, &p, &windows::core::VARIANT::from(q))?;
            }
            c.Initialize(bolsa.as_ref())?;
            c.SetSize(w, h)?;
            let rgba = px.len() == w as usize * h as usize * 4;
            let origen = f.CreateBitmapFromMemory(w, h, if rgba { &GUID_WICPixelFormat32bppRGBA } else { &GUID_WICPixelFormat24bppRGB }, w * if rgba { 4 } else { 3 }, px)?;
            let mut pf = if rgba { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
            c.SetPixelFormat(&mut pf)?;
            let conv = f.CreateFormatConverter()?;
            conv.Initialize(&origen, &pf, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            c.WriteSource(&conv, std::ptr::null())?;
            c.Commit()?;
            e.Commit()?;
            leer_flujo(&s)
        }
    };
    r().map_err(texto)
}

unsafe fn leer_flujo(s: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut st = Default::default();
    s.Stat(&mut st, STATFLAG_NONAME)?;
    let mut v = vec![0u8; st.cbSize as usize];
    s.Seek(0, STREAM_SEEK_SET, None)?;
    s.Read(v.as_mut_ptr() as *mut _, v.len() as u32, None).ok()?;
    Ok(v)
}

/// `calidad` de 1 a 100.
pub fn codificar(i: &Imagen, f: Formato, calidad: u32) -> Result<Vec<u8>, String> {
    let q = calidad.clamp(1, 100);
    let opaca = i.opaca();
    let rgb = || if opaca { i.px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect() } else { i.sobre_blanco() };
    match f {
        Formato::Jpeg => con_windows(&GUID_ContainerFormatJpeg, i.w, i.h, &rgb(), Some(q as f32 / 100.0)),
        Formato::Png if opaca => con_windows(&GUID_ContainerFormatPng, i.w, i.h, &rgb(), None),
        Formato::Png => con_windows(&GUID_ContainerFormatPng, i.w, i.h, &i.px, None),
        Formato::Tiff if opaca => con_windows(&GUID_ContainerFormatTiff, i.w, i.h, &rgb(), None),
        Formato::Tiff => con_windows(&GUID_ContainerFormatTiff, i.w, i.h, &i.px, None),
        Formato::Webp => {
            if i.w > 16383 || i.h > 16383 {
                return Err(crate::i18n::tr("WebP no admite imágenes de más de 16 383 píxeles por lado.").into());
            }
            let e = webp_lossy::Encoder::new(webp_lossy::Config::new(q as f32));
            if opaca { e.encode_rgb(i.w, i.h, &rgb()) } else { e.encode_rgba(i.w, i.h, &i.px) }.map_err(|e| format!("WebP: {e:?}"))
        }
        Formato::Avif => {
            use ravif::{Img, RGB8, RGBA8};
            // Velocidad 7: cerca del mejor tamano en una fraccion del tiempo.
            let e = ravif::Encoder::new().with_quality(q as f32).with_alpha_quality(q as f32).with_speed(7);
            let (w, h) = (i.w as usize, i.h as usize);
            let r = if opaca {
                let v: Vec<RGB8> = i.px.chunks_exact(4).map(|p| RGB8::new(p[0], p[1], p[2])).collect();
                e.encode_rgb(Img::new(&v[..], w, h))
            } else {
                let v: Vec<RGBA8> = i.px.chunks_exact(4).map(|p| RGBA8::new(p[0], p[1], p[2], p[3])).collect();
                e.encode_rgba(Img::new(&v[..], w, h))
            };
            r.map(|x| x.avif_file).map_err(|e| format!("AVIF: {e}"))
        }
        Formato::Ico => icono(i),
        Formato::Bmp => con_windows(&GUID_ContainerFormatBmp, i.w, i.h, &rgb(), None),
        Formato::Qoi => Ok(a_qoi(i)),
        Formato::Jxl => super::rusty::jxl::encode(i.w, i.h, &i.px, !opaca, q as f32).map_err(|e| format!("JPEG XL: {e}")),
        Formato::Gif => {
            let (Ok(w), Ok(h)) = (u16::try_from(i.w), u16::try_from(i.h)) else {
                return Err(crate::i18n::tr("GIF no admite imágenes de más de 65 535 píxeles por lado.").into());
            };
            let mut v = Vec::new();
            let mut e = gif::Encoder::new(&mut v, w, h, &[]).map_err(|e| e.to_string())?;
            e.write_frame(&gif::Frame::from_rgba_speed(w, h, &mut i.px.clone(), 4)).map_err(|e| e.to_string())?;
            drop(e);
            Ok(v)
        }
        Formato::Pdf => pdf(std::slice::from_ref(i), q),
    }
}

/// Icono con los tamanos de siempre, centrado y sin deformar.
fn icono(i: &Imagen) -> Result<Vec<u8>, String> {
    let mayor = i.w.max(i.h);
    let mut lados: Vec<u32> = [16, 24, 32, 48, 64, 128, 256].into_iter().filter(|l| *l <= mayor).collect();
    if lados.is_empty() {
        lados.push(16);
    }
    let mut figuras = Vec::new();
    for l in &lados {
        let c = i.clone().achicar(*l)?;
        let mut px = vec![0u8; (l * l * 4) as usize];
        let (x0, y0) = ((l - c.w) / 2, (l - c.h) / 2);
        for y in 0..c.h {
            let (a, b) = ((y * c.w * 4) as usize, (((y + y0) * l + x0) * 4) as usize);
            px[b..b + c.w as usize * 4].copy_from_slice(&c.px[a..a + c.w as usize * 4]);
        }
        figuras.push(con_windows(&GUID_ContainerFormatPng, *l, *l, &px, None)?);
    }
    let mut v = vec![0, 0, 1, 0, lados.len() as u8, 0];
    let mut pos = 6 + 16 * lados.len() as u32;
    for (l, f) in lados.iter().zip(&figuras) {
        let b = if *l == 256 { 0 } else { *l as u8 };
        v.extend([b, b, 0, 0, 1, 0, 32, 0]);
        v.extend((f.len() as u32).to_le_bytes());
        v.extend(pos.to_le_bytes());
        pos += f.len() as u32;
    }
    figuras.iter().for_each(|f| v.extend(f));
    Ok(v)
}

/// Un PDF con una imagen por pagina. La pagina toma la forma de la imagen, con el ancho de una carta.
pub fn pdf(l: &[Imagen], calidad: u32) -> Result<Vec<u8>, String> {
    let jpegs = l.iter().map(|im| Ok((im.w, im.h, codificar(im, Formato::Jpeg, calidad)?))).collect::<Result<Vec<_>, String>>()?;
    Ok(pdf_de_jpegs(&jpegs))
}

/// Ancho y alto de un JPEG en colores (tres canales); None si es de otra clase.
pub fn medidas_jpeg(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        let m = b.get(i..i + 4)?;
        if m[0] != 0xFF {
            return None;
        }
        let largo = u16::from_be_bytes([m[2], m[3]]) as usize;
        // SOF0 a SOF15, menos DHT, JPG y DAC, que caen en el mismo rango.
        if matches!(m[1], 0xC0..=0xCF) && !matches!(m[1], 0xC4 | 0xC8 | 0xCC) {
            let s = b.get(i + 4..i + 10)?;
            let (h, w) = (u16::from_be_bytes([s[1], s[2]]) as u32, u16::from_be_bytes([s[3], s[4]]) as u32);
            return (s[0] == 8 && s[5] == 3 && w > 0 && h > 0).then_some((w, h));
        }
        i += if m[1] == 0xFF { 1 } else { 2 + largo };
    }
}

/// Lo mismo con las fotos ya en JPEG: (ancho, alto, archivo).
pub fn pdf_de_jpegs(l: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut v = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut donde = Vec::new();
    let mut obj = |v: &mut Vec<u8>, n: usize, cuerpo: &[u8]| {
        donde.push((n, v.len()));
        v.extend(format!("{n} 0 obj\n").bytes());
        v.extend(cuerpo);
        v.extend(b"\nendobj\n");
    };
    let hijos: Vec<String> = (0..l.len()).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    obj(&mut v, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut v, 2, format!("<< /Type /Pages /Count {} /Kids [{}] >>", l.len(), hijos.join(" ")).as_bytes());
    for (i, (iw, ih, j)) in l.iter().enumerate() {
        let n = 3 + i * 3;
        // Ancho de carta, o largo si esta acostada.
        let e = if iw > ih { 792.0 / *iw as f64 } else { 612.0 / *iw as f64 }.min(14_000.0 / *ih as f64);
        let (w, h) = (*iw as f64 * e, *ih as f64 * e);
        let dibujo = format!("q {w:.2} 0 0 {h:.2} 0 0 cm /I Do Q");
        obj(&mut v, n, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << /XObject << /I {} 0 R >> >> /Contents {} 0 R >>", n + 2, n + 1).as_bytes());
        obj(&mut v, n + 1, format!("<< /Length {} >>\nstream\n{dibujo}\nendstream", dibujo.len()).as_bytes());
        let mut b = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", iw, ih, j.len()).into_bytes();
        b.extend(j);
        b.extend(b"\nendstream");
        obj(&mut v, n + 2, &b);
    }
    let x = v.len();
    v.extend(format!("xref\n0 {}\n0000000000 65535 f \n", donde.len() + 1).bytes());
    donde.sort();
    for (_, p) in &donde {
        v.extend(format!("{p:010} 00000 n \n").bytes());
    }
    v.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", donde.len() + 1).bytes());
    v
}

/// Gira un JPEG cambiando solo como dice que se mire (EXIF): la foto no se vuelve a comprimir. None si
/// trae datos de camara sin ese campo.
pub fn girar_jpeg(b: &[u8], veces: u32) -> Option<Vec<u8>> {
    // Un cuarto a la derecha: de cada orientacion a la que sigue.
    let vuelta = |o: u16| (0..veces % 4).fold(o, |o, _| [6, 7, 8, 5, 2, 3, 4, 1][(o.clamp(1, 8) - 1) as usize]);
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF && b[i + 1] != 0xDA {
        let n = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize + 2;
        if b[i + 1] == 0xE1 && b.get(i + 4..i + 10) == Some(b"Exif\0\0") {
            let t = b.get(i + 10..i + n)?;
            let e = lugar_orientacion(t)?;
            let o = vuelta(orientacion_exif(t)?);
            let mut v = b.to_vec();
            let k = i + 10 + e + 8;
            v[k..k + 2].copy_from_slice(&if t.starts_with(b"MM") { o.to_be_bytes() } else { o.to_le_bytes() });
            return Some(v);
        }
        i += n;
    }
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 34];
    v.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
    v.extend([vuelta(1) as u8, 0, 0, 0, 0, 0, 0]);
    v.extend(&b[2..]);
    Some(v)
}

/// Quita los datos ocultos (lugar, camara, autor) sin volver a comprimir: la imagen queda identica.
/// Solo JPEG y PNG; None si es otro formato o no tiene nada que quitar.
pub fn limpiar(b: &[u8]) -> Option<Vec<u8>> {
    let r = if b.starts_with(&[0xFF, 0xD8]) { limpiar_jpeg(b) } else if b.starts_with(b"\x89PNG\r\n\x1a\n") { limpiar_png(b) } else { None }?;
    (r.len() != b.len()).then_some(r)
}

fn limpiar_jpeg(b: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![0xFF, 0xD8];
    let mut i = 2;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        // Desde aqui viene la imagen: se copia tal cual.
        if m == 0xDA {
            v.extend(&b[i..]);
            return Some(v);
        }
        let n = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize + 2;
        let s = b.get(i..i + n)?;
        match m {
            0xE1 if s[4..].starts_with(b"Exif\0\0") => {
                // La orientacion si se conserva, o la foto quedaria acostada.
                if let Some(o) = orientacion_exif(&s[10..]).filter(|o| (2..=8).contains(o)) {
                    v.extend([0xFF, 0xE1, 0, 34]);
                    v.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
                    v.extend([o as u8, 0, 0, 0, 0, 0, 0]);
                }
            }
            // Otros datos de aplicacion y comentarios. Quedan JFIF (E0), el perfil de color (E2) y Adobe (EE).
            0xE1 | 0xE3..=0xED | 0xEF | 0xFE => {}
            _ => v.extend(s),
        }
        i += n;
    }
    None
}

fn orientacion_exif(t: &[u8]) -> Option<u16> {
    let e = lugar_orientacion(t)?;
    let b = t.get(e + 8..e + 10)?;
    Some(if t.starts_with(b"MM") { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
}

/// Donde esta anotada la orientacion (la entrada entera de 12 bytes).
fn lugar_orientacion(t: &[u8]) -> Option<usize> {
    let grande = t.starts_with(b"MM");
    let u16e = |i: usize| t.get(i..i + 2).map(|b| if grande { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32e = |i: usize| Some(if grande { (u16e(i)? as u32) << 16 | u16e(i + 2)? as u32 } else { (u16e(i + 2)? as u32) << 16 | u16e(i)? as u32 });
    let d = u32e(4)? as usize;
    (0..u16e(d)? as usize).map(|k| d + 2 + k * 12).find(|e| u16e(*e) == Some(0x112))
}

fn limpiar_png(b: &[u8]) -> Option<Vec<u8>> {
    let mut v = b[..8].to_vec();
    let mut i = 8;
    while i + 12 <= b.len() {
        let n = u32::from_be_bytes(b[i..i + 4].try_into().ok()?) as usize + 12;
        let t = b.get(i..i.checked_add(n)?)?;
        if !matches!(&t[4..8], b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt" | b"tIME") {
            v.extend(t);
        }
        if &t[4..8] == b"IEND" {
            return Some(v);
        }
        i += n;
    }
    None
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    #[test]
    fn girar_sin_volver_a_comprimir() {
        com();
        let p = std::env::temp_dir().join(format!("vantel-girar-{}.jpg", std::process::id()));
        let b = codificar(&muestra(false), Formato::Jpeg, 90).unwrap();
        let abrir_ = |b: &[u8]| {
            std::fs::write(&p, b).unwrap();
            abrir(&p).unwrap()
        };
        let recta = abrir_(&b);
        let g1 = girar_jpeg(&b, 1).unwrap();
        // Los datos de la foto son los mismos; solo se ve girada.
        assert!(g1.ends_with(&b[2..]));
        assert!(abrir_(&g1).px == abrir_(&b).girar(1).px);
        let g3 = girar_jpeg(&g1, 2).unwrap();
        assert_eq!(g3.len(), g1.len());
        assert!(abrir_(&g3).px == abrir_(&b).girar(3).px);
        assert!(abrir_(&girar_jpeg(&g3, 1).unwrap()).px == recta.px);
        assert_eq!(girar_jpeg(b"nada", 1), None);
        let _ = std::fs::remove_file(p);
        let r = recta.recortar(290, 10, 50, 5);
        assert_eq!((r.w, r.h, &r.px[..4]), (10, 5, &recta.px[(10 * 300 + 290) * 4..][..4]));
    }

    fn muestra(alfa: bool) -> Imagen {
        let (w, h) = (300u32, 200u32);
        let px = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, 90, if alfa && x < 100 { 0 } else { 255 }])).collect();
        Imagen { w, h, px }
    }

    #[test]
    fn todos_los_formatos() {
        com();
        let dir = std::env::temp_dir().join(format!("vantel-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // JPEG XL lo abre Windows solo si tiene su extension: aqui se mira su firma.
        assert!(codificar(&muestra(true), Formato::Jxl, 90).unwrap().starts_with(&[0xFF, 0x0A]));
        // QOI ida y vuelta, pixel por pixel.
        let i = muestra(true);
        let v = de_qoi(&codificar(&i, Formato::Qoi, 0).unwrap()).unwrap();
        assert!((v.w, v.h) == (i.w, i.h) && v.px == i.px);
        assert!(de_qoi(b"qoif\0\0\0\x01\0\0\0\x09\x04\0\xFE").is_none());
        assert!(de_memoria(&codificar(&i, Formato::Bmp, 0).unwrap()).is_some());
        assert!(de_memoria(&codificar(&i, Formato::Gif, 0).unwrap()).is_some_and(|g| g.px.chunks_exact(4).any(|p| p[3] == 0)));
        for f in [Formato::Jpeg, Formato::Png, Formato::Webp, Formato::Avif, Formato::Tiff, Formato::Ico] {
            let i = muestra(f != Formato::Jpeg);
            let b = codificar(&i, f, 90).unwrap();
            let r = dir.join(format!("a.{}", f.ext()));
            std::fs::write(&r, &b).unwrap();
            let Ok(x) = abrir(&r) else {
                // Sin su extension, Windows no abre WebP o AVIF: al menos la cabecera tiene que estar bien.
                assert!(matches!(f, Formato::Webp | Formato::Avif), "{f:?}");
                assert!(&b[8..12] == b"WEBP" || &b[4..8] == b"ftyp");
                eprintln!("{f:?}: Windows no tiene con que abrirlo, se revisó solo la cabecera");
                continue;
            };
            if f == Formato::Ico {
                assert_eq!((x.w, x.h), (256, 256));
                continue;
            }
            assert_eq!((x.w, x.h), (300, 200), "{f:?}");
            let en = |i: &Imagen, x: usize, y: usize| i.px[(y * 300 + x) * 4..][..4].to_vec();
            for (a, b) in en(&x, 200, 100).iter().zip(en(&i, 200, 100)) {
                assert!(a.abs_diff(b) < 14, "{f:?}: {a} {b}");
            }
            if f == Formato::Avif {
                // El lector de Windows ignora la transparencia del AVIF: se mira que vaya en el archivo.
                assert!(b.windows(4).any(|w| w == b"auxl"));
                if let Some(d) = std::env::var_os("VANTEL_FOTOS") {
                    std::fs::write(Path::new(&d).join("prueba.avif"), &b).unwrap();
                }
            } else if f != Formato::Jpeg {
                assert_eq!(en(&x, 20, 20)[3], 0, "{f:?} perdió la transparencia");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gira_y_achica() {
        com();
        let i = Imagen { w: 2, h: 1, px: vec![1, 1, 1, 255, 2, 2, 2, 255] };
        let g = i.clone().girar(1);
        assert_eq!((g.w, g.h, g.px[0], g.px[4]), (1, 2, 1, 2));
        assert_eq!(i.clone().girar(2).px[0], 2);
        assert_eq!(i.clone().girar(4).px, i.px);
        let c = muestra(true).achicar(150).unwrap();
        assert_eq!((c.w, c.h), (150, 100));
        assert_eq!(muestra(false).achicar(900).unwrap().w, 300);
    }

    #[test]
    fn pdf_se_abre() {
        com();
        let b = pdf(&[muestra(false), muestra(true).girar(1)], 80).unwrap();
        let t = String::from_utf8_lossy(&b);
        assert!(t.contains("/Count 2") && t.trim_end().ends_with("%%EOF"));
        // La tabla apunta al comienzo de cada objeto.
        let x: usize = t.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        let tabla = String::from_utf8_lossy(&b[x..]).to_string();
        for (n, l) in tabla.lines().skip(3).take(8).enumerate() {
            let p: usize = l[..10].parse().unwrap();
            assert!(b[p..].starts_with(format!("{} 0 obj", n + 1).as_bytes()), "objeto {}", n + 1);
        }
    }

    #[test]
    fn quita_los_datos_ocultos() {
        com();
        let j = codificar(&muestra(false), Formato::Jpeg, 80).unwrap();
        // Se le pone EXIF con orientacion 6 y un «lugar», y un comentario.
        let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        exif.extend(b"LUGAR -33.45,-70.66");
        let seg = |m: u8, d: &[u8]| [&[0xFF, m][..], &(d.len() as u16 + 2).to_be_bytes(), d].concat();
        let sucia = [&j[..2], &seg(0xE1, &exif), &seg(0xFE, b"comentario"), &j[2..]].concat();
        let limpia = limpiar(&sucia).unwrap();
        let hay = |b: &[u8], t: &[u8]| b.windows(t.len()).any(|w| w == t);
        assert!(hay(&sucia, b"LUGAR") && !hay(&limpia, b"LUGAR") && !hay(&limpia, b"comentario"));
        // Sigue girandose igual y los pixeles no cambian.
        let dir = std::env::temp_dir().join(format!("vantel-exif-{}.jpg", std::process::id()));
        let abre = |b: &[u8]| {
            std::fs::write(&dir, b).unwrap();
            abrir(&dir).unwrap()
        };
        let (a, b) = (abre(&sucia), abre(&limpia));
        assert_eq!((a.w, a.h), (200, 300));
        assert_eq!((b.w, b.h), (200, 300));
        assert!(a.px == b.px);
        let _ = std::fs::remove_file(&dir);
        assert!(limpiar(&limpiar(&sucia).unwrap()).is_none());
        let p = codificar(&muestra(false), Formato::Png, 0).unwrap();
        let t = [&12u32.to_be_bytes()[..], b"tEXtAutor\0Alguie", &[0; 4]].concat();
        let s = [&p[..33], &t, &p[33..]].concat();
        assert_eq!(limpiar(&s).unwrap().len(), limpiar(&s).unwrap().len());
        assert!(!hay(&limpiar(&s).unwrap(), b"Autor"));
    }
}

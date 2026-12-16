//! Leer y escribir imagenes con el motor de Windows (WIC): no agrega peso al programa.

use std::path::Path;

use windows::core::{Interface, Result, GUID, HSTRING};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub(crate) fn fabrica() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// Guarda pixeles BGRA como PNG.
pub fn guardar_png(ruta: &Path, w: u32, h: u32, px: &[u8]) -> Result<()> {
    unsafe {
        let f = fabrica()?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(ruta.as_os_str()), windows::Win32::Foundation::GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, &GUID::zeroed())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut c = None;
        e.CreateNewFrame(&mut c, std::ptr::null_mut())?;
        let Some(c) = c else { return Err(windows::Win32::Foundation::E_FAIL.into()) };
        c.Initialize(None)?;
        c.SetSize(w, h)?;
        let mut pf = GUID_WICPixelFormat32bppBGRA;
        c.SetPixelFormat(&mut pf)?;
        c.WritePixels(h, w * 4, px)?;
        c.Commit()?;
        e.Commit()
    }
}

/// Pixeles RGBA (premultiplicados) de una imagen, achicada para que entre en `lado`.
pub struct Mini {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// Abre cualquier imagen que entienda Windows desde la memoria.
pub fn mini_de_bytes(b: &[u8], lado: u32) -> Option<Mini> {
    unsafe {
        let f = fabrica().ok()?;
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(b).ok()?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        mini(&f, &d.GetFrame(0).ok()?.cast().ok()?, lado)
    }
}

unsafe fn mini(f: &IWICImagingFactory, o: &IWICBitmapSource, lado: u32) -> Option<Mini> {
    let (mut w, mut h) = (0, 0);
    o.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 || w > 20_000 || h > 20_000 {
        return None;
    }
    let e = (lado as f32 / w.max(h) as f32).min(1.0);
    let (nw, nh) = (((w as f32 * e) as u32).max(1), ((h as f32 * e) as u32).max(1));
    let a = f.CreateBitmapScaler().ok()?;
    a.Initialize(o, nw, nh, WICBitmapInterpolationModeFant).ok()?;
    let c = f.CreateFormatConverter().ok()?;
    c.Initialize(&a, &GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let mut px = vec![0u8; (nw * nh * 4) as usize];
    c.CopyPixels(std::ptr::null(), nw * 4, &mut px).ok()?;
    Some(Mini { w: nw as usize, h: nh as usize, px })
}

/// La miniatura que Windows muestra de un archivo (la portada de una cancion, un cuadro del video).
pub fn mini_de_archivo(ruta: &str, lado: u32) -> Option<Mini> {
    use windows::Win32::Graphics::Gdi::{DeleteObject, HPALETTE};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY};
    unsafe {
        let i: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta), None).ok()?;
        let b = i.GetImage(windows::Win32::Foundation::SIZE { cx: lado as i32, cy: lado as i32 }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let f = fabrica().ok()?;
        let r = f.CreateBitmapFromHBITMAP(b, HPALETTE::default(), WICBitmapIgnoreAlpha).ok().and_then(|x| mini(&f, &x.cast().ok()?, lado));
        let _ = DeleteObject(b);
        r
    }
}

/// Una miniatura como archivo PNG en memoria.
pub fn a_png(m: &Mini) -> Option<Vec<u8>> {
    use windows::Win32::System::Com::{StructuredStorage::CreateStreamOnHGlobal, STATFLAG_NONAME, STREAM_SEEK_SET};
    unsafe {
        let f = fabrica().ok()?;
        let s = CreateStreamOnHGlobal(windows::Win32::Foundation::HGLOBAL::default(), true).ok()?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, &GUID::zeroed()).ok()?;
        e.Initialize(&s, WICBitmapEncoderNoCache).ok()?;
        let mut c = None;
        e.CreateNewFrame(&mut c, std::ptr::null_mut()).ok()?;
        let c = c?;
        c.Initialize(None).ok()?;
        let b = f.CreateBitmapFromMemory(m.w as u32, m.h as u32, &GUID_WICPixelFormat32bppPRGBA, m.w as u32 * 4, &m.px).ok()?;
        c.WriteSource(&b, std::ptr::null()).ok()?;
        c.Commit().ok()?;
        e.Commit().ok()?;
        let mut st = Default::default();
        s.Stat(&mut st, STATFLAG_NONAME).ok()?;
        let mut v = vec![0u8; st.cbSize as usize];
        s.Seek(0, STREAM_SEEK_SET, None).ok()?;
        s.Read(v.as_mut_ptr() as *mut _, v.len() as u32, None).ok().ok()?;
        Some(v)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::convertir::imagen::{codificar, Formato, Imagen};

    #[test]
    fn miniaturas() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let i = Imagen { w: 600, h: 300, px: [200, 40, 20, 255].repeat(180_000) };
        for f in [Formato::Jpeg, Formato::Png] {
            let m = mini_de_bytes(&codificar(&i, f, 90).unwrap(), 200).unwrap_or_else(|| panic!("{f:?}"));
            assert_eq!((m.w, m.h), (200, 100));
            assert!(m.px[0].abs_diff(200) < 6 && m.px[2].abs_diff(20) < 6, "{f:?} {:?}", &m.px[..4]);
            // Ida y vuelta: es lo que se manda a los controles de Windows.
            let p = a_png(&m).unwrap_or_else(|| panic!("{f:?}: sin PNG"));
            assert_eq!(mini_de_bytes(&p, 999).unwrap().w, 200);
        }
        // La que da Windows para un archivo.
        let r = std::env::temp_dir().join(format!("vantel-mini-{}.png", std::process::id()));
        std::fs::write(&r, codificar(&i, Formato::Png, 0).unwrap()).unwrap();
        let m = mini_de_archivo(&r.to_string_lossy(), 128);
        let _ = std::fs::remove_file(&r);
        let m = m.expect("sin miniatura de archivo");
        assert!(m.w > 60 && m.px[0] > m.px[2], "{}x{} {:?}", m.w, m.h, &m.px[..4]);
    }
}

//! SVG y PSD: dos formatos que Windows no abre como imagen.

use std::path::Path;

use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use crate::i18n::tr;
use crate::render;

/// (ancho, alto, pixeles BGRA premultiplicados).
pub type Pixeles = (u32, u32, Vec<u8>);

/// Las medidas propias del dibujo: `width` y `height`, o las de `viewBox`.
fn medidas_svg(raiz: &roxmltree::Node) -> (f32, f32) {
    let px = |n: &str| {
        let v = raiz.attribute(n)?.trim();
        let fin = v.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(v.len());
        let k = match v[fin..].trim() {
            "" | "px" => 1.0,
            "pt" => 96.0 / 72.0,
            "mm" => 96.0 / 25.4,
            "cm" => 96.0 / 2.54,
            "in" => 96.0,
            // Porcentajes y otras: manda el viewBox.
            _ => return None,
        };
        v[..fin].parse::<f32>().ok().map(|n| n * k).filter(|n| *n > 0.0)
    };
    let caja: Vec<f32> = raiz.attribute("viewBox").map(|v| v.split([' ', ',']).filter_map(|n| n.trim().parse().ok()).collect()).unwrap_or_default();
    let (cw, ch) = match caja[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 => (w, h),
        _ => (300.0, 150.0),
    };
    match (px("width"), px("height")) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * ch / cw),
        (None, Some(h)) => (h * cw / ch, h),
        _ => (cw, ch),
    }
}

/// Dibuja el SVG con Direct2D para que su lado mayor mida `lado`. No trae textos ni filtros: es lo que
/// sabe dibujar Windows. La respuesta dice si le faltara algo de eso.
pub fn svg(ruta: &Path, lado: u32) -> Result<(Pixeles, bool), String> {
    let mal = |e: String| crate::i18n::fmt("No se pudo abrir: {}", &[&e]);
    let b = std::fs::read(ruta).map_err(|e| mal(e.to_string()))?;
    let b = if b.starts_with(&[0x1F, 0x8B]) {
        use std::io::Read;
        let mut v = Vec::new();
        flate2::read::GzDecoder::new(&b[..]).take(200 << 20).read_to_end(&mut v).map_err(|e| mal(e.to_string()))?;
        v
    } else {
        b
    };
    let t = String::from_utf8_lossy(&b).into_owned();
    let doc = roxmltree::Document::parse_with_options(&t, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| mal(e.to_string()))?;
    let raiz = doc.root_element();
    if raiz.tag_name().name() != "svg" {
        return Err(mal(tr("no es un dibujo SVG").into()));
    }
    let falta = doc.descendants().any(|n| matches!(n.tag_name().name(), "text" | "filter" | "foreignObject"));
    let (w, h) = medidas_svg(&raiz);
    let k = lado as f32 / w.max(h);
    let (pw, ph) = (((w * k).round() as u32).max(1), ((h * k).round() as u32).max(1));
    unsafe {
        (|| -> windows::core::Result<Vec<u8>> {
            let gpu = render::Gpu::new()?;
            let flujo = windows::Win32::UI::Shell::SHCreateMemStream(Some(t.as_bytes())).ok_or(windows::Win32::Foundation::E_OUTOFMEMORY)?;
            let mut r = Ok(());
            let px = crate::video::pintar_textura(&gpu, pw, ph, |dc| {
                r = (|| {
                    dc.Clear(None);
                    let d5: ID2D1DeviceContext5 = dc.cast()?;
                    let s = d5.CreateSvgDocument(&flujo, D2D_SIZE_F { width: w, height: h })?;
                    dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                    d5.DrawSvgDocument(&s);
                    Ok(())
                })();
            })?;
            r.map(|_| px)
        })()
    }
    .map(|px| ((pw, ph, px), falta))
    .map_err(|e| mal(e.message()))
}

/// La imagen ya compuesta que Photoshop guarda al final del archivo.
pub fn psd(b: &[u8]) -> Result<Pixeles, String> {
    let mal = || tr("Esta imagen está dañada.").to_string();
    let u16e = |i: usize| b.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])).ok_or_else(mal);
    let u32e = |i: usize| b.get(i..i + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(mal);
    if b.get(..4) != Some(b"8BPS") {
        return Err(mal());
    }
    // PSB (version 2) usa numeros de 64 bits para las capas y de 32 para las filas.
    let grande = u16e(4)? == 2;
    let (canales, h, w, bits, modo) = (u16e(12)? as usize, u32e(14)? as usize, u32e(18)? as usize, u16e(22)? as usize, u16e(24)?);
    if w == 0 || h == 0 || w * h > 300_000_000 || canales == 0 || canales > 56 {
        return Err(mal());
    }
    if !matches!((bits, modo), (8 | 16, 1 | 3 | 4) | (8, 2)) {
        return Err(tr("Este PSD usa un modo de color que Vantel no lee. Guárdalo en RGB de 8 bits.").into());
    }
    let colores = 26;
    let paleta = b.get(colores + 4..colores + 4 + u32e(colores)? as usize).ok_or_else(mal)?;
    let recursos = colores + 4 + paleta.len();
    let capas = recursos + 4 + u32e(recursos)? as usize;
    let imagen = if grande { capas + 8 + ((u32e(capas)? as usize) << 32 | u32e(capas + 4)? as usize) } else { capas + 4 + u32e(capas)? as usize };
    let paso = w * bits / 8;
    // Solo los canales de color; los demas (transparencia, selecciones) no van en la compuesta.
    let utiles = match modo {
        3 => 3,
        4 => 4,
        _ => 1,
    };
    if canales < utiles {
        return Err(mal());
    }
    let mut planos = vec![vec![0u8; w * h]; utiles];
    let alto = |d: &[u8], x: usize| d.get(x * bits / 8).copied().unwrap_or(0);
    match u16e(imagen)? {
        0 => {
            for (c, p) in planos.iter_mut().enumerate() {
                for y in 0..h {
                    let i = imagen + 2 + (c * h + y) * paso;
                    let f = b.get(i..i + paso).ok_or_else(mal)?;
                    (0..w).for_each(|x| p[y * w + x] = alto(f, x));
                }
            }
        }
        1 => {
            let n = if grande { 4 } else { 2 };
            let mut i = imagen + 2 + canales * h * n;
            let mut fila = Vec::with_capacity(paso);
            for (c, p) in planos.iter_mut().enumerate() {
                for y in 0..h {
                    let l = imagen + 2 + (c * h + y) * n;
                    let largo = if grande { u32e(l)? as usize } else { u16e(l)? as usize };
                    fila.clear();
                    let d = b.get(i..i + largo).ok_or_else(mal)?;
                    let mut j = 0;
                    // PackBits.
                    while j < d.len() && fila.len() < paso {
                        let k = d[j] as i8 as i32;
                        j += 1;
                        if k >= 0 {
                            let fin = (j + k as usize + 1).min(d.len());
                            fila.extend(&d[j..fin]);
                            j = fin;
                        } else if k != -128 {
                            fila.extend(std::iter::repeat_n(*d.get(j).unwrap_or(&0), (1 - k) as usize));
                            j += 1;
                        }
                    }
                    (0..w).for_each(|x| p[y * w + x] = alto(&fila, x));
                    i += largo;
                }
            }
        }
        _ => return Err(tr("Este PSD usa un modo de color que Vantel no lee. Guárdalo en RGB de 8 bits.").into()),
    }
    let mut px = vec![255u8; w * h * 4];
    for (i, p) in px.chunks_exact_mut(4).enumerate() {
        let v = |c: usize| planos[c][i];
        let (r, g, a) = match modo {
            3 => (v(0), v(1), v(2)),
            2 => {
                let k = v(0) as usize;
                let q = |c: usize| paleta.get(c * 256 + k).copied().unwrap_or(0);
                (q(0), q(1), q(2))
            }
            // CMYK viene al reves: 255 es sin tinta.
            4 => {
                let k = v(3) as u32;
                let m = |c: usize| (v(c) as u32 * k / 255) as u8;
                (m(0), m(1), m(2))
            }
            _ => (v(0), v(0), v(0)),
        };
        p[..3].copy_from_slice(&[a, g, r]);
    }
    Ok((w as u32, h as u32, px))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cabecera(modo: u16, canales: u16, w: u32, h: u32, compresion: u16) -> Vec<u8> {
        let mut b = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        b.extend(canales.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend(w.to_be_bytes());
        b.extend(8u16.to_be_bytes());
        b.extend(modo.to_be_bytes());
        // Paleta, recursos y capas vacios.
        b.extend([0; 12]);
        b.extend(compresion.to_be_bytes());
        b
    }

    #[test]
    fn psd_con_y_sin_comprimir() {
        let mut b = cabecera(3, 4, 3, 1, 0);
        b.extend([10, 20, 30, 40, 50, 60, 70, 80, 90, 0, 0, 0]);
        assert_eq!(psd(&b).unwrap(), (3, 1, vec![70, 40, 10, 255, 80, 50, 20, 255, 90, 60, 30, 255]));
        let mut b = cabecera(1, 1, 5, 2, 1);
        b.extend([0, 2, 0, 4]);
        // Cinco veces 7; y tres sueltos mas dos repetidos.
        b.extend([0xFC, 7, 1, 1, 2, 0xFE]);
        assert_eq!(psd(&b).unwrap().2.chunks(4).map(|p| p[0]).collect::<Vec<_>>()[..7], [7, 7, 7, 7, 7, 1, 2]);
        b.truncate(b.len() - 4);
        assert!(psd(&b).is_err());
        assert!(psd(b"8BPS").is_err());
        assert!(psd(&cabecera(9, 3, 1, 1, 0)).is_err());
    }

    #[test]
    fn svg_a_su_medida() {
        let p = std::env::temp_dir().join(format!("vantel-{}.svg", std::process::id()));
        std::fs::write(&p, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10"><rect width="10" height="10" fill="#ff0000"/></svg>"##).unwrap();
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        if render::Gpu::new().is_err() {
            return eprintln!("saltada: sin tarjeta grafica");
        }
        let ((w, h, px), falta) = svg(&p, 200).unwrap();
        assert_eq!((w, h, falta), (200, 100, false));
        let en = |x: usize, y: usize| &px[(y * 200 + x) * 4..][..4];
        assert_eq!((en(50, 50), en(150, 50)), (&[0, 0, 255, 255][..], &[0, 0, 0, 0][..]));
        std::fs::write(&p, "<html/>").unwrap();
        assert!(svg(&p, 200).is_err());
        let _ = std::fs::remove_file(p);
    }
}

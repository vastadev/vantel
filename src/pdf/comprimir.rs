//! Hacer mas liviano un PDF: baja la resolucion de sus fotos a lo que se alcanza a ver.
//!
//! No toca el texto ni los dibujos. Las imagenes con transparencia se dejan como estan, y si una foto
//! nueva no pesa bastante menos que la original, se queda la original.

use std::ffi::c_void;

use super::pdfium::{usar, Documento};
use crate::convertir::imagen::{codificar, Formato, Imagen};

/// Bloque de lectura que PDFium usa para pedir el JPEG (FPDF_FILEACCESS).
#[repr(C)]
struct Acceso {
    largo: u32,
    leer: unsafe extern "C" fn(*mut c_void, u32, *mut u8, u32) -> i32,
    quien: *mut c_void,
}

unsafe extern "C" fn leer(quien: *mut c_void, pos: u32, b: *mut u8, n: u32) -> i32 {
    let v = &*(quien as *const Vec<u8>);
    match v.get(pos as usize..pos as usize + n as usize) {
        Some(d) => {
            std::ptr::copy_nonoverlapping(d.as_ptr(), b, n as usize);
            1
        }
        None => 0,
    }
}

impl Documento {
    /// Achica las imagenes a `ppp` puntos por pulgada. Devuelve cuantas cambio.
    pub fn aligerar(&self, ppp: f32, calidad: u32) -> Result<usize, String> {
        usar(|l| unsafe {
            let x = l.extra.as_ref().ok_or(crate::i18n::tr("Esta versión de PDFium no puede editar."))?;
            let mut hechas = 0;
            for i in 0..(l.GetPageCount)(self.doc) {
                let mut p = (l.LoadPage)(self.doc, i);
                if p.is_null() {
                    continue;
                }
                let mut toco = false;
                for k in 0..(x.CountObjects)(p) {
                    let o = (x.GetObject)(p, k);
                    // 3 = imagen.
                    if o.is_null() || (x.ObjType)(o) != 3 || (x.HasTransparency)(o) != 0 {
                        continue;
                    }
                    let pesa = (x.ImageDataRaw)(o, std::ptr::null_mut(), 0) as usize;
                    let mut m = [0f32; 6];
                    if pesa < 20_000 || (x.ObjMatrix)(o, &mut m) == 0 {
                        continue;
                    }
                    let Some(foto) = sacar(x, l, o) else { continue };
                    // Lo que mide en la pagina, en pulgadas.
                    let (an, al) = ((m[0].hypot(m[1]) / 72.0).max(0.01), (m[2].hypot(m[3]) / 72.0).max(0.01));
                    let sobra = (foto.w as f32 / an).max(foto.h as f32 / al) / ppp;
                    let lado = foto.w.max(foto.h);
                    let Ok(foto) = foto.achicar(if sobra > 1.15 { ((lado as f32 / sobra) as u32).max(16) } else { 0 }) else { continue };
                    let Ok(jpeg) = codificar(&foto, Formato::Jpeg, calidad) else { continue };
                    if jpeg.len() as f32 > pesa as f32 * 0.85 {
                        continue;
                    }
                    let mut a = Acceso { largo: jpeg.len() as u32, leer, quien: &jpeg as *const Vec<u8> as *mut c_void };
                    // La version «inline» copia los datos: despues se pueden soltar.
                    if (x.ImageLoadJpeg)(&mut p, 1, o, &mut a as *mut Acceso as *mut c_void) != 0 {
                        (x.ObjSetMatrix)(o, &m);
                        toco = true;
                        hechas += 1;
                    }
                }
                if toco {
                    (x.GenerateContent)(p);
                }
                (l.ClosePage)(p);
            }
            Ok(hechas)
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }
}

/// Los pixeles de una imagen de la pagina, sin el giro ni la escala que le da la pagina.
unsafe fn sacar(x: &super::extra::Extra, l: &super::pdfium::Lib, o: *mut c_void) -> Option<Imagen> {
    let b = (x.ImageBitmap)(o);
    if b.is_null() {
        return None;
    }
    let (w, h, paso, f) = ((x.BitmapWidth)(b).max(0) as usize, (x.BitmapHeight)(b).max(0) as usize, (l.BitmapGetStride)(b).max(0) as usize, (x.BitmapFormat)(b));
    let d = (l.BitmapGetBuffer)(b) as *const u8;
    // 1 = gris, 2 = BGR, 3 = BGRx, 4 = BGRA. Los de un bit (escaneos en blanco y negro) ya vienen muy chicos.
    let n = match f {
        1 => 1,
        2 => 3,
        3 => 4,
        _ => 0,
    };
    let r = (n > 0 && w > 0 && h > 0 && !d.is_null() && w * h <= 200_000_000).then(|| {
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            let fila = std::slice::from_raw_parts(d.add(y * paso), w * n);
            for c in fila.chunks_exact(n) {
                px.extend(if n == 1 { [c[0], c[0], c[0], 255] } else { [c[2], c[1], c[0], 255] });
            }
        }
        Imagen { w: w as u32, h: h as u32, px }
    });
    (l.BitmapDestroy)(b);
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn achica_las_fotos() {
        if !super::super::pdfium::disponible() {
            return eprintln!("saltada: falta pdfium.dll");
        }
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let (w, h) = (2400u32, 1600u32);
        let mut s = 7u32;
        let px = (0..w * h).flat_map(|i| {
            s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let r = (s >> 24) as u8 / 8;
            [(i % w * 220 / w) as u8 + r, (i / w * 220 / h) as u8 + r, 120 + r, 255]
        });
        let foto = Imagen { w, h, px: px.collect() };
        let grande = crate::convertir::imagen::pdf(&[foto.clone(), foto], 95).unwrap();
        let d = Documento::de_bytes(grande.clone(), "").ok().unwrap();
        let antes = d.dibujar(0, 300, 200, 0, false).unwrap();
        assert_eq!(d.aligerar(110.0, 75).unwrap(), 2);
        let chico = d.bytes().unwrap();
        println!("{} -> {}", grande.len(), chico.len());
        assert!(chico.len() * 4 < grande.len(), "{} -> {}", grande.len(), chico.len());
        // Se abre, conserva las paginas y se ve igual.
        let d = Documento::de_bytes(chico, "").ok().unwrap();
        let ahora = d.dibujar(0, 300, 200, 0, false).unwrap();
        let dif = antes.iter().zip(&ahora).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / antes.len() as u64;
        assert!(dif < 8, "cambió {dif}");
        assert!(d.dibujar(1, 30, 20, 0, false).is_some());
        assert_eq!(d.aligerar(110.0, 75).unwrap(), 0);
    }
}

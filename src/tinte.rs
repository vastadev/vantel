//! Tinte adaptativo (idea de Thaw): la barra toma un poco del color del fondo de pantalla, asi
//! se ve integrada con el escritorio. El color se calcula una sola vez por fondo.

use std::cell::RefCell;

use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

thread_local! {
    static CACHE: RefCell<(String, Option<(f32, f32, f32)>)> = const { RefCell::new((String::new(), None)) };
}

fn ruta_fondo() -> String {
    let mut buf = [0u16; 520];
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

fn promedio(ruta: &str) -> Option<(f32, f32, f32)> {
    unsafe {
        let f = crate::portapapeles::wic()?;
        let s = crate::portapapeles::decodificar(&f, ruta, 24)?;
        let (mut w, mut h) = (0u32, 0u32);
        s.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        s.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        let n = (w * h) as f32;
        let (mut r, mut g, mut b) = (0.0f32, 0.0f32, 0.0f32);
        for p in px.chunks_exact(4) {
            b += p[0] as f32;
            g += p[1] as f32;
            r += p[2] as f32;
        }
        Some((r / n / 255.0, g / n / 255.0, b / n / 255.0))
    }
}

/// Color promedio del fondo de pantalla actual (None si es un color solido o no se pudo leer).
pub fn color_fondo() -> Option<(f32, f32, f32)> {
    let ruta = ruta_fondo();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != ruta {
            *c = (ruta.clone(), if ruta.is_empty() { None } else { promedio(&ruta) });
        }
        c.1
    })
}

/// Mezcla el color de la barra con el del fondo, oscurecido para que el texto blanco se siga leyendo.
pub fn aplicar(base: (f32, f32, f32)) -> (f32, f32, f32) {
    let Some((r, g, b)) = color_fondo() else { return base };
    let k = 0.28;
    let osc = 0.45;
    (base.0 * (1.0 - k) + r * osc * k, base.1 * (1.0 - k) + g * osc * k, base.2 * (1.0 - k) + b * osc * k)
}

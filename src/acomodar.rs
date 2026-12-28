//! Acomodar las ventanas abiertas de una pantalla: mitades, columnas, una grande con las demas al lado o en
//! cuadros. Nada queda fijo: despues cada una se mueve como siempre, y se puede volver a como estaba.

use std::sync::Mutex;

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::*;

/// (clave, nombre)
pub const FORMAS: [(&str, &str); 5] = [("mitades", "Lado a lado"), ("columnas", "Columnas"), ("principal", "Una grande y las demás"), ("cuadros", "En cuadros"), ("cascada", "En cascada")];

/// Donde va cada una de `n` ventanas en `a`, con `aire` entre ellas.
pub fn lugares(forma: &str, n: usize, a: RECT, aire: i32) -> Vec<RECT> {
    let (w, h) = (a.right - a.left, a.bottom - a.top);
    if n == 0 || w < 200 || h < 200 {
        return Vec::new();
    }
    // Columna `i` de `k` y fila `j` de `m`.
    let celda = |x0: i32, x1: i32, i: usize, k: usize, j: usize, m: usize| {
        let x = |i: usize| x0 + ((x1 - x0) as i64 * i as i64 / k as i64) as i32;
        let y = |j: usize| a.top + (h as i64 * j as i64 / m as i64) as i32;
        let g = |borde: bool| if borde { aire } else { aire / 2 };
        RECT { left: x(i) + g(x(i) == a.left), top: y(j) + g(j == 0), right: x(i + 1) - g(x(i + 1) == a.right), bottom: y(j + 1) - g(j + 1 == m) }
    };
    match forma {
        "mitades" if n > 1 => (0..n.min(2)).map(|i| celda(a.left, a.right, i, 2, 0, 1)).collect(),
        "columnas" => {
            // Que ninguna quede mas angosta de lo que se puede usar.
            let k = n.min((w / 380).max(1) as usize);
            (0..k).map(|i| celda(a.left, a.right, i, k, 0, 1)).collect()
        }
        "principal" if n > 1 => {
            let corte = a.left + w * 3 / 5;
            let m = (n - 1).min(4);
            std::iter::once(celda(a.left, corte, 0, 1, 0, 1)).chain((0..m).map(|j| celda(corte, a.right, 0, 1, j, m))).collect()
        }
        "cascada" => {
            let paso = 36;
            let (cw, ch) = (w * 7 / 10, h * 7 / 10);
            (0..n).map(|i| {
                let k = (i as i32 * paso) % ((h - ch).max(paso));
                let x = a.left + aire + (i as i32 * paso) % ((w - cw).max(paso));
                RECT { left: x, top: a.top + aire + k, right: x + cw - aire, bottom: a.top + k + ch }
            }).collect()
        }
        _ => {
            let k = (n as f32).sqrt().ceil() as usize;
            let m = n.div_ceil(k);
            (0..n).map(|i| {
                // La ultima fila reparte lo que queda.
                let j = i / k;
                let en_fila = if j + 1 == m { n - j * k } else { k };
                celda(a.left, a.right, i % k, en_fila, j, m)
            }).collect()
        }
    }
}

type Antes = (isize, WINDOWPLACEMENT);
static ANTES: Mutex<Vec<Antes>> = Mutex::new(Vec::new());

/// Las acomoda en la pantalla de la primera. `ventanas`: de la mas nueva a la mas vieja.
pub fn acomodar(forma: &str, ventanas: &[isize]) -> bool {
    let Some(p) = ventanas.first().map(|h| HWND(*h as *mut _)) else { return false };
    unsafe {
        let mon = MonitorFromWindow(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let v: Vec<HWND> = ventanas.iter().map(|h| HWND(*h as *mut _)).filter(|h| IsWindow(*h).as_bool() && !IsIconic(*h).as_bool() && MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) == mon && GetWindowLongPtrW(*h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0).take(12).collect();
        let l = lugares(forma, v.len(), mi.rcWork, 8);
        if l.is_empty() {
            return false;
        }
        let mut antes = Vec::new();
        for h in &v {
            let mut w = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(*h, &mut w).is_ok() {
                antes.push((h.0 as isize, w));
            }
        }
        *ANTES.lock().unwrap_or_else(|e| e.into_inner()) = antes;
        // De atras hacia adelante: la que estaba al frente queda al frente.
        for (h, r) in v.iter().zip(&l).rev() {
            if IsZoomed(*h).as_bool() {
                let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
            }
            // Las ventanas tienen un borde invisible a los lados y abajo: se descuenta.
            let (mut w, mut f) = (RECT::default(), RECT::default());
            let _ = GetWindowRect(*h, &mut w);
            if DwmGetWindowAttribute(*h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut _, 16).is_err() || f.right <= f.left {
                f = w;
            }
            let r = RECT { left: r.left - (f.left - w.left), top: r.top - (f.top - w.top), right: r.right + (w.right - f.right), bottom: r.bottom + (w.bottom - f.bottom) };
            // Una app colgada no frena a las demas.
            let _ = SetWindowPos(*h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
    true
}

/// Las de la pantalla donde esta el mouse, de adelante hacia atras.
pub fn de_la_pantalla(forma: &str) {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HWND>)).push(h);
        BOOL(1)
    }
    let mut todas: Vec<HWND> = Vec::new();
    let mut p = POINT::default();
    let mon = unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut todas as *mut _ as isize));
        let _ = GetCursorPos(&mut p);
        MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
    };
    let abiertas: Vec<isize> = crate::con_app(|a| crate::desplegables::ventanas_selector(a).into_iter().map(|x| x.1).collect()).unwrap_or_default();
    let v: Vec<isize> = todas.into_iter().filter(|h| abiertas.contains(&(h.0 as isize)) && unsafe { !IsIconic(*h).as_bool() && MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) == mon }).map(|h| h.0 as isize).collect();
    acomodar(forma, &v);
}

pub fn se_puede_volver() -> bool {
    !ANTES.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// Cada una vuelve a donde estaba antes de acomodarlas.
pub fn volver() {
    let v = std::mem::take(&mut *ANTES.lock().unwrap_or_else(|e| e.into_inner()));
    for (h, w) in v {
        unsafe {
            let h = HWND(h as *mut _);
            if IsWindow(h).as_bool() {
                let _ = SetWindowPlacement(h, &w);
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn no_se_pisan_y_caben() {
        let a = RECT { left: 0, top: 40, right: 1920, bottom: 1040 };
        for (f, _) in FORMAS.iter().filter(|f| f.0 != "cascada") {
            for n in 1..=9 {
                let l = lugares(f, n, a, 8);
                assert!(!l.is_empty() && l.len() <= n, "{f} {n}");
                for (i, x) in l.iter().enumerate() {
                    assert!(x.left >= a.left + 8 && x.right <= a.right - 8 && x.top >= a.top + 8 && x.bottom <= a.bottom - 8 && x.right - x.left > 200, "{f} {n} {x:?}");
                    for y in &l[i + 1..] {
                        assert!(x.right <= y.left || y.right <= x.left || x.bottom <= y.top || y.bottom <= x.top, "{f} {n}: {x:?} {y:?}");
                    }
                }
            }
        }
        // Lado a lado llena la pantalla con el mismo aire en todas partes.
        let l = lugares("mitades", 5, a, 8);
        assert_eq!((l.len(), l[0], l[1]), (2, RECT { left: 8, top: 48, right: 956, bottom: 1032 }, RECT { left: 964, top: 48, right: 1912, bottom: 1032 }));
        assert_eq!(lugares("cascada", 30, a, 8).iter().filter(|r| r.bottom > a.bottom || r.right > a.right).count(), 0);
        assert!(lugares("cuadros", 0, a, 8).is_empty());
    }
}

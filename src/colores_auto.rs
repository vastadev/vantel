//! Colores automaticos: el acento de Vantel y el tinte del notch y del dock salen del fondo de
//! pantalla (el color vivo que mas pesa en la imagen). Se revisa cada pocos segundos si el fondo
//! cambio; leerlo es barato (se decodifica a 64 px).

use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

struct Estado {
    activo: bool,
    /// Ademas del acento, hay algo (notch, barra o dock) que usa el color del fondo.
    usado: bool,
    color: Option<D2D1_COLOR_F>,
    firma: Option<(String, Option<SystemTime>)>,
    ultima: Option<Instant>,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado { activo: false, usado: false, color: None, firma: None, ultima: None });

/// Acento sacado del fondo (solo con colores automaticos activados).
pub fn acento() -> Option<D2D1_COLOR_F> {
    let e = ESTADO.lock().ok()?;
    if e.activo { e.color } else { None }
}

/// Color del fondo para teñir notch, barra o dock (aunque el acento no sea automatico).
pub fn tinte() -> Option<D2D1_COLOR_F> {
    let e = ESTADO.lock().ok()?;
    if e.usado { e.color } else { None }
}

/// Mezcla oscura del color del fondo: negro con un toque del color (para superficies).
pub fn oscuro(op: f32) -> Option<D2D1_COLOR_F> {
    tinte().map(|c| D2D1_COLOR_F { r: c.r * 0.22 * op, g: c.g * 0.22 * op, b: c.b * 0.22 * op, a: op })
}

fn ruta_fondo() -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut buf = [0u16; 520];
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    let r = String::from_utf16_lossy(&buf[..n]);
    if !r.is_empty() && std::path::Path::new(&r).exists() {
        return Some(r);
    }
    // Presentaciones y fondos de Spotlight: Windows deja la imagen actual aqui.
    let t = std::env::var("APPDATA").ok()? + "\\Microsoft\\Windows\\Themes\\TranscodedWallpaper";
    std::path::Path::new(&t).exists().then_some(t)
}

/// Revisa (como mucho cada 4 s) si el fondo cambio y recalcula el color. Si cambia, repinta.
pub fn revisar(activo: bool, usado: bool) {
    {
        let mut e = ESTADO.lock().unwrap();
        let cambio_activo = e.activo != activo || e.usado != usado;
        e.activo = activo;
        e.usado = usado;
        let activo = activo || usado;
        if !activo {
            if cambio_activo {
                drop(e);
                crate::pedir_repintar_todo();
            }
            return;
        }
        if !cambio_activo && e.ultima.is_some_and(|u| u.elapsed().as_secs_f32() < 4.0) {
            return;
        }
        e.ultima = Some(Instant::now());
    }
    // Primero el fondo propio de Vantel (si esta activo); si no, el de Windows.
    let fuente = crate::fondos::fuente_color();
    let (firma, color) = match fuente {
        Some(Err(colores)) => {
            let firma = (colores.join(","), None);
            if ESTADO.lock().unwrap().firma.as_ref() == Some(&firma) {
                return;
            }
            (firma, color_de_lista(&colores))
        }
        otra => {
            let ruta = match otra {
                Some(Ok(r)) if std::path::Path::new(&r).exists() => r,
                _ => match ruta_fondo() {
                    Some(r) => r,
                    None => return,
                },
            };
            let mt = std::fs::metadata(&ruta).and_then(|m| m.modified()).ok();
            let firma = (ruta.clone(), mt);
            if ESTADO.lock().unwrap().firma.as_ref() == Some(&firma) {
                return;
            }
            (firma, unsafe { color_de(&ruta) })
        }
    };
    {
        let mut e = ESTADO.lock().unwrap();
        e.firma = Some(firma);
        e.color = color;
    }
    crate::pedir_repintar_todo();
}

/// Del fondo generado: el color mas vivo de su paleta.
fn color_de_lista(v: &[String]) -> Option<D2D1_COLOR_F> {
    let mut mejor: Option<(f32, (f32, f32, f32))> = None;
    for c in v {
        let (r, g, b) = crate::config::color(c);
        let (_, s, val) = hsv(r, g, b);
        let p = s * val;
        if mejor.map(|m| p > m.0).unwrap_or(true) {
            mejor = Some((p, (r, g, b)));
        }
    }
    let (_, (r, g, b)) = mejor?;
    let (hh, s, _) = hsv(r, g, b);
    let (r, g, b) = rgb(hh, s.clamp(0.45, 0.8), 0.92);
    Some(D2D1_COLOR_F { r, g, b, a: 1.0 })
}

/// El color vivo dominante: histograma de tonos pesado por saturacion y brillo.
unsafe fn color_de(ruta: &str) -> Option<D2D1_COLOR_F> {
    let f = crate::portapapeles::wic()?;
    let src = crate::portapapeles::decodificar(&f, ruta, 64)?;
    let (mut w, mut h) = (0u32, 0u32);
    src.GetSize(&mut w, &mut h).ok()?;
    let mut px = vec![0u8; (w * h * 4) as usize];
    src.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
    const N: usize = 24;
    let mut peso = [0f32; N];
    let mut suma = [[0f32; 3]; N];
    let (mut tr, mut tg, mut tb, mut tn) = (0f32, 0f32, 0f32, 0f32);
    for p in px.chunks_exact(4) {
        let (b, g, r) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        tr += r;
        tg += g;
        tb += b;
        tn += 1.0;
        let (hh, s, v) = hsv(r, g, b);
        let wgt = s * s * v * (if v < 0.15 { 0.0 } else { 1.0 });
        let i = ((hh / 360.0) * N as f32) as usize % N;
        peso[i] += wgt;
        suma[i][0] += r * wgt;
        suma[i][1] += g * wgt;
        suma[i][2] += b * wgt;
    }
    let (i, &pmax) = peso.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let (r, g, b) = if pmax > tn * 0.01 {
        (suma[i][0] / pmax, suma[i][1] / pmax, suma[i][2] / pmax)
    } else {
        // Fondo casi gris: un acento suave del promedio.
        (tr / tn, tg / tn, tb / tn)
    };
    // Acento legible: saturado y claro, sin quemarse.
    let (hh, s, _) = hsv(r, g, b);
    let (r, g, b) = rgb(hh, s.clamp(0.45, 0.8), 0.92);
    Some(D2D1_COLOR_F { r, g, b, a: 1.0 })
}

fn hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

fn rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r + m, g + m, b + m)
}

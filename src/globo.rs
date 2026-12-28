//! Globo de ayuda: al dejar el mouse quieto sobre un boton, despues de un momento aparece su
//! nombre (y su atajo). Lo usan Notas, PDF y el Explorador, que dibujan con Direct2D.

use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory, IDWriteTextFormat, DWRITE_TEXT_ALIGNMENT_CENTER};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::render::{self, rect, rgba};

/// Temporizador del globo (el mismo id en todas las ventanas que lo usan).
pub const TIMER: usize = 0x6B10;
/// Cuanto hay que dejar el mouse quieto.
const RETRASO_MS: u128 = 500;

/// Desde cuando el mouse esta sobre la misma zona.
#[derive(Default)]
pub struct Estado {
    zona: String,
    desde: Option<Instant>,
}

impl Estado {
    /// Anota la zona actual (como texto, para comparar) y dice si ya toca mostrar el globo.
    /// Si todavia no, deja un temporizador para volver a pintar a tiempo.
    pub fn listo(&mut self, hwnd: HWND, zona: Option<String>) -> bool {
        let z = zona.unwrap_or_default();
        if z != self.zona {
            self.zona = z;
            self.desde = Some(Instant::now());
        }
        if self.zona.is_empty() {
            unsafe {
                let _ = KillTimer(hwnd, TIMER);
            }
            return false;
        }
        let pasado = self.desde.map(|d| d.elapsed().as_millis()).unwrap_or(0);
        if pasado >= RETRASO_MS {
            return true;
        }
        unsafe {
            SetTimer(hwnd, TIMER, (RETRASO_MS - pasado) as u32 + 15, None);
        }
        false
    }
}

/// Al llegar el temporizador: se apaga (el que llama vuelve a pintar).
pub fn timer(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(hwnd, TIMER);
    }
}

/// Dibuja el globo debajo del boton `ancla` (o encima si no cabe), dentro de la ventana.
#[allow(clippy::too_many_arguments)]
pub fn dibujar(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, f: &IDWriteTextFormat, texto: &str, ancla: D2D_RECT_F, wf: f32, hf: f32, dpi: f32, claro: bool) {
    let px = |v: f32| v * dpi;
    let w = render::medir(dw, f, texto) + px(20.0);
    let h = px(28.0);
    let x = ((ancla.left + ancla.right) / 2.0 - w / 2.0).clamp(px(4.0), (wf - w - px(4.0)).max(px(4.0)));
    let mut y = ancla.bottom + px(6.0);
    if y + h > hf - px(4.0) {
        y = ancla.top - h - px(6.0);
    }
    let b = rect(x, y, x + w, y + h);
    let (fondo, borde, tinta): (D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F) = if claro {
        (rgba(0.99, 0.99, 0.99, 0.98), rgba(0.0, 0.0, 0.0, 0.14), rgba(0.08, 0.09, 0.1, 0.95))
    } else {
        (rgba(0.17, 0.18, 0.19, 0.98), rgba(1.0, 1.0, 1.0, 0.14), rgba(0.95, 0.96, 0.97, 0.95))
    };
    unsafe {
        let rr = |r: D2D_RECT_F| D2D1_ROUNDED_RECT { rect: r, radiusX: px(6.0), radiusY: px(6.0) };
        if let Ok(br) = render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.22)) {
            dc.FillRoundedRectangle(&rr(rect(b.left, b.top + px(2.0), b.right, b.bottom + px(3.0))), &br);
        }
        if let Ok(br) = render::pincel(dc, &fondo) {
            dc.FillRoundedRectangle(&rr(b), &br);
        }
        if let Ok(br) = render::pincel(dc, &borde) {
            dc.DrawRoundedRectangle(&rr(b), &br, px(1.0), None);
        }
    }
    crate::lector::callar(true);
    render::draw_text(dc, f, texto, b, tinta, DWRITE_TEXT_ALIGNMENT_CENTER);
    crate::lector::callar(false);
}

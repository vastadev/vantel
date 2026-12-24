//! Como dibuja Vantel una cantidad: barras lisas y redondas. La que se arrastra (volumen, brillo, avance)
//! lleva un agarre en la punta del relleno; la que solo informa (la capacidad de un disco), no.
//!
//! Lo medido va en la tinta del texto y lo que falta, apenas insinuado. Los temas con lenguaje propio
//! (Clasico, Neo brutalista, Fosforo…) dibujan las suyas.

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ROUNDED_RECT};

use crate::render::{pincel, rect};
use crate::tema::Grafico;

/// El tema de ahora usa el dibujo de Vantel para barras, cifras y graficos.
pub fn moderna() -> bool {
    let t = crate::tema::t();
    t.refinado && matches!(t.grafico, Grafico::Fino | Grafico::Degradado)
}

/// El color de los controles, segun lo elegido en Ajustes > Apariencia: el acento del tema, la tinta (blanco o
/// negro) o un color propio.
pub fn relleno() -> D2D1_COLOR_F {
    use crate::aspecto::Controles;
    match crate::aspecto::controles() {
        Controles::Tema => crate::tema::acento(),
        Controles::Tinta => D2D1_COLOR_F { a: 0.94, ..crate::tema::tinta(1.0) },
        Controles::Color(c) => {
            let f = |k: u32| ((c >> k) & 255) as f32 / 255.0;
            D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a: 1.0 }
        }
    }
}

fn pastilla(dc: &ID2D1DeviceContext, r: D2D_RECT_F, c: D2D1_COLOR_F) {
    let rad = ((r.bottom - r.top).min(r.right - r.left) / 2.0).max(0.0);
    if let Ok(b) = pincel(dc, &c) {
        unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b) };
    }
}

/// Hasta donde llega el relleno. Nunca menos que un circulo, para que la punta siempre sea redonda.
pub fn punta(r: &D2D_RECT_F, v: f32) -> f32 {
    let alto = r.bottom - r.top;
    r.left + (alto + (r.right - r.left - alto).max(0.0) * v.clamp(0.0, 1.0)).min(r.right - r.left)
}

/// Barra que informa.
pub fn barra(dc: &ID2D1DeviceContext, r: D2D_RECT_F, v: f32, pista: D2D1_COLOR_F, relleno: D2D1_COLOR_F) {
    pastilla(dc, r, pista);
    if v > 0.002 {
        pastilla(dc, D2D_RECT_F { right: punta(&r, v), ..r }, relleno);
    }
}

/// Barra que se arrastra: ancha, con un agarre fino en la punta. `viva`: el mouse esta encima.
pub fn deslizable(dc: &ID2D1DeviceContext, r: D2D_RECT_F, v: f32, pista: D2D1_COLOR_F, relleno: D2D1_COLOR_F, viva: bool, d: f32) {
    pastilla(dc, r, pista);
    let x = punta(&r, v);
    pastilla(dc, D2D_RECT_F { right: x, ..r }, relleno);
    let alto = r.bottom - r.top;
    // Con el relleno muy corto el agarre chocaria con el icono de adentro.
    if x - r.left > alto * 1.7 {
        let (cy, m) = ((r.top + r.bottom) / 2.0, alto * if viva { 0.27 } else { 0.21 });
        let g = 3.0 * d;
        let s = crate::tema::sobre(relleno);
        pastilla(dc, rect(x - 10.0 * d - g / 2.0, cy - m, x - 10.0 * d + g / 2.0, cy + m), D2D1_COLOR_F { a: if viva { 0.55 } else { 0.32 }, ..s });
    }
}

/// Avance de una cancion: una linea que engorda y muestra su perilla al pasar el mouse.
pub fn avance(dc: &ID2D1DeviceContext, r: D2D_RECT_F, v: f32, pista: D2D1_COLOR_F, relleno: D2D1_COLOR_F, viva: bool, d: f32) {
    barra(dc, r, v, pista, relleno);
    if viva {
        let (x, cy, k) = (punta(&r, v) - (r.bottom - r.top) / 2.0, (r.top + r.bottom) / 2.0, 8.0 * d);
        pastilla(dc, rect(x - k, cy - k, x + k, cy + k), D2D1_COLOR_F { a: 1.0, ..relleno });
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// El icono y el valor de adentro se leen con cualquier color elegido.
    #[test]
    fn se_lee_sobre_cualquier_color() {
        for hex in [0xFFFFFF, 0x000000, 0xFFD400, 0x2FBF71, 0x7F7F7F, 0x1E3A8A, 0xD6457A] {
            let f = |k: u32| ((hex >> k) & 255) as f32 / 255.0;
            let c = D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a: 1.0 };
            assert!(crate::tema::contraste_de(crate::tema::sobre(c), c) >= 4.5, "{hex:06X}");
        }
    }

    #[test]
    fn la_punta_no_se_sale() {
        let r = rect(10.0, 0.0, 210.0, 30.0);
        assert_eq!(punta(&r, 0.0), 40.0);
        assert_eq!(punta(&r, 1.0), 210.0);
        assert_eq!(punta(&r, 7.0), 210.0);
        assert_eq!(punta(&r, 0.5), 125.0);
        // Mas angosta que alta: ocupa lo que hay.
        assert_eq!(punta(&rect(0.0, 0.0, 10.0, 30.0), 0.5), 10.0);
    }
}

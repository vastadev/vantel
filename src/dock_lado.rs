//! El dock en un costado: por dentro todo se calcula como si estuviera abajo, y al dibujar, al leer el
//! mouse y al ubicar la ventana se gira hacia el borde elegido.

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Lado {
    #[default]
    Abajo,
    Izquierda,
    Derecha,
}

pub fn por(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

impl Lado {
    pub fn de(p: &str) -> Self {
        match p {
            "izquierda" => Self::Izquierda,
            "derecha" => Self::Derecha,
            _ => Self::Abajo,
        }
    }
    pub fn costado(self) -> bool {
        self != Self::Abajo
    }

    /// De las medidas de adentro a la ventana de verdad. `alto`: el grueso de la ventana.
    pub fn matriz(self, alto: f32) -> Matrix3x2 {
        match self {
            Self::Abajo => Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
            Self::Izquierda => Matrix3x2 { M11: 0.0, M12: 1.0, M21: -1.0, M22: 0.0, M31: alto, M32: 0.0 },
            Self::Derecha => Matrix3x2 { M11: 0.0, M12: 1.0, M21: 1.0, M22: 0.0, M31: 0.0, M32: 0.0 },
        }
    }

    pub fn a_real(self, x: f32, y: f32, alto: f32) -> (f32, f32) {
        match self {
            Self::Abajo => (x, y),
            Self::Izquierda => (alto - y, x),
            Self::Derecha => (y, x),
        }
    }

    pub fn a_dentro(self, x: f32, y: f32, alto: f32) -> (f32, f32) {
        match self {
            Self::Abajo => (x, y),
            Self::Izquierda => (y, alto - x),
            Self::Derecha => (y, x),
        }
    }

    pub fn rect_real(self, r: D2D_RECT_F, alto: f32) -> D2D_RECT_F {
        let (a, b) = (self.a_real(r.left, r.top, alto), self.a_real(r.right, r.bottom, alto));
        D2D_RECT_F { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
    }

    /// Lo que se dibuja alrededor de (x, y) queda derecho, sin girar.
    pub fn derecho(self, x: f32, y: f32, alto: f32) -> Matrix3x2 {
        let (rx, ry) = self.a_real(x, y, alto);
        Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: rx - x, M32: ry - y }
    }

    /// La franja de `grueso` pixeles pegada al borde.
    pub fn franja(self, mon: RECT, grueso: i32) -> RECT {
        match self {
            Self::Abajo => RECT { top: mon.bottom - grueso, ..mon },
            Self::Izquierda => RECT { right: mon.left + grueso, ..mon },
            Self::Derecha => RECT { left: mon.right - grueso, ..mon },
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let alto = 180.0;
        for l in [Lado::Abajo, Lado::Izquierda, Lado::Derecha] {
            let (x, y) = l.a_real(700.0, 150.0, alto);
            assert_eq!(l.a_dentro(x, y, alto), (700.0, 150.0));
            let m = l.matriz(alto);
            assert_eq!((700.0 * m.M11 + 150.0 * m.M21 + m.M31, 700.0 * m.M12 + 150.0 * m.M22 + m.M32), (x, y));
            // Lo mas cercano al borde de adentro (abajo) queda contra el borde de la pantalla.
            let borde = l.a_real(10.0, alto, alto);
            assert!(match l { Lado::Abajo => borde.1 == alto, Lado::Izquierda => borde.0 == 0.0, Lado::Derecha => borde.0 == alto });
            let d = l.derecho(700.0, 150.0, alto);
            assert_eq!((700.0 + d.M31, 150.0 + d.M32), (x, y));
        }
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!((Lado::Izquierda.franja(mon, 60).right, Lado::Derecha.franja(mon, 60).left, Lado::Abajo.franja(mon, 60).top), (60, 1860, 1020));
        let i = Lado::Abajo.matriz(1.0);
        let m = Lado::Izquierda.matriz(alto);
        assert_eq!(por(&m, &i), m);
    }
}

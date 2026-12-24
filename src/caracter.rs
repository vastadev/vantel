//! El caracter de cada tema: lo que lo distingue ademas de sus colores.
//!
//! La identidad de Vantel es la misma en todos (el armazon de `kit`: marco, menu lateral con el icono de
//! la app y contenido en una hoja; la misma escala, los mismos iconos y un solo acento por vista). Lo
//! que cambia con el tema es como se dibujan esas piezas: la curva de las esquinas, como se marca lo
//! elegido, el boton principal, cuanto se notan los bordes y si el marco lleva un tinte.

use crate::render;
use crate::tema::Tema;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ROUNDED_RECT};

/// Como se marca lo elegido en menus y listas.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seleccion {
    /// Capa neutra con una marca del acento a la izquierda (Vantel, Fluent).
    Marca,
    /// Pastilla redonda teñida con el acento.
    Pildora,
    /// Bloque lleno del acento.
    Solida,
    /// Contorno del acento con un velo adentro.
    Contorno,
    /// Sin relleno: una linea y el texto en el acento.
    Filo,
    /// Bloque teñido, sin marca ni borde.
    Plana,
    /// Velo del acento que se apaga hacia la derecha.
    Velo,
}

/// Como se dibuja la accion principal.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Principal {
    Solido,
    /// Del acento al segundo acento.
    Degradado,
    Contorno,
    /// Borde y sombra dura (neo brutalista).
    Duro,
    /// Relieve de Windows clasico.
    Bisel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Caracter {
    /// Radios de controles, tarjetas y de la hoja del contenido.
    pub control: u8,
    pub tarjeta: u8,
    pub hoja: u8,
    pub seleccion: Seleccion,
    pub principal: Principal,
    /// Fuerza de los bordes (1 = la del Design System, 0 = sin bordes).
    pub borde: f32,
    /// Tinte del acento en el marco de la ventana (0 = liso).
    pub ambiente: f32,
}

/// Los estilos de seleccion que se pueden elegir en un tema propio: (clave, nombre).
pub const ESTILOS: [(&str, &str); 7] = [("marca", "Marca"), ("pildora", "Píldora"), ("solida", "Sólida"), ("contorno", "Contorno"), ("filo", "Filo"), ("plana", "Plana"), ("velo", "Velo")];

fn seleccion(clave: &str) -> Option<Seleccion> {
    Some(match clave {
        "marca" => Seleccion::Marca,
        "pildora" => Seleccion::Pildora,
        "solida" => Seleccion::Solida,
        "contorno" => Seleccion::Contorno,
        "filo" => Seleccion::Filo,
        "plana" => Seleccion::Plana,
        "velo" => Seleccion::Velo,
        _ => return None,
    })
}

/// El caracter de un tema.
pub fn de(t: &Tema) -> Caracter {
    use Principal as P;
    use Seleccion as S;
    // La curva sale del radio del tema; 1,2 (Vantel Dark y Light) da la escala del Design System.
    let r = |base: f32| (base * t.radio / 1.2).round().clamp(0.0, 22.0) as u8;
    let base = Caracter { control: r(8.0), tarjeta: r(12.0), hoja: r(14.0), seleccion: S::Marca, principal: P::Solido, borde: 1.0, ambiente: 0.05 };
    if let Some(e) = crate::temas_propios::estilo(t.id) {
        let s = seleccion(&e).unwrap_or(S::Marca);
        return Caracter { seleccion: s, control: if s == S::Pildora { r(8.0).max(14) } else { r(8.0) }, principal: if s == S::Velo { P::Degradado } else { P::Solido }, ..base };
    }
    let familia = t.id.trim_end_matches("_claro").trim_end_matches("_oscuro");
    match familia {
        "midnight" => Caracter { seleccion: S::Contorno, ambiente: 0.12, ..base },
        "graphite" => Caracter { seleccion: S::Solida, ambiente: 0.0, ..base },
        "nord" => Caracter { seleccion: S::Plana, borde: 0.0, ambiente: 0.0, control: 6, tarjeta: 8, hoja: 10, ..base },
        "dracula" => Caracter { seleccion: S::Velo, principal: P::Degradado, ambiente: 0.10, ..base },
        "catppuccin" => Caracter { seleccion: S::Pildora, control: 15, tarjeta: 18, hoja: 20, borde: 0.5, ambiente: 0.07, ..base },
        "solarized" => Caracter { seleccion: S::Filo, control: 4, tarjeta: 5, hoja: 6, borde: 1.4, ambiente: 0.0, ..base },
        "fluent" => Caracter { control: 4, tarjeta: 8, hoja: 8, ambiente: 0.04, ..base },
        "contraste" => Caracter { seleccion: S::Solida, borde: 7.0, ambiente: 0.0, control: 4, tarjeta: 6, hoja: 6, ..base },
        "notched" => Caracter { ambiente: 0.0, ..base },
        "hype" => Caracter { seleccion: S::Contorno, principal: P::Degradado, ambiente: 0.08, ..base },
        "aurora" => Caracter { seleccion: S::Pildora, control: 15, borde: 0.0, ambiente: 0.12, ..base },
        "cristal" => Caracter { seleccion: S::Plana, borde: 1.6, ambiente: 0.10, ..base },
        "clasico" => Caracter { seleccion: S::Solida, principal: P::Bisel, borde: 3.0, ambiente: 0.0, ..base },
        "neon" => Caracter { seleccion: S::Contorno, principal: P::Contorno, borde: 1.6, ambiente: 0.10, ..base },
        "papel" => Caracter { seleccion: S::Filo, borde: 1.6, ambiente: 0.0, ..base },
        "fosforo" => Caracter { seleccion: S::Solida, principal: P::Contorno, borde: 2.4, ambiente: 0.0, ..base },
        "bruto" => Caracter { seleccion: S::Solida, principal: P::Duro, borde: 9.0, ambiente: 0.0, ..base },
        _ => base,
    }
}

thread_local! {
    static ACTUAL: std::cell::Cell<Option<Caracter>> = const { std::cell::Cell::new(None) };
}

/// Se fija junto con el tema (`tema::fijar`).
pub fn fijar(t: &Tema) {
    ACTUAL.with(|a| a.set(Some(de(t))));
}

/// El del tema con que se esta dibujando.
pub fn actual() -> Caracter {
    ACTUAL.with(|a| a.get()).unwrap_or_else(|| de(&crate::tema::t()))
}

/// Un radio del diseno base (8 en controles, 12 en tarjetas) llevado a la curva del tema. Para lo que se
/// dibuja con Direct2D; en egui estan `kit::rc` y `kit::rt`.
pub fn radio(base: f32) -> f32 {
    let k = actual();
    if base <= 4.0 {
        base.min(k.control as f32)
    } else if base <= 10.0 {
        base * k.control as f32 / 8.0
    } else {
        base * k.tarjeta as f32 / 12.0
    }
}

/// El acento cuando se usa como letra o icono: si no se lee sobre la tarjeta (el amarillo del neo brutalista
/// sobre blanco), se oscurece o se aclara lo justo. En los demas temas es el mismo acento.
pub fn tinta_acento() -> D2D1_COLOR_F {
    let t = crate::tema::t();
    let fondo = crate::tema::lleno(t.panel_arriba);
    legible(crate::tema::acento(), fondo, if t.claro { 0.0 } else { 1.0 })
}

fn legible(mut c: D2D1_COLOR_F, fondo: D2D1_COLOR_F, hacia: f32) -> D2D1_COLOR_F {
    for _ in 0..24 {
        if crate::tema::contraste_de(c, fondo) >= 4.5 {
            break;
        }
        let f = |v: f32| v + (hacia - v) * 0.08;
        c = D2D1_COLOR_F { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a };
    }
    c
}

/// Sombra suave debajo de un panel que flota: muchas capas tenues, para que no se vean anillos.
pub fn sombra(dc: &ID2D1DeviceContext, r: D2D_RECT_F, rad: f32, d: f32, a: f32) {
    const CAPAS: usize = 10;
    let Ok(b) = render::pincel(dc, &D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.024 * a }) else { return };
    for i in 0..CAPAS {
        let e = 14.0 * d * (i + 1) as f32 / CAPAS as f32;
        let baja = 5.0 * d;
        let q = D2D_RECT_F { left: r.left - e, top: r.top - e + baja, right: r.right + e, bottom: r.bottom + e + baja };
        unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: rad + e, radiusY: rad + e }, &b) };
    }
}

/// Lo elegido en una lista dibujada con Direct2D: lo mismo que `kit::resaltar`. `d` es la escala de la
/// pantalla y `a` la opacidad de todo el panel. Devuelve el color del icono y el del texto.
pub fn marcar(dc: &ID2D1DeviceContext, r: D2D_RECT_F, d: f32, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F, a: f32) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let k = actual();
    let con = |c: D2D1_COLOR_F, x: f32| D2D1_COLOR_F { a: x * a, ..c };
    let alto = r.bottom - r.top;
    let rad = if k.seleccion == Seleccion::Pildora { (alto / 2.0).min(k.control as f32 * d) } else { k.control as f32 * d };
    let caja = |r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F| unsafe {
        if let Ok(b) = render::pincel(dc, &c) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b);
        }
    };
    let marca = |largo: f32| {
        let (cy, x) = ((r.top + r.bottom) / 2.0, r.left + d);
        caja(D2D_RECT_F { left: x, top: cy - largo / 2.0, right: x + 3.0 * d, bottom: cy + largo / 2.0 }, radio(1.5) * d, con(acento, 1.0));
    };
    let normal = (con(acento, 1.0), con(tinta, 1.0));
    match k.seleccion {
        Seleccion::Marca => {
            caja(r, rad, con(tinta, 0.09));
            marca((16.0 * d).min(alto * 0.6));
            normal
        }
        Seleccion::Pildora => {
            caja(r, rad, con(acento, 0.20));
            normal
        }
        Seleccion::Plana => {
            caja(r, rad, con(acento, 0.17));
            normal
        }
        Seleccion::Solida => {
            caja(r, rad, con(acento, 1.0));
            let s = con(crate::tema::sobre(acento), 1.0);
            (s, s)
        }
        Seleccion::Contorno => {
            caja(r, rad, con(acento, 0.09));
            unsafe {
                if let Ok(b) = render::pincel(dc, &con(acento, 0.75)) {
                    let m = D2D_RECT_F { left: r.left + 0.5, top: r.top + 0.5, right: r.right - 0.5, bottom: r.bottom - 0.5 };
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: m, radiusX: rad, radiusY: rad }, &b, 1.0, None);
                }
            }
            normal
        }
        Seleccion::Filo => {
            marca(alto - 4.0 * d);
            (normal.0, normal.0)
        }
        Seleccion::Velo => {
            velo(dc, r, rad, con(acento, 0.34), con(acento, 0.03));
            normal
        }
    }
}

/// Relleno que va de `a` a `b` de izquierda a derecha.
fn velo(dc: &ID2D1DeviceContext, r: D2D_RECT_F, rad: f32, a: D2D1_COLOR_F, b: D2D1_COLOR_F) {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_GRADIENT_STOP, D2D_POINT_2F};
    use windows::Win32::Graphics::Direct2D::*;
    unsafe {
        let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { return };
        let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: a }, D2D1_GRADIENT_STOP { position: 1.0, color: b }];
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: r.left, y: 0.0 }, endPoint: D2D_POINT_2F { x: r.right, y: 0.0 } };
        let Ok(g) = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
        if let Ok(b) = rt.CreateLinearGradientBrush(&p, None, &g) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b);
        }
    }
}

/// El boton principal dibujado con Direct2D. Devuelve el color de su letra.
pub fn principal(dc: &ID2D1DeviceContext, r: D2D_RECT_F, d: f32, acento: D2D1_COLOR_F, segundo: D2D1_COLOR_F, sobre: bool) -> D2D1_COLOR_F {
    let k = actual();
    let rad = (k.control as f32 * d).min((r.bottom - r.top) / 2.0);
    let col = if sobre { D2D1_COLOR_F { a: acento.a * 0.88, ..acento } } else { acento };
    let forma = |r: D2D_RECT_F| D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad };
    unsafe {
        match k.principal {
            Principal::Degradado => velo(dc, r, rad, col, D2D1_COLOR_F { a: col.a, ..segundo }),
            Principal::Contorno => {
                if let Ok(b) = render::pincel(dc, &D2D1_COLOR_F { a: if sobre { 0.22 } else { 0.10 }, ..acento }) {
                    dc.FillRoundedRectangle(&forma(r), &b);
                }
                if let Ok(b) = render::pincel(dc, &acento) {
                    dc.DrawRoundedRectangle(&forma(r), &b, 1.5 * d, None);
                }
                return acento;
            }
            Principal::Duro => {
                let s = 3.0 * d;
                if let Ok(b) = render::pincel(dc, &D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }) {
                    dc.FillRoundedRectangle(&forma(D2D_RECT_F { left: r.left + s, top: r.top + s, right: r.right + s, bottom: r.bottom + s }), &b);
                }
                if let Ok(b) = render::pincel(dc, &acento) {
                    dc.FillRoundedRectangle(&forma(r), &b);
                }
                if let Ok(b) = render::pincel(dc, &D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }) {
                    dc.DrawRoundedRectangle(&forma(r), &b, 2.0 * d, None);
                }
            }
            _ => {
                if let Ok(b) = render::pincel(dc, &col) {
                    dc.FillRoundedRectangle(&forma(r), &b);
                }
            }
        }
    }
    crate::tema::sobre(acento)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Dos temas de la coleccion nunca se distinguen solo por el color, y las dos versiones de un mismo
    /// tema comparten su caracter.
    #[test]
    fn cada_coleccion_es_distinta() {
        let t = |id: &str| de(&crate::temas_propios::buscar(id).unwrap());
        let ids = ["premium_oscuro", "midnight", "graphite", "nord_oscuro", "dracula_oscuro", "catppuccin_oscuro", "solarized_oscuro", "fluent_oscuro", "contraste_oscuro"];
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                assert_ne!(t(a), t(b), "{a} y {b}");
            }
        }
        for x in crate::temas_propios::incluidos().iter().filter(|x| x.par.is_some()) {
            assert_eq!(de(x), t(x.par.unwrap()), "{}", x.id);
        }
    }

    /// El acento como letra se lee en todos los temas.
    #[test]
    fn acento_como_letra() {
        for t in crate::tema::TEMAS.iter().map(|t| t.id).chain(crate::temas_propios::incluidos().iter().map(|t| t.id)) {
            crate::tema::fijar(t);
            let k = crate::tema::contraste_de(tinta_acento(), crate::tema::lleno(crate::tema::t().panel_arriba));
            assert!(k >= 4.5, "{t}: {k:.2}");
        }
    }

    #[test]
    fn estilos_validos() {
        for (k, _) in ESTILOS {
            assert!(seleccion(k).is_some(), "{k}");
        }
        assert!(seleccion("otra").is_none());
    }
}

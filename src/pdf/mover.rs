//! Elegir, mover, agrandar y quitar lo que se agrego con Vantel (textos y firmas). Lo original del
//! documento no se arrastra: asi no se desarma la pagina sin querer.

use super::extra::Propio;
use super::*;

/// Lo que esta elegido.
#[derive(Clone)]
pub struct Elegido {
    pub pag: i32,
    pub p: Propio,
}

/// Arrastre en curso: donde empezo y donde va el mouse (pixeles de la ventana).
pub struct Arrastre {
    de: (f32, f32),
    a: (f32, f32),
    /// Desde la esquina: cambia el tamano en vez de moverlo.
    agrandar: bool,
    /// Ya estaba elegido al apretar: sin arrastrar, un clic lo edita.
    antes: bool,
}

const ESQUINA: f32 = 9.0;

/// Rectangulo en la ventana de uno de la pagina.
fn en_ventana(v: &Visor, pag: i32, r: [f32; 4]) -> Option<D2D_RECT_F> {
    let q = navegar::rect_pagina(v, pag)?;
    let [l, t, rr, b] = girar_rect(v, r);
    let (w, h) = (q.right - q.left, q.bottom - q.top);
    Some(rect(q.left + l * w, q.top + t * h, q.left + rr * w, q.top + b * h))
}

fn agrandado(r: D2D_RECT_F, m: f32) -> D2D_RECT_F {
    rect(r.left - m, r.top - m, r.right + m, r.bottom + m)
}

fn dentro(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// Lo agregado que hay bajo el mouse (el de mas arriba).
fn propio_en(v: &Visor, x: f32, y: f32) -> Option<Elegido> {
    let (pag, _, _) = navegar::en_pagina(v, x, y)?;
    v.propios.get(&pag)?.iter().rev().find(|p| en_ventana(v, pag, p.rect).is_some_and(|r| dentro(&agrandado(r, 4.0 * v.dpi), x, y))).map(|p| Elegido { pag, p: p.clone() })
}

fn en_esquina(v: &Visor, x: f32, y: f32) -> bool {
    v.elegido.as_ref().and_then(|e| en_ventana(v, e.pag, e.p.rect)).is_some_and(|r| {
        let r = agrandado(r, 4.0 * v.dpi);
        (x - r.right).abs() <= ESQUINA * v.dpi && (y - r.bottom).abs() <= ESQUINA * v.dpi
    })
}

/// Cursor para lo que hay bajo el mouse, si es algo agregado.
pub fn cursor(v: &Visor, x: f32, y: f32) -> Option<PCWSTR> {
    if en_esquina(v, x, y) {
        Some(IDC_SIZENWSE)
    } else {
        propio_en(v, x, y).map(|_| IDC_SIZEALL)
    }
}

/// Se apreto el boton editando. true = empezo a arrastrar algo agregado.
pub fn apretar(x: f32, y: f32) -> bool {
    con(|v| {
        if !v.editando {
            return false;
        }
        let agrandar = en_esquina(v, x, y);
        if !agrandar {
            let nuevo = propio_en(v, x, y);
            let antes = matches!((&v.elegido, &nuevo), (Some(a), Some(b)) if a.pag == b.pag && a.p.objeto == b.p.objeto);
            v.elegido = nuevo;
            if v.elegido.is_some() {
                v.arrastre = Some(Arrastre { de: (x, y), a: (x, y), agrandar, antes });
            }
        } else {
            v.arrastre = Some(Arrastre { de: (x, y), a: (x, y), agrandar, antes: false });
        }
        v.arrastre.is_some()
    })
    .unwrap_or(false)
}

pub fn arrastrar(x: f32, y: f32) -> bool {
    con(|v| v.arrastre.as_mut().map(|a| a.a = (x, y)).is_some()).unwrap_or(false)
}

/// Desplazamiento en la pagina (0..1) y escala que corresponden al arrastre.
fn cambio(v: &Visor, e: &Elegido, a: &Arrastre) -> Option<(f32, f32, f32)> {
    let (dx, dy) = (a.a.0 - a.de.0, a.a.1 - a.de.1);
    if a.agrandar {
        let r = en_ventana(v, e.pag, e.p.rect)?;
        let (w, h) = ((r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0));
        // Manda el eje que mas se movio en proporcion.
        let k = (1.0 + dx / w).max(1.0 + dy / h);
        return Some((0.0, 0.0, k.clamp(0.1, 20.0)));
    }
    let q = navegar::rect_pagina(v, e.pag)?;
    let (p, s) = (dx / (q.right - q.left), dy / (q.bottom - q.top));
    let (p, s) = match v.giro {
        1 => (s, -p),
        2 => (-p, -s),
        3 => (-s, p),
        _ => (p, s),
    };
    Some((p, s, 1.0))
}

/// Se solto el boton. true = habia un arrastre.
pub fn soltar(x: f32, y: f32) -> bool {
    let Some((a, e, d)) = con(|v| v.arrastre.take().zip(v.elegido.clone()).map(|(a, e)| (a, e, v.dpi))).flatten() else { return false };
    if (a.a.0 - a.de.0).abs() < 4.0 * d && (a.a.1 - a.de.1).abs() < 4.0 * d {
        // Un clic sobre un texto ya elegido lo abre para escribir.
        if a.antes && e.p.texto {
            con(|v| v.elegido = None);
            navegar::clic_pagina(x, y);
        }
        return true;
    }
    con(|v| {
        let Some((dx, dy, escala)) = cambio(v, &e, &a) else { return };
        transformar(v, &e, dx, dy, escala);
    });
    true
}

fn transformar(v: &mut Visor, e: &Elegido, dx: f32, dy: f32, escala: f32) {
    v.cambios = true;
    let _ = v.tx.send(Pedido::Operar(motor::Op::Transformar { pag: e.pag, objeto: e.p.objeto, rect: e.p.rect, dx, dy, escala }));
    // Se muestra ya en su lugar; el motor confirma enseguida.
    let r = e.p.rect;
    let (w, h) = ((r[2] - r[0]) * escala, (r[3] - r[1]) * escala);
    if let Some(n) = v.elegido.as_mut() {
        n.p.rect = [r[0] + dx, r[1] + dy, r[0] + dx + w, r[1] + dy + h];
    }
}

/// Flechas: mueve lo elegido de a un punto (Shift: de a diez). true = habia algo elegido.
pub fn flecha(vk: VIRTUAL_KEY, shift: bool) -> bool {
    con(|v| {
        let Some(e) = v.elegido.clone() else { return false };
        let Some(t) = v.tams.get(e.pag as usize).copied() else { return false };
        let k = if shift { 10.0 } else { 1.0 };
        let (x, y) = match vk {
            VK_LEFT => (-k, 0.0),
            VK_RIGHT => (k, 0.0),
            VK_UP => (0.0, -k),
            VK_DOWN => (0.0, k),
            _ => return false,
        };
        let (x, y) = match v.giro {
            1 => (y, -x),
            2 => (-x, -y),
            3 => (-y, x),
            _ => (x, y),
        };
        transformar(v, &e, x / t.w, y / t.h, 1.0);
        true
    })
    .unwrap_or(false)
}

/// Suprimir: quita lo elegido.
pub fn quitar() -> bool {
    con(|v| {
        let Some(e) = v.elegido.take() else { return false };
        v.cambios = true;
        v.tx.send(Pedido::Operar(motor::Op::Quitar { pag: e.pag, objeto: e.p.objeto })).is_ok()
    })
    .unwrap_or(false)
}

pub fn soltar_eleccion() -> bool {
    con(|v| v.elegido.take().is_some()).unwrap_or(false)
}

/// Llego la lista de lo agregado en una pagina: se elige lo recien puesto y se pone al dia lo elegido.
pub fn recibir(v: &mut Visor, pag: i32, lista: Vec<Propio>) {
    if let Some((_, o)) = v.por_elegir.take_if(|(p, _)| *p == pag) {
        v.elegido = lista.iter().find(|p| p.objeto == o).map(|p| Elegido { pag, p: p.clone() });
    } else if let Some(e) = v.elegido.clone().filter(|e| e.pag == pag) {
        v.elegido = lista.iter().find(|p| p.objeto == e.p.objeto).map(|p| Elegido { pag, p: p.clone() });
    }
    v.propios.insert(pag, lista);
}

/// Marcos de lo agregado, editando; y lo elegido, con su esquina para agrandar.
pub fn dibujar(dc: &ID2D1DeviceContext, v: &Visor, acento: D2D1_COLOR_F) {
    if !v.editando {
        return;
    }
    let d = v.dpi;
    let marco = |r: D2D_RECT_F, a: f32, g: f32| {
        if let Ok(b) = render::pincel(dc, &con_a(acento, a)) {
            unsafe { dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: agrandado(r, 4.0 * d), radiusX: 3.0 * d, radiusY: 3.0 * d }, &b, g * d, None) };
        }
    };
    for (pag, l) in &v.propios {
        for p in l {
            let este = v.elegido.as_ref().is_some_and(|e| e.pag == *pag && e.p.objeto == p.objeto);
            if let Some(r) = en_ventana(v, *pag, p.rect).filter(|_| !este) {
                marco(r, 0.45, 1.0);
            }
        }
    }
    let Some(e) = v.elegido.as_ref().filter(|_| v.edicion.is_none()) else { return };
    let Some(r0) = en_ventana(v, e.pag, e.p.rect) else { return };
    let mut r = r0;
    if let Some(a) = v.arrastre.as_ref() {
        let (dx, dy) = (a.a.0 - a.de.0, a.a.1 - a.de.1);
        if a.agrandar {
            let k = cambio(v, e, a).map(|c| c.2).unwrap_or(1.0);
            r = rect(r.left, r.top, r.left + (r.right - r.left) * k, r.top + (r.bottom - r.top) * k);
        } else {
            r = rect(r.left + dx, r.top + dy, r.right + dx, r.bottom + dy);
        }
        // Mientras se arrastra, una copia de ese pedazo de la pagina acompana al mouse.
        if let (Some((_, bm)), Some(q)) = (v.cache.get(&e.pag), navegar::rect_pagina(v, e.pag)) {
            let s = unsafe { bm.GetSize() };
            let (kx, ky) = (s.width / (q.right - q.left), s.height / (q.bottom - q.top));
            let de = rect((r0.left - q.left) * kx, (r0.top - q.top) * ky, (r0.right - q.left) * kx, (r0.bottom - q.top) * ky);
            // Donde estaba queda el papel: si no, se ven dos hasta soltar.
            caja(dc, r0, 0.0, if v.oscuro { rgba(0.09, 0.094, 0.106, 1.0) } else { rgba(1.0, 1.0, 1.0, 1.0) });
            unsafe { dc.DrawBitmap(bm, Some(&r), 0.85, D2D1_INTERPOLATION_MODE_LINEAR, Some(&de), None) };
        }
    }
    marco(r, 1.0, 1.6);
    let q = agrandado(r, 4.0 * d);
    let k = 5.0 * d;
    caja(dc, rect(q.right - k, q.bottom - k, q.right + k, q.bottom + k), 2.0 * d, rgba(1.0, 1.0, 1.0, 1.0));
    caja(dc, rect(q.right - k + d, q.bottom - k + d, q.right + k - d, q.bottom + k - d), 2.0 * d, acento);
}

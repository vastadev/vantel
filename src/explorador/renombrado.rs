//! Panel de renombrado masivo (F2 con varios elementos seleccionados): una tarjeta sobre la
//! ventana con el patron, buscar y reemplazar, mayusculas y contador, y la lista de como quedan
//! los nombres al tiro, con los problemas en rojo. Enter aplica, Esc cancela, Ctrl+Z (en la
//! lista) deshace el ultimo renombrado. La logica esta en `masivo.rs`.

use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::masivo::{self, Caso, Fila, Original, Reglas};
use super::*;
use crate::render::{self, rgba};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Elem {
    Campo(usize),
    Caso,
    Exactas,
    Cancelar,
    Aplicar,
    Ayuda,
}

pub(super) struct Panel {
    lista: Vec<Original>,
    reglas: Reglas,
    /// Patron, extension, buscar, reemplazar, inicio del contador.
    campos: [Campo; 5],
    activo: usize,
    filas: Vec<Fila>,
    scroll: f32,
    zonas: Vec<(Elem, D2D_RECT_F)>,
    ayuda: bool,
}

thread_local! {
    static P: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// Ultimo renombrado hecho (para Ctrl+Z).
    static DESHACER: RefCell<Option<Vec<(PathBuf, PathBuf)>>> = const { RefCell::new(None) };
}

fn con_p<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    P.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub(super) fn abierto() -> bool {
    P.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(false))
}

fn recalcular(p: &mut Panel) {
    p.reglas.patron = p.campos[0].texto.clone();
    p.reglas.patron_ext = p.campos[1].texto.clone();
    p.reglas.buscar = p.campos[2].texto.clone();
    p.reglas.reemplazar = p.campos[3].texto.clone();
    p.reglas.inicio = p.campos[4].texto.trim().parse().unwrap_or(1);
    p.filas = masivo::plan(&p.reglas, &p.lista, &|r| r.exists());
}

/// Abre el panel con lo seleccionado (en el orden en que se ve la lista).
pub(super) fn mostrar() {
    let lista = con(|e| {
        let p = e.pest_ref();
        p.vista
            .iter()
            .filter(|i| p.sel.contains(i))
            .filter_map(|i| p.items.get(*i))
            .map(|it| Original { ruta: it.ruta.clone(), es_dir: it.dir, modificado: std::fs::metadata(&it.ruta).and_then(|m| m.modified()).ok() })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if lista.len() < 2 {
        return;
    }
    let reglas = Reglas::default();
    let mut p = Panel {
        lista,
        campos: [Campo::con(&reglas.patron), Campo::con(&reglas.patron_ext), Campo::default(), Campo::default(), Campo::con("1")],
        reglas,
        activo: 0,
        filas: Vec::new(),
        scroll: 0.0,
        zonas: Vec::new(),
        ayuda: false,
    };
    recalcular(&mut p);
    P.with(|m| *m.borrow_mut() = Some(p));
    con(|e| e.cursor_vis = true);
    pintar();
}

pub(super) fn cerrar() {
    P.with(|m| *m.borrow_mut() = None);
    pintar();
}

fn aplicar() {
    let Some(filas) = con_p(|p| p.filas.clone()) else { return };
    if let Some(f) = filas.iter().find(|f| f.problema.is_some()) {
        let n = filas.iter().filter(|f| f.problema.is_some()).count();
        avisar(crate::i18n::fmt("Hay {} nombres con problemas, por ejemplo «{}»: {}", &[&n, &f.nuevo, &f.problema.as_ref().map(|x| x.texto()).unwrap_or_default()]), true);
        return;
    }
    let cambian = filas.iter().filter(|f| f.cambia()).count();
    if cambian == 0 {
        cerrar();
        return;
    }
    let (hechos, error) = masivo::aplicar(&filas);
    let nombres: Vec<String> = hechos.iter().filter_map(|(_, n)| n.file_name().map(|x| x.to_string_lossy().to_string())).collect();
    let n = hechos.len();
    DESHACER.with(|d| *d.borrow_mut() = if hechos.is_empty() { None } else { Some(hechos) });
    P.with(|m| *m.borrow_mut() = None);
    con(|e| e.pest().reseleccionar = nombres);
    cargar_actual(true);
    match error {
        Some(err) => avisar(crate::i18n::fmt("Se renombraron {} y uno falló: {}", &[&n, &err]), true),
        None => avisar(crate::i18n::fmt("{} renombrados · Ctrl+Z para deshacer", &[&n]), false),
    }
}

/// Deshace el ultimo renombrado masivo (Ctrl+Z en la lista). Devuelve false si no habia.
pub(super) fn deshacer() -> bool {
    let Some(hechos) = DESHACER.with(|d| d.borrow_mut().take()) else { return false };
    let nombres: Vec<String> = hechos.iter().filter_map(|(o, _)| o.file_name().map(|x| x.to_string_lossy().to_string())).collect();
    let err = masivo::deshacer(&hechos);
    con(|e| e.pest().reseleccionar = nombres);
    cargar_actual(true);
    match err {
        Some(e) => avisar(crate::i18n::fmt("No se pudo deshacer todo: {}", &[&e]), true),
        None => avisar(crate::i18n::fmt("Renombrado deshecho ({})", &[&hechos.len()]), false),
    }
    true
}

pub(super) fn tecla(vk: VIRTUAL_KEY, ctrl: bool, shift: bool, hwnd: HWND) {
    match vk {
        VK_ESCAPE => {
            cerrar();
            return;
        }
        VK_RETURN => {
            aplicar();
            return;
        }
        VK_TAB => {
            con_p(|p| p.activo = if shift { (p.activo + 4) % 5 } else { (p.activo + 1) % 5 });
        }
        VK_F1 => {
            con_p(|p| p.ayuda = !p.ayuda);
        }
        VK_U if ctrl => {
            con_p(|p| {
                p.reglas.caso = p.reglas.caso.siguiente();
                recalcular(p);
            });
        }
        _ => {
            con_p(|p| {
                let i = p.activo;
                if p.campos[i].tecla(vk, ctrl, shift, hwnd).0 {
                    recalcular(p);
                }
            });
        }
    }
    con(|e| e.cursor_vis = true);
    pintar();
}

pub(super) fn caracter(c: u32) {
    if c < 32 && c != 8 {
        return;
    }
    con_p(|p| {
        let i = p.activo;
        p.campos[i].caracter(c);
        recalcular(p);
    });
    con(|e| e.cursor_vis = true);
    pintar();
}

pub(super) fn rueda(delta: f32) {
    con_p(|p| p.scroll = (p.scroll - delta * 90.0).max(0.0));
    pintar();
}

/// Clic dentro del panel. Un clic fuera de la tarjeta la cierra.
pub(super) fn clic(x: f32, y: f32) {
    let z = con_p(|p| p.zonas.iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(z, _)| *z)).flatten();
    match z {
        Some(Elem::Campo(i)) => {
            con_p(|p| p.activo = i);
        }
        Some(Elem::Caso) => {
            con_p(|p| {
                p.reglas.caso = p.reglas.caso.siguiente();
                recalcular(p);
            });
        }
        Some(Elem::Exactas) => {
            con_p(|p| {
                p.reglas.mayus_exactas = !p.reglas.mayus_exactas;
                recalcular(p);
            });
        }
        Some(Elem::Ayuda) => {
            con_p(|p| p.ayuda = !p.ayuda);
        }
        Some(Elem::Cancelar) => return cerrar(),
        Some(Elem::Aplicar) => return aplicar(),
        None => {
            // Fuera de la tarjeta (la tarjeta es la zona 0).
            return;
        }
    }
    pintar();
}

fn con_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

fn caja(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b);
        }
    }
}

pub(super) fn dibujar(e: &Ex, dc: &ID2D1DeviceContext, tinta: D2D1_COLOR_F, superficie: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    P.with(|m| {
        let Ok(mut g) = m.try_borrow_mut() else { return };
        let Some(p) = g.as_mut() else { return };
        dibujar_panel(e, p, dc, tinta, superficie, acento);
    });
}

fn dibujar_panel(e: &Ex, p: &mut Panel, dc: &ID2D1DeviceContext, tinta: D2D1_COLOR_F, superficie: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    let (wf, hf) = tam(e.hwnd);
    let d = e.dpi;
    let px = |x: f32| x * d;
    let t = |a: f32| con_a(tinta, a);
    let peligro = rgba(0.95, 0.35, 0.30, 1.0);
    let fuente = if e.cfg.barra.fuente.trim().is_empty() { "Segoe UI Variable Text".to_string() } else { e.cfg.barra.fuente.clone() };
    let f = render::text_format(&e.gpu.dwrite, &fuente, px(13.0), false).ok();
    let fp = render::text_format(&e.gpu.dwrite, &fuente, px(11.5), false).ok();
    let ft = render::text_format(&e.gpu.dwrite, &fuente, px(16.0), true).ok();
    let mut zonas = Vec::new();
    // Fondo oscurecido y tarjeta.
    caja(dc, rect(0.0, 0.0, wf, hf), 0.0, rgba(0.0, 0.0, 0.0, 0.45));
    let (cw, ch) = (px(860.0).min(wf - px(48.0)), px(640.0).min(hf - px(48.0)));
    let r = rect((wf - cw) / 2.0, (hf - ch) / 2.0, (wf + cw) / 2.0, (hf + ch) / 2.0);
    caja(dc, rect(r.left, r.top + px(4.0), r.right, r.bottom + px(6.0)), px(12.0), rgba(0.0, 0.0, 0.0, 0.25));
    caja(dc, r, px(12.0), D2D1_COLOR_F { a: 1.0, ..superficie });
    let x0 = r.left + px(24.0);
    let x1 = r.right - px(24.0);
    if let Some(ft) = ft.as_ref() {
        render::draw_text(dc, ft, &crate::i18n::fmt("Renombrar {} elementos", &[&p.lista.len()]), rect(x0, r.top + px(14.0), x1 - px(40.0), r.top + px(48.0)), t(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    let ra = rect(x1 - px(30.0), r.top + px(16.0), x1, r.top + px(46.0));
    caja(dc, ra, px(15.0), t(if p.ayuda { 0.18 } else { 0.08 }));
    if let Some(f) = f.as_ref() {
        render::draw_text(dc, f, "?", ra, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    zonas.push((Elem::Ayuda, ra));

    // Campos: dos columnas.
    let etiquetas = ["Nombre", "Extensión", "Buscar", "Reemplazar por", "Contador desde"];
    let col_w = (x1 - x0 - px(16.0)) / 2.0;
    let alto_c = px(34.0);
    let mut y = r.top + px(58.0);
    for fila in 0..3 {
        for col in 0..2 {
            let i = fila * 2 + col;
            if i >= 5 {
                break;
            }
            let xc = x0 + col as f32 * (col_w + px(16.0));
            if let Some(fp) = fp.as_ref() {
                render::draw_text(dc, fp, crate::i18n::tr(etiquetas[i]), rect(xc, y, xc + col_w, y + px(18.0)), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let ancho = if i == 4 { px(120.0) } else { col_w };
            let rc = rect(xc, y + px(20.0), xc + ancho, y + px(20.0) + alto_c);
            let activo = p.activo == i;
            caja(dc, rc, px(6.0), t(if activo { 0.12 } else { 0.06 }));
            if activo {
                caja(dc, rect(rc.left + px(6.0), rc.bottom - px(2.0), rc.right - px(6.0), rc.bottom), px(1.0), acento);
            }
            campo(e, dc, &f, &p.campos[i], rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), tinta, acento, activo);
            zonas.push((Elem::Campo(i), rc));
        }
        y += px(62.0);
    }
    // Junto al contador: mayusculas y coincidencia exacta.
    let yb = y - px(62.0) + px(20.0);
    let mut xb = x0 + col_w + px(16.0);
    for (el, texto, on) in [(Elem::Caso, format!("{}: {}", crate::i18n::tr("Mayúsculas"), crate::i18n::tr(p.reglas.caso.nombre())), p.reglas.caso != Caso::Igual), (Elem::Exactas, crate::i18n::tr("Buscar distingue mayúsculas").to_string(), p.reglas.mayus_exactas)] {
        let w = f.as_ref().map(|f| render::medir(&e.gpu.dwrite, f, &texto)).unwrap_or(100.0) + px(24.0);
        let rb = rect(xb, yb, xb + w, yb + alto_c);
        caja(dc, rb, px(6.0), if on { con_a(acento, 0.3) } else { t(0.07) });
        if let Some(f) = f.as_ref() {
            render::draw_text(dc, f, &texto, rb, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        zonas.push((el, rb));
        xb = rb.right + px(8.0);
    }

    // Lista: antes -> despues.
    let lt = y + px(4.0);
    let lb = r.bottom - px(70.0);
    let lista = rect(x0, lt, x1, lb);
    caja(dc, lista, px(8.0), t(0.04));
    let fila_h = px(28.0);
    let max = (p.filas.len() as f32 * fila_h - (lb - lt) + px(8.0)).max(0.0);
    p.scroll = p.scroll.min(max);
    unsafe {
        dc.PushAxisAlignedClip(&lista, D2D1_ANTIALIAS_MODE_ALIASED);
    }
    if p.ayuda {
        let lineas = [
            "[N] nombre sin extensión   ·   [N1-4] letras 1 a 4   ·   [N-3] las 3 últimas",
            "[E] extensión   ·   [P] carpeta que lo contiene",
            "[C] contador   ·   [C:3] con 3 dígitos (001, 002…)",
            "[A] [M] [D] año, mes y día de modificación   ·   [h] [m] hora y minutos",
            "Buscar acepta * (cualquier cosa) y ? (una letra). Ctrl+U cambia las mayúsculas.",
            "Enter renombra · Esc cancela · Ctrl+Z en la lista deshace el último renombrado.",
        ];
        for (k, l) in lineas.iter().enumerate() {
            if let Some(f) = f.as_ref() {
                render::draw_text(dc, f, crate::i18n::tr(l), rect(x0 + px(14.0), lt + px(10.0) + k as f32 * px(28.0), x1 - px(10.0), lt + px(38.0) + k as f32 * px(28.0)), t(0.8), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
    } else {
        let medio = x0 + (x1 - x0) * 0.46;
        let primera = (p.scroll / fila_h) as usize;
        for (k, fl) in p.filas.iter().enumerate().skip(primera) {
            let yf = lt + px(4.0) + k as f32 * fila_h - p.scroll;
            if yf > lb {
                break;
            }
            let viejo = fl.ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let (Some(f), Some(fp)) = (f.as_ref(), fp.as_ref()) {
                render::draw_text(dc, f, &viejo, rect(x0 + px(14.0), yf, medio - px(28.0), yf + fila_h), t(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                render::draw_text(dc, f, "→", rect(medio - px(26.0), yf, medio - px(4.0), yf + fila_h), t(0.35), DWRITE_TEXT_ALIGNMENT_CENTER);
                let col = if fl.problema.is_some() {
                    peligro
                } else if fl.cambia() {
                    t(0.95)
                } else {
                    t(0.45)
                };
                let fin_nombre = if fl.problema.is_some() { x1 - px(190.0) } else { x1 - px(10.0) };
                render::draw_text(dc, f, &fl.nuevo, rect(medio, yf, fin_nombre, yf + fila_h), col, DWRITE_TEXT_ALIGNMENT_LEADING);
                if let Some(pr) = &fl.problema {
                    render::draw_text(dc, fp, &pr.texto(), rect(x1 - px(186.0), yf, x1 - px(12.0), yf + fila_h), peligro, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }
    }
    unsafe {
        dc.PopAxisAlignedClip();
    }

    // Pie: resumen y botones.
    let problemas = p.filas.iter().filter(|f| f.problema.is_some()).count();
    let cambian = p.filas.iter().filter(|f| f.cambia()).count();
    if let Some(f) = f.as_ref() {
        let s = if problemas > 0 { crate::i18n::fmt("{} con problemas", &[&problemas]) } else { crate::i18n::fmt("{} de {} cambian de nombre", &[&cambian, &p.filas.len()]) };
        render::draw_text(dc, f, &s, rect(x0, r.bottom - px(56.0), x1 - px(260.0), r.bottom - px(20.0)), if problemas > 0 { peligro } else { t(0.6) }, DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    let rb2 = rect(x1 - px(130.0), r.bottom - px(56.0), x1, r.bottom - px(20.0));
    let rb1 = rect(rb2.left - px(118.0), rb2.top, rb2.left - px(10.0), rb2.bottom);
    caja(dc, rb1, px(6.0), t(0.08));
    let puede = problemas == 0 && cambian > 0;
    caja(dc, rb2, px(6.0), if puede { acento } else { t(0.08) });
    if let Some(f) = f.as_ref() {
        render::draw_text(dc, f, crate::i18n::tr("Cancelar"), rb1, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        render::draw_text(dc, f, crate::i18n::tr("Renombrar"), rb2, if puede { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.4) }, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    zonas.push((Elem::Cancelar, rb1));
    zonas.push((Elem::Aplicar, rb2));
    p.zonas = zonas;
}

#[allow(clippy::too_many_arguments)]
fn campo(e: &Ex, dc: &ID2D1DeviceContext, f: &Option<IDWriteTextFormat>, c: &Campo, r: D2D_RECT_F, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F, activo: bool) {
    let Some(f) = f.as_ref() else { return };
    let px = |x: f32| x * e.dpi;
    let x0 = r.left + px(6.0);
    let medir = |s: &str| render::medir(&e.gpu.dwrite, f, s);
    let ancho = r.right - r.left - px(12.0);
    let xc = medir(&c.antes_cursor());
    let corr = if activo { (xc - ancho).max(0.0) } else { 0.0 };
    unsafe {
        dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if activo {
            if let Some((a, b)) = c.seleccion() {
                let (xa, xb) = (medir(&c.hasta(a)), medir(&c.hasta(b)));
                caja(dc, rect(x0 + xa - corr, r.top + px(7.0), x0 + xb - corr, r.bottom - px(7.0)), 0.0, con_a(acento, 0.35));
            }
        }
        render::draw_text(dc, f, &c.texto, rect(x0 - corr, r.top, r.right + corr + px(400.0), r.bottom), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        if activo && e.cursor_vis {
            let x = x0 + xc - corr;
            caja(dc, rect(x, r.top + px(8.0), x + px(1.2), r.bottom - px(8.0)), 0.0, tinta);
        }
        dc.PopAxisAlignedClip();
    }
}

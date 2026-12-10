//! Todo lo que se pinta en la ventana del explorador: pestanas, barra de navegacion, panel
//! lateral, uno o dos paneles de archivos (lista o cuadricula) y la barra de estado.
//! Cada cosa que se puede tocar se anota en `Ex::zonas` para que el mouse la encuentre.

use std::path::Path;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::IsZoomed;

use super::*;
use crate::render::{self, rgba};

fn formato(e: &Ex, fuente: &str, tam: f32, negrita: bool, centrado: bool) -> Option<IDWriteTextFormat> {
    let f = render::text_format(&e.gpu.dwrite, fuente, tam * e.dpi, negrita).ok()?;
    unsafe {
        let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        if let Ok(signo) = e.gpu.dwrite.CreateEllipsisTrimmingSign(&f) {
            let _ = f.SetTrimming(&trim, &signo);
        }
        if centrado {
            // Nombres bajo los iconos: hasta dos lineas, centradas.
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
    }
    Some(f)
}

struct Colores {
    tinta: D2D1_COLOR_F,
    superficie: D2D1_COLOR_F,
    lateral: D2D1_COLOR_F,
    acento: D2D1_COLOR_F,
    peligro: D2D1_COLOR_F,
}

fn colores(e: &Ex) -> Colores {
    let tm = crate::tema::por_id(&e.cfg.barra.estilo);
    let acento = tm.acento;
    if tm.claro {
        Colores { tinta: rgba(0.09, 0.10, 0.11, 1.0), superficie: rgba(0.985, 0.985, 0.99, 0.92), lateral: rgba(1.0, 1.0, 1.0, 0.35), acento, peligro: rgba(0.78, 0.16, 0.12, 1.0) }
    } else {
        Colores { tinta: rgba(0.95, 0.96, 0.97, 1.0), superficie: rgba(0.115, 0.125, 0.13, 0.92), lateral: rgba(0.0, 0.0, 0.0, 0.18), acento, peligro: rgba(1.0, 0.45, 0.38, 1.0) }
    }
}

fn con_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

/// Formatos de texto de un cuadro.
struct Fuentes {
    tab: Option<IDWriteTextFormat>,
    txt: Option<IDWriteTextFormat>,
    peq: Option<IDWriteTextFormat>,
    tit: Option<IDWriteTextFormat>,
    ruta: Option<IDWriteTextFormat>,
    celda: Option<IDWriteTextFormat>,
    sim: Option<IDWriteTextFormat>,
    sim_g: Option<IDWriteTextFormat>,
    sim_p: Option<IDWriteTextFormat>,
}

fn caja(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b);
        }
    }
}

fn borde(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F, grosor: f32) {
    unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b, grosor, None);
        }
    }
}

fn color_etiqueta(i: usize) -> D2D1_COLOR_F {
    let c = super::biblioteca::COLORES.get(i).map(|x| x.1).unwrap_or(0x888888);
    rgba(((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0, 1.0)
}

fn simbolo(dc: &ID2D1DeviceContext, f: &Option<IDWriteTextFormat>, ch: char, r: D2D_RECT_F, col: D2D1_COLOR_F) {
    if let Some(f) = f.as_ref() {
        render::draw_text(dc, f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

/// Clave del icono de un elemento en la cache (miniatura en la cuadricula, icono chico en la lista).
fn clave(it: &Item, grande: bool) -> String {
    if grande {
        format!("m:{}", it.ruta.display())
    } else {
        datos::clave_icono(it)
    }
}

/// Primer y ultimo indice visible de un panel.
fn visibles(e: &Ex, lado: usize) -> (usize, usize) {
    let a = area_lista(e, lado);
    let p = e.panel(lado);
    let linea = alto_linea(e);
    let cols = columnas(e, lado);
    let desde = ((p.scroll / linea).floor().max(0.0) as usize) * cols;
    let hasta = ((((p.scroll + a.bottom - a.top) / linea).ceil() as usize + 1) * cols).min(p.vista.len());
    (desde.min(hasta), hasta)
}

pub(super) fn dibujar(e: &mut Ex) {
    let (wf, hf) = tam(e.hwnd);
    if e.surface.is_none() {
        e.surface = Surface::new(&e.gpu, e.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = e.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = e.dpi;
    let px = |v: f32| v * d;
    let paneles = if e.derecha.is_some() { 2 } else { 1 };
    let grande = e.iconos_grandes();

    // Avance del desplazamiento suave de cada panel.
    let mut sigue = false;
    for lado in 0..paneles {
        let p = e.panel_mut(lado);
        let falta = p.scroll_obj - p.scroll;
        if falta.abs() > 0.5 {
            p.scroll += falta * 0.35;
            sigue = true;
        } else {
            p.scroll = p.scroll_obj;
        }
    }

    // Iconos que faltan de lo visible (unos pocos por cuadro; las miniaturas cuestan mas).
    let mut faltan: Vec<(String, std::path::PathBuf, Item)> = Vec::new();
    for lado in 0..paneles {
        let (desde, hasta) = visibles(e, lado);
        let p = e.panel(lado);
        for k in desde..hasta {
            let it = &p.items[p.vista[k]];
            let c = clave(it, grande);
            if !e.iconos.contains_key(&c) && !faltan.iter().any(|f| f.0 == c) {
                faltan.push((c, it.ruta.clone(), it.clone()));
            }
        }
    }
    let tope = if grande { 6 } else { 16 };
    if faltan.len() > tope {
        sigue = true;
    }
    for (c, ruta, it) in faltan.into_iter().take(tope) {
        let bm = if grande {
            datos::miniatura(&dc, &ruta, 128).map(|(bm, util)| {
                e.recortes.insert(c.clone(), util);
                bm
            })
        } else {
            datos::icono(&dc, &c, &it.ruta, false)
        };
        e.iconos.insert(c, bm);
    }

    let c = colores(e);
    let fuente = if e.cfg.barra.fuente.trim().is_empty() { "Segoe UI Variable Text".to_string() } else { e.cfg.barra.fuente.clone() };
    let fs = Fuentes {
        tab: formato(e, &fuente, 12.5, false, false),
        txt: formato(e, &fuente, 13.0, false, false),
        peq: formato(e, &fuente, 11.5, false, false),
        tit: formato(e, &fuente, 11.5, true, false),
        ruta: formato(e, &fuente, 13.5, false, false),
        celda: formato(e, &fuente, 12.0, false, true),
        sim: render::text_format(&e.gpu.dwrite, SIMBOLOS, px(12.0), false).ok(),
        sim_g: render::text_format(&e.gpu.dwrite, SIMBOLOS, px(15.0), false).ok(),
        sim_p: render::text_format(&e.gpu.dwrite, SIMBOLOS, px(9.0), false).ok(),
    };
    let mut zonas: Vec<(Zona, D2D_RECT_F)> = Vec::new();

    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        pestanas(e, &dc, &fs, &c, &mut zonas, wf);
        navegacion(e, &dc, &fs, &c, &mut zonas, wf, hf);
        lateral(e, &dc, &fs, &c, &mut zonas);
        for lado in 0..paneles {
            panel(e, &dc, &fs, &c, &mut zonas, lado);
        }
        if paneles == 2 {
            // Division entre paneles.
            let a = area_panel(e, 0);
            caja(&dc, rect(a.right + px(DIVISION) / 2.0 - px(0.5), a.top + px(8.0), a.right + px(DIVISION) / 2.0 + px(0.5), a.bottom - px(8.0)), 0.0, con_a(c.tinta, 0.10));
        }
        estado(e, &dc, &fs, &c, wf, hf);
    }
    // La vista previa va encima de todo (necesita `e` mutable para guardar la miniatura).
    super::vista::dibujar(e, &dc, c.tinta, c.superficie, c.acento);
    super::renombrado::dibujar(e, &dc, c.tinta, c.superficie, c.acento);
    unsafe {
        let _ = dc.EndDraw(None, None);
    }
    if let Some(s) = e.surface.as_ref() {
        let _ = s.present();
    }
    e.zonas = zonas;
    // Iconos del panel lateral y de las pestanas (una sola vez).
    if !e.iconos.contains_key("<lateral>") {
        e.iconos.insert("<lateral>".into(), None);
        let lugares: Vec<std::path::PathBuf> = e.favoritos.iter().chain(e.unidades.iter()).map(|l| l.ruta.clone()).collect();
        for r in lugares {
            let bm = datos::icono(&dc, &r.display().to_string(), &r, false);
            e.iconos.insert(format!("lugar:{}", r.display()), bm);
        }
        sigue = true;
    }
    if !e.iconos.contains_key("<carpeta>") {
        let bm = datos::icono(&dc, "<carpeta>", Path::new("x"), false);
        e.iconos.insert("<carpeta>".into(), bm);
        sigue = true;
    }
    if sigue {
        animar_con(e.hwnd);
    }
}

unsafe fn pestanas(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let hover = &e.hover;
    let max = IsZoomed(e.hwnd).as_bool();
    let bw = px(BOTON_VENTANA);
    let botones = [(Zona::Cerrar, g::CERRAR), (Zona::Max, if max { g::RESTAURAR } else { g::MAX }), (Zona::Min, g::MIN)];
    for (k, (z, ch)) in botones.iter().enumerate() {
        let r = rect(wf - bw * (k as f32 + 1.0), 0.0, wf - bw * k as f32, px(TITULO) - px(6.0));
        if hover.as_ref() == Some(z) {
            let col = if *z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, 1.0) } else { t(0.08) };
            caja(dc, r, 0.0, col);
        }
        let tinta = if *z == Zona::Cerrar && hover.as_ref() == Some(z) { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.85) };
        simbolo(dc, &fs.sim, *ch, r, tinta);
        zonas.push((z.clone(), r));
    }
    let x0 = px(8.0);
    let disp = wf - bw * 3.0 - x0 - px(56.0);
    let ancho_tab = (disp / e.pestanas.len() as f32).clamp(px(90.0), px(240.0));
    let mut x = x0;
    for (i, p) in e.pestanas.iter().enumerate() {
        let r = rect(x, px(8.0), x + ancho_tab - px(2.0), px(TITULO));
        let es = i == e.activa;
        let sobre = *hover == Some(Zona::Tab(i)) || *hover == Some(Zona::TabCerrar(i));
        if es {
            // La pestana activa se funde con la barra de abajo.
            caja(dc, rect(r.left, r.top, r.right, r.bottom + px(10.0)), px(8.0), c.superficie);
        } else if sobre || e.soltar_en == Some(Zona::Tab(i)) {
            caja(dc, rect(r.left, r.top + px(2.0), r.right, r.bottom - px(4.0)), px(8.0), t(0.07));
        }
        if e.soltar_en == Some(Zona::Tab(i)) {
            borde(dc, rect(r.left + px(1.0), r.top + px(3.0), r.right - px(1.0), r.bottom - px(4.0)), px(8.0), c.acento, px(1.5));
        }
        let iq = rect(r.left + px(12.0), r.top + px(8.0), r.left + px(28.0), r.top + px(24.0));
        if let Some(bm) = e.iconos.get("<carpeta>").cloned().flatten() {
            dc.DrawBitmap(&bm, Some(&iq), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
        if let Some(f) = fs.tab.as_ref() {
            let nombre = datos::nombre_de(p.ruta());
            let txt = if p.cargando && p.items.is_empty() { format!("{nombre} …") } else { nombre };
            render::draw_text(dc, f, &txt, rect(r.left + px(34.0), r.top, r.right - px(30.0), r.bottom - px(2.0)), t(if es { 0.95 } else { 0.7 }), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let rx = rect(r.right - px(28.0), r.top + px(7.0), r.right - px(8.0), r.top + px(27.0));
        if es || sobre {
            if *hover == Some(Zona::TabCerrar(i)) {
                caja(dc, rx, px(4.0), t(0.12));
            }
            simbolo(dc, &fs.sim_p, g::CERRAR, rx, t(0.75));
        }
        zonas.push((Zona::TabCerrar(i), rx));
        zonas.push((Zona::Tab(i), r));
        x += ancho_tab;
    }
    let rn = rect(x + px(4.0), px(11.0), x + px(36.0), px(TITULO) - px(5.0));
    if *hover == Some(Zona::TabNueva) {
        caja(dc, rn, px(6.0), t(0.08));
    }
    simbolo(dc, &fs.sim, g::MAS, rn, t(0.8));
    zonas.push((Zona::TabNueva, rn));
}

unsafe fn navegacion(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32, hf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let hover = &e.hover;
    let yb = px(TITULO);
    caja(dc, rect(0.0, yb, wf, hf), 0.0, c.superficie);
    let p = e.pest_ref();
    let botones = [(Zona::Atras, g::ATRAS, p.pos > 0), (Zona::Adelante, g::ADELANTE, p.pos + 1 < p.historia.len()), (Zona::Arriba, g::ARRIBA, p.ruta().parent().is_some()), (Zona::Recargar, g::RECARGAR, true)];
    let mut bx = px(10.0);
    for (z, ch, activo) in botones.iter() {
        let r = rect(bx, yb + px(8.0), bx + px(36.0), yb + px(BARRA) - px(8.0));
        if *activo && hover.as_ref() == Some(z) {
            caja(dc, r, px(6.0), t(0.08));
        }
        simbolo(dc, &fs.sim_g, *ch, r, t(if *activo { 0.85 } else { 0.28 }));
        zonas.push((z.clone(), r));
        bx += px(38.0);
    }
    // A la derecha: buscador, y antes los botones de vista y doble panel.
    let ancho_busca = (wf * 0.20).clamp(px(180.0), px(300.0));
    let rb = rect(wf - ancho_busca - px(12.0), yb + px(8.0), wf - px(12.0), yb + px(BARRA) - px(8.0));
    let mut ox = rb.left - px(8.0);
    for (z, ch, activo) in [(Zona::Doble, g::DOBLE, e.derecha.is_some()), (Zona::Vista, if e.iconos_grandes() { g::LISTA } else { g::CUADRICULA }, false)] {
        let r = rect(ox - px(36.0), rb.top, ox, rb.bottom);
        if activo {
            caja(dc, r, px(6.0), con_a(c.acento, 0.22));
        } else if hover.as_ref() == Some(&z) {
            caja(dc, r, px(6.0), t(0.08));
        }
        simbolo(dc, &fs.sim_g, ch, r, t(0.85));
        zonas.push((z, r));
        ox -= px(38.0);
    }
    // Ruta por segmentos (clic en un segmento va ahi; clic en el espacio libre permite escribir).
    let rr = rect(bx + px(8.0), yb + px(8.0), ox - px(4.0), yb + px(BARRA) - px(8.0));
    caja(dc, rr, px(6.0), t(if e.foco == Foco::Ruta { 0.10 } else { 0.06 }));
    if e.foco == Foco::Ruta {
        campo(dc, e, &fs.ruta, rr, c.tinta, c.acento);
    } else if let Some(f) = fs.ruta.as_ref() {
        zonas.push((Zona::Ruta, rr));
        let segs = datos::segmentos(p.ruta());
        // Si no caben, se muestran los ultimos.
        let medidas: Vec<f32> = segs.iter().map(|(s, _)| render::medir(&e.gpu.dwrite, f, s) + px(16.0)).collect();
        let flecha = px(18.0);
        let disponible = rr.right - rr.left - px(16.0);
        let mut desde = 0;
        while desde + 1 < segs.len() && medidas[desde..].iter().sum::<f32>() + flecha * (segs.len() - desde) as f32 > disponible {
            desde += 1;
        }
        let mut sx = rr.left + px(6.0);
        if desde > 0 {
            render::draw_text(dc, f, "…", rect(sx, rr.top, sx + px(16.0), rr.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
            sx += px(18.0);
        }
        for k in desde..segs.len() {
            let (s, ruta) = &segs[k];
            let r = rect(sx, rr.top + px(3.0), (sx + medidas[k]).min(rr.right - px(4.0)), rr.bottom - px(3.0));
            let z = Zona::Segmento(ruta.clone());
            if hover.as_ref() == Some(&z) || e.soltar_en.as_ref() == Some(&z) {
                caja(dc, r, px(4.0), t(0.10));
            }
            if e.soltar_en.as_ref() == Some(&z) {
                borde(dc, r, px(4.0), c.acento, px(1.5));
            }
            render::draw_text(dc, f, s, r, t(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((z, r));
            sx = r.right;
            if k + 1 < segs.len() {
                simbolo(dc, &fs.sim, g::CHEVRON, rect(sx, rr.top, sx + flecha, rr.bottom), t(0.45));
                sx += flecha;
            }
        }
    }
    caja(dc, rb, px(6.0), t(if e.foco == Foco::Buscar { 0.10 } else { 0.06 }));
    simbolo(dc, &fs.sim, g::BUSCAR, rect(rb.left + px(6.0), rb.top, rb.left + px(30.0), rb.bottom), t(0.55));
    let rbt = rect(rb.left + px(32.0), rb.top, rb.right - px(8.0), rb.bottom);
    if e.foco == Foco::Buscar {
        campo(dc, e, &fs.txt, rbt, c.tinta, c.acento);
    } else if let Some(f) = fs.txt.as_ref() {
        let (txt, a) = if p.filtro.is_empty() { (crate::i18n::fmt("Buscar en {}", &[&datos::nombre_de(p.ruta())]), 0.45) } else { (p.filtro.clone(), 0.9) };
        render::draw_text(dc, f, &txt, rbt, t(a), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    zonas.push((Zona::Buscar, rb));
    caja(dc, rect(0.0, yb + px(BARRA) - px(1.0), wf, yb + px(BARRA)), 0.0, t(0.08));
}

unsafe fn lateral(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let (_, hf) = tam(e.hwnd);
    let yl = px(TITULO + BARRA);
    caja(dc, rect(0.0, yl, px(LATERAL), hf), 0.0, c.lateral);
    let mut ly = yl + px(10.0);
    let actual = e.pest_ref().ruta().to_path_buf();
    let titulo = |s: &str, y: f32| {
        if let Some(f) = fs.tit.as_ref() {
            render::draw_text(dc, f, s, rect(px(18.0), y, px(LATERAL) - px(10.0), y + px(22.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    };
    let fila = |zonas: &mut Vec<(Zona, D2D_RECT_F)>, l: &Lugar, y: f32, ch: char| -> f32 {
        let icono = e.iconos.get(&format!("lugar:{}", l.ruta.display())).cloned().flatten();
        let alto = if l.uso.is_some() { px(46.0) } else { px(32.0) };
        let r = rect(px(8.0), y, px(LATERAL) - px(8.0), y + alto);
        let z = Zona::Lugar(l.ruta.clone());
        if l.ruta == actual {
            caja(dc, r, px(6.0), con_a(c.acento, 0.22));
            caja(dc, rect(r.left, r.top + px(8.0), r.left + px(3.0), r.bottom - px(8.0)), px(1.5), c.acento);
        } else if e.hover.as_ref() == Some(&z) || e.soltar_en.as_ref() == Some(&z) {
            caja(dc, r, px(6.0), t(0.07));
        }
        if e.soltar_en.as_ref() == Some(&z) {
            borde(dc, r, px(6.0), c.acento, px(1.5));
        }
        let iq = rect(r.left + px(12.0), r.top + px(8.0), r.left + px(28.0), r.top + px(24.0));
        match icono {
            Some(bm) => dc.DrawBitmap(&bm, Some(&iq), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
            None => simbolo(dc, &fs.sim, ch, iq, t(0.8)),
        }
        if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, &l.nombre, rect(r.left + px(38.0), r.top + px(2.0), r.right - px(6.0), r.top + px(30.0)), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if let Some(u) = l.uso {
            let bar = rect(r.left + px(38.0), r.top + px(31.0), r.right - px(10.0), r.top + px(35.0));
            caja(dc, bar, px(2.0), t(0.12));
            let col = if u > 0.9 { c.peligro } else { c.acento };
            caja(dc, rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * u.clamp(0.0, 1.0), bar.bottom), px(2.0), col);
        }
        zonas.push((z, r));
        alto + px(2.0)
    };
    titulo(crate::i18n::tr("Inicio"), ly);
    ly += px(24.0);
    let casa = Lugar { nombre: crate::i18n::tr("Carpeta personal").into(), ruta: datos::inicio(), detalle: String::new(), uso: None };
    ly += fila(zonas, &casa, ly, g::CASA);
    for l in &e.favoritos {
        ly += fila(zonas, l, ly, g::CASA);
    }
    for l in &e.fijados {
        ly += fila(zonas, l, ly, g::FIJADO);
    }
    ly += px(10.0);
    titulo(crate::i18n::tr("Accesos"), ly);
    ly += px(24.0);
    for (r, ch) in [(super::vistas::recientes(), g::RELOJ), (super::vistas::frecuentes(), g::ESTRELLA)] {
        let l = Lugar { nombre: datos::nombre_de(&r), ruta: r, detalle: String::new(), uso: None };
        ly += fila(zonas, &l, ly, ch);
    }
    // Etiquetas en uso, cada una con su punto de color.
    let mut en_uso: Vec<u8> = e.etiquetas.values().flatten().copied().collect();
    en_uso.sort();
    en_uso.dedup();
    if !en_uso.is_empty() {
        ly += px(10.0);
        titulo(crate::i18n::tr("Etiquetas"), ly);
        ly += px(24.0);
        for i in en_uso {
            let i = i as usize;
            if i >= super::biblioteca::COLORES.len() {
                continue;
            }
            let r = super::vistas::etiqueta(i);
            let nombre = e.nombres_etiquetas.get(i).cloned().unwrap_or_default();
            let l = Lugar { nombre, ruta: r, detalle: String::new(), uso: None };
            let alto = fila(zonas, &l, ly, ' ');
            let (cx, cy) = (px(8.0) + px(20.0), ly + px(16.0));
            caja(dc, rect(cx - px(5.0), cy - px(5.0), cx + px(5.0), cy + px(5.0)), px(5.0), color_etiqueta(i));
            ly += alto;
        }
    }
    ly += px(10.0);
    titulo(crate::i18n::tr("Este equipo"), ly);
    ly += px(24.0);
    for l in &e.unidades {
        ly += fila(zonas, l, ly, g::DISCO);
    }
    ly += px(6.0);
    let rp = rect(px(8.0), ly, px(LATERAL) - px(8.0), ly + px(32.0));
    if e.hover == Some(Zona::Papelera) || e.soltar_en == Some(Zona::Papelera) {
        caja(dc, rp, px(6.0), t(0.07));
    }
    if e.soltar_en == Some(Zona::Papelera) {
        borde(dc, rp, px(6.0), c.peligro, px(1.5));
    }
    simbolo(dc, &fs.sim, g::PAPELERA, rect(rp.left + px(12.0), rp.top + px(8.0), rp.left + px(28.0), rp.top + px(24.0)), t(0.8));
    if let Some(f) = fs.txt.as_ref() {
        render::draw_text(dc, f, crate::i18n::tr("Papelera"), rect(rp.left + px(38.0), rp.top, rp.right, rp.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    zonas.push((Zona::Papelera, rp));
}

/// Un panel de archivos: cabecera de columnas y la lista o la cuadricula.
unsafe fn panel(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, lado: usize) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let hover = &e.hover;
    let ap = area_panel(e, lado);
    let lista_r = area_lista(e, lado);
    let p = e.panel(lado);
    let doble = e.derecha.is_some();
    let activo = !doble || e.lado == lado;
    let grande = e.iconos_grandes();

    // En el doble panel, el que tiene el foco lleva una linea de acento arriba.
    if doble && activo {
        caja(dc, rect(ap.left + px(10.0), ap.top + px(1.0), ap.right - px(10.0), ap.top + px(3.0)), px(1.0), c.acento);
    }
    if doble {
        // Cada panel muestra su carpeta en la cabecera (la ruta de arriba es la del que tiene el foco).
        if let Some(f) = fs.tit.as_ref() {
            let nombre = datos::nombre_de(p.ruta());
            render::draw_text(dc, f, &nombre, rect(ap.left + px(14.0), ap.top, ap.right - px(14.0), ap.top + px(CABECERA)), t(if activo { 0.85 } else { 0.5 }), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    // ---- Cabecera de columnas (se esconden las que no caben) ----
    let ancho = ap.right - ap.left;
    let x_tam = ap.right - px(COL_TAM) - px(16.0);
    let con_tipo = !grande && ancho > px(640.0);
    let con_fecha = !grande && ancho > px(470.0);
    let x_tipo = if con_tipo { x_tam - px(COL_TIPO) } else { x_tam };
    let x_fecha = if con_fecha { x_tipo - px(COL_FECHA) } else { x_tipo };
    let mut cols = vec![(Columna::Nombre, crate::i18n::tr("Nombre"), ap.left + px(14.0), if grande { ap.left + px(150.0) } else { x_fecha })];
    if grande {
        // En la cuadricula la cabecera solo ofrece el orden.
        cols.push((Columna::Fecha, crate::i18n::tr("Fecha"), ap.left + px(150.0), ap.left + px(250.0)));
        cols.push((Columna::Tipo, crate::i18n::tr("Tipo"), ap.left + px(250.0), ap.left + px(330.0)));
        cols.push((Columna::Tam, crate::i18n::tr("Tamaño"), ap.left + px(330.0), ap.left + px(430.0)));
    } else {
        if con_fecha {
            cols.push((Columna::Fecha, crate::i18n::tr("Fecha de modificación"), x_fecha, x_tipo));
        }
        if con_tipo {
            cols.push((Columna::Tipo, crate::i18n::tr("Tipo"), x_tipo, x_tam));
        }
        cols.push((Columna::Tam, crate::i18n::tr("Tamaño"), x_tam, ap.right - px(16.0)));
    }
    let yc = ap.top;
    for (col, nombre, a, b) in cols.iter() {
        if doble && *b > ap.right - px(120.0) && grande {
            continue;
        }
        let r = rect(*a, yc, *b, yc + px(CABECERA));
        let z = Zona::Columna(lado, *col);
        if hover.as_ref() == Some(&z) {
            caja(dc, rect(r.left - px(6.0), r.top + px(3.0), r.right - px(4.0), r.bottom - px(3.0)), px(4.0), t(0.06));
        }
        if let Some(f) = fs.peq.as_ref() {
            render::draw_text(dc, f, nombre, rect(r.left, r.top, r.right - px(22.0), r.bottom), t(if e.col == *col { 0.85 } else { 0.62 }), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if e.col == *col {
            simbolo(dc, &fs.sim, if e.asc { g::FLECHA_ARRIBA } else { g::FLECHA_ABAJO }, rect(r.right - px(24.0), r.top, r.right - px(8.0), r.bottom), c.acento);
        }
        zonas.push((z, r));
    }
    caja(dc, rect(ap.left, yc + px(CABECERA) - px(1.0), ap.right, yc + px(CABECERA)), 0.0, t(0.07));

    // ---- Elementos (solo los visibles) ----
    dc.PushAxisAlignedClip(&lista_r, D2D1_ANTIALIAS_MODE_ALIASED);
    zonas.push((Zona::Lista(lado), lista_r));
    let (desde, hasta) = visibles(e, lado);
    let renombrando = if let Foco::Renombrar(r) = &e.foco { Some(r.clone()) } else { None };
    let fila_h = alto_fila(e);
    for k in desde..hasta {
        let i = p.vista[k];
        let it = &p.items[i];
        let r = celda(e, lado, k);
        let sel = p.sel.contains(&i);
        let z = Zona::Fila(lado, k);
        let destino = e.soltar_en.as_ref() == Some(&z);
        if sel {
            caja(dc, r, px(5.0), con_a(c.acento, if activo { 0.26 } else { 0.14 }));
        } else if hover.as_ref() == Some(&z) || destino {
            caja(dc, r, px(5.0), t(0.06));
        }
        if destino {
            borde(dc, r, px(5.0), c.acento, px(1.5));
        } else if p.foco == Some(k) && e.foco == Foco::Lista && activo {
            borde(dc, r, px(5.0), con_a(c.acento, 0.7), px(1.0));
        }
        let a = if it.oculto || it.sistema { 0.55 } else { 1.0 };
        let nombre = if !it.dir && !e.cfg.explorador.extensiones && !it.ext.is_empty() { it.nombre[..it.nombre.len() - it.ext.len() - 1].to_string() } else { it.nombre.clone() };
        let clave_ic = clave(it, grande);
        if grande {
            // Miniatura centrada y nombre debajo (hasta dos lineas).
            let lado_m = px(MINIATURA);
            let cx = (r.left + r.right) / 2.0;
            let caja_m = rect(cx - lado_m / 2.0, r.top + px(8.0), cx + lado_m / 2.0, r.top + px(8.0) + lado_m);
            if let Some(bm) = e.iconos.get(&clave_ic).cloned().flatten() {
                let util = e.recortes.get(&clave_ic).copied().unwrap_or_else(|| {
                    let s = bm.GetSize();
                    rect(0.0, 0.0, s.width, s.height)
                });
                let (w0, h0) = (util.right - util.left, util.bottom - util.top);
                let k_ = (lado_m / w0.max(1.0)).min(lado_m / h0.max(1.0));
                let (w1, h1) = (w0 * k_, h0 * k_);
                let dst = rect(cx - w1 / 2.0, caja_m.bottom - h1, cx + w1 / 2.0, caja_m.bottom);
                dc.DrawBitmap(&bm, Some(&dst), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&util), None);
            }
            let rn = rect(r.left + px(4.0), caja_m.bottom + px(6.0), r.right - px(4.0), r.bottom - px(2.0));
            if renombrando.as_ref() == Some(&it.ruta) {
                let rc = rect(r.left - px(10.0), rn.top, r.right + px(10.0), rn.top + px(28.0));
                caja(dc, rc, px(4.0), c.superficie);
                borde(dc, rc, px(4.0), c.acento, px(1.5));
                campo(dc, e, &fs.txt, rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), c.tinta, c.acento);
            } else if let Some(f) = fs.celda.as_ref() {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                render::draw_text(dc, f, &nombre, rn, t(0.95 * a), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        } else {
            let y = r.top - px(1.0);
            let ic = px(18.0);
            let iq = rect(ap.left + px(16.0), y + (fila_h - ic) / 2.0, ap.left + px(16.0) + ic, y + (fila_h + ic) / 2.0);
            if let Some(bm) = e.iconos.get(&clave_ic).cloned().flatten() {
                dc.DrawBitmap(&bm, Some(&iq), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
            let rn = rect(iq.right + px(10.0), y, x_fecha - px(10.0), y + fila_h);
            if renombrando.as_ref() == Some(&it.ruta) {
                let rc = rect(rn.left - px(4.0), y + px(3.0), rn.right, y + fila_h - px(3.0));
                caja(dc, rc, px(4.0), c.superficie);
                borde(dc, rc, px(4.0), c.acento, px(1.5));
                campo(dc, e, &fs.txt, rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), c.tinta, c.acento);
            } else if let Some(f) = fs.txt.as_ref() {
                let marcas = super::biblioteca::etiquetas_de(&e.etiquetas, &it.ruta);
                let ancho_m = marcas.len() as f32 * px(9.0);
                render::draw_text(dc, f, &nombre, rect(rn.left, rn.top, rn.right - ancho_m - if marcas.is_empty() { 0.0 } else { px(6.0) }, rn.bottom), t(0.95 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                // Puntos de las etiquetas al final de la columna del nombre.
                let cy = (rn.top + rn.bottom) / 2.0;
                for (k, m) in marcas.iter().enumerate() {
                    let cx = rn.right - ancho_m + k as f32 * px(9.0) + px(4.0);
                    caja(dc, rect(cx - px(4.0), cy - px(4.0), cx + px(4.0), cy + px(4.0)), px(4.0), color_etiqueta(*m as usize));
                }
            }
            if let Some(f) = fs.peq.as_ref() {
                if con_fecha {
                    render::draw_text(dc, f, &datos::fecha(it.fecha), rect(x_fecha, y, x_tipo - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if con_tipo {
                    render::draw_text(dc, f, &it.tipo(), rect(x_tipo, y, x_tam - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let tam_txt = if it.dir {
                    match e.tam_carpetas.get(&it.ruta) {
                        Some(n) => datos::tamano(*n),
                        None if e.calculando.contains(&it.ruta) => "…".into(),
                        None => String::new(),
                    }
                } else {
                    datos::tamano(it.tam)
                };
                render::draw_text(dc, f, &tam_txt, rect(x_tam, y, ap.right - px(20.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        zonas.push((z, r));
    }
    // Barra de desplazamiento fina.
    let total = alto_contenido(e, lado);
    let alto = lista_r.bottom - lista_r.top;
    if total > alto {
        let h = (alto * alto / total).max(px(30.0));
        let y = lista_r.top + (p.scroll / (total - alto)) * (alto - h);
        caja(dc, rect(ap.right - px(6.0), y, ap.right - px(3.0), y + h), px(1.5), t(0.25));
    }
    // El panel entero como destino de lo que se arrastra.
    if e.soltar_en == Some(Zona::Lista(lado)) {
        borde(dc, rect(lista_r.left + px(3.0), lista_r.top + px(3.0), lista_r.right - px(3.0), lista_r.bottom - px(3.0)), px(8.0), c.acento, px(1.5));
    }
    // Estados vacios o de error, centrados.
    let msg = if let Some(err) = &p.error {
        Some((err.clone(), true))
    } else if p.cargando && p.items.is_empty() {
        Some((crate::i18n::tr("Cargando…").to_string(), false))
    } else if p.vista.is_empty() && !p.filtro.is_empty() {
        Some((crate::i18n::fmt("Nada coincide con «{}» en esta carpeta.", &[&p.filtro]), false))
    } else if p.vista.is_empty() {
        Some((crate::i18n::tr("Esta carpeta está vacía.").to_string(), false))
    } else {
        None
    };
    if let (Some((m, error)), Some(f)) = (msg, fs.ruta.as_ref()) {
        render::draw_text(dc, f, &m, rect(lista_r.left, lista_r.top + px(40.0), lista_r.right, lista_r.top + px(80.0)), if error { c.peligro } else { t(0.5) }, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    dc.PopAxisAlignedClip();
}

unsafe fn estado(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, wf: f32, hf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let lx = px(LATERAL);
    let ye = hf - px(ESTADO);
    caja(dc, rect(lx, ye, wf, ye + px(1.0)), 0.0, t(0.07));
    let Some(f) = fs.peq.as_ref() else { return };
    let p = e.pest_ref();
    let mut s = crate::i18n::fmt("{} elementos", &[&p.vista.len()]);
    if !p.sel.is_empty() {
        let bytes: u64 = p.sel.iter().filter_map(|i| p.items.get(*i)).filter(|x| !x.dir).map(|x| x.tam).sum();
        s.push_str("   ·   ");
        s.push_str(&crate::i18n::fmt("{} seleccionados", &[&p.sel.len()]));
        if bytes > 0 {
            s.push_str(&format!(" ({})", datos::tamano(bytes)));
        }
    }
    render::draw_text(dc, f, &s, rect(lx + px(16.0), ye, wf * 0.55, hf), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
    if let Some((m, cuando, error)) = &e.aviso {
        if cuando.elapsed().as_secs() < 6 {
            render::draw_text(dc, f, m, rect(wf * 0.45, ye, wf - px(16.0), hf), if *error { c.peligro } else { c.acento }, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }
}

/// Dibuja el campo de texto con su seleccion y el cursor.
fn campo(dc: &ID2D1DeviceContext, e: &Ex, f: &Option<IDWriteTextFormat>, r: D2D_RECT_F, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    let Some(f) = f.as_ref() else { return };
    let px = |v: f32| v * e.dpi;
    let x0 = r.left + px(6.0);
    let medir = |s: &str| render::medir(&e.gpu.dwrite, f, s);
    // Si el texto no cabe, se corre para que el cursor siempre se vea.
    let ancho = r.right - r.left - px(12.0);
    let xc = medir(&e.campo.antes_cursor());
    let corrimiento = (xc - ancho).max(0.0);
    unsafe {
        dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some((a, b)) = e.campo.seleccion() {
            let (xa, xb) = (medir(&e.campo.hasta(a)), medir(&e.campo.hasta(b)));
            caja(dc, rect(x0 + xa - corrimiento, r.top + px(6.0), x0 + xb - corrimiento, r.bottom - px(6.0)), 0.0, con_a(acento, 0.35));
        }
        render::draw_text(dc, f, &e.campo.texto, rect(x0 - corrimiento, r.top, r.right + corrimiento + px(400.0), r.bottom), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        if e.cursor_vis {
            if let Ok(br) = render::pincel(dc, &tinta) {
                let x = x0 + xc - corrimiento;
                dc.DrawLine(D2D_POINT_2F { x, y: r.top + px(7.0) }, D2D_POINT_2F { x, y: r.bottom - px(7.0) }, &br, px(1.2), None);
            }
        }
        dc.PopAxisAlignedClip();
    }
}

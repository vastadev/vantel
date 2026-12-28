//! Todo lo que se pinta en la ventana del explorador: pestanas, barra de navegacion, panel
//! lateral, uno o dos paneles de archivos (lista o cuadricula) y la barra de estado.
//! Cada cosa que se puede tocar se anota en `Ex::zonas` para que el mouse la encuentre.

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
    claro: bool,
}

fn colores(e: &Ex) -> Colores {
    let tm = crate::tema::por_id(&e.cfg.barra.estilo);
    let acento = tm.acento;
    if let Some(e) = tm.estados {
        // Mapple: lista opaca (se lee mucho) y lateral con el material de Windows detras.
        let superficie = crate::tema::lleno(if tm.claro { tm.tarjeta.unwrap_or(rgba(1.0, 1.0, 1.0, 1.0)) } else { tm.panel_arriba });
        return Colores { tinta: tm.texto, superficie, lateral: D2D1_COLOR_F { a: 0.9, ..tm.panel_abajo }, acento, peligro: e[3], claro: tm.claro };
    }
    if tm.claro {
        Colores { tinta: rgba(0.09, 0.10, 0.11, 1.0), superficie: rgba(0.985, 0.985, 0.99, 0.92), lateral: rgba(1.0, 1.0, 1.0, 0.35), acento, peligro: rgba(0.78, 0.16, 0.12, 1.0), claro: true }
    } else {
        Colores { tinta: rgba(0.95, 0.96, 0.97, 1.0), superficie: rgba(0.115, 0.125, 0.13, 0.92), lateral: rgba(0.0, 0.0, 0.0, 0.18), acento, peligro: rgba(1.0, 0.45, 0.38, 1.0), claro: false }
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
    negrita: Option<IDWriteTextFormat>,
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

fn simbolo(dc: &ID2D1DeviceContext, f: &Option<IDWriteTextFormat>, ch: char, r: D2D_RECT_F, col: D2D1_COLOR_F) {
    if let Some(f) = f.as_ref() {
        render::draw_text(dc, f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

/// Primer y ultimo indice visible de un panel.
fn visibles(e: &Ex, lado: usize) -> (usize, usize) {
    let a = area_lista(e, lado);
    let p = e.panel(lado);
    let linea = alto_linea(e);
    let (cols, n) = (columnas(e, lado), p.vista.len());
    if !p.grupos.is_empty() {
        // Hacia abajo la altura nunca se devuelve: se busca por mitades.
        let primero = |pasa: &dyn Fn(f32) -> bool| {
            let (mut a, mut b) = (0, n);
            while a < b {
                let m = (a + b) / 2;
                if pasa(super::lugar(e, lado, m).1) { b = m } else { a = m + 1 }
            }
            a
        };
        let desde = primero(&|y| y + linea >= p.scroll);
        return (desde, primero(&|y| y > p.scroll + a.bottom - a.top).max(desde));
    }
    let desde = ((p.scroll / linea).floor().max(0.0) as usize) * cols;
    let hasta = ((((p.scroll + a.bottom - a.top) / linea).ceil() as usize + 1) * cols).min(n);
    (desde.min(hasta), hasta)
}

/// Tamano de miniatura que se pide (por escalones, asi el zoom no pide todo de nuevo).
pub(super) fn cubeta(e: &Ex) -> i32 {
    let t = tam_icono(e) * e.dpi;
    if t <= 64.0 {
        64
    } else if t <= 128.0 {
        128
    } else {
        256
    }
}

/// Clave del bitmap de Windows que usa un elemento (si usa alguno) y como pedirlo.
pub(super) fn bitmap_de(it: &Item, grande: bool, cubeta: i32) -> Option<(String, iconos::Pedido)> {
    if grande && iconos::tiene_miniatura(it) {
        let clave = format!("m{cubeta}:{}", it.ruta.display());
        return Some((clave.clone(), iconos::Pedido::Mini { clave, ruta: it.ruta.clone(), tam: cubeta }));
    }
    if iconos::usa_icono_sistema(it) {
        return Some(iconos::pedido_sistema(it, if grande { cubeta } else { 32 }));
    }
    None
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

    // Iconos y miniaturas que faltan de lo visible: se piden a los hilos (no se espera nada aqui).
    let cub = cubeta(e);
    let mut nuevos: Vec<(String, iconos::Pedido)> = Vec::new();
    for lado in 0..paneles {
        let (desde, hasta) = visibles(e, lado);
        let p = e.panel(lado);
        for k in desde..hasta {
            let it = &p.items[p.vista[k]];
            if let Some((clave, ped)) = bitmap_de(it, grande, cub) {
                if !e.iconos.contains_key(&clave) && !e.pedidos.contains(&clave) && !nuevos.iter().any(|n| n.0 == clave) {
                    nuevos.push((clave, ped));
                }
            }
        }
    }
    // Iconos reales de las sugerencias del buscador.
    if e.foco == Foco::Buscar {
        for s in &e.sug {
            if let Some((clave, ped)) = pedido_sug(s) {
                if !e.iconos.contains_key(&clave) && !e.pedidos.contains(&clave) && !nuevos.iter().any(|n| n.0 == clave) {
                    nuevos.push((clave, ped));
                }
            }
        }
    }
    if let Some(ped) = super::detalles::preparar(e) {
        if !e.iconos.contains_key(&ped.0) && !e.pedidos.contains(&ped.0) {
            nuevos.push(ped);
        }
    }
    for (clave, ped) in nuevos {
        e.pedidos.insert(clave);
        iconos::pedir(e.hwnd, ped);
    }
    // Las miniaturas ocupan memoria: si se juntan demasiadas se descartan (se vuelven a pedir).
    if e.iconos.len() > 4000 {
        e.iconos.retain(|k, _| !k.starts_with('m'));
        e.recortes.clear();
    }

    let c = colores(e);
    let fuente = crate::tema::letra(&e.cfg.barra.estilo, &e.cfg.barra.fuente);
    let px = |v: f32| v * e.dpi;
    let fs = Fuentes {
        tab: formato(e, &fuente, 12.5, false, false),
        txt: formato(e, &fuente, 13.0, false, false),
        peq: formato(e, &fuente, 11.5, false, false),
        tit: formato(e, &fuente, 11.5, true, false),
        ruta: formato(e, &fuente, 13.5, false, false),
        celda: formato(e, &fuente, 12.0, false, true),
        negrita: formato(e, &fuente, 14.0, true, false),
        sim: render::text_format(&e.gpu.dwrite, crate::iconos::simbolos(), px(12.0), false).ok(),
        sim_g: render::text_format(&e.gpu.dwrite, crate::iconos::simbolos(), px(15.0), false).ok(),
        sim_p: render::text_format(&e.gpu.dwrite, crate::iconos::simbolos(), px(9.0), false).ok(),
    };
    let mut zonas: Vec<(Zona, D2D_RECT_F)> = Vec::new();

    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        pestanas(e, &dc, &fs, &c, &mut zonas, wf);
        navegacion(e, &dc, &fs, &c, &mut zonas, wf, hf);
        herramientas(e, &dc, &fs, &c, &mut zonas, wf);
        lateral(e, &dc, &fs, &c, &mut zonas);
        for lado in 0..paneles {
            panel(e, &dc, &fs, &c, &mut zonas, lado);
        }
        if paneles == 2 {
            let a = area_panel(e, 0);
            caja(&dc, rect(a.right + px(DIVISION) / 2.0 - px(0.5), a.top + px(8.0), a.right + px(DIVISION) / 2.0 + px(0.5), a.bottom - px(8.0)), 0.0, con_a(c.tinta, 0.10));
        }
        panel_detalles(e, &dc, &fs, &c, &mut zonas, wf, hf);
        // Recuadro de seleccion.
        if let Some((lado, x0, y0, x1, y1, _)) = e.marco.as_ref() {
            let a = area_panel(e, *lado);
            let r = rect(x0.min(*x1).max(a.left), y0.min(*y1).max(a.top), x0.max(*x1).min(a.right), y0.max(*y1).min(a.bottom));
            if r.right > r.left && r.bottom > r.top {
                caja(&dc, r, px(2.0), con_a(c.acento, 0.18));
                borde(&dc, r, px(2.0), con_a(c.acento, 0.85), px(1.0));
            }
        }
        let mut zb = Vec::new();
        barra_masa(e, &dc, &fs, &c, &mut zb);
        zonas.splice(0..0, zb);
        let mut zs = Vec::new();
        sugerencias(e, &dc, &fs, &c, &mut zs, wf);
        zonas.splice(0..0, zs);
        if super::selector().is_some() {
            barra_selector(e, &dc, &fs, &c, &mut zonas, wf, hf);
        } else {
            estado(e, &dc, &fs, &c, &mut zonas, wf, hf);
        }
    }
    ayuda(e, &dc, &fs, &c, &zonas, wf, hf);
    super::vista::dibujar(e, &dc, c.tinta, c.superficie, c.acento);
    super::renombrado::dibujar(e, &dc, c.tinta, c.superficie, c.acento);
    unsafe {
        let _ = dc.EndDraw(None, None);
    }
    crate::lector::cuadro(e.hwnd, || para_leer(e, &zonas));
    if let Some(s) = e.surface.as_ref() {
        let _ = s.present();
    }
    e.zonas = zonas;
    if sigue || e.unidad_cambiando.is_some() {
        animar_con(e.hwnd);
    }
}

/// Minimizar, maximizar/restaurar y cerrar dibujados con lineas (nitidos a cualquier escala).
unsafe fn boton_ventana(dc: &ID2D1DeviceContext, z: &Zona, r: D2D_RECT_F, max: bool, tinta: D2D1_COLOR_F, d: f32) {
    let Ok(b) = render::pincel(dc, &tinta) else { return };
    let g = (1.0 * d).max(1.0);
    // Centro alineado a medio pixel para que las lineas de 1 px no se vean borrosas.
    let cx = ((r.left + r.right) / 2.0).floor() + 0.5;
    let cy = ((r.top + r.bottom) / 2.0).floor() + 0.5;
    let m = (5.0 * d).round();
    let pt = |x: f32, y: f32| D2D_POINT_2F { x, y };
    match z {
        Zona::Min => dc.DrawLine(pt(cx - m, cy), pt(cx + m, cy), &b, g, None),
        Zona::Max if max => {
            let s = (4.0 * d).round();
            let o = (2.0 * d).round();
            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - m, cy - s + o / 2.0, cx + s - o / 2.0, cy + m), radiusX: d, radiusY: d }, &b, g, None);
            dc.DrawLine(pt(cx - m + o, cy - m), pt(cx + m - d, cy - m), &b, g, None);
            dc.DrawLine(pt(cx + m, cy - m + d), pt(cx + m, cy + m - o), &b, g, None);
        }
        Zona::Max => dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - m, cy - m, cx + m, cy + m), radiusX: d * 1.5, radiusY: d * 1.5 }, &b, g, None),
        _ => {
            dc.DrawLine(pt(cx - m, cy - m), pt(cx + m, cy + m), &b, g, None);
            dc.DrawLine(pt(cx - m, cy + m), pt(cx + m, cy - m), &b, g, None);
        }
    }
}

unsafe fn pestanas(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let hover = &e.hover;
    let max = IsZoomed(e.hwnd).as_bool();
    let bw = px(BOTON_VENTANA);
    for (k, z) in [Zona::Cerrar, Zona::Max, Zona::Min].iter().enumerate() {
        let r = rect(wf - bw * (k as f32 + 1.0), 0.0, wf - bw * k as f32, px(TITULO) - px(6.0));
        let sobre = hover.as_ref() == Some(z);
        if sobre {
            let col = if *z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, 1.0) } else { t(0.08) };
            caja(dc, r, 0.0, col);
        }
        let tinta = if *z == Zona::Cerrar && sobre { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.85) };
        boton_ventana(dc, z, r, max, tinta, e.dpi);
        zonas.push((z.clone(), r));
    }
    let x0 = px(8.0);
    let disp = wf - bw * 3.0 - x0 - px(56.0);
    // Las fijadas ocupan solo su icono y un par de letras.
    let fijas = e.pestanas.iter().filter(|p| p.fija).count();
    let ancho_fija = px(74.0);
    let ancho_libre = ((disp - fijas as f32 * ancho_fija) / (e.pestanas.len() - fijas).max(1) as f32).clamp(px(90.0), px(240.0));
    let mut x = x0;
    for (i, p) in e.pestanas.iter().enumerate() {
        let ancho_tab = if p.fija { ancho_fija } else { ancho_libre };
        let r = rect(x, px(8.0), x + ancho_tab - px(2.0), px(TITULO));
        let es = i == e.activa;
        let sobre = *hover == Some(Zona::Tab(i)) || *hover == Some(Zona::TabCerrar(i));
        if es {
            caja(dc, rect(r.left, r.top, r.right, r.bottom + px(10.0)), px(crate::caracter::radio(8.0)), c.superficie);
        } else if sobre || e.soltar_en == Some(Zona::Tab(i)) {
            caja(dc, rect(r.left, r.top + px(2.0), r.right, r.bottom - px(4.0)), px(crate::caracter::radio(8.0)), t(0.07));
        }
        // Separador entre pestanas inactivas (como en Windows 11), salvo junto a la activa o al hover.
        let sig_resaltada = i + 1 == e.activa || *hover == Some(Zona::Tab(i + 1)) || *hover == Some(Zona::TabCerrar(i + 1));
        if !es && !sobre && !sig_resaltada && i + 1 < e.pestanas.len() {
            caja(dc, rect(r.right + px(0.5), r.top + px(9.0), r.right + px(1.5), r.bottom - px(9.0)), 0.0, t(0.18));
        }
        if es {
            borde(dc, rect(r.left + px(0.5), r.top + px(0.5), r.right - px(0.5), r.bottom + px(10.0)), px(crate::caracter::radio(8.0)), t(0.10), px(1.0));
        }
        if e.soltar_en == Some(Zona::Tab(i)) {
            borde(dc, rect(r.left + px(1.0), r.top + px(3.0), r.right - px(1.0), r.bottom - px(4.0)), px(crate::caracter::radio(8.0)), c.acento, px(1.5));
        }
        let iq = rect(r.left + px(11.0), r.top + px(7.0), r.left + px(29.0), r.top + px(25.0));
        if vistas::es_virtual(p.ruta()) {
            iconos::glifo(dc, &e.gpu.dwrite, '\u{E721}', iq, px(13.0), c.acento);
        } else {
            iconos::carpeta(dc, iq, 1.0);
        }
        if let Some(f) = fs.tab.as_ref() {
            let nombre = datos::nombre_de(p.ruta());
            let txt = if p.cargando && p.items.is_empty() { format!("{nombre} …") } else { nombre };
            render::draw_text(dc, f, &txt, rect(r.left + px(36.0), r.top, r.right - px(if p.fija { 6.0 } else { 30.0 }), r.bottom - px(2.0)), t(if es { 0.95 } else { 0.7 }), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if p.fija {
            zonas.push((Zona::Tab(i), r));
            x += ancho_tab;
            continue;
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
        caja(dc, rn, px(crate::caracter::radio(6.0)), t(0.08));
    }
    simbolo(dc, &fs.sim, g::MAS, rn, t(0.8));
    zonas.push((Zona::TabNueva, rn));
}

unsafe fn navegacion(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32, hf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let hover = &e.hover;
    let yb = px(TITULO);
    // Cromo de la ventana y, encima, el contenido en una tarjeta flotante (herramientas, lista,
    // detalles y estado): el ojo separa al tiro lo que es marco de lo que es trabajo.
    caja(dc, rect(0.0, yb, wf, hf), 0.0, D2D1_COLOR_F { a: 1.0, ..c.lateral });
    let tarjeta = rect(px(LATERAL), yb + px(BARRA), wf - px(8.0), hf - px(8.0));
    if !c.claro {
        caja(dc, rect(tarjeta.left, tarjeta.top + px(1.0), tarjeta.right, tarjeta.bottom + px(2.0)), px(crate::caracter::radio(12.0)), rgba(0.0, 0.0, 0.0, 0.25));
    }
    caja(dc, tarjeta, px(crate::caracter::radio(12.0)), D2D1_COLOR_F { a: 1.0, ..c.superficie });
    borde(dc, rect(tarjeta.left + px(0.5), tarjeta.top + px(0.5), tarjeta.right - px(0.5), tarjeta.bottom - px(0.5)), px(crate::caracter::radio(12.0)), t(if c.claro { 0.11 } else { 0.11 }), px(1.0));
    let p = e.pest_ref();
    let virtual_ = vistas::es_virtual(p.ruta());
    let botones = [(Zona::Atras, g::ATRAS, p.pos > 0), (Zona::Adelante, g::ADELANTE, p.pos + 1 < p.historia.len()), (Zona::Arriba, g::ARRIBA, !virtual_), (Zona::Recargar, g::RECARGAR, true)];
    let mut bx = px(10.0);
    for (z, ch, activo) in botones.iter() {
        let r = rect(bx, yb + px(8.0), bx + px(36.0), yb + px(BARRA) - px(8.0));
        if *activo && hover.as_ref() == Some(z) {
            caja(dc, r, px(crate::caracter::radio(6.0)), t(0.08));
        }
        simbolo(dc, &fs.sim_g, *ch, r, t(if *activo { 0.85 } else { 0.28 }));
        zonas.push((z.clone(), r));
        bx += px(38.0);
    }
    // A la derecha: buscador, y antes copiar ruta y terminal.
    let ancho_busca = (wf * 0.20).clamp(px(180.0), px(300.0));
    let rb = rect(wf - ancho_busca - px(12.0), yb + px(8.0), wf - px(12.0), yb + px(BARRA) - px(8.0));
    let mut ox = rb.left - px(8.0);
    for (id, ch) in [(22u8, '\u{E897}'), (21u8, '\u{E756}'), (20u8, '\u{E8C8}')] {
        let r = rect(ox - px(34.0), rb.top, ox, rb.bottom);
        let z = Zona::Herr(id);
        let activo = !virtual_ || id == 22;
        if activo && hover.as_ref() == Some(&z) {
            caja(dc, r, px(crate::caracter::radio(6.0)), t(0.08));
        }
        simbolo(dc, &fs.sim, ch, r, t(if activo { 0.8 } else { 0.28 }));
        zonas.push((z, r));
        ox -= px(36.0);
    }
    // Ruta por segmentos: clic en un nombre va ahi, clic en la flecha muestra sus subcarpetas,
    // clic en el espacio libre permite escribir.
    let rr = rect(bx + px(8.0), yb + px(8.0), ox - px(4.0), yb + px(BARRA) - px(8.0));
    caja(dc, rr, px(crate::caracter::radio(8.0)), t(if e.foco == Foco::Ruta { 0.04 } else { 0.05 }));
    borde(dc, rr, px(crate::caracter::radio(8.0)), if e.foco == Foco::Ruta { c.acento } else { t(0.08) }, px(if e.foco == Foco::Ruta { 1.5 } else { 1.0 }));
    if e.foco == Foco::Ruta {
        campo(dc, e, &fs.ruta, rr, c.tinta, c.acento);
    } else if let Some(f) = fs.ruta.as_ref() {
        let segs = datos::segmentos(p.ruta());
        let medidas: Vec<f32> = segs.iter().map(|(s, _)| render::medir(&e.gpu.dwrite, f, s) + px(16.0)).collect();
        let flecha = px(20.0);
        let disponible = rr.right - rr.left - px(16.0);
        let mut desde = 0;
        while desde + 1 < segs.len() && medidas[desde..].iter().sum::<f32>() + flecha * (segs.len() - desde) as f32 > disponible {
            desde += 1;
        }
        let mut sx = rr.left + px(6.0);
        if desde > 0 {
            // Lo que no cabe se ofrece desde la flecha del primero que se ve.
            let z = Zona::Chevron(segs[desde - 1].1.clone());
            let r = rect(sx, rr.top + px(3.0), sx + px(22.0), rr.bottom - px(3.0));
            if hover.as_ref() == Some(&z) {
                caja(dc, r, px(4.0), t(0.10));
            }
            render::draw_text(dc, f, "…", r, t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((z, r));
            sx = r.right + px(2.0);
        }
        for k in desde..segs.len() {
            let (s, ruta) = &segs[k];
            let r = rect(sx, rr.top + px(3.0), (sx + medidas[k]).min(rr.right - px(24.0)), rr.bottom - px(3.0));
            let z = Zona::Segmento(ruta.clone());
            if hover.as_ref() == Some(&z) || e.soltar_en.as_ref() == Some(&z) {
                caja(dc, r, px(4.0), t(0.10));
            }
            if e.soltar_en.as_ref() == Some(&z) {
                borde(dc, r, px(4.0), c.acento, px(1.5));
            }
            render::draw_text(dc, f, s, r, t(if k + 1 == segs.len() { 0.95 } else { 0.75 }), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((z, r));
            sx = r.right;
            if !virtual_ {
                let rf = rect(sx, rr.top + px(3.0), sx + flecha, rr.bottom - px(3.0));
                let zf = Zona::Chevron(ruta.clone());
                if hover.as_ref() == Some(&zf) {
                    caja(dc, rf, px(4.0), t(0.10));
                }
                simbolo(dc, &fs.sim_p, g::CHEVRON, rf, t(0.5));
                zonas.push((zf, rf));
                sx += flecha;
            }
        }
        // Despues de los segmentos: la primera zona que coincide gana, y el espacio libre que
        // queda a la derecha es el que abre la edicion.
        zonas.push((Zona::Ruta, rr));
    }
    caja(dc, rb, px(crate::caracter::radio(8.0)), t(if e.foco == Foco::Buscar { 0.04 } else { 0.05 }));
    borde(dc, rb, px(crate::caracter::radio(8.0)), if e.foco == Foco::Buscar { c.acento } else { t(0.08) }, px(if e.foco == Foco::Buscar { 1.5 } else { 1.0 }));
    simbolo(dc, &fs.sim, g::BUSCAR, rect(rb.left + px(6.0), rb.top, rb.left + px(30.0), rb.bottom), t(0.55));
    let rbt = rect(rb.left + px(32.0), rb.top, rb.right - px(8.0), rb.bottom);
    if e.foco == Foco::Buscar {
        campo(dc, e, &fs.txt, rbt, c.tinta, c.acento);
    } else if let Some(f) = fs.txt.as_ref() {
        let (txt, a) = if p.filtro.is_empty() { (crate::i18n::fmt("Buscar en {}", &[&datos::nombre_de(p.ruta())]), 0.45) } else { (p.filtro.clone(), 0.9) };
        render::draw_text(dc, f, &txt, rbt, t(a), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    zonas.push((Zona::Buscar, rb));
}

/// Elemento de la lista que corresponde a una sugerencia de archivo o carpeta.
fn item_sug(s: &crate::indice::Entrada) -> Option<Item> {
    use crate::indice::Clase;
    let dir = match s.clase {
        Clase::Archivo => false,
        Clase::Carpeta => true,
        _ => return None,
    };
    let ruta = PathBuf::from(&s.ruta);
    let ext = if dir { String::new() } else { ruta.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
    Some(Item { nombre: s.nombre.clone(), ruta, dir, tam: 0, fecha: None, oculto: false, sistema: false, ext })
}

/// Icono de Windows que se pide para una sugerencia (archivos y apps).
fn pedido_sug(s: &crate::indice::Entrada) -> Option<(String, iconos::Pedido)> {
    use crate::indice::Clase;
    if s.clase == Clase::App && !s.ruta.is_empty() && !s.ruta.starts_with("vantel:") {
        let clave = format!("s:{}", s.ruta);
        return Some((clave.clone(), iconos::Pedido::Sistema { clave, ruta: PathBuf::from(&s.ruta) }));
    }
    item_sug(s).and_then(|it| bitmap_de(&it, false, 32))
}

/// Desplegable de sugerencias bajo el buscador (como Alt+Espacio).
unsafe fn sugerencias(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32) {
    use crate::indice::Clase;
    if e.foco != Foco::Buscar || e.sug.is_empty() {
        return;
    }
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let ancho = px(420.0).min(wf - px(24.0));
    let x1 = wf - px(12.0);
    let x0 = x1 - ancho;
    let y0 = px(TITULO + BARRA) - px(4.0);
    let fila = px(46.0);
    let pie = px(30.0);
    let alto = fila * e.sug.len() as f32 + px(12.0) + pie;
    let r = rect(x0, y0, x1, y0 + alto);
    // Sombra suave y fondo del tema.
    for k in 1..=4 {
        let d = px(k as f32 * 2.0);
        caja(dc, rect(r.left - d, r.top - d + px(4.0), r.right + d, r.bottom + d + px(4.0)), px(10.0) + d, rgba(0.0, 0.0, 0.0, 0.06));
    }
    caja(dc, r, px(crate::caracter::radio(10.0)), c.superficie);
    caja(dc, r, px(crate::caracter::radio(10.0)), t(0.04));
    borde(dc, r, px(crate::caracter::radio(10.0)), t(0.12), px(1.0));
    let mut y = y0 + px(6.0);
    for (i, s) in e.sug.iter().enumerate() {
        let rf = rect(x0 + px(6.0), y, x1 - px(6.0), y + fila);
        let z = Zona::Sug(i);
        let marcada = e.sug_sel == Some(i) || (e.sug_sel.is_none() && e.hover.as_ref() == Some(&z));
        if marcada {
            caja(dc, rf, px(crate::caracter::radio(6.0)), t(0.08));
            caja(dc, rect(rf.left, rf.top + px(12.0), rf.left + px(3.0), rf.bottom - px(12.0)), px(1.5), c.acento);
        }
        let ch = match s.clase {
            Clase::Calculo => '\u{E8EF}',
            Clase::App => '\u{ECAA}',
            Clase::Ajuste => '\u{E713}',
            Clase::Carpeta => '\u{E8B7}',
            Clase::Archivo => '\u{E8A5}',
            Clase::Web | crate::indice::Clase::Mas => '\u{E774}',
        };
        let iq = rect(rf.left + px(12.0), rf.top + px(12.0), rf.left + px(34.0), rf.top + px(34.0));
        let bm = pedido_sug(s).and_then(|(k, _)| e.iconos.get(&k).cloned().flatten());
        if let Some(it) = item_sug(s) {
            iconos::elemento(dc, &e.gpu.dwrite, &it, iq, 1.0, c.claro, bm.as_ref());
        } else if let Some(bm) = bm.as_ref() {
            dc.DrawBitmap(bm, Some(&iq), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        } else {
            iconos::glifo(dc, &e.gpu.dwrite, ch, iq, px(16.0), if s.clase == Clase::Calculo { c.acento } else { t(0.75) });
        }
        if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, &s.nombre, rect(rf.left + px(46.0), rf.top + px(4.0), rf.right - px(10.0), rf.top + px(26.0)), t(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if let Some(f) = fs.peq.as_ref() {
            render::draw_text(dc, f, &s.detalle, rect(rf.left + px(46.0), rf.top + px(24.0), rf.right - px(10.0), rf.bottom - px(4.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((z, rf));
        y += fila;
    }
    caja(dc, rect(x0, y + px(4.0), x1, y + px(5.0)), 0.0, t(0.08));
    if let Some(f) = fs.peq.as_ref() {
        let ayuda = crate::i18n::tr("Clic o Intro: abrir   Clic derecho o Ctrl+Intro: ir a la ubicación   Esc: cerrar");
        render::draw_text(dc, f, ayuda, rect(x0 + px(14.0), y + px(6.0), x1 - px(10.0), y + pie), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    zonas.push((Zona::Sug(usize::MAX), r));
}

/// Barra de herramientas: Nuevo, acciones sobre la seleccion, mas opciones, y a la derecha
/// ordenar, vista, doble panel y panel de detalles.
unsafe fn herramientas(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let y0 = px(TITULO + BARRA);
    let (top, bot) = (y0 + px(6.0), y0 + px(HERR) - px(6.0));
    let p = e.pest_ref();
    let hay_sel = !p.sel.is_empty();
    let virtual_ = vistas::es_virtual(p.ruta());
    let hover = &e.hover;
    let Some(ftx) = fs.txt.as_ref() else { return };
    let boton = |zonas: &mut Vec<(Zona, D2D_RECT_F)>, x: f32, id: u8, ch: char, texto: Option<&str>, menu: bool, activo: bool, marcado: bool| -> f32 {
        let ancho_t = texto.map(|s| render::medir(&e.gpu.dwrite, ftx, s) + px(8.0)).unwrap_or(0.0);
        let w = px(34.0) + ancho_t + if menu { px(16.0) } else { 0.0 } + if texto.is_some() { px(6.0) } else { 0.0 };
        let r = rect(x, top, x + w, bot);
        let z = Zona::Herr(id);
        if marcado {
            caja(dc, r, px(crate::caracter::radio(6.0)), con_a(c.acento, 0.22));
        } else if activo && hover.as_ref() == Some(&z) {
            caja(dc, r, px(crate::caracter::radio(6.0)), t(0.08));
        }
        let a = if activo { 0.88 } else { 0.28 };
        let col_g = if id == 0 && activo { c.acento } else { t(a) };
        simbolo(dc, &fs.sim_g, ch, rect(r.left + px(4.0), r.top, r.left + px(32.0), r.bottom), col_g);
        if let Some(s) = texto {
            render::draw_text(dc, ftx, s, rect(r.left + px(32.0), r.top, r.left + px(32.0) + ancho_t, r.bottom), t(a), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if menu {
            simbolo(dc, &fs.sim_p, '\u{E70D}', rect(r.right - px(20.0), r.top, r.right - px(4.0), r.bottom), t(a * 0.8));
        }
        zonas.push((z, r));
        w
    };
    let sep = |x: f32| caja(dc, rect(x, top + px(6.0), x + px(1.0), bot - px(6.0)), 0.0, t(0.12));

    let mut x = px(LATERAL) + px(8.0);
    x += boton(zonas, x, 0, '\u{E710}', Some(crate::i18n::tr("Nuevo")), true, !virtual_, false) + px(6.0);
    sep(x);
    x += px(7.0);
    for (id, ch, act) in [(1u8, '\u{E8C6}', hay_sel), (2, '\u{E8C8}', hay_sel), (3, '\u{E77F}', !virtual_), (4, '\u{E8AC}', hay_sel), (5, '\u{E72D}', hay_sel), (6, '\u{E74D}', hay_sel), (7, ' ', true)] {
        if e.cfg.explorador.barra_sin.contains(&id) {
            continue;
        }
        let ancho = boton(zonas, x, id, ch, None, false, act, false);
        if id == 7 {
            // Info dibujado a mano: aro fino con la «i» en el color del tema (el glifo de Segoe se ve tosco).
            let cx = x + ancho / 2.0;
            let cy = (zonas.last().map(|(_, r)| (r.top + r.bottom) / 2.0)).unwrap_or(0.0);
            let rad = px(8.5);
            borde(dc, rect(cx - rad, cy - rad, cx + rad, cy + rad), rad, con_a(c.tinta, 0.8), px(1.4));
            caja(dc, rect(cx - px(1.0), cy - px(5.2), cx + px(1.0), cy - px(3.2)), px(1.0), c.acento);
            caja(dc, rect(cx - px(0.8), cy - px(1.6), cx + px(0.8), cy + px(4.8)), px(0.8), con_a(c.tinta, 0.85));
        }
        x += ancho + px(2.0);
    }
    sep(x + px(4.0));
    x += px(11.0);
    boton(zonas, x, 8, '\u{E712}', None, true, true, false);

    // Derecha.
    let mut xr = wf - px(10.0);
    let medir_boton = |texto: Option<&str>, menu: bool| px(34.0) + texto.map(|s| render::medir(&e.gpu.dwrite, ftx, s) + px(8.0)).unwrap_or(0.0) + if menu { px(16.0) } else { 0.0 } + if texto.is_some() { px(6.0) } else { 0.0 };
    for (id, ch, marcado) in [(13u8, '\u{E8A0}', e.cfg.explorador.detalles), (12, g::DOBLE, e.derecha.is_some())] {
        if e.cfg.explorador.barra_sin.contains(&id) {
            continue;
        }
        xr -= medir_boton(None, false);
        boton(zonas, xr, id, ch, None, false, true, marcado);
        xr -= px(2.0);
    }
    xr -= px(6.0);
    sep(xr);
    xr -= px(7.0);
    let ch_vista = if e.iconos_grandes() { g::CUADRICULA } else { g::LISTA };
    for (id, ch, txt) in [(11u8, ch_vista, crate::i18n::tr("Vista")), (10, '\u{E8CB}', crate::i18n::tr("Ordenar"))] {
        xr -= medir_boton(Some(txt), true);
        boton(zonas, xr, id, ch, Some(txt), true, true, false);
        xr -= px(4.0);
    }
    caja(dc, rect(px(LATERAL), y0 + px(HERR) - px(1.0), wf, y0 + px(HERR)), 0.0, t(0.07));
}

/// Las partes de la ventana para un lector de pantalla: los archivos primero, con el que tiene el foco.
fn para_leer(e: &Ex, zonas: &[(Zona, D2D_RECT_F)]) -> Vec<crate::lector::Pieza> {
    use crate::lector::{Pieza, Tipo};
    let panel = |p: usize| if p == 1 { e.derecha.as_ref() } else { e.pestanas.get(e.activa) };
    let mut v: Vec<Pieza> = Vec::new();
    for (z, r) in zonas {
        let p = match z {
            Zona::Lista(_) => continue,
            Zona::Fila(p, i) => {
                let Some((t, it)) = panel(*p).and_then(|t| Some((t, *t.vista.get(*i)?))) else { continue };
                // El nombre completo aunque en pantalla este cortado; el resto de la fila va detras.
                let Some(x) = t.items.get(it) else { continue };
                let tam = if x.dir { crate::i18n::tr("carpeta").to_string() } else { super::datos::tamano(x.tam) };
                Pieza { nombre: format!("{}, {tam}", x.nombre), foco: e.foco == Foco::Lista && e.lado == *p && t.foco == Some(*i), marcada: Some(t.sel.contains(&it)), ..Pieza::nueva(*r, Tipo::Elemento) }
            }
            Zona::Tab(i) => Pieza { nombre: e.pestanas.get(*i).map(|t| super::datos::nombre_de(t.ruta())).unwrap_or_default(), marcada: Some(*i == e.activa), ..Pieza::nueva(*r, Tipo::Pestana) },
            Zona::Ruta | Zona::Buscar | Zona::SelNombre => {
                let aqui = matches!((z, &e.foco), (Zona::Ruta, Foco::Ruta) | (Zona::Buscar, Foco::Buscar));
                let n = if *z == Zona::Ruta { crate::i18n::tr("Ruta") } else if *z == Zona::Buscar { crate::i18n::tr("Buscar") } else { crate::i18n::tr("Nombre") };
                Pieza { nombre: n.into(), foco: aqui, valor: Some(if aqui { e.campo.texto.as_str().into() } else { "".into() }), ..Pieza::nueva(*r, Tipo::Campo) }
            }
            Zona::Lugar(p) => Pieza { nombre: super::datos::nombre_de(p), ..Pieza::nueva(*r, Tipo::Opcion) },
            Zona::Sug(i) => Pieza { foco: e.sug_sel == Some(*i), ..Pieza::nueva(*r, Tipo::Opcion) },
            z => Pieza { nombre: ayuda_zona(z).map(|t| crate::i18n::tr(t).to_string()).unwrap_or_default(), ..Pieza::nueva(*r, Tipo::Boton) },
        };
        v.push(p);
    }
    v
}

/// Texto de ayuda de los botones con solo icono.
fn ayuda_de(id: u8) -> Option<&'static str> {
    Some(match id {
        1 => crate::i18n::tr("Cortar (Ctrl+X)"),
        2 => crate::i18n::tr("Copiar (Ctrl+C)"),
        3 => "Pegar (Ctrl+V)",
        4 => "Cambiar nombre (F2)",
        5 => crate::i18n::tr("Compartir"),
        6 => crate::i18n::tr("Eliminar (Supr)"),
        7 => "Propiedades (Alt+Enter)",
        8 => crate::i18n::tr("Más opciones"),
        40 => crate::i18n::tr("Copiar (Ctrl+C)"),
        41 => crate::i18n::tr("Cortar (Ctrl+X)"),
        42 => crate::i18n::tr("Renombrar varios… (F2)"),
        43 => crate::i18n::tr("Convertir…"),
        44 => crate::i18n::tr("Comprimir…"),
        45 => crate::i18n::tr("Compartir"),
        46 => crate::i18n::tr("Eliminar (Supr)"),
        47 => crate::i18n::tr("Quitar la selección (Esc)"),
        50 => crate::i18n::tr("Pausar o seguir la copia"),
        12 => "Doble panel (Ctrl+Shift+U)",
        13 => crate::i18n::tr("Panel de detalles (Alt+P)"),
        20 => crate::i18n::tr("Copiar ruta"),
        21 => crate::i18n::tr("Abrir una terminal aquí"),
        22 => crate::i18n::tr("Comandos y ayuda (F1)"),
        _ => return None,
    })
}

/// Nombre (y atajo) de los botones que no son de la barra de herramientas.
fn ayuda_zona(z: &Zona) -> Option<&'static str> {
    Some(match z {
        Zona::Herr(id) => return ayuda_de(*id),
        Zona::Atras => crate::i18n::tr("Atrás (Alt+←)"),
        Zona::Adelante => "Adelante (Alt+→)",
        Zona::Arriba => crate::i18n::tr("Subir un nivel (Alt+↑)"),
        Zona::Recargar => "Actualizar (F5)",
        Zona::TabNueva => crate::i18n::tr("Nueva pestaña (Ctrl+T)"),
        Zona::TabCerrar(_) => crate::i18n::tr("Cerrar pestaña (Ctrl+W)"),
        Zona::Min => crate::i18n::tr("Minimizar"),
        Zona::Max => crate::i18n::tr("Maximizar"),
        Zona::Cerrar => crate::i18n::tr("Cerrar"),
        Zona::Papelera => crate::i18n::tr("Papelera de reciclaje"),
        Zona::Buscar => crate::i18n::tr("Buscar (Ctrl+F)"),
        Zona::SelAceptar => "Aceptar (Enter)",
        Zona::SelCancelar => "Cancelar (Esc)",
        _ => return None,
    })
}

/// Globo con el nombre del boton bajo el mouse, tras dejarlo quieto un momento.
fn ayuda(e: &mut Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &[(Zona, D2D_RECT_F)], wf: f32, hf: f32) {
    let gz = e.hover.clone().filter(|z| ayuda_zona(z).is_some());
    let hwnd = e.hwnd;
    if !e.globo.listo(hwnd, gz.as_ref().map(|z| format!("{z:?}"))) {
        return;
    }
    let (Some(z), Some(f)) = (gz, fs.peq.as_ref()) else { return };
    let (Some(r), Some(s)) = (zonas.iter().find(|x| x.0 == z).map(|x| x.1), ayuda_zona(&z)) else { return };
    crate::globo::dibujar(dc, &e.gpu.dwrite, f, crate::i18n::tr(s), r, wf, hf, e.dpi, c.claro);
}

unsafe fn lateral(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let (_, hf) = tam(e.hwnd);
    let yl = px(TITULO + BARRA);
    let area = rect(0.0, yl, px(LATERAL), hf);
    caja(dc, area, 0.0, c.lateral);
    dc.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
    let mut ly = yl + px(8.0) - e.lat_scroll;
    let actual = e.pest_ref().ruta().to_path_buf();
    let dw = &e.gpu.dwrite;

    // Cabecera de seccion plegable.
    let seccion = |zonas: &mut Vec<(Zona, D2D_RECT_F)>, n: u8, titulo: &str, y: f32| -> (f32, bool) {
        let r = rect(px(8.0), y, px(LATERAL) - px(8.0), y + px(26.0));
        let z = Zona::Seccion(n);
        let abierta = !e.plegadas.contains(&n);
        if e.hover.as_ref() == Some(&z) {
            caja(dc, r, px(crate::caracter::radio(5.0)), t(0.05));
        }
        if let Some(f) = fs.tit.as_ref() {
            render::draw_text(dc, f, titulo, rect(r.left + px(10.0), r.top, r.right - px(28.0), r.bottom), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        simbolo(dc, &fs.sim_p, if abierta { '\u{E70D}' } else { '\u{E76C}' }, rect(r.right - px(26.0), r.top, r.right - px(6.0), r.bottom), t(0.45));
        zonas.push((z, r));
        (px(28.0), abierta)
    };
    let fila = |zonas: &mut Vec<(Zona, D2D_RECT_F)>, l: &Lugar, y: f32, ch: char, rgb: u32| -> f32 {
        let alto = if l.uso.is_some() { px(44.0) } else { px(32.0) };
        let r = rect(px(8.0), y, px(LATERAL) - px(8.0), y + alto);
        let z = Zona::Lugar(l.ruta.clone());
        let mut col = t(0.92);
        if l.ruta == actual {
            // Lo elegido se marca como en todo Vantel, segun el tema.
            col = crate::caracter::marcar(dc, r, e.dpi, c.tinta, c.acento, 1.0).1;
        } else if e.hover.as_ref() == Some(&z) || e.soltar_en.as_ref() == Some(&z) {
            caja(dc, r, px(crate::caracter::radio(8.0)), t(0.05));
        }
        if e.soltar_en.as_ref() == Some(&z) {
            borde(dc, r, px(crate::caracter::radio(6.0)), c.acento, px(1.5));
        }
        let iq = rect(r.left + px(10.0), r.top + px(6.0), r.left + px(30.0), r.top + px(26.0));
        // Sobre un bloque lleno el color propio del icono no se leeria.
        let lleno = l.ruta == actual && crate::caracter::actual().seleccion == crate::caracter::Seleccion::Solida;
        iconos::glifo(dc, dw, ch, iq, px(15.0), if lleno { col } else { iconos::color(rgb, 1.0) });
        let rt = rect(r.left + px(38.0), r.top + px(2.0), r.right - px(6.0), r.top + px(30.0));
        let editando = matches!(&e.foco, Foco::Etiqueta(i) if super::vistas::etiqueta(*i) == l.ruta) || matches!(&e.foco, Foco::Unidad(u) if *u == l.ruta);
        if editando {
            caja(dc, rt, px(4.0), c.superficie);
            borde(dc, rt, px(4.0), c.acento, px(1.5));
            campo(dc, e, &fs.txt, rect(rt.left + px(2.0), rt.top, rt.right - px(2.0), rt.bottom), c.tinta, c.acento);
        } else if let Some((_, nuevo)) = e.unidad_cambiando.as_ref().filter(|(u, _)| *u == l.ruta) {
            // Windows tarda en renombrar algunas unidades: se avisa que se esta trabajando.
            let puntos = ".".repeat(1 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() / 400 % 3) as usize);
            if let Some(f) = fs.txt.as_ref() {
                render::draw_text(dc, f, &format!("{nuevo}  ·  {}{puntos}", crate::i18n::tr("cambiando")), rt, con_a(c.acento, 0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        } else if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, &l.nombre, rt, col, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if e.unidad_cambiando.as_ref().is_some_and(|(u, _)| *u == l.ruta) {
            // Barra que va y viene mientras dura el cambio.
            let bar = rect(r.left + px(38.0), r.top + px(31.0), r.right - px(10.0), r.top + px(35.0));
            caja(dc, bar, px(2.0), t(0.12));
            let ancho = (bar.right - bar.left) * 0.3;
            let k = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() % 1400) as f32 / 1400.0;
            let x = bar.left + (bar.right - bar.left - ancho) * (1.0 - (k * 2.0 - 1.0).abs());
            caja(dc, rect(x, bar.top, x + ancho, bar.bottom), px(2.0), c.acento);
        } else if let Some(u) = l.uso {
            let bar = rect(r.left + px(38.0), r.top + px(31.0), r.right - px(10.0), r.top + px(35.0));
            caja(dc, bar, px(2.0), t(0.12));
            let col = if u > 0.9 { c.peligro } else { c.acento };
            caja(dc, rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * u.clamp(0.0, 1.0), bar.bottom), px(2.0), col);
        }
        zonas.push((z, r));
        alto + px(2.0)
    };

    // Inicio: carpeta personal y carpetas conocidas.
    let (a, abierta) = seccion(zonas, 0, crate::i18n::tr("Inicio"), ly);
    ly += a;
    if abierta {
        let eq = Lugar { nombre: crate::i18n::tr("Este equipo").into(), ruta: super::vistas::equipo(), detalle: "equipo".into(), uso: None, bytes: None };
        let (ch, col) = iconos::de_lugar("equipo");
        ly += fila(zonas, &eq, ly, ch, col);
        let casa = Lugar { nombre: crate::i18n::tr("Carpeta personal").into(), ruta: datos::inicio(), detalle: "casa".into(), uso: None, bytes: None };
        let (ch, col) = iconos::de_lugar("casa");
        ly += fila(zonas, &casa, ly, ch, col);
        for l in &e.favoritos {
            let (ch, col) = iconos::de_lugar(&l.detalle);
            ly += fila(zonas, l, ly, ch, col);
        }
    }
    if !e.fijados.is_empty() {
        ly += px(6.0);
        let (a, abierta) = seccion(zonas, 1, crate::i18n::tr("Anclados"), ly);
        ly += a;
        if abierta {
            for l in &e.fijados {
                let (ch, col) = iconos::de_lugar(&l.detalle);
                ly += fila(zonas, l, ly, ch, col);
            }
        }
    }
    ly += px(6.0);
    let (a, abierta) = seccion(zonas, 2, crate::i18n::tr("Accesos"), ly);
    ly += a;
    if abierta {
        for (r, clase) in [(super::vistas::recientes(), "recientes"), (super::vistas::frecuentes(), "frecuentes")] {
            let l = Lugar { nombre: datos::nombre_de(&r), ruta: r, detalle: String::new(), uso: None, bytes: None };
            let (ch, col) = iconos::de_lugar(clase);
            ly += fila(zonas, &l, ly, ch, col);
        }
    }
    ly += px(6.0);
    let (a, abierta) = seccion(zonas, 3, crate::i18n::tr("Dispositivos y unidades"), ly);
    ly += a;
    if abierta {
        for l in e.unidades.iter().chain(&e.nubes) {
            let (ch, col) = iconos::de_lugar(&l.detalle);
            ly += fila(zonas, l, ly, ch, col);
        }
        let rp = rect(px(8.0), ly, px(LATERAL) - px(8.0), ly + px(32.0));
        if e.hover == Some(Zona::Papelera) || e.soltar_en == Some(Zona::Papelera) {
            caja(dc, rp, px(crate::caracter::radio(6.0)), t(0.07));
        }
        if e.soltar_en == Some(Zona::Papelera) {
            borde(dc, rp, px(crate::caracter::radio(6.0)), c.peligro, px(1.5));
        }
        let (ch, col) = iconos::de_lugar("papelera");
        iconos::glifo(dc, dw, ch, rect(rp.left + px(10.0), rp.top + px(6.0), rp.left + px(30.0), rp.top + px(26.0)), px(15.0), iconos::color(col, 1.0));
        if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, crate::i18n::tr("Papelera"), rect(rp.left + px(38.0), rp.top, rp.right, rp.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((Zona::Papelera, rp));
        ly += px(34.0);
    }
    ly += px(6.0);
    let (a, abierta) = seccion(zonas, 4, crate::i18n::tr("Etiquetas"), ly);
    ly += a;
    if abierta {
        for (i, col) in e.colores_etiquetas.iter().enumerate() {
            if *col == 0 {
                continue;
            }
            let nombre = e.nombres_etiquetas.get(i).cloned().unwrap_or_default();
            let l = Lugar { nombre, ruta: super::vistas::etiqueta(i), detalle: String::new(), uso: None, bytes: None };
            ly += fila(zonas, &l, ly, '\u{E8EC}', *col);
        }
        // Crear una etiqueta nueva.
        let l = Lugar { nombre: crate::i18n::tr("Nueva etiqueta").into(), ruta: PathBuf::from("vantel:nueva-etiqueta"), detalle: String::new(), uso: None, bytes: None };
        ly += fila(zonas, &l, ly, '\u{E710}', 0x8B8D98);
    }
    dc.PopAxisAlignedClip();
    // Alto total (para limitar el desplazamiento del panel lateral).
    LAT_ALTO.with(|h| h.set(ly + e.lat_scroll - yl + px(12.0)));
}

thread_local! {
    pub(super) static LAT_ALTO: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// Pildoras de las etiquetas de un elemento (de derecha a izquierda desde `x1`). Devuelve el ancho usado.
unsafe fn pildoras(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, marcas: &[u8], x1: f32, cy: f32, max_ancho: f32) -> f32 {
    let px = |v: f32| v * e.dpi;
    let Some(f) = fs.peq.as_ref() else { return 0.0 };
    let mut x = x1;
    for m in marcas.iter().rev() {
        let i = *m as usize;
        let Some(rgb) = e.colores_etiquetas.get(i).filter(|c| **c != 0) else { continue };
        let nombre = e.nombres_etiquetas.get(i).cloned().unwrap_or_default();
        let w = (render::medir(&e.gpu.dwrite, f, &nombre) + px(22.0)).min(px(96.0));
        if x1 - (x - w) > max_ancho {
            break;
        }
        let r = rect(x - w, cy - px(9.0), x, cy + px(9.0));
        caja(dc, r, px(crate::caracter::radio(9.0)), iconos::color(*rgb, 0.20));
        caja(dc, rect(r.left + px(7.0), cy - px(3.0), r.left + px(13.0), cy + px(3.0)), px(3.0), iconos::color(*rgb, 1.0));
        render::draw_text(dc, f, &nombre, rect(r.left + px(16.0), r.top, r.right - px(6.0), r.bottom), iconos::color(*rgb, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        x -= w + px(4.0);
    }
    x1 - x
}

/// Un panel de archivos: cabecera de columnas y la lista o la cuadricula.
/// «Este equipo»: tarjetas de las carpetas del usuario y de cada unidad con su espacio.
unsafe fn pagina_equipo(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, ap: D2D_RECT_F, scroll: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let dw = &e.gpu.dwrite;
    let x0 = ap.left + px(20.0);
    let x1 = ap.right - px(20.0);
    let mut y = ap.top + px(14.0) - scroll;
    let titulo = |y: f32, s: &str| {
        if let Some(f) = fs.negrita.as_ref() {
            render::draw_text(dc, f, s, rect(x0, y, x1, y + px(26.0)), t(0.8), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    };
    let rejilla = |ancho_min: f32| {
        let disp = x1 - x0;
        let n = ((disp + px(10.0)) / (ancho_min + px(10.0))).floor().max(1.0);
        (n as usize, (disp - px(10.0) * (n - 1.0)) / n)
    };

    // Carpetas
    titulo(y, crate::i18n::tr("Carpetas"));
    y += px(34.0);
    let mut carpetas = vec![Lugar { nombre: crate::i18n::tr("Carpeta personal").into(), ruta: datos::inicio(), detalle: "casa".into(), uso: None, bytes: None }];
    carpetas.extend(e.favoritos.iter().cloned());
    let (n, ancho) = rejilla(px(190.0));
    let alto = px(58.0);
    for (k, l) in carpetas.iter().enumerate() {
        let (col, fil) = (k % n, k / n);
        let r = rect(x0 + col as f32 * (ancho + px(10.0)), y + fil as f32 * (alto + px(10.0)), x0 + col as f32 * (ancho + px(10.0)) + ancho, y + fil as f32 * (alto + px(10.0)) + alto);
        let z = Zona::Lugar(l.ruta.clone());
        caja(dc, r, px(crate::caracter::radio(10.0)), t(if e.hover.as_ref() == Some(&z) { 0.09 } else { 0.045 }));
        let (ch, rgb) = iconos::de_lugar(&l.detalle);
        let fondo = rect(r.left + px(10.0), r.top + px(11.0), r.left + px(46.0), r.top + px(47.0));
        caja(dc, fondo, px(crate::caracter::radio(8.0)), iconos::color(rgb, 0.16));
        iconos::glifo(dc, dw, ch, fondo, px(18.0), iconos::color(rgb, 1.0));
        if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, &l.nombre, rect(r.left + px(58.0), r.top, r.right - px(8.0), r.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((z, r));
    }
    y += ((carpetas.len() + n - 1) / n) as f32 * (alto + px(10.0)) + px(18.0);

    // Unidades
    titulo(y, crate::i18n::tr("Dispositivos y unidades"));
    y += px(34.0);
    let (n, ancho) = rejilla(px(280.0));
    let alto = px(92.0);
    for (k, l) in e.unidades.iter().enumerate() {
        let (col, fil) = (k % n, k / n);
        let rx = x0 + col as f32 * (ancho + px(10.0));
        let ry = y + fil as f32 * (alto + px(10.0));
        let r = rect(rx, ry, rx + ancho, ry + alto);
        let z = Zona::Lugar(l.ruta.clone());
        caja(dc, r, px(crate::caracter::radio(12.0)), t(if e.hover.as_ref() == Some(&z) { 0.09 } else { 0.045 }));
        borde(dc, r, px(crate::caracter::radio(12.0)), t(0.06), px(1.0));
        let (ch, rgb) = iconos::de_lugar(&l.detalle);
        let fondo = rect(r.left + px(14.0), r.top + px(16.0), r.left + px(58.0), r.top + px(60.0));
        caja(dc, fondo, px(crate::caracter::radio(10.0)), iconos::color(rgb, 0.16));
        iconos::glifo(dc, dw, ch, fondo, px(22.0), iconos::color(rgb, 1.0));
        let tx = r.left + px(72.0);
        if let Some(f) = fs.txt.as_ref() {
            render::draw_text(dc, f, &l.nombre, rect(tx, r.top + px(12.0), r.right - px(14.0), r.top + px(36.0)), t(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        if let Some(u) = l.uso {
            let bar = rect(tx, r.top + px(44.0), r.right - px(16.0), r.top + px(50.0));
            caja(dc, bar, px(3.0), t(0.12));
            let colb = if u > 0.9 { c.peligro } else { c.acento };
            caja(dc, rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * u.clamp(0.0, 1.0), bar.bottom), px(3.0), colb);
        }
        if let (Some((libre, total)), Some(f)) = (l.bytes, fs.peq.as_ref()) {
            let s = crate::i18n::fmt("{} libres de {}", &[&datos::tamano(libre), &datos::tamano(total)]);
            render::draw_text(dc, f, &s, rect(tx, r.top + px(56.0), r.right - px(14.0), r.top + px(78.0)), t(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        zonas.push((z, r));
    }
}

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
    let cub = cubeta(e);
    let dw = &e.gpu.dwrite;

    if doble && activo {
        // Panel activo: contorno suave del acento y su linea arriba; el otro queda apenas velado.
        borde(dc, rect(ap.left + px(3.5), ap.top + px(0.5), ap.right - px(3.5), ap.bottom - px(3.5)), px(crate::caracter::radio(10.0)), con_a(c.acento, 0.28), px(1.0));
        caja(dc, rect(ap.left + px(14.0), ap.top + px(1.0), ap.right - px(14.0), ap.top + px(3.0)), px(1.0), c.acento);
    } else if doble {
        caja(dc, rect(ap.left + px(3.0), ap.top, ap.right - px(3.0), ap.bottom - px(3.0)), px(crate::caracter::radio(10.0)), if c.claro { rgba(0.0, 0.0, 0.0, 0.025) } else { rgba(0.0, 0.0, 0.0, 0.12) });
    }
    if doble {
        if let Some(f) = fs.tit.as_ref() {
            let nombre = datos::nombre_de(p.ruta());
            render::draw_text(dc, f, &nombre, rect(ap.left + px(14.0), ap.top, ap.right - px(14.0), ap.top + px(CABECERA)), t(if activo { 0.85 } else { 0.5 }), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    if super::vistas::es_equipo(p.ruta()) {
        pagina_equipo(e, dc, fs, c, zonas, ap, p.scroll);
        return;
    }

    let en_col = super::en_columnas(e);
    if en_col {
        columnas_vecinas(e, dc, fs, c, zonas, ap);
    }
    let ap = if en_col { rect(lista_r.left, ap.top, lista_r.right, ap.bottom) } else { ap };

    // ---- Cabecera de columnas (se esconden las que no caben) ----
    let ancho = ap.right - ap.left;
    let x_tam = if en_col { ap.right - px(14.0) } else { ap.right - px(COL_TAM) - px(16.0) };
    let con_tipo = !grande && !en_col && ancho > px(640.0);
    let con_fecha = !grande && !en_col && ancho > px(470.0);
    let con_det = con_tipo && e.cfg.explorador.col_detalles && ancho > px(860.0);
    let x_det = if con_det { x_tam - px(COL_DET) } else { x_tam };
    let x_tipo = if con_tipo { x_det - px(COL_TIPO) } else { x_det };
    let x_fecha = if con_fecha { x_tipo - px(COL_FECHA) } else { x_tipo };
    if !grande {
        let mut cols = vec![(Columna::Nombre, crate::i18n::tr("Nombre"), ap.left + px(14.0), x_fecha)];
        if con_fecha {
            cols.push((Columna::Fecha, crate::i18n::tr("Fecha de modificación"), x_fecha, x_tipo));
        }
        if con_tipo {
            cols.push((Columna::Tipo, crate::i18n::tr("Tipo"), x_tipo, x_det));
        }
        if !en_col {
            cols.push((Columna::Tam, crate::i18n::tr("Tamaño"), x_tam, ap.right - px(16.0)));
        }
        if let (true, Some(f)) = (con_det, fs.peq.as_ref()) {
            render::draw_text(dc, f, crate::i18n::tr("Detalles"), rect(x_det, ap.top, x_tam - px(8.0), ap.top + px(CABECERA)), t(0.62), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let yc = ap.top;
        for (col, nombre, a, b) in cols.iter() {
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
    }

    // ---- Elementos (solo los visibles) ----
    dc.PushAxisAlignedClip(&lista_r, D2D1_ANTIALIAS_MODE_ALIASED);
    zonas.push((Zona::Lista(lado), lista_r));
    let (desde, hasta) = visibles(e, lado);
    let renombrando = if let Foco::Renombrar(r) = &e.foco { Some(r.clone()) } else { None };
    let fila_h = alto_fila(e);
    // Titulos de los grupos.
    for (titulo, k) in &p.grupos {
        let y = lista_r.top + super::lugar(e, lado, *k).1 - p.scroll - px(super::grupos::TITULO) + if grande { px(6.0) } else { 0.0 };
        if y > lista_r.bottom || y + px(super::grupos::TITULO) < lista_r.top {
            continue;
        }
        if let Some(f) = fs.tit.as_ref() {
            let r = rect(ap.left + px(16.0), y + px(6.0), ap.right - px(20.0), y + px(30.0));
            render::draw_text(dc, f, titulo, r, c.acento, DWRITE_TEXT_ALIGNMENT_LEADING);
            let w = render::medir(dw, f, titulo) + px(12.0);
            caja(dc, rect(r.left + w, (r.top + r.bottom) / 2.0, r.right, (r.top + r.bottom) / 2.0 + px(1.0)), 0.0, t(0.10));
        }
    }
    for k in desde..hasta {
        let i = p.vista[k];
        let it = &p.items[i];
        let r = celda(e, lado, k);
        let sel = p.sel.contains(&i);
        let z = Zona::Fila(lado, k);
        let destino = e.soltar_en.as_ref() == Some(&z);
        let rad = px(crate::caracter::radio(8.0));
        if sel {
            // Seleccion: velo del acento y, en la lista, su marca al costado (como el menu lateral).
            caja(dc, r, rad, con_a(c.acento, if activo { if c.claro { 0.14 } else { 0.18 } } else { 0.08 }));
            if !grande && activo && matches!(crate::caracter::actual().seleccion, crate::caracter::Seleccion::Marca | crate::caracter::Seleccion::Filo) {
                caja(dc, rect(r.left + px(1.0), r.top + px(7.0), r.left + px(4.0), r.bottom - px(7.0)), px(1.5), c.acento);
            }
        } else if hover.as_ref() == Some(&z) || destino {
            caja(dc, r, rad, t(0.05));
        }
        if destino {
            borde(dc, r, rad, c.acento, px(1.5));
        } else if p.foco == Some(k) && e.foco == Foco::Lista && activo {
            borde(dc, r, rad, con_a(c.acento, 0.38), px(1.0));
        }
        let a = if e.cortados.contains(&it.ruta) { 0.4 } else if it.oculto || it.sistema { 0.55 } else { 1.0 };
        let nombre = if !it.dir && !e.cfg.explorador.extensiones && !it.ext.is_empty() { it.nombre[..it.nombre.len() - it.ext.len() - 1].to_string() } else { it.nombre.clone() };
        let clave_bm = bitmap_de(it, grande, cub).map(|x| x.0);
        let bm = clave_bm.as_ref().and_then(|k| e.iconos.get(k).cloned().flatten());
        let marcas = super::biblioteca::etiquetas_de(&e.etiquetas, &it.ruta);
        if grande {
            let lado_m = tam_icono(e) * e.dpi;
            let cx = (r.left + r.right) / 2.0;
            let caja_m = rect(cx - lado_m / 2.0, r.top + px(8.0), cx + lado_m / 2.0, r.top + px(8.0) + lado_m);
            match (&bm, clave_bm.as_ref().map(|k| k.starts_with('m')).unwrap_or(false)) {
                (Some(bm), true) => {
                    // Miniatura: ajustada abajo y centrada, con su parte util.
                    let k_ = clave_bm.clone().unwrap_or_default();
                    let util = e.recortes.get(&k_).copied().unwrap_or_else(|| {
                        let s = bm.GetSize();
                        rect(0.0, 0.0, s.width, s.height)
                    });
                    let (w0, h0) = (util.right - util.left, util.bottom - util.top);
                    let k2 = (lado_m / w0.max(1.0)).min(lado_m / h0.max(1.0));
                    let (w1, h1) = (w0 * k2, h0 * k2);
                    let dst = rect(cx - w1 / 2.0, caja_m.bottom - h1, cx + w1 / 2.0, caja_m.bottom);
                    dc.DrawBitmap(bm, Some(&dst), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&util), None);
                }
                (bm, _) => iconos::elemento(dc, dw, it, caja_m, a, c.claro, bm.as_ref()),
            }
            // Etiquetas: puntos en la esquina de arriba.
            for (n, m) in marcas.iter().enumerate() {
                let x = r.right - px(10.0) - n as f32 * px(11.0);
                if let Some(rgb) = e.colores_etiquetas.get(*m as usize).filter(|c| **c != 0) {
                    caja(dc, rect(x - px(4.5), r.top + px(6.0), x + px(4.5), r.top + px(15.0)), px(4.5), iconos::color(*rgb, 1.0));
                }
            }
            let rn = rect(r.left + px(4.0), caja_m.bottom + px(6.0), r.right - px(4.0), r.bottom - px(2.0));
            if renombrando.as_ref() == Some(&it.ruta) {
                let rc = rect(r.left - px(10.0), rn.top, r.right + px(10.0), rn.top + px(28.0));
                caja(dc, rc, px(4.0), c.superficie);
                borde(dc, rc, px(4.0), c.acento, px(1.5));
                campo(dc, e, &fs.txt, rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), c.tinta, c.acento);
            } else if let Some(f) = fs.celda.as_ref() {
                render::draw_text(dc, f, &nombre, rn, t(0.95 * a), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        } else {
            let y = r.top - px(1.0);
            let ic = (fila_h - px(10.0)).clamp(px(16.0), px(24.0));
            let iq = rect(ap.left + px(16.0), y + (fila_h - ic) / 2.0, ap.left + px(16.0) + ic, y + (fila_h + ic) / 2.0);
            iconos::elemento(dc, dw, it, iq, a, c.claro, bm.as_ref());
            let rn = rect(iq.right + px(10.0), y, x_fecha - px(10.0), y + fila_h);
            if renombrando.as_ref() == Some(&it.ruta) {
                let rc = rect(rn.left - px(4.0), y + px(3.0), rn.right, y + fila_h - px(3.0));
                caja(dc, rc, px(4.0), c.superficie);
                borde(dc, rc, px(4.0), c.acento, px(1.5));
                campo(dc, e, &fs.txt, rect(rc.left + px(4.0), rc.top, rc.right - px(4.0), rc.bottom), c.tinta, c.acento);
            } else if let Some(f) = fs.txt.as_ref() {
                let cy = (rn.top + rn.bottom) / 2.0;
                let mut usado = if marcas.is_empty() { 0.0 } else { pildoras(e, dc, fs, &marcas, rn.right, cy, (rn.right - rn.left) * 0.45) + px(8.0) };
                if let (true, Some(m), Some(fp)) = (e.cfg.explorador.git, super::git::marca(&it.ruta), fs.tit.as_ref()) {
                    let rgb = match m {
                        'A' => 0x3FB950,
                        'D' | 'U' => 0xF85149,
                        _ => 0xD29922,
                    };
                    render::draw_text(dc, fp, &m.to_string(), rect(rn.right - usado - px(16.0), rn.top, rn.right - usado, rn.bottom), iconos::color(rgb, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                    usado += px(18.0);
                }
                render::draw_text(dc, f, &nombre, rect(rn.left, rn.top, rn.right - usado, rn.bottom), t(0.95 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = fs.peq.as_ref() {
                if con_fecha {
                    render::draw_text(dc, f, &datos::fecha(it.fecha), rect(x_fecha, y, x_tipo - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if con_tipo {
                    render::draw_text(dc, f, &it.tipo(), rect(x_tipo, y, x_det - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if con_det {
                    if let Some(s) = super::extras::detalle(e.hwnd, it) {
                        dc.PushAxisAlignedClip(&rect(x_det, y, x_tam - px(4.0), y + fila_h), D2D1_ANTIALIAS_MODE_ALIASED);
                        render::draw_text(dc, f, &s, rect(x_det, y, x_tam - px(8.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
                        dc.PopAxisAlignedClip();
                    }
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
                if en_col {
                    // Una carpeta se abre hacia la derecha.
                    if it.dir {
                        simbolo(dc, &fs.sim_p, g::CHEVRON, rect(ap.right - px(26.0), y, ap.right - px(10.0), y + fila_h), t(0.45));
                    }
                } else {
                    render::draw_text(dc, f, &tam_txt, rect(x_tam, y, ap.right - px(20.0), y + fila_h), t(0.62 * a), DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
            }
        }
        zonas.push((z, r));
    }
    let total = alto_contenido(e, lado);
    let alto = lista_r.bottom - lista_r.top;
    if total > alto {
        let h = (alto * alto / total).max(px(30.0));
        let y = lista_r.top + (p.scroll / (total - alto)) * (alto - h);
        caja(dc, rect(ap.right - px(6.0), y, ap.right - px(3.0), y + h), px(1.5), t(0.25));
    }
    if e.soltar_en == Some(Zona::Lista(lado)) {
        borde(dc, rect(lista_r.left + px(3.0), lista_r.top + px(3.0), lista_r.right - px(3.0), lista_r.bottom - px(3.0)), px(crate::caracter::radio(8.0)), c.acento, px(1.5));
    }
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

/// Vista de columnas: a la izquierda la carpeta de arriba y a la derecha lo que hay en la elegida.
unsafe fn columnas_vecinas(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, ap: D2D_RECT_F) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let an = (ap.right - ap.left) / 3.0;
    let p = e.pest_ref();
    let padre = p.ruta().parent().map(Path::to_path_buf);
    let elegida = p.item_foco().filter(|i| i.dir).map(|i| i.ruta.clone());
    let fila_h = alto_fila(e);
    for (k, dir) in [(0, padre), (2, elegida)] {
        let r = rect(ap.left + an * k as f32, ap.top, ap.left + an * (k + 1) as f32, ap.bottom);
        let x = if k == 0 { r.right } else { r.left };
        caja(dc, rect(x - px(0.5), r.top + px(6.0), x + px(0.5), r.bottom - px(6.0)), 0.0, t(0.10));
        let (Some(dir), Some(f)) = (dir, fs.txt.as_ref()) else { continue };
        if let Some(ft) = fs.tit.as_ref() {
            render::draw_text(dc, ft, &datos::nombre_de(&dir), rect(r.left + px(16.0), r.top, r.right - px(10.0), r.top + px(CABECERA)), t(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let Some(v) = super::vecinas(e, &dir) else { continue };
        dc.PushAxisAlignedClip(&rect(r.left, r.top + px(CABECERA), r.right, r.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
        let caben = ((r.bottom - r.top - px(CABECERA)) / fila_h).max(1.0) as usize;
        // La carpeta en que se esta queda a la vista.
        let aqui = v.iter().position(|i| k == 0 && i.ruta == p.ruta());
        let desde = aqui.map_or(0, |i| i.saturating_sub(caben / 2)).min(v.len().saturating_sub(caben));
        for (n, it) in v.iter().enumerate().skip(desde).take(caben + 1) {
            let y = r.top + px(CABECERA) + (n - desde) as f32 * fila_h;
            let rf = rect(r.left + px(6.0), y + 1.0, r.right - px(8.0), y + fila_h - 1.0);
            let z = Zona::Vecina(it.ruta.clone());
            if aqui == Some(n) {
                caja(dc, rf, px(crate::caracter::radio(8.0)), con_a(c.acento, 0.12));
            } else if e.hover.as_ref() == Some(&z) {
                caja(dc, rf, px(crate::caracter::radio(8.0)), t(0.05));
            }
            let ic = (fila_h - px(10.0)).clamp(px(16.0), px(24.0));
            let iq = rect(r.left + px(16.0), y + (fila_h - ic) / 2.0, r.left + px(16.0) + ic, y + (fila_h + ic) / 2.0);
            let bm = bitmap_de(it, false, 64).and_then(|x| e.iconos.get(&x.0).cloned().flatten());
            iconos::elemento(dc, &e.gpu.dwrite, it, iq, 0.85, c.claro, bm.as_ref());
            render::draw_text(dc, f, &it.nombre, rect(iq.right + px(10.0), y, r.right - px(14.0), y + fila_h), t(0.75), DWRITE_TEXT_ALIGNMENT_LEADING);
            zonas.push((z, rf));
        }
        dc.PopAxisAlignedClip();
    }
}

/// Panel de la derecha: vista previa e informacion de lo seleccionado, y el hash.
unsafe fn panel_detalles(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32, hf: f32) {
    let ancho = ancho_detalles(e);
    if ancho <= 0.0 {
        return;
    }
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let dw = &e.gpu.dwrite;
    let area = rect(wf - ancho, px(TITULO + BARRA + HERR), wf, hf - px(super::alto_estado()));
    caja(dc, rect(area.left, area.top, area.right - px(8.0), area.bottom), 0.0, t(0.02));
    caja(dc, rect(area.left, area.top + px(8.0), area.left + px(1.0), area.bottom - px(8.0)), 0.0, t(0.07));
    dc.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
    let (x0, x1) = (area.left + px(16.0), area.right - px(14.0));
    let mut y = area.top + px(14.0);
    let Some(info) = e.det.as_ref() else {
        dc.PopAxisAlignedClip();
        return;
    };
    // Vista previa.
    let alto_prev = ((x1 - x0) * 0.75).min(px(220.0));
    let rp = rect(x0, y, x1, y + alto_prev);
    let mut dibujado = false;
    if let Some(k) = &info.mini {
        if let Some(Some(bm)) = e.iconos.get(k) {
            let util = e.recortes.get(k).copied().unwrap_or_else(|| {
                let s = bm.GetSize();
                rect(0.0, 0.0, s.width, s.height)
            });
            let (w0, h0) = (util.right - util.left, util.bottom - util.top);
            let k2 = ((rp.right - rp.left) / w0.max(1.0)).min((rp.bottom - rp.top) / h0.max(1.0)).min(2.0);
            let (w1, h1) = (w0 * k2, h0 * k2);
            let cx = (rp.left + rp.right) / 2.0;
            let cy = (rp.top + rp.bottom) / 2.0;
            dc.DrawBitmap(bm, Some(&rect(cx - w1 / 2.0, cy - h1 / 2.0, cx + w1 / 2.0, cy + h1 / 2.0)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&util), None);
            dibujado = true;
        }
    }
    if !dibujado {
        if let Some(txt) = &info.texto {
            caja(dc, rp, px(crate::caracter::radio(6.0)), t(0.05));
            dc.PushAxisAlignedClip(&rect(rp.left, rp.top, rp.right, rp.bottom - px(4.0)), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Ok(f) = render::text_format(dw, "Cascadia Mono", px(10.5), false) {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                render::draw_text(dc, &f, txt, rect(rp.left + px(8.0), rp.top + px(6.0), rp.right - px(6.0), rp.bottom - px(4.0)), t(0.75), DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
            dc.PopAxisAlignedClip();
        } else {
            let l = (rp.bottom - rp.top) * 0.62;
            let cx = (rp.left + rp.right) / 2.0;
            let cy = (rp.top + rp.bottom) / 2.0;
            let ri = rect(cx - l / 2.0, cy - l / 2.0, cx + l / 2.0, cy + l / 2.0);
            match &info.item {
                Some(it) => {
                    let bm = bitmap_de(it, false, 64).and_then(|(k, _)| e.iconos.get(&k).cloned().flatten());
                    iconos::elemento(dc, dw, it, ri, 1.0, c.claro, bm.as_ref());
                }
                None => iconos::carpeta(dc, ri, 1.0),
            }
        }
    }
    y = rp.bottom + px(14.0);
    // Nombre.
    if let Some(f) = fs.negrita.as_ref() {
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        render::draw_text(dc, f, &info.nombre, rect(x0, y, x1, y + px(42.0)), t(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    y += px(48.0);
    // Datos.
    if let Some(f) = fs.peq.as_ref() {
        for (etq, valor) in &info.filas {
            render::draw_text(dc, f, etq, rect(x0, y, x0 + px(86.0), y + px(22.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            render::draw_text(dc, f, valor, rect(x0 + px(90.0), y, x1, y + px(22.0)), t(0.88), DWRITE_TEXT_ALIGNMENT_LEADING);
            y += px(22.0);
        }
    }
    y += px(10.0);
    // Hash.
    if info.item.as_ref().map(|it| !it.dir).unwrap_or(false) {
        let es_este = e.hashes.as_ref().filter(|h| Some(&h.0) == info.item.as_ref().map(|it| &it.ruta));
        match es_este {
            Some((_, Some(v))) => {
                if let Some(f) = fs.peq.as_ref() {
                    for (k, (alg, val)) in v.iter().enumerate() {
                        let r = rect(x0 - px(6.0), y, x1, y + px(40.0));
                        let z = Zona::Herr(31 + k as u8);
                        if e.hover.as_ref() == Some(&z) {
                            caja(dc, r, px(crate::caracter::radio(5.0)), t(0.07));
                        }
                        render::draw_text(dc, f, alg, rect(x0, y + px(2.0), x1, y + px(18.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                        if let Ok(fm) = render::text_format(dw, "Cascadia Mono", px(10.0), false) {
                            render::draw_text(dc, &fm, val, rect(x0, y + px(18.0), x1 - px(4.0), y + px(38.0)), t(0.85), DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                        zonas.push((z, r));
                        y += px(42.0);
                    }
                    render::draw_text(dc, f, crate::i18n::tr("Clic en un valor para copiarlo."), rect(x0, y, x1, y + px(20.0)), t(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            Some((_, None)) => {
                if let Some(f) = fs.txt.as_ref() {
                    render::draw_text(dc, f, crate::i18n::tr("Calculando hash…"), rect(x0, y, x1, y + px(34.0)), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            None => {
                let r = rect(x0, y, x1, y + px(34.0));
                let z = Zona::Herr(30);
                caja(dc, r, px(crate::caracter::radio(6.0)), t(if e.hover.as_ref() == Some(&z) { 0.12 } else { 0.07 }));
                if let Some(f) = fs.txt.as_ref() {
                    render::draw_text(dc, f, crate::i18n::tr("Calcular hash (MD5, SHA-1, SHA-256)"), r, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push((z, r));
            }
        }
    }
    dc.PopAxisAlignedClip();
}

/// Barra flotante al elegir varios: cuantos son, cuanto pesan y que hacer con todos.
fn barra_masa(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>) {
    if !super::hay_barra(e, e.lado) || e.marco.is_some() {
        return;
    }
    let Some(f) = fs.txt.as_ref() else { return };
    let px = |v: f32| v * e.dpi;
    let a = area_panel(e, e.lado);
    let p = e.pest_ref();
    let bytes: u64 = p.sel.iter().filter_map(|i| p.items.get(*i)).filter(|x| !x.dir).map(|x| x.tam).sum();
    let mut s = crate::i18n::fmt("{} elementos", &[&p.sel.len()]);
    if bytes > 0 {
        s.push_str(&format!(" · {}", datos::tamano(bytes)));
    }
    let convierte = p.sel.iter().filter_map(|i| p.items.get(*i)).any(|x| !x.dir && crate::convertir::se_puede(std::path::Path::new(&x.nombre)));
    let mut ids = vec![(40u8, '\u{E8C8}'), (41, '\u{E8C6}'), (42, '\u{E8AC}')];
    if convierte {
        ids.push((43, '\u{E8AB}'));
    }
    ids.extend([(44, '\u{F012}'), (45, '\u{E72D}'), (46, '\u{E74D}'), (47, '\u{E711}')]);
    let botones = px(38.0) * ids.len() as f32;
    // En un panel angosto se muestran solo los botones.
    let mut letra = render::medir(&e.gpu.dwrite, f, &s) + px(30.0);
    if letra + botones + px(40.0) > a.right - a.left {
        letra = px(6.0);
    }
    let an = letra + botones + px(8.0);
    let x = ((a.left + a.right - an) / 2.0).max(a.left);
    let r = rect(x, a.bottom - px(58.0), x + an, a.bottom - px(14.0));
    // Opaca y apenas mas clara que la ventana, para leerse sobre los archivos.
    caja(dc, rect(r.left, r.top + px(2.0), r.right, r.bottom + px(3.0)), px(13.0), rgba(0.0, 0.0, 0.0, 0.25));
    caja(dc, r, px(crate::caracter::radio(12.0)), D2D1_COLOR_F { a: 1.0, ..c.superficie });
    caja(dc, r, px(crate::caracter::radio(12.0)), con_a(c.tinta, 0.07));
    borde(dc, r, px(crate::caracter::radio(12.0)), con_a(c.tinta, 0.14), 1.0);
    if letra > px(10.0) {
        render::draw_text(dc, f, &s, rect(r.left + px(16.0), r.top, r.left + letra, r.bottom), con_a(c.tinta, 0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    let mut bx = r.left + letra;
    for (id, ch) in ids {
        let rb = rect(bx, r.top + px(5.0), bx + px(36.0), r.bottom - px(5.0));
        let z = Zona::Herr(id);
        let sobre = e.hover.as_ref() == Some(&z);
        if sobre {
            caja(dc, rb, px(crate::caracter::radio(8.0)), con_a(c.tinta, 0.10));
        }
        simbolo(dc, &fs.sim_g, ch, rb, if id == 46 && sobre { c.peligro } else { con_a(c.tinta, if sobre { 1.0 } else { 0.8 }) });
        zonas.push((z, rb));
        bx += px(38.0);
    }
    // El resto de la barra no deja pasar el clic a la fila de abajo.
    zonas.push((Zona::Herr(255), r));
}

unsafe fn estado(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32, hf: f32) {
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let lx = px(LATERAL);
    let ye = hf - px(super::alto_estado());
    caja(dc, rect(lx + px(12.0), ye, wf - px(20.0), ye + px(1.0)), 0.0, t(0.06));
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
    if let Some(g) = Some(()).filter(|_| e.cfg.explorador.git).and_then(|_| super::git::resumen(p.ruta())) {
        s.push_str(&format!("   ·   ⎇ {g}"));
    }
    render::draw_text(dc, f, &s, rect(lx + px(16.0), ye, wf * 0.55, hf), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
    // Copia o movimiento en curso: barra de avance a la derecha de la barra de estado.
    if let Some((frac, texto)) = super::ops::avance() {
        let pausa = super::ops::PAUSA.load(std::sync::atomic::Ordering::Relaxed);
        let texto = if pausa { crate::i18n::tr("En pausa").to_string() } else { texto };
        // Un boton para pausar y seguir.
        let rb = rect(wf - px(40.0), ye + px(3.0), wf - px(14.0), hf - px(3.0));
        let z = Zona::Herr(50);
        caja(dc, rb, px(crate::caracter::radio(6.0)), t(if e.hover.as_ref() == Some(&z) { 0.14 } else { 0.06 }));
        simbolo(dc, &fs.sim, if pausa { '\u{E768}' } else { '\u{E769}' }, rb, t(0.9));
        zonas.push((z, rb));
        let ancho = px(180.0);
        let xb = wf - px(50.0) - ancho;
        let yb = ye + (hf - ye) / 2.0 - px(3.0);
        caja(dc, rect(xb, yb, xb + ancho, yb + px(6.0)), px(3.0), t(0.12));
        caja(dc, rect(xb, yb, xb + ancho * frac.clamp(0.0, 1.0), yb + px(6.0)), px(3.0), c.acento);
        render::draw_text(dc, f, &format!("{texto}  {:.0} %", frac * 100.0), rect(wf * 0.4, ye, xb - px(10.0), hf), t(0.8), DWRITE_TEXT_ALIGNMENT_TRAILING);
        return;
    }
    if let Some((m, cuando, error)) = &e.aviso {
        if cuando.elapsed().as_secs() < 6 {
            render::draw_text(dc, f, m, rect(wf * 0.45, ye, wf - px(16.0), hf), if *error { c.peligro } else { c.acento }, DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }
}

/// Barra de abajo del modo selector: nombre del archivo, Guardar/Abrir y Cancelar.
fn barra_selector(e: &Ex, dc: &ID2D1DeviceContext, fs: &Fuentes, c: &Colores, zonas: &mut Vec<(Zona, D2D_RECT_F)>, wf: f32, hf: f32) {
    let Some(s) = super::selector() else { return };
    let px = |v: f32| v * e.dpi;
    let t = |a: f32| con_a(c.tinta, a);
    let lx = px(LATERAL);
    let ye = hf - px(super::alto_estado());
    caja(dc, rect(lx, ye, wf, ye + px(1.0)), 0.0, t(0.10));
    let Some(f) = fs.txt.as_ref() else { return };
    let (y0, y1) = (ye + px(14.0), hf - px(14.0));
    render::draw_text(dc, f, crate::i18n::tr("Nombre"), rect(lx + px(18.0), y0, lx + px(90.0), y1), t(0.7), DWRITE_TEXT_ALIGNMENT_LEADING);
    let ancho_b = px(110.0);
    let rc = rect(wf - px(16.0) - ancho_b, y0, wf - px(16.0), y1);
    let ra = rect(rc.left - px(10.0) - ancho_b, y0, rc.left - px(10.0), y1);
    let rn = rect(lx + px(90.0), y0, ra.left - px(16.0), y1);
    let enfocado = e.foco == Foco::Nombre;
    caja(dc, rn, px(crate::caracter::radio(6.0)), if enfocado { con_a(c.acento, 0.9) } else { t(0.22) });
    caja(dc, rect(rn.left + px(1.0), rn.top + px(1.0), rn.right - px(1.0), rn.bottom - px(1.0)), px(crate::caracter::radio(5.0)), c.superficie);
    if enfocado {
        campo(dc, e, &fs.txt, rect(rn.left + px(4.0), rn.top, rn.right - px(4.0), rn.bottom), c.tinta, c.acento);
    } else {
        let (txt, al) = if e.nombre.is_empty() { (crate::i18n::tr(if s.guardar { "Escribe un nombre…" } else { "Elige un archivo…" }).to_string(), 0.4) } else { (e.nombre.clone(), 0.95) };
        render::draw_text(dc, f, &txt, rect(rn.left + px(10.0), rn.top, rn.right - px(8.0), rn.bottom), t(al), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    zonas.push((Zona::SelNombre, rn));
    let sobre = |z: &Zona| e.hover.as_ref() == Some(z);
    caja(dc, ra, px(crate::caracter::radio(6.0)), if sobre(&Zona::SelAceptar) { con_a(c.acento, 0.85) } else { c.acento });
    render::draw_text(dc, f, crate::i18n::tr(if s.guardar { "Guardar" } else { "Abrir" }), ra, crate::tema::sobre(c.acento), DWRITE_TEXT_ALIGNMENT_CENTER);
    zonas.push((Zona::SelAceptar, ra));
    caja(dc, rc, px(crate::caracter::radio(6.0)), if sobre(&Zona::SelCancelar) { t(0.14) } else { t(0.08) });
    render::draw_text(dc, f, crate::i18n::tr("Cancelar"), rc, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
    zonas.push((Zona::SelCancelar, rc));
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

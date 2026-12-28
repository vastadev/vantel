//! Leer y trabajar un PDF con el mouse: elegir texto, resaltarlo, comentar, llenar formularios y el
//! panel con las paginas en chico.
//!
//! Apretar sobre una letra elige texto; apretar en cualquier otra parte mueve la pagina, como siempre.

use super::extra::TextoEn;
use super::marcas::{self, CampoForm, Letra, Marca, TipoCampo, TipoMarca, Valor};
use super::navegar::{en_pagina, rect_pagina, Edicion, Uso};
use super::*;

/// Colores para resaltar.
pub const COLORES: [u32; 4] = [0xFFD400, 0x5BD975, 0x4AB4FF, 0xFF8AC2];

/// Un lugar entre dos letras: (pagina, cuantas letras quedan antes).
pub type Lugar = (i32, usize);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sel {
    pub a: Lugar,
    pub b: Lugar,
}

/// Mientras se elige con el boton apretado.
#[derive(Clone, Copy, Debug)]
pub struct Eligiendo {
    /// 1 letras, 2 palabras, 3 lineas.
    paso: u8,
    /// Lo que quedo elegido al apretar.
    base: Sel,
}

fn letras(v: &Visor, pag: i32) -> &[Letra] {
    v.letras.get(&pag).map(|l| l.as_slice()).unwrap_or(&[])
}

/// Lo elegido, por pagina: (pagina, desde, hasta).
pub fn trozos(v: &Visor) -> Vec<(i32, usize, usize)> {
    let Some(s) = v.sel else { return Vec::new() };
    let (a, b) = if s.a <= s.b { (s.a, s.b) } else { (s.b, s.a) };
    (a.0..=b.0)
        .filter_map(|p| {
            let n = letras(v, p).len();
            let (x, y) = (if p == a.0 { a.1.min(n) } else { 0 }, if p == b.0 { b.1.min(n) } else { n });
            (x < y).then_some((p, x, y))
        })
        .collect()
}

pub fn texto(v: &Visor) -> String {
    trozos(v).iter().map(|(p, a, b)| marcas::texto(&letras(v, *p)[*a..*b])).collect::<Vec<_>>().join("\n")
}

/// La pagina mas cercana a un punto de la ventana y donde cae en ella, sin salirse.
fn pagina_cerca(v: &Visor, x: f32, y: f32) -> Option<(i32, f32, f32)> {
    if let Some(p) = en_pagina(v, x, y) {
        return Some(p);
    }
    let a = area(v);
    let lejos = |r: &D2D_RECT_F| (r.left - x).max(x - r.right).max(0.0) + (r.top - y).max(y - r.bottom).max(0.0) * 3.0;
    let (_, r) = (0..v.tams.len() as i32).filter_map(|i| rect_pagina(v, i).map(|r| (i, r))).filter(|(_, r)| r.bottom > a.top - 50.0 && r.top < a.bottom + 50.0).min_by(|p, q| lejos(&p.1).total_cmp(&lejos(&q.1)))?;
    en_pagina(v, x.clamp(r.left + 1.0, r.right - 1.0), y.clamp(r.top + 1.0, r.bottom - 1.0))
}

/// La letra bajo el mouse: (pagina, letra, lugar mas cercano entre letras, esta justo encima).
fn letra_en(v: &Visor, x: f32, y: f32, justo: bool) -> Option<(i32, usize, usize, bool)> {
    let (pag, p, q) = if justo { en_pagina(v, x, y) } else { pagina_cerca(v, x, y) }?;
    let t = v.tams.get(pag as usize)?;
    let l = letras(v, pag);
    let (i, encima) = marcas::cerca(l, p, q, t.h / t.w.max(1.0))?;
    let r = l[i].r;
    Some((pag, i, if p > (r[0] + r[2]) / 2.0 { i + 1 } else { i }, encima))
}

pub fn sobre_texto(v: &Visor, x: f32, y: f32) -> bool {
    !v.editando && letra_en(v, x, y, true).is_some_and(|l| l.3)
}

fn dentro(r: &[f32; 4], p: f32, q: f32) -> bool {
    p >= r[0] && p <= r[2] && q >= r[1] && q <= r[3]
}

pub fn marca_en(v: &Visor, x: f32, y: f32) -> Option<(i32, Marca)> {
    let (pag, p, q) = en_pagina(v, x, y)?;
    // La de mas arriba es la ultima.
    v.marcas.get(&pag)?.iter().rev().find(|m| m.rects.iter().any(|r| dentro(r, p, q))).map(|m| (pag, m.clone()))
}

pub fn campo_en(v: &Visor, x: f32, y: f32) -> Option<(i32, CampoForm)> {
    let (pag, p, q) = en_pagina(v, x, y)?;
    v.campos.get(&pag)?.iter().find(|c| dentro(&c.rect, p, q)).map(|c| (pag, c.clone()))
}

/// Boton apretado sobre la pagina. true = se esta eligiendo texto.
pub fn apretar(x: f32, y: f32, clics: u8, shift: bool) -> bool {
    con(|v| {
        if v.editando || campo_en(v, x, y).is_some() {
            return false;
        }
        let Some((pag, i, lugar, true)) = letra_en(v, x, y, true) else {
            v.sel = None;
            return false;
        };
        if shift {
            if let Some(s) = v.sel.as_mut() {
                s.b = (pag, lugar);
                v.eligiendo_doc = Some(Eligiendo { paso: 1, base: Sel { a: s.a, b: s.a } });
                return true;
            }
        }
        let l = letras(v, pag);
        let (a, b) = match clics {
            1 => (lugar, lugar),
            2 => marcas::palabra(l, i),
            _ => marcas::linea(l, i),
        };
        let base = Sel { a: (pag, a), b: (pag, b) };
        v.sel = Some(base);
        v.eligiendo_doc = Some(Eligiendo { paso: clics.clamp(1, 3), base });
        true
    })
    .unwrap_or(false)
}

/// El mouse se movio eligiendo: crece hasta ahi, de a letras, palabras o lineas.
pub fn arrastrar(x: f32, y: f32) -> bool {
    con(|v| {
        let Some(e) = v.eligiendo_doc else { return false };
        // Cerca de los bordes el documento avanza solo.
        let a = area(v);
        let borde = 28.0 * v.dpi;
        if y < a.top + borde {
            v.scroll_obj -= (a.top + borde - y).min(borde * 2.0) * 0.6;
        } else if y > a.bottom - borde {
            v.scroll_obj += (y - a.bottom + borde).min(borde * 2.0) * 0.6;
        }
        limitar(v);
        if let Some((pag, i, lugar, _)) = letra_en(v, x, y, false) {
            let l = letras(v, pag);
            let (p, q) = match e.paso {
                1 => (lugar, lugar),
                2 => marcas::palabra(l, i),
                _ => marcas::linea(l, i),
            };
            // Hacia atras, lo elegido al apretar sigue entero.
            v.sel = Some(if (pag, p) < e.base.a { Sel { a: e.base.b, b: (pag, p) } } else { Sel { a: e.base.a, b: (pag, q) } });
        }
        true
    })
    .unwrap_or(false)
}

/// Se solto el boton. true = quedo algo elegido (si no, fue un clic).
pub fn soltar() -> bool {
    con(|v| {
        let habia = v.eligiendo_doc.take().is_some();
        if habia && trozos(v).is_empty() {
            v.sel = None;
        }
        habia && v.sel.is_some()
    })
    .unwrap_or(false)
}

pub fn copiar() -> bool {
    let Some(t) = con(|v| texto(v)).filter(|t| !t.is_empty()) else { return false };
    crate::explorador::ops::texto_poner(&t);
    con(|v| avisar(v, crate::i18n::tr("Texto copiado").into()));
    pintar();
    true
}

/// Ctrl+A: la pagina que se esta mirando.
pub fn elegir_pagina() {
    con(|v| {
        let p = pagina_actual(v);
        let n = letras(v, p).len();
        v.sel = (n > 0).then_some(Sel { a: (p, 0), b: (p, n) });
        if n == 0 {
            avisar(v, crate::i18n::tr("Esta página es una imagen. Usa Editar > Reconocer el texto de la página.").into());
        }
    });
    pintar();
}

/// Lo elegido como zonas de cada pagina.
pub fn zonas_elegidas(v: &Visor) -> Vec<(i32, Vec<[f32; 4]>)> {
    trozos(v).into_iter().map(|(p, a, b)| (p, marcas::lineas(&letras(v, p)[a..b]))).filter(|x| !x.1.is_empty()).collect()
}

/// Marca lo elegido. Con `nota`, un resaltado con comentario.
pub fn marcar(tipo: TipoMarca, color: u32, nota: String) {
    con(|v| {
        let paginas = zonas_elegidas(v);
        if !paginas.is_empty() {
            v.sel = None;
            v.cambios = true;
            let _ = v.tx.send(Pedido::Operar(motor::Op::Marcar { tipo, paginas, color, nota }));
        }
    });
    pintar();
}

/// Un boton de la barra que aparece sobre lo elegido.
pub fn boton(k: u8) {
    match k {
        0 => {
            copiar();
        }
        1..=4 => marcar(TipoMarca::Resaltado, COLORES[k as usize - 1], String::new()),
        5 => marcar(TipoMarca::Subrayado, 0xE5383B, String::new()),
        6 => marcar(TipoMarca::Tachado, 0xE5383B, String::new()),
        _ => {
            let donde = con(|v| trozos(v).first().map(|(p, a, b)| (*p, marcas::lineas(&letras(v, *p)[*a..*b]).first().copied().unwrap_or_default()))).flatten();
            if let Some((p, r)) = donde {
                escribir(p, r, "", Uso::Comentar);
            }
        }
    }
}

/// Abre el cuadro de texto sobre `rect`.
fn escribir(pag: i32, rect: [f32; 4], texto: &str, uso: Uso) {
    con(|v| {
        v.campo = Campo::con(texto);
        v.foco = Foco::Texto;
        v.cursor_vis = true;
        v.edicion = Some(Edicion { pag, x: rect[0], y: rect[1], hay: TextoEn { objeto: None, texto: texto.into(), rect }, atras: Vec::new(), adelante: Vec::new(), uso });
    });
    pintar();
}

/// Un comentario suelto donde se hizo clic con el boton derecho.
pub fn nota_en(x: f32, y: f32) {
    if let Some((pag, p, q)) = con(|v| en_pagina(v, x, y)).flatten() {
        escribir(pag, [p, q, p, q], "", Uso::Nota);
    }
}

/// Lo escrito en el cuadro, segun para que era. true = era algo de aqui.
pub fn aceptar(v: &mut Visor, e: &Edicion, texto: String) -> bool {
    let op = match e.uso {
        Uso::Texto => return false,
        Uso::Campo(indice) if texto != e.hay.texto => motor::Op::Llenar { pag: e.pag, indice, valor: Valor::Texto(texto) },
        Uso::EditarNota(indice) if texto != e.hay.texto => motor::Op::Anotar { pag: e.pag, indice, nota: texto },
        Uso::Nota if !texto.trim().is_empty() => motor::Op::Marcar { tipo: TipoMarca::Nota, paginas: vec![(e.pag, vec![e.hay.rect])], color: COLORES[0], nota: texto },
        Uso::Comentar => {
            let paginas = zonas_elegidas(v);
            v.sel = None;
            if paginas.is_empty() || texto.trim().is_empty() {
                return true;
            }
            motor::Op::Marcar { tipo: TipoMarca::Resaltado, paginas, color: COLORES[0], nota: texto }
        }
        _ => return true,
    };
    v.cambios = true;
    let _ = v.tx.send(Pedido::Operar(op));
    true
}

/// Un clic sin arrastrar: campos y marcas. true = habia algo.
pub fn clic(x: f32, y: f32) -> bool {
    if let Some((pag, c)) = con(|v| campo_en(v, x, y).filter(|_| !v.editando)).flatten() {
        llenar(pag, &c);
        return true;
    }
    if let Some((pag, m)) = con(|v| marca_en(v, x, y).filter(|_| !v.editando)).flatten() {
        menu_marca(pag, &m);
        return true;
    }
    false
}

fn llenar(pag: i32, c: &CampoForm) {
    match c.tipo {
        TipoCampo::Casilla | TipoCampo::Opcion => {
            con(|v| v.cambios = true);
            operar(motor::Op::Llenar { pag, indice: c.indice, valor: Valor::Alternar });
        }
        TipoCampo::Texto => escribir(pag, c.rect, &c.valor, Uso::Campo(c.indice)),
        TipoCampo::Lista => {
            let ops: Vec<(usize, String, bool)> = c.opciones.iter().enumerate().map(|(i, o)| (i + 1, o.clone(), *o == c.valor)).collect();
            if let Some(i) = emerger(&ops) {
                con(|v| v.cambios = true);
                operar(motor::Op::Llenar { pag, indice: c.indice, valor: Valor::Indice(i as i32 - 1) });
            }
        }
    }
}

/// Tab dentro de un campo: guarda y pasa al siguiente campo de texto de la pagina.
pub fn campo_siguiente(atras: bool) -> bool {
    let sig = con(|v| {
        let e = v.edicion.as_ref()?;
        let Uso::Campo(i) = e.uso else { return None };
        let l: Vec<&CampoForm> = v.campos.get(&e.pag)?.iter().filter(|c| c.tipo == TipoCampo::Texto).collect();
        let k = l.iter().position(|c| c.indice == i)?;
        let k = if atras { (k + l.len() - 1) % l.len() } else { (k + 1) % l.len() };
        Some((e.pag, l[k].clone()))
    })
    .flatten();
    let Some((pag, c)) = sig else { return false };
    navegar::terminar_texto();
    llenar(pag, &c);
    true
}

fn menu_marca(pag: i32, m: &Marca) {
    let tr = crate::i18n::tr;
    let mut ops = vec![(1, if m.nota.is_empty() { tr("Agregar un comentario…") } else { tr("Editar el comentario…") }.to_string(), false)];
    if !m.nota.is_empty() {
        ops.push((2, tr("Copiar el comentario").into(), false));
    }
    ops.push((3, tr("Quitar").into(), false));
    match emerger(&ops) {
        Some(1) => escribir(pag, m.rects[0], &m.nota, Uso::EditarNota(m.indice)),
        Some(2) => crate::explorador::ops::texto_poner(&m.nota),
        Some(3) => {
            con(|v| v.cambios = true);
            operar(motor::Op::Desmarcar { pag, indice: m.indice });
        }
        _ => {}
    }
}

/// Un menu junto al mouse. Devuelve el id elegido.
fn emerger(ops: &[(usize, String, bool)]) -> Option<usize> {
    let h = con(|v| v.hwnd)?;
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let m = CreatePopupMenu().ok()?;
        for (id, t, on) in ops {
            let _ = AppendMenuW(m, if *on { MF_STRING | MF_CHECKED } else { MF_STRING }, *id, &HSTRING::from(t.replace('&', "&&")));
        }
        let r = crate::menu::seguir_con(m, pt.x, pt.y, h, &[], false) as i32;
        let _ = DestroyMenu(m);
        (r > 0).then_some(r as usize)
    }
}

/// Lo que se ve encima de una pagina: texto elegido y campos por llenar. `r`: la pagina en la ventana.
pub fn dibujar_pagina(dc: &ID2D1DeviceContext, v: &Visor, pag: i32, r: D2D_RECT_F, acento: D2D1_COLOR_F) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let en = |q: [f32; 4], m: f32| {
        let [l, t, rr, b] = girar_rect(v, q);
        rect(r.left + l * w - m, r.top + t * h - m, r.left + rr * w + m, r.top + b * h + m)
    };
    for c in v.campos.get(&pag).into_iter().flatten() {
        // Un velo del acento dice donde se puede escribir, como en los demas lectores.
        caja(dc, en(c.rect, 1.0), 2.0 * v.dpi, con_a(acento, 0.16));
    }
    for (_, a, b) in trozos(v).into_iter().filter(|t| t.0 == pag) {
        for q in marcas::lineas(&letras(v, pag)[a..b]) {
            caja(dc, en(q, 0.5), 1.5 * v.dpi, rgba(0.20, 0.52, 1.0, 0.34));
        }
    }
}

/// La barra flotante sobre lo elegido: copiar, colores, subrayar, tachar y comentar.
pub fn dibujar_barra(dc: &ID2D1DeviceContext, v: &Visor, f_sim: &Option<IDWriteTextFormat>, tinta: D2D1_COLOR_F, fondo: D2D1_COLOR_F, zonas: &mut Vec<(Zona, D2D_RECT_F)>) {
    if v.eligiendo_doc.is_some() || v.edicion.is_some() || v.completa.is_some() || voz::activa(v) {
        return;
    }
    let Some((p, a, b)) = trozos(v).first().copied() else { return };
    let (Some(q), Some(rp)) = (marcas::lineas(&letras(v, p)[a..b]).first().copied(), rect_pagina(v, p)) else { return };
    let (d, ar) = (v.dpi, area(v));
    let [l, t, _, bb] = girar_rect(v, q);
    let (lado, n) = (32.0 * d, 8);
    let (w, h) = (lado * n as f32 + 12.0 * d, lado + 10.0 * d);
    let arriba = rp.top + t * (rp.bottom - rp.top) - h - 8.0 * d;
    let y = if arriba > ar.top + 4.0 * d { arriba } else { rp.top + bb * (rp.bottom - rp.top) + 8.0 * d };
    if y > ar.bottom || y + h < ar.top {
        return;
    }
    let x = (rp.left + l * (rp.right - rp.left)).clamp(ar.left + 6.0 * d, (ar.right - w - 6.0 * d).max(ar.left + 6.0 * d));
    let r = rect(x, y, x + w, y + h);
    let radio = crate::caracter::radio(10.0) * d;
    for (e, al) in [(5.0, 0.05), (3.0, 0.07), (1.0, 0.16)] {
        caja(dc, rect(r.left - e * d, r.top - e * d + 2.0 * d, r.right + e * d, r.bottom + e * d + 2.0 * d), radio + e * d, rgba(0.0, 0.0, 0.0, al));
    }
    caja(dc, r, radio, D2D1_COLOR_F { a: 1.0, ..fondo });
    for k in 0..n as u8 {
        let bx = x + 6.0 * d + k as f32 * lado;
        let rb = rect(bx, y + 5.0 * d, bx + lado, y + 5.0 * d + lado);
        if v.hover == Some(Zona::Sel(k)) {
            caja(dc, rb, crate::caracter::radio(6.0) * d, con_a(tinta, 0.10));
        }
        if (1..=4).contains(&k) {
            let c = COLORES[k as usize - 1];
            let (cx, cy, m) = ((rb.left + rb.right) / 2.0, (rb.top + rb.bottom) / 2.0, 8.0 * d);
            caja(dc, rect(cx - m, cy - m, cx + m, cy + m), m, rgba((c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0));
        } else if let Some(f) = f_sim {
            let ch = match k {
                0 => '\u{E8C8}',
                5 => '\u{E8DC}',
                6 => '\u{EDE0}',
                _ => '\u{E90A}',
            };
            render::draw_text(dc, f, &ch.to_string(), rb, con_a(tinta, 0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        zonas.insert(0, (Zona::Sel(k), rb));
    }
}

/// El comentario de la marca bajo el mouse.
pub fn dibujar_nota(dc: &ID2D1DeviceContext, v: &Visor, f: &Option<IDWriteTextFormat>, tinta: D2D1_COLOR_F, fondo: D2D1_COLOR_F) {
    let (Some((t, x, y)), Some(f), None) = (&v.nota_sobre, f, &v.edicion) else { return };
    let (d, a) = (v.dpi, area(v));
    unsafe {
        let s: Vec<u16> = t.encode_utf16().collect();
        let Ok(l) = v.gpu.dwrite.CreateTextLayout(&s, f, 320.0 * d, 400.0 * d) else { return };
        let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let mut m = DWRITE_TEXT_METRICS::default();
        if l.GetMetrics(&mut m).is_err() {
            return;
        }
        let (w, h) = (m.widthIncludingTrailingWhitespace.min(320.0 * d) + 20.0 * d, m.height.min(400.0 * d) + 16.0 * d);
        let x = (x + 14.0 * d).min(a.right - w - 6.0 * d).max(a.left);
        let y = if y + 20.0 * d + h > a.bottom { y - h - 10.0 * d } else { y + 20.0 * d };
        for (e, al) in [(4.0, 0.06), (1.0, 0.18)] {
            caja(dc, rect(x - e * d, y - e * d + d, x + w + e * d, y + h + e * d + d), (8.0 + e) * d, rgba(0.0, 0.0, 0.0, al));
        }
        caja(dc, rect(x, y, x + w, y + h), crate::caracter::radio(8.0) * d, D2D1_COLOR_F { a: 1.0, ..fondo });
        if let Ok(b) = render::pincel(dc, &tinta) {
            dc.DrawTextLayout(D2D_POINT_2F { x: x + 10.0 * d, y: y + 8.0 * d }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Panel de paginas
// ---------------------------------------------------------------------------------------------

/// Ancho de cada miniatura y lo que ocupa su fila, sin la escala de la pantalla.
const MINI: f32 = 150.0;
const MINI_PIE: f32 = 30.0;

/// Arriba de cada miniatura (sin el desplazamiento), con el alto total al final.
fn filas_mini(v: &Visor) -> Vec<f32> {
    let mut y = 6.0 * v.dpi;
    let mut r = Vec::with_capacity(v.tams.len() + 1);
    for t in &v.tams {
        r.push(y);
        y += (MINI * v.dpi * t.h / t.w.max(1.0)).min(MINI * 2.0 * v.dpi) + MINI_PIE * v.dpi;
    }
    r.push(y);
    r
}

fn cuerpo_panel(v: &Visor) -> D2D_RECT_F {
    rect(0.0, (arriba(v) + 40.0) * v.dpi, LATERAL * v.dpi - v.dpi, tam(v.hwnd).1)
}

pub fn rueda_minis(v: &mut Visor, dy: f32) {
    let c = cuerpo_panel(v);
    let total = filas_mini(v).last().copied().unwrap_or(0.0);
    v.mini_scroll = (v.mini_scroll + dy).clamp(0.0, (total - (c.bottom - c.top)).max(0.0));
}

/// Dibuja las visibles y pide al motor las que faltan.
pub fn dibujar_minis(dc: &ID2D1DeviceContext, v: &mut Visor, f: &Option<IDWriteTextFormat>, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F, zonas: &mut Vec<(Zona, D2D_RECT_F)>) {
    let (c, d) = (cuerpo_panel(v), v.dpi);
    let filas = filas_mini(v);
    let actual = pagina_actual(v);
    let x = c.left + (c.right - c.left - MINI * d) / 2.0;
    for i in 0..v.tams.len() {
        let (y, sig) = (c.top + filas[i] - v.mini_scroll, c.top + filas[i + 1] - v.mini_scroll);
        if sig < c.top || y > c.bottom {
            continue;
        }
        let r = rect(x, y, x + MINI * d, sig - MINI_PIE * d);
        let es = actual == i as i32;
        let borde = if es { con_a(acento, 1.0) } else { con_a(tinta, if v.hover == Some(Zona::Mini(i)) { 0.45 } else { 0.18 }) };
        let g = if es { 2.5 * d } else { 1.0 * d };
        caja(dc, rect(r.left - g, r.top - g, r.right + g, r.bottom + g), 2.0 * d + g, borde);
        caja(dc, r, 1.0, rgba(1.0, 1.0, 1.0, 1.0));
        // La de antes de un cambio se queda hasta que llega la nueva.
        if v.minis_pedidas.insert(i as i32) {
            let _ = v.tx.send(Pedido::Mini { pag: i as i32, w: (r.right - r.left) as i32, h: (r.bottom - r.top) as i32 });
        }
        if let Some(b) = v.minis.get(&(i as i32)) {
            unsafe { dc.DrawBitmap(b, Some(&r), if v.mini_arrastre.is_some_and(|m| m.0 == i) { 0.45 } else { 1.0 }, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
        }
        if let Some(f) = f {
            render::draw_text(dc, f, &(i + 1).to_string(), rect(r.left, r.bottom + 2.0 * d, r.right, r.bottom + 22.0 * d), con_a(tinta, if es { 0.95 } else { 0.6 }), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        zonas.push((Zona::Mini(i), rect(c.left, y - 4.0 * d, c.right, sig - 4.0 * d)));
    }
    // Donde quedaria la que se arrastra.
    if let Some((_, a)) = v.mini_arrastre {
        let y = c.top + filas[a.min(v.tams.len())] - v.mini_scroll - 7.0 * d;
        caja(dc, rect(x - 8.0 * d, y - 1.5 * d, x + (MINI + 8.0) * d, y + 1.5 * d), 1.5 * d, acento);
    }
    // Memoria acotada: se olvidan las lejanas.
    if v.minis.len() > 80 {
        v.minis.retain(|p, _| (p - actual).abs() < 40);
        v.minis_pedidas.retain(|p| (p - actual).abs() < 40);
    }
}

/// Entre que paginas cae el mouse: 0 = antes de la primera.
fn hueco(v: &Visor, y: f32) -> usize {
    let c = cuerpo_panel(v);
    let filas = filas_mini(v);
    let y = y - c.top + v.mini_scroll;
    (0..v.tams.len()).position(|i| y < (filas[i] + filas[i + 1] - MINI_PIE * v.dpi) / 2.0).unwrap_or(v.tams.len())
}

pub fn mover_mini(y: f32) {
    con(|v| {
        let Some((de, _)) = v.mini_apretada else { return };
        let lejos = v.mini_apretada.is_some_and(|m| (m.1 - y).abs() > 6.0 * v.dpi);
        if lejos || v.mini_arrastre.is_some() {
            let c = cuerpo_panel(v);
            if y > c.bottom - 30.0 * v.dpi {
                rueda_minis(v, 14.0 * v.dpi);
            } else if y < c.top + 30.0 * v.dpi {
                rueda_minis(v, -14.0 * v.dpi);
            }
            v.mini_arrastre = Some((de, hueco(v, y)));
        }
    });
    pintar();
}

/// Se solto una miniatura: un clic va a la pagina; arrastrada, cambia de lugar.
pub fn soltar_mini() {
    let r = con(|v| (v.mini_apretada.take(), v.mini_arrastre.take())).unwrap_or_default();
    match r {
        (Some((de, _)), Some((_, a))) => {
            // `a` cuenta la que se mueve; el motor la cuenta afuera.
            let a = if a > de { a - 1 } else { a };
            if a != de {
                con(|v| v.cambios = true);
                operar(motor::Op::MoverPagina { de: de as i32, a: a as i32 });
            }
        }
        (Some((de, _)), None) => {
            con(|v| ir_a_pagina(v, de as i32, true));
        }
        _ => {}
    }
    pintar();
}

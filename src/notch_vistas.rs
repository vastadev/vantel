//! Vistas propias del notch abierto, dibujadas a mano para que se vean como un telefono:
//! - "control": centro de control (Wi-Fi, Bluetooth, modo avion, no molestar, volumen y brillo
//!   como barras grandes que se arrastran, y atajos).
//! - "musica": reproductor con la caratula difuminada de fondo, avance que se arrastra y botones.
//! - "selector": las ventanas abiertas con su miniatura en vivo.
//! - "mas": lo que tiene la barra (widgets y la bandeja del sistema), para cuando no hay barra.
//!
//! Las zonas usan los mismos nombres que los desplegables cuando la accion es la misma
//! ("media:play", "ven:ir:…"), asi las atiende el mismo codigo.

use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

use crate::render::{self, rect, rgba};
use crate::App;

/// (id, nombre, icono)
pub const ESPECIALES: [(&str, &str, &str); 5] = [("control", "Centro de control", "deslizadores"), ("interruptores", "Interruptores", "rayo"), ("musica", "Música", "musica"), ("selector", "Ventanas", "ventana"), ("mas", "Todo lo de la barra", "cuadricula")];

pub fn es_especial(id: &str) -> bool {
    ESPECIALES.iter().any(|e| e.0 == id)
}

pub fn icono(id: &str) -> &'static str {
    ESPECIALES.iter().find(|e| e.0 == id).map(|e| e.2).or_else(|| crate::config::CATALOGO.iter().find(|c| c.id == id).map(|c| c.icono)).unwrap_or("circulo")
}

pub fn nombre(id: &str) -> String {
    ESPECIALES.iter().find(|e| e.0 == id).map(|e| crate::i18n::tr(e.1).to_string()).or_else(|| crate::config::CATALOGO.iter().find(|c| c.id == id).map(|c| crate::i18n::tr(c.nombre).to_string())).unwrap_or_else(|| id.to_string())
}

/// Lo que se esta arrastrando (zona y posicion 0 a 1), para dibujarlo al instante.
#[derive(Default, Clone)]
pub struct Arrastre {
    pub zona: Option<String>,
    pub frac: f32,
}

#[derive(Default)]
pub struct Cache {
    imgs: HashMap<String, ID2D1Bitmap1>,
    blur: Option<ID2D1Effect>,
}

const MAX_VENTANAS: usize = 6;

/// Tamaño (en pixeles) de una vista propia.
pub fn tamano(a: &App, id: &str, d: f32) -> Option<(f32, f32)> {
    Some(match id {
        "control" => (380.0 * d, 372.0 * d),
        "musica" => (420.0 * d, 254.0 * d),
        "interruptores" => (420.0 * d, (6.0 + 3.0 * 92.0 + 4.0) * d),
        "selector" => {
            let n = crate::desplegables::ventanas_selector(a).len().clamp(1, MAX_VENTANAS);
            let filas = n.div_ceil(2) as f32;
            let (_, ch) = tarjeta_ventana(440.0 * d, d);
            (440.0 * d, 14.0 * d + filas * (ch + 10.0 * d) + 4.0 * d)
        }
        "mas" => {
            let (chips, bandeja) = items_mas(a);
            let filas = chips.len().div_ceil(4).max(1) as f32;
            let tray = if bandeja.is_empty() { 0.0 } else { 26.0 + (bandeja.len().div_ceil(10) as f32) * 42.0 };
            (420.0 * d, (14.0 + filas * 78.0 + tray + 10.0) * d)
        }
        _ => return None,
    })
}

fn tarjeta_ventana(w: f32, d: f32) -> (f32, f32) {
    let cw = (w - 14.0 * d * 2.0 - 10.0 * d) / 2.0;
    (cw, cw * 0.62 + 30.0 * d)
}

/// Widgets de la barra (los de los costados, sin las apps) y los iconos de la bandeja.
fn items_mas(a: &App) -> (Vec<crate::Item>, Vec<crate::Item>) {
    let mut chips = Vec::new();
    let mut bandeja = Vec::new();
    for zona in ["izquierda", "derecha", "flecha"] {
        for it in crate::items(a, zona) {
            if it.id.starts_with("bandeja:") {
                bandeja.push(it);
            } else if !it.id.starts_with("app:") && !chips.iter().any(|c: &crate::Item| c.id == it.id) {
                chips.push(it);
            }
        }
    }
    (chips, bandeja)
}

// ---------------------------------------------------------------------------------------------
// Ayudas de dibujo

fn rr(dc: &ID2D1DeviceContext, r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b) };
    }
}

fn circ(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &b) };
    }
}

fn txt(a: &App, dc: &ID2D1DeviceContext, s: &str, r: D2D_RECT_F, tam: f32, peso: i32, c: D2D1_COLOR_F, alin: DWRITE_TEXT_ALIGNMENT) {
    if let Some(f) = crate::notch::fmt(a, tam, peso) {
        unsafe {
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, None);
        }
        render::draw_text(dc, &f, s, r, c, alin);
    }
}

fn ico(a: &App, dc: &ID2D1DeviceContext, clave: &str, r: D2D_RECT_F, tam: f32, c: D2D1_COLOR_F) {
    let estilo = &a.cfg.iconos.estilo;
    if let Ok(f) = render::icon_format(&a.gpu, estilo, tam) {
        render::draw_icono(dc, &a.gpu.dwrite, &f, &crate::iconos::glifo(estilo, clave).to_string(), r, c);
    }
}

fn blanco(al: f32) -> D2D1_COLOR_F {
    rgba(1.0, 1.0, 1.0, al)
}

fn sobre(hover: Option<&str>, k: &str) -> bool {
    hover == Some(k)
}

fn portada(cache: &mut Cache, dc: &ID2D1DeviceContext, m: &crate::media::Media) -> Option<ID2D1Bitmap1> {
    let (k, datos) = m.portada.clone()?;
    if !cache.imgs.contains_key(&k) {
        if cache.imgs.len() > 12 {
            cache.imgs.clear();
        }
        let b = render::bitmap_bytes(dc, &datos)?;
        cache.imgs.insert(k.clone(), b);
    }
    cache.imgs.get(&k).cloned()
}

/// Barra grande estilo telefono: pastilla con el relleno blanco y el icono adentro.
#[allow(clippy::too_many_arguments)]
fn barra_grande(a: &App, dc: &ID2D1DeviceContext, r: D2D_RECT_F, v: f32, icono: &str, activo: bool, d: f32) {
    // Como el Centro de Control del Mac: tarjeta con titulo y valor, barra fina con perilla.
    let v = v.clamp(0.0, 1.0);
    rr(dc, r, 18.0 * d, blanco(if activo { 0.15 } else { 0.11 }));
    let titulo = if icono == "brillo" { crate::i18n::tr("Pantalla") } else { crate::i18n::tr("Sonido") };
    txt(a, dc, titulo, rect(r.left + 14.0 * d, r.top + 4.0 * d, r.right - 60.0 * d, r.top + 20.0 * d), 11.5 * d, 600, blanco(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
    txt(a, dc, &format!("{} %", (v * 100.0).round()), rect(r.right - 70.0 * d, r.top + 4.0 * d, r.right - 14.0 * d, r.top + 20.0 * d), 11.0 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
    let th = 18.0 * d;
    let pista = rect(r.left + 12.0 * d, r.bottom - th - 7.0 * d, r.right - 12.0 * d, r.bottom - 7.0 * d);
    rr(dc, pista, th / 2.0, blanco(0.14));
    let w = th + (pista.right - pista.left - th) * v;
    rr(dc, rect(pista.left, pista.top, pista.left + w, pista.bottom), th / 2.0, blanco(0.92));
    // Perilla
    circ(dc, pista.left + w - th / 2.0, (pista.top + pista.bottom) / 2.0, th / 2.0 - 1.0 * d, rgba(1.0, 1.0, 1.0, 1.0));
    ico(a, dc, icono, rect(pista.left, pista.top, pista.left + th + 6.0 * d, pista.bottom), 11.0 * d, rgba(0.25, 0.25, 0.27, 1.0));
}

// ---------------------------------------------------------------------------------------------

/// Dibuja una vista propia en el lienzo de `w`×`h` pixeles. Devuelve sus zonas.
#[allow(clippy::too_many_arguments)]
pub fn dibujar(a: &App, dc: &ID2D1DeviceContext, id: &str, w: f32, h: f32, d: f32, hover: Option<&str>, arr: &Arrastre, cache: &mut Cache) -> Vec<(String, D2D_RECT_F)> {
    let mut z = Vec::new();
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
    }
    match id {
        "control" => control(a, dc, w, d, hover, arr, cache, &mut z),
        "musica" => musica(a, dc, w, h, d, hover, arr, cache, &mut z),
        "selector" => ventanas(a, dc, w, d, hover, &mut z),
        "mas" => mas(a, dc, w, d, hover, cache, &mut z),
        "interruptores" => interruptores(a, dc, w, d, hover, &mut z),
        _ => {}
    }
    unsafe {
        let _ = dc.EndDraw(None, None);
    }
    z
}

#[allow(clippy::too_many_arguments)]
fn control(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, arr: &Arrastre, cache: &mut Cache, z: &mut Vec<(String, D2D_RECT_F)>) {
    let p = 14.0 * d;
    let g = 10.0 * d;
    let mitad = (w - 2.0 * p - g) / 2.0;
    let acento = crate::tema::acento_a(1.0);
    // Tarjeta de conexiones, como el Centro de Control del Mac: filas con circulo, nombre y estado.
    let c1 = rect(p, 6.0 * d, p + mitad, 6.0 * d + 150.0 * d);
    rr(dc, c1, 18.0 * d, blanco(0.11));
    let r = a.radios.leer();
    let nm = crate::notificaciones::no_molestar(a.cfg.notificaciones.no_molestar);
    let mic = crate::audio::leer(true);
    let mic_mudo = mic.is_some_and(|m| m.1);
    let tr = crate::i18n::tr;
    let filas = [
        ("nt:cc:wifi", "wifi", "Wi-Fi", r.wifi, r.hay_wifi, if r.wifi { tr("Activado") } else { tr("Desactivado") }),
        ("nt:cc:bt", "bluetooth", "Bluetooth", r.bt, r.hay_bt, if r.bt { tr("Activado") } else { tr("Desactivado") }),
        ("nt:cc:mic", if mic_mudo { "microfono_mute" } else { "microfono" }, tr("Micrófono"), mic_mudo, mic.is_some(), if mic_mudo { tr("Silenciado") } else { tr("Activado") }),
        ("nt:cc:nomolestar", "luna", tr("No molestar"), nm, true, if nm { tr("Activado") } else { tr("Desactivado") }),
    ];
    let fh = (c1.bottom - c1.top - 12.0 * d) / 4.0;
    for (i, (k, ic, nombre, on, hay, estado)) in filas.iter().enumerate() {
        let top = c1.top + 6.0 * d + fh * i as f32;
        let fila = rect(c1.left + 6.0 * d, top, c1.right - 6.0 * d, top + fh);
        if *hay && sobre(hover, k) {
            rr(dc, fila, 10.0 * d, blanco(0.07));
        }
        let rad = 13.0 * d;
        let (cx, cy) = (fila.left + 8.0 * d + rad, top + fh / 2.0);
        let fondo = if !hay {
            blanco(0.06)
        } else if *on {
            match *k {
                "nt:cc:nomolestar" => rgba(0.42, 0.36, 0.95, 1.0),
                "nt:cc:mic" => rgba(1.0, 0.27, 0.23, 1.0),
                _ => acento,
            }
        } else {
            blanco(0.18)
        };
        circ(dc, cx, cy, rad, fondo);
        ico(a, dc, ic, rect(cx - rad, cy - rad, cx + rad, cy + rad), 14.0 * d, blanco(if *hay { 1.0 } else { 0.3 }));
        let tx = cx + rad + 9.0 * d;
        txt(a, dc, nombre, rect(tx, cy - 15.0 * d, fila.right - 4.0 * d, cy + 1.0 * d), 12.0 * d, 600, blanco(if *hay { 0.95 } else { 0.4 }), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, estado, rect(tx, cy, fila.right - 4.0 * d, cy + 15.0 * d), 10.5 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        if *hay {
            z.push((k.to_string(), fila));
        }
    }
    // Tarjeta de musica.
    let c2 = rect(p + mitad + g, 6.0 * d, w - p, 6.0 * d + 150.0 * d);
    rr(dc, c2, 18.0 * d, blanco(0.11));
    match a.media.leer() {
        Some(m) => {
            let lado = 52.0 * d;
            let ar = rect(c2.left + 14.0 * d, c2.top + 14.0 * d, c2.left + 14.0 * d + lado, c2.top + 14.0 * d + lado);
            match portada(cache, dc, &m) {
                Some(b) => render::dibujar_imagen(dc, &b, ar, 10.0 * d),
                None => {
                    rr(dc, ar, 10.0 * d, blanco(0.1));
                    ico(a, dc, "musica", ar, 20.0 * d, blanco(0.6));
                }
            }
            txt(a, dc, &m.titulo, rect(c2.left + 14.0 * d, ar.bottom + 8.0 * d, c2.right - 12.0 * d, ar.bottom + 28.0 * d), 13.0 * d, 650, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            txt(a, dc, &m.artista, rect(c2.left + 14.0 * d, ar.bottom + 27.0 * d, c2.right - 12.0 * d, ar.bottom + 45.0 * d), 11.5 * d, 450, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            let by = ar.top + lado / 2.0;
            for (k, ic, cx) in [("media:play", if m.reproduciendo { "pausa" } else { "play" }, c2.right - 62.0 * d), ("media:next", "siguiente", c2.right - 28.0 * d)] {
                let rad = 15.0 * d;
                if sobre(hover, k) {
                    circ(dc, cx, by, rad, blanco(0.14));
                }
                ico(a, dc, ic, rect(cx - rad, by - rad, cx + rad, by + rad), 16.0 * d, blanco(0.95));
                z.push((k.to_string(), rect(cx - rad, by - rad, cx + rad, by + rad)));
            }
        }
        None => {
            ico(a, dc, "musica", rect(c2.left, c2.top + 30.0 * d, c2.right, c2.top + 80.0 * d), 26.0 * d, blanco(0.35));
            txt(a, dc, crate::i18n::tr("Nada sonando"), rect(c2.left, c2.top + 86.0 * d, c2.right, c2.top + 110.0 * d), 12.5 * d, 500, blanco(0.45), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
    // Volumen y brillo: barras grandes que se arrastran.
    let arrastrando = |k: &str| (arr.zona.as_deref() == Some(k)).then_some(arr.frac);
    let (vol, mudo) = crate::audio::leer(false).map(|(v, m)| (v / 100.0, m)).unwrap_or((0.0, false));
    let vol = arrastrando("slider:nt:vol").unwrap_or(vol);
    let rv = rect(p, 168.0 * d, w - p, 168.0 * d + 50.0 * d);
    barra_grande(a, dc, rv, vol, if mudo { "volumen_mute" } else { "volumen" }, arrastrando("slider:nt:vol").is_some(), d);
    z.push(("slider:nt:vol".into(), rv));
    let bri = crate::brillo::interno().map(|v| v as f32 / 100.0).or_else(|| a.brillo.leer().first().map(|m| m.porcentaje() / 100.0));
    let rb = rect(p, 228.0 * d, w - p, 228.0 * d + 50.0 * d);
    match bri {
        Some(b) => {
            let b = arrastrando("slider:nt:bri").unwrap_or(b);
            barra_grande(a, dc, rb, b, "brillo", arrastrando("slider:nt:bri").is_some(), d);
            z.push(("slider:nt:bri".into(), rb));
        }
        None => {
            rr(dc, rb, 25.0 * d, blanco(0.05));
            txt(a, dc, crate::i18n::tr("Este monitor no deja cambiar el brillo"), rb, 12.0 * d, 500, blanco(0.4), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
    // Atajos.
    let atajos = [("nt:cc:activo", "sol", crate::i18n::tr("Activo"), crate::mantener_activo()), ("nt:cc:captura", "camara", crate::i18n::tr("Captura"), false), ("nt:cc:lanzador", "cuadricula", "Apps", false), ("nt:cc:ajustes", "ajustes", crate::i18n::tr("Ajustes"), false)];
    let aw = (w - 2.0 * p - 3.0 * g) / 4.0;
    for (i, (k, ic, nombre, on)) in atajos.iter().enumerate() {
        let x = p + i as f32 * (aw + g);
        let r = rect(x, 290.0 * d, x + aw, 290.0 * d + 72.0 * d);
        rr(dc, r, 18.0 * d, if *on { acento } else { blanco(if sobre(hover, k) { 0.17 } else { 0.11 }) });
        ico(a, dc, ic, rect(r.left, r.top + 8.0 * d, r.right, r.top + 40.0 * d), 19.0 * d, blanco(0.92));
        txt(a, dc, nombre, rect(r.left + 4.0 * d, r.top + 42.0 * d, r.right - 4.0 * d, r.bottom - 8.0 * d), 11.0 * d, 550, blanco(0.75), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k.to_string(), r));
    }
}

#[allow(clippy::too_many_arguments)]
fn musica(a: &App, dc: &ID2D1DeviceContext, w: f32, h: f32, d: f32, hover: Option<&str>, arr: &Arrastre, cache: &mut Cache, z: &mut Vec<(String, D2D_RECT_F)>) {
    let Some(m) = a.media.leer() else {
        ico(a, dc, "musica", rect(0.0, 40.0 * d, w, 120.0 * d), 40.0 * d, blanco(0.3));
        txt(a, dc, crate::i18n::tr("Nada sonando"), rect(0.0, 130.0 * d, w, 156.0 * d), 15.0 * d, 600, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
        txt(a, dc, crate::i18n::tr("Pon música en cualquier app y aparece aquí."), rect(0.0, 158.0 * d, w, 180.0 * d), 12.0 * d, 450, blanco(0.4), DWRITE_TEXT_ALIGNMENT_CENTER);
        return;
    };
    let art = portada(cache, dc, &m);
    // Fondo: la caratula enorme y muy difuminada (el color del disco tiñe el notch).
    if let Some(b) = art.as_ref() {
        unsafe {
            if cache.blur.is_none() {
                cache.blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            }
            if let Some(e) = cache.blur.as_ref() {
                let sz = b.GetSize();
                let esc = (w.max(h) / sz.width.max(1.0)) * 1.3;
                if let Ok(cl) = dc.CreateCommandList() {
                    if let Ok(prev) = dc.GetTarget() {
                        dc.SetTarget(&cl);
                        dc.DrawBitmap(b, Some(&rect(w / 2.0 - sz.width * esc / 2.0, h / 2.0 - sz.height * esc / 2.0, w / 2.0 + sz.width * esc / 2.0, h / 2.0 + sz.height * esc / 2.0)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                        let _ = cl.Close();
                        dc.SetTarget(&prev);
                        e.SetInput(0, &cl, true);
                        let sd = 38.0 * d;
                        let _ = e.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sd.to_le_bytes());
                        if let Ok(img) = e.GetOutput() {
                            let p = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: rect(0.0, 0.0, w, h),
                                geometricMask: std::mem::ManuallyDrop::new(None),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
                                opacity: 0.42,
                                opacityBrush: std::mem::ManuallyDrop::new(None),
                                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                            };
                            dc.PushLayer(&p, None::<&ID2D1Layer>);
                            dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                            dc.PopLayer();
                        }
                    }
                }
            }
        }
    }
    let p = 18.0 * d;
    let lado = 96.0 * d;
    let ar = rect(p, 10.0 * d, p + lado, 10.0 * d + lado);
    match art.as_ref() {
        Some(b) => render::dibujar_imagen(dc, b, ar, 16.0 * d),
        None => {
            rr(dc, ar, 16.0 * d, blanco(0.1));
            ico(a, dc, "musica", ar, 34.0 * d, blanco(0.6));
        }
    }
    let tx = ar.right + 16.0 * d;
    txt(a, dc, &m.titulo, rect(tx, ar.top + 10.0 * d, w - p, ar.top + 36.0 * d), 17.0 * d, 700, blanco(0.97), DWRITE_TEXT_ALIGNMENT_LEADING);
    txt(a, dc, &m.artista, rect(tx, ar.top + 36.0 * d, w - p, ar.top + 58.0 * d), 13.5 * d, 450, blanco(0.65), DWRITE_TEXT_ALIGNMENT_LEADING);
    if !m.app.is_empty() {
        txt(a, dc, &m.app, rect(tx, ar.top + 64.0 * d, w - p, ar.top + 82.0 * d), 11.0 * d, 600, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    // Avance: se arrastra (al soltar salta a esa parte).
    let py = ar.bottom + 24.0 * d;
    let k = "slider:nt:seek";
    let arrastra = arr.zona.as_deref() == Some(k);
    let frac = if arrastra { arr.frac } else if m.duracion > 0.0 { (m.posicion_ahora() / m.duracion) as f32 } else { 0.0 };
    let grueso = if arrastra || sobre(hover, k) { 8.0 * d } else { 5.0 * d };
    let rp = rect(p, py - grueso / 2.0, w - p, py + grueso / 2.0);
    rr(dc, rp, grueso / 2.0, blanco(0.18));
    if frac > 0.0 {
        rr(dc, rect(p, rp.top, p + (w - 2.0 * p) * frac.clamp(0.0, 1.0), rp.bottom), grueso / 2.0, blanco(0.92));
    }
    if m.duracion > 0.0 {
        z.push((k.into(), rect(p - 6.0 * d, py - 12.0 * d, w - p + 6.0 * d, py + 12.0 * d)));
        let pos = if arrastra { m.duracion * arr.frac as f64 } else { m.posicion_ahora() };
        txt(a, dc, &crate::media::tiempo(pos), rect(p, py + 8.0 * d, p + 90.0 * d, py + 26.0 * d), 11.0 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, &format!("-{}", crate::media::tiempo((m.duracion - pos).max(0.0))), rect(w - p - 90.0 * d, py + 8.0 * d, w - p, py + 26.0 * d), 11.0 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
    // Botones.
    let by = py + 52.0 * d;
    let cx = w / 2.0;
    for (k, ic, x, rad, principal) in [("media:prev", "anterior", cx - 76.0 * d, 22.0 * d, false), ("media:play", if m.reproduciendo { "pausa" } else { "play" }, cx, 29.0 * d, true), ("media:next", "siguiente", cx + 76.0 * d, 22.0 * d, false)] {
        let hv = sobre(hover, k);
        if principal {
            circ(dc, x, by, rad * if hv { 1.06 } else { 1.0 }, blanco(0.95));
            ico(a, dc, ic, rect(x - rad, by - rad, x + rad, by + rad), 22.0 * d, rgba(0.05, 0.05, 0.05, 1.0));
        } else {
            if hv {
                circ(dc, x, by, rad, blanco(0.13));
            }
            ico(a, dc, ic, rect(x - rad, by - rad, x + rad, by + rad), 20.0 * d, blanco(0.95));
        }
        z.push((k.to_string(), rect(x - rad, by - rad, x + rad, by + rad)));
    }
}

fn ventanas(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let v = crate::desplegables::ventanas_selector(a);
    let p = 14.0 * d;
    let g = 10.0 * d;
    let (cw, ch) = tarjeta_ventana(w, d);
    if v.is_empty() {
        txt(a, dc, crate::i18n::tr("No hay ventanas abiertas."), rect(0.0, 0.0, w, 60.0 * d), 13.0 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
        return;
    }
    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize;
    for (i, (app_nombre, h)) in v.iter().take(MAX_VENTANAS).enumerate() {
        let x = p + (i % 2) as f32 * (cw + g);
        let y = 6.0 * d + (i / 2) as f32 * (ch + g);
        let (ki, kc) = (format!("ven:ir:{h}"), format!("ven:cerrar:{h}"));
        let hv = sobre(hover, &ki) || sobre(hover, &kc);
        let r = rect(x, y, x + cw, y + ch);
        rr(dc, r, 16.0 * d, blanco(if hv { 0.14 } else if *h == fg { 0.10 } else { 0.06 }));
        // La miniatura en vivo la pone Windows encima de este recuadro.
        let mr = rect(x + 6.0 * d, y + 6.0 * d, x + cw - 6.0 * d, y + ch - 30.0 * d);
        rr(dc, mr, 10.0 * d, rgba(0.0, 0.0, 0.0, 0.4));
        let titulo = crate::apps::titulo(*h);
        txt(a, dc, if titulo.is_empty() { app_nombre } else { &titulo }, rect(x + 12.0 * d, y + ch - 28.0 * d, x + cw - 12.0 * d, y + ch - 6.0 * d), 11.5 * d, 600, blanco(0.88), DWRITE_TEXT_ALIGNMENT_LEADING);
        z.push((kc.clone(), rect(x + cw - 34.0 * d, y + ch - 30.0 * d, x + cw - 6.0 * d, y + ch - 4.0 * d)));
        if hv {
            txt(a, dc, "✕", rect(x + cw - 34.0 * d, y + ch - 30.0 * d, x + cw - 6.0 * d, y + ch - 4.0 * d), 11.0 * d, 700, blanco(if sobre(hover, &kc) { 1.0 } else { 0.6 }), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        z.push((ki, r));
        z.push((format!("mini:{h}"), mr));
    }
}

#[allow(clippy::too_many_arguments)]
fn mas(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, cache: &mut Cache, z: &mut Vec<(String, D2D_RECT_F)>) {
    let (chips, bandeja) = items_mas(a);
    let p = 14.0 * d;
    let g = 8.0 * d;
    let cw = (w - 2.0 * p - 3.0 * g) / 4.0;
    let chh = 70.0 * d;
    for (i, it) in chips.iter().enumerate() {
        let x = p + (i % 4) as f32 * (cw + g);
        let y = 6.0 * d + (i / 4) as f32 * (chh + g);
        let k = format!("nt:item:{}", it.id);
        let r = rect(x, y, x + cw, y + chh);
        rr(dc, r, 16.0 * d, blanco(if sobre(hover, &k) { 0.15 } else { 0.07 }));
        let clave_def = icono(&it.id);
        let ic_r = rect(r.left, r.top + 8.0 * d, r.right, r.top + 36.0 * d);
        match it.icono {
            Some(c) => {
                if let Ok(f) = render::icon_format(&a.gpu, &it.estilo, 18.0 * d) {
                    render::draw_icono(dc, &a.gpu.dwrite, &f, &c.to_string(), ic_r, D2D1_COLOR_F { a: 1.0, ..it.color });
                }
            }
            None => ico(a, dc, clave_def, ic_r, 18.0 * d, blanco(0.9)),
        }
        let texto = if it.texto.trim().is_empty() { nombre(&it.id) } else { it.texto.clone() };
        txt(a, dc, &texto, rect(r.left + 4.0 * d, r.top + 38.0 * d, r.right - 4.0 * d, r.bottom - 8.0 * d), 11.0 * d, 550, blanco(0.8), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k, r));
    }
    if bandeja.is_empty() {
        return;
    }
    let y0 = 6.0 * d + chips.len().div_ceil(4).max(1) as f32 * (chh + g) + 4.0 * d;
    txt(a, dc, crate::i18n::tr("Bandeja del sistema"), rect(p + 4.0 * d, y0, w - p, y0 + 20.0 * d), 11.0 * d, 650, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
    let lado = 36.0 * d;
    for (i, it) in bandeja.iter().enumerate() {
        let x = p + (i % 10) as f32 * (lado + 2.0 * d);
        let y = y0 + 24.0 * d + (i / 10) as f32 * (lado + 6.0 * d);
        let k = format!("nt:item:{}", it.id);
        let r = rect(x, y, x + lado, y + lado);
        if sobre(hover, &k) {
            rr(dc, r, 10.0 * d, blanco(0.14));
        }
        if let Some(crate::Imagen::Bandeja(clave, ver, hicon)) = &it.imagen {
            let key = format!("b:{clave}:{ver}");
            if !cache.imgs.contains_key(&key) {
                if let Some(bm) = render::bitmap_icono(dc, windows::Win32::UI::WindowsAndMessaging::HICON(*hicon as *mut _)) {
                    cache.imgs.insert(key.clone(), bm);
                }
            }
            if let Some(bm) = cache.imgs.get(&key) {
                let m = 9.0 * d;
                render::dibujar_imagen(dc, bm, rect(r.left + m, r.top + m, r.right - m, r.bottom - m), 0.0);
            }
        }
        z.push((k, r));
    }
}

/// Interruptores rapidos: mosaicos con circulo (azul si esta prendido), icono y nombre.
fn interruptores(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let p = 14.0 * d;
    let g = 8.0 * d;
    let tw = (w - 2.0 * p - 3.0 * g) / 4.0;
    let th = 84.0 * d;
    let acento = crate::tema::acento_a(1.0);
    for (i, (id, nombre, icono, accion)) in crate::interruptores::LISTA.iter().enumerate() {
        let x = p + (i % 4) as f32 * (tw + g);
        let y = 6.0 * d + (i / 4) as f32 * (th + g);
        let k = format!("nt:sw:{id}");
        let r = rect(x, y, x + tw, y + th);
        let on = !accion && crate::interruptores::estado(a, id);
        rr(dc, r, 16.0 * d, blanco(if sobre(hover, &k) { 0.15 } else { 0.10 }));
        let rad = 17.0 * d;
        let (cx, cy) = ((r.left + r.right) / 2.0, r.top + 12.0 * d + rad);
        let fondo = if on { if *id == "mic" { rgba(1.0, 0.27, 0.23, 1.0) } else { acento } } else { blanco(0.16) };
        circ(dc, cx, cy, rad, fondo);
        ico(a, dc, icono, rect(cx - rad, cy - rad, cx + rad, cy + rad), 15.0 * d, blanco(if on { 1.0 } else { 0.88 }));
        txt(a, dc, crate::i18n::tr(nombre), rect(r.left + 4.0 * d, cy + rad + 4.0 * d, r.right - 4.0 * d, r.bottom - 4.0 * d), 10.5 * d, 550, blanco(0.82), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k, r));
    }
}

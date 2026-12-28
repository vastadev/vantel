//! Vistas propias del notch abierto, dibujadas a mano para que se vean como un telefono:
//! - "control": centro de control (Wi-Fi, Bluetooth, modo avion, no molestar, volumen y brillo
//!   como barras grandes que se arrastran, y atajos).
//! - "musica": reproductor con la caratula difuminada de fondo, avance que se arrastra y botones.
//! - "selector": las ventanas abiertas con su miniatura en vivo.
//! - "bluetooth_nt": dispositivos Bluetooth con su estado, conectar y silenciar sus avisos.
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
pub const ESPECIALES: [(&str, &str, &str); 9] = [("portapapeles_nt", "Portapapeles", "portapapeles"), ("control", "Centro de control", "deslizadores"), ("interruptores", "Interruptores", "rayo"), ("bluetooth_nt", "Dispositivos Bluetooth", "bluetooth"), ("musica", "Música", "musica"), ("selector", "Ventanas", "ventana"), ("escritorios_nt", "Escritorios", "monitor"), ("espejo", "Espejo", "camara"), ("mas", "Todo lo de la barra", "cuadricula")];

pub fn es_especial(id: &str) -> bool {
    ESPECIALES.iter().any(|e| e.0 == id)
}

pub fn icono(id: &str) -> &'static str {
    ESPECIALES.iter().find(|e| e.0 == id).map(|e| e.2).or_else(|| crate::config::CATALOGO.iter().find(|c| c.id == id).map(|c| c.icono)).unwrap_or("circulo")
}

pub fn nombre(id: &str) -> String {
    ESPECIALES.iter().find(|e| e.0 == id).map(|e| crate::i18n::tr(e.1).to_string()).or_else(|| crate::config::CATALOGO.iter().find(|c| c.id == id).map(|c| crate::i18n::tr(c.nombre).to_string())).unwrap_or_else(|| id.to_string())
}

/// Grupo al que pertenece una pestaña. Son pocos y con nombre: una fila de quince iconos sin texto
/// obligaba a adivinar.
pub fn grupo(id: &str) -> &'static str {
    match id {
        "control" | "interruptores" | "bluetooth_nt" | "bluetooth" | "wifi" | "red" | "energia" | "bateria" | "brillo" => "Controles",
        "reloj" | "alarmas" | "tareas" | "notas" | "clima" | "cuenta" => "Agenda",
        "selector" | "escritorios_nt" => "Ventanas",
        "portapapeles_nt" | "portapapeles" | "estante" => "Copiado",
        "cpu" | "gpu" | "ram" | "discos" | "procesos" | "usb" => "Equipo",
        "musica" | "media" | "sonido" | "microfono" => "Música",
        _ => "Más",
    }
}

/// Icono de cada grupo de pestañas.
pub fn icono_grupo(g: &str) -> &'static str {
    match g {
        "Controles" => "deslizadores",
        "Agenda" => "calendario",
        "Ventanas" => "ventana",
        "Copiado" => "portapapeles",
        "Equipo" => "actividad",
        "Música" => "musica",
        _ => "cuadricula",
    }
}

/// Las pestañas elegidas, por grupo: en el orden en que aparecen y con «Más» al final.
pub fn grupos(widgets: &[String]) -> Vec<(&'static str, Vec<String>)> {
    let mut v: Vec<(&'static str, Vec<String>)> = Vec::new();
    for w in widgets {
        let g = grupo(w);
        match v.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1.push(w.clone()),
            None => v.push((g, vec![w.clone()])),
        }
    }
    v.sort_by_key(|x| x.0 == "Más");
    // El grupo abre en su primera pestaña: en Música, el reproductor antes que el volumen.
    for x in v.iter_mut() {
        x.1.sort_by_key(|w| w != "musica" && x.0 == "Música");
    }
    v
}

/// Nombre corto de una pestaña, para la segunda fila.
pub fn corto(id: &str) -> String {
    let tr = crate::i18n::tr;
    match id {
        "control" => tr("Principal").into(),
        "bluetooth_nt" => "Bluetooth".into(),
        "reloj" => tr("Calendario").into(),
        "alarmas" => tr("Alarmas").into(),
        "tareas" => tr("Pendientes").into(),
        "cpu" => tr("Procesador").into(),
        "ram" => tr("Memoria").into(),
        "gpu" => tr("Gráfica").into(),
        "estante" => tr("Estante").into(),
        "sonido" => tr("Sonido").into(),
        _ => nombre(id).split([' ', '（']).next().filter(|_| nombre(id).contains(['(', '（'])).map(str::to_string).unwrap_or_else(|| nombre(id)),
    }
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
const MAX_BT: usize = 9;

/// Margen de las vistas propias: el mismo a los lados y abajo.
const MARGEN: f32 = 14.0;

/// Notificaciones a la vista en la pestaña principal.
const MAX_NOTIS: usize = 3;

const NOTI_ALTO: f32 = 50.0;

/// Alto (logico) de las notificaciones en la pestaña principal, con su separacion.
fn alto_notis(a: &App) -> f32 {
    if !a.cfg.notch.lista_avisos {
        return 0.0;
    }
    match crate::notificaciones::lista().len().min(MAX_NOTIS) {
        0 => 34.0,
        n => 28.0 + n as f32 * NOTI_ALTO,
    }
}

/// Las ultimas notificaciones, al final de la pestaña: cuando llegan o se van, lo de arriba no se mueve.
/// Clic las abre, la «×» las borra.
fn notis(a: &App, dc: &ID2D1DeviceContext, w: f32, y0: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    if !a.cfg.notch.lista_avisos {
        return;
    }
    let tr = crate::i18n::tr;
    let p = LADO * d;
    pelo(dc, p, w - p, y0);
    let lista = crate::notificaciones::lista();
    if lista.is_empty() {
        let t = if crate::notificaciones::sin_acceso() { tr("Windows no dejó leer las notificaciones.") } else { tr("Sin notificaciones.") };
        ico(a, dc, "campana", rect(p, y0 + 8.0 * d, p + 18.0 * d, y0 + 34.0 * d), 13.0 * d, blanco(0.35));
        txt(a, dc, t, rect(p + 28.0 * d, y0 + 8.0 * d, w - p, y0 + 34.0 * d), 12.0 * d, 450, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
        return;
    }
    let (desde, visibles) = crate::notificaciones::pagina(MAX_NOTIS);
    let titulo = if lista.len() > MAX_NOTIS { format!("{}  {}–{} / {}", tr("Notificaciones"), desde + 1, desde + visibles.len(), lista.len()) } else { tr("Notificaciones").to_string() };
    txt(a, dc, &titulo, rect(p, y0 + 6.0 * d, w / 2.0, y0 + 28.0 * d), 12.0 * d, 600, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
    let rt = rect(w - p - 110.0 * d, y0 + 6.0 * d, w - p, y0 + 28.0 * d);
    txt(a, dc, tr("Borrar todo"), rt, 11.5 * d, 550, blanco(if sobre(hover, "noti:todas") { 1.0 } else { 0.5 }), DWRITE_TEXT_ALIGNMENT_TRAILING);
    z.push(("noti:todas".into(), rt));
    for (i, n) in visibles.iter().enumerate() {
        let y = y0 + (28.0 + NOTI_ALTO * i as f32) * d;
        let r = rect(p - 8.0 * d, y, w - p + 8.0 * d, y + (NOTI_ALTO - 2.0) * d);
        let (ka, kb) = (format!("noti:abrir:{}", n.id), format!("noti:borrar:{}", n.id));
        let encima = sobre(hover, &ka) || sobre(hover, &kb);
        if encima {
            rr(dc, r, 12.0 * d, blanco(0.08));
        }
        // La mas nueva lleva el trazo del acento; las demas, uno tenue.
        rr(dc, rect(p, y + 10.0 * d, p + 2.5 * d, y + 38.0 * d), 1.25 * d, if i == 0 && desde == 0 { crate::tema::acento_a(1.0) } else { blanco(0.22) });
        let der = w - p;
        let x0 = p + 14.0 * d;
        let rx = rect(der - 24.0 * d, r.top, der + 4.0 * d, r.bottom);
        let fin = if encima { rx.left - 4.0 * d } else { der };
        if encima {
            txt(a, dc, "×", rx, 16.0 * d, 500, blanco(if sobre(hover, &kb) { 1.0 } else { 0.55 }), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        let quien = format!("{} · {}", n.app, crate::notificaciones::hace(n.llegada));
        let wq = crate::notch::fmt(a, 11.0 * d, 500).map_or(90.0 * d, |f| render::medir(&a.gpu.dwrite, &f, &quien)).min((fin - x0) * 0.5) + 2.0 * d;
        let cuerpo = n.cuerpo.replace(['\r', '\n'], " ");
        let (t1, t2) = if n.titulo.trim().is_empty() { (n.app.as_str(), cuerpo.as_str()) } else { (n.titulo.as_str(), cuerpo.as_str()) };
        txt(a, dc, t1, rect(x0, y + 5.0 * d, fin - wq - 8.0 * d, y + 25.0 * d), 13.0 * d, 600, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, &quien, rect(fin - wq, y + 5.0 * d, fin, y + 25.0 * d), 11.0 * d, 500, blanco(0.45), DWRITE_TEXT_ALIGNMENT_TRAILING);
        txt(a, dc, t2, rect(x0, y + 24.0 * d, fin, y + 43.0 * d), 12.0 * d, 450, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
        // La «×» va antes: gana la primera zona que calza.
        z.push((kb, rx));
        z.push((ka, r));
    }
}

/// Brillo de la pantalla (0 a 1), si alguna deja cambiarlo.
fn brillo_de(a: &App) -> Option<f32> {
    crate::brillo::interno().map(|v| v as f32 / 100.0).or_else(|| a.brillo.leer().first().map(|m| m.porcentaje() / 100.0))
}

/// Cuantos iconos de la bandeja caben por fila.
fn bandeja_por_fila(w: f32, d: f32) -> usize {
    (((w / d - 2.0 * MARGEN + 2.0) / 38.0) as usize).max(1)
}

/// Alto (en pixeles) de una vista propia de `w` pixeles de ancho: su contenido mas el margen.
pub fn alto(a: &App, id: &str, w: f32, d: f32) -> Option<f32> {
    let contenido = match id {
        "control" => CONTROL_ALTO + if brillo_de(a).is_some() { 40.0 } else { 0.0 } + alto_vivo() + alto_notis(a),
        "espejo" => 300.0,
        "musica" => {
            if a.media.leer().is_some() {
                215.0 + if a.cfg.notch.letra { 54.0 } else { 0.0 }
            } else {
                180.0
            }
        }
        "escritorios_nt" => {
            let n = crate::escritorios::estado().nombres.len().max(1) + 1;
            6.0 + n.div_ceil(4) as f32 * 96.0 - 8.0
        }
        "interruptores" => 8.0 + crate::interruptores::LISTA.iter().filter(|x| !x.3).count().div_ceil(2) as f32 * 44.0 + 14.0 + 58.0,
        "portapapeles_nt" => alto_copias(a),
        "bluetooth_nt" => 58.0 + a.bt.leer().len().clamp(1, MAX_BT) as f32 * 62.0 - 8.0,
        "selector" => {
            let n = crate::desplegables::ventanas_selector(a).len().min(MAX_VENTANAS);
            if n == 0 {
                60.0
            } else {
                6.0 + n.div_ceil(2) as f32 * (tarjeta_ventana(w, d).1 / d + 10.0) - 10.0 + 70.0
            }
        }
        "mas" => {
            let (chips, bandeja) = items_mas(a);
            let filas = 6.0 + chips.len().div_ceil(4).max(1) as f32 * 90.0;
            if bandeja.is_empty() {
                filas - 8.0
            } else {
                filas + 28.0 + bandeja.len().div_ceil(bandeja_por_fila(w, d)) as f32 * 42.0 - 6.0
            }
        }
        _ => return None,
    };
    Some((contenido + MARGEN) * d)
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

/// Modulo del Centro de Control del Mac: gris translucido con un borde de luz de un pelo.
fn tarjeta(dc: &ID2D1DeviceContext, r: D2D_RECT_F, rad: f32, hover: bool) {
    let t = crate::tema::t();
    // La tarjeta del tema (teñida con su acento), un poco mas firme al pasar el mouse.
    let fondo = match t.tarjeta.filter(|_| t.refinado || t.claro) {
        Some(c) if t.claro => D2D1_COLOR_F { a: if hover { 1.0 } else { 0.82 }, ..c },
        Some(c) => {
            let k = if hover { 0.10 } else { 0.0 };
            D2D1_COLOR_F { r: c.r + (t.texto.r - c.r) * k, g: c.g + (t.texto.g - c.g) * k, b: c.b + (t.texto.b - c.b) * k, a: 0.92 }
        }
        None => blanco(if hover { 0.15 } else { 0.105 }),
    };
    rr(dc, r, rad, fondo);
    if let Ok(b) = render::pincel(dc, &blanco(if t.claro { 0.10 } else { 0.07 })) {
        unsafe { dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), radiusX: rad, radiusY: rad }, &b, 1.0, None) };
    }
    // Filo de luz arriba: la tarjeta parece levemente en relieve, como un objeto y no un recorte.
    if !t.claro {
        if let Ok(b) = render::pincel(dc, &rgba(1.0, 1.0, 1.0, if hover { 0.10 } else { 0.06 })) {
            let m = rad * 0.8;
            unsafe { dc.DrawLine(D2D_POINT_2F { x: r.left + m, y: r.top + 1.0 }, D2D_POINT_2F { x: r.right - m, y: r.top + 1.0 }, &b, 1.0, None) };
        }
    }
}

fn circ(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &b) };
    }
}

fn txt(a: &App, dc: &ID2D1DeviceContext, s: &str, r: D2D_RECT_F, tam: f32, peso: i32, c: D2D1_COLOR_F, alin: DWRITE_TEXT_ALIGNMENT) {
    if let Some(f) = crate::notch::fmt(a, tam, peso) {
        render::draw_text(dc, &f, s, r, c, alin);
    }
}

/// Nombre de un mosaico: en una linea, o en dos si no cabe. Nunca cortado a media palabra.
#[allow(clippy::too_many_arguments)]
fn rotulo(a: &App, dc: &ID2D1DeviceContext, s: &str, r: D2D_RECT_F, tam: f32, peso: i32, c: D2D1_COLOR_F) {
    let Some(f) = crate::notch::fmt(a, tam, peso) else { return };
    if render::medir(&a.gpu.dwrite, &f, s) <= r.right - r.left {
        return txt(a, dc, s, r, tam, peso, c, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    // El formato se comparte: se deja como estaba.
    unsafe {
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WHOLE_WORD);
        let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_WORD, delimiter: 0, delimiterCount: 0 }, None);
    }
    render::draw_text(dc, &f, s, rect(r.left, r.top - tam * 0.35, r.right, r.bottom + tam * 0.55), c, DWRITE_TEXT_ALIGNMENT_CENTER);
    unsafe {
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
}

fn ico(a: &App, dc: &ID2D1DeviceContext, clave: &str, r: D2D_RECT_F, tam: f32, c: D2D1_COLOR_F) {
    let estilo = &a.cfg.iconos.estilo;
    if let Ok(f) = render::icon_format(&a.gpu, estilo, tam) {
        render::draw_icono(dc, &a.gpu.dwrite, &f, &crate::iconos::glifo(estilo, clave).to_string(), r, c);
    }
}

/// Tinta del notch: blanca sobre negro, o la del tema cuando el notch lleva su color.
pub(crate) fn blanco(al: f32) -> D2D1_COLOR_F {
    let t = crate::tema::t();
    if t.refinado {
        // Los textos tenues suben hasta leerse bien; en claro, los rellenos bajan para no ensuciar.
        return crate::tema::tinta(if (0.4..t.tenue).contains(&al) { t.tenue } else if t.claro && al < 0.2 { al * 0.62 } else { al });
    }
    rgba(1.0, 1.0, 1.0, al)
}

/// Negro sobre algo claro (el acento o el blanco del notch); en Mapple, lo que se lea sobre `relleno`.
fn negro(al: f32, relleno: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if crate::tema::t().refinado { D2D1_COLOR_F { a: al, ..crate::tema::sobre(relleno) } } else { rgba(0.0, 0.0, 0.0, al) }
}

/// Icono sobre un circulo: encendido, el color que se lee sobre `relleno`.
fn sobre_circulo(on: bool, relleno: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if on && crate::tema::t().refinado { crate::tema::sobre(relleno) } else { blanco(1.0) }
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

/// Margen lateral de lo que va sin tarjeta.
const LADO: f32 = 22.0;
/// Alto (logico) de «Principal» sin el brillo ni las notificaciones.
const CONTROL_ALTO: f32 = 336.0;

/// Linea de un pelo que separa bloques.
fn pelo(dc: &ID2D1DeviceContext, x0: f32, x1: f32, y: f32) {
    rr(dc, rect(x0, y, x1, y + 1.0), 0.0, blanco(0.10));
}

/// Volumen o brillo: una barra ancha que se desliza, con el icono y el valor adentro. Devuelve la zona que
/// se arrastra.
#[allow(clippy::too_many_arguments)]
fn medida(a: &App, dc: &ID2D1DeviceContext, y: f32, w: f32, v: f32, icono: &str, viva: bool, d: f32) -> D2D_RECT_F {
    let v = v.clamp(0.0, 1.0);
    let mudo = icono == "volumen_mute";
    let r = rect((LADO - 6.0) * d, y + 1.0 * d, w - (LADO - 6.0) * d, y + 35.0 * d);
    let relleno = if mudo { blanco(0.30) } else { crate::medida::relleno() };
    crate::medida::deslizable(dc, r, v, blanco(if viva { 0.16 } else { 0.12 }), relleno, viva, d);
    let alto = r.bottom - r.top;
    // Lo que queda sobre el relleno va en el color que se lee encima de el.
    let sobre_relleno = if mudo { blanco(1.0) } else { D2D1_COLOR_F { a: 0.9, ..crate::tema::sobre(relleno) } };
    ico(a, dc, icono, rect(r.left + 3.0 * d, r.top, r.left + alto + 3.0 * d, r.bottom), 16.0 * d, sobre_relleno);
    let x = r.right - 58.0 * d;
    let tapado = crate::medida::punta(&r, v) > r.right - 22.0 * d;
    // Casi llena, el valor pasa a la izquierda del agarre para no chocar con el.
    let fin = if tapado { r.right - 22.0 * d } else { r.right - 15.0 * d };
    txt(a, dc, &format!("{} %", (v * 100.0).round()), rect(x - 20.0 * d, r.top, fin, r.bottom), 12.5 * d, 600, if crate::medida::punta(&r, v) > x + 8.0 * d { sobre_relleno } else { blanco(0.75) }, DWRITE_TEXT_ALIGNMENT_TRAILING);
    r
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
        "control" => control(a, dc, w, d, hover, arr, &mut z),
        "musica" => musica(a, dc, w, h, d, hover, arr, cache, &mut z),
        "selector" => ventanas(a, dc, w, d, hover, &mut z),
        "mas" => mas(a, dc, w, d, hover, cache, &mut z),
        "interruptores" => interruptores(a, dc, w, d, hover, &mut z),
        "bluetooth_nt" => bluetooth(a, dc, w, d, hover, &mut z),
        "escritorios_nt" => escritorios(a, dc, w, d, hover, &mut z),
        "portapapeles_nt" => copias(a, dc, w, d, hover, &mut z),
        "espejo" => espejo(a, dc, w, h, d, hover, &mut z),
        _ => {}
    }
    unsafe {
        let _ = dc.EndDraw(None, None);
    }
    z
}

#[allow(clippy::too_many_arguments)]
fn control(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, arr: &Arrastre, z: &mut Vec<(String, D2D_RECT_F)>) {
    // Una hoja continua y no una pila de tarjetas: cada bloque tiene su propia composicion y los separa un
    // pelo. De arriba a abajo: conexiones, hoy, medidas, acciones y, al final, las notificaciones.
    let p = LADO * d;
    let acento = crate::tema::acento_a(1.0);
    let tr = crate::i18n::tr;

    // ---- Conexiones: cuatro botones redondos con su estado escrito.
    let r = a.radios.leer();
    let nm = crate::notificaciones::no_molestar(a.cfg.notificaciones.no_molestar);
    let mic = crate::audio::leer(true);
    let mic_mudo = mic.is_some_and(|m| m.1);
    let si = |b: bool| if b { tr("Activado") } else { tr("Desactivado") };
    let botones = [
        ("nt:cc:wifi", "wifi", "Wi-Fi", r.wifi, r.hay_wifi, if r.hay_wifi { si(r.wifi) } else { tr("No disponible") }),
        ("nt:cc:bt", "bluetooth", "Bluetooth", r.bt, r.hay_bt, if r.hay_bt { si(r.bt) } else { tr("No disponible") }),
        ("nt:cc:mic", if mic_mudo { "microfono_mute" } else { "microfono" }, tr("Micrófono"), mic_mudo, mic.is_some(), if mic.is_none() { tr("No disponible") } else if mic_mudo { tr("Silenciado") } else { tr("Activado") }),
        ("nt:cc:nomolestar", "luna", tr("No molestar"), nm, true, si(nm)),
    ];
    let cw = (w - 2.0 * p) / 4.0;
    for (i, (k, ic, nombre, on, hay, estado)) in botones.iter().enumerate() {
        let x = p + i as f32 * cw;
        let rad = 23.0 * d;
        let (cx, cy) = (x + cw / 2.0, 8.0 * d + rad);
        let encima = *hay && sobre(hover, k);
        let fondo = match *k {
            _ if !hay => blanco(0.05),
            "nt:cc:nomolestar" if *on => crate::tema::estado(crate::tema::Estado::Extra),
            "nt:cc:mic" if *on => crate::tema::estado(crate::tema::Estado::Peligro),
            _ if *on => crate::medida::relleno(),
            _ => blanco(if encima { 0.20 } else { 0.11 }),
        };
        circ(dc, cx, cy, rad + if encima { 1.5 * d } else { 0.0 }, fondo);
        let tinta = if !hay { blanco(0.3) } else if *on { crate::tema::sobre(fondo) } else { blanco(0.92) };
        ico(a, dc, ic, rect(cx - rad, cy - rad, cx + rad, cy + rad), 19.0 * d, tinta);
        txt(a, dc, nombre, rect(x, cy + rad + 5.0 * d, x + cw, cy + rad + 23.0 * d), 12.0 * d, 600, blanco(if *hay { 0.92 } else { 0.4 }), DWRITE_TEXT_ALIGNMENT_CENTER);
        txt(a, dc, estado, rect(x, cy + rad + 21.0 * d, x + cw, cy + rad + 37.0 * d), 11.0 * d, 450, blanco(0.48), DWRITE_TEXT_ALIGNMENT_CENTER);
        if *hay {
            z.push((k.to_string(), rect(x, 0.0, x + cw, cy + rad + 38.0 * d)));
        }
    }

    // ---- Hoy: la temperatura manda; al lado, lo que viene.
    let y1 = 102.0 * d;
    pelo(dc, p, w - p, y1);
    let [clima, resto @ ..] = hoy(a);
    let corte = p + (w - 2.0 * p) * 0.36;
    let zc = rect(p - 8.0 * d, y1 + 8.0 * d, corte - 10.0 * d, y1 + 108.0 * d);
    if sobre(hover, clima.0) {
        rr(dc, zc, 14.0 * d, blanco(0.07));
    }
    let (grande, desc) = clima.2.split_once(' ').filter(|x| x.0.ends_with('°')).unwrap_or(("", clima.2.as_str()));
    let ty = y1 + 12.0 * d;
    if grande.is_empty() {
        ico(a, dc, clima.1, rect(p, ty, p + 40.0 * d, ty + 50.0 * d), 32.0 * d, blanco(0.6));
    } else {
        let wt = crate::notch::fmt(a, 50.0 * d, 200).map_or(70.0 * d, |f| render::medir(&a.gpu.dwrite, &f, grande));
        txt(a, dc, grande, rect(p - 2.0 * d, ty - 4.0 * d, p + wt + 8.0 * d, ty + 54.0 * d), 50.0 * d, 200, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        ico(a, dc, clima.1, rect(p + wt + 6.0 * d, ty + 8.0 * d, p + wt + 32.0 * d, ty + 38.0 * d), 21.0 * d, crate::tema::estado(crate::tema::Estado::Aviso));
    }
    txt(a, dc, desc, rect(p, ty + 54.0 * d, zc.right, ty + 73.0 * d), 13.0 * d, 600, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
    txt(a, dc, &clima.3, rect(p, ty + 72.0 * d, zc.right, ty + 90.0 * d), 11.5 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
    z.push((clima.0.to_string(), zc));
    rr(dc, rect(corte, y1 + 16.0 * d, corte + 1.0, y1 + 100.0 * d), 0.0, blanco(0.10));
    for (i, (k, ic, titulo, detalle)) in resto.iter().enumerate() {
        let y = y1 + (9.0 + 33.0 * i as f32) * d;
        let fila = rect(corte + 10.0 * d, y, w - p + 8.0 * d, y + 32.0 * d);
        if sobre(hover, k) {
            rr(dc, fila, 10.0 * d, blanco(0.07));
        }
        ico(a, dc, ic, rect(fila.left + 8.0 * d, y, fila.left + 26.0 * d, y + 32.0 * d), 14.0 * d, blanco(0.6));
        let (x0, x1) = (fila.left + 36.0 * d, w - p);
        let wd = crate::notch::fmt(a, 11.5 * d, 450).map_or(80.0 * d, |f| render::medir(&a.gpu.dwrite, &f, detalle)).min((x1 - x0) * 0.55) + 2.0 * d;
        txt(a, dc, titulo, rect(x0, y, x1 - wd - 8.0 * d, y + 32.0 * d), 13.0 * d, 600, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, detalle, rect(x1 - wd, y, x1, y + 32.0 * d), 11.5 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
        z.push((k.to_string(), fila));
    }

    // ---- Medidas: brillo (si alguna pantalla deja cambiarlo) y sonido.
    let arrastrando = |k: &str| (arr.zona.as_deref() == Some(k)).then_some(arr.frac);
    let mut y = y1 + 116.0 * d;
    pelo(dc, p, w - p, y);
    y += 6.0 * d;
    if let Some(b) = brillo_de(a) {
        let k = "slider:nt:bri";
        let r = medida(a, dc, y, w, arrastrando(k).unwrap_or(b), "brillo", arrastrando(k).is_some() || sobre(hover, k), d);
        z.push((k.into(), r));
        y += 40.0 * d;
    }
    let (vol, mudo) = crate::audio::leer(false).map(|(v, m)| (v / 100.0, m)).unwrap_or((0.0, false));
    let k = "slider:nt:vol";
    let r = medida(a, dc, y, w, arrastrando(k).unwrap_or(vol), if mudo { "volumen_mute" } else { "volumen" }, arrastrando(k).is_some() || sobre(hover, k), d);
    z.push((k.into(), r));
    y += 46.0 * d;

    // ---- Acciones: una sola pieza con cinco teclas.
    let graba = crate::grabar::grabando();
    let teclas = [
        ("nt:cc:activo", "bombilla", tr("Activo"), crate::mantener_activo()),
        ("nt:cc:captura", "camara", tr("Captura"), false),
        ("nt:cc:grabar", if graba { "detener" } else { "video" }, if graba { tr("Detener") } else { tr("Grabar") }, graba),
        ("nt:cc:lanzador", "cuadricula", "Apps", false),
        ("nt:cc:ajustes", "ajustes", tr("Ajustes"), false),
    ];
    let caja = rect(p - 6.0 * d, y, w - p + 6.0 * d, y + 58.0 * d);
    teclado(a, dc, caja, &teclas.map(|(k, i, n, on)| (k.to_string(), i, n, if !on { None } else if k == "nt:cc:grabar" { Some(crate::tema::estado(crate::tema::Estado::Peligro)) } else { Some(acento) })), hover, d, z);
    y = caja.bottom + 12.0 * d;

    y = en_vivo(a, dc, w, y, d, hover, z);
    notis(a, dc, w, y, d, hover, z);
}

const VIVO_ALTO: f32 = 44.0;

fn alto_vivo() -> f32 {
    match crate::notch_vivo::lineas().len() {
        0 => 0.0,
        n => 8.0 + n as f32 * VIVO_ALTO,
    }
}

/// Lo que esta pasando ahora: bajadas, copias, conversiones, y quien usa la camara o el microfono.
fn en_vivo(a: &App, dc: &ID2D1DeviceContext, w: f32, y0: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) -> f32 {
    let l = crate::notch_vivo::lineas();
    if l.is_empty() {
        return y0;
    }
    let p = LADO * d;
    pelo(dc, p, w - p, y0);
    let mut y = y0 + 4.0 * d;
    for x in &l {
        let r = rect(p - 8.0 * d, y, w - p + 8.0 * d, y + (VIVO_ALTO - 2.0) * d);
        if sobre(hover, &x.zona) {
            rr(dc, r, 12.0 * d, blanco(0.08));
        }
        let color = match x.icono {
            "camara" => crate::tema::estado(crate::tema::Estado::Bien),
            "microfono" => crate::tema::estado(crate::tema::Estado::Aviso),
            "video" => crate::tema::estado(crate::tema::Estado::Peligro),
            _ => crate::tema::acento_a(1.0),
        };
        ico(a, dc, x.icono, rect(p, y, p + 22.0 * d, r.bottom), 16.0 * d, color);
        let (x0, x1) = (p + 34.0 * d, w - p);
        let (ty, det) = (if x.fraccion.is_some() { y + 4.0 * d } else { y + 10.0 * d }, match x.fraccion {
            Some(f) if x.detalle.is_empty() => format!("{} %", (f * 100.0) as u32),
            Some(f) => format!("{} · {} %", x.detalle, (f * 100.0) as u32),
            None => x.detalle.clone(),
        });
        let wd = crate::notch::fmt(a, 11.5 * d, 500).map_or(90.0 * d, |f| render::medir(&a.gpu.dwrite, &f, &det)).min((x1 - x0) * 0.6) + 2.0 * d;
        txt(a, dc, &x.titulo, rect(x0, ty, x1 - wd - 8.0 * d, ty + 21.0 * d), 13.0 * d, 600, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, &det, rect(x1 - wd, ty, x1, ty + 21.0 * d), 11.5 * d, 500, blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
        if let Some(f) = x.fraccion {
            crate::medida::barra(dc, rect(x0, y + 30.0 * d, x1, y + 34.0 * d), f, blanco(0.16), crate::medida::relleno());
        }
        z.push((x.zona.clone(), r));
        y += VIVO_ALTO * d;
    }
    y + 4.0 * d
}

/// Verse antes de una llamada. La camara se prende solo con el boton.
fn espejo(a: &App, dc: &ID2D1DeviceContext, w: f32, h: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let tr = crate::i18n::tr;
    let r = rect(14.0 * d, 4.0 * d, w - 14.0 * d, h - 14.0 * d);
    let encima = sobre(hover, "nt:espejo");
    z.push(("nt:espejo".into(), r));
    if let Some(c) = crate::notch_vivo::espejo_cuadro() {
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_NONE, colorContext: std::mem::ManuallyDrop::new(None) };
        if let Ok(b) = unsafe { dc.CreateBitmap(windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: c.0, height: c.1 }, Some(c.2.as_ptr() as *const _), c.0 * 4, &p) } {
            // Dado vuelta, como un espejo de verdad.
            unsafe {
                dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: -1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: w, M32: 0.0 });
                render::dibujar_imagen(dc, &b, r, 18.0 * d);
                dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            }
        }
        if encima {
            let t = tr("Clic para apagar");
            let c = rect(w / 2.0 - 70.0 * d, r.bottom - 38.0 * d, w / 2.0 + 70.0 * d, r.bottom - 12.0 * d);
            rr(dc, c, 13.0 * d, rgba(0.0, 0.0, 0.0, 0.6));
            txt(a, dc, t, c, 12.0 * d, 600, rgba(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        return;
    }
    rr(dc, r, 18.0 * d, blanco(if encima { 0.10 } else { 0.06 }));
    let cy = (r.top + r.bottom) / 2.0;
    ico(a, dc, "camara", rect(r.left, cy - 58.0 * d, r.right, cy - 10.0 * d), 34.0 * d, blanco(0.6));
    let (t, s) = if crate::notch_vivo::espejo_encendido() {
        (tr("Abriendo la cámara…"), "")
    } else if crate::notch_vivo::espejo_fallo() {
        (tr("No se pudo usar la cámara"), tr("No hay ninguna, otra app la está usando o Windows no da permiso."))
    } else {
        (tr("Mírate antes de una llamada"), tr("Clic para prender la cámara. No se graba ni sale del equipo."))
    };
    txt(a, dc, t, rect(r.left, cy, r.right, cy + 24.0 * d), 14.5 * d, 650, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
    txt(a, dc, s, rect(r.left + 10.0 * d, cy + 24.0 * d, r.right - 10.0 * d, cy + 44.0 * d), 12.0 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
}

/// Varias acciones en una sola pieza, separadas por un pelo. `on`: el color si esta encendida.
fn teclado(a: &App, dc: &ID2D1DeviceContext, r: D2D_RECT_F, teclas: &[(String, &str, &str, Option<D2D1_COLOR_F>)], hover: Option<&str>, d: f32, z: &mut Vec<(String, D2D_RECT_F)>) {
    let rad = 16.0 * d;
    tarjeta(dc, r, rad, false);
    let tw = (r.right - r.left) / teclas.len() as f32;
    for (i, (k, ic, nombre, on)) in teclas.iter().enumerate() {
        let x = r.left + i as f32 * tw;
        let c = rect(x, r.top, x + tw, r.bottom);
        let encima = sobre(hover, k);
        if encima {
            rr(dc, rect(c.left + 4.0 * d, c.top + 4.0 * d, c.right - 4.0 * d, c.bottom - 4.0 * d), rad - 4.0 * d, blanco(0.09));
        }
        if i > 0 {
            rr(dc, rect(x, r.top + 16.0 * d, x + 1.0, r.bottom - 16.0 * d), 0.0, blanco(0.10));
        }
        ico(a, dc, ic, rect(c.left, c.top + 8.0 * d, c.right, c.top + 32.0 * d), 17.0 * d, on.unwrap_or(blanco(if encima { 1.0 } else { 0.88 })));
        txt(a, dc, nombre, rect(c.left + 3.0 * d, c.top + 33.0 * d, c.right - 3.0 * d, c.bottom - 6.0 * d), 11.0 * d, 550, blanco(if encima { 0.95 } else { 0.62 }), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k.clone(), c));
    }
}

/// Las cuatro filas de la tarjeta «Hoy»: (zona, icono, titulo, detalle).
fn hoy(a: &App) -> [(&'static str, &'static str, String, String); 4] {
    let tr = crate::i18n::tr;
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let (anio, mes, dia) = (t.wYear as i32, t.wMonth as i32, t.wDay as u32);
    let ahora = format!("{:02}:{:02}", t.wHour, t.wMinute);

    let clima = match a.clima.leer() {
        Some(c) => {
            let (desc, ic) = crate::clima::estado(c.codigo, c.es_dia);
            let rango = c.dias.first().map(|x| format!(" · {}° / {}°", x.max.round(), x.min.round())).unwrap_or_default();
            ("nt:item:clima", ic, format!("{}° {}", c.temp.round(), tr(desc)), format!("{}{rango}", c.ciudad))
        }
        None => ("nt:item:clima", "nube_sol", tr("Clima").into(), tr("Sin datos").into()),
    };

    a.google.ver_mes(anio, mes);
    let fecha = format!("{anio}-{mes:02}-{dia:02}");
    let evento = a.google.estado.lock().ok().and_then(|e| proximo(&e.eventos, &fecha, &ahora));
    let evento = match evento {
        Some((titulo, hora)) => ("nt:item:reloj", "calendario", titulo, hora.unwrap_or_else(|| tr("Todo el día").into())),
        None => ("nt:item:reloj", "calendario", crate::i18n::dia_mes(dia, mes as usize - 1), tr("Sin eventos hoy").into()),
    };

    // La cuenta atras que corre gana a la proxima alarma.
    let alarma = if let Some(c) = a.reloj.temporizador.as_ref() {
        ("nt:item:alarmas", "cronometro", crate::alarmas::reloj_mm_ss(c.restante()), tr("Temporizador").into())
    } else {
        match alarma_proxima(&a.cfg.alarmas.alarmas, (t.wDayOfWeek as u32 + 6) % 7, t.wHour as u32 * 60 + t.wMinute as u32) {
            Some((al, faltan, dia)) => {
                let cuando = if faltan == 0 { tr("Hoy") } else { crate::i18n::dia_largo(dia as usize) };
                ("nt:item:alarmas", "alarma", format!("{:02}:{:02}", al.hora, al.minuto), format!("{} · {cuando}", al.nombre))
            }
            None => ("nt:item:alarmas", "alarma", tr("Alarmas").into(), tr("Sin alarmas").into()),
        }
    };

    let tarea = match a.tareas.siguiente() {
        Some(x) => ("nt:item:tareas", "nota", x.texto.clone(), format!("{}: {}", tr("Pendientes"), a.tareas.pendientes())),
        None => ("nt:item:tareas", "nota", tr("Pendientes").into(), tr("Sin tareas pendientes").into()),
    };
    [clima, evento, alarma, tarea]
}

/// El evento de hoy que sigue (o el que esta pasando); si no queda ninguno con hora, uno de todo el dia.
fn proximo(ev: &[crate::google::Evento], fecha: &str, ahora: &str) -> Option<(String, Option<String>)> {
    let de_hoy = || ev.iter().filter(|e| e.fecha == fecha);
    let sigue = de_hoy().filter(|e| e.hora.is_some()).filter(|e| e.fin_fecha.as_str() > fecha || e.fin_hora.as_deref().or(e.hora.as_deref()) >= Some(ahora)).min_by(|x, y| x.hora.cmp(&y.hora));
    sigue.or_else(|| de_hoy().find(|e| e.hora.is_none())).map(|e| (e.titulo.clone(), e.hora.clone()))
}

/// La proxima alarma activa: (alarma, dias que faltan, dia de la semana con lunes = 0).
fn alarma_proxima(l: &[crate::config::Alarma], hoy: u32, minuto: u32) -> Option<(&crate::config::Alarma, u32, u32)> {
    l.iter()
        .filter(|x| x.activa)
        .filter_map(|x| {
            let m = x.hora * 60 + x.minuto;
            (0..=7).find(|f| (*f > 0 || m > minuto) && (x.dias.is_empty() || x.dias.contains(&(((hoy + f) % 7) as u8)))).map(|f| (f * 1440 + m, x, f))
        })
        .min_by_key(|k| k.0)
        .map(|(_, x, f)| (x, f, (hoy + f) % 7))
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
    // Sobre la caratula oscurecida la tinta es blanca con cualquier tema.
    let con_arte = art.is_some();
    let blanco = |al: f32| if con_arte { rgba(1.0, 1.0, 1.0, al) } else { blanco(al) };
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
                            // Recortado a una tarjeta redondeada con margen: antes llenaba el
                            // rectangulo entero, con esquinas rectas que no seguian las del notch
                            // y tocando el borde de abajo.
                            let caja = D2D1_ROUNDED_RECT { rect: rect(8.0 * d, 0.0, w - 8.0 * d, h - 8.0 * d), radiusX: 18.0 * d, radiusY: 18.0 * d };
                            let mascara: Option<ID2D1Geometry> = dc.GetFactory().ok().and_then(|f| f.CreateRoundedRectangleGeometry(&caja).ok()).and_then(|g| windows::core::Interface::cast(&g).ok());
                            let p = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: rect(0.0, 0.0, w, h),
                                geometricMask: std::mem::ManuallyDrop::new(mascara),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
                                opacity: 0.42,
                                opacityBrush: std::mem::ManuallyDrop::new(None),
                                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                            };
                            // La caratula va translucida sobre negro: en Mapple el notch no lo es.
                            if crate::tema::t().refinado {
                                rr(dc, caja.rect, caja.radiusX, rgba(0.05, 0.04, 0.05, 1.0));
                            }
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
    let grueso = if arrastra || sobre(hover, k) { 8.0 * d } else { 6.0 * d };
    let rp = rect(p, py - grueso / 2.0, w - p, py + grueso / 2.0);
    crate::medida::avance(dc, rp, frac, blanco(0.18), crate::medida::relleno(), arrastra || sobre(hover, k), d);
    if m.duracion > 0.0 {
        z.push((k.into(), rect(p, py - 13.0 * d, w - p, py + 13.0 * d)));
        let pos = if arrastra { m.duracion * arr.frac as f64 } else { m.posicion_ahora() };
        txt(a, dc, &crate::media::tiempo(pos), rect(p, py + 12.0 * d, p + 90.0 * d, py + 30.0 * d), 11.5 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, &format!("-{}", crate::media::tiempo((m.duracion - pos).max(0.0))), rect(w - p - 90.0 * d, py + 12.0 * d, w - p, py + 30.0 * d), 11.5 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
    // Botones.
    let by = py + 52.0 * d;
    let cx = w / 2.0;
    for (k, ic, x, rad, principal) in [("media:prev", "anterior", cx - 76.0 * d, 22.0 * d, false), ("media:play", if m.reproduciendo { "pausa" } else { "play" }, cx, 29.0 * d, true), ("media:next", "siguiente", cx + 76.0 * d, 22.0 * d, false)] {
        let hv = sobre(hover, k);
        if principal {
            let lleno = crate::medida::relleno();
            circ(dc, x, by, rad * if hv { 1.06 } else { 1.0 }, lleno);
            ico(a, dc, ic, rect(x - rad, by - rad, x + rad, by + rad), 22.0 * d, crate::tema::sobre(lleno));
        } else {
            if hv {
                circ(dc, x, by, rad, blanco(0.13));
            }
            ico(a, dc, ic, rect(x - rad, by - rad, x + rad, by + rad), 20.0 * d, blanco(0.95));
        }
        z.push((k.to_string(), rect(x - rad, by - rad, x + rad, by + rad)));
    }
    if a.cfg.notch.letra {
        let y = by + 40.0 * d;
        let (l1, l2) = crate::notch_vivo::letra(&m).unwrap_or_default();
        txt(a, dc, if l1.is_empty() && l2.is_empty() { "" } else if l1.is_empty() { "♪" } else { &l1 }, rect(p, y, w - p, y + 22.0 * d), 14.0 * d, 650, blanco(0.97), DWRITE_TEXT_ALIGNMENT_CENTER);
        txt(a, dc, &l2, rect(p, y + 22.0 * d, w - p, y + 40.0 * d), 12.0 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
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
    // Acomodarlas: cada tecla dibuja como quedan.
    let y = 6.0 * d + v.len().min(MAX_VENTANAS).div_ceil(2) as f32 * (ch + g);
    let volver = crate::acomodar::se_puede_volver();
    let n = crate::acomodar::FORMAS.len() + volver as usize;
    let tw = (w - 2.0 * p - (n - 1) as f32 * 6.0 * d) / n as f32;
    for i in 0..n {
        let x = p + i as f32 * (tw + 6.0 * d);
        let r = rect(x, y, x + tw, y + 60.0 * d);
        let (k, nombre) = crate::acomodar::FORMAS.get(i).map_or(("volver", "Como estaban"), |f| *f);
        let zona = format!("nt:aco:{k}");
        rr(dc, r, 12.0 * d, blanco(if sobre(hover, &zona) { 0.14 } else { 0.06 }));
        let caja = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1600, bottom: 1000 };
        let (mw, mh) = (40.0 * d, 25.0 * d);
        let (mx, my) = (x + (tw - mw) / 2.0, y + 9.0 * d);
        if k == "volver" {
            ico(a, dc, "reiniciar", rect(mx, my, mx + mw, my + mh), 17.0 * d, blanco(0.8));
        }
        for q in crate::acomodar::lugares(k, if k == "volver" { 0 } else { 4 }, caja, 50) {
            let e = mw / 1600.0;
            rr(dc, rect(mx + q.left as f32 * e, my + q.top as f32 * e, mx + q.right as f32 * e, my + q.bottom as f32 * e), 2.0 * d, blanco(if k == "cascada" { 0.35 } else { 0.75 }));
        }
        txt(a, dc, crate::i18n::tr(nombre), rect(x + 3.0 * d, y + 38.0 * d, x + tw - 3.0 * d, y + 56.0 * d), 10.0 * d, 550, blanco(0.65), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((zona, r));
    }
}

#[allow(clippy::too_many_arguments)]
fn mas(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, cache: &mut Cache, z: &mut Vec<(String, D2D_RECT_F)>) {
    let (chips, bandeja) = items_mas(a);
    let p = 14.0 * d;
    let g = 8.0 * d;
    let cw = (w - 2.0 * p - 3.0 * g) / 4.0;
    let chh = 82.0 * d;
    for (i, it) in chips.iter().enumerate() {
        let x = p + (i % 4) as f32 * (cw + g);
        let y = 6.0 * d + (i / 4) as f32 * (chh + g);
        let k = format!("nt:item:{}", it.id);
        let r = rect(x, y, x + cw, y + chh);
        tarjeta(dc, r, 16.0 * d, sobre(hover, &k));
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
        // El dato y, debajo, de que es: «37 %» solo no decia nada.
        let n = corto(&it.id);
        if it.texto.trim().is_empty() || it.texto == n {
            rotulo(a, dc, &n, rect(r.left + 6.0 * d, r.top + 40.0 * d, r.right - 6.0 * d, r.bottom - 10.0 * d), 11.0 * d, 550, blanco(0.8));
        } else {
            txt(a, dc, &it.texto, rect(r.left + 6.0 * d, r.top + 38.0 * d, r.right - 6.0 * d, r.top + 56.0 * d), 12.0 * d, 600, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
            txt(a, dc, &n, rect(r.left + 6.0 * d, r.top + 56.0 * d, r.right - 6.0 * d, r.top + 73.0 * d), 10.5 * d, 500, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        z.push((k, r));
    }
    if bandeja.is_empty() {
        return;
    }
    let y0 = 6.0 * d + chips.len().div_ceil(4).max(1) as f32 * (chh + g) + 4.0 * d;
    txt(a, dc, crate::i18n::tr("Bandeja del sistema"), rect(p + 4.0 * d, y0, w - p, y0 + 20.0 * d), 11.0 * d, 650, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
    let lado = 36.0 * d;
    let por_fila = bandeja_por_fila(w, d);
    for (i, it) in bandeja.iter().enumerate() {
        let x = p + (i % por_fila) as f32 * (lado + 2.0 * d);
        let y = y0 + 24.0 * d + (i / por_fila) as f32 * (lado + 6.0 * d);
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
/// Escritorios virtuales: una tarjeta por escritorio (el actual con el acento), y un «+» para
/// sumar otro. Clic cambia; el botón de abajo cierra el actual.
fn escritorios(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let e = crate::escritorios::estado();
    let p = 14.0 * d;
    let g = 8.0 * d;
    let tw = (w - 2.0 * p - 3.0 * g) / 4.0;
    let th = 88.0 * d;
    let acento = crate::tema::acento_a(1.0);
    let n = e.nombres.len().max(1);
    for i in 0..=n {
        let x = p + (i % 4) as f32 * (tw + g);
        let y = 6.0 * d + (i / 4) as f32 * (th + g);
        let r = rect(x, y, x + tw, y + th);
        if i == n {
            let k = "nt:esc:nuevo".to_string();
            tarjeta(dc, r, 16.0 * d, sobre(hover, &k));
            txt(a, dc, "+", rect(r.left, r.top + 8.0 * d, r.right, r.top + 52.0 * d), 30.0 * d, 300, blanco(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
            txt(a, dc, crate::i18n::tr("Agregar"), rect(r.left, r.bottom - 30.0 * d, r.right, r.bottom - 8.0 * d), 11.0 * d, 550, blanco(0.7), DWRITE_TEXT_ALIGNMENT_CENTER);
            z.push((k, r));
            continue;
        }
        let k = format!("nt:esc:{i}");
        let actual = i == e.actual;
        if actual {
            rr(dc, r, 16.0 * d, D2D1_COLOR_F { a: 0.9, ..acento });
        } else {
            tarjeta(dc, r, 16.0 * d, sobre(hover, &k));
        }
        // Miniatura simbolica de pantalla.
        let m = rect(r.left + 14.0 * d, r.top + 12.0 * d, r.right - 14.0 * d, r.top + 50.0 * d);
        rr(dc, m, 8.0 * d, if actual { negro(0.25, acento) } else { blanco(0.10) });
        txt(a, dc, &(i + 1).to_string(), m, 17.0 * d, 700, if actual { negro(0.85, acento) } else { blanco(0.9) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        // «×» en la esquina para cerrarlo sin entrar.
        if n > 1 {
            let kx = format!("nt:escx:{i}");
            let xr = rect(r.right - 26.0 * d, r.top + 6.0 * d, r.right - 6.0 * d, r.top + 26.0 * d);
            let sobre_x = sobre(hover, &kx);
            if sobre_x || sobre(hover, &k) || actual {
                circ(dc, (xr.left + xr.right) / 2.0, (xr.top + xr.bottom) / 2.0, 10.0 * d, if sobre_x { rgba(1.0, 0.27, 0.23, 0.95) } else if actual { negro(0.25, acento) } else { blanco(0.18) });
                txt(a, dc, "×", xr, 14.0 * d, 600, if actual && !sobre_x { negro(0.8, acento) } else { blanco(0.95) }, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            z.push((kx, xr));
        }
        let nombre = e.nombres.get(i).filter(|x| !x.is_empty()).cloned().unwrap_or_else(|| crate::i18n::fmt("Escritorio {}", &[&(i + 1)]));
        txt(a, dc, &nombre, rect(r.left + 4.0 * d, r.bottom - 30.0 * d, r.right - 4.0 * d, r.bottom - 8.0 * d), 11.0 * d, 600, if actual { negro(0.85, acento) } else { blanco(0.82) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k, r));
    }
}

// ---------------------------------------------------------------------------------------------
// Portapapeles

use crate::portapapeles::{Entrada, Tipo};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Filtro elegido (lugar en FILTROS) y cuantas se saltaron con la rueda.
static FILTRO: AtomicUsize = AtomicUsize::new(0);
static DESDE: AtomicUsize = AtomicUsize::new(0);
/// Lo ultimo que se copio desde aqui, para confirmarlo en su fila.
static COPIADO: std::sync::Mutex<Option<(Entrada, std::time::Instant)>> = std::sync::Mutex::new(None);

const FILTROS: [(&str, Option<Tipo>); 5] = [("Todo", None), ("Texto", Some(Tipo::Texto)), ("Enlaces", Some(Tipo::Enlace)), ("Imágenes", Some(Tipo::Imagen)), ("Archivos", Some(Tipo::Archivos))];
const COPIAS: usize = 6;
const COPIA_FILA: f32 = 52.0;

/// Lugares en el historial de lo que se muestra con el filtro de ahora.
fn copias_lista(a: &App) -> Vec<usize> {
    let tipo = FILTROS[FILTRO.load(Ordering::Relaxed).min(FILTROS.len() - 1)].1;
    let h = &a.portapapeles;
    h.orden().into_iter().filter(|i| tipo.is_none_or(|t| h.lista[*i].tipo == t)).collect()
}

fn alto_copias(a: &App) -> f32 {
    let n = copias_lista(a).len();
    if n == 0 {
        return 38.0 + 84.0;
    }
    38.0 + n.min(COPIAS) as f32 * COPIA_FILA - 6.0 + 34.0
}

/// Rueda: hacia lo mas antiguo (1) o lo mas nuevo (-1).
pub fn desplazar_copias(a: &App, paso: i32) {
    let max = copias_lista(a).len().saturating_sub(COPIAS);
    DESDE.store(DESDE.load(Ordering::Relaxed).saturating_add_signed(paso as isize).min(max), Ordering::Relaxed);
}

/// Clic en el portapapeles. Devuelve true si hay que cerrar el notch y pegar en la app de atras.
pub fn clic_copias(a: &mut App, resto: &str) -> bool {
    let cfg = a.cfg.portapapeles.clone();
    let (que, i) = resto.split_once(':').unwrap_or((resto, ""));
    let i = i.parse::<usize>().unwrap_or(usize::MAX);
    match que {
        "filtro" => {
            FILTRO.store(i.min(FILTROS.len() - 1), Ordering::Relaxed);
            DESDE.store(0, Ordering::Relaxed);
        }
        "usar" | "pegar" => {
            if a.portapapeles.usar(i) {
                if let (Some(e), Ok(mut c)) = (a.portapapeles.lista.get(i), COPIADO.lock()) {
                    *c = Some((e.clone(), std::time::Instant::now()));
                }
                // Al copiarla pasa a ser la primera.
                DESDE.store(0, Ordering::Relaxed);
                return que == "pegar";
            }
        }
        "fijar" => a.portapapeles.fijar(i, &cfg),
        "borrar" => a.portapapeles.borrar(i, &cfg),
        "limpiar" => {
            // El primer clic pregunta; el segundo borra.
            if a.inicio_confirmar.as_deref() == Some("nt:pp:limpiar") {
                a.inicio_confirmar = None;
                a.portapapeles.limpiar(&cfg);
                DESDE.store(0, Ordering::Relaxed);
            } else {
                a.inicio_confirmar = Some("nt:pp:limpiar".into());
            }
            return false;
        }
        _ => {}
    }
    if a.inicio_confirmar.as_deref() == Some("nt:pp:limpiar") {
        a.inicio_confirmar = None;
    }
    false
}

/// Historial del portapapeles: filtros arriba y una fila por elemento. Un clic lo copia; al pasar el
/// mouse aparecen pegar, fijar y borrar.
fn copias(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let tr = crate::i18n::tr;
    let h = &a.portapapeles;
    let p = MARGEN * d;
    let acento = crate::tema::acento_a(1.0);
    // Filtros.
    let filtro = FILTRO.load(Ordering::Relaxed);
    let mut x = p;
    for (i, (n, _)) in FILTROS.iter().enumerate() {
        let n = tr(n);
        let ancho = crate::notch::fmt(a, 11.5 * d, 600).map_or(60.0 * d, |f| render::medir(&a.gpu.dwrite, &f, n)) + 22.0 * d;
        let r = rect(x, 4.0 * d, (x + ancho).min(w - p), 30.0 * d);
        let k = format!("nt:pp:filtro:{i}");
        let sel = i == filtro;
        rr(dc, r, 13.0 * d, if sel { blanco(0.92) } else { blanco(if sobre(hover, &k) { 0.15 } else { 0.08 }) });
        txt(a, dc, n, r, 11.5 * d, 600, if sel { negro(0.9, blanco(0.92)) } else { blanco(0.8) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k, r));
        x += ancho + 6.0 * d;
    }
    let lista = copias_lista(a);
    let y0 = 38.0 * d;
    if lista.is_empty() {
        let r = rect(p, y0, w - p, y0 + 84.0 * d);
        tarjeta(dc, r, 14.0 * d, false);
        ico(a, dc, "portapapeles", rect(r.left, r.top + 12.0 * d, r.right, r.top + 42.0 * d), 20.0 * d, blanco(0.4));
        let t = if h.lista.is_empty() { tr("Copia algo y aparecerá aquí.") } else { tr("Nada de este tipo.") };
        txt(a, dc, t, rect(r.left, r.top + 46.0 * d, r.right, r.top + 70.0 * d), 12.0 * d, 500, blanco(0.55), DWRITE_TEXT_ALIGNMENT_CENTER);
        return;
    }
    let desde = DESDE.load(Ordering::Relaxed).min(lista.len().saturating_sub(COPIAS));
    let copiado = COPIADO.lock().ok().and_then(|c| c.clone()).filter(|c| c.1.elapsed().as_millis() < 1600).map(|c| c.0);
    for (n, &i) in lista.iter().skip(desde).take(COPIAS).enumerate() {
        let e = &h.lista[i];
        let r = rect(p, y0 + n as f32 * COPIA_FILA * d, w - p, y0 + (n as f32 * COPIA_FILA + COPIA_FILA - 6.0) * d);
        let existe = h.existe(e);
        let ks = ["usar", "pegar", "fijar", "borrar"].map(|q| format!("nt:pp:{q}:{i}"));
        let encima = ks.iter().any(|k| sobre(hover, k));
        let recien = copiado.as_ref() == Some(e);
        if encima && existe {
            rr(dc, r, 13.0 * d, blanco(0.08));
        } else if n > 0 {
            pelo(dc, r.left + 62.0 * d, r.right - 8.0 * d, r.top - 3.0 * d);
        }
        // Vista previa a la izquierda.
        let lado = r.bottom - r.top - 10.0 * d;
        let v = rect(r.left + 5.0 * d, r.top + 5.0 * d, r.left + 5.0 * d + lado, r.bottom - 5.0 * d);
        rr(dc, v, 9.0 * d, blanco(0.07));
        match h.miniatura(dc, e) {
            Some(b) if e.tipo == Tipo::Imagen => render::dibujar_imagen(dc, &b, v, 9.0 * d),
            Some(b) => render::dibujar_imagen(dc, &b, rect(v.left + 5.0 * d, v.top + 5.0 * d, v.right - 5.0 * d, v.bottom - 5.0 * d), 0.0),
            None => {
                let ic = match e.tipo {
                    Tipo::Texto => "documento",
                    Tipo::Enlace => "red",
                    Tipo::Archivos => "carpeta",
                    Tipo::Imagen => "imagen",
                };
                ico(a, dc, ic, v, 15.0 * d, if e.tipo == Tipo::Enlace { acento } else { blanco(0.75) });
            }
        }
        // Botones: solo con el mouse encima; la estrella queda si esta fijada.
        let mut der = r.right - 8.0 * d;
        if encima {
            for (k, ic, on) in [(&ks[3], "basura", false), (&ks[2], "estrella", e.fijada), (&ks[1], "portapapeles", false)] {
                if k == &ks[1] && !existe {
                    continue;
                }
                let b = rect(der - 28.0 * d, (r.top + r.bottom) / 2.0 - 14.0 * d, der, (r.top + r.bottom) / 2.0 + 14.0 * d);
                if sobre(hover, k) {
                    rr(dc, b, 9.0 * d, blanco(0.16));
                }
                ico(a, dc, ic, b, 13.5 * d, if on { acento } else { blanco(if sobre(hover, k) { 1.0 } else { 0.7 }) });
                z.push((k.clone(), b));
                der -= 30.0 * d;
            }
        } else if e.fijada {
            ico(a, dc, "estrella", rect(der - 24.0 * d, r.top, der, r.bottom), 12.0 * d, acento);
            der -= 28.0 * d;
        }
        let x0 = v.right + 11.0 * d;
        let claro = if existe { 0.95 } else { 0.4 };
        let medio = (r.top + r.bottom) / 2.0;
        txt(a, dc, &e.titulo(), rect(x0, r.top + 5.0 * d, der - 4.0 * d, medio + 1.0 * d), 12.5 * d, 600, blanco(claro), DWRITE_TEXT_ALIGNMENT_LEADING);
        // Con el mouse en un boton se dice que hace.
        let (t, c) = if recien {
            (tr("Copiado").to_string(), acento)
        } else if sobre(hover, &ks[1]) {
            (tr("Pegar en la app que estás usando").to_string(), blanco(0.75))
        } else if sobre(hover, &ks[2]) {
            (if e.fijada { tr("Dejar de fijar") } else { tr("Fijar arriba") }.to_string(), blanco(0.75))
        } else if sobre(hover, &ks[3]) {
            (tr("Borrar").to_string(), blanco(0.75))
        } else {
            (e.detalle(existe), blanco(0.5))
        };
        txt(a, dc, &t, rect(x0, medio + 1.0 * d, der - 4.0 * d, r.bottom - 5.0 * d), 10.5 * d, 500, c, DWRITE_TEXT_ALIGNMENT_LEADING);
        if existe {
            z.push((ks[0].clone(), r));
        }
    }
    // Pie: cuantas hay y borrar todo.
    let y = y0 + (lista.len().min(COPIAS) as f32 * COPIA_FILA - 2.0) * d;
    let t = if lista.len() > COPIAS { format!("{}–{} / {}", desde + 1, (desde + COPIAS).min(lista.len()), lista.len()) } else { crate::i18n::fmt("{} elementos", &[&lista.len()]) };
    txt(a, dc, &t, rect(p + 4.0 * d, y, w / 2.0, y + 26.0 * d), 11.0 * d, 500, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
    let k = "nt:pp:limpiar";
    let seguro = a.inicio_confirmar.as_deref() == Some(k);
    let r = rect(w / 2.0, y, w - p, y + 26.0 * d);
    txt(a, dc, if seguro { tr("¿Seguro? Lo fijado se queda") } else { tr("Borrar todo") }, rect(r.left, r.top, r.right - 4.0 * d, r.bottom), 11.0 * d, 600, if seguro { crate::tema::estado_a(crate::tema::Estado::Peligro, 1.0) } else { blanco(if sobre(hover, k) { 1.0 } else { 0.6 }) }, DWRITE_TEXT_ALIGNMENT_TRAILING);
    z.push((k.to_string(), r));
}

/// Dispositivos Bluetooth: estado, conectar o desconectar, y la campana que silencia sus avisos.
fn bluetooth(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    let tr = crate::i18n::tr;
    let p = 14.0 * d;
    let acento = crate::tema::acento_a(1.0);
    let on = a.radios.leer().bt;
    // Arriba: encender o apagar, y vincular uno nuevo.
    let cab = rect(p, 4.0 * d, w - p, 50.0 * d);
    let medio = (cab.left + cab.right) / 2.0;
    let estado = if on { tr("Activado") } else { tr("Desactivado") };
    for (k, ic, nombre, activo, r) in [("nt:cc:bt", "bluetooth", format!("Bluetooth · {estado}"), on, rect(cab.left, cab.top, medio - 4.0 * d, cab.bottom)), ("bt:agregar", "mas", tr("Agregar dispositivo").to_string(), false, rect(medio + 4.0 * d, cab.top, cab.right, cab.bottom))] {
        tarjeta(dc, r, 16.0 * d, sobre(hover, k));
        let rad = 13.0 * d;
        let (cx, cy) = (r.left + 12.0 * d + rad, (r.top + r.bottom) / 2.0);
        circ(dc, cx, cy, rad, if activo { acento } else { blanco(0.16) });
        ico(a, dc, ic, rect(cx - rad, cy - rad, cx + rad, cy + rad), 13.0 * d, sobre_circulo(activo, acento));
        txt(a, dc, &nombre, rect(cx + rad + 8.0 * d, r.top, r.right - 8.0 * d, r.bottom), 11.5 * d, 600, blanco(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
        z.push((k.to_string(), r));
    }
    let lista = a.bt.leer();
    if lista.is_empty() {
        txt(a, dc, tr("No hay dispositivos vinculados."), rect(p, 58.0 * d, w - p, 112.0 * d), 12.0 * d, 500, blanco(0.45), DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    for (i, dv) in lista.iter().take(MAX_BT).enumerate() {
        let y = (58.0 + 62.0 * i as f32) * d;
        let r = rect(p, y, w - p, y + 54.0 * d);
        if i > 0 {
            pelo(dc, r.left + 54.0 * d, r.right, r.top - 4.0 * d);
        }
        let cy = (r.top + r.bottom) / 2.0;
        let rad = 16.0 * d;
        let cx = r.left + 12.0 * d + rad;
        let lleno = crate::medida::relleno();
        circ(dc, cx, cy, rad, if dv.conectado { lleno } else { blanco(0.12) });
        ico(a, dc, "bluetooth", rect(cx - rad, cy - rad, cx + rad, cy + rad), 15.0 * d, if dv.conectado { crate::tema::sobre(lleno) } else { blanco(0.6) });
        // Campana: encendida avisa; apagada, ese dispositivo no muestra avisos.
        let avisa = !a.cfg.notch.disp_silenciados.contains(&dv.nombre);
        let kc = format!("nt:btav:{}", dv.nombre);
        let (bx, br) = (r.right - 26.0 * d, 14.0 * d);
        let rc = rect(bx - br, cy - br, bx + br, cy + br);
        circ(dc, bx, cy, br, blanco(if sobre(hover, &kc) { 0.26 } else { 0.12 }));
        ico(a, dc, "campana", rc, 13.0 * d, blanco(if avisa { 0.95 } else { 0.4 }));
        if !avisa {
            if let Ok(b) = render::pincel(dc, &rgba(1.0, 0.27, 0.23, 1.0)) {
                let s = 7.0 * d;
                unsafe { dc.DrawLine(D2D_POINT_2F { x: bx - s, y: cy - s }, D2D_POINT_2F { x: bx + s, y: cy + s }, &b, 1.8 * d, None) };
            }
        }
        z.push((kc, rc));
        // Conectar o desconectar.
        let k = format!("btdev:{i}");
        let rb = rect(rc.left - 104.0 * d, cy - 13.0 * d, rc.left - 8.0 * d, cy + 13.0 * d);
        rr(dc, rb, 13.0 * d, blanco(if sobre(hover, &k) { 0.26 } else { 0.14 }));
        let accion = if dv.pendiente.is_some() { "…" } else if dv.conectado { tr("Desconectar") } else { tr("Conectar") };
        txt(a, dc, accion, rb, 11.0 * d, 600, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
        z.push((k, rb));
        let tx = cx + rad + 10.0 * d;
        let mut det = if dv.conectado { tr("Conectado") } else { tr("Desconectado") }.to_string();
        if !avisa {
            det = format!("{det} · {}", tr("Sin avisos"));
        }
        txt(a, dc, &dv.nombre, rect(tx, cy - 18.0 * d, rb.left - 6.0 * d, cy), 12.5 * d, 620, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        txt(a, dc, &det, rect(tx, cy, rb.left - 6.0 * d, cy + 16.0 * d), 10.5 * d, 450, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
}

fn interruptores(a: &App, dc: &ID2D1DeviceContext, w: f32, d: f32, hover: Option<&str>, z: &mut Vec<(String, D2D_RECT_F)>) {
    // Lo que queda encendido o apagado va en una lista a dos columnas con su palanca; lo que se hace una
    // vez, en una pieza de teclas. Asi no se confunden.
    let p = LADO * d;
    let hueco = 26.0 * d;
    let cw = (w - 2.0 * p - hueco) / 2.0;
    let fh = 44.0 * d;
    let estados: Vec<_> = crate::interruptores::LISTA.iter().filter(|x| !x.3).collect();
    let filas = estados.len().div_ceil(2);
    for (i, (id, nombre, icono, _)) in estados.iter().enumerate() {
        let (c, f) = (i / filas, i % filas);
        let x = p + c as f32 * (cw + hueco);
        let y = 4.0 * d + f as f32 * fh;
        let k = format!("nt:sw:{id}");
        let on = crate::interruptores::estado(a, id);
        let encima = sobre(hover, &k);
        if f > 0 {
            pelo(dc, x, x + cw, y);
        }
        if encima {
            rr(dc, rect(x - 8.0 * d, y + 3.0 * d, x + cw + 8.0 * d, y + fh - 2.0 * d), 11.0 * d, blanco(0.07));
        }
        ico(a, dc, icono, rect(x, y, x + 20.0 * d, y + fh), 16.0 * d, blanco(if on { 0.98 } else { 0.55 }));
        txt(a, dc, crate::i18n::tr(nombre), rect(x + 30.0 * d, y, x + cw - 44.0 * d, y + fh), 12.5 * d, 550, blanco(if on { 0.98 } else { 0.8 }), DWRITE_TEXT_ALIGNMENT_LEADING);
        let col = if *id == "mic" { crate::tema::estado(crate::tema::Estado::Peligro) } else { crate::medida::relleno() };
        palanca(dc, x + cw - 34.0 * d, y + fh / 2.0, on, col, d);
        z.push((k, rect(x, y, x + cw, y + fh)));
    }
    let y = 4.0 * d + filas as f32 * fh + 14.0 * d;
    let acciones: Vec<(String, &str, &str, Option<D2D1_COLOR_F>)> = crate::interruptores::LISTA.iter().filter(|x| x.3).map(|(id, n, i, _)| (format!("nt:sw:{id}"), *i, crate::i18n::tr(n), None)).collect();
    teclado(a, dc, rect(p - 6.0 * d, y, w - p + 6.0 * d, y + 58.0 * d), &acciones, hover, d, z);
}

/// Palanca de encendido y apagado.
fn palanca(dc: &ID2D1DeviceContext, x: f32, cy: f32, on: bool, color: D2D1_COLOR_F, d: f32) {
    let (w, h) = (34.0 * d, 20.0 * d);
    rr(dc, rect(x, cy - h / 2.0, x + w, cy + h / 2.0), h / 2.0, if on { color } else { blanco(0.18) });
    let rad = h / 2.0 - 3.0 * d;
    circ(dc, if on { x + w - h / 2.0 } else { x + h / 2.0 }, cy, rad, if on { crate::tema::sobre(color) } else { blanco(0.85) });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn pestanas_en_grupos() {
        let w: Vec<String> = ["control", "mas", "reloj", "cpu", "alarmas", "musica"].iter().map(|s| s.to_string()).collect();
        let g = grupos(&w);
        assert_eq!(g.iter().map(|x| x.0).collect::<Vec<_>>(), ["Controles", "Agenda", "Equipo", "Música", "Más"]);
        assert_eq!(g[1].1, ["reloj", "alarmas"]);
        // Ninguna pestaña elegida se pierde.
        assert_eq!(g.iter().map(|x| x.1.len()).sum::<usize>(), w.len());
    }

    #[test]
    fn que_viene_hoy() {
        let al = |hora, dias: &[u8]| crate::config::Alarma { hora, minuto: 0, dias: dias.to_vec(), ..Default::default() };
        // Lunes 08:00: la de las 7 de hoy ya paso, toca la del martes.
        let l = [al(7, &[0, 1]), al(9, &[2])];
        let (x, f, d) = alarma_proxima(&l, 0, 480).unwrap();
        assert_eq!((x.hora, f, d), (7, 1, 1));
        // Solo los lunes y ya paso: el lunes que viene.
        assert_eq!(alarma_proxima(&[al(7, &[0])], 0, 480).unwrap().1, 7);
        let ev = |t: &str, h: Option<&str>, f: Option<&str>| crate::google::Evento { titulo: t.into(), fecha: "2026-12-16".into(), fin_fecha: "2026-12-16".into(), hora: h.map(Into::into), fin_hora: f.map(Into::into), ..Default::default() };
        let e = [ev("feriado", None, None), ev("antes", Some("09:00"), Some("10:00")), ev("ahora", Some("11:00"), Some("12:00"))];
        assert_eq!(proximo(&e, "2026-12-16", "11:30").unwrap().0, "ahora");
        assert_eq!(proximo(&e, "2026-12-16", "13:00").unwrap().0, "feriado");
        assert!(proximo(&e, "2026-12-17", "13:00").is_none());
    }
}

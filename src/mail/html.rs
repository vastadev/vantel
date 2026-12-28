//! El HTML de los correos. Se lee con html5ever (el analizador de Servo) y se convierte en un documento
//! propio de parrafos, cajas, tablas e imagenes que despues dibuja `pintar_html`.
//!
//! No hay navegador: lo que aqui no se entiende (programas, formularios, marcos, objetos, hojas de
//! estilo de otro sitio) simplemente no existe, asi que un correo no tiene con que ejecutar nada ni con
//! que leer archivos de este equipo.

use std::sync::Arc;

use scraper::{ElementRef, Html, Node, Selector};

use super::rico::{enlace_valido, escapar};

pub type Color = [u8; 4];

/// Mas cajas anidadas que esto no se dibujan como cajas (el contenido si).
const MAX_NIVEL: usize = 36;
const MAX_REGLAS: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct Letra {
    pub tam: f32,
    pub negrita: bool,
    pub cursiva: bool,
    pub subrayado: bool,
    pub tachado: bool,
    pub mono: bool,
    pub color: Option<Color>,
    pub fondo: Option<Color>,
    pub enlace: Option<Arc<str>>,
    pub alto: Option<f32>,
    /// Respeta espacios y saltos (`<pre>`).
    pub pre: bool,
}

impl Default for Letra {
    fn default() -> Self {
        Letra { tam: 14.0, negrita: false, cursiva: false, subrayado: false, tachado: false, mono: false, color: None, fondo: None, enlace: None, alto: None, pre: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Medida {
    #[default]
    Auto,
    Px(f32),
    /// De 0 a 1.
    Parte(f32),
}

impl Medida {
    pub fn en(self, total: f32) -> Option<f32> {
        match self {
            Medida::Auto => None,
            Medida::Px(p) => Some(p),
            Medida::Parte(p) => Some(total * p),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Lado {
    #[default]
    Izquierda,
    Centro,
    Derecha,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trozo {
    Texto(String, Letra),
    Imagen { src: String, alt: String, ancho: Medida, alto: Medida, enlace: Option<Arc<str>> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parrafo {
    pub trozos: Vec<Trozo>,
    pub lado: Lado,
}

/// Arriba, derecha, abajo, izquierda.
pub type Lados = [f32; 4];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caja {
    pub id: u32,
    pub hijos: Vec<Nodo>,
    pub margen: Lados,
    pub relleno: Lados,
    pub borde: Lados,
    pub color_borde: Option<Color>,
    pub fondo: Option<Color>,
    pub radio: f32,
    pub ancho: Medida,
    pub max: Medida,
    /// Donde queda si es mas angosta que su lugar.
    pub lado: Lado,
    /// Punto o numero de una lista.
    pub marca: String,
    /// Texto citado de un mensaje anterior: se puede plegar.
    pub cita: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Celda {
    pub caja: Caja,
    pub columnas: usize,
    /// 0 arriba, 1 al medio, 2 abajo.
    pub vertical: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tabla {
    pub caja: Caja,
    pub filas: Vec<Vec<Celda>>,
    pub separacion: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Nodo {
    Parrafo(Parrafo),
    Caja(Caja),
    Tabla(Tabla),
    Raya(Option<Color>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub raiz: Caja,
    /// Trae sus propios colores: se dibuja sobre papel blanco, como lo penso quien lo hizo.
    pub con_colores: bool,
    /// Direcciones de las imagenes de internet.
    pub remotas: Vec<String>,
    /// Sitios de las imagenes invisibles que avisan cuando se abre el correo. No se cargan nunca.
    pub espias: Vec<String>,
    cuenta: u32,
}

// --------------------------------------------------------------------------------------------- CSS

#[derive(Clone, Debug, Default)]
struct Estilo {
    v: Vec<(String, String)>,
}

impl Estilo {
    fn leer(t: &str) -> Estilo {
        let mut v = Vec::new();
        // Un «;» dentro de url(…) o de comillas no separa.
        let (mut ini, mut prof, mut com) = (0, 0i32, None);
        let b = t.as_bytes();
        for i in 0..=b.len() {
            let c = b.get(i).copied().unwrap_or(b';');
            match c {
                b'"' | b'\'' if com.is_none() => com = Some(c),
                _ if com == Some(c) => com = None,
                b'(' if com.is_none() => prof += 1,
                b')' if com.is_none() => prof -= 1,
                b';' if i == b.len() || (com.is_none() && prof <= 0) => {
                    if let Some((k, x)) = t.get(ini..i).and_then(|d| d.split_once(':')) {
                        v.push((k.trim().to_ascii_lowercase(), x.replace("!important", "").trim().to_string()));
                    }
                    ini = i + 1;
                }
                _ => {}
            }
        }
        Estilo { v }
    }
    fn ver(&self, k: &str) -> Option<&str> {
        self.v.iter().rev().find(|x| x.0 == k).map(|x| x.1.as_str()).filter(|x| !x.is_empty())
    }
}

/// «12px», «1.5em», «9pt» o «50%», en puntos de pantalla.
fn largo(t: &str, base: f32) -> Option<f32> {
    let t = t.trim().to_ascii_lowercase();
    let i = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(t.len());
    let n: f32 = t[..i].parse().ok().filter(|n: &f32| n.is_finite())?;
    Some(match t[i..].trim() {
        "px" | "" => n,
        "pt" => n * 4.0 / 3.0,
        "em" | "rem" => n * if t.ends_with("rem") { 14.0 } else { base },
        "%" => n / 100.0 * base,
        "cm" => n * 37.8,
        "mm" => n * 3.78,
        "in" => n * 96.0,
        _ => return None,
    })
}

fn medida(t: &str, base: f32) -> Medida {
    let t = t.trim();
    if let Some(p) = t.strip_suffix('%').and_then(|p| p.trim().parse::<f32>().ok()) {
        return Medida::Parte((p / 100.0).clamp(0.0, 1.0));
    }
    largo(t, base).filter(|n| *n >= 0.0).map_or(Medida::Auto, |n| Medida::Px(n.min(4000.0)))
}

pub fn color(t: &str) -> Option<Color> {
    let t = t.trim().to_ascii_lowercase();
    if let Some(h) = t.strip_prefix('#') {
        let d: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
        return match d.len() {
            3 | 4 => Some([d[0] * 17, d[1] * 17, d[2] * 17, d.get(3).map_or(255, |a| a * 17)]),
            6 | 8 => Some([d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], if d.len() == 8 { d[6] * 16 + d[7] } else { 255 }]),
            _ => None,
        };
    }
    if let Some(a) = t.strip_prefix("rgba(").or_else(|| t.strip_prefix("rgb(")) {
        let n: Vec<f32> = a.trim_end_matches(')').split([',', ' ', '/']).filter(|x| !x.is_empty()).filter_map(|x| x.strip_suffix('%').map_or_else(|| x.parse().ok(), |p| p.parse::<f32>().ok().map(|p| p * 2.55))).collect();
        return (n.len() >= 3).then(|| [n[0] as u8, n[1] as u8, n[2] as u8, n.get(3).map_or(255, |a| (a * 255.0) as u8)]);
    }
    const N: &[(&str, u32)] = &[
        ("black", 0), ("white", 0xffffff), ("red", 0xff0000), ("green", 0x008000), ("blue", 0x0000ff), ("gray", 0x808080), ("grey", 0x808080), ("silver", 0xc0c0c0), ("yellow", 0xffff00), ("orange", 0xffa500), ("purple", 0x800080), ("navy", 0x000080),
        ("teal", 0x008080), ("maroon", 0x800000), ("olive", 0x808000), ("lime", 0x00ff00), ("aqua", 0x00ffff), ("cyan", 0x00ffff), ("fuchsia", 0xff00ff), ("magenta", 0xff00ff), ("pink", 0xffc0cb), ("brown", 0xa52a2a), ("gold", 0xffd700), ("lightgray", 0xd3d3d3),
        ("lightgrey", 0xd3d3d3), ("darkgray", 0xa9a9a9), ("darkgrey", 0xa9a9a9), ("dimgray", 0x696969), ("whitesmoke", 0xf5f5f5), ("lightblue", 0xadd8e6), ("darkblue", 0x00008b), ("darkgreen", 0x006400), ("darkred", 0x8b0000), ("crimson", 0xdc143c),
        ("tomato", 0xff6347), ("coral", 0xff7f50), ("indigo", 0x4b0082), ("violet", 0xee82ee), ("beige", 0xf5f5dc), ("ivory", 0xfffff0), ("royalblue", 0x4169e1), ("steelblue", 0x4682b4), ("dodgerblue", 0x1e90ff),
    ];
    let x = N.iter().find(|n| n.0 == t)?.1;
    Some([(x >> 16) as u8, (x >> 8) as u8, x as u8, 255])
}

fn visible(c: Color) -> Option<Color> {
    (c[3] > 8).then_some(c)
}

/// El color de un «background: …» abreviado.
fn color_de_fondo(t: &str) -> Option<Color> {
    color(t).or_else(|| {
        let i = t.find("rgb");
        match i {
            Some(i) => color(&t[i..t[i..].find(')').map_or(t.len(), |f| i + f + 1)]),
            None => t.split_whitespace().find_map(color),
        }
    })
}

fn lados(t: &str, base: f32) -> Lados {
    let v: Vec<f32> = t.split_whitespace().map(|x| largo(x, base).unwrap_or(0.0)).collect();
    match v[..] {
        [a] => [a; 4],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d, ..] => [a, b, c, d],
        _ => [0.0; 4],
    }
}

/// Las reglas de `<style>`. Las de @media y otras con @ se saltan: son para telefonos.
fn reglas(css: &str) -> Vec<(Selector, Estilo)> {
    let mut t = String::with_capacity(css.len());
    let mut r = css;
    while let Some(i) = r.find("/*") {
        t.push_str(&r[..i]);
        r = r[i..].find("*/").map_or("", |f| &r[i + f + 2..]);
    }
    t.push_str(r);
    let t = t.replace("<!--", "").replace("-->", "");
    let mut v = Vec::new();
    let mut r = t.as_str();
    while let Some(a) = r.find('{') {
        let sel = r[..a].rsplit(['}', ';']).next().unwrap_or("").trim();
        // Hasta la llave que cierra, contando las de adentro.
        let mut n = 0i32;
        let f = r[a..].char_indices().find(|(_, c)| {
            n += (*c == '{') as i32 - (*c == '}') as i32;
            n == 0
        });
        let Some((f, _)) = f else { break };
        let dentro = &r[a + 1..a + f];
        if !sel.starts_with('@') && !dentro.contains('{') {
            let e = Estilo::leer(dentro);
            for s in sel.split(',') {
                // Estados (:hover) y partes inventadas no cuentan en un correo quieto.
                if let Some(s) = Some(s).filter(|s| !s.contains(':')).and_then(|s| Selector::parse(s.trim()).ok()) {
                    v.push((s, e.clone()));
                }
            }
        }
        if v.len() > MAX_REGLAS {
            break;
        }
        r = &r[a + f + 1..];
    }
    v
}

// --------------------------------------------------------------------------------------- documento

struct Lector {
    reglas: Vec<(Selector, Estilo)>,
    doc: Doc,
}

/// Lo que no se muestra nunca, con todo lo que lleva adentro.
fn prohibido(n: &str) -> bool {
    matches!(n, "script" | "style" | "head" | "title" | "meta" | "link" | "base" | "iframe" | "frame" | "frameset" | "object" | "embed" | "applet" | "form" | "input" | "select" | "textarea" | "svg" | "math" | "template" | "noscript" | "audio" | "video" | "canvas" | "dialog" | "portal")
}

fn en_bloque(n: &str) -> bool {
    matches!(n, "html" | "body" | "div" | "p" | "center" | "section" | "article" | "header" | "footer" | "main" | "aside" | "nav" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "dl" | "dt" | "dd" | "blockquote" | "pre" | "address" | "figure" | "figcaption" | "fieldset" | "caption" | "tr" | "tbody" | "thead" | "tfoot" | "td" | "th" | "details" | "summary")
}

pub fn leer(h: &str) -> Doc {
    let html = Html::parse_document(h);
    let css: String = Selector::parse("style").map(|s| html.select(&s).map(|e| e.text().collect::<String>()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let mut l = Lector { reglas: reglas(&css), doc: Doc::default() };
    let mut raiz = Caja::default();
    l.elemento(html.root_element(), &Letra::default(), Lado::Izquierda, &mut raiz, 0, 1);
    podar(&mut raiz);
    l.doc.raiz = raiz;
    l.doc
}

fn vacio(p: &Parrafo) -> bool {
    p.trozos.iter().all(|t| matches!(t, Trozo::Texto(t, l) if !l.pre && t.chars().all(|c| c.is_whitespace() && c != '\u{a0}' && c != '\n')))
}

/// Quita parrafos y cajas que no muestran nada, y los espacios de los bordes.
fn podar(c: &mut Caja) {
    for n in &mut c.hijos {
        match n {
            Nodo::Caja(x) => podar(x),
            Nodo::Tabla(t) => t.filas.iter_mut().flatten().for_each(|x| podar(&mut x.caja)),
            Nodo::Parrafo(p) => {
                if let Some(Trozo::Texto(t, l)) = p.trozos.first_mut() {
                    if !l.pre {
                        *t = t.trim_start_matches(' ').to_string();
                    }
                }
                if let Some(Trozo::Texto(t, l)) = p.trozos.last_mut() {
                    if !l.pre {
                        // Un salto al final no agrega una linea, igual que en un navegador.
                        *t = t.trim_end_matches(' ').strip_suffix('\n').unwrap_or(t.trim_end_matches(' ')).to_string();
                    }
                }
                p.trozos.retain(|t| !matches!(t, Trozo::Texto(t, _) if t.is_empty()));
            }
            Nodo::Raya(_) => {}
        }
    }
    c.hijos.retain(|n| match n {
        Nodo::Parrafo(p) => !p.trozos.is_empty() && !vacio(p),
        Nodo::Caja(x) => !x.hijos.is_empty() || x.fondo.is_some() && x.relleno[0] + x.relleno[2] > 0.0 || x.borde.iter().any(|b| *b > 0.0),
        _ => true,
    });
}

impl Lector {
    fn id(&mut self) -> u32 {
        self.doc.cuenta += 1;
        self.doc.cuenta
    }

    fn estilo(&self, e: &ElementRef) -> Estilo {
        let mut s = Estilo::default();
        for (sel, x) in &self.reglas {
            if sel.matches(e) {
                s.v.extend(x.v.iter().cloned());
            }
        }
        if let Some(t) = e.value().attr("style") {
            s.v.extend(Estilo::leer(t).v);
        }
        s
    }

    fn texto(&self, t: &str, l: &Letra, lado: Lado, c: &mut Caja) {
        let junto = if l.pre {
            t.replace('\t', "    ")
        } else {
            let mut s = String::with_capacity(t.len());
            for x in t.chars() {
                let blanco = matches!(x, ' ' | '\n' | '\r' | '\t' | '\u{c}');
                if !blanco {
                    // Invisibles con que los boletines rellenan la vista previa.
                    if !matches!(x, '\u{200b}' | '\u{200c}' | '\u{feff}' | '\u{34f}' | '\u{ad}') {
                        s.push(x);
                    }
                } else if !s.ends_with(' ') {
                    s.push(' ');
                }
            }
            s
        };
        let p = parrafo(c, lado);
        // Un espacio al comienzo o despues de otro espacio no se ve.
        let pegado = match p.trozos.last() {
            None => true,
            Some(Trozo::Texto(a, _)) => a.ends_with([' ', '\n']),
            Some(_) => false,
        };
        let junto = if !l.pre && pegado { junto.trim_start_matches(' ') } else { &junto };
        if junto.is_empty() {
            return;
        }
        match p.trozos.last_mut() {
            Some(Trozo::Texto(a, m)) if m == l => a.push_str(junto),
            _ => p.trozos.push(Trozo::Texto(junto.to_string(), l.clone())),
        }
    }

    fn elemento(&mut self, e: ElementRef, letra: &Letra, lado: Lado, c: &mut Caja, nivel: usize, numero: usize) {
        let n = e.value().name();
        if prohibido(n) && n != "form" {
            return;
        }
        let s = self.estilo(&e);
        let at = |k: &str| e.value().attr(k);
        let es = |k: &str, v: &str| s.ver(k).is_some_and(|x| x.eq_ignore_ascii_case(v));
        let tam0 = s.ver("font-size").and_then(|t| largo(t, letra.tam));
        let invisible = es("display", "none") || es("visibility", "hidden") || es("mso-hide", "all") || s.ver("opacity").is_some_and(|o| o.parse() == Ok(0.0)) || (s.ver("max-height").and_then(|t| largo(t, 1.0)) == Some(0.0) && s.ver("overflow").is_some()) || at("hidden").is_some();
        if invisible {
            return;
        }
        let mut l = letra.clone();
        self.letra(n, &s, &at, tam0, &mut l);
        let mut lado = lado;
        for t in [at("align").filter(|_| !matches!(n, "table" | "img")), s.ver("text-align"), (n == "center").then_some("center")].into_iter().flatten() {
            lado = match t.to_ascii_lowercase().as_str() {
                "center" => Lado::Centro,
                "right" | "end" => Lado::Derecha,
                "left" | "start" | "justify" => Lado::Izquierda,
                _ => lado,
            };
        }
        match n {
            "br" => {
                let p = parrafo(c, lado);
                match p.trozos.last_mut() {
                    Some(Trozo::Texto(a, m)) => {
                        a.truncate(a.trim_end_matches(' ').len());
                        if *m == l {
                            a.push('\n');
                        } else {
                            p.trozos.push(Trozo::Texto("\n".into(), l));
                        }
                    }
                    _ => p.trozos.push(Trozo::Texto("\n".into(), l)),
                }
                return;
            }
            "hr" => {
                cerrar(c);
                c.hijos.push(Nodo::Raya(s.ver("border-top-color").or(s.ver("color")).and_then(color)));
                return;
            }
            "img" => return self.imagen(&s, &at, &l, lado, c),
            "table" if nivel < MAX_NIVEL => return self.tabla(e, &s, &l, lado, c, nivel),
            _ => {}
        }
        let flotante = s.ver("display").is_some_and(|d| ["inline-block", "inline", "inline-flex"].contains(&d.to_ascii_lowercase().as_str()));
        let bloque = (en_bloque(n) || es("display", "block")) && !flotante;
        if !bloque || nivel >= MAX_NIVEL {
            let marcado = !bloque && s.ver("background-color").or(s.ver("background")).is_some() && (s.ver("padding").is_some() || s.ver("padding-top").is_some());
            if marcado {
                // Un boton: un enlace con fondo y relleno.
                let antes = l.fondo.take();
                let mut b = self.caja(n, &s, &at, &l, lado);
                b.margen = [4.0, 0.0, 4.0, 0.0];
                b.lado = lado;
                b.ancho = Medida::Auto;
                b.max = Medida::Auto;
                self.hijos(e, &l, Lado::Centro, &mut b, nivel + 1);
                b.marca = "=".into();
                l.fondo = antes;
                cerrar(c);
                c.hijos.push(Nodo::Caja(b));
                cerrar(c);
                return;
            }
            return self.hijos(e, &l, lado, c, nivel + 1);
        }
        let mut b = self.caja(n, &s, &at, &l, lado);
        if n == "li" {
            b.marca = if e.parent().and_then(ElementRef::wrap).is_some_and(|p| p.value().name() == "ol") { format!("{numero}.") } else { "•".into() };
            if es("list-style-type", "none") || es("list-style", "none") {
                b.marca.clear();
            }
        }
        b.cita = n == "blockquote" || at("class").is_some_and(|k| ["gmail_quote", "yahoo_quoted", "moz-cite-prefix", "vantel_cita"].iter().any(|x| k.contains(x))) || at("id").is_some_and(|k| k == "divRplyFwdMsg" || k == "appendonsend");
        self.hijos(e, &l, lado, &mut b, nivel + 1);
        cerrar(c);
        // Una caja que no aporta nada no necesita existir: menos anidamiento al dibujar.
        let lisa = Caja { id: b.id, hijos: Vec::new(), lado: b.lado, ..Default::default() };
        if (Caja { hijos: Vec::new(), ..b.clone() }) == lisa {
            c.hijos.append(&mut b.hijos);
        } else {
            c.hijos.push(Nodo::Caja(b));
        }
        cerrar(c);
    }

    fn hijos(&mut self, e: ElementRef, l: &Letra, lado: Lado, c: &mut Caja, nivel: usize) {
        let mut k = e.value().attr("start").and_then(|s| s.parse().ok()).unwrap_or(1usize);
        // Muy hondo ya no hay correo, solo alguien probando el limite.
        if nivel > 220 {
            return;
        }
        for h in e.children() {
            match h.value() {
                Node::Text(t) => self.texto(t, l, lado, c),
                Node::Element(_) => {
                    if let Some(x) = ElementRef::wrap(h) {
                        self.elemento(x, l, lado, c, nivel, k);
                        k += (x.value().name() == "li") as usize;
                    }
                }
                _ => {}
            }
        }
    }

    fn letra<'a>(&mut self, n: &str, s: &Estilo, at: &dyn Fn(&str) -> Option<&'a str>, tam: Option<f32>, l: &mut Letra) {
        match n {
            "b" | "strong" | "th" => l.negrita = true,
            "i" | "em" | "cite" | "address" => l.cursiva = true,
            "u" | "ins" => l.subrayado = true,
            "s" | "strike" | "del" => l.tachado = true,
            "code" | "tt" | "kbd" | "samp" => l.mono = true,
            "pre" => (l.mono, l.pre) = (true, true),
            "small" => l.tam *= 0.85,
            "big" => l.tam *= 1.2,
            "mark" => l.fondo = Some([255, 240, 120, 255]),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                l.negrita = true;
                l.tam = [28.0, 22.0, 18.0, 16.0, 14.0, 13.0][(n.as_bytes()[1] - b'1') as usize];
            }
            "a" => {
                let u = at("href").unwrap_or("").trim();
                if enlace_valido(u) {
                    l.enlace = Some(u.into());
                }
            }
            "font" => {
                l.color = at("color").and_then(color).or(l.color);
                if let Some(t) = at("size").and_then(|t| t.parse::<f32>().ok()) {
                    l.tam = [10.0, 13.0, 14.0, 18.0, 24.0, 32.0, 40.0][(t as usize).clamp(1, 7) - 1];
                }
            }
            _ => {}
        }
        if let Some(t) = tam {
            l.tam = t;
        } else if let Some(t) = s.ver("font-size") {
            l.tam = match t { "small" => 13.0, "x-small" | "xx-small" => 11.0, "large" => 18.0, "x-large" => 24.0, "medium" => 16.0, _ => l.tam };
        }
        // Letra de un punto: texto escondido para los filtros o la vista previa. Queda, pero no estorba.
        l.tam = l.tam.clamp(1.0, 64.0);
        if let Some(c) = s.ver("color").and_then(color).and_then(visible) {
            l.color = Some(c);
        }
        if let Some(p) = s.ver("font-weight") {
            l.negrita = p.eq_ignore_ascii_case("bold") || p.eq_ignore_ascii_case("bolder") || p.parse::<u32>().is_ok_and(|p| p >= 600);
        }
        if let Some(p) = s.ver("font-style") {
            l.cursiva = p.contains("italic") || p.contains("oblique");
        }
        if let Some(p) = s.ver("text-decoration").or(s.ver("text-decoration-line")) {
            l.subrayado = p.contains("underline");
            l.tachado = p.contains("line-through");
        }
        if let Some(p) = s.ver("font-family") {
            l.mono = ["mono", "courier", "consolas", "menlo"].iter().any(|m| p.to_ascii_lowercase().contains(m));
        }
        if let Some(p) = s.ver("white-space") {
            l.pre = p.starts_with("pre") && p != "pre-line";
        }
        if let Some(p) = s.ver("line-height") {
            l.alto = p.parse::<f32>().ok().map(|k| k * l.tam).or_else(|| largo(p, l.tam)).filter(|a| *a >= l.tam * 0.9 && *a < l.tam * 4.0);
        }
        if !en_bloque(n) && n != "table" {
            if let Some(f) = s.ver("background-color").or(s.ver("background")).and_then(color_de_fondo).and_then(visible) {
                l.fondo = Some(f);
            }
        }
        self.doc.con_colores |= l.color.is_some_and(|c| c[0].max(c[1]).max(c[2]) > 60);
    }

    fn caja<'a>(&mut self, n: &str, s: &Estilo, at: &dyn Fn(&str) -> Option<&'a str>, l: &Letra, lado: Lado) -> Caja {
        let em = l.tam;
        let mut b = Caja { id: self.id(), lado, ..Default::default() };
        match n {
            "p" | "dl" | "figure" => b.margen = [em * 0.9, 0.0, em * 0.9, 0.0],
            "ul" | "ol" => b.margen = [em * 0.5, 0.0, em * 0.5, 0.0],
            "li" => b.relleno[3] = 26.0,
            "dd" => b.margen[3] = 26.0,
            "pre" => b.margen = [8.0, 0.0, 8.0, 0.0],
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => b.margen = [em * 0.7, 0.0, em * 0.5, 0.0],
            "blockquote" => {
                b.margen = [4.0, 0.0, 4.0, 0.0];
                b.relleno[3] = 12.0;
                b.borde[3] = 2.0;
            }
            _ => {}
        }
        for (k, v) in [("margin", &mut b.margen), ("padding", &mut b.relleno)] {
            if let Some(t) = s.ver(k) {
                *v = lados(t, em);
            }
            for (i, d) in ["top", "right", "bottom", "left"].iter().enumerate() {
                if let Some(x) = s.ver(&format!("{k}-{d}")).and_then(|t| largo(t, em)) {
                    v[i] = x;
                }
            }
            // Margenes negativos y rellenos enormes sirven para tapar cosas.
            v.iter_mut().for_each(|x| *x = x.clamp(0.0, 160.0));
        }
        let auto = |k: &str| s.ver(k).is_some_and(|t| t.contains("auto"));
        if auto("margin") || (auto("margin-left") && auto("margin-right")) {
            b.lado = Lado::Centro;
        }
        let un_borde = |t: &str| -> (f32, Option<Color>) {
            if t.contains("none") || t.contains("hidden") {
                return (0.0, None);
            }
            let w = t.split_whitespace().find_map(|x| largo(x, em)).unwrap_or(if t.trim().is_empty() { 0.0 } else { 1.0 });
            (w.clamp(0.0, 20.0), color_de_fondo(t))
        };
        for (i, k) in ["border", "border-top", "border-right", "border-bottom", "border-left"].iter().enumerate() {
            if let Some((w, c)) = s.ver(k).map(un_borde) {
                if i == 0 { b.borde = [w; 4] } else { b.borde[i - 1] = w }
                b.color_borde = c.or(b.color_borde);
            }
        }
        if let Some(c) = s.ver("border-color").and_then(color_de_fondo) {
            b.color_borde = Some(c);
        }
        b.fondo = at("bgcolor").and_then(color).into_iter().chain(s.ver("background").and_then(color_de_fondo)).chain(s.ver("background-color").and_then(color)).last().and_then(visible);
        self.doc.con_colores |= b.fondo.is_some();
        b.radio = s.ver("border-radius").and_then(|t| largo(t.split_whitespace().next().unwrap_or(""), em)).unwrap_or(0.0).clamp(0.0, 60.0);
        if !matches!(n, "html" | "body") {
            b.ancho = s.ver("width").or(at("width")).map_or(Medida::Auto, |t| medida(t, em));
        }
        b.max = s.ver("max-width").map_or(Medida::Auto, |t| medida(t, em));
        b
    }

    fn imagen<'a>(&mut self, s: &Estilo, at: &dyn Fn(&str) -> Option<&'a str>, l: &Letra, lado: Lado, c: &mut Caja) {
        let src = at("src").unwrap_or("").trim().to_string();
        let m = |k: &str| s.ver(k).or(at(k)).map_or(Medida::Auto, |t| medida(t, l.tam));
        let (ancho, alto) = (m("width"), m("height"));
        // Una imagen de un punto no es una imagen: avisa a quien la mando que se abrio el correo.
        let punto = |m: Medida| matches!(m, Medida::Px(p) if p <= 2.0);
        if punto(ancho) || punto(alto) {
            if let Some(h) = src.split_once("://").and_then(|x| x.1.split(['/', '?', ':']).next()).filter(|h| h.contains('.')) {
                let h = h.to_lowercase();
                if !self.doc.espias.contains(&h) && self.doc.espias.len() < 50 {
                    self.doc.espias.push(h);
                }
            }
            return;
        }
        let b = src.to_ascii_lowercase();
        let remota = b.starts_with("https://") || b.starts_with("http://");
        if !remota && !b.starts_with("cid:") && !b.starts_with("data:image/") {
            return;
        }
        if remota && !self.doc.remotas.contains(&src) && self.doc.remotas.len() < 300 {
            self.doc.remotas.push(src.clone());
        }
        let p = parrafo(c, lado);
        p.trozos.push(Trozo::Imagen { src, alt: at("alt").unwrap_or("").trim().chars().take(120).collect(), ancho, alto, enlace: l.enlace.clone() });
    }

    fn tabla(&mut self, e: ElementRef, s: &Estilo, l: &Letra, lado: Lado, c: &mut Caja, nivel: usize) {
        let at = |k: &str| e.value().attr(k);
        let mut t = Tabla { caja: self.caja("table", s, &at, l, lado), ..Default::default() };
        match at("align").map(str::to_ascii_lowercase).as_deref() {
            Some("center") => t.caja.lado = Lado::Centro,
            Some("right") => t.caja.lado = Lado::Derecha,
            _ => {}
        }
        let num = |k: &str| at(k).and_then(|x| x.parse::<f32>().ok()).map(|x| x.clamp(0.0, 60.0));
        let raya = num("border").filter(|b| *b > 0.0);
        let junta = s.ver("border-collapse").is_some_and(|x| x.contains("collapse"));
        t.separacion = if junta { 0.0 } else { num("cellspacing").unwrap_or(if raya.is_some() { 2.0 } else { 0.0 }) };
        let interno = num("cellpadding");
        if let Some(b) = raya.filter(|_| t.caja.borde == [0.0; 4]) {
            t.caja.borde = [b.min(4.0); 4];
        }
        // Las filas, vengan o no dentro de tbody.
        let mut filas = Vec::new();
        for x in e.children().filter_map(ElementRef::wrap) {
            match x.value().name() {
                "tr" => filas.push(x),
                "tbody" | "thead" | "tfoot" => filas.extend(x.children().filter_map(ElementRef::wrap).filter(|f| f.value().name() == "tr")),
                _ => {}
            }
        }
        // La letra de una tabla no hereda la alineacion de afuera.
        for f in filas.into_iter().take(2000) {
            let sf = self.estilo(&f);
            let fat = |k: &str| f.value().attr(k);
            if sf.ver("display").is_some_and(|d| d == "none") {
                continue;
            }
            let mut lf = l.clone();
            self.letra("tr", &sf, &fat, None, &mut lf);
            let fondo = fat("bgcolor").and_then(color).or(sf.ver("background-color").or(sf.ver("background")).and_then(color_de_fondo)).and_then(visible);
            self.doc.con_colores |= fondo.is_some();
            let lado_fila = match fat("align").map(str::to_ascii_lowercase).as_deref() { Some("center") => Lado::Centro, Some("right") => Lado::Derecha, _ => Lado::Izquierda };
            let mut fila = Vec::new();
            for d in f.children().filter_map(ElementRef::wrap).filter(|d| matches!(d.value().name(), "td" | "th")).take(60) {
                let n = d.value().name();
                let sd = self.estilo(&d);
                if sd.ver("display").is_some_and(|x| x == "none") {
                    continue;
                }
                let dat = |k: &str| d.value().attr(k);
                let mut ld = lf.clone();
                self.letra(n, &sd, &dat, sd.ver("font-size").and_then(|t| largo(t, lf.tam)), &mut ld);
                let mut b = self.caja(n, &sd, &dat, &ld, Lado::Izquierda);
                b.margen = [0.0; 4];
                b.fondo = b.fondo.or(fondo);
                if sd.ver("padding").is_none() && b.relleno == [0.0; 4] {
                    b.relleno = [interno.unwrap_or(if raya.is_some() { 4.0 } else { 0.0 }); 4];
                }
                if raya.is_some() && b.borde == [0.0; 4] {
                    b.borde = [1.0; 4];
                }
                let t_lado = dat("align").or(sd.ver("text-align")).map(str::to_ascii_lowercase);
                let lado = match t_lado.as_deref() { Some("center") => Lado::Centro, Some("right") => Lado::Derecha, Some("left") => Lado::Izquierda, _ if n == "th" => Lado::Centro, _ => lado_fila };
                let vertical = match dat("valign").or(sd.ver("vertical-align")).map(str::to_ascii_lowercase).as_deref() { Some("top") => 0, Some("bottom") => 2, _ => 1 };
                self.hijos(d, &ld, lado, &mut b, nivel + 2);
                fila.push(Celda { caja: b, columnas: dat("colspan").and_then(|x| x.parse().ok()).unwrap_or(1).clamp(1, 60), vertical });
            }
            if !fila.is_empty() {
                t.filas.push(fila);
            }
        }
        cerrar(c);
        // Una tabla de una sola celda es solo una caja.
        if t.filas.len() == 1 && t.filas[0].len() == 1 && t.separacion == 0.0 {
            if let Some(x) = t.filas.pop().and_then(|mut f| f.pop()) {
                let mut dentro = x.caja;
                dentro.ancho = Medida::Auto;
                let (lisa, mut fuera) = (dentro.fondo.is_none() && dentro.borde == [0.0; 4] && dentro.relleno == [0.0; 4], t.caja);
                if lisa { fuera.hijos = dentro.hijos } else { fuera.hijos.push(Nodo::Caja(dentro)) }
                // Sin ancho propio, la tabla mide lo que su contenido.
                if fuera.ancho == Medida::Auto {
                    fuera.marca = "=".into();
                }
                c.hijos.push(Nodo::Caja(fuera));
            }
        } else if !t.filas.is_empty() {
            c.hijos.push(Nodo::Tabla(t));
        }
        cerrar(c);
    }
}

/// El parrafo que se esta escribiendo. Un parrafo vacio marca que el proximo texto empieza otro.
fn parrafo(c: &mut Caja, lado: Lado) -> &mut Parrafo {
    if !matches!(c.hijos.last(), Some(Nodo::Parrafo(p)) if p.lado == lado || !p.trozos.is_empty()) {
        c.hijos.push(Nodo::Parrafo(Parrafo { lado, ..Default::default() }));
    }
    match c.hijos.last_mut() {
        Some(Nodo::Parrafo(p)) => p,
        _ => unreachable!(),
    }
}

fn cerrar(c: &mut Caja) {
    if matches!(c.hijos.last(), Some(Nodo::Parrafo(p)) if !p.trozos.is_empty()) {
        c.hijos.push(Nodo::Parrafo(Parrafo::default()));
    }
}

// ---------------------------------------------------------------------------------------- limpieza

/// HTML seguro para citarlo en una respuesta: conserva el aspecto y deja fuera todo lo que actua. Los
/// estilos de `<style>` se pasan a cada elemento, porque muchos programas los botan al responder.
pub fn limpiar(h: &str) -> String {
    let html = Html::parse_document(h);
    let css: String = Selector::parse("style").map(|s| html.select(&s).map(|e| e.text().collect::<String>()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let l = Lector { reglas: reglas(&css), doc: Doc::default() };
    let mut s = String::new();
    copiar(&l, html.root_element(), &mut s, 0);
    s
}

fn copiar(l: &Lector, e: ElementRef, s: &mut String, nivel: usize) {
    let n = e.value().name();
    if (prohibido(n) && n != "form") || nivel > 220 {
        return;
    }
    let tag = match n {
        "html" | "body" | "form" => "div",
        n => n,
    };
    let conocido = en_bloque(n) || matches!(n, "form" | "table" | "colgroup" | "col" | "a" | "b" | "strong" | "i" | "em" | "u" | "s" | "strike" | "del" | "ins" | "span" | "font" | "br" | "hr" | "img" | "small" | "big" | "sub" | "sup" | "code" | "tt" | "kbd" | "samp" | "cite" | "q" | "abbr" | "mark" | "label" | "time" | "wbr" | "bdi" | "bdo");
    if conocido {
        s.push('<');
        s.push_str(tag);
        for (k, v) in e.value().attrs() {
            let ok = match k {
                "href" => enlace_valido(v),
                "src" => n == "img" && { let b = v.trim().to_ascii_lowercase(); b.starts_with("https://") || b.starts_with("http://") || b.starts_with("cid:") || b.starts_with("data:image/") },
                "align" | "valign" | "width" | "height" | "bgcolor" | "color" | "size" | "face" | "border" | "cellpadding" | "cellspacing" | "colspan" | "rowspan" | "alt" | "title" | "dir" | "lang" | "start" | "type" => true,
                _ => false,
            };
            if ok {
                s.push_str(&format!(" {k}=\"{}\"", escapar(v)));
            }
        }
        let est: Vec<String> = l.estilo(&e).v.into_iter().filter(|(k, v)| seguro(k, v)).map(|(k, v)| format!("{k}:{v}")).collect();
        if !est.is_empty() {
            s.push_str(&format!(" style=\"{}\"", escapar(&est.join(";"))));
        }
        s.push('>');
    }
    for h in e.children() {
        match h.value() {
            Node::Text(t) => s.push_str(&escapar(t)),
            Node::Element(_) => {
                if let Some(x) = ElementRef::wrap(h) {
                    copiar(l, x, s, nivel + 1);
                }
            }
            _ => {}
        }
    }
    if conocido && !matches!(n, "br" | "hr" | "img" | "col" | "wbr") {
        s.push_str(&format!("</{tag}>"));
    }
}

/// ¿Un estilo que solo cambia el aspecto? Sin `url(…)` (avisaria que se leyo) ni cosas que tapen el resto.
fn seguro(k: &str, v: &str) -> bool {
    let v = v.to_ascii_lowercase();
    k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !matches!(k, "position" | "behavior" | "-moz-binding" | "z-index" | "content" | "filter") && !["url(", "expression", "javascript", "@import", "\\"].iter().any(|m| v.contains(m))
}

/// Las imagenes `cid:` que usa un HTML.
pub fn incrustadas(h: &str) -> Vec<String> {
    let html = Html::parse_fragment(h);
    let Ok(s) = Selector::parse("img[src]") else { return Vec::new() };
    html.select(&s).filter_map(|e| e.value().attr("src")).filter_map(|s| s.trim().get(..4).filter(|p| p.eq_ignore_ascii_case("cid:")).map(|_| super::oauth::decodificar_cid(&s.trim()[4..]))).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn textos(c: &Caja, v: &mut Vec<String>) {
        for n in &c.hijos {
            match n {
                Nodo::Parrafo(p) => v.extend(p.trozos.iter().map(|t| match t { Trozo::Texto(t, _) => t.clone(), Trozo::Imagen { src, .. } => format!("[{src}]") })),
                Nodo::Caja(c) => textos(c, v),
                Nodo::Tabla(t) => t.filas.iter().flatten().for_each(|c| textos(&c.caja, v)),
                Nodo::Raya(_) => v.push("--".into()),
            }
        }
    }
    fn plano(h: &str) -> Vec<String> {
        let mut v = Vec::new();
        textos(&leer(h).raiz, &mut v);
        v
    }

    #[test]
    fn nada_que_actue_sobrevive() {
        let malo = r#"<html><head><style>@import url(http://x/y.css); .a{color:red;background:url(http://x/z)} p.a{font-weight:bold}</style><script>alert(1)</script></head>
            <body onload="x()"><p class="a" onclick="y()">Hola <a href="javascript:alert(1)">malo</a> <a href="https://x.cl/?a=1&b=2">bueno</a></p>
            <iframe src="file:///c:/x"></iframe><img src="file:///c:/x.png"><img src="\\servidor\x"><img src=x onerror=alert(1)><object data=x></object><form action="http://x"><input name=clave>texto</form>
            <svg><script>1</script></svg><div style="position:fixed;behavior:url(x);color:blue">fin</div></body></html>"#;
        let l = limpiar(malo);
        for x in ["script", "onload", "onclick", "onerror", "javascript", "iframe", "file:", "servidor", "<form", "<input", "url(", "position", "behavior", "@import"] {
            assert!(!l.to_lowercase().contains(x), "{x} en {l}");
        }
        assert!(l.contains("https://x.cl/?a=1&amp;b=2") && l.contains("font-weight:bold") && l.contains("color:blue"), "{l}");
        assert_eq!(limpiar(&l).matches("https://").count(), 1, "limpiar dos veces no rompe nada");
        assert_eq!(plano(malo).join("|"), "Hola malo |bueno|texto|fin");
    }

    #[test]
    fn texto_tablas_y_listas() {
        assert_eq!(plano("<p>uno\n  dos <b>tres</b> cuatro</p><p></p><div>cinco<br>seis<br></div>").join("|"), "uno dos |tres| cuatro|cinco\nseis");
        let d = leer("<table width=600 cellpadding=5><tr><td bgcolor=#fff>a</td><td colspan=2>b</td></tr><tr><td>c</td><td>d</td><td>e</td></tr></table>");
        let Nodo::Tabla(t) = &d.raiz.hijos[0] else { panic!("{:?}", d.raiz) };
        assert_eq!((t.filas.len(), t.filas[0][1].columnas, t.filas[0][0].caja.relleno[0], t.caja.ancho, d.con_colores), (2, 2, 5.0, Medida::Px(600.0), true));
        let d = leer("<ol start=3><li>x</li><li>y</li></ol><ul><li>z</li></ul>");
        let mut m = Vec::new();
        for n in &d.raiz.hijos {
            if let Nodo::Caja(c) = n {
                m.extend(c.hijos.iter().filter_map(|h| if let Nodo::Caja(l) = h { Some(l.marca.clone()) } else { None }));
            }
        }
        assert_eq!(m, ["3.", "4.", "•"]);
    }

    #[test]
    fn espias_y_texto_escondido() {
        let d = leer(r#"<div style="display:none">oculto</div><img src="https://espia.cl/p.gif" width=1 height=1><img src="https://x/foto.jpg" width="50%"><img src="cid:a%40b">"#);
        assert_eq!(d.remotas, ["https://x/foto.jpg"]);
        assert_eq!(d.espias, ["espia.cl"]);
        let mut v = Vec::new();
        textos(&d.raiz, &mut v);
        assert_eq!(v, ["[https://x/foto.jpg]", "[cid:a%40b]"]);
        assert_eq!(incrustadas("<img src='cid:a%40b'><img src=x>"), ["a@b"]);
        assert_eq!((color("#f00"), color("rgb(1, 2,3)"), color("rgba(0,0,0,0)").and_then(visible), color("nada")), (Some([255, 0, 0, 255]), Some([1, 2, 3, 255]), None, None));
    }

    #[test]
    fn aguanta_lo_raro() {
        let hondo = std::thread::Builder::new().stack_size(32 << 20).spawn(|| {
            let h = format!("{}x{}", "<div style='padding:1px'>".repeat(5000), "</div>".repeat(5000));
            let d = leer(&h);
            limpiar(&h);
            fn fondo(c: &Caja) -> usize {
                1 + c.hijos.iter().map(|n| if let Nodo::Caja(c) = n { fondo(c) } else { 0 }).max().unwrap_or(0)
            }
            fondo(&d.raiz)
        });
        assert!(hondo.unwrap().join().unwrap() <= MAX_NIVEL + 2);
        for h in ["", "<", "<table><tr>", "<style>{{{", "<p style=';;:;width:99999999999px'>a", "<style>a{b:c", "\0"] {
            leer(h);
        }
    }
}

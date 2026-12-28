//! Enlaces a documentos incrustados (accion GoToE).
//!
//! PDFium dice que una accion es de este tipo, pero no a que archivo apunta. Para saberlo se lee
//! el PDF directamente, sobre la copia que escribe PDFium: ahi todos los objetos van sin comprimir,
//! asi que basta un lector minimo. Solo se usa si el documento tiene alguno de estos enlaces.

use std::collections::HashMap;

/// Un paso del camino hacia otro documento.
#[derive(Clone, PartialEq, Debug)]
pub enum Paso {
    /// Entrar al archivo incrustado con ese nombre.
    Baja(String),
    /// Volver al documento que contiene a este.
    Sube,
}

#[derive(Default)]
pub struct Mapa {
    /// Marcadores: (titulo, camino).
    pub titulos: Vec<(String, Vec<Paso>)>,
    /// Enlaces: (pagina, rectangulo en puntos [x0, y0, x1, y1], camino).
    pub enlaces: Vec<(i32, [f32; 4], Vec<Paso>)>,
    /// Nombre con que se conoce cada adjunto, en su orden (puede no ser el nombre del archivo).
    pub claves: Vec<String>,
}

#[derive(Clone, Debug)]
enum Val {
    Num(f32),
    Nombre(String),
    Texto(Vec<u8>),
    Arr(Vec<Val>),
    Dic(HashMap<String, Val>),
    Ref(i32),
    Otro,
}

struct Lector<'a> {
    b: &'a [u8],
    i: usize,
}

fn blanco(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0 | 12)
}

fn limite(c: u8) -> bool {
    blanco(c) || b"()<>[]{}/%".contains(&c)
}

impl Lector<'_> {
    fn ver(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn saltar(&mut self) {
        while let Some(c) = self.ver() {
            if c == b'%' {
                while self.ver().is_some_and(|c| c != b'\n' && c != b'\r') {
                    self.i += 1;
                }
            } else if blanco(c) {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn palabra(&mut self) -> &str {
        let a = self.i;
        while self.ver().is_some_and(|c| !limite(c)) {
            self.i += 1;
        }
        std::str::from_utf8(&self.b[a..self.i]).unwrap_or("")
    }

    fn valor(&mut self, nivel: u32) -> Option<Val> {
        if nivel > 40 {
            return None;
        }
        self.saltar();
        match self.ver()? {
            b'/' => {
                self.i += 1;
                let crudo = self.palabra().to_string();
                Some(Val::Nombre(crudo))
            }
            b'(' => Some(Val::Texto(self.literal())),
            b'<' if self.b.get(self.i + 1) == Some(&b'<') => {
                self.i += 2;
                let mut d = HashMap::new();
                loop {
                    self.saltar();
                    if self.b[self.i..].starts_with(b">>") {
                        self.i += 2;
                        return Some(Val::Dic(d));
                    }
                    let Val::Nombre(k) = self.valor(nivel + 1)? else { return None };
                    d.insert(k, self.valor(nivel + 1)?);
                }
            }
            b'<' => {
                self.i += 1;
                let mut h = Vec::new();
                while let Some(c) = self.ver() {
                    self.i += 1;
                    if c == b'>' {
                        break;
                    }
                    if let Some(v) = (c as char).to_digit(16) {
                        h.push(v as u8);
                    }
                }
                Some(Val::Texto(h.chunks(2).map(|p| p[0] * 16 + p.get(1).copied().unwrap_or(0)).collect()))
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.saltar();
                    if self.ver()? == b']' {
                        self.i += 1;
                        return Some(Val::Arr(v));
                    }
                    v.push(self.valor(nivel + 1)?);
                }
            }
            _ => {
                let p = self.palabra().to_string();
                if p.is_empty() {
                    return None;
                }
                let Ok(n) = p.parse::<f32>() else { return Some(Val::Otro) };
                // "12 0 R" es una referencia a otro objeto.
                let vuelve = self.i;
                self.saltar();
                if self.palabra().parse::<u32>().is_ok() {
                    self.saltar();
                    if self.palabra() == "R" {
                        return Some(Val::Ref(n as i32));
                    }
                }
                self.i = vuelve;
                Some(Val::Num(n))
            }
        }
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut nivel = 0;
        while let Some(c) = self.ver() {
            self.i += 1;
            match c {
                b'(' => {
                    nivel += 1;
                    if nivel == 1 {
                        continue;
                    }
                    out.push(c);
                }
                b')' => {
                    nivel -= 1;
                    if nivel == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(e) = self.ver() else { break };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.ver() {
                                    Some(x @ b'0'..=b'7') => {
                                        v = v * 8 + (x - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\n' => {}
                        b'\r' => {
                            if self.ver() == Some(b'\n') {
                                self.i += 1;
                            }
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }
}

/// El texto que empieza en `i`, "(...)" o "<...>", y donde termina.
pub(super) fn cadena(b: &[u8], i: usize) -> (Vec<u8>, usize) {
    let mut l = Lector { b, i };
    match l.valor(0) {
        Some(Val::Texto(t)) => (t, l.i),
        _ => (Vec::new(), (i + 1).max(l.i)),
    }
}

/// Texto de PDF: UTF-16 o UTF-8 si lleva marca; si no, se toma como Latin-1.
fn texto(b: &[u8]) -> String {
    match b {
        [0xFE, 0xFF, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        _ => b.iter().map(|c| *c as char).collect(),
    }
}

type Objetos = HashMap<i32, Val>;

/// Todos los objetos del archivo ("12 0 obj ..."), saltando el contenido de los flujos.
fn objetos(b: &[u8]) -> Objetos {
    let mut m = HashMap::new();
    let mut i = 0;
    while let Some(p) = b[i..].windows(4).position(|w| w == b" obj").map(|p| p + i) {
        i = p + 4;
        // Hacia atras: generacion, espacio y numero.
        let atras = |mut f: usize| {
            let fin = f;
            while f > 0 && b[f - 1].is_ascii_digit() {
                f -= 1;
            }
            (f < fin).then(|| (f, std::str::from_utf8(&b[f..fin]).ok().and_then(|s| s.parse::<i32>().ok())))
        };
        let Some((g, _)) = atras(p) else { continue };
        if g == 0 || b[g - 1] != b' ' {
            continue;
        }
        let Some((_, Some(num))) = atras(g - 1) else { continue };
        let mut l = Lector { b, i };
        let Some(v) = l.valor(0) else { continue };
        i = l.i;
        l.saltar();
        if b[l.i..].starts_with(b"stream") {
            if let Val::Dic(d) = &v {
                if let Some(Val::Num(n)) = d.get("Length") {
                    i = (l.i + 6 + n.max(0.0) as usize).min(b.len());
                }
            }
        }
        m.insert(num, v);
    }
    m
}

fn resolver<'a>(o: &'a Objetos, v: &'a Val) -> &'a Val {
    let mut v = v;
    for _ in 0..8 {
        match v {
            Val::Ref(n) => match o.get(n) {
                Some(x) => v = x,
                None => return &Val::Otro,
            },
            _ => break,
        }
    }
    v
}

fn campo<'a>(o: &'a Objetos, v: &'a Val, k: &str) -> Option<&'a Val> {
    match resolver(o, v) {
        Val::Dic(d) => d.get(k).map(|x| resolver(o, x)),
        _ => None,
    }
}

/// El camino de una accion GoToE (None si no es de ese tipo o no se entiende).
fn camino(o: &Objetos, duenio: &Val) -> Option<Vec<Paso>> {
    let a = campo(o, duenio, "A")?;
    if !matches!(campo(o, a, "S"), Some(Val::Nombre(s)) if s == "GoToE") {
        return None;
    }
    let mut pasos = Vec::new();
    let mut t = campo(o, a, "T");
    while let Some(x) = t {
        match (campo(o, x, "R"), campo(o, x, "N")) {
            (Some(Val::Nombre(r)), _) if r == "P" => pasos.push(Paso::Sube),
            (_, Some(Val::Texto(n))) => pasos.push(Paso::Baja(texto(n))),
            _ => return None,
        }
        if pasos.len() > 20 {
            return None;
        }
        t = campo(o, x, "T");
    }
    (!pasos.is_empty()).then_some(pasos)
}

fn paginas<'a>(o: &'a Objetos, nodo: &'a Val, nivel: u32, v: &mut Vec<&'a Val>) {
    if nivel > 40 || v.len() > 100_000 {
        return;
    }
    match campo(o, nodo, "Kids") {
        Some(Val::Arr(k)) => k.iter().for_each(|h| paginas(o, h, nivel + 1, v)),
        _ => v.push(resolver(o, nodo)),
    }
}

/// Claves del arbol de nombres, en orden.
fn claves(o: &Objetos, nodo: &Val, nivel: u32, v: &mut Vec<String>) {
    if nivel > 40 || v.len() > 10_000 {
        return;
    }
    if let Some(Val::Arr(n)) = campo(o, nodo, "Names") {
        v.extend(n.iter().step_by(2).map(|k| if let Val::Texto(t) = resolver(o, k) { texto(t) } else { String::new() }));
    }
    if let Some(Val::Arr(k)) = campo(o, nodo, "Kids") {
        k.iter().for_each(|h| claves(o, h, nivel + 1, v));
    }
}

/// Busca todos los enlaces a documentos incrustados en un PDF sin comprimir.
pub fn leer(b: &[u8]) -> Mapa {
    let o = objetos(b);
    let mut m = Mapa::default();
    for v in o.values() {
        if let (Some(Val::Texto(t)), Some(c)) = (campo(&o, v, "Title"), camino(&o, v)) {
            m.titulos.push((texto(t).trim().to_string(), c));
        }
    }
    let catalogo = o.values().find(|v| matches!(campo(&o, v, "Type"), Some(Val::Nombre(n)) if n == "Catalog"));
    if let Some(e) = catalogo.and_then(|c| campo(&o, c, "Names")).and_then(|n| campo(&o, n, "EmbeddedFiles")) {
        claves(&o, e, 0, &mut m.claves);
    }
    let mut ps = Vec::new();
    if let Some(raiz) = catalogo.and_then(|c| campo(&o, c, "Pages")) {
        paginas(&o, raiz, 0, &mut ps);
    }
    for (i, p) in ps.iter().enumerate() {
        let Some(Val::Arr(an)) = campo(&o, p, "Annots") else { continue };
        for a in an {
            let Some(c) = camino(&o, a) else { continue };
            let Some(Val::Arr(r)) = campo(&o, a, "Rect") else { continue };
            let n: Vec<f32> = r.iter().filter_map(|x| if let Val::Num(n) = resolver(&o, x) { Some(*n) } else { None }).collect();
            if let [x0, y0, x1, y1] = n[..] {
                m.enlaces.push((i as i32, [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)], c));
            }
        }
    }
    m
}

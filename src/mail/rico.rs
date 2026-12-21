//! Texto con formato: lo que se escribe en el redactor, las firmas y las plantillas. El texto va en
//! una sola cadena y el formato al lado, en tramos; asi lo edita el campo de texto de siempre de egui.
//! Las listas son lineas que empiezan con «• » o «1. », y al enviar salen como listas de verdad.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Estilo {
    pub negrita: bool,
    pub cursiva: bool,
    pub subrayado: bool,
    pub tachado: bool,
    pub color: Option<[u8; 3]>,
    pub enlace: String,
    /// 0 normal, 1 grande, 2 titulo, 3 chico.
    pub tam: u8,
    /// Del parrafo: 0 izquierda, 1 centro, 2 derecha. Cuenta el de su primera letra.
    pub alinea: u8,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rico {
    pub texto: String,
    /// (bytes, formato): juntos cubren todo el texto.
    pub tramos: Vec<(usize, Estilo)>,
}

pub const PUNTO: &str = "• ";

/// Escapa para poner dentro de HTML.
pub fn escapar(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Numero y largo del prefijo de una linea de lista numerada: «12. ».
fn numerada(l: &str) -> Option<(u32, usize)> {
    let n = l.bytes().take_while(u8::is_ascii_digit).count();
    (n > 0 && n < 4 && l[n..].starts_with(". ")).then(|| (l[..n].parse().unwrap_or(1), n + 2))
}

impl Rico {
    pub fn de_texto(t: &str) -> Rico {
        let texto = t.replace("\r\n", "\n");
        Rico { tramos: vec![(texto.len(), Estilo::default())], texto }
    }
    pub fn vacio(&self) -> bool {
        self.texto.trim().is_empty()
    }

    fn ordenar(&mut self) {
        let mut v: Vec<(usize, Estilo)> = Vec::with_capacity(self.tramos.len());
        for (n, e) in std::mem::take(&mut self.tramos) {
            match v.last_mut() {
                _ if n == 0 => {}
                Some(u) if u.1 == e => u.0 += n,
                _ => v.push((n, e)),
            }
        }
        // Si algo no calza (datos viejos o dañados), vale el texto.
        let suma: usize = v.iter().map(|t| t.0).sum();
        if suma < self.texto.len() {
            v.push((self.texto.len() - suma, Estilo::default()));
        } else if suma > self.texto.len() {
            v = vec![(self.texto.len(), Estilo::default())];
        }
        self.tramos = v;
    }

    /// Formato de la letra que termina en `byte` (la que se sigue al escribir).
    pub fn estilo_en(&self, byte: usize) -> Estilo {
        let mut i = 0;
        for (n, e) in &self.tramos {
            i += n;
            if byte <= i && (byte > 0 || *n > 0) {
                return e.clone();
            }
        }
        self.tramos.last().map(|t| t.1.clone()).unwrap_or_default()
    }

    /// Corta los tramos para que `byte` sea un borde. Devuelve cual empieza ahi.
    fn cortar(&mut self, byte: usize) -> usize {
        let mut i = 0;
        for k in 0..self.tramos.len() {
            if byte == i {
                return k;
            }
            let n = self.tramos[k].0;
            if byte < i + n {
                let e = self.tramos[k].1.clone();
                self.tramos[k].0 = byte - i;
                self.tramos.insert(k + 1, (i + n - byte, e));
                return k + 1;
            }
            i += n;
        }
        self.tramos.len()
    }

    pub fn aplicar(&mut self, mut r: std::ops::Range<usize>, f: impl Fn(&mut Estilo)) {
        // Nunca a la mitad de una letra con tilde.
        while r.start > 0 && !self.texto.is_char_boundary(r.start) {
            r.start -= 1;
        }
        while r.end < self.texto.len() && !self.texto.is_char_boundary(r.end) {
            r.end += 1;
        }
        if r.start >= r.end || r.end > self.texto.len() {
            return;
        }
        self.ordenar();
        let a = self.cortar(r.start);
        let b = self.cortar(r.end);
        self.tramos[a..b].iter_mut().for_each(|t| f(&mut t.1));
        self.ordenar();
    }

    /// ¿Todo el tramo cumple? (para saber si el boton de negrita pone o quita).
    pub fn todos(&self, r: std::ops::Range<usize>, f: impl Fn(&Estilo) -> bool) -> bool {
        let mut i = 0;
        for (n, e) in &self.tramos {
            if i < r.end && i + n > r.start && !f(e) {
                return false;
            }
            i += n;
        }
        true
    }

    /// El campo de texto cambio `self.texto`: acomoda los tramos. `nuevo` es el formato de lo escrito.
    pub fn tras_editar(&mut self, antes: &str, nuevo: Estilo) {
        let d = &self.texto;
        if antes == d {
            return;
        }
        let mut ini = antes.bytes().zip(d.bytes()).take_while(|(a, b)| a == b).count();
        while !antes.is_char_boundary(ini) || !d.is_char_boundary(ini) {
            ini -= 1;
        }
        let max = antes.len().min(d.len()) - ini;
        let mut fin = antes.bytes().rev().zip(d.bytes().rev()).take(max).take_while(|(a, b)| a == b).count();
        while !antes.is_char_boundary(antes.len() - fin) || !d.is_char_boundary(d.len() - fin) {
            fin -= 1;
        }
        let puesto = d.len() - fin - ini;
        let a = self.cortar(ini);
        let b = self.cortar(antes.len() - fin);
        self.tramos.splice(a..b.max(a), [(puesto, nuevo)]);
        self.ordenar();
    }

    /// Pone texto en un lugar, con el formato que se diga.
    pub fn insertar(&mut self, byte: usize, t: &str, e: Estilo) {
        let antes = self.texto.clone();
        let byte = byte.min(antes.len());
        self.ordenar();
        self.texto.insert_str(byte, t);
        let k = self.cortar_en(byte);
        self.tramos.insert(k, (t.len(), e));
        self.ordenar();
    }
    fn cortar_en(&mut self, byte: usize) -> usize {
        // `cortar` cuenta sobre los tramos, que todavia son los de antes de insertar.
        self.cortar(byte)
    }
    pub fn insertar_rico(&mut self, byte: usize, r: &Rico) {
        let mut b = byte.min(self.texto.len());
        let mut i = 0;
        for (n, e) in &r.tramos {
            if let Some(t) = r.texto.get(i..i + n) {
                self.insertar(b, t, e.clone());
                b += n;
            }
            i += n;
        }
    }

    /// Cambia cada `de` por `a`, con el formato que tenia.
    pub fn reemplazar(&mut self, de: &str, a: &str) {
        let mut desde = 0;
        while let Some(p) = self.texto[desde..].find(de).map(|p| p + desde) {
            let e = self.estilo_en(p + 1);
            let antes = self.texto.clone();
            self.texto.replace_range(p..p + de.len(), a);
            // Se marca el cambio exacto: buscar diferencias podria correr el formato vecino.
            self.tramos = { let mut r = Rico { texto: antes, tramos: std::mem::take(&mut self.tramos) }; let x = r.cortar(p); let y = r.cortar(p + de.len()); r.tramos.splice(x..y, [(a.len(), e)]); r.tramos };
            self.ordenar();
            desde = p + a.len();
        }
    }

    /// Los limites de las lineas que toca un tramo.
    pub fn lineas(&self, r: std::ops::Range<usize>) -> std::ops::Range<usize> {
        let a = self.texto[..r.start.min(self.texto.len())].rfind('\n').map_or(0, |i| i + 1);
        let b = self.texto[r.end.min(self.texto.len())..].find('\n').map_or(self.texto.len(), |i| r.end + i + 1);
        a..b
    }

    /// Pone o quita la lista en las lineas elegidas.
    pub fn lista(&mut self, r: std::ops::Range<usize>, con_numeros: bool) {
        let z = self.lineas(r);
        let t = self.texto[z.clone()].to_string();
        let es = |l: &str| if con_numeros { numerada(l).is_some() } else { l.starts_with(PUNTO) };
        let quitar = t.lines().filter(|l| !l.trim().is_empty()).all(es) && !t.trim().is_empty();
        let mut desde = z.start;
        let mut k = 0;
        for l in t.split_inclusive('\n').chain(t.is_empty().then_some("")) {
            let viejo = if l.starts_with(PUNTO) { PUNTO.len() } else { numerada(l).map_or(0, |n| n.1) };
            k += 1;
            let p = if quitar { String::new() } else if con_numeros { format!("{k}. ") } else { PUNTO.to_string() };
            let e = Estilo { alinea: self.estilo_en(desde + 1).alinea, ..Default::default() };
            let antes = self.texto.clone();
            self.texto.replace_range(desde..desde + viejo, "");
            self.tras_editar(&antes, e.clone());
            self.insertar(desde, &p, e);
            desde += l.len() - viejo + p.len();
        }
    }

    /// Se pulso Enter en `byte` (ya despues del salto): si la linea de antes era de una lista, sigue.
    /// Devuelve cuantos bytes se movio el cursor (puede ser hacia atras, si la lista termino).
    pub fn seguir_lista(&mut self, byte: usize) -> isize {
        let Some(hasta) = byte.checked_sub(1).filter(|b| self.texto.as_bytes().get(*b) == Some(&b'\n')) else { return 0 };
        let ini = self.texto[..hasta].rfind('\n').map_or(0, |i| i + 1);
        let l = self.texto[ini..hasta].to_string();
        let (largo, sigue) = if l.starts_with(PUNTO) { (PUNTO.len(), PUNTO.to_string()) } else if let Some((n, k)) = numerada(&l) { (k, format!("{}. ", n + 1)) } else { return 0 };
        let e = self.estilo_en(ini + 1);
        if l.len() == largo {
            // Linea vacia: ahi termina la lista.
            let antes = self.texto.clone();
            self.texto.replace_range(ini..byte, "");
            self.tras_editar(&antes, e);
            return ini as isize - byte as isize;
        }
        self.insertar(byte, &sigue, Estilo { alinea: e.alinea, ..Default::default() });
        sigue.len() as isize
    }

    /// Cada linea con sus pedazos de igual formato.
    pub fn por_lineas(&self) -> Vec<Vec<(String, Estilo)>> {
        let mut v = vec![Vec::new()];
        let mut i = 0;
        for (n, e) in &self.tramos {
            let Some(t) = self.texto.get(i..i + n) else { break };
            i += n;
            for (k, p) in t.split('\n').enumerate() {
                if k > 0 {
                    v.push(Vec::new());
                }
                // Un pedazo vacio guarda la alineacion de una linea sin nada.
                if let Some(l) = v.last_mut().filter(|l| !p.is_empty() || l.is_empty()) {
                    l.push((p.to_string(), e.clone()));
                }
            }
        }
        v
    }

    pub fn a_html(&self) -> String {
        let mut h = String::from("<div style=\"font-family:'Segoe UI',Arial,sans-serif;font-size:14px;line-height:1.5\">");
        let mut abierta = "";
        for l in self.por_lineas() {
            let texto: String = l.iter().map(|p| p.0.as_str()).collect();
            let (tag, quitar) = if texto.starts_with(PUNTO) { ("ul", PUNTO.len()) } else if let Some((_, k)) = numerada(&texto) { ("ol", k) } else { ("", 0) };
            if tag != abierta {
                if !abierta.is_empty() {
                    h += &format!("</{abierta}>");
                }
                if !tag.is_empty() {
                    let desde = numerada(&texto).map_or(1, |n| n.0);
                    h += &if tag == "ol" && desde != 1 { format!("<ol start=\"{desde}\">") } else { format!("<{tag}>") };
                }
                abierta = tag;
            }
            let al = match l.iter().find(|p| !p.0.is_empty()).or(l.first()).map_or(0, |p| p.1.alinea) {
                1 => " style=\"text-align:center\"",
                2 => " style=\"text-align:right\"",
                _ => "",
            };
            let fila = if tag.is_empty() { "div" } else { "li" };
            h += &format!("<{fila}{al}>");
            let mut q = quitar;
            let mut algo = false;
            for (t, e) in &l {
                let c = q.min(t.len());
                q -= c;
                let t = &t[c..];
                if t.is_empty() {
                    continue;
                }
                algo = true;
                h += &pedazo(t, e);
            }
            if !algo {
                h += "<br>";
            }
            h += &format!("</{fila}>");
        }
        if !abierta.is_empty() {
            h += &format!("</{abierta}>");
        }
        h + "</div>"
    }

    /// Para quien lee sin formato: los enlaces con su direccion al lado.
    pub fn a_texto(&self) -> String {
        let mut s = String::new();
        let mut i = 0;
        for (n, e) in &self.tramos {
            let Some(t) = self.texto.get(i..i + n) else { break };
            i += n;
            s += t;
            if !e.enlace.is_empty() && e.enlace.trim_end_matches('/') != t.trim().trim_end_matches('/') {
                s += &format!(" ({})", e.enlace);
            }
        }
        s
    }
}

fn pedazo(t: &str, e: &Estilo) -> String {
    // Los espacios seguidos se pierden en HTML si no se marcan.
    let mut h = escapar(t).replace("  ", "&nbsp; ");
    let mut css = String::new();
    if let Some([r, g, b]) = e.color {
        css += &format!("color:#{r:02x}{g:02x}{b:02x};");
    }
    css += ["", "font-size:18px;", "font-size:24px;", "font-size:12px;"][e.tam.min(3) as usize];
    if !css.is_empty() {
        h = format!("<span style=\"{css}\">{h}</span>");
    }
    for (si, k) in [(e.tachado, "s"), (e.subrayado, "u"), (e.cursiva, "i"), (e.negrita, "b")] {
        if si {
            h = format!("<{k}>{h}</{k}>");
        }
    }
    if enlace_valido(&e.enlace) {
        h = format!("<a href=\"{}\">{h}</a>", escapar(&e.enlace));
    }
    h
}

/// Solo paginas y direcciones de correo: ni `javascript:` ni archivos de este equipo.
pub fn enlace_valido(u: &str) -> bool {
    let m = u.trim().to_lowercase();
    ["https://", "http://", "mailto:", "tel:"].iter().any(|p| m.starts_with(p) && m.len() > p.len()) && !u.chars().any(char::is_control)
}

/// Lo que se escribe en el cuadro de enlace, completo: «vantel.cl» pasa a «https://vantel.cl».
pub fn completar_enlace(u: &str) -> Option<String> {
    let u = u.trim();
    let c = if enlace_valido(u) { u.to_string() } else if u.contains('@') && !u.contains(['/', ':', ' ']) { format!("mailto:{u}") } else if u.contains('.') && !u.contains([':', ' ']) { format!("https://{u}") } else { return None };
    enlace_valido(&c).then_some(c)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn n() -> Estilo {
        Estilo { negrita: true, ..Default::default() }
    }

    #[test]
    fn el_formato_sigue_al_texto() {
        let mut r = Rico::de_texto("hola ñandú feliz");
        r.aplicar(5..12, |e| e.negrita = true);
        assert!(r.todos(5..12, |e| e.negrita) && !r.todos(4..12, |e| e.negrita));
        let antes = r.texto.clone();
        r.texto = "¡hola ñandú feliz".into();
        r.tras_editar(&antes, Estilo::default());
        assert!(r.todos(7..14, |e| e.negrita) && !r.estilo_en(6).negrita);
        // Escribir dentro sigue el formato que se diga, y borrar no deja restos.
        let antes = r.texto.clone();
        r.texto = "¡hola  feliz".into();
        r.tras_editar(&antes, Estilo::default());
        assert!(r.todos(0..r.texto.len(), |e| !e.negrita));
        assert_eq!(r.tramos.iter().map(|t| t.0).sum::<usize>(), r.texto.len());
    }

    #[test]
    fn a_html_y_a_texto() {
        let mut r = Rico::de_texto("Hola <Ana>\n• uno\n• dos\n\n1. a\n2. b\nfin");
        r.aplicar(0..4, |e| *e = n());
        r.aplicar(5..10, |e| e.enlace = "https://x.cl".into());
        let h = r.a_html();
        assert!(h.contains("<div><b>Hola</b> <a href=\"https://x.cl\">&lt;Ana&gt;</a></div><ul><li>uno</li><li>dos</li></ul><div><br></div><ol><li>a</li><li>b</li></ol><div>fin</div>"), "{h}");
        assert!(r.a_texto().starts_with("Hola <Ana> (https://x.cl)\n• uno"));
        let mut m = Rico::de_texto("x");
        m.aplicar(0..1, |e| e.enlace = "javascript:alert(1)".into());
        assert!(!m.a_html().contains("href"));
        assert_eq!(completar_enlace("vantel.cl").as_deref(), Some("https://vantel.cl"));
        assert_eq!(completar_enlace("ana@x.cl").as_deref(), Some("mailto:ana@x.cl"));
        assert_eq!(completar_enlace("file:///c:/x"), None);
    }

    #[test]
    fn listas() {
        let mut r = Rico::de_texto("uno\ndos");
        r.lista(0..7, false);
        assert_eq!(r.texto, "• uno\n• dos");
        r.lista(0..r.texto.len(), true);
        assert_eq!(r.texto, "1. uno\n2. dos");
        r.lista(0..r.texto.len(), true);
        assert_eq!(r.texto, "uno\ndos");
        let mut r = Rico::de_texto("• uno\n");
        assert_eq!(r.seguir_lista("• uno\n".len()), PUNTO.len() as isize);
        assert_eq!(r.texto, "• uno\n• ");
        r.texto.push('\n');
        r.ordenar();
        let l = r.texto.len();
        r.seguir_lista(l);
        assert_eq!(r.texto, "• uno\n");
        r.reemplazar("uno", "otro");
        assert_eq!(r.texto, "• otro\n");
    }
}

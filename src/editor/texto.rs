//! Nucleo de edicion de Vantel Notas, sin nada de ventanas (se puede probar solo):
//! lineas, cursor y seleccion, escribir y borrar, moverse por letras, palabras y lineas,
//! deshacer y rehacer (agrupando lo que se escribe seguido), buscar y reemplazar.
//!
//! Las posiciones cuentan letras (chars de Rust), no bytes: asi nunca se parte una letra.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub l: usize,
    pub c: usize,
}

impl Pos {
    pub fn new(l: usize, c: usize) -> Self {
        Pos { l, c }
    }
}

#[derive(Clone, Debug)]
struct Cambio {
    desde: Pos,
    quitado: String,
    puesto: String,
    cursor_antes: Pos,
    ancla_antes: Option<Pos>,
    cursor_despues: Pos,
    momento: Instant,
    escritura: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mov {
    Izq,
    Der,
    Arriba,
    Abajo,
    Inicio,
    Fin,
    DocInicio,
    DocFin,
    /// Varias lineas de una vez (Re Pag / Av Pag).
    Lineas(i32),
}

pub struct Texto {
    pub lineas: Vec<String>,
    pub cursor: Pos,
    pub ancla: Option<Pos>,
    deshacer: Vec<Cambio>,
    rehacer: Vec<Cambio>,
    /// Columna a la que se quiere volver al subir o bajar por lineas cortas.
    col_deseada: Option<usize>,
    /// Cantidad de cambios en la pila al guardar (para saber si hay cambios sin guardar).
    guardado: Option<usize>,
}

fn n_chars(s: &str) -> usize {
    s.chars().count()
}

/// Byte donde empieza la letra numero `c` (o el final).
fn byte(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map(|(i, _)| i).unwrap_or(s.len())
}

/// Clase de letra para moverse por palabras: 0 espacio, 1 letra o numero, 2 signo.
fn clase(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if ch.is_alphanumeric() || ch == '_' {
        1
    } else {
        2
    }
}

impl Default for Texto {
    fn default() -> Self {
        Self::desde("")
    }
}

impl Texto {
    /// Crea el texto desde un string (cualquier fin de linea: CRLF, LF o CR).
    pub fn desde(s: &str) -> Self {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        Texto { lineas: s.split('\n').map(String::from).collect(), cursor: Pos::default(), ancla: None, deshacer: Vec::new(), rehacer: Vec::new(), col_deseada: None, guardado: Some(0) }
    }

    pub fn a_string(&self, fin: &str) -> String {
        self.lineas.join(fin)
    }

    pub fn largo(&self, l: usize) -> usize {
        self.lineas.get(l).map(|s| n_chars(s)).unwrap_or(0)
    }

    pub fn fin(&self) -> Pos {
        let l = self.lineas.len() - 1;
        Pos::new(l, self.largo(l))
    }

    pub fn modificado(&self) -> bool {
        self.guardado != Some(self.deshacer.len())
    }

    /// Marca el texto como cambiado aunque no lo este (texto recuperado, otra codificacion).
    pub fn forzar_modificado(&mut self) {
        self.guardado = None;
    }

    pub fn marcar_guardado(&mut self) {
        self.guardado = Some(self.deshacer.len());
    }

    pub fn limitar(&self, p: Pos) -> Pos {
        let l = p.l.min(self.lineas.len() - 1);
        Pos::new(l, p.c.min(self.largo(l)))
    }

    pub fn seleccion(&self) -> Option<(Pos, Pos)> {
        let a = self.ancla?;
        if a == self.cursor {
            return None;
        }
        Some((a.min(self.cursor), a.max(self.cursor)))
    }

    pub fn texto_entre(&self, a: Pos, b: Pos) -> String {
        if a.l == b.l {
            let s = &self.lineas[a.l];
            return s[byte(s, a.c)..byte(s, b.c)].to_string();
        }
        let mut r = String::new();
        let s = &self.lineas[a.l];
        r.push_str(&s[byte(s, a.c)..]);
        for l in a.l + 1..b.l {
            r.push('\n');
            r.push_str(&self.lineas[l]);
        }
        r.push('\n');
        let s = &self.lineas[b.l];
        r.push_str(&s[..byte(s, b.c)]);
        r
    }

    pub fn seleccionado(&self) -> String {
        self.seleccion().map(|(a, b)| self.texto_entre(a, b)).unwrap_or_default()
    }

    /// Cambio crudo (sin deshacer): quita [a, b) y pone `s` en `a`. Devuelve donde termina lo puesto.
    fn aplicar(&mut self, a: Pos, b: Pos, s: &str) -> Pos {
        let cola = {
            let lb = &self.lineas[b.l];
            lb[byte(lb, b.c)..].to_string()
        };
        let cabeza = {
            let la = &self.lineas[a.l];
            la[..byte(la, a.c)].to_string()
        };
        let nuevas: Vec<&str> = s.split('\n').collect();
        let mut reemplazo: Vec<String> = Vec::with_capacity(nuevas.len());
        let fin;
        if nuevas.len() == 1 {
            fin = Pos::new(a.l, a.c + n_chars(nuevas[0]));
            reemplazo.push(format!("{cabeza}{}{cola}", nuevas[0]));
        } else {
            reemplazo.push(format!("{cabeza}{}", nuevas[0]));
            for n in &nuevas[1..nuevas.len() - 1] {
                reemplazo.push(n.to_string());
            }
            let ult = nuevas[nuevas.len() - 1];
            fin = Pos::new(a.l + nuevas.len() - 1, n_chars(ult));
            reemplazo.push(format!("{ult}{cola}"));
        }
        self.lineas.splice(a.l..=b.l, reemplazo);
        fin
    }

    /// Reemplaza [a, b) por `s` dejandolo en el historial. `escritura` agrupa letras seguidas.
    pub fn reemplazar(&mut self, a: Pos, b: Pos, s: &str, escritura: bool) {
        let (a, b) = (self.limitar(a.min(b)), self.limitar(a.max(b)));
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let quitado = self.texto_entre(a, b);
        if quitado.is_empty() && s.is_empty() {
            return;
        }
        let (cursor_antes, ancla_antes) = (self.cursor, self.ancla);
        let fin = self.aplicar(a, b, &s);
        self.cursor = fin;
        self.ancla = None;
        self.col_deseada = None;
        self.rehacer.clear();
        // Letras escritas seguidas (sin pausa larga ni espacio) se deshacen juntas.
        let n_pila = self.deshacer.len();
        if escritura && quitado.is_empty() {
            if let Some(u) = self.deshacer.last_mut() {
                let pegado = u.escritura && u.quitado.is_empty() && u.cursor_despues == a && u.momento.elapsed() < Duration::from_millis(1500) && !s.contains(char::is_whitespace) && !u.puesto.ends_with(char::is_whitespace) && self.guardado != Some(n_pila);
                if pegado {
                    u.puesto.push_str(&s);
                    u.cursor_despues = fin;
                    u.momento = Instant::now();
                    return;
                }
            }
        }
        if self.guardado.map(|g| g > self.deshacer.len()).unwrap_or(false) {
            self.guardado = None;
        }
        self.deshacer.push(Cambio { desde: a, quitado, puesto: s, cursor_antes, ancla_antes, cursor_despues: fin, momento: Instant::now(), escritura });
        if self.deshacer.len() > 2000 {
            self.deshacer.remove(0);
            self.guardado = self.guardado.and_then(|g| g.checked_sub(1));
        }
    }

    /// Fin de un texto puesto desde `a`.
    fn fin_de(a: Pos, s: &str) -> Pos {
        let partes: Vec<&str> = s.split('\n').collect();
        if partes.len() == 1 {
            Pos::new(a.l, a.c + n_chars(s))
        } else {
            Pos::new(a.l + partes.len() - 1, n_chars(partes[partes.len() - 1]))
        }
    }

    pub fn deshacer(&mut self) -> bool {
        let Some(u) = self.deshacer.pop() else { return false };
        let fin = Self::fin_de(u.desde, &u.puesto);
        self.aplicar(u.desde, fin, &u.quitado);
        self.cursor = u.cursor_antes;
        self.ancla = u.ancla_antes;
        self.rehacer.push(u);
        true
    }

    pub fn rehacer(&mut self) -> bool {
        let Some(u) = self.rehacer.pop() else { return false };
        let fin = Self::fin_de(u.desde, &u.quitado);
        self.aplicar(u.desde, fin, &u.puesto);
        self.cursor = u.cursor_despues;
        self.ancla = None;
        self.deshacer.push(u);
        true
    }

    /// Escribe en el cursor (reemplaza lo seleccionado).
    pub fn escribir(&mut self, s: &str) {
        let (a, b) = self.seleccion().unwrap_or((self.cursor, self.cursor));
        let un_char = n_chars(s) == 1;
        self.reemplazar(a, b, s, un_char);
    }

    /// Enter: nueva linea con la misma sangria que la actual.
    pub fn nueva_linea(&mut self) {
        let l = &self.lineas[self.cursor.l];
        let sangria: String = l.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let sangria: String = sangria.chars().take(self.cursor.c).collect();
        self.escribir(&format!("\n{sangria}"));
    }

    pub fn borrar(&mut self, atras: bool, palabra: bool) {
        if let Some((a, b)) = self.seleccion() {
            self.reemplazar(a, b, "", false);
            return;
        }
        let c = self.cursor;
        let otro = if palabra { self.salto_palabra(c, !atras) } else if atras { self.paso(c, false) } else { self.paso(c, true) };
        if otro != c {
            self.reemplazar(c.min(otro), c.max(otro), "", false);
        }
    }

    fn paso(&self, p: Pos, adelante: bool) -> Pos {
        if adelante {
            if p.c < self.largo(p.l) {
                Pos::new(p.l, p.c + 1)
            } else if p.l + 1 < self.lineas.len() {
                Pos::new(p.l + 1, 0)
            } else {
                p
            }
        } else if p.c > 0 {
            Pos::new(p.l, p.c - 1)
        } else if p.l > 0 {
            Pos::new(p.l - 1, self.largo(p.l - 1))
        } else {
            p
        }
    }

    /// Salta una palabra (como Ctrl+flecha en Windows).
    fn salto_palabra(&self, p: Pos, adelante: bool) -> Pos {
        let ch: Vec<char> = self.lineas[p.l].chars().collect();
        if adelante {
            if p.c >= ch.len() {
                return self.paso(p, true);
            }
            let k = clase(ch[p.c]);
            let mut i = p.c;
            while i < ch.len() && clase(ch[i]) == k {
                i += 1;
            }
            while i < ch.len() && clase(ch[i]) == 0 {
                i += 1;
            }
            Pos::new(p.l, i)
        } else {
            if p.c == 0 {
                return self.paso(p, false);
            }
            let mut i = p.c;
            while i > 0 && clase(ch[i - 1]) == 0 {
                i -= 1;
            }
            if i == 0 {
                return Pos::new(p.l, 0);
            }
            let k = clase(ch[i - 1]);
            while i > 0 && clase(ch[i - 1]) == k {
                i -= 1;
            }
            Pos::new(p.l, i)
        }
    }

    /// Palabra bajo una posicion (doble clic).
    pub fn palabra_en(&self, p: Pos) -> (Pos, Pos) {
        let ch: Vec<char> = self.lineas[p.l].chars().collect();
        if ch.is_empty() {
            return (p, p);
        }
        let c = p.c.min(ch.len() - 1);
        let k = clase(ch[c]);
        let (mut a, mut b) = (c, c);
        while a > 0 && clase(ch[a - 1]) == k {
            a -= 1;
        }
        while b < ch.len() && clase(ch[b]) == k {
            b += 1;
        }
        (Pos::new(p.l, a), Pos::new(p.l, b))
    }

    pub fn mover(&mut self, m: Mov, extender: bool, palabra: bool) {
        // Sin Shift, flecha izquierda/derecha con seleccion va a su borde.
        if !extender {
            if let Some((a, b)) = self.seleccion() {
                if m == Mov::Izq || m == Mov::Der {
                    self.cursor = if m == Mov::Izq { a } else { b };
                    self.ancla = None;
                    self.col_deseada = None;
                    return;
                }
            }
        }
        if extender && self.ancla.is_none() {
            self.ancla = Some(self.cursor);
        }
        let c = self.cursor;
        let vertical = matches!(m, Mov::Arriba | Mov::Abajo | Mov::Lineas(_));
        let col = self.col_deseada.unwrap_or(c.c);
        let nuevo = match m {
            Mov::Izq if palabra => self.salto_palabra(c, false),
            Mov::Der if palabra => self.salto_palabra(c, true),
            Mov::Izq => self.paso(c, false),
            Mov::Der => self.paso(c, true),
            Mov::Arriba => {
                if c.l == 0 {
                    Pos::new(0, 0)
                } else {
                    self.limitar(Pos::new(c.l - 1, col))
                }
            }
            Mov::Abajo => {
                if c.l + 1 >= self.lineas.len() {
                    self.fin()
                } else {
                    self.limitar(Pos::new(c.l + 1, col))
                }
            }
            Mov::Lineas(n) => self.limitar(Pos::new((c.l as i64 + n as i64).max(0) as usize, col)),
            // Inicio inteligente: primero donde empieza el texto, despues la columna 0.
            Mov::Inicio => {
                let sangria = self.lineas[c.l].chars().take_while(|ch| ch.is_whitespace()).count();
                Pos::new(c.l, if c.c == sangria { 0 } else { sangria })
            }
            Mov::Fin => Pos::new(c.l, self.largo(c.l)),
            Mov::DocInicio => Pos::new(0, 0),
            Mov::DocFin => self.fin(),
        };
        self.col_deseada = if vertical { Some(col) } else { None };
        self.cursor = nuevo;
        if !extender {
            self.ancla = None;
        }
    }

    pub fn seleccionar_todo(&mut self) {
        self.ancla = Some(Pos::default());
        self.cursor = self.fin();
    }

    pub fn ir(&mut self, p: Pos, extender: bool) {
        if extender {
            if self.ancla.is_none() {
                self.ancla = Some(self.cursor);
            }
        } else {
            self.ancla = None;
        }
        self.cursor = self.limitar(p);
        self.col_deseada = None;
    }

    /// Sangra o quita sangria a las lineas seleccionadas (Tab / Shift+Tab con varias lineas).
    pub fn sangrar(&mut self, quitar: bool, unidad: &str) {
        let (a, b) = self.seleccion().unwrap_or((self.cursor, self.cursor));
        let hasta = if b.c == 0 && b.l > a.l { b.l - 1 } else { b.l };
        let viejo = self.texto_entre(Pos::new(a.l, 0), Pos::new(hasta, self.largo(hasta)));
        let nuevo: Vec<String> = viejo
            .split('\n')
            .map(|l| {
                if quitar {
                    if let Some(r) = l.strip_prefix(unidad) {
                        r.to_string()
                    } else if let Some(r) = l.strip_prefix('\t') {
                        r.to_string()
                    } else {
                        // Quita como mucho una unidad de espacios.
                        let n = l.chars().take_while(|c| *c == ' ').count().min(unidad.len());
                        l.chars().skip(n).collect()
                    }
                } else if l.is_empty() {
                    String::new()
                } else {
                    format!("{unidad}{l}")
                }
            })
            .collect();
        let nuevo = nuevo.join("\n");
        if nuevo == viejo {
            return;
        }
        self.reemplazar(Pos::new(a.l, 0), Pos::new(hasta, self.largo(hasta)), &nuevo, false);
        self.ancla = Some(Pos::new(a.l, 0));
        self.cursor = Pos::new(hasta, self.largo(hasta));
    }

    /// Busca `q` desde `desde`, hacia adelante o atras, dando la vuelta. Mayusculas opcionales.
    pub fn buscar(&self, q: &str, desde: Pos, adelante: bool, mayus: bool) -> Option<(Pos, Pos)> {
        if q.is_empty() || q.contains('\n') {
            return None;
        }
        let norm = |s: &str| if mayus { s.to_string() } else { s.to_lowercase() };
        let qn = norm(q);
        let qlen = n_chars(q);
        let n = self.lineas.len();
        // Busca en cada linea; las posiciones se pasan a letras.
        let en_linea = |l: usize| -> Vec<usize> {
            let s = &self.lineas[l];
            // Si pasar a minusculas cambia el largo (algunas letras raras), se compara letra por letra.
            let sn = norm(s);
            if n_chars(&sn) != n_chars(s) {
                let ch: Vec<char> = s.chars().collect();
                let qc: Vec<char> = q.chars().collect();
                return (0..ch.len().saturating_sub(qc.len() - 1)).filter(|i| ch[*i..*i + qc.len()].iter().zip(&qc).all(|(a, b)| if mayus { a == b } else { a.to_lowercase().eq(b.to_lowercase()) })).collect();
            }
            sn.match_indices(&qn).map(|(b, _)| sn[..b].chars().count()).collect()
        };
        if adelante {
            for k in 0..=n {
                let l = (desde.l + k) % n;
                let hits = en_linea(l);
                let hit = if k == 0 { hits.into_iter().find(|c| *c >= desde.c) } else if k == n { hits.into_iter().find(|c| *c < desde.c) } else { hits.into_iter().next() };
                if let Some(c) = hit {
                    return Some((Pos::new(l, c), Pos::new(l, c + qlen)));
                }
            }
        } else {
            for k in 0..=n {
                let l = (desde.l + n * 2 - k) % n;
                let hits = en_linea(l);
                let hit = if k == 0 { hits.into_iter().rev().find(|c| c + qlen <= desde.c) } else { hits.into_iter().next_back() };
                if let Some(c) = hit {
                    return Some((Pos::new(l, c), Pos::new(l, c + qlen)));
                }
            }
        }
        None
    }

    /// Reemplaza todas las apariciones en un solo paso de deshacer. Devuelve cuantas fueron.
    pub fn reemplazar_todo(&mut self, q: &str, r: &str, mayus: bool) -> usize {
        if q.is_empty() {
            return 0;
        }
        let mut cuenta = 0;
        let mut nuevo = String::new();
        for (i, l) in self.lineas.iter().enumerate() {
            if i > 0 {
                nuevo.push('\n');
            }
            if mayus {
                cuenta += l.matches(q).count();
                nuevo.push_str(&l.replace(q, r));
            } else {
                let ql = q.to_lowercase();
                let ll = l.to_lowercase();
                if ll.len() != l.len() {
                    nuevo.push_str(l);
                    continue;
                }
                let mut ult = 0;
                for (b, _) in ll.match_indices(&ql) {
                    nuevo.push_str(&l[ult..b]);
                    nuevo.push_str(r);
                    ult = b + q.len();
                    cuenta += 1;
                }
                nuevo.push_str(&l[ult..]);
            }
        }
        if cuenta > 0 {
            let c = self.cursor;
            let fin = self.fin();
            self.reemplazar(Pos::default(), fin, &nuevo, false);
            self.cursor = self.limitar(c);
        }
        cuenta
    }

    /// Cantidad de letras (para la barra de estado).
    pub fn letras(&self) -> usize {
        self.lineas.iter().map(|l| n_chars(l)).sum::<usize>() + self.lineas.len() - 1
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn escribir_y_deshacer() {
        let mut t = Texto::desde("hola\nmundo");
        t.ir(Pos::new(0, 4), false);
        for c in [" ", "q", "u", "e"] {
            t.escribir(c);
        }
        assert_eq!(t.lineas[0], "hola que");
        assert!(t.modificado());
        // "que" se agrupa; el espacio es un paso aparte.
        t.deshacer();
        assert_eq!(t.lineas[0], "hola ");
        t.deshacer();
        assert_eq!(t.lineas[0], "hola");
        assert!(!t.modificado());
        t.rehacer();
        assert_eq!(t.lineas[0], "hola ");
    }

    #[test]
    fn varias_lineas() {
        let mut t = Texto::desde("uno\ndos\ntres");
        t.ir(Pos::new(0, 1), false);
        t.ir(Pos::new(2, 2), true);
        assert_eq!(t.seleccionado(), "no\ndos\ntr");
        t.escribir("X");
        assert_eq!(t.a_string("\n"), "uXes");
        t.deshacer();
        assert_eq!(t.a_string("\n"), "uno\ndos\ntres");
        t.ir(Pos::new(1, 3), false);
        t.escribir("a\nb");
        assert_eq!(t.a_string("\n"), "uno\ndosa\nb\ntres");
        assert_eq!(t.cursor, Pos::new(2, 1));
    }

    #[test]
    fn acentos_y_palabras() {
        let mut t = Texto::desde("canción ñandú, fin");
        t.ir(Pos::new(0, 0), false);
        t.mover(Mov::Der, false, true);
        assert_eq!(t.cursor.c, 8);
        t.mover(Mov::Der, true, true);
        assert_eq!(t.seleccionado(), "ñandú");
        t.ir(Pos::new(0, 18), false);
        t.borrar(true, true);
        assert_eq!(t.lineas[0], "canción ñandú, ");
        assert_eq!(t.palabra_en(Pos::new(0, 9)), (Pos::new(0, 8), Pos::new(0, 13)));
    }

    #[test]
    fn sangria_y_enter() {
        let mut t = Texto::desde("    si x:");
        t.ir(Pos::new(0, 9), false);
        t.nueva_linea();
        assert_eq!(t.lineas[1], "    ");
        t.escribir("y");
        t.mover(Mov::Inicio, false, false);
        assert_eq!(t.cursor.c, 4);
        t.mover(Mov::Inicio, false, false);
        assert_eq!(t.cursor.c, 0);
        let mut t = Texto::desde("a\nb");
        t.seleccionar_todo();
        t.sangrar(false, "    ");
        assert_eq!(t.a_string("\n"), "    a\n    b");
        t.sangrar(true, "    ");
        assert_eq!(t.a_string("\n"), "a\nb");
    }

    #[test]
    fn buscar_y_reemplazar() {
        let mut t = Texto::desde("Gato perro\ngato GATO");
        let r = t.buscar("gato", Pos::new(0, 1), true, false).unwrap();
        assert_eq!(r, (Pos::new(1, 0), Pos::new(1, 4)));
        let r = t.buscar("gato", Pos::new(0, 1), false, false).unwrap();
        assert_eq!(r.0, Pos::new(1, 5));
        assert_eq!(t.buscar("gato", Pos::new(0, 0), true, true).unwrap().0, Pos::new(1, 0));
        assert_eq!(t.reemplazar_todo("gato", "pez", false), 3);
        assert_eq!(t.a_string("\n"), "pez perro\npez pez");
        t.deshacer();
        assert_eq!(t.a_string("\n"), "Gato perro\ngato GATO");
    }

    #[test]
    fn fines_de_linea() {
        let t = Texto::desde("a\r\nb\rc\n");
        assert_eq!(t.lineas, vec!["a", "b", "c", ""]);
        assert_eq!(t.a_string("\r\n"), "a\r\nb\r\nc\r\n");
    }
}

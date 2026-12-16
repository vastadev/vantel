//! Campo de texto de una linea (ruta, busqueda, renombrar): cursor, seleccion, palabra a palabra,
//! copiar, cortar y pegar.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Default, Debug)]
pub struct Campo {
    pub texto: String,
    /// Posicion del cursor en caracteres.
    pub cursor: usize,
    /// Inicio de la seleccion (None = sin seleccion).
    pub ancla: Option<usize>,
}

impl Campo {
    pub fn con(texto: &str) -> Self {
        let n = texto.chars().count();
        Self { texto: texto.into(), cursor: n, ancla: Some(0) }
    }

    /// Selecciona solo el nombre sin la extension (como al renombrar en Windows).
    pub fn sin_extension(texto: &str, es_carpeta: bool) -> Self {
        let n = texto.chars().count();
        let fin = if es_carpeta { n } else { texto.rfind('.').filter(|i| *i > 0).map(|i| texto[..i].chars().count()).unwrap_or(n) };
        Self { texto: texto.into(), cursor: fin, ancla: Some(0) }
    }

    fn largo(&self) -> usize {
        self.texto.chars().count()
    }

    fn byte(&self, i: usize) -> usize {
        self.texto.char_indices().nth(i).map(|x| x.0).unwrap_or(self.texto.len())
    }

    pub fn seleccion(&self) -> Option<(usize, usize)> {
        let a = self.ancla?;
        if a == self.cursor {
            return None;
        }
        Some((a.min(self.cursor), a.max(self.cursor)))
    }

    fn borrar_seleccion(&mut self) -> bool {
        if let Some((a, b)) = self.seleccion() {
            let (ba, bb) = (self.byte(a), self.byte(b));
            self.texto.replace_range(ba..bb, "");
            self.cursor = a;
            self.ancla = None;
            return true;
        }
        self.ancla = None;
        false
    }

    pub fn insertar(&mut self, s: &str) {
        self.borrar_seleccion();
        let s: String = s.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        let b = self.byte(self.cursor);
        self.texto.insert_str(b, &s);
        self.cursor += s.chars().count();
    }

    /// Un caracter escrito (WM_CHAR). Devuelve true si el texto cambio.
    pub fn caracter(&mut self, c: u32) -> bool {
        match c {
            8 => {
                if !self.borrar_seleccion() && self.cursor > 0 {
                    let (a, b) = (self.byte(self.cursor - 1), self.byte(self.cursor));
                    self.texto.replace_range(a..b, "");
                    self.cursor -= 1;
                }
                true
            }
            // Ctrl+Backspace: borra la palabra anterior.
            127 => {
                self.borrar_seleccion();
                let ini = self.palabra(false);
                let (a, b) = (self.byte(ini), self.byte(self.cursor));
                self.texto.replace_range(a..b, "");
                self.cursor = ini;
                true
            }
            c if c >= 32 => match char::from_u32(c) {
                Some(ch) => {
                    self.insertar(&ch.to_string());
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    fn palabra(&self, adelante: bool) -> usize {
        let v: Vec<char> = self.texto.chars().collect();
        let mut i = self.cursor;
        let sep = |c: char| c.is_whitespace() || "\\/.-_".contains(c);
        if adelante {
            while i < v.len() && sep(v[i]) {
                i += 1;
            }
            while i < v.len() && !sep(v[i]) {
                i += 1;
            }
        } else {
            while i > 0 && sep(v[i - 1]) {
                i -= 1;
            }
            while i > 0 && !sep(v[i - 1]) {
                i -= 1;
            }
        }
        i
    }

    /// Teclas especiales (WM_KEYDOWN). Devuelve (atendida, texto_cambio).
    pub fn tecla(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool, hwnd: HWND) -> (bool, bool) {
        let mover = |s: &mut Self, nuevo: usize| {
            if shift {
                if s.ancla.is_none() {
                    s.ancla = Some(s.cursor);
                }
            } else {
                s.ancla = None;
            }
            s.cursor = nuevo;
        };
        match vk {
            VK_LEFT => {
                let n = if ctrl { self.palabra(false) } else if !shift && self.seleccion().is_some() { self.seleccion().unwrap().0 } else { self.cursor.saturating_sub(1) };
                mover(self, n);
                (true, false)
            }
            VK_RIGHT => {
                let n = if ctrl { self.palabra(true) } else if !shift && self.seleccion().is_some() { self.seleccion().unwrap().1 } else { (self.cursor + 1).min(self.largo()) };
                mover(self, n);
                (true, false)
            }
            VK_HOME => {
                mover(self, 0);
                (true, false)
            }
            VK_END => {
                let n = self.largo();
                mover(self, n);
                (true, false)
            }
            VK_DELETE => {
                if !self.borrar_seleccion() && self.cursor < self.largo() {
                    let (a, b) = (self.byte(self.cursor), self.byte(self.cursor + 1));
                    self.texto.replace_range(a..b, "");
                }
                (true, true)
            }
            _ if ctrl && vk == VK_A => {
                self.ancla = Some(0);
                self.cursor = self.largo();
                (true, false)
            }
            _ if ctrl && (vk == VK_C || vk == VK_X) => {
                if let Some((a, b)) = self.seleccion() {
                    let s: String = self.texto.chars().skip(a).take(b - a).collect();
                    crate::portapapeles::copiar_texto(&s);
                    if vk == VK_X {
                        self.borrar_seleccion();
                        return (true, true);
                    }
                }
                (true, false)
            }
            _ if ctrl && vk == VK_V => {
                if let Some(s) = super::ops::texto_leer(hwnd) {
                    self.insertar(&s);
                    return (true, true);
                }
                (true, false)
            }
            _ => (false, false),
        }
    }

    /// Selecciona la palabra que hay en la posicion `i` (doble clic).
    pub fn elegir_palabra(&mut self, i: usize) {
        let v: Vec<char> = self.texto.chars().collect();
        let es = |k: usize| v.get(k).is_some_and(|c| c.is_alphanumeric());
        let (mut a, mut b) = (i.min(v.len()), i.min(v.len()));
        while a > 0 && es(a - 1) {
            a -= 1;
        }
        while es(b) {
            b += 1;
        }
        self.ancla = Some(a);
        self.cursor = b;
    }

    /// Texto antes del cursor (para medir donde dibujarlo).
    pub fn antes_cursor(&self) -> String {
        self.texto.chars().take(self.cursor).collect()
    }

    pub fn hasta(&self, i: usize) -> String {
        self.texto.chars().take(i).collect()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn doble_clic_elige_la_palabra() {
        let mut c = Campo::con("uno, año tres");
        c.elegir_palabra(6);
        assert_eq!(c.seleccion(), Some((5, 8)));
        c.caracter('x' as u32);
        assert_eq!(c.texto, "uno, x tres");
    }

    #[test]
    fn escribir_y_borrar() {
        let mut c = Campo::default();
        for ch in "hola".chars() {
            c.caracter(ch as u32);
        }
        c.caracter(8);
        assert_eq!(c.texto, "hol");
        let mut r = Campo::sin_extension("foto.jpg", false);
        r.caracter('x' as u32);
        assert_eq!(r.texto, "x.jpg");
    }
}

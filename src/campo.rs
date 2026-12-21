//! Campo de texto dentro de un desplegable (notas y tareas). La barra dibuja el texto y el cursor;
//! el teclado llega a la ventana del desplegable cuando hay un campo activo.

/// Que se esta escribiendo.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Destino {
    NuevaNota,
    Nota(u64),
    NuevaTarea,
    Tarea(u64),
    /// Campos del editor de eventos del reloj.
    EvTitulo,
    EvLugar,
    EvNota,
    /// Campos de los diálogos de Comprimir y Extraer (una línea).
    Dialogo,
}

impl Destino {
    pub fn panel(&self) -> &'static str {
        match self {
            Destino::NuevaNota | Destino::Nota(_) => "notas",
            Destino::EvTitulo | Destino::EvLugar | Destino::EvNota => "reloj",
            _ => "tareas",
        }
    }

    /// Las notas admiten varias lineas; las tareas, una.
    pub fn multilinea(&self) -> bool {
        self.panel() == "notas"
    }
}

pub struct Campo {
    pub destino: Destino,
    pub texto: String,
    /// Posicion del cursor en bytes (siempre en limite de caracter).
    pub cursor: usize,
    /// Mitad alta de un par sustituto UTF-16 recibido por WM_CHAR.
    alto: Option<u16>,
    /// Momento del ultimo cambio (el cursor no parpadea mientras se escribe).
    pub tocado: std::time::Instant,
}

impl Campo {
    pub fn nuevo(destino: Destino, texto: &str) -> Self {
        Self { destino, texto: texto.to_string(), cursor: texto.len(), alto: None, tocado: std::time::Instant::now() }
    }

    fn tocar(&mut self) {
        self.tocado = std::time::Instant::now();
    }

    pub fn insertar(&mut self, s: &str) {
        let limpio: String = s
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .chars()
            .filter(|c| !c.is_control() || (*c == '\n' && self.destino.multilinea()))
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let limpio = if self.destino.multilinea() { limpio } else { limpio.replace('\n', " ") };
        self.texto.insert_str(self.cursor, &limpio);
        self.cursor += limpio.len();
        self.tocar();
    }

    /// Unidad UTF-16 de WM_CHAR (junta los pares sustitutos).
    pub fn caracter(&mut self, u: u16) {
        if (0xD800..0xDC00).contains(&u) {
            self.alto = Some(u);
            return;
        }
        let s = match self.alto.take() {
            Some(a) if (0xDC00..0xE000).contains(&u) => String::from_utf16_lossy(&[a, u]),
            _ => String::from_utf16_lossy(&[u]),
        };
        if s.chars().all(|c| !c.is_control()) {
            self.insertar(&s);
        }
    }

    fn anterior(&self) -> usize {
        self.texto[..self.cursor].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn siguiente(&self) -> usize {
        self.texto[self.cursor..].chars().next().map(|c| self.cursor + c.len_utf8()).unwrap_or(self.cursor)
    }

    pub fn atras(&mut self, palabra: bool) {
        let fin = self.cursor;
        if palabra {
            self.palabra_izq();
        } else {
            self.cursor = self.anterior();
        }
        self.texto.replace_range(self.cursor..fin, "");
        self.tocar();
    }

    pub fn adelante(&mut self) {
        let fin = self.siguiente();
        self.texto.replace_range(self.cursor..fin, "");
        self.tocar();
    }

    pub fn izq(&mut self, palabra: bool) {
        if palabra {
            self.palabra_izq();
        } else {
            self.cursor = self.anterior();
        }
        self.tocar();
    }

    pub fn der(&mut self, palabra: bool) {
        if palabra {
            let resto = &self.texto[self.cursor..];
            let salto = resto.char_indices().skip_while(|(_, c)| c.is_whitespace()).find(|(_, c)| c.is_whitespace()).map(|(i, _)| i).unwrap_or(resto.len());
            self.cursor += salto;
        } else {
            self.cursor = self.siguiente();
        }
        self.tocar();
    }

    fn palabra_izq(&mut self) {
        let antes = &self.texto[..self.cursor];
        let sin_espacio = antes.trim_end_matches(char::is_whitespace);
        self.cursor = sin_espacio.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
    }

    pub fn inicio(&mut self) {
        self.cursor = self.texto[..self.cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
        self.tocar();
    }

    pub fn fin(&mut self) {
        self.cursor += self.texto[self.cursor..].find('\n').unwrap_or(self.texto.len() - self.cursor);
        self.tocar();
    }

    /// Cursor en unidades UTF-16 (para DirectWrite).
    pub fn cursor_utf16(&self) -> u32 {
        self.texto[..self.cursor].encode_utf16().count() as u32
    }

    /// Mientras se escribe se ve fijo; si no, parpadea.
    pub fn cursor_visible(&self) -> bool {
        self.tocado.elapsed().as_millis() < 600 || (self.tocado.elapsed().as_millis() / 530) % 2 == 0
    }
}

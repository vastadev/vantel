//! Subtitulos: archivos .srt, .vtt, .ass y .ssa, y los de texto que vienen dentro de un .mkv.

use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Linea {
    pub ini: f64,
    pub fin: f64,
    pub texto: String,
}

#[derive(Clone, Debug)]
pub struct Pista {
    pub nombre: String,
    /// Ordenadas por inicio.
    pub lineas: Vec<Linea>,
}

impl Pista {
    /// Lo que va en pantalla en el segundo `t` (puede haber dos personas hablando a la vez).
    pub fn en(&self, t: f64) -> String {
        let hasta = self.lineas.partition_point(|l| l.ini <= t);
        // Ningun subtitulo dura mas de medio minuto: basta mirar unas pocas hacia atras.
        let v: Vec<&str> = self.lineas[..hasta].iter().rev().take(12).filter(|l| l.fin > t).map(|l| l.texto.as_str()).collect();
        v.into_iter().rev().collect::<Vec<_>>().join("\n")
    }
}

pub const EXTENSIONES: &[&str] = &["srt", "vtt", "ass", "ssa"];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn es_subtitulo(p: &Path) -> bool {
    EXTENSIONES.contains(&ext(p).as_str())
}

/// Texto de un archivo en UTF-8, UTF-16 o, si no, en el alfabeto occidental de Windows.
fn decodificar(b: &[u8]) -> String {
    let u16s = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    match b {
        [0xFF, 0xFE, r @ ..] => u16s(r, u16::from_le_bytes),
        [0xFE, 0xFF, r @ ..] => u16s(r, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into(),
        _ => match std::str::from_utf8(b) {
            Ok(s) => s.into(),
            // Windows-1252: igual a Latin-1 salvo unos pocos signos.
            Err(_) => b
                .iter()
                .map(|c| match c {
                    0x80 => '€',
                    0x85 => '…',
                    0x91 => '‘',
                    0x92 => '’',
                    0x93 => '“',
                    0x94 => '”',
                    0x96 => '–',
                    0x97 => '—',
                    c => *c as char,
                })
                .collect(),
        },
    }
}

/// «01:02:03,456», «02:03.4» o «1:02:03.45» en segundos.
fn tiempo(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    s.split(':').try_fold(0.0, |a, p| p.trim().parse::<f64>().ok().map(|v| a * 60.0 + v))
}

/// Quita etiquetas <i>, {\an8} y entidades.
fn limpio(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let (mut en_angulo, mut en_llave) = (false, false);
    for (i, c) in t.char_indices() {
        match c {
            // Un «<» suelto («5 < 6») no es una etiqueta.
            '<' if t[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') && t[i..].contains('>') => en_angulo = true,
            '>' if en_angulo => en_angulo = false,
            '{' if t[i..].contains('}') => en_llave = true,
            '}' if en_llave => en_llave = false,
            c if !en_angulo && !en_llave => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

fn leer_srt(t: &str) -> Vec<Linea> {
    let mut v = Vec::new();
    let lineas: Vec<&str> = t.lines().collect();
    let mut i = 0;
    while i < lineas.len() {
        let Some((a, b)) = lineas[i].split_once("-->") else {
            i += 1;
            continue;
        };
        let (ini, fin) = (tiempo(a), tiempo(b.split_whitespace().next().unwrap_or("")));
        i += 1;
        let mut txt = Vec::new();
        while i < lineas.len() && !lineas[i].trim().is_empty() {
            txt.push(lineas[i]);
            i += 1;
        }
        if let (Some(ini), Some(fin)) = (ini, fin) {
            v.push(Linea { ini, fin, texto: limpio(&txt.join("\n")) });
        }
    }
    v
}

fn leer_ass(t: &str) -> Vec<Linea> {
    let mut v = Vec::new();
    let (mut n, mut ci, mut cf) = (10, 1, 2);
    let mut eventos = false;
    for l in t.lines() {
        if l.trim_start().starts_with('[') {
            eventos = l.trim().eq_ignore_ascii_case("[events]");
        } else if let (true, Some(f)) = (eventos, l.strip_prefix("Format:")) {
            let c: Vec<String> = f.split(',').map(|c| c.trim().to_lowercase()).collect();
            n = c.len();
            ci = c.iter().position(|c| c == "start").unwrap_or(1);
            cf = c.iter().position(|c| c == "end").unwrap_or(2);
        } else if let Some(d) = l.strip_prefix("Dialogue:") {
            let c: Vec<&str> = d.splitn(n.max(1), ',').collect();
            if c.len() == n {
                // {\p1} son dibujos, no texto.
                if let (Some(ini), Some(fin), false) = (tiempo(c[ci]), tiempo(c[cf]), c[n - 1].contains("\\p1")) {
                    v.push(Linea { ini, fin, texto: limpio(c[n - 1]) });
                }
            }
        }
    }
    v
}

pub fn leer(ruta: &Path) -> Option<Pista> {
    if std::fs::metadata(ruta).ok()?.len() > 20 << 20 {
        return None;
    }
    let t = decodificar(&std::fs::read(ruta).ok()?);
    let l = if matches!(ext(ruta).as_str(), "ass" | "ssa") { leer_ass(&t) } else { leer_srt(&t) };
    ordenar(ruta.file_stem()?.to_string_lossy().to_string(), l)
}

fn ordenar(nombre: String, mut lineas: Vec<Linea>) -> Option<Pista> {
    lineas.retain(|l| l.fin > l.ini && !l.texto.is_empty());
    lineas.sort_by(|a, b| a.ini.total_cmp(&b.ini));
    (!lineas.is_empty()).then_some(Pista { nombre, lineas })
}

/// Subtitulos junto al video que empiezan con su nombre: «peli.srt», «peli.es.srt».
pub fn junto_a(video: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(base)) = (video.parent(), video.file_stem()) else { return Vec::new() };
    let base = base.to_string_lossy().to_lowercase();
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| es_subtitulo(p) && p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().strip_prefix(base.as_str()).is_some_and(|r| r.starts_with(['.', ' ', '-', '_'])))).collect())
        .unwrap_or_default();
    v.sort();
    v
}

// ---------------------------------------------------------------------------------------------
// Dentro de un MKV
// ---------------------------------------------------------------------------------------------

pub(super) struct Ebml<R> {
    pub(super) r: R,
    pub(super) pos: u64,
}

impl<R: Read + Seek> Ebml<R> {
    fn byte(&mut self) -> Option<u8> {
        let mut b = [0];
        self.r.read_exact(&mut b).ok()?;
        self.pos += 1;
        Some(b[0])
    }
    /// Numero de largo variable. Con `marca`, se deja el bit que indica el largo (los identificadores).
    pub(super) fn numero(&mut self, marca: bool) -> Option<u64> {
        let a = self.byte()?;
        let n = a.leading_zeros();
        if n > 7 {
            return None;
        }
        let mut v = if marca { a as u64 } else { a as u64 & (0x7F >> n) };
        let mut unos = !marca && v == (0x7F >> n) as u64;
        for _ in 0..n {
            let b = self.byte()?;
            unos &= b == 0xFF;
            v = v << 8 | b as u64;
        }
        // Todo en unos: largo desconocido.
        Some(if unos { u64::MAX } else { v })
    }
    pub(super) fn ir(&mut self, pos: u64) -> Option<()> {
        if pos != self.pos {
            let d = pos as i64 - self.pos as i64;
            // Saltos cortos dentro de lo ya leido: no se vuelve a pedir al disco.
            self.r.seek(SeekFrom::Current(d)).ok()?;
            self.pos = pos;
        }
        Some(())
    }
    pub(super) fn datos(&mut self, n: u64) -> Option<Vec<u8>> {
        if n > 4 << 20 {
            return None;
        }
        let mut b = vec![0; n as usize];
        self.r.read_exact(&mut b).ok()?;
        self.pos += n;
        Some(b)
    }
    pub(super) fn entero(&mut self, n: u64) -> Option<u64> {
        Some(self.datos(n.min(8))?.iter().fold(0, |a, b| a << 8 | *b as u64))
    }
}

#[derive(Default, Clone)]
struct PistaMkv {
    num: u64,
    tipo: u64,
    codec: String,
    idioma: String,
    nombre: String,
    comprimida: bool,
}

/// Los subtitulos de texto de un .mkv. Recorre el archivo saltando la imagen y el sonido.
pub fn de_mkv(ruta: &Path, parar: &std::sync::atomic::AtomicBool) -> Vec<Pista> {
    if !matches!(ext(ruta).as_str(), "mkv" | "webm") {
        return Vec::new();
    }
    let Ok(f) = std::fs::File::open(ruta) else { return Vec::new() };
    let total = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut e = Ebml { r: BufReader::with_capacity(64 * 1024, f), pos: 0 };
    let mut pistas: Vec<PistaMkv> = Vec::new();
    let mut lineas: Vec<Vec<Linea>> = Vec::new();
    recorrer(&mut e, total, &mut pistas, &mut lineas, parar);
    pistas
        .into_iter()
        .zip(lineas)
        .filter_map(|(p, l)| {
            let n = match (p.nombre.is_empty(), p.idioma.is_empty()) {
                (false, false) => format!("{} ({})", p.nombre, p.idioma),
                (false, true) => p.nombre,
                (true, false) => p.idioma,
                _ => crate::i18n::tr("Incluido en el video").into(),
            };
            ordenar(n, l)
        })
        .collect()
}

fn recorrer<R: Read + Seek>(e: &mut Ebml<R>, total: u64, pistas: &mut Vec<PistaMkv>, lineas: &mut Vec<Vec<Linea>>, parar: &std::sync::atomic::AtomicBool) -> Option<()> {
    let (mut escala, mut grupo) = (1_000_000u64, 0u64);
    let mut bloque: Option<(usize, f64, Vec<u8>)> = None;
    let mut dura: Option<u64> = None;
    while e.pos < total && !parar.load(std::sync::atomic::Ordering::Relaxed) {
        let id = e.numero(true)?;
        let largo = e.numero(false)?;
        let fin = e.pos.saturating_add(largo);
        // Al salir de un grupo de bloque se sabe su duracion.
        if !matches!(id, 0x9B | 0xA1) {
            guardar(&mut bloque, &mut dura, escala, pistas, lineas);
        }
        match id {
            // Contenedores: se entra (Segment, Info, Tracks, TrackEntry, Cluster, BlockGroup, ContentEncodings…).
            0x18538067 | 0x1549A966 | 0x1654AE6B | 0x1F43B675 | 0xA0 => continue,
            0xAE => {
                pistas.push(PistaMkv { idioma: "eng".into(), ..Default::default() });
                lineas.push(Vec::new());
                continue;
            }
            0x2AD7B1 => escala = e.entero(largo)?.max(1),
            0xE7 => grupo = e.entero(largo)?,
            0xD7 => pistas.last_mut()?.num = e.entero(largo)?,
            0x83 => pistas.last_mut()?.tipo = e.entero(largo)?,
            0x86 => pistas.last_mut()?.codec = texto(e.datos(largo)?),
            0x22B59C => pistas.last_mut()?.idioma = texto(e.datos(largo)?),
            0x536E => pistas.last_mut()?.nombre = texto(e.datos(largo)?),
            0x6D80 => pistas.last_mut()?.comprimida = true,
            0x9B => dura = Some(e.entero(largo)?),
            // Sin subtitulos de texto no hay nada que buscar en el resto.
            0xA3 | 0xA1 => {
                if !pistas.iter().any(util) {
                    return Some(());
                }
                let num = e.numero(false)?;
                if let Some(i) = pistas.iter().position(|p| p.num == num && util(p)) {
                    let c = e.datos(3)?;
                    let t = (grupo as i64 + i16::from_be_bytes([c[0], c[1]]) as i64) as f64 * escala as f64 / 1e9;
                    let d = e.datos(fin.saturating_sub(e.pos))?;
                    bloque = Some((i, t, d));
                    dura = None;
                }
            }
            _ => {}
        }
        e.ir(fin.min(total))?;
    }
    guardar(&mut bloque, &mut dura, escala, pistas, lineas);
    Some(())
}

fn util(p: &PistaMkv) -> bool {
    p.tipo == 17 && !p.comprimida && (p.codec.starts_with("S_TEXT/UTF8") || p.codec.starts_with("S_TEXT/ASS") || p.codec.starts_with("S_TEXT/SSA") || p.codec.starts_with("S_ASS") || p.codec.starts_with("S_TEXT/WEBVTT"))
}

fn texto(b: Vec<u8>) -> String {
    String::from_utf8_lossy(&b).trim_end_matches('\0').to_string()
}

fn guardar(bloque: &mut Option<(usize, f64, Vec<u8>)>, dura: &mut Option<u64>, escala: u64, pistas: &[PistaMkv], lineas: &mut [Vec<Linea>]) {
    let Some((i, ini, d)) = bloque.take() else { return };
    let s = texto(d);
    // En ASS dentro de MKV el texto va despues de ocho campos.
    let s = if pistas[i].codec.contains("SSA") || pistas[i].codec.contains("ASS") { s.splitn(9, ',').nth(8).unwrap_or("").to_string() } else { s };
    let fin = ini + dura.take().map(|d| d as f64 * escala as f64 / 1e9).unwrap_or(4.0);
    lineas[i].push(Linea { ini, fin, texto: limpio(&s) });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn formatos_de_texto() {
        let s = leer_srt("1\r\n00:00:01,500 --> 00:00:03,000 X1:40\r\n<i>Hola</i> {\\an8}mundo\r\n5 < 6\r\n\r\n2\r\n00:01:00,000 --> 00:01:02,000\r\nChao &amp; gracias\r\n");
        assert_eq!(s[0], Linea { ini: 1.5, fin: 3.0, texto: "Hola mundo\n5 < 6".into() });
        assert_eq!((s[1].ini, s[1].texto.as_str()), (60.0, "Chao & gracias"));
        let v = leer_srt("WEBVTT\n\n00:01.000 --> 00:02.000 align:start\nVtt\n");
        assert_eq!(v[0], Linea { ini: 1.0, fin: 2.0, texto: "Vtt".into() });
        let a = leer_ass("[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:01.00,0:00:02.50,Def,{\\b1}Uno, dos\\NTres\nDialogue: 0,0:00:03.00,0:00:04.00,Def,{\\p1}m 0 0\n");
        assert_eq!(a, vec![Linea { ini: 1.0, fin: 2.5, texto: "Uno, dos\nTres".into() }]);
        assert_eq!(decodificar(&[b'a', 0xF1, 0x93]), "añ“");
        assert_eq!(decodificar(&[0xFF, 0xFE, b'h', 0]), "h");
        let p = ordenar("x".into(), vec![Linea { ini: 2.0, fin: 5.0, texto: "b".into() }, Linea { ini: 1.0, fin: 3.0, texto: "a".into() }]).unwrap();
        assert_eq!((p.en(2.5), p.en(4.0), p.en(9.0)), ("a\nb".into(), "b".into(), String::new()));
    }

    /// Arma un MKV minimo con una pista de texto y comprueba que se lee saltando el video.
    #[test]
    fn dentro_de_un_mkv() {
        fn el(id: u32, d: &[u8]) -> Vec<u8> {
            let b = id.to_be_bytes();
            let mut v: Vec<u8> = b.iter().copied().skip_while(|x| *x == 0).collect();
            v.extend((d.len() as u64 | 1 << 56).to_be_bytes());
            v.extend(d);
            v
        }
        let pista = |n: u8, t: u8, c: &str, l: &str| el(0xAE, &[el(0xD7, &[n]), el(0x83, &[t]), el(0x86, c.as_bytes()), el(0x22B59C, l.as_bytes())].concat());
        let sub = |t: i16, s: &str, d: u16| el(0xA0, &[el(0xA1, &[&[0x82][..], &t.to_be_bytes(), &[0], s.as_bytes()].concat()), el(0x9B, &d.to_be_bytes())].concat());
        let video = el(0xA3, &[&[0x81, 0, 0, 0][..], &[7u8; 5000]].concat());
        let g1 = el(0x1F43B675, &[el(0xE7, &[0]), video.clone(), sub(1000, "Primera", 1500)].concat());
        let g2 = el(0x1F43B675, &[el(0xE7, &10_000u16.to_be_bytes()), video, sub(500, "<i>Segunda</i>", 2000)].concat());
        let pistas = el(0x1654AE6B, &[pista(1, 1, "V_VP9", "und"), pista(2, 17, "S_TEXT/UTF8", "spa")].concat());
        let todo = [el(0x1A45DFA3, &[0; 9]), el(0x18538067, &[pistas, g1, g2].concat())].concat();
        let f = std::env::temp_dir().join(format!("vantel-sub-{}.mkv", std::process::id()));
        std::fs::write(&f, todo).unwrap();
        let p = de_mkv(&f, &Default::default());
        let _ = std::fs::remove_file(&f);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].nombre, "spa");
        assert_eq!(p[0].lineas, vec![Linea { ini: 1.0, fin: 2.5, texto: "Primera".into() }, Linea { ini: 10.5, fin: 12.5, texto: "Segunda".into() }]);
    }
}

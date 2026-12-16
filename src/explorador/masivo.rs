//! Renombrado masivo: la logica, sin nada de ventanas (se prueba sola).
//!
//! El nombre nuevo sale de un patron con marcas, como en los gestores de archivos clasicos:
//! - `[N]` nombre sin extension, `[N2-5]` letras 2 a 5 del nombre, `[N-3]` las 3 ultimas.
//! - `[E]` extension, `[P]` carpeta que lo contiene.
//! - `[C]` contador; `[C:3]` con 3 digitos (001, 002...). Empieza en `inicio` y suma `paso`.
//! - `[A]` `[M]` `[D]` ano, mes y dia de la ultima modificacion; `[h]` `[m]` hora y minutos.
//!
//! Despues se aplica buscar y reemplazar (texto o expresion con `*` y `?`) y el cambio de
//! mayusculas. El plan marca los problemas (nombre vacio, letras prohibidas, repetidos dentro del
//! lote o que ya existen) y no se aplica mientras haya alguno. Al aplicar se renombra en dos
//! pasos (primero a nombres temporales) para que intercambiar nombres (a<->b) funcione, y se
//! guarda lo hecho para poder deshacerlo.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Caso {
    #[default]
    Igual,
    Minusculas,
    Mayusculas,
    /// Primera letra de cada palabra en mayuscula.
    Titulo,
    /// Solo la primera letra del nombre.
    Oracion,
}

impl Caso {
    pub fn siguiente(self) -> Self {
        match self {
            Caso::Igual => Caso::Minusculas,
            Caso::Minusculas => Caso::Mayusculas,
            Caso::Mayusculas => Caso::Titulo,
            Caso::Titulo => Caso::Oracion,
            Caso::Oracion => Caso::Igual,
        }
    }
    pub fn nombre(self) -> &'static str {
        match self {
            Caso::Igual => crate::i18n::tr("Sin cambios"),
            Caso::Minusculas => crate::i18n::tr("minúsculas"),
            Caso::Mayusculas => crate::i18n::tr("MAYÚSCULAS"),
            Caso::Titulo => crate::i18n::tr("Tipo Título"),
            Caso::Oracion => crate::i18n::tr("Tipo oración"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Reglas {
    /// Patron del nombre (sin extension); vacio vale `[N]`.
    pub patron: String,
    /// Patron de la extension; vacio vale `[E]`.
    pub patron_ext: String,
    pub buscar: String,
    pub reemplazar: String,
    pub mayus_exactas: bool,
    pub caso: Caso,
    pub inicio: i64,
    pub paso: i64,
}

impl Default for Reglas {
    fn default() -> Self {
        Reglas { patron: "[N]".into(), patron_ext: "[E]".into(), buscar: String::new(), reemplazar: String::new(), mayus_exactas: false, caso: Caso::Igual, inicio: 1, paso: 1 }
    }
}

#[derive(Clone, Debug)]
pub struct Original {
    pub ruta: PathBuf,
    pub es_dir: bool,
    pub modificado: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problema {
    Vacio,
    Prohibido(char),
    Reservado,
    Repetido,
    Existe,
}

impl Problema {
    pub fn texto(&self) -> String {
        match self {
            Problema::Vacio => crate::i18n::tr("nombre vacío").into(),
            Problema::Prohibido(c) => crate::i18n::fmt("no puede llevar «{}»", &[c]),
            Problema::Reservado => crate::i18n::tr("nombre reservado de Windows").into(),
            Problema::Repetido => crate::i18n::tr("repetido en la lista").into(),
            Problema::Existe => crate::i18n::tr("ya existe en la carpeta").into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fila {
    pub ruta: PathBuf,
    pub nuevo: String,
    pub problema: Option<Problema>,
}

impl Fila {
    pub fn cambia(&self) -> bool {
        self.ruta.file_name().map(|n| n.to_string_lossy() != self.nuevo).unwrap_or(true)
    }
}

fn partes(nombre: &str, es_dir: bool) -> (String, String) {
    if es_dir {
        return (nombre.to_string(), String::new());
    }
    match nombre.rfind('.') {
        Some(i) if i > 0 => (nombre[..i].to_string(), nombre[i + 1..].to_string()),
        _ => (nombre.to_string(), String::new()),
    }
}

/// Fecha local (ano, mes, dia, hora, minuto) de un momento.
fn fecha(t: SystemTime) -> (i32, u32, u32, u32, u32) {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let d = t.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let ft100 = d.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ft100 as u32, dwHighDateTime: (ft100 >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return (1970, 1, 1, 0, 0);
        }
    }
    (local.wYear as i32, local.wMonth as u32, local.wDay as u32, local.wHour as u32, local.wMinute as u32)
}

/// Letras de `s` segun un rango `a-b` (desde 1), `-n` (las n ultimas) o `a-` (desde a).
fn rango(s: &str, r: &str) -> String {
    let ch: Vec<char> = s.chars().collect();
    let n = ch.len();
    let (a, b) = match r.split_once('-') {
        Some(("", fin)) => {
            let k: usize = fin.parse().unwrap_or(0);
            (n.saturating_sub(k), n)
        }
        Some((ini, "")) => (ini.parse::<usize>().unwrap_or(1).max(1) - 1, n),
        Some((ini, fin)) => (ini.parse::<usize>().unwrap_or(1).max(1) - 1, fin.parse::<usize>().unwrap_or(n)),
        None => {
            let k = r.parse::<usize>().unwrap_or(1).max(1) - 1;
            (k, k + 1)
        }
    };
    let (a, b) = (a.min(n), b.min(n));
    if a >= b {
        return String::new();
    }
    ch[a..b].iter().collect()
}

/// Expande las marcas de un patron.
fn expandir(patron: &str, base: &str, ext: &str, carpeta: &str, contador: i64, mtime: Option<SystemTime>) -> String {
    let mut out = String::new();
    let mut resto = patron;
    while let Some(i) = resto.find('[') {
        out.push_str(&resto[..i]);
        let tras = &resto[i + 1..];
        let Some(j) = tras.find(']') else {
            out.push_str(&resto[i..]);
            return out;
        };
        let marca = &tras[..j];
        let f = || mtime.map(fecha).unwrap_or((1970, 1, 1, 0, 0));
        let valor = match marca.chars().next() {
            Some('N') if marca.len() == 1 => Some(base.to_string()),
            Some('N') => Some(rango(base, &marca[1..])),
            Some('E') if marca.len() == 1 => Some(ext.to_string()),
            Some('P') if marca.len() == 1 => Some(carpeta.to_string()),
            Some('C') => {
                let digitos = marca.strip_prefix("C:").and_then(|d| d.parse::<usize>().ok()).unwrap_or(1).min(12);
                if marca == "C" || marca.starts_with("C:") {
                    Some(format!("{:0width$}", contador, width = digitos))
                } else {
                    None
                }
            }
            Some('A') if marca.len() == 1 => Some(format!("{:04}", f().0)),
            Some('M') if marca.len() == 1 => Some(format!("{:02}", f().1)),
            Some('D') if marca.len() == 1 => Some(format!("{:02}", f().2)),
            Some('h') if marca.len() == 1 => Some(format!("{:02}", f().3)),
            Some('m') if marca.len() == 1 => Some(format!("{:02}", f().4)),
            _ => None,
        };
        match valor {
            Some(v) => out.push_str(&v),
            // Una marca desconocida queda tal cual (asi se ve el error en la vista previa).
            None => {
                out.push('[');
                out.push_str(marca);
                out.push(']');
            }
        }
        resto = &tras[j + 1..];
    }
    out.push_str(resto);
    out
}

/// Comodines `*` (cualquier cosa) y `?` (una letra): convierte el texto en piezas.
fn tiene_comodines(s: &str) -> bool {
    s.contains('*') || s.contains('?')
}

/// Busca `patron` (con comodines) en `s` desde la letra `desde`; devuelve (inicio, fin) en letras.
fn coincide_comodin(s: &[char], p: &[char], desde: usize, mayus: bool) -> Option<(usize, usize)> {
    let igual = |a: char, b: char| if mayus { a == b } else { a.to_lowercase().eq(b.to_lowercase()) };
    // Prueba en cada inicio; `*` es perezoso salvo al final del patron.
    fn desde_aqui(s: &[char], p: &[char], i: usize, igual: &dyn Fn(char, char) -> bool) -> Option<usize> {
        if p.is_empty() {
            return Some(i);
        }
        match p[0] {
            '*' => {
                if p.len() == 1 {
                    return Some(s.len());
                }
                (i..=s.len()).find_map(|k| desde_aqui(s, &p[1..], k, igual))
            }
            '?' => {
                if i < s.len() {
                    desde_aqui(s, &p[1..], i + 1, igual)
                } else {
                    None
                }
            }
            c => {
                if i < s.len() && igual(s[i], c) {
                    desde_aqui(s, &p[1..], i + 1, igual)
                } else {
                    None
                }
            }
        }
    }
    (desde..=s.len()).find_map(|i| desde_aqui(s, p, i, &igual).filter(|f| *f > i || p.iter().all(|c| *c == '*')).map(|f| (i, f)))
}

pub fn buscar_reemplazar(s: &str, buscar: &str, reemplazar: &str, mayus: bool) -> String {
    if buscar.is_empty() {
        return s.to_string();
    }
    let ch: Vec<char> = s.chars().collect();
    let p: Vec<char> = buscar.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let comodin = tiene_comodines(buscar);
    while i <= ch.len() {
        let hit = if comodin {
            coincide_comodin(&ch, &p, i, mayus)
        } else {
            let igual = |a: char, b: char| if mayus { a == b } else { a.to_lowercase().eq(b.to_lowercase()) };
            (i..ch.len()).find(|k| k + p.len() <= ch.len() && ch[*k..k + p.len()].iter().zip(&p).all(|(a, b)| igual(*a, *b))).map(|k| (k, k + p.len()))
        };
        match hit {
            Some((a, b)) if b > a => {
                out.extend(&ch[i..a]);
                out.push_str(reemplazar);
                i = b;
            }
            _ => {
                out.extend(&ch[i..]);
                break;
            }
        }
    }
    out
}

fn aplicar_caso(s: &str, caso: Caso) -> String {
    match caso {
        Caso::Igual => s.to_string(),
        Caso::Minusculas => s.to_lowercase(),
        Caso::Mayusculas => s.to_uppercase(),
        Caso::Titulo => {
            let mut out = String::new();
            let mut nueva = true;
            for c in s.chars() {
                if c.is_alphanumeric() {
                    if nueva {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    nueva = false;
                } else {
                    out.push(c);
                    nueva = c == ' ' || c == '_' || c == '-' || c == '.';
                }
            }
            out
        }
        Caso::Oracion => {
            let mut ch = s.chars();
            match ch.next() {
                Some(c) => c.to_uppercase().chain(ch.as_str().to_lowercase().chars()).collect(),
                None => String::new(),
            }
        }
    }
}

fn revisar(nombre: &str) -> Option<Problema> {
    if nombre.trim().is_empty() || nombre == "." || nombre == ".." {
        return Some(Problema::Vacio);
    }
    if let Some(c) = nombre.chars().find(|c| r#"\/:*?"<>|"#.contains(*c) || (*c as u32) < 32) {
        return Some(Problema::Prohibido(c));
    }
    let base = nombre.split('.').next().unwrap_or("").trim().to_uppercase();
    let reservados = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if reservados.contains(&base.as_str()) || nombre.ends_with('.') || nombre.ends_with(' ') {
        return Some(Problema::Reservado);
    }
    None
}

/// Calcula los nombres nuevos y sus problemas. `existe` dice si un nombre ya esta en la carpeta.
pub fn plan(reglas: &Reglas, lista: &[Original], existe: &dyn Fn(&Path) -> bool) -> Vec<Fila> {
    let mut filas: Vec<Fila> = Vec::with_capacity(lista.len());
    for (k, o) in lista.iter().enumerate() {
        let nombre = o.ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (base, ext) = partes(&nombre, o.es_dir);
        let carpeta = o.ruta.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let contador = reglas.inicio + reglas.paso * k as i64;
        let patron = if reglas.patron.is_empty() { "[N]" } else { &reglas.patron };
        let nb = expandir(patron, &base, &ext, &carpeta, contador, o.modificado);
        let ne = if o.es_dir {
            String::new()
        } else {
            let pe = if reglas.patron_ext.is_empty() { "[E]" } else { &reglas.patron_ext };
            expandir(pe, &base, &ext, &carpeta, contador, o.modificado)
        };
        let mut nuevo = if ne.is_empty() { nb } else { format!("{nb}.{ne}") };
        nuevo = buscar_reemplazar(&nuevo, &reglas.buscar, &reglas.reemplazar, reglas.mayus_exactas);
        nuevo = aplicar_caso(&nuevo, reglas.caso);
        let problema = revisar(&nuevo);
        filas.push(Fila { ruta: o.ruta.clone(), nuevo, problema });
    }
    // Repetidos dentro del lote (Windows no distingue mayusculas).
    let mut cuenta: HashMap<(PathBuf, String), usize> = HashMap::new();
    for f in &filas {
        *cuenta.entry((f.ruta.parent().unwrap_or(Path::new("")).to_path_buf(), f.nuevo.to_lowercase())).or_default() += 1;
    }
    let propios: HashSet<PathBuf> = filas.iter().map(|f| PathBuf::from(f.ruta.to_string_lossy().to_lowercase())).collect();
    for f in filas.iter_mut() {
        if f.problema.is_some() {
            continue;
        }
        let dir = f.ruta.parent().unwrap_or(Path::new("")).to_path_buf();
        if cuenta.get(&(dir.clone(), f.nuevo.to_lowercase())).copied().unwrap_or(0) > 1 {
            f.problema = Some(Problema::Repetido);
            continue;
        }
        // Ya existe un archivo con ese nombre que no es parte del lote.
        let destino = dir.join(&f.nuevo);
        let es_propio = propios.contains(&PathBuf::from(destino.to_string_lossy().to_lowercase()));
        if f.cambia() && !es_propio && existe(&destino) {
            f.problema = Some(Problema::Existe);
        }
    }
    filas
}

/// Renombra todo el plan en dos pasos. Devuelve los cambios hechos (para deshacer) y un error si
/// algo fallo (lo ya hecho queda hecho y se puede deshacer).
pub fn aplicar(filas: &[Fila]) -> (Vec<(PathBuf, PathBuf)>, Option<String>) {
    let cambios: Vec<&Fila> = filas.iter().filter(|f| f.cambia()).collect();
    let mut hechos: Vec<(PathBuf, PathBuf)> = Vec::new();
    // Paso 1: a nombres temporales unicos.
    let mut temporales: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    for (k, f) in cambios.iter().enumerate() {
        let dir = f.ruta.parent().unwrap_or(Path::new("")).to_path_buf();
        let tmp = dir.join(format!(".vantel-renombrando-{}-{k}", std::process::id()));
        if let Err(e) = std::fs::rename(&f.ruta, &tmp) {
            // Devuelve a su nombre lo que ya se movio a temporal.
            for (orig, t, _) in temporales.iter().rev() {
                let _ = std::fs::rename(t, orig);
            }
            let n = f.ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            return (Vec::new(), Some(format!("{n}: {e}")));
        }
        temporales.push((f.ruta.clone(), tmp, dir.join(&f.nuevo)));
    }
    // Paso 2: al nombre final.
    let mut error = None;
    for (orig, tmp, fin) in &temporales {
        match std::fs::rename(tmp, fin) {
            Ok(()) => hechos.push((orig.clone(), fin.clone())),
            Err(e) => {
                let _ = std::fs::rename(tmp, orig);
                if error.is_none() {
                    error = Some(format!("{}: {e}", fin.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                }
            }
        }
    }
    (hechos, error)
}

/// Deshace un renombrado (tambien en dos pasos).
pub fn deshacer(hechos: &[(PathBuf, PathBuf)]) -> Option<String> {
    let filas: Vec<Fila> = hechos.iter().map(|(orig, nuevo)| Fila { ruta: nuevo.clone(), nuevo: orig.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), problema: None }).collect();
    aplicar(&filas).1
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn o(r: &str) -> Original {
        Original { ruta: PathBuf::from(r), es_dir: false, modificado: None }
    }

    #[test]
    fn patrones() {
        let l = [o("C:\\Fotos\\IMG_0001.JPG"), o("C:\\Fotos\\IMG_0002.JPG")];
        let r = Reglas { patron: "Viaje [C:3] ([N5-8])".into(), patron_ext: "[E]".into(), caso: Caso::Minusculas, ..Default::default() };
        let p = plan(&r, &l, &|_| false);
        assert_eq!(p[0].nuevo, "viaje 001 (0001).jpg");
        assert_eq!(p[1].nuevo, "viaje 002 (0002).jpg");
        assert!(p.iter().all(|f| f.problema.is_none()));
        let r = Reglas { patron: "[P] - [N-2]".into(), inicio: 10, ..Default::default() };
        assert_eq!(plan(&r, &l[..1], &|_| false)[0].nuevo, "Fotos - 01.JPG");
        // Marca desconocida queda tal cual.
        let r = Reglas { patron: "[X][N]".into(), ..Default::default() };
        assert_eq!(plan(&r, &l[..1], &|_| false)[0].nuevo, "[X]IMG_0001.JPG");
    }

    #[test]
    fn buscar_con_comodines() {
        assert_eq!(buscar_reemplazar("foto (1) copia", " (*)", "", false), "foto copia");
        assert_eq!(buscar_reemplazar("Informe FINAL final", "final", "v2", false), "Informe v2 v2");
        assert_eq!(buscar_reemplazar("Informe FINAL final", "final", "v2", true), "Informe FINAL v2");
        assert_eq!(buscar_reemplazar("a_b_c", "_", " ", false), "a b c");
        assert_eq!(buscar_reemplazar("img12.jpg", "img??", "foto", false), "foto.jpg");
    }

    #[test]
    fn mayusculas() {
        assert_eq!(aplicar_caso("el ÁRBOL de-la vida.txt", Caso::Titulo), "El Árbol De-La Vida.Txt");
        assert_eq!(aplicar_caso("HOLA mundo", Caso::Oracion), "Hola mundo");
    }

    #[test]
    fn problemas() {
        let l = [o("C:\\d\\a.txt"), o("C:\\d\\b.txt"), o("C:\\d\\c.txt")];
        let r = Reglas { patron: "x".into(), ..Default::default() };
        assert!(plan(&r, &l, &|_| false).iter().all(|f| f.problema == Some(Problema::Repetido)));
        let r = Reglas { patron: "a:b".into(), ..Default::default() };
        assert_eq!(plan(&r, &l[..1], &|_| false)[0].problema, Some(Problema::Prohibido(':')));
        let r = Reglas { patron: "CON".into(), ..Default::default() };
        assert_eq!(plan(&r, &l[..1], &|_| false)[0].problema, Some(Problema::Reservado));
        // b.txt existe pero es del lote: intercambiar a<->b no es problema.
        let r = Reglas { buscar: "a".into(), reemplazar: "z".into(), ..Default::default() };
        let p = plan(&r, &l[..1], &|d| d.ends_with("z.txt"));
        assert_eq!(p[0].problema, Some(Problema::Existe));
    }

    #[test]
    fn aplicar_y_deshacer_con_intercambio() {
        let dir = std::env::temp_dir().join(format!("vantel-masivo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "A").unwrap();
        std::fs::write(dir.join("b.txt"), "B").unwrap();
        let filas = vec![Fila { ruta: dir.join("a.txt"), nuevo: "b.txt".into(), problema: None }, Fila { ruta: dir.join("b.txt"), nuevo: "a.txt".into(), problema: None }];
        let (hechos, err) = aplicar(&filas);
        assert!(err.is_none());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "A");
        assert!(deshacer(&hechos).is_none());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "A");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

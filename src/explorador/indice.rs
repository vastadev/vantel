//! Indice propio de nombres de archivos y carpetas, para "buscar en todas partes" al instante.
//!
//! - Cubre las carpetas del usuario (Escritorio, Documentos, Descargas, Imagenes, Musica, Videos)
//!   y los favoritos fijados. Se saltan carpetas ocultas o de sistema y las de herramientas que
//!   tienen miles de archivos sin interes (node_modules, .git, target, __pycache__...).
//! - Vive en el proceso del explorador: se arma en un hilo aparte, se guarda en
//!   `%APPDATA%\Vantel\indice.txt` y, mientras la ventana esta abierta, se mantiene al dia con
//!   los avisos de cambios de Windows (ReadDirectoryChangesW). Si tiene mas de 1 hora al abrir,
//!   se vuelve a recorrer en segundo plano (mientras tanto se usa el guardado).
//! - La busqueda es por partes del nombre, sin importar mayusculas ni tildes ("cancion" encuentra
//!   "Canción"), con todas las palabras en cualquier orden, y tolera un error de tipeo por
//!   palabra cuando no hay suficientes resultados exactos.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const SALTAR: &[&str] = &["node_modules", ".git", ".svn", ".hg", "target", "__pycache__", ".venv", "venv", ".cache", ".gradle", ".idea", ".vs", "bin\\debug", "obj", "$recycle.bin", "appdata"];
const MAX_ENTRADAS: usize = 3_000_000;
const VIGENCIA: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug)]
pub struct Entrada {
    pub ruta: String,
    /// Nombre en minusculas y sin tildes, para comparar.
    pub clave: String,
    pub dir: bool,
}

#[derive(Default)]
pub struct Indice {
    pub entradas: Vec<Entrada>,
    pub raices: Vec<PathBuf>,
    pub listo: bool,
}

static INDICE: OnceLock<RwLock<Indice>> = OnceLock::new();
static ARMANDO: AtomicBool = AtomicBool::new(false);
static CAMBIOS: AtomicU64 = AtomicU64::new(0);

fn indice() -> &'static RwLock<Indice> {
    INDICE.get_or_init(|| RwLock::new(Indice::default()))
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("indice.txt")
}

/// Minusculas y sin tildes ni dieresis ("Ñandú" -> "nandu").
pub fn normalizar(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            otro => otro,
        })
        .collect()
}

fn entrada(ruta: &Path, dir: bool) -> Entrada {
    let nombre = ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Entrada { ruta: ruta.display().to_string(), clave: normalizar(&nombre), dir }
}

fn se_salta(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    SALTAR.contains(&n.as_str())
}

/// Recorre una raiz (sin seguir enlaces ni entrar a carpetas ocultas o de sistema).
fn recorrer(raiz: &Path, out: &mut Vec<Entrada>) {
    use std::os::windows::fs::MetadataExt;
    let mut pila = vec![raiz.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if out.len() >= MAX_ENTRADAS {
                return;
            }
            let Ok(md) = e.metadata() else { continue };
            let at = md.file_attributes();
            // Oculto (2), sistema (4) o enlace/punto de montaje (0x400).
            if at & 0x406 != 0 {
                continue;
            }
            let p = e.path();
            let es_dir = md.is_dir();
            out.push(entrada(&p, es_dir));
            if es_dir && !se_salta(&e.file_name().to_string_lossy()) {
                pila.push(p);
            }
        }
    }
}

fn raices_por_defecto() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = super::datos::carpetas_usuario().into_iter().map(|l| l.ruta).collect();
    for f in super::biblioteca::favoritos() {
        if f.is_dir() && !v.iter().any(|r| f.starts_with(r)) {
            v.push(f);
        }
    }
    for extra in crate::config::cargar().explorador.indice_extra {
        let p = PathBuf::from(extra);
        if p.is_dir() && !v.iter().any(|r| p.starts_with(r)) {
            v.push(p);
        }
    }
    // Sin raices dentro de otras (se recorreria dos veces).
    let copia = v.clone();
    v.retain(|r| !copia.iter().any(|o| o != r && r.starts_with(o)));
    v
}

fn guardar(ix: &Indice) {
    let destino = archivo();
    let tmp = destino.with_extension("txt.tmp");
    let Ok(f) = std::fs::File::create(&tmp) else { return };
    let mut w = BufWriter::new(f);
    for e in &ix.entradas {
        let _ = writeln!(w, "{}{}", if e.dir { 'd' } else { 'f' }, e.ruta);
    }
    if w.flush().is_ok() {
        drop(w);
        let _ = std::fs::rename(&tmp, &destino);
    }
}

fn cargar_guardado() -> Option<(Vec<Entrada>, SystemTime)> {
    let f = std::fs::File::open(archivo()).ok()?;
    let cuando = f.metadata().and_then(|m| m.modified()).ok()?;
    let mut v = Vec::new();
    for l in BufReader::new(f).lines().map_while(Result::ok) {
        let mut ch = l.chars();
        let dir = ch.next() == Some('d');
        let ruta = ch.as_str();
        if !ruta.is_empty() {
            v.push(entrada(Path::new(ruta), dir));
        }
    }
    Some((v, cuando))
}

/// Arranca el indice: usa el guardado y, si esta viejo o falta, lo rearma en segundo plano.
/// Despues vigila los cambios de cada raiz.
pub fn iniciar() {
    if ARMANDO.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let raices = raices_por_defecto();
        let viejo = match cargar_guardado() {
            Some((v, cuando)) => {
                if let Ok(mut ix) = indice().write() {
                    ix.entradas = v;
                    ix.raices = raices.clone();
                    ix.listo = true;
                }
                cuando.elapsed().map(|d| d > VIGENCIA).unwrap_or(true)
            }
            None => true,
        };
        for r in &raices {
            vigilar(r.clone());
        }
        if viejo {
            rearmar(&raices);
        }
        ARMANDO.store(false, Ordering::Relaxed);
    });
}

fn rearmar(raices: &[PathBuf]) {
    let t0 = std::time::Instant::now();
    let mut v = Vec::with_capacity(200_000);
    for r in raices {
        recorrer(r, &mut v);
    }
    let n = v.len();
    if let Ok(mut ix) = indice().write() {
        ix.entradas = v;
        ix.raices = raices.to_vec();
        ix.listo = true;
        guardar(&ix);
    }
    crate::config::log(&format!("Explorador: indice armado con {n} elementos en {} ms", t0.elapsed().as_millis()));
}

/// Cantidad de elementos indexados (0 si todavia no esta).
pub fn tamano() -> usize {
    indice().read().map(|ix| ix.entradas.len()).unwrap_or(0)
}

pub fn armando() -> bool {
    ARMANDO.load(Ordering::Relaxed)
}

/// Rearma todo ahora (desde Configurar o el menu).
pub fn rearmar_ya() {
    if ARMANDO.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        rearmar(&raices_por_defecto());
        ARMANDO.store(false, Ordering::Relaxed);
    });
}

/// Guarda el indice si cambio (al cerrar la ventana).
pub fn guardar_si_cambio() {
    if CAMBIOS.swap(0, Ordering::Relaxed) > 0 {
        if let Ok(ix) = indice().read() {
            guardar(&ix);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Vigilar cambios
// ---------------------------------------------------------------------------------------------

fn aplicar_cambio(accion: u32, ruta: PathBuf) {
    // 1 agregado, 2 quitado, 3 modificado, 4 nombre viejo, 5 nombre nuevo.
    let Ok(mut ix) = indice().write() else { return };
    match accion {
        2 | 4 => {
            let s = ruta.display().to_string();
            let prefijo = format!("{s}\\");
            ix.entradas.retain(|e| e.ruta != s && !e.ruta.starts_with(&prefijo));
        }
        1 | 5 => {
            let Ok(md) = std::fs::metadata(&ruta) else { return };
            let s = ruta.display().to_string();
            if ix.entradas.iter().any(|e| e.ruta == s) {
                return;
            }
            ix.entradas.push(entrada(&ruta, md.is_dir()));
            // Una carpeta nueva (o movida desde afuera) trae su contenido.
            if md.is_dir() {
                let mut v = Vec::new();
                recorrer(&ruta, &mut v);
                ix.entradas.extend(v);
            }
        }
        _ => return,
    }
    CAMBIOS.fetch_add(1, Ordering::Relaxed);
}

fn vigilar(raiz: PathBuf) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::*;
    std::thread::spawn(move || unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(raiz.as_os_str()), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, HANDLE::default()) else {
            return;
        };
        let mut buf = vec![0u32; 16 * 1024];
        loop {
            let mut leidos = 0u32;
            let ok = ReadDirectoryChangesW(h, buf.as_mut_ptr() as *mut _, (buf.len() * 4) as u32, true, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME, Some(&mut leidos), None, None);
            if ok.is_err() {
                break;
            }
            if leidos == 0 {
                // Se desbordo el bufer: muchos cambios juntos. Se rearma esa raiz.
                let mut v = Vec::new();
                recorrer(&raiz, &mut v);
                if let Ok(mut ix) = indice().write() {
                    let pre = format!("{}\\", raiz.display());
                    ix.entradas.retain(|e| !e.ruta.starts_with(&pre));
                    ix.entradas.extend(v);
                }
                CAMBIOS.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let base = buf.as_ptr() as *const u8;
            let mut off = 0usize;
            loop {
                let info = &*(base.add(off) as *const FILE_NOTIFY_INFORMATION);
                let n = info.FileNameLength as usize / 2;
                let nombre = String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), n));
                let ruta = raiz.join(&nombre);
                let oculto = nombre.split('\\').any(|parte| parte.starts_with('.') || se_salta(parte));
                if !oculto {
                    aplicar_cambio(info.Action.0, ruta);
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                off += info.NextEntryOffset as usize;
            }
        }
        let _ = CloseHandle(h);
    });
}

// ---------------------------------------------------------------------------------------------
// Buscar
// ---------------------------------------------------------------------------------------------

/// ¿`a` y `b` difieren en a lo mas una letra (cambiada, sobrante, faltante o dos vecinas
/// intercambiadas)?
fn casi_igual(a: &[char], b: &[char]) -> bool {
    let (la, lb) = (a.len(), b.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let mut i = 0;
    while i < la.min(lb) && a[i] == b[i] {
        i += 1;
    }
    if i == la.min(lb) {
        return true;
    }
    if la == lb {
        // Cambiada o intercambiada con la siguiente.
        a[i + 1..] == b[i + 1..] || (i + 1 < la && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
    } else if la > lb {
        a[i + 1..] == b[i..]
    } else {
        a[i..] == b[i + 1..]
    }
}

/// ¿Algun pedazo de `nombre` es casi igual a `termino`?
fn contiene_casi(nombre: &[char], termino: &[char]) -> bool {
    let t = termino.len();
    if t < 4 {
        return false;
    }
    for largo in [t, t - 1, t + 1] {
        if largo > nombre.len() {
            continue;
        }
        for i in 0..=nombre.len() - largo {
            // Atajo: la primera o la ultima letra tiene que coincidir.
            if nombre[i] != termino[0] && nombre[i + largo - 1] != termino[t - 1] {
                continue;
            }
            if casi_igual(&nombre[i..i + largo], termino) {
                return true;
            }
        }
    }
    false
}

/// Puntaje de una coincidencia exacta: mas alto si es el nombre entero, si empieza igual o si
/// empieza en el borde de una palabra; las carpetas un poco arriba.
fn puntaje(clave: &str, terminos: &[String], dir: bool) -> Option<i32> {
    let mut p = 0;
    for t in terminos {
        let i = clave.find(t.as_str())?;
        p += if clave == t {
            100
        } else if i == 0 {
            60
        } else {
            let antes = clave[..i].chars().last().unwrap_or(' ');
            if !antes.is_alphanumeric() {
                40
            } else {
                10
            }
        };
    }
    // Los nombres cortos (mas parecidos a lo buscado) primero.
    p -= (clave.chars().count() as i32 / 8).min(20);
    if dir {
        p += 5;
    }
    Some(p)
}

/// Busca en el indice. Devuelve (ruta, es carpeta), lo mejor primero.
pub fn buscar(consulta: &str, max: usize) -> Vec<(PathBuf, bool)> {
    let terminos: Vec<String> = normalizar(consulta).split_whitespace().map(String::from).collect();
    if terminos.is_empty() {
        return Vec::new();
    }
    let Ok(ix) = indice().read() else { return Vec::new() };
    buscar_en(&ix.entradas, &terminos, max)
}

fn buscar_en(entradas: &[Entrada], terminos: &[String], max: usize) -> Vec<(PathBuf, bool)> {
    let mut hits: Vec<(i32, usize)> = entradas.iter().enumerate().filter_map(|(i, e)| puntaje(&e.clave, terminos, e.dir).map(|p| (p, i))).collect();
    // Pocos resultados: se toleran errores de tipeo (un error por palabra de 4 letras o mas).
    if hits.len() < 20 {
        let ya: HashSet<usize> = hits.iter().map(|h| h.1).collect();
        let tch: Vec<Vec<char>> = terminos.iter().map(|t| t.chars().collect()).collect();
        let mut extra: Vec<(i32, usize)> = entradas
            .iter()
            .enumerate()
            .filter(|(i, _)| !ya.contains(i))
            .filter_map(|(i, e)| {
                let nc: Vec<char> = e.clave.chars().collect();
                let ok = terminos.iter().zip(&tch).all(|(t, tc)| e.clave.contains(t.as_str()) || contiene_casi(&nc, tc));
                ok.then_some((-50 - (nc.len() as i32 / 8), i))
            })
            .take(500)
            .collect();
        hits.append(&mut extra);
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| entradas[a.1].clave.len().cmp(&entradas[b.1].clave.len())));
    let mut vistos = HashSet::new();
    hits.into_iter().filter(|(_, i)| vistos.insert(entradas[*i].ruta.to_lowercase())).take(max).map(|(_, i)| (PathBuf::from(&entradas[i].ruta), entradas[i].dir)).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn e(r: &str, dir: bool) -> Entrada {
        entrada(Path::new(r), dir)
    }

    #[test]
    fn tildes_y_palabras() {
        assert_eq!(normalizar("Canción ÑANDÚ"), "cancion nandu");
        let v = vec![e("C:\\m\\Canción de cuna.mp3", false), e("C:\\m\\Informe anual 2026.docx", false), e("C:\\m\\anual", true), e("C:\\m\\otra cosa.txt", false)];
        let r = buscar_en(&v, &["cancion".into()], 10);
        assert_eq!(r[0].0, PathBuf::from("C:\\m\\Canción de cuna.mp3"));
        // Varias palabras, cualquier orden.
        let r = buscar_en(&v, &["2026".into(), "informe".into()], 10);
        assert_eq!(r.len(), 1);
        // El nombre exacto (carpeta "anual") gana.
        let r = buscar_en(&v, &["anual".into()], 10);
        assert_eq!(r[0].0, PathBuf::from("C:\\m\\anual"));
    }

    #[test]
    fn errores_de_tipeo() {
        let v = vec![e("C:\\d\\presupuesto.xlsx", false), e("C:\\d\\vacaciones", true)];
        assert_eq!(buscar_en(&v, &["presupeusto".into()], 10).len(), 1);
        assert_eq!(buscar_en(&v, &["vacacione".into()], 10).len(), 1);
        assert_eq!(buscar_en(&v, &["vacasiones".into()], 10).len(), 1);
        assert!(buscar_en(&v, &["zzzz".into()], 10).is_empty());
        assert!(casi_igual(&"abcd".chars().collect::<Vec<_>>(), &"abdc".chars().collect::<Vec<_>>()));
        assert!(!casi_igual(&"abcd".chars().collect::<Vec<_>>(), &"badc".chars().collect::<Vec<_>>()));
    }
}

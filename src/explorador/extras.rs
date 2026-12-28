//! Pestanas de la ultima vez, nubes instaladas, la columna «Detalles», comprobar copias, comparar los
//! dos paneles y ordenar una carpeta.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

use serde::{Deserialize, Serialize};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::*;
use crate::i18n::{fmt, tr};

// ---------------------------------------------------------------------------------------------
// Pestanas de la ultima vez
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
struct Sesion {
    /// (carpeta, fijada)
    pestanas: Vec<(PathBuf, bool)>,
    activa: usize,
}

fn archivo_sesion() -> PathBuf {
    crate::config::carpeta().join("archivos-pestanas.json")
}

/// Al cerrar la ventana. Las que quedaron abiertas en otra ventana no se pisan entre si: vale la ultima.
pub(super) fn guardar_sesion() {
    if selector().is_some() {
        return;
    }
    let Some(s) = con(|e| Sesion { pestanas: e.pestanas.iter().map(|p| (p.ruta().to_path_buf(), p.fija)).collect(), activa: e.activa }) else { return };
    // La ultima se cerro con su X: no hay nada que recordar.
    if s.pestanas.is_empty() {
        return;
    }
    if let Ok(t) = serde_json::to_vec_pretty(&s) {
        let _ = crate::config::escribir_entero(&archivo_sesion(), &t);
    }
}

/// (carpetas y si van fijas, cual estaba a la vista). Sin las que ya no existen.
pub(super) fn sesion() -> Option<(Vec<(PathBuf, bool)>, usize)> {
    let s: Sesion = serde_json::from_slice(&std::fs::read(archivo_sesion()).ok()?).ok()?;
    let sirve = |p: &Path| vistas::es_virtual(p) || es_red(p) || p.is_dir();
    let activa = s.pestanas.iter().take(s.activa).filter(|p| sirve(&p.0)).count();
    let v: Vec<(PathBuf, bool)> = s.pestanas.into_iter().filter(|p| sirve(&p.0)).take(40).collect();
    (!v.is_empty()).then(|| (v.clone(), activa.min(v.len() - 1)))
}

/// Fija o suelta una pestana. Las fijas van primero, chicas, y no se cierran por accidente.
pub(super) fn fijar(i: usize) {
    con(|e| {
        if i >= e.pestanas.len() {
            return;
        }
        let id = e.pestanas[e.activa].id;
        let mut p = e.pestanas.remove(i);
        p.fija = !p.fija;
        let n = e.pestanas.iter().filter(|p| p.fija).count();
        e.pestanas.insert(n, p);
        e.activa = e.pestanas.iter().position(|p| p.id == id).unwrap_or(0);
    });
    pintar();
}

// ---------------------------------------------------------------------------------------------
// Nubes
// ---------------------------------------------------------------------------------------------

/// Las carpetas de OneDrive, Google Drive, Dropbox y las demas que se anotan en Windows como nube.
pub(super) fn nubes() -> Vec<Lugar> {
    use windows::Win32::System::Registry::*;
    const RAIZ: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SyncRootManager";
    let mut v: Vec<Lugar> = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(RAIZ), 0, KEY_READ, &mut k).is_err() {
            return v;
        }
        for i in 0..64 {
            let (mut b, mut n) = ([0u16; 256], 256u32);
            if RegEnumKeyExW(k, i, PWSTR(b.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None).is_err() {
                break;
            }
            let id = String::from_utf16_lossy(&b[..n as usize]);
            let mut u = HKEY::default();
            if RegOpenKeyExW(k, &HSTRING::from(format!("{id}\\UserSyncRoots")), 0, KEY_READ, &mut u).is_err() {
                continue;
            }
            for j in 0..8 {
                let (mut nb, mut nn, mut d, mut dn) = ([0u16; 256], 256u32, [0u16; 1024], 2048u32);
                if RegEnumValueW(u, j, PWSTR(nb.as_mut_ptr()), &mut nn, None, None, Some(d.as_mut_ptr() as *mut u8), Some(&mut dn)).is_err() {
                    break;
                }
                let r = PathBuf::from(String::from_utf16_lossy(&d[..dn as usize / 2]).trim_end_matches('\0'));
                // Solo las de esta cuenta: las otras no se pueden leer.
                if r.is_dir() && std::fs::read_dir(&r).is_ok() && !v.iter().any(|l| l.ruta == r) {
                    v.push(Lugar { nombre: datos::nombre_de(&r), ruta: r, detalle: "nube".into(), uso: None, bytes: None });
                }
            }
            let _ = RegCloseKey(u);
        }
        let _ = RegCloseKey(k);
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Columna «Detalles»: medidas de una foto, duracion y artista de una cancion, paginas de un documento
// ---------------------------------------------------------------------------------------------

struct Cola {
    espera: VecDeque<PathBuf>,
    listos: HashMap<PathBuf, String, HashOs>,
    hwnd: isize,
    anda: bool,
}
static COLA: Mutex<Cola> = Mutex::new(Cola { espera: VecDeque::new(), listos: HashMap::with_hasher(HashOs), hwnd: 0, anda: false });
static HAY: Condvar = Condvar::new();

/// `RandomState` no se puede crear en un static.
#[derive(Clone, Copy, Default)]
struct HashOs;
impl std::hash::BuildHasher for HashOs {
    type Hasher = std::hash::DefaultHasher;
    fn build_hasher(&self) -> Self::Hasher {
        std::hash::DefaultHasher::new()
    }
}

const FOTOS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "avif", "tif", "tiff", "jxl", "dng", "cr2", "nef", "arw"];
const SUENA: &[&str] = &["mp3", "flac", "m4a", "wav", "wma", "ogg", "opus", "aac"];
const VIDEOS: &[&str] = &["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v"];
const HOJAS: &[&str] = &["pdf", "docx", "doc", "pptx", "ppt", "xlsx"];

/// El detalle de un archivo si ya se sabe; si no, lo pide y se avisa al tenerlo.
pub(super) fn detalle(hwnd: HWND, it: &Item) -> Option<String> {
    let e = it.ext.as_str();
    if it.dir || ![FOTOS, SUENA, VIDEOS, HOJAS].iter().any(|l| l.contains(&e)) || dentro::adentro(&it.ruta) {
        return None;
    }
    let mut c = COLA.lock().ok()?;
    if let Some(t) = c.listos.get(&it.ruta) {
        return Some(t.clone());
    }
    c.hwnd = hwnd.0 as isize;
    if !c.espera.contains(&it.ruta) {
        // Lo ultimo que se ve va primero; lo que quedo atras se olvida.
        c.espera.push_front(it.ruta.clone());
        c.espera.truncate(300);
        if !std::mem::replace(&mut c.anda, true) {
            std::thread::spawn(obrero);
        }
        HAY.notify_one();
    }
    None
}

fn obrero() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    loop {
        let Ok(mut c) = COLA.lock() else { return };
        while c.espera.is_empty() {
            c = match HAY.wait(c) {
                Ok(c) => c,
                Err(_) => return,
            };
        }
        let Some(r) = c.espera.pop_front() else { continue };
        drop(c);
        let t = propiedades(&r).unwrap_or_default();
        let Ok(mut c) = COLA.lock() else { return };
        if c.listos.len() > 20_000 {
            c.listos.clear();
        }
        c.listos.insert(r, t);
        // Se repinta por tandas.
        if c.espera.is_empty() || c.listos.len() % 12 == 0 {
            unsafe {
                let _ = PostMessageW(HWND(c.hwnd as *mut _), ops::WM_OP_AVANCE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn propiedades(r: &Path) -> Option<String> {
    let ext = r.extension()?.to_string_lossy().to_lowercase();
    unsafe {
        let it: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(r.as_os_str()), None).ok()?;
        let leer = |n: &str| -> Option<String> {
            let mut k = Default::default();
            windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName(&HSTRING::from(n), &mut k).ok()?;
            let s = it.GetString(&k).ok()?;
            let t = s.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(s.0 as *const _));
            t.map(|t| t.replace(['\u{200E}', '\u{202A}', '\u{202C}'], "")).filter(|t| !t.trim().is_empty())
        };
        let numero = |n: &str| leer(n).and_then(|t| t.trim().parse::<u64>().ok()).filter(|n| *n > 0);
        // La duracion viene en unidades de 100 nanosegundos.
        let dura = || {
            numero("System.Media.Duration").map(|d| {
                let s = d / 10_000_000;
                if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
            })
        };
        let e = ext.as_str();
        let v: Vec<String> = if FOTOS.contains(&e) {
            vec![numero("System.Image.HorizontalSize").zip(numero("System.Image.VerticalSize")).map(|(w, h)| format!("{w} × {h}"))]
        } else if SUENA.contains(&e) {
            vec![dura(), leer("System.Music.Artist")]
        } else if VIDEOS.contains(&e) {
            vec![dura(), numero("System.Video.FrameWidth").zip(numero("System.Video.FrameHeight")).map(|(w, h)| format!("{w} × {h}"))]
        } else {
            vec![numero("System.Document.PageCount").map(|n| fmt("{} páginas", &[&n])), leer("System.Author")]
        }
        .into_iter()
        .flatten()
        .collect();
        Some(v.join(" · "))
    }
}

/// Al volver a leer una carpeta, lo suyo se averigua de nuevo.
pub(super) fn olvidar_detalles(dir: &Path) {
    if let Ok(mut c) = COLA.lock() {
        c.listos.retain(|r, _| r.parent() != Some(dir));
    }
}

// ---------------------------------------------------------------------------------------------
// Comprobar una copia
// ---------------------------------------------------------------------------------------------

/// Compara byte a byte lo copiado con el original. Ok: cuantos archivos. Err: el primero distinto.
pub(super) fn comprobar(origen: &[PathBuf], destino: &Path) -> Result<usize, String> {
    fn igual(a: &Path, b: &Path) -> std::io::Result<bool> {
        let (mut fa, mut fb) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
        if fa.metadata()?.len() != fb.metadata()?.len() {
            return Ok(false);
        }
        let (mut x, mut y) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
        loop {
            let n = fa.read(&mut x)?;
            if n == 0 {
                return Ok(true);
            }
            fb.read_exact(&mut y[..n])?;
            if x[..n] != y[..n] {
                return Ok(false);
            }
        }
    }
    fn mirar(a: &Path, b: &Path, n: &mut usize) -> Result<(), String> {
        if a.is_dir() {
            for e in std::fs::read_dir(a).map_err(|e| e.to_string())?.flatten() {
                mirar(&e.path(), &b.join(e.file_name()), n)?;
            }
            return Ok(());
        }
        *n += 1;
        if igual(a, b).unwrap_or(false) { Ok(()) } else { Err(datos::nombre_de(b)) }
    }
    let mut n = 0;
    for o in origen {
        mirar(o, &destino.join(o.file_name().unwrap_or_default()), &mut n)?;
    }
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Comparar los dos paneles
// ---------------------------------------------------------------------------------------------

/// De cada lado, los que faltan en el otro o estan mas nuevos aqui; y cuantos son distintos en ambos.
fn diferencias(a: &[Item], b: &[Item]) -> (Vec<usize>, Vec<usize>, usize) {
    let mapa = |v: &[Item]| v.iter().enumerate().map(|(i, x)| (x.nombre.to_lowercase(), i)).collect::<HashMap<_, _>>();
    let (ma, mb) = (mapa(a), mapa(b));
    let mut distintos = 0;
    let mut va = Vec::new();
    let mut vb: Vec<usize> = b.iter().enumerate().filter(|(_, x)| !ma.contains_key(&x.nombre.to_lowercase())).map(|x| x.0).collect();
    for (i, x) in a.iter().enumerate() {
        let Some(&j) = mb.get(&x.nombre.to_lowercase()) else {
            va.push(i);
            continue;
        };
        let y = &b[j];
        // Las carpetas solo se comparan por su nombre. Los pendrive guardan la hora de a dos segundos.
        if x.dir && y.dir {
            continue;
        }
        let dif = match (x.fecha, y.fecha) {
            (Some(p), Some(q)) => p.duration_since(q).map(|d| d.as_secs() as i64).unwrap_or_else(|e| -(e.duration().as_secs() as i64)),
            _ => 0,
        };
        if x.dir != y.dir || x.tam != y.tam || dif.abs() > 2 {
            distintos += 1;
            match dif {
                d if d > 2 => va.push(i),
                d if d < -2 => vb.push(j),
                _ => {
                    va.push(i);
                    vb.push(j);
                }
            }
        }
    }
    vb.sort();
    (va, vb, distintos)
}

/// Marca en cada panel lo que le falta al otro (o esta mas nuevo): queda listo para copiarlo.
pub(super) fn comparar() {
    let r = con(|e| {
        let d = e.derecha.as_ref()?;
        let (va, vb, dis) = diferencias(&e.pestanas[e.activa].items, &d.items);
        let r = (va.len(), vb.len(), dis);
        let i = e.activa;
        e.pestanas[i].sel = va.into_iter().collect();
        if let Some(d) = e.derecha.as_mut() {
            d.sel = vb.into_iter().collect();
        }
        Some(r)
    })
    .flatten();
    match r {
        None => avisar(tr("Abre el doble panel para comparar dos carpetas."), false),
        Some((0, 0, _)) => avisar(tr("Las dos carpetas tienen lo mismo."), false),
        Some((a, b, d)) => avisar(fmt("Marcados: {} a la izquierda y {} a la derecha ({} distintos). Shift+F5 los copia al otro lado.", &[&a, &b, &d]), false),
    }
}

// ---------------------------------------------------------------------------------------------
// Ordenar una carpeta
// ---------------------------------------------------------------------------------------------

/// A que subcarpeta va cada archivo.
fn destino_de(it: &Item, por_mes: bool) -> Option<String> {
    if it.dir || it.oculto || it.sistema {
        return None;
    }
    if por_mes {
        // "dd-mm-aaaa hh:mm"
        let f = datos::fecha(it.fecha);
        return Some(format!("{}-{}", f.get(6..10)?, f.get(3..5)?));
    }
    let e = it.ext.as_str();
    let es = |l: &[&str]| l.contains(&e);
    Some(
        tr(if es(FOTOS) || es(&["svg", "psd", "ico"]) {
            "Imágenes"
        } else if es(VIDEOS) {
            "Videos"
        } else if es(SUENA) {
            "Música"
        } else if es(HOJAS) || es(&["txt", "md", "rtf", "odt", "ods", "odp", "xls", "csv", "epub"]) {
            "Documentos"
        } else if es(&["zip", "7z", "rar", "gz", "tar", "zst", "iso"]) {
            "Comprimidos"
        } else if es(&["exe", "msi", "msix", "appx", "bat", "cmd"]) {
            "Programas"
        } else {
            "Otros"
        })
        .to_string(),
    )
}

/// Mueve los archivos sueltos de la carpeta a subcarpetas, por tipo o por mes. Se deshace con Ctrl+Z.
pub(super) fn ordenar(por_mes: bool) {
    let Some((h, dir, plan)) = con(|e| {
        let p = e.pest_ref();
        let dir = p.ruta().to_path_buf();
        let plan: Vec<(PathBuf, PathBuf)> = p.items.iter().filter_map(|i| Some((i.ruta.clone(), dir.join(destino_de(i, por_mes)?).join(&i.nombre)))).collect();
        (e.hwnd, dir, plan)
    }) else {
        return;
    };
    if vistas::es_virtual(&dir) || dentro::mirando(&dir) || plan.is_empty() {
        return avisar(tr("Aquí no hay archivos sueltos para ordenar."), false);
    }
    let mut cuenta: std::collections::BTreeMap<String, usize> = Default::default();
    plan.iter().filter_map(|p| p.1.parent()).for_each(|d| *cuenta.entry(datos::nombre_de(d)).or_default() += 1);
    let lista = cuenta.iter().take(14).map(|(n, k)| format!("•  {n}: {k}")).collect::<Vec<_>>().join("\n") + if cuenta.len() > 14 { "\n…" } else { "" };
    let t = fmt("Se moverán {} archivos de «{}» a estas carpetas:\n\n{}\n\nLas carpetas que ya hay no se tocan, y se deshace con Ctrl+Z. ¿Ordenar?", &[&plan.len(), &datos::nombre_de(&dir), &lista]);
    if unsafe { MessageBoxW(h, &HSTRING::from(t), crate::i18n::w("Vantel Archivos"), MB_OKCANCEL | MB_ICONQUESTION) } != IDOK {
        return;
    }
    let (hechos, saltados) = mover(&plan);
    if !hechos.is_empty() {
        historial::anotar(historial::Accion::Mover(hechos.clone()));
    }
    cargar_visibles(false);
    if saltados == 0 {
        avisar(fmt("{} archivos ordenados", &[&hechos.len()]), false);
    } else {
        avisar(fmt("{} ordenados; {} quedaron donde estaban (ya había uno igual o estaban en uso)", &[&hechos.len(), &saltados]), true);
    }
}

/// Nunca reemplaza: si ya hay uno con ese nombre, se queda donde estaba.
fn mover(plan: &[(PathBuf, PathBuf)]) -> (Vec<(PathBuf, PathBuf)>, usize) {
    let mut hechos = Vec::new();
    for (a, b) in plan {
        let ok = !b.exists() && b.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::rename(a, b).is_ok();
        if ok {
            hechos.push((a.clone(), b.clone()));
        }
    }
    let n = plan.len() - hechos.len();
    (hechos, n)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn carpeta(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vantel-extras-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn comprueba_lo_copiado() {
        let d = carpeta("copia");
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::write(a.join("sub").join("x"), vec![7u8; 3 << 20]).unwrap();
        std::fs::write(a.join("y"), "hola").unwrap();
        std::fs::create_dir_all(b.join("a").join("sub")).unwrap();
        std::fs::copy(a.join("sub").join("x"), b.join("a").join("sub").join("x")).unwrap();
        std::fs::copy(a.join("y"), b.join("a").join("y")).unwrap();
        assert_eq!(comprobar(&[a.clone()], &b), Ok(2));
        // Un solo byte cambiado, con el mismo tamano.
        let mut v = vec![7u8; 3 << 20];
        v[2_500_000] = 8;
        std::fs::write(b.join("a").join("sub").join("x"), v).unwrap();
        assert_eq!(comprobar(&[a.clone()], &b), Err("x".into()));
        std::fs::remove_file(b.join("a").join("sub").join("x")).unwrap();
        assert!(comprobar(&[a], &b).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn compara_dos_carpetas() {
        let t = SystemTime::now();
        let it = |n: &str, tam: u64, hace: u64| Item { nombre: n.into(), ruta: n.into(), dir: n == "dir", tam, fecha: Some(t - Duration::from_secs(hace)), oculto: false, sistema: false, ext: String::new() };
        let a = [it("solo-a", 1, 0), it("igual", 5, 100), it("nuevo-a", 5, 0), it("nuevo-b", 5, 900), it("dir", 0, 0), it("raro", 5, 50)];
        let b = [it("IGUAL", 5, 101), it("nuevo-a", 4, 900), it("nuevo-b", 6, 0), it("solo-b", 1, 0), it("dir", 0, 999), it("raro", 6, 50)];
        assert_eq!(diferencias(&a, &b), (vec![0, 2, 5], vec![2, 3, 5], 3));
        assert_eq!(diferencias(&a, &a), (vec![], vec![], 0));
    }

    #[test]
    fn ordena_sin_pisar_nada() {
        crate::i18n::fijar("es");
        let d = carpeta("ordenar");
        for n in ["a.jpg", "b.PDF", "c.xyz", "d.mp3"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        std::fs::create_dir_all(d.join("Documentos")).unwrap();
        std::fs::write(d.join("Documentos").join("b.PDF"), "el que ya estaba").unwrap();
        let v = datos::leer(&d).unwrap();
        let plan: Vec<_> = v.iter().filter_map(|i| Some((i.ruta.clone(), d.join(destino_de(i, false)?).join(&i.nombre)))).collect();
        assert_eq!(plan.len(), 4);
        let (h, n) = mover(&plan);
        assert_eq!((h.len(), n), (3, 1));
        assert_eq!(std::fs::read_to_string(d.join("Documentos").join("b.PDF")).unwrap(), "el que ya estaba");
        assert!(d.join("b.PDF").exists() && d.join("Imágenes").join("a.jpg").exists() && d.join("Música").join("d.mp3").exists() && d.join("Otros").join("c.xyz").exists());
        let mes = destino_de(&v[1], true).unwrap();
        assert!(mes.len() == 7 && mes.as_bytes()[4] == b'-', "{mes}");
        std::fs::remove_dir_all(d).unwrap();
    }
}

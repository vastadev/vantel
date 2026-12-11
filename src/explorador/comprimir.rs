//! Comprimir en ZIP y extraer archivos comprimidos, en un hilo aparte con avance en la barra
//! de estado (nunca traba la ventana).
//!
//! - ZIP: con la libreria `zip` (Rust puro, Deflate). Al extraer se respeta que ningun archivo
//!   salga de la carpeta de destino (protege del "zip slip") y se conservan las fechas.
//! - 7z, RAR, tar, tar.gz, tar.bz2, tar.xz, cab, iso: con el `tar.exe` que trae Windows 10/11
//!   (libarchive), siempre desde System32 con su ruta completa.
//! - Se extrae en una carpeta nueva con el nombre del archivo, salvo que el comprimido tenga una
//!   sola carpeta adentro: entonces sale esa carpeta directo (sin carpetas dobles).

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Mensaje al terminar (wparam = 1 si hubo error). El texto del resultado queda en `resultado()`.
pub const WM_ZIP: u32 = WM_APP + 43;

/// Extensiones que se saben extraer.
const OTROS: &[&str] = &["7z", "rar", "tar", "tgz", "gz", "bz2", "xz", "txz", "tbz2", "cab", "iso", "lzh", "lha", "arj", "cpio", "xar"];

static OCUPADO: AtomicBool = AtomicBool::new(false);
static CANCELAR: AtomicBool = AtomicBool::new(false);
static HECHO: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

fn resultado_ref() -> &'static Mutex<Option<(String, Option<PathBuf>)>> {
    static R: std::sync::OnceLock<Mutex<Option<(String, Option<PathBuf>)>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

/// Mensaje del ultimo trabajo terminado y lo que hay que marcar en la lista.
pub fn resultado() -> Option<(String, Option<PathBuf>)> {
    resultado_ref().lock().ok().and_then(|mut g| g.take())
}

/// Avance del trabajo en curso (0..1), o None si no hay ninguno.
pub fn avance() -> Option<f32> {
    if !OCUPADO.load(Ordering::Relaxed) {
        return None;
    }
    let t = TOTAL.load(Ordering::Relaxed).max(1);
    Some((HECHO.load(Ordering::Relaxed) as f32 / t as f32).min(1.0))
}

pub fn cancelar() {
    CANCELAR.store(true, Ordering::Relaxed);
}

pub fn se_puede_extraer(ruta: &Path) -> bool {
    let n = ruta.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ruta.is_dir() {
        return false;
    }
    n.ends_with(".zip") || OTROS.iter().any(|e| n.ends_with(&format!(".{e}")))
}

/// Nombre libre: "x.zip", "x (2).zip", ...
pub fn libre(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let con_ext = |s: &str| if ext.is_empty() { s.to_string() } else { format!("{s}.{ext}") };
    let mut p = dir.join(con_ext(base));
    let mut k = 2;
    while p.exists() {
        p = dir.join(con_ext(&format!("{base} ({k})")));
        k += 1;
    }
    p
}

fn terminar(hwnd: isize, texto: String, marcar: Option<PathBuf>, error: bool) {
    if let Ok(mut g) = resultado_ref().lock() {
        *g = Some((texto, marcar));
    }
    OCUPADO.store(false, Ordering::Relaxed);
    unsafe {
        let _ = PostMessageW(HWND(hwnd as *mut _), WM_ZIP, WPARAM(error as usize), LPARAM(0));
    }
}

fn empezar() -> bool {
    if OCUPADO.swap(true, Ordering::Relaxed) {
        return false;
    }
    CANCELAR.store(false, Ordering::Relaxed);
    HECHO.store(0, Ordering::Relaxed);
    TOTAL.store(0, Ordering::Relaxed);
    true
}

// ---------------------------------------------------------------------------------------------
// Comprimir
// ---------------------------------------------------------------------------------------------

/// Todos los archivos y carpetas bajo `rutas`, con su nombre dentro del ZIP.
fn recorrer(rutas: &[PathBuf]) -> Vec<(PathBuf, String, bool, u64)> {
    let mut out = Vec::new();
    fn rec(p: &Path, nombre: String, out: &mut Vec<(PathBuf, String, bool, u64)>) {
        let Ok(m) = std::fs::symlink_metadata(p) else { return };
        if m.file_type().is_symlink() {
            return;
        }
        if m.is_dir() {
            out.push((p.to_path_buf(), format!("{nombre}/"), true, 0));
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut hijos: Vec<_> = rd.flatten().collect();
                hijos.sort_by_key(|h| h.file_name());
                for h in hijos {
                    rec(&h.path(), format!("{nombre}/{}", h.file_name().to_string_lossy()), out);
                }
            }
        } else {
            out.push((p.to_path_buf(), nombre, false, m.len()));
        }
    }
    for r in rutas {
        let n = r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        rec(r, n, &mut out);
    }
    out
}

fn fecha_zip(p: &Path) -> Option<zip::DateTime> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
    let d = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    let ft100 = d.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ft100 as u32, dwHighDateTime: (ft100 >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut u).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &u, &mut l).ok()?;
    }
    zip::DateTime::from_date_and_time(l.wYear, l.wMonth as u8, l.wDay as u8, l.wHour as u8, l.wMinute as u8, l.wSecond as u8).ok()
}

/// Formatos para comprimir.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Formato {
    Zip,
    SieteZ,
    Tar,
    TarGz,
    TarXz,
}

impl Formato {
    pub const TODOS: [Formato; 5] = [Formato::Zip, Formato::SieteZ, Formato::Tar, Formato::TarGz, Formato::TarXz];
    pub fn ext(self) -> &'static str {
        match self {
            Formato::Zip => "zip",
            Formato::SieteZ => "7z",
            Formato::Tar => "tar",
            Formato::TarGz => "tar.gz",
            Formato::TarXz => "tar.xz",
        }
    }
    /// Solo ZIP se puede cifrar (AES-256); tar.exe no cifra.
    pub fn admite_clave(self) -> bool {
        self == Formato::Zip
    }
    /// TAR solo empaqueta: no tiene nivel.
    pub fn admite_nivel(self) -> bool {
        self != Formato::Tar
    }
}

/// Avance del trabajo en curso: (hecho, total). total = 0 si no se sabe.
pub fn progreso() -> (u64, u64) {
    (HECHO.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed))
}

/// Comprime con todas las opciones (lo usa el dialogo de compresion, en su propio proceso).
/// `nivel` va de 0 (sin compresion) a 9 (maxima).
pub fn crear(destino: &Path, rutas: &[PathBuf], formato: Formato, nivel: u32, clave: Option<&str>) -> io::Result<usize> {
    CANCELAR.store(false, Ordering::Relaxed);
    HECHO.store(0, Ordering::Relaxed);
    TOTAL.store(0, Ordering::Relaxed);
    let r = match formato {
        Formato::Zip => crear_zip_con(destino, rutas, nivel.min(9), clave.filter(|c| !c.is_empty())),
        _ => crear_con_tar(destino, rutas, formato, nivel.min(9)),
    };
    if r.is_err() {
        let _ = std::fs::remove_file(destino);
    }
    r
}

/// 7z y tar con el tar.exe de Windows (libarchive), desde la carpeta comun de los elementos.
fn crear_con_tar(destino: &Path, rutas: &[PathBuf], formato: Formato, nivel: u32) -> io::Result<usize> {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let tar = sys.join("System32").join("tar.exe");
    if !tar.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, crate::i18n::tr("Este Windows no trae tar.exe para este formato.")));
    }
    let Some(base) = rutas.first().and_then(|r| r.parent()) else { return Ok(0) };
    let lista = recorrer(rutas);
    TOTAL.store(0, Ordering::Relaxed);
    let mut c = std::process::Command::new(tar);
    c.arg("-c").arg("-f").arg(destino);
    match formato {
        Formato::SieteZ => {
            c.arg("--format").arg("7zip");
            let metodo = if nivel == 0 { "store" } else { "lzma2" };
            c.arg("--options").arg(format!("7zip:compression={metodo},7zip:compression-level={nivel}"));
        }
        Formato::TarGz => {
            c.arg("--format").arg("pax").arg("-z").arg("--options").arg(format!("gzip:compression-level={}", nivel.max(1)));
        }
        Formato::TarXz => {
            c.arg("--format").arg("pax").arg("-J").arg("--options").arg(format!("xz:compression-level={nivel}"));
        }
        _ => {
            c.arg("--format").arg("pax");
        }
    }
    c.arg("-C").arg(base);
    for r in rutas {
        if let Some(n) = r.file_name() {
            c.arg(n);
        }
    }
    let mut hijo = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).creation_flags(0x0800_0000).spawn()?;
    // Se espera mirando si se pidio cancelar.
    loop {
        if let Some(st) = hijo.try_wait()? {
            if !st.success() {
                let mut e = String::new();
                if let Some(mut er) = hijo.stderr.take() {
                    let _ = er.read_to_string(&mut e);
                }
                return Err(io::Error::other(e.lines().last().unwrap_or("tar").to_string()));
            }
            break;
        }
        if CANCELAR.load(Ordering::Relaxed) {
            let _ = hijo.kill();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(lista.iter().filter(|x| !x.2).count())
}

fn crear_zip(destino: &Path, rutas: &[PathBuf]) -> io::Result<usize> {
    crear_zip_con(destino, rutas, 6, None)
}

fn crear_zip_con(destino: &Path, rutas: &[PathBuf], nivel: u32, clave: Option<&str>) -> io::Result<usize> {
    let lista = recorrer(rutas);
    TOTAL.store(lista.iter().map(|x| x.3).sum::<u64>().max(1), Ordering::Relaxed);
    let f = File::create(destino)?;
    let mut z = zip::ZipWriter::new(BufWriter::new(f));
    let mut n = 0;
    let mut buf = vec![0u8; 256 * 1024];
    for (ruta, nombre, es_dir, _) in &lista {
        if CANCELAR.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
        }
        let metodo = if nivel == 0 { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        let mut op = zip::write::SimpleFileOptions::default().compression_method(metodo).compression_level(if nivel == 0 { None } else { Some(nivel as i64) }).large_file(true);
        if let Some(t) = fecha_zip(ruta) {
            op = op.last_modified_time(t);
        }
        if let (Some(c), false) = (clave, *es_dir) {
            op = op.with_aes_encryption(zip::AesMode::Aes256, c);
        }
        if *es_dir {
            z.add_directory(nombre.trim_end_matches('/'), op).map_err(io::Error::other)?;
            continue;
        }
        // Lo que ya viene comprimido (fotos, videos, otros zip) se guarda sin recomprimir: mas rapido.
        let ext = ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ["jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mkv", "mov", "avi", "mp3", "aac", "ogg", "flac", "zip", "7z", "rar", "gz", "xz", "bz2", "docx", "xlsx", "pptx"].contains(&ext.as_str()) {
            op = op.compression_method(zip::CompressionMethod::Stored).compression_level(None);
        }
        z.start_file(nombre.as_str(), op).map_err(io::Error::other)?;
        let mut r = BufReader::new(File::open(ruta)?);
        loop {
            if CANCELAR.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
            }
            let k = r.read(&mut buf)?;
            if k == 0 {
                break;
            }
            z.write_all(&buf[..k])?;
            HECHO.fetch_add(k as u64, Ordering::Relaxed);
        }
        n += 1;
    }
    z.finish().map_err(io::Error::other)?.flush()?;
    Ok(n)
}

/// Comprime `rutas` en un ZIP dentro de `dir`. El nombre sale del elemento (si es uno) o de la carpeta.
pub fn comprimir(hwnd: HWND, rutas: Vec<PathBuf>, dir: PathBuf) -> bool {
    if rutas.is_empty() || !empezar() {
        return false;
    }
    let base = if rutas.len() == 1 {
        let r = &rutas[0];
        if r.is_dir() { r.file_name() } else { r.file_stem() }.map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Archivo".into())
    } else {
        dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Archivo".into())
    };
    let destino = libre(&dir, &base, "zip");
    let h = hwnd.0 as isize;
    std::thread::spawn(move || match crear_zip(&destino, &rutas) {
        Ok(n) => {
            let nombre = destino.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            terminar(h, crate::i18n::fmt("Comprimido en «{}» ({} archivos)", &[&nombre, &n]), Some(destino), false);
        }
        Err(e) => {
            let _ = std::fs::remove_file(&destino);
            let cancelado = e.kind() == io::ErrorKind::Interrupted;
            crate::config::log(&format!("Explorador: comprimir con error: {e}"));
            terminar(h, if cancelado { crate::i18n::tr("Compresión cancelada.").into() } else { crate::i18n::fmt("No se pudo comprimir: {}", &[&e]) }, None, !cancelado);
        }
    });
    true
}

// ---------------------------------------------------------------------------------------------
// Extraer
// ---------------------------------------------------------------------------------------------

fn extraer_zip(archivo: &Path, destino: &Path) -> io::Result<usize> {
    let mut z = zip::ZipArchive::new(BufReader::new(File::open(archivo)?)).map_err(io::Error::other)?;
    let total: u64 = (0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|f| f.size())).sum();
    TOTAL.store(total.max(1), Ordering::Relaxed);
    let mut n = 0;
    let mut buf = vec![0u8; 256 * 1024];
    for i in 0..z.len() {
        if CANCELAR.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
        }
        let mut f = z.by_index(i).map_err(|e| match e {
            zip::result::ZipError::UnsupportedArchive(m) if m.contains("assword") => io::Error::other(crate::i18n::tr("Este ZIP tiene contraseña y Vantel todavía no extrae ZIP cifrados.")),
            e => io::Error::other(e),
        })?;
        // enclosed_name rechaza rutas absolutas y "..": nada sale de la carpeta de destino.
        let Some(rel) = f.enclosed_name() else { continue };
        let salida = destino.join(rel);
        if f.is_dir() {
            std::fs::create_dir_all(&salida)?;
            continue;
        }
        if let Some(p) = salida.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut w = BufWriter::new(File::create(&salida)?);
        loop {
            let k = f.read(&mut buf)?;
            if k == 0 {
                break;
            }
            w.write_all(&buf[..k])?;
            HECHO.fetch_add(k as u64, Ordering::Relaxed);
        }
        w.flush()?;
        drop(w);
        // Conserva la fecha de modificacion del comprimido.
        if let Some(t) = f.last_modified() {
            if let Ok(fecha) = time_a_systemtime(t) {
                if let Ok(arch) = File::options().write(true).open(&salida) {
                    let _ = arch.set_modified(fecha);
                }
            }
        }
        n += 1;
    }
    Ok(n)
}

fn time_a_systemtime(t: zip::DateTime) -> Result<std::time::SystemTime, ()> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let local = SYSTEMTIME { wYear: t.year(), wMonth: t.month() as u16, wDay: t.day() as u16, wHour: t.hour() as u16, wMinute: t.minute() as u16, wSecond: t.second() as u16, ..Default::default() };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).map_err(|_| ())?;
        SystemTimeToFileTime(&utc, &mut ft).map_err(|_| ())?;
    }
    let v = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64).checked_sub(116_444_736_000_000_000).ok_or(())?;
    Ok(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(v * 100))
}

fn extraer_con_tar(archivo: &Path, destino: &Path) -> io::Result<usize> {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let tar = sys.join("System32").join("tar.exe");
    if !tar.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, crate::i18n::tr("Este Windows no trae tar.exe para extraer este formato.")));
    }
    TOTAL.store(1, Ordering::Relaxed);
    // CREATE_NO_WINDOW: sin consola que aparezca y desaparezca.
    let salida = std::process::Command::new(tar).arg("-xf").arg(archivo).arg("-C").arg(destino).creation_flags(0x0800_0000).output()?;
    HECHO.store(1, Ordering::Relaxed);
    if !salida.status.success() {
        let e = String::from_utf8_lossy(&salida.stderr).lines().last().unwrap_or("").to_string();
        return Err(io::Error::other(e));
    }
    Ok(std::fs::read_dir(destino).map(|r| r.count()).unwrap_or(0))
}

/// Extrae `archivo` junto a el, en una carpeta con su nombre.
pub fn extraer(hwnd: HWND, archivo: PathBuf) -> bool {
    if !empezar() {
        return false;
    }
    let dir = archivo.parent().map(Path::to_path_buf).unwrap_or_default();
    let nombre = archivo.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    // "fotos.tar.gz" -> "fotos"
    let mut base = nombre.clone();
    for _ in 0..2 {
        if let Some(i) = base.rfind('.') {
            let ext = base[i + 1..].to_lowercase();
            if ext == "zip" || OTROS.contains(&ext.as_str()) {
                base.truncate(i);
            }
        }
    }
    if base.is_empty() {
        base = "Extraído".into();
    }
    let destino = libre(&dir, &base, "");
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let r = std::fs::create_dir_all(&destino).and_then(|_| if nombre.to_lowercase().ends_with(".zip") { extraer_zip(&archivo, &destino) } else { extraer_con_tar(&archivo, &destino) });
        match r {
            Ok(_) => {
                // Si quedo una sola carpeta adentro, se sube un nivel (sin carpeta doble).
                let final_ = aplanar(&destino, &dir);
                let n = final_.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                terminar(h, crate::i18n::fmt("Extraído en «{}»", &[&n]), Some(final_), false);
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&destino);
                let cancelado = e.kind() == io::ErrorKind::Interrupted;
                crate::config::log(&format!("Explorador: extraer con error: {e}"));
                terminar(h, if cancelado { crate::i18n::tr("Extracción cancelada.").into() } else { crate::i18n::fmt("No se pudo extraer: {}", &[&e]) }, None, !cancelado);
            }
        }
    });
    true
}

/// Si `destino` tiene una sola carpeta adentro y su nombre esta libre al lado, la sube un nivel.
fn aplanar(destino: &Path, dir: &Path) -> PathBuf {
    let hijos: Vec<_> = std::fs::read_dir(destino).map(|r| r.flatten().collect()).unwrap_or_default();
    if hijos.len() != 1 || !hijos[0].path().is_dir() {
        return destino.to_path_buf();
    }
    let interior = hijos[0].path();
    let nombre = interior.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    let afuera = dir.join(&nombre);
    if afuera.exists() && afuera != destino {
        return destino.to_path_buf();
    }
    // Primero a un nombre temporal (la carpeta de adentro puede llamarse igual que destino).
    let tmp = dir.join(format!(".vantel-extrayendo-{}", std::process::id()));
    if std::fs::rename(&interior, &tmp).is_err() {
        return destino.to_path_buf();
    }
    let _ = std::fs::remove_dir(destino);
    if std::fs::rename(&tmp, &afuera).is_ok() {
        afuera
    } else {
        let _ = std::fs::rename(&tmp, destino.join(&nombre));
        destino.to_path_buf()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn comprimir_y_extraer() {
        let raiz = std::env::temp_dir().join(format!("vantel-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let datos = raiz.join("datos");
        std::fs::create_dir_all(datos.join("sub")).unwrap();
        std::fs::write(datos.join("a.txt"), "hola ñandú".repeat(1000)).unwrap();
        std::fs::write(datos.join("sub").join("b.bin"), [1u8, 2, 3]).unwrap();
        let zip = raiz.join("datos.zip");
        assert_eq!(crear_zip(&zip, &[datos.clone()]).unwrap(), 2);
        let fuera = raiz.join("salida");
        std::fs::create_dir_all(&fuera).unwrap();
        assert_eq!(extraer_zip(&zip, &fuera).unwrap(), 2);
        assert_eq!(std::fs::read_to_string(fuera.join("datos").join("a.txt")).unwrap(), "hola ñandú".repeat(1000));
        assert_eq!(std::fs::read(fuera.join("datos").join("sub").join("b.bin")).unwrap(), vec![1, 2, 3]);
        // Una sola carpeta adentro: se sube un nivel.
        let final_ = aplanar(&fuera, &raiz);
        // "datos" ya existe al lado (es el original), asi que no se sube.
        assert_eq!(final_, fuera);
        std::fs::remove_dir_all(&datos).unwrap();
        assert_eq!(aplanar(&fuera, &raiz), raiz.join("datos"));
        assert!(raiz.join("datos").join("a.txt").exists() && !fuera.exists());
        assert_eq!(libre(&raiz, "datos", "zip"), raiz.join("datos (2).zip"));
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn zip_con_clave_y_tar() {
        let raiz = std::env::temp_dir().join(format!("vantel-zip2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let datos = raiz.join("datos");
        std::fs::create_dir_all(&datos).unwrap();
        std::fs::write(datos.join("a.txt"), "secreto ".repeat(500)).unwrap();
        let z = raiz.join("c.zip");
        assert_eq!(crear(&z, &[datos.clone()], Formato::Zip, 9, Some("clave1")).unwrap(), 1);
        let mut ar = zip::ZipArchive::new(File::open(&z).unwrap()).unwrap();
        let i = (0..ar.len()).find(|i| ar.name_for_index(*i).map(|n| n.ends_with("a.txt")).unwrap_or(false)).unwrap();
        assert!(ar.by_index(i).is_err());
        let mut s = String::new();
        ar.by_index_decrypt(i, b"clave1").unwrap().read_to_string(&mut s).unwrap();
        assert_eq!(s, "secreto ".repeat(500));
        // 7z y tar.gz con el tar.exe de Windows (si esta).
        let tar = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default().join("System32").join("tar.exe");
        if tar.exists() {
            for f in [Formato::SieteZ, Formato::TarGz] {
                let d = raiz.join(format!("c.{}", f.ext()));
                crear(&d, &[datos.clone()], f, 5, None).unwrap();
                assert!(std::fs::metadata(&d).unwrap().len() > 0, "{f:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }
}

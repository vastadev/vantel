//! Los avisos de Windows que mantienen al dia el indice del buscador (ReadDirectoryChangesW).
//!
//! Un solo hilo dormido para todas las carpetas: despierta cuando algo se crea, se borra o cambia de
//! nombre, junta lo que llega en medio segundo y lo anota de una vez. No se vigilan Windows, los
//! programas ni AppData: ahi cambian archivos todo el tiempo y el buscador no los muestra.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED};

/// Carpetas que se vigilan como mucho (cada una ocupa 32 KB).
const MAX: usize = 200;
/// Windows no acepta mas de 64 KB en carpetas de red; con 32 KB caben unos 300 cambios juntos.
const BUF: usize = 32 * 1024 / 4;
/// Si una carpeta nueva trae mas que esto, no se anota de a uno: se recorre todo de nuevo mas tarde.
const MUCHOS: usize = 50_000;

struct Vigilada {
    h: HANDLE,
    ruta: PathBuf,
    /// Tambien lo que hay dentro de sus carpetas.
    hondo: bool,
    ov: OVERLAPPED,
    buf: Vec<u32>,
}

/// Arranca el hilo (una sola vez).
pub fn iniciar() {
    static UNA: AtomicBool = AtomicBool::new(false);
    if !UNA.swap(true, Ordering::SeqCst) {
        let _ = std::thread::Builder::new().name("indice".into()).stack_size(256 * 1024).spawn(|| unsafe { hilo() });
    }
}

/// Que vigilar: (carpeta, con todo lo de adentro). De una raiz con carpetas que se saltan (el disco de
/// Windows, el perfil) se vigila cada carpeta util por separado y la raiz sola.
fn carpetas() -> Vec<(PathBuf, bool)> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let perfil = std::env::var("USERPROFILE").map(PathBuf::from).ok();
    let sistema = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase();
    let mut v = Vec::new();
    if let Some(p) = &perfil {
        separar(p, None, &mut v);
    }
    let mascara = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        let raiz = format!("{}:\\", (b'A' + i as u8) as char);
        // 3 = disco fijo
        if mascara & (1 << i) == 0 || unsafe { GetDriveTypeW(&HSTRING::from(raiz.as_str())) } != 3 {
            continue;
        }
        if raiz.to_lowercase().starts_with(&sistema) {
            separar(Path::new(&raiz), perfil.as_deref().and_then(Path::parent), &mut v);
        } else {
            v.push((PathBuf::from(raiz), true));
        }
    }
    v.truncate(MAX);
    v
}

fn separar(raiz: &Path, sin: Option<&Path>, v: &mut Vec<(PathBuf, bool)>) {
    v.push((raiz.to_path_buf(), false));
    for e in std::fs::read_dir(raiz).into_iter().flatten().flatten() {
        if util(&e.path()) && sin != Some(e.path().as_path()) && e.file_type().is_ok_and(|t| t.is_dir()) {
            v.push((e.path(), true));
        }
    }
}

/// Lo que el indice tambien muestra: sin carpetas ocultas, del sistema ni de las que se saltan.
fn util(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    !p.file_name().is_some_and(|n| super::saltar(&n.to_string_lossy())) && !std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x406 != 0)
}

unsafe fn agregar(puerto: HANDLE, todas: &mut HashMap<usize, Box<Vigilada>>, clave: usize, ruta: PathBuf, hondo: bool) {
    let Ok(h) = CreateFileW(&HSTRING::from(ruta.as_os_str()), FILE_LIST_DIRECTORY.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, HANDLE::default()) else { return };
    if CreateIoCompletionPort(h, puerto, clave, 1).is_err() {
        let _ = CloseHandle(h);
        return;
    }
    let mut x = Box::new(Vigilada { h, ruta, hondo, ov: OVERLAPPED::default(), buf: vec![0u32; BUF] });
    if pedir(&mut x) {
        todas.insert(clave, x);
    } else {
        let _ = CloseHandle(h);
    }
}

/// Pide el siguiente aviso. El buffer y `ov` son de la caja: no se mueven mientras Windows los usa.
unsafe fn pedir(x: &mut Vigilada) -> bool {
    x.ov = OVERLAPPED::default();
    ReadDirectoryChangesW(x.h, x.buf.as_mut_ptr() as *mut _, (x.buf.len() * 4) as u32, x.hondo, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME, None, Some(&mut x.ov), None).is_ok()
}

unsafe fn hilo() {
    let Ok(puerto) = CreateIoCompletionPort(windows::Win32::Foundation::INVALID_HANDLE_VALUE, None, 0, 1) else { return };
    let mut todas: HashMap<usize, Box<Vigilada>> = HashMap::new();
    let mut sigue = 1usize;
    for (ruta, hondo) in carpetas() {
        agregar(puerto, &mut todas, sigue, ruta, hondo);
        sigue += 1;
    }
    // Lo ultimo que se supo de cada ruta, en el orden en que llego.
    let mut orden: Vec<(PathBuf, bool)> = Vec::new();
    let mut desde: Option<Instant> = None;
    loop {
        let espera = desde.map_or(u32::MAX, |t| 500u32.saturating_sub(t.elapsed().as_millis() as u32));
        let (mut n, mut clave, mut ov) = (0u32, 0usize, std::ptr::null_mut::<OVERLAPPED>());
        let r = GetQueuedCompletionStatus(puerto, &mut n, &mut clave, &mut ov, espera);
        if ov.is_null() {
            // Paso el medio segundo sin nada mas (o Windows cerro el puerto).
            if desde.take().is_some() {
                let (cambios, nuevas) = resolver(std::mem::take(&mut orden));
                super::anotar(cambios);
                for p in nuevas {
                    // Carpeta nueva en una raiz que se vigila sola: desde ahora tambien lo de adentro.
                    if todas.len() < MAX && todas.values().any(|x| !x.hondo && p.parent() == Some(x.ruta.as_path())) {
                        agregar(puerto, &mut todas, sigue, p, true);
                        sigue += 1;
                    }
                }
            } else if r.is_err() {
                return;
            }
            continue;
        }
        let Some(x) = todas.get_mut(&clave) else { continue };
        if r.is_err() {
            // La carpeta se borro o se saco el disco.
            let _ = CloseHandle(x.h);
            todas.remove(&clave);
            continue;
        }
        if n == 0 {
            super::PERDIDOS.store(true, Ordering::SeqCst);
        } else {
            leer(x, n as usize, &mut orden);
            desde.get_or_insert_with(Instant::now);
        }
        if orden.len() > MUCHOS {
            super::PERDIDOS.store(true, Ordering::SeqCst);
            orden.clear();
        }
        if !pedir(x) {
            let _ = CloseHandle(x.h);
            todas.remove(&clave);
        }
        // Con cambios sin parar (descomprimir algo grande) igual se anota cada medio segundo.
        if desde.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
            desde = None;
            super::anotar(resolver(std::mem::take(&mut orden)).0);
        }
    }
}

unsafe fn leer(x: &Vigilada, bytes: usize, orden: &mut Vec<(PathBuf, bool)>) {
    let base = x.buf.as_ptr() as *const u8;
    let mut off = 0usize;
    while off + 12 <= bytes {
        let info = &*(base.add(off) as *const FILE_NOTIFY_INFORMATION);
        let largo = (info.FileNameLength as usize / 2).min((bytes - off - 12) / 2);
        let nombre = String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), largo));
        // 1 agregado, 2 quitado, 4 nombre de antes, 5 nombre nuevo.
        let esta = matches!(info.Action.0, 1 | 5);
        if (esta || matches!(info.Action.0, 2 | 4)) && !nombre.split('\\').any(super::saltar) {
            orden.push((x.ruta.join(&nombre), esta));
        }
        if info.NextEntryOffset == 0 {
            break;
        }
        off += info.NextEntryOffset as usize;
    }
}

/// Mira en el disco lo que quedo de cada cambio. Devuelve lo que hay que anotar y las carpetas nuevas.
fn resolver(orden: Vec<(PathBuf, bool)>) -> (Vec<(String, Option<bool>)>, Vec<PathBuf>) {
    let (mut v, mut nuevas) = (Vec::new(), Vec::new());
    for (p, esta) in orden {
        // Un temporal que aparecio y se fue en el mismo medio segundo solo se borra.
        let tipo = esta.then(|| std::fs::symlink_metadata(&p).ok().map(|m| m.is_dir())).flatten();
        if tipo.is_some() && !util(&p) {
            continue;
        }
        v.push((p.display().to_string(), tipo));
        if tipo == Some(true) {
            // Una carpeta movida desde afuera trae lo suyo, y de eso Windows no avisa.
            adentro(&p, &mut v);
            nuevas.push(p);
        }
    }
    (v, nuevas)
}

fn adentro(dir: &Path, v: &mut Vec<(String, Option<bool>)>) {
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if v.len() > MUCHOS {
                super::PERDIDOS.store(true, Ordering::SeqCst);
                return;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() || (t.is_dir() && !util(&e.path())) {
                continue;
            }
            v.push((e.path().display().to_string(), Some(t.is_dir())));
            if t.is_dir() {
                pila.push(e.path());
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un cambio de verdad en una carpeta de verdad: crear, renombrar y borrar.
    #[test]
    fn windows_avisa() {
        let dir = std::env::temp_dir().join(format!("vantel-vigia-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe {
            let puerto = CreateIoCompletionPort(windows::Win32::Foundation::INVALID_HANDLE_VALUE, None, 0, 1).unwrap();
            let mut todas = HashMap::new();
            agregar(puerto, &mut todas, 7, dir.clone(), true);
            std::fs::create_dir(dir.join("sub")).unwrap();
            std::fs::write(dir.join("sub").join("a.txt"), "x").unwrap();
            std::fs::rename(dir.join("sub").join("a.txt"), dir.join("sub").join("b.txt")).unwrap();
            let mut orden = Vec::new();
            let t = Instant::now();
            while !orden.contains(&(dir.join("sub").join("b.txt"), true)) {
                assert!(t.elapsed() < Duration::from_secs(10), "Windows no aviso: {orden:?}");
                let (mut n, mut clave, mut ov) = (0u32, 0usize, std::ptr::null_mut::<OVERLAPPED>());
                if GetQueuedCompletionStatus(puerto, &mut n, &mut clave, &mut ov, 1000).is_ok() {
                    let x = todas.get_mut(&clave).unwrap();
                    leer(x, n as usize, &mut orden);
                    assert!(pedir(x));
                }
            }
            assert!(orden.contains(&(dir.join("sub").join("a.txt"), false)));
            let (v, nuevas) = resolver(orden);
            let de = |n: &str| v.iter().rev().find(|x| x.0.ends_with(n)).map(|x| x.1);
            assert_eq!((de("sub"), de("a.txt"), de("b.txt")), (Some(Some(true)), Some(None), Some(Some(false))));
            assert_eq!(nuevas, [dir.join("sub")]);
            for x in todas.values() {
                let _ = CloseHandle(x.h);
            }
            let _ = CloseHandle(puerto);
            // Windows todavia puede escribir en los buffers al cancelar el ultimo pedido.
            std::mem::forget(todas);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nunca_appdata() {
        for (p, _) in carpetas() {
            // Por nombre completo: «C:\WindowsAzure» o «D:\Windows viejo» son carpetas como cualquier otra.
            for c in p.components() {
                let c = c.as_os_str().to_string_lossy().to_lowercase();
                assert!(!["appdata", "windows", "program files", "program files (x86)"].contains(&c.as_str()), "{}", p.display());
            }
        }
    }
}

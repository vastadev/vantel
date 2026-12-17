//! La Papelera de reciclaje dentro del explorador: verla, restaurar, borrar y vaciar.
//!
//! Windows guarda cada cosa borrada en `X:\$Recycle.Bin\<usuario>` como dos archivos: `$Rxxxx` (el
//! contenido) y `$Ixxxx` (de donde venia, cuando se borro y cuanto pesa). Aqui se leen los `$I`
//! directamente, que es inmediato incluso con miles de elementos. La ruta de cada elemento es la de
//! su `$R`, asi la vista previa y el tamano funcionan igual que en una carpeta.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use super::*;
use crate::i18n::tr;

/// De donde venia cada elemento (por la ruta de su `$R`).
static ORIGEN: Mutex<Option<HashMap<PathBuf, PathBuf>>> = Mutex::new(None);

/// La ruta es algo guardado en la Papelera.
pub fn adentro(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"))
}

/// El panel con el foco muestra la Papelera.
pub(super) fn mirando() -> bool {
    con(|e| vistas::es_papelera(e.pest_ref().ruta())).unwrap_or(false)
}

/// El icono del escritorio pasa a vacia o llena. No esta en las bibliotecas de enlace: se busca al usarla.
fn actualizar_icono() {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        if let Some(f) = LoadLibraryW(w!("shell32.dll")).ok().and_then(|l| GetProcAddress(l, s!("SHUpdateRecycleBinIcon"))) {
            let f: extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

struct Ficha {
    tam: u64,
    borrado: Option<SystemTime>,
    origen: PathBuf,
}

/// Ficha `$I`: version, tamano y fecha de borrado (8 bytes cada uno) y la ruta original en UTF-16.
/// La version 2 (Windows 10 y 11) trae antes el largo de la ruta; la 1 usa siempre 260 letras.
fn ficha(b: &[u8]) -> Option<Ficha> {
    let n = |i: usize| b.get(i..i + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap_or_default()));
    let desde = match n(0)? {
        1 => 24,
        2 => 28,
        _ => return None,
    };
    let letras: Vec<u16> = b.get(desde..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    if letras.is_empty() {
        return None;
    }
    // FILETIME: centesimas de microsegundo desde 1601; hasta 1970 hay 11 644 473 600 segundos.
    let ft = n(16)?;
    let borrado = Duration::new(ft / 10_000_000, (ft % 10_000_000) as u32 * 100).checked_sub(Duration::from_secs(11_644_473_600)).map(|d| SystemTime::UNIX_EPOCH + d);
    Some(Ficha { tam: n(8)?, borrado, origen: PathBuf::from(String::from_utf16_lossy(&letras)) })
}

pub fn leer() -> Result<Vec<Item>, String> {
    let mut v = Vec::new();
    let mut mapa = HashMap::new();
    for u in datos::unidades() {
        // Las carpetas de otros usuarios no se dejan abrir: se saltan solas.
        let Ok(usuarios) = std::fs::read_dir(u.ruta.join("$Recycle.Bin")) else { continue };
        for f in usuarios.flatten().filter_map(|d| std::fs::read_dir(d.path()).ok()).flatten().flatten() {
            let n = f.file_name().to_string_lossy().to_string();
            if !n.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("$I")) {
                continue;
            }
            let ruta = f.path().with_file_name(format!("$R{}", &n[2..]));
            let (Ok(md), Some(fi)) = (std::fs::metadata(&ruta), std::fs::read(f.path()).ok().and_then(|b| ficha(&b))) else { continue };
            let dir = md.is_dir();
            let ext = if dir { String::new() } else { fi.origen.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
            v.push(Item { nombre: datos::nombre_de(&fi.origen), ruta: ruta.clone(), dir, tam: fi.tam, fecha: fi.borrado, oculto: false, sistema: false, ext });
            mapa.insert(ruta, fi.origen);
        }
    }
    if let Ok(mut o) = ORIGEN.lock() {
        *o = Some(mapa);
    }
    if v.is_empty() {
        return Err(tr("La papelera está vacía.").into());
    }
    // Lo borrado hace menos, primero.
    v.sort_by(|a, b| b.fecha.cmp(&a.fecha));
    Ok(v)
}

fn origen(r: &Path) -> Option<PathBuf> {
    ORIGEN.lock().ok()?.as_ref()?.get(r).cloned()
}

/// La ficha `$I` de un `$R`.
fn ficha_de(r: &Path) -> Option<PathBuf> {
    let n = r.file_name()?.to_string_lossy().to_string();
    n.get(..2).filter(|p| p.eq_ignore_ascii_case("$R"))?;
    Some(r.with_file_name(format!("$I{}", &n[2..])))
}

/// Un nombre libre junto al original: «foto (2).jpg».
fn libre(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let base = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|i| p.with_file_name(format!("{base} ({i}){ext}"))).find(|c| !c.exists()).unwrap_or_else(|| p.to_path_buf())
}

fn restaurar_uno(r: &Path) -> std::io::Result<()> {
    let (Some(destino), Some(f)) = (origen(r), ficha_de(r)) else { return Err(std::io::ErrorKind::NotFound.into()) };
    if let Some(d) = destino.parent() {
        std::fs::create_dir_all(d)?;
    }
    // Nunca pisa lo que haya ahora en ese lugar.
    std::fs::rename(r, libre(&destino))?;
    std::fs::remove_file(f)
}

fn eliminar_uno(r: &Path) -> std::io::Result<()> {
    let Some(f) = ficha_de(r).filter(|_| adentro(r)) else { return Err(std::io::ErrorKind::InvalidInput.into()) };
    if std::fs::symlink_metadata(r)?.is_dir() {
        std::fs::remove_dir_all(r)?;
    } else {
        // Los archivos de solo lectura no se dejan borrar.
        if let Ok(mut p) = std::fs::metadata(r).map(|m| m.permissions()) {
            if p.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                let _ = std::fs::set_permissions(r, p);
            }
        }
        std::fs::remove_file(r)?;
    }
    std::fs::remove_file(f)
}

/// Corre en otro hilo y recarga la lista al terminar.
fn hacer(hwnd: HWND, lista: Vec<PathBuf>, f: fn(&Path) -> std::io::Result<()>) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let mut fallo = false;
        for r in &lista {
            if let Err(e) = f(r) {
                crate::config::log(&format!("Papelera: {e}"));
                fallo = true;
            }
        }
        unsafe {
            actualizar_icono();
            let _ = PostMessageW(HWND(h as *mut _), ops::WM_OP_LISTA, WPARAM(fallo as usize), LPARAM(0));
        }
    });
}

fn confirmar(hwnd: HWND, texto: &str) -> bool {
    unsafe { MessageBoxW(hwnd, &HSTRING::from(texto), crate::i18n::w("Vantel Archivos"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES }
}

pub(super) fn restaurar() {
    let (hwnd, _, sel) = seleccion_actual();
    if !sel.is_empty() {
        hacer(hwnd, sel, restaurar_uno);
    }
}

pub(super) fn eliminar() {
    let (hwnd, _, sel) = seleccion_actual();
    let que = match sel.as_slice() {
        [] => return,
        [uno] => format!("«{}»", origen(uno).map(|o| datos::nombre_de(&o)).unwrap_or_default()),
        v => crate::i18n::fmt("{} elementos", &[&v.len()]),
    };
    if confirmar(hwnd, &crate::i18n::fmt("¿Eliminar {} PARA SIEMPRE?\n\nNo pasa por la papelera y no se puede recuperar.", &[&que])) {
        hacer(hwnd, sel, eliminar_uno);
    }
}

fn todos() -> Vec<PathBuf> {
    con(|e| e.pest_ref().items.iter().map(|i| i.ruta.clone()).collect()).unwrap_or_default()
}

fn vaciar() {
    let (hwnd, _, _) = seleccion_actual();
    if !confirmar(hwnd, tr("¿Vaciar la papelera?\n\nTodo lo que hay en ella se borra para siempre y no se puede recuperar.")) {
        return;
    }
    let h = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOSOUND};
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let r = SHEmptyRecycleBinW(HWND(h as *mut _), PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOSOUND);
        let _ = PostMessageW(HWND(h as *mut _), ops::WM_OP_LISTA, WPARAM(r.is_err() as usize), LPARAM(0));
    });
}

pub(super) fn menu(x: i32, y: i32, sobre_item: bool) {
    let (hwnd, _, sel) = seleccion_actual();
    let hay = !todos().is_empty();
    let de = sel.first().filter(|_| sel.len() == 1).and_then(|r| origen(r)).and_then(|o| o.parent().map(Path::to_path_buf));
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, si: bool| {
            let _ = AppendMenuW(m, if si { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(t));
        };
        if sobre_item {
            item(1, tr("Restaurar"), true);
            if let Some(d) = &de {
                item(2, &crate::i18n::fmt("Ir a donde estaba: {}", &[&d.display()]), d.is_dir());
            }
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            item(3, tr("Eliminar permanentemente\tShift+Supr"), true);
        } else {
            item(4, tr("Restaurar todo"), hay);
            item(5, tr("Vaciar la papelera"), hay);
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            item(6, tr("Seleccionar todo\tCtrl+A"), hay);
            item(7, tr("Actualizar"), true);
        }
        let r = crate::menu::seguir(m, x, y, hwnd, &[]);
        let _ = DestroyMenu(m);
        r as usize
    };
    match id {
        1 => restaurar(),
        2 => {
            if let Some(d) = de {
                ir(d);
            }
        }
        3 => eliminar(),
        4 => hacer(hwnd, todos(), restaurar_uno),
        5 => vaciar(),
        6 => seleccionar_todo(),
        7 => cargar_actual(true),
        _ => {}
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn bytes(version: u64, ruta: &str) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(version.to_le_bytes());
        b.extend(1234u64.to_le_bytes());
        b.extend(((11_644_473_600u64 + 100) * 10_000_000).to_le_bytes());
        let w: Vec<u16> = ruta.encode_utf16().chain([0]).collect();
        if version == 2 {
            b.extend((w.len() as u32).to_le_bytes());
        }
        b.extend(w.iter().flat_map(|c| c.to_le_bytes()));
        b
    }

    #[test]
    fn fichas() {
        for v in [1, 2] {
            let f = ficha(&bytes(v, "C:\\Año\\foto.jpg")).unwrap();
            assert_eq!(f.tam, 1234);
            assert_eq!(f.origen, PathBuf::from("C:\\Año\\foto.jpg"));
            assert_eq!(f.borrado, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(100)));
        }
        assert!(ficha(&[0; 10]).is_none());
        assert!(ficha(&bytes(7, "C:\\x")).is_none());
    }

    #[test]
    fn solo_borra_de_la_papelera() {
        assert!(eliminar_uno(Path::new("C:\\Users\\$Rnada.txt")).is_err());
        assert!(adentro(Path::new("C:\\$RECYCLE.BIN\\S-1-5-21\\$RABC.txt")));
        assert!(!adentro(Path::new("C:\\Users\\recycle.bin.txt")));
    }

    #[test]
    fn restaurar_no_pisa() {
        let d = std::env::temp_dir().join(format!("vantel-papelera-{}", std::process::id())).join("$Recycle.Bin");
        std::fs::create_dir_all(&d).unwrap();
        let (r, i, o) = (d.join("$RAB.txt"), d.join("$IAB.txt"), d.parent().unwrap().join("nota.txt"));
        std::fs::write(&r, "borrada").unwrap();
        std::fs::write(&i, "").unwrap();
        std::fs::write(&o, "actual").unwrap();
        ORIGEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(r.clone(), o.clone());
        restaurar_uno(&r).unwrap();
        assert_eq!(std::fs::read_to_string(&o).unwrap(), "actual");
        assert_eq!(std::fs::read_to_string(o.with_file_name("nota (2).txt")).unwrap(), "borrada");
        assert!(!r.exists() && !i.exists());
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}

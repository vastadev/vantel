//! Datos del explorador: leer carpetas (en un hilo aparte), unidades, carpetas conocidas,
//! orden, formato de tamanos y fechas, e iconos del sistema con cache.

use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

/// Un archivo o carpeta de la lista.
#[derive(Clone, Debug)]
pub struct Item {
    pub nombre: String,
    pub ruta: PathBuf,
    pub dir: bool,
    pub tam: u64,
    pub fecha: Option<SystemTime>,
    pub oculto: bool,
    pub sistema: bool,
    /// Extension en minusculas, sin punto ("" si no tiene o es carpeta).
    pub ext: String,
}

impl Item {
    /// "Carpeta de archivos", "Documento PDF", etc. (el texto lo da Windows y se guarda en cache).
    pub fn tipo(&self) -> String {
        if self.dir {
            return crate::i18n::tr("Carpeta de archivos").into();
        }
        tipo_de(&self.ext)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Columna {
    Nombre,
    Fecha,
    Tipo,
    Tam,
}

/// Un elemento suelto a partir de su ruta (para las vistas que juntan cosas de varias carpetas).
pub fn item_de(ruta: &Path) -> Option<Item> {
    let md = std::fs::metadata(ruta).ok()?;
    let at = md.file_attributes();
    let dir = md.is_dir();
    let nombre = nombre_de(ruta);
    let ext = if dir { String::new() } else { ruta.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
    Some(Item {
        ruta: ruta.to_path_buf(),
        dir,
        tam: if dir { 0 } else { md.len() },
        fecha: md.modified().ok(),
        oculto: at & FILE_ATTRIBUTE_HIDDEN.0 != 0,
        sistema: at & FILE_ATTRIBUTE_SYSTEM.0 != 0,
        ext,
        nombre,
    })
}

/// Lee una carpeta. Devuelve el error con un texto claro si no se puede.
pub fn leer(dir: &Path) -> Result<Vec<Item>, String> {
    if super::dentro::mirando(dir) {
        return super::dentro::leer(dir);
    }
    let rd = std::fs::read_dir(dir).map_err(|e| error_claro(&e))?;
    let mut v = Vec::new();
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let at = md.file_attributes();
        let dir = md.is_dir();
        let nombre = e.file_name().to_string_lossy().to_string();
        let ext = if dir { String::new() } else { Path::new(&nombre).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
        v.push(Item {
            ruta: e.path(),
            dir,
            tam: if dir { 0 } else { md.len() },
            fecha: md.modified().ok(),
            oculto: at & FILE_ATTRIBUTE_HIDDEN.0 != 0,
            sistema: at & FILE_ATTRIBUTE_SYSTEM.0 != 0,
            ext,
            nombre,
        });
    }
    Ok(v)
}

pub fn error_claro(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => crate::i18n::tr("La carpeta ya no existe.").into(),
        PermissionDenied => crate::i18n::tr("No tienes permiso para abrir esta carpeta.").into(),
        _ => match e.raw_os_error() {
            Some(21) => crate::i18n::tr("La unidad no está lista (¿falta el disco?).").into(),
            Some(53) | Some(67) | Some(1231) => crate::i18n::tr("No se puede llegar a esa ubicación de red.").into(),
            _ => e.to_string(),
        },
    }
}

/// Ordena: carpetas primero (si se pide) y luego por la columna elegida, con orden natural en nombres.
pub fn ordenar(v: &mut [Item], col: Columna, asc: bool, carpetas_primero: bool) {
    v.sort_by(|a, b| {
        if carpetas_primero && a.dir != b.dir {
            return b.dir.cmp(&a.dir);
        }
        let o = match col {
            Columna::Nombre => natural(&a.nombre, &b.nombre),
            Columna::Fecha => a.fecha.cmp(&b.fecha).then_with(|| natural(&a.nombre, &b.nombre)),
            Columna::Tipo => a.ext.cmp(&b.ext).then_with(|| natural(&a.nombre, &b.nombre)),
            Columna::Tam => a.tam.cmp(&b.tam).then_with(|| natural(&a.nombre, &b.nombre)),
        };
        if asc {
            o
        } else {
            o.reverse()
        }
    });
}

/// Orden "natural" como el de Windows: "foto2" antes que "foto10", sin importar mayusculas.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (ha, hb) = (HSTRING::from(a), HSTRING::from(b));
    let r = unsafe { StrCmpLogicalW(PCWSTR(ha.as_ptr()), PCWSTR(hb.as_ptr())) };
    r.cmp(&0)
}

pub fn tamano(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v < 10.0 {
        format!("{} {}", crate::i18n::decimal(v, 1), U[i])
    } else {
        format!("{v:.0} {}", U[i])
    }
}

/// Fecha local corta "dd-mm-aaaa hh:mm".
pub fn fecha(t: Option<SystemTime>) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Some(t) = t else { return String::new() };
    let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) else { return String::new() };
    let ft100 = d.as_nanos() / 100 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ft100 as u32, dwHighDateTime: (ft100 >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            return String::new();
        }
    }
    format!("{:02}-{:02}-{} {:02}:{:02}", loc.wDay, loc.wMonth, loc.wYear, loc.wHour, loc.wMinute)
}

/// Los nombres de los tipos los da Windows en su idioma. Con Vantel en otro se arman aqui («JPG file»).
pub fn tipos_propios() -> bool {
    crate::i18n::codigo() != crate::i18n::detectar_windows()
}

pub fn tipo_de(ext: &str) -> String {
    if tipos_propios() {
        return if ext.is_empty() { crate::i18n::tr("Archivo").into() } else { crate::i18n::fmt("Archivo {}", &[&ext.to_uppercase()]) };
    }
    thread_local! {
        static T: std::cell::RefCell<HashMap<String, String>> = std::cell::RefCell::new(HashMap::new());
    }
    if let Some(t) = T.with(|t| t.borrow().get(ext).cloned()) {
        return t;
    }
    let nombre = HSTRING::from(format!("x.{ext}"));
    let mut info = SHFILEINFOW::default();
    let ok = unsafe { SHGetFileInfoW(PCWSTR(nombre.as_ptr()), FILE_ATTRIBUTE_NORMAL, Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES) };
    let t = if ok != 0 {
        let n = info.szTypeName.iter().position(|c| *c == 0).unwrap_or(0);
        String::from_utf16_lossy(&info.szTypeName[..n])
    } else {
        String::new()
    };
    let t = if t.is_empty() { format!("{} {}", crate::i18n::tr("Archivo"), ext.to_uppercase()) } else { t };
    T.with(|m| m.borrow_mut().insert(ext.to_string(), t.clone()));
    t
}

/// Clave de cache del icono: por extension para archivos comunes y por ruta para los que tienen
/// icono propio (programas, accesos directos, iconos), las carpetas y las unidades.
/// Un lugar del panel lateral.
#[derive(Clone, Debug)]
pub struct Lugar {
    pub nombre: String,
    pub ruta: PathBuf,
    /// Clase del lugar para elegir su icono ("Descargas", "sistema", "red", "nube"...).
    pub detalle: String,
    /// 0..1 de espacio usado (solo unidades).
    pub uso: Option<f32>,
    /// (libres, total) en bytes (solo unidades).
    pub bytes: Option<(u64, u64)>,
}

/// Carpetas conocidas del usuario (Escritorio, Descargas, Documentos, Imagenes, Musica, Videos).
pub fn carpetas_usuario() -> Vec<Lugar> {
    let lista: [(&str, windows::core::GUID); 6] = [
        ("Escritorio", FOLDERID_Desktop),
        ("Descargas", FOLDERID_Downloads),
        ("Documentos", FOLDERID_Documents),
        ("Imágenes", FOLDERID_Pictures),
        ("Música", FOLDERID_Music),
        ("Videos", FOLDERID_Videos),
    ];
    let mut v = Vec::new();
    for (n, id) in lista {
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG(0), None) {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                if !s.is_empty() {
                    v.push(Lugar { nombre: crate::i18n::tr(n).into(), ruta: PathBuf::from(s), detalle: n.to_string(), uso: None, bytes: None });
                }
            }
        }
    }
    v
}

/// Unidades montadas con su nombre y espacio libre.
pub fn unidades() -> Vec<Lugar> {
    let mut v = Vec::new();
    let mascara = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mascara & (1 << i) == 0 {
            continue;
        }
        let letra = (b'A' + i as u8) as char;
        let raiz = format!("{letra}:\\");
        let h = HSTRING::from(raiz.as_str());
        let tipo = unsafe { GetDriveTypeW(PCWSTR(h.as_ptr())) };
        let mut etiqueta = [0u16; 128];
        let _ = unsafe { GetVolumeInformationW(PCWSTR(h.as_ptr()), Some(&mut etiqueta), None, None, None, None) };
        let n = etiqueta.iter().position(|c| *c == 0).unwrap_or(0);
        let mut nombre = String::from_utf16_lossy(&etiqueta[..n]);
        if nombre.is_empty() {
            nombre = match tipo {
                2 => crate::i18n::tr("Unidad extraíble").into(),
                4 => crate::i18n::tr("Unidad de red").into(),
                5 => crate::i18n::tr("Unidad de CD").into(),
                _ => crate::i18n::tr("Disco local").into(),
            };
        }
        let (mut libre, mut total) = (0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(h.as_ptr()), None, Some(&mut total), Some(&mut libre)).is_ok() };
        let uso = if ok && total > 0 { Some(1.0 - libre as f32 / total as f32) } else { None };
        // Clase de unidad (elige el icono del panel lateral).
        let windows_aqui = std::env::var("SystemDrive").map(|s| s.eq_ignore_ascii_case(&format!("{letra}:"))).unwrap_or(letra == 'C');
        let nl = nombre.to_lowercase();
        let detalle = if nl.contains("drive") || nl.contains("onedrive") || nl.contains("dropbox") || nl.contains("icloud") || nl.contains("mega") {
            "nube"
        } else {
            match tipo {
                2 => "quitable",
                4 => "red",
                5 => "cd",
                _ if windows_aqui => "sistema",
                _ => "disco",
            }
        }
        .to_string();
        v.push(Lugar { nombre: format!("{nombre} ({letra}:)"), ruta: PathBuf::from(raiz), detalle, uso, bytes: ok.then_some((libre, total)) });
    }
    v
}

/// Carpeta del usuario (para empezar si no se pide otra).
pub fn inicio() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// Nombre que se muestra para una ruta (la raiz de una unidad muestra "C:").
pub fn nombre_de(p: &Path) -> String {
    if let Some(n) = super::vistas::nombre(p) {
        return n;
    }
    match p.file_name() {
        Some(n) => n.to_string_lossy().to_string(),
        None => p.to_string_lossy().trim_end_matches('\\').to_string(),
    }
}

/// Partes de la ruta para la barra por segmentos: (texto, ruta hasta ahi).
pub fn segmentos(p: &Path) -> Vec<(String, PathBuf)> {
    if super::vistas::es_virtual(p) {
        return vec![(nombre_de(p), p.to_path_buf())];
    }
    let mut v: Vec<(String, PathBuf)> = p.ancestors().map(|a| (nombre_de(a), a.to_path_buf())).filter(|(n, _)| !n.is_empty()).collect();
    v.reverse();
    v
}

/// Lee una cadena de texto UTF-16 de Windows liberando su memoria.
#[allow(dead_code)]
pub fn pwstr(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Tamano total de una carpeta (para calcular a pedido, en un hilo aparte).
pub fn tamano_carpeta(dir: &Path, cancelar: &std::sync::atomic::AtomicBool) -> u64 {
    let mut total = 0u64;
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        if cancelar.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            // Los enlaces de carpeta (junctions) no se siguen para no contar dos veces.
            if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                continue;
            }
            if md.is_dir() {
                pila.push(e.path());
            } else {
                total += md.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn tamanos() {
        assert_eq!(tamano(512), "512 B");
        assert_eq!(tamano(1536), "1.5 KB");
        assert_eq!(tamano(50 * 1024 * 1024), "50 MB");
    }

    #[test]
    fn orden_natural() {
        assert_eq!(natural("foto2", "foto10"), std::cmp::Ordering::Less);
        assert_eq!(natural("A", "a"), std::cmp::Ordering::Equal);
    }

    #[test]
    fn partes_de_ruta() {
        let s = segmentos(Path::new("C:\\Users\\x"));
        assert_eq!(s.len(), 3);
        assert_eq!(s[2].0, "x");
    }
}

/// Miniatura del shell (fotos y videos se ven en pequeno; lo demas, su icono grande), recortada
/// a su dibujo. Devuelve el mapa y el recuadro util dentro de el.
pub fn miniatura(dc: &ID2D1DeviceContext, ruta: &Path, tam: i32) -> Option<(ID2D1Bitmap1, windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F)> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::System::Com::IBindCtx;
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta.as_os_str()), None::<&IBindCtx>).ok()?;
        let hbm = f.GetImage(SIZE { cx: tam, cy: tam }, SIIGBF(SIIGBF_RESIZETOFIT.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let r = crate::render::bitmap_hbitmap_ajustado(dc, hbm);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(hbm);
        r
    }
}

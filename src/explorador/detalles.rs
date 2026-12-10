//! Panel de detalles (a la derecha): vista previa, datos del archivo o carpeta y el hash.
//!
//! La informacion se arma una vez por elemento (al cambiar lo seleccionado), no en cada cuadro.
//! El hash (MD5, SHA-1 y SHA-256 a la vez, en una sola lectura) se calcula en otro hilo con la
//! criptografia de Windows (BCrypt).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::datos::{self, Item};
use super::{ancho_detalles, iconos, vistas, Ex};

pub const WM_HASH: u32 = WM_APP + 45;

pub struct Info {
    /// Que se esta mostrando (archivo o carpeta actual).
    pub ruta: PathBuf,
    pub nombre: String,
    pub item: Option<Item>,
    pub filas: Vec<(String, String)>,
    /// Primeras lineas de un archivo de texto.
    pub texto: Option<String>,
    /// Clave de la miniatura (si el tipo la tiene).
    pub mini: Option<String>,
    /// Cuantos elementos habia en la carpeta (para notar cambios).
    n: usize,
}

const TEXTO: &[&str] = &[
    "txt", "md", "markdown", "log", "ini", "cfg", "conf", "json", "jsonc", "xml", "csv", "tsv", "yaml", "yml", "toml", "rs", "py", "js", "ts", "jsx", "tsx", "c", "h", "cpp", "hpp", "cs", "java", "go", "rb", "php", "sh", "ps1", "bat", "cmd", "html", "htm", "css", "scss", "sql", "srt", "vtt", "nfo", "reg", "env", "gitignore", "lua", "kt", "swift", "vue", "dart",
];

fn fecha_de(t: std::io::Result<SystemTime>) -> String {
    t.ok().map(|t| datos::fecha(Some(t))).unwrap_or_default()
}

/// Arma (si cambio lo seleccionado) la informacion del panel. Devuelve la miniatura a pedir.
pub(super) fn preparar(e: &mut Ex) -> Option<(String, iconos::Pedido)> {
    if ancho_detalles(e) <= 0.0 {
        return None;
    }
    let p = e.pest_ref();
    let unico = if p.sel.len() == 1 { p.sel.iter().next().and_then(|i| p.items.get(*i)) } else if p.sel.is_empty() { None } else { p.item_foco() };
    let ruta = unico.map(|it| it.ruta.clone()).unwrap_or_else(|| p.ruta().to_path_buf());
    let n = p.items.len() + p.sel.len() * 100_000;
    if e.det.as_ref().map(|d| d.ruta == ruta && d.n == n).unwrap_or(false) {
        return None;
    }
    let tr = crate::i18n::tr;
    let mut filas: Vec<(String, String)> = Vec::new();
    let mut texto = None;
    let mut mini = None;
    let mut pedido = None;
    let item = unico.cloned();
    let nombre;
    if let Some(it) = &item {
        nombre = it.nombre.clone();
        filas.push((tr("Tipo").into(), it.tipo()));
        if !it.dir {
            filas.push((tr("Tamaño").into(), format!("{} ({} bytes)", datos::tamano(it.tam), separar(it.tam))));
        } else if let Some(t) = e.tam_carpetas.get(&it.ruta) {
            filas.push((tr("Tamaño").into(), datos::tamano(*t)));
        }
        filas.push((tr("Modificado").into(), datos::fecha(it.fecha)));
        if let Ok(m) = std::fs::metadata(&it.ruta) {
            filas.push((tr("Creado").into(), fecha_de(m.created())));
            filas.push((tr("Último acceso").into(), fecha_de(m.accessed())));
            if m.permissions().readonly() {
                filas.push((tr("Atributos").into(), tr("Solo lectura").into()));
            }
        }
        if it.dir {
            if let Ok(rd) = std::fs::read_dir(&it.ruta) {
                let (mut d, mut f) = (0usize, 0usize);
                for x in rd.take(5000).flatten() {
                    if x.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        d += 1;
                    } else {
                        f += 1;
                    }
                }
                filas.push((tr("Contiene").into(), crate::i18n::fmt("{} carpetas, {} archivos", &[&d, &f])));
            }
        }
        if let Some(padre) = it.ruta.parent() {
            filas.push((tr("Ubicación").into(), padre.display().to_string()));
        }
        if iconos::tiene_miniatura(it) {
            let clave = format!("m256:{}", it.ruta.display());
            pedido = Some((clave.clone(), iconos::Pedido::Mini { clave: clave.clone(), ruta: it.ruta.clone(), tam: 256 }));
            mini = Some(clave);
        } else if !it.dir && TEXTO.contains(&it.ext.as_str()) {
            texto = leer_inicio(&it.ruta);
        } else if iconos::usa_icono_sistema(it) {
            let clave = format!("s:{}", it.ruta.display());
            pedido = Some((clave.clone(), iconos::Pedido::Sistema { clave, ruta: it.ruta.clone() }));
        }
    } else {
        nombre = datos::nombre_de(&ruta);
        if p.sel.len() > 1 {
            let bytes: u64 = p.sel.iter().filter_map(|i| p.items.get(*i)).filter(|x| !x.dir).map(|x| x.tam).sum();
            filas.push((tr("Seleccionados").into(), p.sel.len().to_string()));
            filas.push((tr("Tamaño").into(), datos::tamano(bytes)));
        } else {
            let carpetas = p.items.iter().filter(|x| x.dir).count();
            filas.push((tr("Contiene").into(), crate::i18n::fmt("{} carpetas, {} archivos", &[&carpetas, &(p.items.len() - carpetas)])));
            if !vistas::es_virtual(&ruta) {
                if let Ok(m) = std::fs::metadata(&ruta) {
                    filas.push((tr("Modificado").into(), fecha_de(m.modified())));
                    filas.push((tr("Creado").into(), fecha_de(m.created())));
                }
                filas.push((tr("Ruta").into(), ruta.display().to_string()));
            }
        }
    }
    e.det = Some(Info { ruta, nombre, item, filas, texto, mini, n });
    pedido
}

fn separar(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn leer_inicio(ruta: &Path) -> Option<String> {
    let mut f = std::fs::File::open(ruta).ok()?;
    let mut buf = vec![0u8; 3000];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.iter().take(512).filter(|b| **b == 0).count() > 2 {
        return None;
    }
    let s = String::from_utf8_lossy(&buf);
    Some(s.lines().take(40).collect::<Vec<_>>().join("\n").replace('\t', "    "))
}

// ---------------------------------------------------------------------------------------------
// Hash
// ---------------------------------------------------------------------------------------------

fn resultado() -> &'static Mutex<Option<(PathBuf, Vec<(String, String)>)>> {
    static R: std::sync::OnceLock<Mutex<Option<(PathBuf, Vec<(String, String)>)>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

/// Lo que dejo el hilo del hash (lo recoge la ventana al llegar WM_HASH).
pub fn recoger() -> Option<(PathBuf, Vec<(String, String)>)> {
    resultado().lock().ok().and_then(|mut r| r.take())
}

pub fn calcular(hwnd: HWND, ruta: PathBuf) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let v = hashes(&ruta).unwrap_or_else(|| vec![("Error".into(), crate::i18n::tr("No se pudo leer el archivo.").into())]);
        if let Ok(mut r) = resultado().lock() {
            *r = Some((ruta, v));
        }
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_HASH, WPARAM(0), LPARAM(0));
        }
    });
}

fn hashes(ruta: &Path) -> Option<Vec<(String, String)>> {
    use windows::core::PCWSTR;
    use windows::Win32::Security::Cryptography::*;
    unsafe {
        let algs: [(&str, PCWSTR, usize); 3] = [("MD5", BCRYPT_MD5_ALGORITHM, 16), ("SHA-1", BCRYPT_SHA1_ALGORITHM, 20), ("SHA-256", BCRYPT_SHA256_ALGORITHM, 32)];
        let mut prov = Vec::new();
        let mut hs = Vec::new();
        for (_, id, _) in algs.iter() {
            let mut a = BCRYPT_ALG_HANDLE::default();
            BCryptOpenAlgorithmProvider(&mut a, *id, PCWSTR::null(), BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).ok().ok()?;
            let mut h = BCRYPT_HASH_HANDLE::default();
            BCryptCreateHash(a, &mut h, None, None, 0).ok().ok()?;
            prov.push(a);
            hs.push(h);
        }
        let mut f = std::fs::File::open(ruta).ok()?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            for h in &hs {
                let _ = BCryptHashData(*h, &buf[..n], 0);
            }
        }
        let mut out = Vec::new();
        for (k, (nombre, _, largo)) in algs.iter().enumerate() {
            let mut d = vec![0u8; *largo];
            let _ = BCryptFinishHash(hs[k], &mut d, 0);
            let _ = BCryptDestroyHash(hs[k]);
            let _ = BCryptCloseAlgorithmProvider(prov[k], 0);
            out.push((nombre.to_string(), d.iter().map(|b| format!("{b:02x}")).collect()));
        }
        Some(out)
    }
}

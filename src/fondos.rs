//! Fondo de pantalla de Vantel: decide que se muestra y cuando cambia. El dibujo lo hace `fondo_vivo`.
//!
//! Tipos: "generado" (solo formas en movimiento sobre un color), "imagen" o "video" (un archivo
//! elegido) y "carpeta" (imagenes y videos de una carpeta, en orden barajado sin repetir hasta
//! recorrerlos todos; puede rotar solo cada tantos minutos o quedarse fijo hasta el siguiente clic).
//! En todos se pueden sumar las formas animadas, el desenfoque y el oscurecido.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use crate::config::Fondos;

const IMAGENES: [&str; 6] = ["jpg", "jpeg", "png", "bmp", "webp", "jfif"];

struct Estado {
    /// La config con la que se mostro lo actual (para notar cambios).
    cfg: Option<Fondos>,
    /// Archivo de la carpeta que se esta mostrando.
    actual: String,
    cola: Vec<PathBuf>,
    ultimo_cambio: Option<Instant>,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado { cfg: None, actual: String::new(), cola: Vec::new(), ultimo_cambio: None });

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lo que se muestra: siempre la configuracion elegida (todo es gratis).
pub fn efectivo(f: &Fondos) -> Fondos {
    f.clone()
}

/// Carpeta que se usa: la elegida, o Imagenes, o los fondos de Windows.
pub fn carpeta_efectiva(elegida: &str) -> PathBuf {
    if !elegida.trim().is_empty() {
        return PathBuf::from(elegida.trim());
    }
    let imagenes = std::env::var("USERPROFILE").map(|u| Path::new(&u).join("Pictures")).unwrap_or_default();
    if !imagenes.as_os_str().is_empty() && !listar(&imagenes).is_empty() {
        return imagenes;
    }
    PathBuf::from(r"C:\Windows\Web\Wallpaper")
}

fn es_medio(r: &Path) -> bool {
    r.extension().and_then(|x| x.to_str()).map(|x| {
        let x = x.to_lowercase();
        IMAGENES.contains(&x.as_str()) || crate::fondo_vivo::VIDEOS.contains(&x.as_str())
    })
    .unwrap_or(false)
}

/// Imagenes y videos de la carpeta y de sus subcarpetas (hasta dos niveles).
fn listar(carpeta: &Path) -> Vec<PathBuf> {
    fn rec(p: &Path, nivel: u32, v: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(p) else { return };
        for e in rd.flatten() {
            let r = e.path();
            if r.is_dir() {
                if nivel < 2 {
                    rec(&r, nivel + 1, v);
                }
            } else if es_medio(&r) {
                v.push(r);
            }
        }
    }
    let mut v = Vec::new();
    rec(carpeta, 0, &mut v);
    v
}

/// Baraja con un generador simple sembrado con la hora (no hace falta nada mejor para esto).
fn barajar(v: &mut [PathBuf]) {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// Siguiente archivo de la carpeta.
fn proximo(e: &mut Estado, carpeta: &str) -> String {
    if e.cola.is_empty() {
        e.cola = listar(&carpeta_efectiva(carpeta));
        barajar(&mut e.cola);
        // Que no empiece la vuelta nueva con el mismo que termino la anterior.
        if e.cola.len() > 1 && e.cola.last().map(|p| p.to_string_lossy() == e.actual).unwrap_or(false) {
            let ultimo = e.cola.len() - 1;
            e.cola.swap(0, ultimo);
        }
    }
    e.ultimo_cambio = Some(Instant::now());
    e.cola.pop().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

/// Lo que hay que mostrar segun la config.
fn ruta_para(e: &mut Estado, f: &Fondos, forzar_siguiente: bool) -> String {
    match f.tipo.as_str() {
        "imagen" | "video" => f.archivo.clone(),
        "carpeta" => {
            let misma = e.cfg.as_ref().map(|c| c.tipo == "carpeta" && c.carpeta == f.carpeta).unwrap_or(false);
            if forzar_siguiente || !misma || e.actual.is_empty() {
                if !misma {
                    e.cola.clear();
                }
                e.actual = proximo(e, &f.carpeta);
            }
            e.actual.clone()
        }
        _ => String::new(),
    }
}

/// Lo que se ve de fondo con Vantel: la imagen actual, o los colores del fondo generado.
pub fn fuente_color() -> Option<Result<String, Vec<String>>> {
    let e = estado();
    let f = e.cfg.as_ref()?;
    if !f.activo {
        return None;
    }
    match f.tipo.as_str() {
        "imagen" => Some(Ok(f.archivo.clone())),
        "carpeta" if !e.actual.is_empty() => Some(Ok(e.actual.clone())),
        "video" => None,
        _ => {
            let mut v = f.colores.clone();
            v.push(f.color_fondo.clone());
            Some(Err(v))
        }
    }
}

/// Aplica la config: al iniciar y cada vez que cambia. Solo toca el fondo si algo cambio.
pub fn aplicar(f: &Fondos) {
    let f = &efectivo(f);
    crate::fondo_vivo::iconos(!f.ocultar_iconos);
    let mut e = estado();
    if e.cfg.as_ref() == Some(f) {
        return;
    }
    if !f.activo {
        e.cfg = Some(f.clone());
        drop(e);
        crate::fondo_vivo::quitar();
        return;
    }
    let salto = e.cfg.as_ref().map(|c| c.salto != f.salto).unwrap_or(false);
    let ruta = ruta_para(&mut e, f, salto);
    e.cfg = Some(f.clone());
    drop(e);
    crate::fondo_vivo::mostrar(&ruta, f);
}

/// Pasa al siguiente de la carpeta (clic en el widget). En los otros tipos no hace nada.
pub fn siguiente(f: &Fondos) {
    let f = &efectivo(f);
    if !f.activo || f.tipo != "carpeta" {
        return;
    }
    let ruta = {
        let mut e = estado();
        let r = ruta_para(&mut e, f, true);
        e.cfg = Some(f.clone());
        r
    };
    crate::fondo_vivo::mostrar(&ruta, f);
}

/// Llamar cada segundo: rota la carpeta si toca.
pub fn revisar(f: &Fondos) {
    let f = &efectivo(f);
    // Si cambia la configuracion que afecta el fondo, se vuelve a aplicar lo que toca.
    let distinto = estado().cfg.as_ref().map(|c| c != f).unwrap_or(false);
    if distinto {
        aplicar(f);
        return;
    }
    // Si el Explorador se reinicio, los iconos vuelven a aparecer: se esconden otra vez.
    if f.ocultar_iconos {
        crate::fondo_vivo::iconos(false);
    }
    if f.activo && crate::fondo_vivo::perdido() {
        // Se reinicio el Explorador: se vuelve a poner el mismo fondo.
        let ruta = estado().actual.clone();
        let ruta = if f.tipo == "carpeta" { ruta } else { String::new() };
        if f.tipo == "carpeta" {
            crate::fondo_vivo::mostrar(&ruta, f);
        } else {
            estado().cfg = None;
            aplicar(f);
        }
        return;
    }
    if !f.activo || f.tipo != "carpeta" || !f.rotar || f.cada_min == 0 {
        return;
    }
    let toca = estado().ultimo_cambio.map(|t| t.elapsed().as_secs() >= f.cada_min as u64 * 60).unwrap_or(false);
    if toca {
        siguiente(f);
    }
}

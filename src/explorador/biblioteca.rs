//! Datos personales del explorador: favoritos fijados, etiquetas de color, recientes y
//! frecuentes. Todo en un archivo, `%APPDATA%\Vantel\explorador_datos.json`.
//!
//! Lo usan varios procesos (explorador, Notas, PDF), por eso cada cambio lee el archivo, aplica
//! el cambio y lo vuelve a escribir (con un archivo temporal), en vez de guardar una copia vieja.
//!
//! - Recientes y frecuentes cuentan solo lo que se abre desde Vantel.
//! - "Frecuentes" mezcla cuantas veces y que tan reciente (como la barra de direcciones de los
//!   navegadores): algo abierto 20 veces hace un ano pesa menos que algo abierto 5 veces ayer.
//! - Las etiquetas son 7 colores fijos (como en macOS); el nombre que se ve se puede cambiar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Prefijo de las vistas que no son carpetas (recientes, frecuentes, etiquetas, busqueda).
pub const VIRTUAL: &str = "vantel:";

pub const COLORES: [(&str, u32); 7] = [("Rojo", 0xE5484D), ("Naranja", 0xF76B15), ("Amarillo", 0xF5C211), ("Verde", 0x30A46C), ("Azul", 0x0090FF), ("Morado", 0x8E4EC6), ("Gris", 0x8B8D98)];

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Uso {
    pub veces: u32,
    /// Segundos desde 1970.
    pub ultimo: u64,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Datos {
    /// Carpetas fijadas por el usuario, en su orden.
    #[serde(default)]
    pub favoritos: Vec<String>,
    /// Nombre propio de cada etiqueta (por indice de color); vacio = el nombre del color.
    #[serde(default)]
    pub nombres: Vec<String>,
    /// Color de cada etiqueta (por indice); 0 = borrada. Vacio = las de fabrica.
    #[serde(default)]
    pub colores: Vec<u32>,
    /// Ruta (en minusculas) -> (ruta original, indices de etiquetas).
    #[serde(default)]
    pub marcas: HashMap<String, (String, Vec<u8>)>,
    /// Ruta (en minusculas) -> (ruta original, uso).
    #[serde(default)]
    pub usos: HashMap<String, (String, Uso)>,
    /// Anclado (ruta en minusculas) -> (icono, color RGB). 0 = el de siempre.
    #[serde(default)]
    pub estilos: HashMap<String, (u32, u32)>,
}

/// Iconos que se pueden elegir para un anclado: (nombre, glifo de Segoe Fluent).
pub const ICONOS_ANCLADO: [(&str, char); 14] = [
    ("Chincheta", '\u{E840}'), ("Carpeta", '\u{E8B7}'), ("Estrella", '\u{E734}'), ("Corazón", '\u{EB51}'), ("Casa", '\u{E80F}'), ("Trabajo", '\u{E821}'),
    ("Juegos", '\u{E7FC}'), ("Música", '\u{EC4F}'), ("Imágenes", '\u{EB9F}'), ("Videos", '\u{E714}'), ("Documentos", '\u{E8A5}'), ("Descargas", '\u{E896}'),
    ("Código", '\u{E943}'), ("Nube", '\u{E753}'),
];

/// Icono y color propios de un anclado (0 = el de siempre).
pub fn poner_estilo(p: &Path, icono: Option<u32>, color: Option<u32>) {
    cambiar(|d| {
        let e = d.estilos.entry(clave(p)).or_insert((0, 0));
        if let Some(i) = icono {
            e.0 = i;
        }
        if let Some(c) = color {
            e.1 = c;
        }
        if *e == (0, 0) {
            d.estilos.remove(&clave(p));
        }
    });
}

/// "fijado" o "fijado|icono|color" para guardar en `Lugar::detalle`.
pub fn clase_anclado(d: &Datos, p: &Path) -> String {
    match d.estilos.get(&clave(p)) {
        Some((i, c)) => format!("fijado|{i}|{c}"),
        None => "fijado".into(),
    }
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("explorador_datos.json")
}

fn clave(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn cargar() -> Datos {
    std::fs::read_to_string(archivo()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn guardar(d: &Datos) {
    if let Ok(t) = serde_json::to_string(d) {
        let destino = archivo();
        let tmp = destino.with_extension(format!("json.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, t).is_ok() && std::fs::rename(&tmp, &destino).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Lee, cambia y guarda.
fn cambiar<R>(f: impl FnOnce(&mut Datos) -> R) -> R {
    let mut d = cargar();
    let r = f(&mut d);
    guardar(&d);
    r
}

// ---------------------------------------------------------------------------------------------
// Recientes y frecuentes
// ---------------------------------------------------------------------------------------------

/// Anota que se abrio algo (archivo o carpeta). Lo llaman el explorador, Notas y PDF.
pub fn registrar(ruta: &Path) {
    if ruta.as_os_str().is_empty() || ruta.to_string_lossy().starts_with(VIRTUAL) {
        return;
    }
    cambiar(|d| {
        let e = d.usos.entry(clave(ruta)).or_insert_with(|| (ruta.display().to_string(), Uso::default()));
        e.0 = ruta.display().to_string();
        e.1.veces = e.1.veces.saturating_add(1);
        e.1.ultimo = ahora();
        // Tope: se olvidan los usos mas viejos.
        if d.usos.len() > 2000 {
            let mut v: Vec<(String, u64)> = d.usos.iter().map(|(k, (_, u))| (k.clone(), u.ultimo)).collect();
            v.sort_by_key(|x| x.1);
            for (k, _) in v.into_iter().take(d.usos.len() - 1500) {
                d.usos.remove(&k);
            }
        }
    });
}

/// Peso de "frecuente": veces, con menos valor cuanto mas viejo es el ultimo uso.
pub fn peso(u: &Uso, hoy: u64) -> f64 {
    let dias = hoy.saturating_sub(u.ultimo) as f64 / 86_400.0;
    let factor = if dias < 1.0 {
        1.0
    } else if dias < 7.0 {
        0.7
    } else if dias < 30.0 {
        0.4
    } else if dias < 90.0 {
        0.2
    } else {
        0.08
    };
    u.veces as f64 * factor
}

/// Lo abierto hace poco, lo mas nuevo primero (solo lo que todavia existe).
pub fn recientes(n: usize) -> Vec<PathBuf> {
    let d = cargar();
    let mut v: Vec<(&String, &Uso)> = d.usos.values().map(|(r, u)| (r, u)).collect();
    v.sort_by(|a, b| b.1.ultimo.cmp(&a.1.ultimo));
    v.into_iter().map(|(r, _)| PathBuf::from(r)).filter(|p| p.exists()).take(n).collect()
}

pub fn frecuentes(n: usize) -> Vec<PathBuf> {
    let d = cargar();
    let hoy = ahora();
    let mut v: Vec<(&String, f64)> = d.usos.values().filter(|(_, u)| u.veces >= 2).map(|(r, u)| (r, peso(u, hoy))).collect();
    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    v.into_iter().map(|(r, _)| PathBuf::from(r)).filter(|p| p.exists()).take(n).collect()
}

/// Borra el historial de recientes y frecuentes.
pub fn olvidar_usos() {
    cambiar(|d| d.usos.clear());
}

// ---------------------------------------------------------------------------------------------
// Favoritos
// ---------------------------------------------------------------------------------------------

pub fn favoritos() -> Vec<PathBuf> {
    cargar().favoritos.into_iter().map(PathBuf::from).collect()
}

pub fn es_favorito(p: &Path) -> bool {
    let k = clave(p);
    cargar().favoritos.iter().any(|f| f.to_lowercase() == k)
}

/// Agrega o quita un favorito. Devuelve true si quedo como favorito.
pub fn alternar_favorito(p: &Path) -> bool {
    cambiar(|d| {
        let k = clave(p);
        if let Some(i) = d.favoritos.iter().position(|f| f.to_lowercase() == k) {
            d.favoritos.remove(i);
            false
        } else {
            d.favoritos.push(p.display().to_string());
            true
        }
    })
}

/// Mueve un favorito un lugar arriba o abajo.
pub fn mover_favorito(p: &Path, arriba: bool) {
    cambiar(|d| {
        let k = clave(p);
        if let Some(i) = d.favoritos.iter().position(|f| f.to_lowercase() == k) {
            let j = if arriba { i.checked_sub(1) } else { (i + 1 < d.favoritos.len()).then_some(i + 1) };
            if let Some(j) = j {
                d.favoritos.swap(i, j);
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Etiquetas
// ---------------------------------------------------------------------------------------------

/// Colores de las etiquetas por indice (0 = borrada). Las de fabrica son Rojo, Verde, Azul y
/// Morado; Naranja, Amarillo y Gris solo siguen si alguien ya las usaba.
pub fn colores_etiquetas(d: &Datos) -> Vec<u32> {
    if !d.colores.is_empty() {
        return d.colores.clone();
    }
    COLORES
        .iter()
        .enumerate()
        .map(|(i, (n, c))| {
            let usada = d.marcas.values().any(|(_, v)| v.contains(&(i as u8)));
            if matches!(*n, "Naranja" | "Amarillo" | "Gris") && !usada { 0 } else { *c }
        })
        .collect()
}

pub fn nombre_etiqueta(d: &Datos, i: usize) -> String {
    d.nombres
        .get(i)
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| COLORES.get(i).map(|c| crate::i18n::tr(c.0).to_string()).unwrap_or_else(|| crate::i18n::fmt("Etiqueta {}", &[&(i + 1).to_string()])))
}

/// Deja `nombres` y `colores` del mismo largo (al menos `n`), fijando las de fabrica.
fn preparar(d: &mut Datos, n: usize) {
    if d.colores.is_empty() {
        d.colores = colores_etiquetas(d);
    }
    let n = n.max(d.colores.len());
    d.colores.resize(n, 0);
    d.nombres.resize(n.max(d.nombres.len()), String::new());
}

pub fn renombrar_etiqueta(i: usize, nombre: &str) {
    cambiar(|d| {
        preparar(d, i + 1);
        d.nombres[i] = nombre.trim().to_string();
    });
}

pub fn color_etiqueta(i: usize, color: u32) {
    cambiar(|d| {
        preparar(d, i + 1);
        d.colores[i] = color.max(1);
    });
}

/// Crea una etiqueta nueva y devuelve su indice (reusa el hueco de una borrada).
pub fn nueva_etiqueta(nombre: &str, color: u32) -> usize {
    cambiar(|d| {
        preparar(d, 0);
        let i = d.colores.iter().position(|c| *c == 0).filter(|i| !d.marcas.values().any(|(_, v)| v.contains(&(*i as u8)))).unwrap_or(d.colores.len()).min(250);
        preparar(d, i + 1);
        d.colores[i] = color.max(1);
        d.nombres[i] = if nombre.trim().is_empty() { crate::i18n::tr("Nueva etiqueta").to_string() } else { nombre.trim().to_string() };
        i
    })
}

/// Borra una etiqueta y la saca de todo lo que la tenia.
pub fn borrar_etiqueta(i: usize) {
    cambiar(|d| {
        preparar(d, i + 1);
        d.colores[i] = 0;
        d.nombres[i] = String::new();
        for (_, v) in d.marcas.values_mut() {
            v.retain(|x| *x as usize != i);
        }
        d.marcas.retain(|_, (_, v)| !v.is_empty());
    });
}

/// Colores que se ofrecen para una etiqueta: (nombre, RGB).
pub const PALETA: [(&str, u32); 12] = [
    ("Rojo", 0xE5484D), ("Coral", 0xFF7A6B), ("Naranja", 0xF76B15), ("Amarillo", 0xF5C211), ("Lima", 0x9BCB3C), ("Verde", 0x30A46C),
    ("Turquesa", 0x12A594), ("Celeste", 0x3EB7E8), ("Azul", 0x0090FF), ("Índigo", 0x6E7CFF), ("Morado", 0x8E4EC6), ("Rosado", 0xE54DA0),
];

pub fn etiquetas_de(mapa: &HashMap<String, Vec<u8>>, p: &Path) -> Vec<u8> {
    mapa.get(&clave(p)).cloned().unwrap_or_default()
}

/// Pone o saca la etiqueta `i` a todas las rutas: si todas la tienen, se saca; si no, se pone.
pub fn alternar_etiqueta(rutas: &[PathBuf], i: u8) -> bool {
    cambiar(|d| {
        let todas = rutas.iter().all(|r| d.marcas.get(&clave(r)).map(|(_, v)| v.contains(&i)).unwrap_or(false));
        for r in rutas {
            let e = d.marcas.entry(clave(r)).or_insert_with(|| (r.display().to_string(), Vec::new()));
            e.0 = r.display().to_string();
            if todas {
                e.1.retain(|x| *x != i);
            } else if !e.1.contains(&i) {
                e.1.push(i);
                e.1.sort();
            }
        }
        d.marcas.retain(|_, (_, v)| !v.is_empty());
        !todas
    })
}

pub fn quitar_etiquetas(rutas: &[PathBuf]) {
    cambiar(|d| {
        for r in rutas {
            d.marcas.remove(&clave(r));
        }
    });
}

/// Rutas con la etiqueta `i` (solo las que existen).
pub fn con_etiqueta(i: u8) -> Vec<PathBuf> {
    let d = cargar();
    let mut v: Vec<PathBuf> = d.marcas.values().filter(|(_, e)| e.contains(&i)).map(|(r, _)| PathBuf::from(r)).filter(|p| p.exists()).collect();
    v.sort();
    v
}

/// Cuando se renombra o mueve algo desde Vantel, sus etiquetas lo siguen.
pub fn seguir(antes: &Path, despues: &Path) {
    cambiar(|d| {
        let k = clave(antes);
        if let Some((_, v)) = d.marcas.remove(&k) {
            d.marcas.insert(clave(despues), (despues.display().to_string(), v));
        }
        if let Some((_, u)) = d.usos.remove(&k) {
            d.usos.insert(clave(despues), (despues.display().to_string(), u));
        }
        for f in d.favoritos.iter_mut() {
            if f.to_lowercase() == k {
                *f = despues.display().to_string();
            }
        }
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn peso_de_frecuentes() {
        let hoy = 1_000_000_000;
        let viejo = Uso { veces: 20, ultimo: hoy - 400 * 86_400 };
        let nuevo = Uso { veces: 5, ultimo: hoy - 3600 };
        assert!(peso(&nuevo, hoy) > peso(&viejo, hoy));
    }
}

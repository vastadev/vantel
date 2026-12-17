//! Vistas que no son una carpeta pero se recorren como una: Recientes, Frecuentes, cada
//! etiqueta y los resultados de "buscar en todas partes". Su "ruta" empieza con `vantel:`
//! (`vantel:recientes`, `vantel:frecuentes`, `vantel:etiqueta:3`, `vantel:buscar:texto`), asi
//! entran al historial, a las pestanas y al panel lateral igual que una carpeta.
//!
//! Son de solo lectura: no se crean carpetas ni se pega en ellas.

use std::path::{Path, PathBuf};

use super::biblioteca::{self, VIRTUAL};
use super::datos::{self, Item};
use super::indice;

pub fn es_virtual(p: &Path) -> bool {
    p.to_string_lossy().starts_with(VIRTUAL)
}

pub fn recientes() -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}recientes"))
}
pub fn frecuentes() -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}frecuentes"))
}
pub fn etiqueta(i: usize) -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}etiqueta:{i}"))
}
/// «Este equipo»: carpetas del usuario y unidades (la pagina de inicio del explorador).
pub fn equipo() -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}equipo"))
}
pub fn es_equipo(p: &Path) -> bool {
    matches!(que(p), Some(Que::Equipo))
}
pub fn busqueda(texto: &str) -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}buscar:{texto}"))
}

/// La Papelera de reciclaje.
pub fn papelera() -> PathBuf {
    PathBuf::from(format!("{VIRTUAL}papelera"))
}
pub fn es_papelera(p: &Path) -> bool {
    matches!(que(p), Some(Que::Papelera))
}

enum Que {
    Papelera,
    Recientes,
    Frecuentes,
    Etiqueta(usize),
    Buscar(String),
    Equipo,
}

fn que(p: &Path) -> Option<Que> {
    let s = p.to_string_lossy();
    let r = s.strip_prefix(VIRTUAL)?;
    Some(match r {
        "recientes" => Que::Recientes,
        "frecuentes" => Que::Frecuentes,
        "equipo" => Que::Equipo,
        "papelera" => Que::Papelera,
        _ if r.starts_with("etiqueta:") => Que::Etiqueta(r["etiqueta:".len()..].parse().ok()?),
        _ if r.starts_with("buscar:") => Que::Buscar(r["buscar:".len()..].to_string()),
        _ => return None,
    })
}

/// Nombre que se muestra en la ruta, las pestanas y el titulo.
pub fn nombre(p: &Path) -> Option<String> {
    Some(match que(p)? {
        Que::Recientes => crate::i18n::tr("Recientes").into(),
        Que::Frecuentes => crate::i18n::tr("Frecuentes").into(),
        Que::Etiqueta(i) => {
            let d = biblioteca::cargar();
            biblioteca::nombre_etiqueta(&d, i)
        }
        Que::Buscar(t) => crate::i18n::fmt("Buscar «{}»", &[&t]),
        Que::Equipo => crate::i18n::tr("Este equipo").into(),
        Que::Papelera => crate::i18n::tr("Papelera de reciclaje").into(),
    })
}

/// ¿Se ordena como una carpeta? (Recientes y la busqueda traen su propio orden.)
pub fn ordena(p: &Path) -> bool {
    !matches!(que(p), Some(Que::Recientes) | Some(Que::Buscar(_)) | Some(Que::Frecuentes))
}

/// Lee los elementos de una vista (corre en el hilo de carga).
pub fn leer(p: &Path) -> Result<Vec<Item>, String> {
    let rutas: Vec<PathBuf> = match que(p) {
        // Se dibuja aparte (tarjetas de unidades); la lista queda vacia.
        Some(Que::Equipo) => return Ok(Vec::new()),
        Some(Que::Papelera) => return super::papelera::leer(),
        Some(Que::Recientes) => biblioteca::recientes(200),
        Some(Que::Frecuentes) => biblioteca::frecuentes(100),
        Some(Que::Etiqueta(i)) => biblioteca::con_etiqueta(i as u8),
        Some(Que::Buscar(t)) => {
            if indice::tamano() == 0 {
                return Err(if indice::armando() {
                    crate::i18n::tr("El índice de búsqueda se está armando; prueba en unos segundos.").into()
                } else {
                    crate::i18n::tr("El índice de búsqueda está vacío.").into()
                });
            }
            indice::buscar(&t, 500).into_iter().map(|(r, _)| r).collect()
        }
        None => return Err(crate::i18n::tr("Esta vista no existe.").into()),
    };
    let v: Vec<Item> = rutas.iter().filter_map(|r| datos::item_de(r)).collect();
    if v.is_empty() {
        return Err(match que(p) {
            Some(Que::Buscar(_)) => crate::i18n::tr("No se encontró nada con ese nombre.").into(),
            Some(Que::Etiqueta(_)) => crate::i18n::tr("Nada tiene esta etiqueta todavía. Clic derecho en un archivo → Etiquetas.").into(),
            _ => crate::i18n::tr("Todavía no hay nada aquí: se llena con lo que abras desde Vantel.").into(),
        });
    }
    Ok(v)
}

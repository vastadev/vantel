//! Deshacer y rehacer del explorador (Ctrl+Z, Ctrl+Y y el menu «…»).
//!
//! Guarda lo que hizo el propio explorador: renombrar (uno o varios), mover, copiar, duplicar y
//! crear carpetas. Lo que va a la papelera se recupera desde la Papelera y el borrado
//! permanente no tiene vuelta. La pila vive en memoria mientras la ventana este abierta.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Debug)]
pub enum Accion {
    /// Pares (antes, despues).
    Renombrar(Vec<(PathBuf, PathBuf)>),
    /// Pares (antes, despues).
    Mover(Vec<(PathBuf, PathBuf)>),
    /// Origenes, carpeta destino y lo que se creo.
    Copiar { origen: Vec<PathBuf>, destino: Option<PathBuf>, creados: Vec<PathBuf> },
    CrearCarpeta(PathBuf),
}

static PILA: Mutex<(Vec<Accion>, Vec<Accion>)> = Mutex::new((Vec::new(), Vec::new()));
const MAX: usize = 50;

/// Anota una accion recien hecha (borra lo que habia para rehacer).
pub fn anotar(a: Accion) {
    let mut p = PILA.lock().unwrap();
    p.0.push(a);
    if p.0.len() > MAX {
        p.0.remove(0);
    }
    p.1.clear();
}

pub fn hay_deshacer() -> bool {
    !PILA.lock().unwrap().0.is_empty()
}
pub fn hay_rehacer() -> bool {
    !PILA.lock().unwrap().1.is_empty()
}

/// Lo que hay en una carpeta (solo nombres), para saber que creo una copia.
pub fn foto(dir: &Path) -> HashSet<PathBuf> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Lo nuevo en `dir` respecto de la foto previa.
pub fn nuevos(dir: &Path, antes: &HashSet<PathBuf>) -> Vec<PathBuf> {
    foto(dir).into_iter().filter(|p| !antes.contains(p)).collect()
}

/// Pares de un movimiento ya hecho: los que desaparecieron del origen y aparecen en destino.
pub fn pares_movidos(origen: &[PathBuf], destino: &Path) -> Vec<(PathBuf, PathBuf)> {
    origen
        .iter()
        .filter_map(|o| {
            let d = destino.join(o.file_name()?);
            (!o.exists() && d.exists()).then(|| (o.clone(), d))
        })
        .collect()
}

fn renombrar_pares(pares: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    // Dos pasos (como el renombrado masivo) para que los intercambios no choquen.
    let hechos: Vec<(PathBuf, PathBuf)> = pares.to_vec();
    match super::masivo::deshacer(&hechos.iter().map(|(a, b)| (b.clone(), a.clone())).collect::<Vec<_>>()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn mover_pares(pares: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    for (a, b) in pares {
        if std::fs::rename(a, b).is_err() {
            // Otra unidad: copia y borra con el motor de Windows.
            let r = unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                super::ops::mover_sin_dialogo(a, b.parent().unwrap_or(b))
            };
            r.map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn a_papelera(lista: &[PathBuf]) -> Result<(), String> {
    unsafe {
        use windows::Win32::System::Com::*;
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        super::ops::papelera_sin_dialogo(lista).map_err(|e| e.to_string())
    }
}

/// Aplica la inversa de una accion y devuelve la accion que la vuelve a hacer.
fn invertir(a: Accion) -> Result<Accion, (Accion, String)> {
    match a {
        Accion::Renombrar(p) => {
            let inv: Vec<_> = p.iter().map(|(x, y)| (y.clone(), x.clone())).collect();
            renombrar_pares(&inv).map(|_| Accion::Renombrar(inv)).map_err(|e| (Accion::Renombrar(p), e))
        }
        Accion::Mover(p) => {
            let inv: Vec<_> = p.iter().map(|(x, y)| (y.clone(), x.clone())).collect();
            mover_pares(&inv).map(|_| Accion::Mover(inv)).map_err(|e| (Accion::Mover(p), e))
        }
        Accion::Copiar { origen, destino, creados } if !creados.is_empty() => match a_papelera(&creados) {
            Ok(()) => Ok(Accion::Copiar { origen, destino, creados: Vec::new() }),
            Err(e) => Err((Accion::Copiar { origen, destino, creados }, e)),
        },
        Accion::Copiar { origen, destino, .. } => {
            // Rehacer la copia.
            let dir = destino.clone().or_else(|| origen.first().and_then(|o| o.parent().map(Path::to_path_buf)));
            let Some(dir) = dir else { return Err((Accion::Copiar { origen, destino, creados: Vec::new() }, String::new())) };
            let antes = foto(&dir);
            let r = unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                super::ops::copiar_sin_dialogo(&origen, &dir)
            };
            match r {
                Ok(()) => Ok(Accion::Copiar { creados: nuevos(&dir, &antes), origen, destino }),
                Err(e) => Err((Accion::Copiar { origen, destino, creados: Vec::new() }, e.to_string())),
            }
        }
        Accion::CrearCarpeta(p) if p.exists() => match std::fs::remove_dir(&p) {
            Ok(()) => Ok(Accion::CrearCarpeta(p)),
            Err(e) => Err((Accion::CrearCarpeta(p), super::datos::error_claro(&e))),
        },
        Accion::CrearCarpeta(p) => match std::fs::create_dir(&p) {
            Ok(()) => Ok(Accion::CrearCarpeta(p)),
            Err(e) => Err((Accion::CrearCarpeta(p), super::datos::error_claro(&e))),
        },
    }
}

/// Deshace (true) o rehace (false) lo ultimo. Devuelve None si no habia nada, o el resultado.
pub fn paso(deshacer: bool) -> Option<Result<(), String>> {
    let a = {
        let mut p = PILA.lock().unwrap();
        if deshacer { p.0.pop() } else { p.1.pop() }
    }?;
    let r = invertir(a);
    let mut p = PILA.lock().unwrap();
    Some(match r {
        Ok(inv) => {
            if deshacer { p.1.push(inv) } else { p.0.push(inv) }
            Ok(())
        }
        Err((orig, e)) => {
            if deshacer { p.0.push(orig) } else { p.1.push(orig) }
            Err(e)
        }
    })
}

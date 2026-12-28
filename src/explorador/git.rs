//! Estado de Git de la carpeta que se ve: rama y que cambio. Usa el `git` instalado, si esta
//! encendido en el menu Vista.
//!
//! Una carpeta bajada de internet puede traer su propia configuracion de Git con programas para
//! ejecutar; por eso parte apagado y se le quitan a mano los que corren al mirar el estado.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Estado {
    pub raiz: PathBuf,
    pub rama: String,
    /// Commits sin subir y sin bajar.
    pub adelante: u32,
    pub atras: u32,
    /// Ruta en minusculas -> M (cambiado), A (nuevo), D (borrado), U (en conflicto).
    pub marcas: HashMap<String, char>,
}

static E: Mutex<Option<Estado>> = Mutex::new(None);

/// La carpeta que tiene el `.git`.
fn raiz(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|a| a.join(".git").exists()).map(Path::to_path_buf)
}

/// Lee la salida de `git status --porcelain=v1 -b -z`.
fn leer(raiz: &Path, s: &str) -> Estado {
    let mut e = Estado { raiz: raiz.into(), ..Default::default() };
    let mut partes = s.split('\0').filter(|p| !p.is_empty());
    while let Some(p) = partes.next() {
        if let Some(r) = p.strip_prefix("## ") {
            let r = r.strip_prefix("No commits yet on ").unwrap_or(r);
            e.rama = r.split("...").next().unwrap_or(r).split(' ').next().unwrap_or_default().to_string();
            let n = |k: &str| r.split_once(k).and_then(|x| x.1.split([',', ']']).next()?.trim().parse().ok()).unwrap_or(0);
            (e.adelante, e.atras) = (n("ahead "), n("behind "));
            continue;
        }
        let (Some(xy), Some(ruta)) = (p.get(..2), p.get(3..)) else { continue };
        // Un cambio de nombre trae ademas el nombre viejo.
        if xy.contains('R') || xy.contains('C') {
            partes.next();
        }
        let c = match xy {
            "??" => 'A',
            "DD" | "AA" => 'U',
            x if x.contains('U') => 'U',
            x if x.contains('D') => 'D',
            x if x.contains('A') => 'A',
            _ => 'M',
        };
        let r = raiz.join(ruta.trim_end_matches('/').replace('/', "\\"));
        e.marcas.insert(r.to_string_lossy().to_lowercase(), c);
        // Las carpetas de arriba muestran que algo cambio adentro.
        for a in r.ancestors().skip(1).take_while(|a| *a != raiz) {
            e.marcas.entry(a.to_string_lossy().to_lowercase()).or_insert('·');
        }
    }
    e
}

/// Averigua el estado en otro hilo y pide repintar.
pub fn mirar(hwnd: isize, dir: &Path) {
    let Some(r) = raiz(dir) else {
        *E.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return;
    };
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("git");
        c.current_dir(&r).args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL", "-c", "core.pager=", "--no-optional-locks", "status", "--porcelain=v1", "-b", "-z", "--ignore-submodules=all"]);
        c.env("GIT_TERMINAL_PROMPT", "0").stdin(std::process::Stdio::null()).creation_flags(0x0800_0000);
        let nuevo = c.output().ok().filter(|o| o.status.success()).map(|o| leer(&r, &String::from_utf8_lossy(&o.stdout)));
        *E.lock().unwrap_or_else(|e| e.into_inner()) = nuevo;
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(windows::Win32::Foundation::HWND(hwnd as *mut _), super::ops::WM_OP_AVANCE, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        }
    });
}

/// La marca de un archivo o carpeta.
pub fn marca(p: &Path) -> Option<char> {
    let e = E.lock().unwrap_or_else(|e| e.into_inner());
    e.as_ref().filter(|e| !e.marcas.is_empty()).and_then(|e| e.marcas.get(&p.to_string_lossy().to_lowercase()).copied())
}

/// «main ↑2 · 3 cambios», si `dir` esta en el repositorio mirado.
pub fn resumen(dir: &Path) -> Option<String> {
    let e = E.lock().unwrap_or_else(|e| e.into_inner());
    let e = e.as_ref().filter(|e| dir.starts_with(&e.raiz))?;
    let mut s = e.rama.clone();
    if e.adelante > 0 {
        s.push_str(&format!(" ↑{}", e.adelante));
    }
    if e.atras > 0 {
        s.push_str(&format!(" ↓{}", e.atras));
    }
    let n = e.marcas.values().filter(|c| **c != '·').count();
    if n > 0 {
        s.push_str(&format!(" · {}", crate::i18n::fmt("{} cambios", &[&n])));
    }
    Some(s)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_el_estado() {
        let r = Path::new("D:\\repo");
        let e = leer(r, "## main...origin/main [ahead 2, behind 1]\0 M src/a.rs\0?? nuevo dir/\0R  b.txt\0viejo.txt\0UU c.txt\0 D src/x/z.rs\0");
        assert_eq!((e.rama.as_str(), e.adelante, e.atras), ("main", 2, 1));
        let m = |p: &str| e.marcas.get(&format!("d:\\repo\\{p}")).copied();
        assert_eq!([m("src\\a.rs"), m("nuevo dir"), m("b.txt"), m("viejo.txt"), m("c.txt"), m("src\\x\\z.rs"), m("src\\x"), m("src")], [Some('M'), Some('A'), Some('M'), None, Some('U'), Some('D'), Some('·'), Some('·')]);
        assert_eq!(leer(r, "## No commits yet on master\0").rama, "master");
    }
}

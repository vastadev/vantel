//! Lo que necesita permiso de administrador, en un proceso aparte que hace una sola cosa y termina.
//!
//! Vantel nunca corre como administrador. Cuando hace falta, abre `--cleaner-admin` y Windows pregunta.
//! Ese proceso no recibe rutas ni valores libres: solo nombres del catalogo, y comprueba cada uno.

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};

use super::ajustes_win::{self as aj, Antes};
use super::limpieza::{self as li, Rango};

pub const BANDERA: &str = "--cleaner-admin";
/// Codigos de salida. Los demas son los MB que se liberaron.
const MAL: u32 = 0xFFFF_0001;
const CANCELADO: u32 = 0xFFFF_0002;
const A_MEDIAS: u32 = 0xFFFF_0003;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Fin {
    /// Listo. Al limpiar, los bytes liberados (redondeados al mega).
    Bien(u64),
    /// La persona dijo que no.
    Cancelado,
    /// Windows no dejo cambiar algo.
    AMedias,
    Fallo,
}

/// Pide permiso, corre el ayudante y espera. Se llama desde un hilo.
pub fn pedir(orden: &str) -> Fin {
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let Ok(exe) = std::env::current_exe() else { return Fin::Fallo };
    let (exe, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(format!("{BANDERA} {orden}")));
    let mut i = SHELLEXECUTEINFOW { cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC, lpVerb: w!("runas"), lpFile: PCWSTR(exe.as_ptr()), lpParameters: PCWSTR(args.as_ptr()), nShow: SW_HIDE.0, ..Default::default() };
    unsafe {
        if ShellExecuteExW(&mut i).is_err() || i.hProcess.is_invalid() {
            // 1223: se eligio «No».
            return if windows::Win32::Foundation::GetLastError().0 == 1223 { Fin::Cancelado } else { Fin::Fallo };
        }
        let mut c = MAL;
        if WaitForSingleObject(i.hProcess, INFINITE) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(i.hProcess, &mut c);
        }
        let _ = CloseHandle(i.hProcess);
        match c {
            MAL => Fin::Fallo,
            CANCELADO => Fin::Cancelado,
            A_MEDIAS => Fin::AMedias,
            mb => Fin::Bien((mb as u64) << 20),
        }
    }
}

/// La orden para apagar o devolver ajustes: «ajustes punto id=4;n,id=…». `punto`: antes, un punto de
/// restauracion. Cada valor es el que tiene que quedar.
pub fn orden_ajustes(lista: &[(&'static aj::Ajuste, bool)], r: &aj::Respaldo, punto: bool) -> Option<String> {
    let v: Vec<String> = lista
        .iter()
        .filter(|(a, _)| a.acciones.iter().any(|x| x.admin()))
        .map(|(a, si)| {
            let vals: Vec<String> = a.acciones.iter().enumerate().map(|(i, x)| if !x.admin() || x.leer().is_none() { "x".into() } else { texto(if *si { x.apagado() } else { r.volver(a, i) }) }).collect();
            format!("{}={}", a.id, vals.join(";"))
        })
        .collect();
    (!v.is_empty()).then(|| format!("ajustes {} {}", if punto { "punto" } else { "directo" }, v.join(",")))
}

pub fn orden_limpiar(ids: &[&str], r: Rango) -> String {
    let t = |x: Option<i64>| x.map_or("x".to_string(), |v| v.to_string());
    format!("limpiar {} {} {}", t(r.desde), t(r.hasta), ids.join(","))
}

fn texto(a: Antes) -> String {
    match a {
        Antes::Nada => "n".into(),
        Antes::Valor(v) => v.to_string(),
    }
}

/// Lo que llego, comprobado contra el catalogo. None si algo no calza: no se hace nada.
#[derive(Debug, PartialEq)]
enum Orden {
    Ajustes { punto: bool, lista: Vec<(&'static str, Vec<Option<Antes>>)> },
    Limpiar { rango: Rango, ids: Vec<String> },
    Arranque { lugar: usize, activo: bool, nombre: String },
}

fn entender(a: &[String]) -> Option<Orden> {
    match a.first()?.as_str() {
        "ajustes" if a.len() == 3 => {
            let punto = match a[1].as_str() {
                "punto" => true,
                "directo" => false,
                _ => return None,
            };
            let mut lista = Vec::new();
            for x in a[2].split(',') {
                let (id, vals) = x.split_once('=')?;
                let aj = aj::buscar(id)?;
                let vals = vals.split(';').map(|v| match v {
                    "x" => Some(None),
                    "n" => Some(Some(Antes::Nada)),
                    v => v.parse::<u32>().ok().map(|n| Some(Antes::Valor(n))),
                }).collect::<Option<Vec<Option<Antes>>>>()?;
                if vals.len() != aj.acciones.len() {
                    return None;
                }
                lista.push((aj.id, vals));
            }
            Some(Orden::Ajustes { punto, lista })
        }
        "limpiar" if a.len() == 4 => {
            let n = |t: &str| if t == "x" { Some(None) } else { t.parse::<i64>().ok().map(Some) };
            Some(Orden::Limpiar { rango: Rango { desde: n(&a[1])?, hasta: n(&a[2])? }, ids: a[3].split(',').map(str::to_string).collect() })
        }
        "arranque" if a.len() == 4 => {
            let lugar = a[1].parse::<usize>().ok().filter(|l| *l < super::arranque::LUGARES.len() && super::arranque::LUGARES[*l].admin)?;
            Some(Orden::Arranque { lugar, activo: match a[2].as_str() { "1" => true, "0" => false, _ => return None }, nombre: a[3].clone() })
        }
        _ => None,
    }
}

/// `--cleaner-admin …`: hace lo pedido y termina con su codigo.
pub fn ejecutar() -> ! {
    let a: Vec<String> = std::env::args().skip_while(|a| a != BANDERA).skip(1).collect();
    let c = match entender(&a) {
        Some(o) if elevado() => hacer(o),
        _ => MAL,
    };
    std::process::exit(c as i32)
}

fn hacer(o: Orden) -> u32 {
    match o {
        Orden::Ajustes { punto, lista } => {
            if punto {
                punto_de_restauracion();
            }
            let mut bien = true;
            for (id, vals) in lista {
                let Some(a) = aj::buscar(id) else { return MAL };
                for (x, v) in a.acciones.iter().zip(vals) {
                    if let Some(v) = v.filter(|_| x.admin()) {
                        bien &= x.poner(v);
                    }
                }
            }
            if bien { 0 } else { A_MEDIAS }
        }
        Orden::Limpiar { rango, ids } => {
            let av = li::Avance::default();
            for c in li::catalogo().iter().filter(|c| c.admin && ids.contains(&c.id)) {
                let h = li::medir(c, rango, &av.parar);
                li::limpiar(c, &h, rango, &av);
            }
            (av.libres.load(std::sync::atomic::Ordering::Relaxed) >> 20).min(0xFFFE_FFFF) as u32
        }
        Orden::Arranque { lugar, activo, nombre } => if super::arranque::poner(lugar, &nombre, activo) { 0 } else { A_MEDIAS },
    }
}

fn elevado() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut t = Default::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() {
            return false;
        }
        let (mut e, mut n) = (TOKEN_ELEVATION::default(), 0u32);
        let r = GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of_val(&e) as u32, &mut n);
        let _ = CloseHandle(t);
        r.is_ok() && e.TokenIsElevated != 0
    }
}

/// Windows hace uno por dia como mucho y solo si la proteccion del sistema esta activada; si no se
/// puede, igual queda el respaldo propio de Cleaner.
fn punto_de_restauracion() {
    use windows::Win32::System::Restore::{SRSetRestorePointW, BEGIN_SYSTEM_CHANGE, MODIFY_SETTINGS, RESTOREPOINTINFOW, STATEMGRSTATUS};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        let mut i = RESTOREPOINTINFOW { dwEventType: BEGIN_SYSTEM_CHANGE, dwRestorePtType: MODIFY_SETTINGS, ..Default::default() };
        let t: Vec<u16> = "Vantel Cleaner".encode_utf16().collect();
        let mut d = [0u16; 256];
        d[..t.len()].copy_from_slice(&t);
        i.szDescription = d;
        let mut s = STATEMGRSTATUS::default();
        let _ = SRSetRestorePointW(&i, &mut s);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn v(t: &str) -> Vec<String> {
        t.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn solo_entiende_lo_del_catalogo() {
        let r = aj::Respaldo::default();
        let d = aj::buscar("diagnostico").unwrap();
        let o = orden_ajustes(&[(d, true), (aj::buscar("id_publicidad").unwrap(), true)], &r, true).unwrap();
        // Lo que es solo de la persona no se le pide al administrador.
        assert_eq!(o, "ajustes punto diagnostico=1");
        assert_eq!(entender(&v(&o)), Some(Orden::Ajustes { punto: true, lista: vec![("diagnostico", vec![Some(Antes::Valor(1))])] }));
        assert_eq!(orden_ajustes(&[(d, false)], &r, false).unwrap(), "ajustes directo diagnostico=n");
        assert!(orden_ajustes(&[(aj::buscar("id_publicidad").unwrap(), true)], &r, true).is_none());
        for mala in ["", "ajustes punto", "ajustes punto inventado=1", "ajustes punto diagnostico=1;2", "ajustes punto diagnostico=cmd", "limpiar x x", "limpiar x hola temp_win", "borrar C:\\", "arranque 99 1 x", "arranque 0 1 x"] {
            assert_eq!(entender(&v(mala)), None, "{mala}");
        }
        let r = Rango { desde: None, hasta: Some(5) };
        assert_eq!(entender(&v(&orden_limpiar(&["temp_win", "registros"], r))), Some(Orden::Limpiar { rango: r, ids: vec!["temp_win".into(), "registros".into()] }));
    }
}

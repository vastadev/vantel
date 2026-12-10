//! Asociaciones con Windows: que Vantel Notas y Vantel PDF aparezcan en "Abrir con" y se puedan
//! elegir como aplicacion predeterminada, y abrir carpetas con el explorador de Vantel.
//!
//! Todo va en HKEY_CURRENT_USER (sin permisos de administrador) y con las reglas de Windows 10/11:
//! - Vantel se registra como aplicacion con sus tipos (`RegisteredApplications` + `Capabilities`)
//!   y agrega sus ProgID a `OpenWithProgids` de cada extension. Eso NO cambia la predeterminada.
//! - Para que sea la predeterminada, la eleccion la hace la persona en el dialogo oficial de
//!   Windows ("¿Como quieres abrir los archivos .txt?" con "Usar siempre"), o en la pagina de
//!   Vantel en Configuracion > Aplicaciones predeterminadas. Windows protege esa eleccion con un
//!   hash: ningun programa puede (ni debe) escribirla por su cuenta.
//! - Carpetas: una entrada "Abrir con el explorador de Vantel" en el menu de las carpetas, y
//!   (opcional, apagado de fabrica) hacerla la accion principal al hacer doble clic en una
//!   carpeta desde el Explorador de Windows. Win+E y el escritorio siguen abriendo el de Windows.
//! - `quitar_todo` deshace todo (lo llama el desinstalador con `--restaurar`).

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

pub const PROGID_TEXTO: &str = "Vantel.Texto";
pub const PROGID_PDF: &str = "Vantel.PDF";
const APP: &str = "Software\\Vantel\\Capabilities";

/// Extensiones de texto que ofrece Vantel Notas.
pub const TEXTO: &[&str] = &["txt", "log", "md", "markdown", "ini", "cfg", "conf", "json", "jsonc", "xml", "csv", "tsv", "yaml", "yml", "toml", "srt", "vtt", "nfo", "diz"];
pub const PDF: &[&str] = &["pdf"];

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Escribe un valor de texto (nombre vacio = el valor "(predeterminado)").
fn poner(sub: &str, nombre: &str, valor: &str) -> bool {
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
            return false;
        }
        let w: Vec<u16> = valor.encode_utf16().chain([0]).collect();
        let bytes = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
        let n = HSTRING::from(nombre);
        let ok = RegSetValueExW(k, if nombre.is_empty() { PCWSTR::null() } else { PCWSTR(n.as_ptr()) }, 0, REG_SZ, Some(bytes)).is_ok();
        let _ = RegCloseKey(k);
        ok
    }
}

fn leer(sub: &str, nombre: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut tam = (buf.len() * 2) as u32;
        let n = HSTRING::from(nombre);
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(sub), if nombre.is_empty() { PCWSTR::null() } else { PCWSTR(n.as_ptr()) }, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut tam)).ok().ok()?;
        let l = buf.iter().position(|c| *c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&buf[..l]))
    }
}

fn borrar_arbol(sub: &str) {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(sub));
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(sub));
    }
}

fn borrar_valor(sub: &str, nombre: &str) {
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), 0, KEY_SET_VALUE, &mut k).is_ok() {
            let _ = RegDeleteValueW(k, &HSTRING::from(nombre));
            let _ = RegCloseKey(k);
        }
    }
}

fn avisar_a_windows() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

// ---------------------------------------------------------------------------------------------
// Tipos de archivo
// ---------------------------------------------------------------------------------------------

/// ¿Esta registrado Vantel con sus tipos (aparece en "Abrir con")?
pub fn registrado() -> bool {
    leer("Software\\RegisteredApplications", "Vantel").is_some() && leer(&format!("Software\\Classes\\{PROGID_TEXTO}\\shell\\open\\command"), "").map(|c| c.contains(&exe())).unwrap_or(false)
}

/// Registra Vantel Notas y Vantel PDF para sus extensiones (no cambia la predeterminada).
pub fn registrar() -> bool {
    let e = exe();
    if e.is_empty() {
        return false;
    }
    let mut ok = true;
    for (progid, nombre, arg, icono, lista) in [(PROGID_TEXTO, "Documento de texto (Vantel Notas)", "--notas", 0, TEXTO), (PROGID_PDF, "Documento PDF (Vantel PDF)", "--pdf", 0, PDF)] {
        let base = format!("Software\\Classes\\{progid}");
        ok &= poner(&base, "", crate::i18n::tr(nombre));
        ok &= poner(&format!("{base}\\DefaultIcon"), "", &format!("\"{e}\",{icono}"));
        ok &= poner(&format!("{base}\\shell\\open\\command"), "", &format!("\"{e}\" {arg} \"%1\""));
        for x in lista {
            ok &= poner(&format!("Software\\Classes\\.{x}\\OpenWithProgids"), progid, "");
            ok &= poner(&format!("{APP}\\FileAssociations"), &format!(".{x}"), progid);
        }
    }
    // "Abrir con" > Vantel (por nombre de exe) y la ficha de la aplicacion.
    ok &= poner("Software\\Classes\\Applications\\vantel.exe", "FriendlyAppName", "Vantel");
    ok &= poner("Software\\Classes\\Applications\\vantel.exe\\shell\\open\\command", "", &format!("\"{e}\" --notas \"%1\""));
    for x in TEXTO.iter().chain(PDF) {
        ok &= poner("Software\\Classes\\Applications\\vantel.exe\\SupportedTypes", &format!(".{x}"), "");
    }
    ok &= poner(APP, "ApplicationName", "Vantel");
    ok &= poner(APP, "ApplicationDescription", crate::i18n::tr("Barra, explorador de archivos, notas y visor de PDF."));
    ok &= poner("Software\\RegisteredApplications", "Vantel", APP);
    avisar_a_windows();
    ok
}

/// Quita el registro de tipos (Windows vuelve a ofrecer la aplicacion anterior).
pub fn quitar_tipos() {
    for (progid, lista) in [(PROGID_TEXTO, TEXTO), (PROGID_PDF, PDF)] {
        borrar_arbol(&format!("Software\\Classes\\{progid}"));
        for x in lista {
            borrar_valor(&format!("Software\\Classes\\.{x}\\OpenWithProgids"), progid);
        }
    }
    borrar_arbol("Software\\Classes\\Applications\\vantel.exe");
    borrar_arbol("Software\\Vantel\\Capabilities");
    borrar_valor("Software\\RegisteredApplications", "Vantel");
    avisar_a_windows();
}

/// ¿Que aplicacion abre hoy una extension? (texto para mostrar; "Vantel" si es la nuestra).
pub fn quien_abre(ext: &str) -> String {
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, ASSOCSTR_PROGID};
    unsafe {
        let x = HSTRING::from(format!(".{ext}"));
        let mut buf = vec![0u16; 512];
        let mut n = buf.len() as u32;
        if AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, &x, None, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
            let p = String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]);
            if p == PROGID_TEXTO || p == PROGID_PDF {
                return "Vantel".into();
            }
        }
        let mut n = buf.len() as u32;
        if AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, &x, None, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
            return String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]);
        }
    }
    crate::i18n::tr("(ninguna)").into()
}

/// Abre el dialogo oficial de Windows para elegir con que se abren los archivos `.ext`
/// (con "Usar siempre esta aplicacion"). Registra Vantel antes, para que aparezca.
pub fn elegir_predeterminada(ext: &str) {
    use windows::Win32::UI::Shell::{SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_FORCE_REGISTRATION, OAIF_REGISTER_EXT, OPENASINFO};
    if !registrado() {
        registrar();
    }
    let clase = HSTRING::from(format!(".{ext}"));
    let info = OPENASINFO { pcszFile: PCWSTR(clase.as_ptr()), pcszClass: PCWSTR(clase.as_ptr()), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION };
    unsafe {
        let _ = SHOpenWithDialog(None, &info);
    }
}

/// Abre la pagina de Vantel en Configuracion > Aplicaciones > Aplicaciones predeterminadas.
pub fn abrir_pagina_windows() {
    if !registrado() {
        registrar();
    }
    crate::abrir("explorer.exe", "ms-settings:defaultapps?registeredAppUser=Vantel");
}

// ---------------------------------------------------------------------------------------------
// Carpetas
// ---------------------------------------------------------------------------------------------

const MENU_CARPETA: &str = "Software\\Classes\\Directory\\shell\\VantelExplorador";
const MENU_UNIDAD: &str = "Software\\Classes\\Drive\\shell\\VantelExplorador";
const MENU_FONDO: &str = "Software\\Classes\\Directory\\Background\\shell\\VantelExplorador";

pub fn menu_carpetas() -> bool {
    leer(&format!("{MENU_CARPETA}\\command"), "").is_some()
}

/// Agrega (o quita) "Abrir con el explorador de Vantel" al menu de carpetas y unidades.
pub fn fijar_menu_carpetas(si: bool) {
    if si {
        let e = exe();
        for (k, arg) in [(MENU_CARPETA, "%1"), (MENU_UNIDAD, "%1"), (MENU_FONDO, "%V")] {
            poner(k, "", crate::i18n::tr("Abrir con el explorador de Vantel"));
            poner(k, "Icon", &format!("\"{e}\",0"));
            poner(&format!("{k}\\command"), "", &format!("\"{e}\" --explorador \"{arg}\""));
        }
    } else {
        fijar_carpetas_predeterminadas(false);
        for k in [MENU_CARPETA, MENU_UNIDAD, MENU_FONDO] {
            borrar_arbol(k);
        }
    }
    avisar_a_windows();
}

pub fn carpetas_predeterminadas() -> bool {
    leer("Software\\Classes\\Directory\\shell", "").as_deref() == Some("VantelExplorador")
}

/// Hace que el doble clic en una carpeta (desde el Explorador de Windows) abra el de Vantel.
/// Solo cambia la accion principal de carpetas y unidades del usuario; se deshace al apagarlo.
pub fn fijar_carpetas_predeterminadas(si: bool) {
    if si {
        if !menu_carpetas() {
            fijar_menu_carpetas(true);
        }
        poner("Software\\Classes\\Directory\\shell", "", "VantelExplorador");
        poner("Software\\Classes\\Drive\\shell", "", "VantelExplorador");
    } else {
        for k in ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"] {
            if leer(k, "").as_deref() == Some("VantelExplorador") {
                borrar_valor(k, "");
            }
        }
    }
    avisar_a_windows();
}

/// Deshace todo lo de este modulo (desinstalar o `--restaurar`).
pub fn quitar_todo() {
    fijar_carpetas_predeterminadas(false);
    fijar_menu_carpetas(false);
    quitar_tipos();
}

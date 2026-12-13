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

/// Nombre de los lanzadores. Windows agrupa «Abrir con» por ejecutable: si Notas y PDF fueran
/// el mismo `vantel.exe`, saldria una sola entrada (o ninguna). Cada uno es un enlace duro a
/// `vantel.exe` (no ocupa espacio) y `main` sabe por el nombre que debe abrir.
pub const EXE_NOTAS: &str = "VantelNotas.exe";
pub const EXE_PDF: &str = "VantelPDF.exe";
pub const EXE_ARCHIVOS: &str = "VantelArchivos.exe";
pub const EXE_TAREAS: &str = "VantelTareas.exe";
pub const EXE_DESINSTALADOR: &str = "VantelDesinstalador.exe";
pub const EXE_ACTUALIZADOR: &str = "VantelActualizador.exe";

/// Cada app de la suite corre con su propio nombre de exe (enlace duro a vantel.exe): asi la
/// barra, el dock y el administrador de tareas la muestran aparte y con su icono.
/// (bandera, exe, recurso de icono, id de app para Windows, icono RGBA 96x96)
pub const APPS: [(&str, &str, u16, &str, &[u8]); 6] = [
    ("--explorador", EXE_ARCHIVOS, 2, "Capataz.Vantel.Archivos", include_bytes!("../assets/logo/apps/rgba/vantel-explorador-96.rgba")),
    ("--notas", EXE_NOTAS, 3, "Capataz.Vantel.Notas", include_bytes!("../assets/logo/apps/rgba/vantel-notas-96.rgba")),
    ("--pdf", EXE_PDF, 4, "Capataz.Vantel.PDF", include_bytes!("../assets/logo/apps/rgba/vantel-pdf-96.rgba")),
    ("--tareas", EXE_TAREAS, 5, "Capataz.Vantel.Tareas", include_bytes!("../assets/logo/apps/rgba/vantel-tareas-96.rgba")),
    ("--desinstalador", EXE_DESINSTALADOR, 6, "Capataz.Vantel.Desinstalador", include_bytes!("../assets/logo/apps/rgba/vantel-desinstalador-96.rgba")),
    ("--actualizador", EXE_ACTUALIZADOR, 7, "Capataz.Vantel.Actualizador", include_bytes!("../assets/logo/apps/rgba/vantel-actualizador-96.rgba")),
];

/// Icono RGBA 96x96 de Vantel (para lo que no es una app de la suite).
pub const RGBA_VANTEL: &[u8] = include_bytes!("../assets/logo/apps/rgba/vantel-vantel-96.rgba");

/// Exe con el que lanzar una app de la suite (su lanzador, o vantel.exe si no existe).
pub fn exe_para(bandera: &str) -> std::path::PathBuf {
    let yo = std::env::current_exe().unwrap_or_default();
    APPS.iter().find(|a| a.0 == bandera).and_then(|a| lanzador(a.1)).filter(|p| p.exists()).unwrap_or(yo)
}

/// Lanza una app de la suite con su propio exe.
pub fn lanzar(bandera: &str, args: &[&std::ffi::OsStr]) -> bool {
    std::process::Command::new(exe_para(bandera)).arg(bandera).args(args).spawn().is_ok()
}

/// Datos de la app de la suite a la que pertenece un exe (por su nombre de archivo).
pub fn app_de_exe(ruta: &str) -> Option<&'static (&'static str, &'static str, u16, &'static str, &'static [u8])> {
    let n = std::path::Path::new(ruta).file_name()?.to_string_lossy().to_lowercase();
    APPS.iter().find(|a| a.1.to_lowercase() == n)
}

/// Icono RGBA 96x96 que corresponde a un exe de Vantel (None si no es de Vantel).
pub fn rgba_de_exe(ruta: &str) -> Option<&'static [u8]> {
    if let Some(a) = app_de_exe(ruta) {
        return Some(a.4);
    }
    std::path::Path::new(ruta).file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("vantel.exe")).then_some(RGBA_VANTEL)
}

/// El icono RGBA de un exe de Vantel, con alfa premultiplicado (BGRA si `bgra`).
pub fn rgba_premultiplicado(px: &[u8], bgra: bool) -> Vec<u8> {
    let mut b = px.to_vec();
    for p in b.chunks_exact_mut(4) {
        if bgra {
            p.swap(0, 2);
        }
        let a = p[3] as u32;
        for c in p.iter_mut().take(3) {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
    b
}

/// Id de app y recurso de icono de este proceso, segun la bandera con que se abrio.
pub fn app_de_este_proceso() -> Option<&'static (&'static str, &'static str, u16, &'static str, &'static [u8])> {
    let args: Vec<String> = std::env::args().collect();
    APPS.iter().find(|a| args.iter().any(|x| x == a.0)).or_else(|| app_de_exe(&std::env::current_exe().ok()?.to_string_lossy()))
}

/// Ruta de un lanzador (junto a vantel.exe).
fn lanzador(nombre: &str) -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join(nombre))
}

/// Crea o rehace los lanzadores si faltan o quedaron de una version anterior.
pub fn asegurar_lanzadores() -> bool {
    let Ok(origen) = std::env::current_exe() else { return false };
    let Ok(m0) = std::fs::metadata(&origen) else { return false };
    let mut ok = true;
    for n in APPS.iter().map(|a| a.1) {
        let Some(dest) = lanzador(n) else { return false };
        if dest == origen {
            continue;
        }
        let igual = std::fs::metadata(&dest).map(|m| m.len() == m0.len() && m.modified().ok() == m0.modified().ok()).unwrap_or(false);
        if igual {
            continue;
        }
        // Si esta en uso no se puede borrar: se aparta y se crea el nuevo.
        if std::fs::remove_file(&dest).is_err() && dest.exists() {
            let _ = std::fs::rename(&dest, dest.with_extension(format!("{}.viejo", std::process::id())));
        }
        if std::fs::hard_link(&origen, &dest).is_err() && std::fs::copy(&origen, &dest).is_err() {
            crate::config::log(&format!("Asociaciones: no se pudo crear {n}"));
            ok = false;
        }
    }
    ok
}

/// Que hace un exe segun su nombre: Some("--notas") o Some("--pdf") si es un lanzador.
pub fn modo_por_nombre() -> Option<&'static str> {
    let e = std::env::current_exe().ok()?;
    let n = e.file_name()?.to_string_lossy().to_lowercase();
    APPS.iter().find(|a| a.1.to_lowercase() == n).map(|a| a.0)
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
    let Some(l) = lanzador(EXE_NOTAS) else { return false };
    leer("Software\\RegisteredApplications", "Vantel").is_some() && leer(&format!("Software\\Classes\\{PROGID_TEXTO}\\shell\\open\\command"), "").map(|c| c.contains(&l.display().to_string())).unwrap_or(false)
}

/// Registra Vantel Notas y Vantel PDF para sus extensiones (no cambia la predeterminada).
pub fn registrar() -> bool {
    let e = exe();
    if e.is_empty() || !asegurar_lanzadores() {
        return false;
    }
    let mut ok = true;
    // Registro viejo (un solo exe para todo): se quita.
    borrar_arbol("Software\\Classes\\Applications\\vantel.exe");
    for (progid, nombre, app, lanz, lista) in [(PROGID_TEXTO, "Documento de texto (Vantel Notas)", "Vantel Notas", EXE_NOTAS, TEXTO), (PROGID_PDF, "Documento PDF (Vantel PDF)", "Vantel PDF", EXE_PDF, PDF)] {
        let l = lanzador(lanz).map(|p| p.display().to_string()).unwrap_or_default();
        let base = format!("Software\\Classes\\{progid}");
        ok &= poner(&base, "", crate::i18n::tr(nombre));
        ok &= poner(&format!("{base}\\DefaultIcon"), "", &format!("\"{l}\",0"));
        ok &= poner(&format!("{base}\\Application"), "ApplicationName", app);
        ok &= poner(&format!("{base}\\Application"), "ApplicationCompany", "Vantel");
        ok &= poner(&format!("{base}\\shell\\open"), "FriendlyAppName", app);
        ok &= poner(&format!("{base}\\shell\\open\\command"), "", &format!("\"{l}\" \"%1\""));
        // "Abrir con" > Vantel Notas / Vantel PDF (por nombre de exe) y la ficha de la aplicacion.
        let ap = format!("Software\\Classes\\Applications\\{lanz}");
        ok &= poner(&ap, "FriendlyAppName", app);
        ok &= poner(&format!("{ap}\\DefaultIcon"), "", &format!("\"{l}\",0"));
        ok &= poner(&format!("{ap}\\shell\\open\\command"), "", &format!("\"{l}\" \"%1\""));
        let cap = format!("Software\\Vantel\\{}\\Capabilities", lanz.trim_end_matches(".exe"));
        ok &= poner(&cap, "ApplicationName", app);
        ok &= poner(&cap, "ApplicationDescription", crate::i18n::tr(nombre));
        for x in lista {
            ok &= poner(&format!("Software\\Classes\\.{x}\\OpenWithProgids"), progid, "");
            ok &= poner(&format!("{ap}\\SupportedTypes"), &format!(".{x}"), "");
            ok &= poner(&format!("{cap}\\FileAssociations"), &format!(".{x}"), progid);
            ok &= poner(&format!("{APP}\\FileAssociations"), &format!(".{x}"), progid);
        }
        ok &= poner("Software\\RegisteredApplications", app, &cap);
    }
    ok &= poner(APP, "ApplicationName", "Vantel");
    ok &= poner(APP, "ApplicationDescription", crate::i18n::tr("Barra, explorador de archivos, notas y visor de PDF."));
    ok &= poner("Software\\RegisteredApplications", "Vantel", APP);
    avisar_a_windows();
    ok
}

/// Si ya estaba registrado, rehace lanzadores y rutas (por si Vantel se actualizo o se movio).
pub fn revisar_al_iniciar() {
    if leer("Software\\RegisteredApplications", "Vantel").is_some() && !registrado() {
        registrar();
    } else {
        // Los lanzadores tambien dan nombre e icono propio a cada app de la suite.
        asegurar_lanzadores();
    }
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
    for (lanz, app) in [(EXE_NOTAS, "Vantel Notas"), (EXE_PDF, "Vantel PDF")] {
        borrar_arbol(&format!("Software\\Classes\\Applications\\{lanz}"));
        borrar_arbol(&format!("Software\\Vantel\\{}", lanz.trim_end_matches(".exe")));
        borrar_valor("Software\\RegisteredApplications", app);
        if let Some(l) = lanzador(lanz) {
            let _ = std::fs::remove_file(l);
        }
    }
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

fn urlencode(s: &str) -> String {
    s.replace(' ', "%20")
}

/// Abre la pagina de Vantel en Configuracion > Aplicaciones > Aplicaciones predeterminadas.
pub fn abrir_pagina_windows(app: &str) {
    if !registrado() {
        registrar();
    }
    crate::abrir("explorer.exe", &format!("ms-settings:defaultapps?registeredAppUser={}", urlencode(app)));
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

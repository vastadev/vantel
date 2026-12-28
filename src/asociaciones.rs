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
//! - Carpetas: una entrada "Abrir con Vantel Archivos" en el menu de las carpetas. Usar
//!   Vantel en lugar del Explorador de Windows: ver `explorador_windows`.
//! - `quitar_todo` deshace todo (lo llama el desinstalador con `--restaurar`).

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

pub const PROGID_TEXTO: &str = "Vantel.Texto";
pub const PROGID_PDF: &str = "Vantel.PDF";
const APP: &str = "Software\\Vantel\\Capabilities";

/// Extensiones de texto que ofrece Vantel Notas.
pub const TEXTO: &[&str] = &["txt", "log", "md", "markdown", "ini", "cfg", "conf", "json", "jsonc", "xml", "csv", "tsv", "yaml", "yml", "toml", "srt", "vtt", "nfo", "diz"];
pub const PDF: &[&str] = &["pdf", "cbz"];
pub const PROGID_CORREO: &str = "Vantel.Correo";
pub const CORREO: &[&str] = &["eml"];
pub const PROGID_VIDEO: &str = "Vantel.Video";
pub const PROGID_IMAGENES: &str = "Vantel.Imagenes";
pub const PROGID_MUSICA: &str = "Vantel.Musica";
pub const PROGID_DESCARGAS: &str = "Vantel.Torrent";
/// Enlaces «magnet:» (en Windows, un protocolo se registra como un tipo mas).
const PROGID_MAGNET: &str = "Vantel.Magnet";
pub const TORRENT: &[&str] = &["torrent"];
pub const VIDEO: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "m4v", "wmv", "mpg", "mpeg", "ts", "m2ts", "3gp"];
pub const MUSICA: &[&str] = &["mp3", "flac", "m4a", "aac", "wav", "wma", "ogg", "opus"];
/// (progid, descripcion, nombre de la app, exe, extensiones).
pub const TIPOS: [(&str, &str, &str, &str, &[&str]); 7] = [
    (PROGID_TEXTO, "Documento de texto (Vantel Notas)", "Vantel Notas", EXE_NOTAS, TEXTO),
    (PROGID_PDF, "Documento PDF (Vantel PDF)", "Vantel PDF", EXE_PDF, PDF),
    (PROGID_VIDEO, "Video (Vantel Video)", "Vantel Video", EXE_VIDEO, VIDEO),
    (PROGID_IMAGENES, "Imagen (Vantel Imágenes)", "Vantel Imágenes", EXE_IMAGENES, crate::visor::EXTENSIONES),
    (PROGID_MUSICA, "Música (Vantel Música)", "Vantel Música", EXE_MUSICA, MUSICA),
    (PROGID_CORREO, "Correo guardado (Vantel Mail)", "Vantel Mail", EXE_MAIL, CORREO),
    (PROGID_DESCARGAS, "Torrent (Vantel Descargas)", "Vantel Descargas", EXE_DESCARGAS, TORRENT),
];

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
pub const EXE_CLEANER: &str = "VantelCleaner.exe";
/// Hasta la 2.9 eran apps aparte; ahora son paginas de Cleaner y sus lanzadores se borran.
pub const EXES_VIEJOS: [&str; 2] = ["VantelDesinstalador.exe", "VantelActualizador.exe"];
pub const EXE_DESCARGAS: &str = "VantelDescargas.exe";
pub const EXE_VIDEO: &str = "VantelVideo.exe";
pub const EXE_MUSICA: &str = "VantelMusica.exe";
pub const EXE_MAIL: &str = "VantelMail.exe";
pub const EXE_IMAGENES: &str = "VantelImagenes.exe";

/// Cada app de la suite corre con su propio nombre de exe (enlace duro a vantel.exe): asi la
/// barra, el dock y el administrador de tareas la muestran aparte y con su icono.
/// (bandera, exe, recurso de icono, id de app para Windows, icono RGBA 96x96)
pub const APPS: [(&str, &str, u16, &str, &[u8]); 10] = [
    ("--explorador", EXE_ARCHIVOS, 2, "Capataz.Vantel.Archivos", include_bytes!("../assets/logo/apps/rgba/vantel-explorador-96.rgba")),
    ("--notas", EXE_NOTAS, 3, "Capataz.Vantel.Notas", include_bytes!("../assets/logo/apps/rgba/vantel-notas-96.rgba")),
    ("--pdf", EXE_PDF, 4, "Capataz.Vantel.PDF", include_bytes!("../assets/logo/apps/rgba/vantel-pdf-96.rgba")),
    ("--tareas", EXE_TAREAS, 5, "Capataz.Vantel.Tareas", include_bytes!("../assets/logo/apps/rgba/vantel-tareas-96.rgba")),
    ("--cleaner", EXE_CLEANER, 6, "Capataz.Vantel.Cleaner", include_bytes!("../assets/logo/apps/rgba/vantel-cleaner-96.rgba")),
    ("--descargas", EXE_DESCARGAS, 8, "Capataz.Vantel.Descargas", include_bytes!("../assets/logo/apps/rgba/vantel-descargas-96.rgba")),
    ("--video", EXE_VIDEO, 9, "Capataz.Vantel.Video", include_bytes!("../assets/logo/apps/rgba/vantel-video-96.rgba")),
    ("--musica", EXE_MUSICA, 10, "Capataz.Vantel.Musica", include_bytes!("../assets/logo/apps/rgba/vantel-musica-96.rgba")),
    ("--mail", EXE_MAIL, 11, "Capataz.Vantel.Mail", include_bytes!("../assets/logo/apps/rgba/vantel-mail-96.rgba")),
    ("--imagenes", EXE_IMAGENES, 12, "Capataz.Vantel.Imagenes", include_bytes!("../assets/logo/apps/rgba/vantel-imagenes-96.rgba")),
];

/// Nombre de cada app de la suite, como debe verse en Windows.
pub fn nombre_app(exe: &str) -> Option<&'static str> {
    let n = std::path::Path::new(exe).file_name()?.to_string_lossy().to_lowercase();
    [(EXE_PDF, "Vantel PDF"), (EXE_NOTAS, "Vantel Notas"), (EXE_ARCHIVOS, "Vantel Archivos"), (EXE_TAREAS, "Vantel Monitor"), (EXE_CLEANER, "Vantel Cleaner"), (EXE_DESCARGAS, "Vantel Descargas"), (EXE_VIDEO, "Vantel Video"), (EXE_MUSICA, "Vantel Música"), (EXE_MAIL, "Vantel Mail"), (EXE_IMAGENES, "Vantel Imágenes")].into_iter().find(|a| n == a.0.to_lowercase() || n == a.0.to_lowercase().trim_end_matches(".exe")).map(|a| crate::i18n::tr(a.1))
}

/// Donde esta el icono de un lanzador, como lo pide el registro. Todos son el mismo archivo con los
/// iconos de todas las apps: el «,0» de antes daba siempre el de Vantel. En negativo va el recurso.
fn icono_registro(exe: &str) -> String {
    let l = lanzador(exe).map(|p| p.display().to_string()).unwrap_or_default();
    format!("\"{l}\",-{}", APPS.iter().find(|a| a.1 == exe).map_or(1, |a| a.2))
}

/// La app de Vantel (su exe) que abre hoy esa extension al hacer doble clic, si es una de las nuestras.
pub fn app_que_abre(ext: &str) -> Option<&'static str> {
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_PROGID};
    let x = HSTRING::from(format!(".{ext}"));
    let mut buf = [0u16; 512];
    let mut n = buf.len() as u32;
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, &x, None, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).ok().ok()? };
    let p = String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]);
    // Elegida en «Abrir con», Windows la anota como «Applications\VantelVideo.exe».
    TIPOS.iter().find(|t| t.0 == p || p.strip_prefix("Applications\\").is_some_and(|e| e.eq_ignore_ascii_case(t.3))).map(|t| t.3)
}

/// Le dice a Windows como se llama cada app («Abrir con»). Todas son el mismo archivo con otro
/// nombre, y sin esto salian todas como «Vantel».
pub fn nombrar_lanzadores() {
    for (_, exe, ..) in APPS.into_iter().filter(|a| activa(a.1)) {
        let ap = format!("Software\\Classes\\Applications\\{exe}");
        if let Some(n) = nombre_app(exe) {
            let icono = icono_registro(exe);
            if leer(&ap, "FriendlyAppName").as_deref() != Some(n) || leer(&format!("{ap}\\DefaultIcon"), "").as_deref() != Some(icono.as_str()) {
                poner(&ap, "FriendlyAppName", n);
                poner(&format!("{ap}\\DefaultIcon"), "", &icono);
            }
        }
    }
}

/// El nombre e icono de una ventana de la suite en la barra de tareas de Windows.
pub fn nombrar_ventana(h: windows::Win32::Foundation::HWND) {
    use windows::core::{GUID, PROPVARIANT};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
    let Some(app) = app_de_este_proceso() else { return };
    let (Some(nombre), Ok(exe)) = (nombre_app(app.1), std::env::current_exe()) else { return };
    unsafe {
        let Ok(ps) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(h) else { return };
        let clave = |pid: u32| PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid };
        // 2 = orden para abrirla, 4 = nombre, 5 = id de la app (va al final: con el se aplican las otras).
        for (pid, v) in [(2, format!("\"{}\" {}", exe.display(), app.0)), (4, nombre.to_string()), (5, app.3.to_string())] {
            let _ = ps.SetValue(&clave(pid), &PROPVARIANT::from(v.as_str()));
        }
        let _ = ps.Commit();
    }
}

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
    for n in EXES_VIEJOS {
        if let Some(l) = lanzador(n).filter(|l| l.exists() && *l != origen) {
            if std::fs::remove_file(&l).is_err() {
                let _ = std::fs::rename(&l, l.with_extension(format!("{}.viejo", std::process::id())));
            }
            borrar_arbol(&format!("Software\\Classes\\Applications\\{n}"));
        }
    }
    for n in APPS.iter().filter(|a| crate::modulos::instalada(a.0)).map(|a| a.1) {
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
/// Un valor sin datos (REG_NONE), como pide Windows en `OpenWithProgids`.
fn poner_marca(sub: &str, nombre: &str) -> bool {
    unsafe {
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(sub), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None).is_err() {
            return false;
        }
        let ok = RegSetValueExW(k, &HSTRING::from(nombre), 0, REG_NONE, None).is_ok();
        let _ = RegCloseKey(k);
        ok
    }
}

pub(crate) fn poner(sub: &str, nombre: &str, valor: &str) -> bool {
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

/// La app de ese exe esta instalada y activa (ver `modulos`).
fn activa(exe: &str) -> bool {
    APPS.iter().find(|a| a.1 == exe).is_none_or(|a| crate::modulos::activa(a.0))
}

/// ¿Esta registrado Vantel con los tipos de sus apps activas (aparece en "Abrir con")?
pub fn registrado() -> bool {
    leer("Software\\RegisteredApplications", "Vantel").is_some()
        && TIPOS.iter().filter(|t| activa(t.3)).all(|t| {
            let orden = leer(&format!("Software\\Classes\\{}\\shell\\open\\command", t.0), "");
            leer("Software\\RegisteredApplications", t.2).is_some()
                && leer(&format!("Software\\Classes\\{}\\DefaultIcon", t.0), "").as_deref() == Some(icono_registro(t.3).as_str())
                && lanzador(t.3).is_some_and(|l| orden.is_some_and(|o| o.contains(&l.display().to_string())))
        })
}

/// Las apps que no estan activas salen de «Abrir con», y las que no estan instaladas pierden su exe.
/// Las que volvieron se registran otra vez, si la persona dejo a Vantel en «Abrir con».
pub fn ajustar_a_modulos() {
    let ofrecido = leer("Software\\RegisteredApplications", "Vantel").is_some();
    let mut cambio = false;
    for (bandera, exe, ..) in APPS {
        let base = format!("Software\\Classes\\Applications\\{exe}");
        if !activa(exe) {
            for t in TIPOS.iter().filter(|t| t.3 == exe) {
                cambio |= leer(&format!("Software\\Classes\\{}", t.0), "").is_some();
                quitar_tipo(t);
            }
            borrar_arbol(&base);
        }
        if !crate::modulos::instalada(bandera) {
            if let Some(l) = lanzador(exe).filter(|l| l.exists() && std::env::current_exe().ok().as_ref() != Some(l)) {
                // Abierta en este momento: se aparta y se borra en el proximo arranque.
                if std::fs::remove_file(&l).is_err() {
                    let _ = std::fs::rename(&l, l.with_extension(format!("{}.viejo", std::process::id())));
                }
            }
        }
    }
    if ofrecido && !registrado() {
        registrar();
    } else {
        asegurar_lanzadores();
        if cambio {
            avisar_a_windows();
        }
    }
    nombrar_lanzadores();
}

/// Quita del registro todo lo de un tipo de `TIPOS`.
fn quitar_tipo((progid, _, app, lanz, lista): &(&str, &str, &str, &str, &[&str])) {
    borrar_arbol(&format!("Software\\Classes\\{progid}"));
    for x in *lista {
        borrar_valor(&format!("Software\\Classes\\.{x}\\OpenWithProgids"), progid);
        if leer(&format!("{APP}\\FileAssociations"), &format!(".{x}")).as_deref() == Some(progid) {
            borrar_valor(&format!("{APP}\\FileAssociations"), &format!(".{x}"));
        }
    }
    borrar_arbol(&format!("Software\\Classes\\Applications\\{lanz}"));
    borrar_arbol(&format!("Software\\Vantel\\{}", lanz.trim_end_matches(".exe")));
    borrar_valor("Software\\RegisteredApplications", app);
    if *progid == PROGID_DESCARGAS {
        borrar_arbol(&format!("Software\\Classes\\{PROGID_MAGNET}"));
        if leer("Software\\Classes\\magnet\\shell\\open\\command", "").is_some_and(|c| c.contains("VantelDescargas")) {
            borrar_arbol("Software\\Classes\\magnet");
        }
        if leer("Software\\Classes\\.torrent", "").as_deref() == Some(PROGID_DESCARGAS) {
            borrar_valor("Software\\Classes\\.torrent", "");
        }
    }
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
    for (progid, nombre, app, lanz, lista) in TIPOS.into_iter().filter(|t| activa(t.3)) {
        let l = lanzador(lanz).map(|p| p.display().to_string()).unwrap_or_default();
        let base = format!("Software\\Classes\\{progid}");
        ok &= poner(&base, "", crate::i18n::tr(nombre));
        ok &= poner(&format!("{base}\\DefaultIcon"), "", &icono_registro(lanz));
        ok &= poner(&format!("{base}\\Application"), "ApplicationName", app);
        ok &= poner(&format!("{base}\\Application"), "ApplicationCompany", "Vantel");
        ok &= poner(&format!("{base}\\shell\\open"), "FriendlyAppName", app);
        ok &= poner(&format!("{base}\\shell\\open\\command"), "", &format!("\"{l}\" \"%1\""));
        // "Abrir con" > Vantel Notas / Vantel PDF (por nombre de exe) y la ficha de la aplicacion.
        let ap = format!("Software\\Classes\\Applications\\{lanz}");
        ok &= poner(&ap, "FriendlyAppName", app);
        ok &= poner(&format!("{ap}\\DefaultIcon"), "", &icono_registro(lanz));
        ok &= poner(&format!("{ap}\\shell\\open\\command"), "", &format!("\"{l}\" \"%1\""));
        let cap = format!("Software\\Vantel\\{}\\Capabilities", lanz.trim_end_matches(".exe"));
        ok &= poner(&cap, "ApplicationName", app);
        ok &= poner(&cap, "ApplicationDescription", crate::i18n::tr(nombre));
        for x in lista {
            ok &= poner_marca(&format!("Software\\Classes\\.{x}\\OpenWithProgids"), progid);
            ok &= poner(&format!("{ap}\\SupportedTypes"), &format!(".{x}"), "");
            ok &= poner(&format!("{cap}\\FileAssociations"), &format!(".{x}"), progid);
            ok &= poner(&format!("{APP}\\FileAssociations"), &format!(".{x}"), progid);
        }
        ok &= poner("Software\\RegisteredApplications", app, &cap);
    }
    // Enlaces magnet: de las paginas.
    if let Some(l) = lanzador(EXE_DESCARGAS).filter(|_| activa(EXE_DESCARGAS)) {
        let base = format!("Software\\Classes\\{PROGID_MAGNET}");
        ok &= poner(&base, "", crate::i18n::tr("Enlace magnet (Vantel Descargas)"));
        ok &= poner(&base, "URL Protocol", "");
        ok &= poner(&format!("{base}\\DefaultIcon"), "", &icono_registro(EXE_DESCARGAS));
        ok &= poner(&format!("{base}\\shell\\open\\command"), "", &format!("\"{}\" \"%1\"", l.display()));
        let cap = format!("Software\\Vantel\\{}\\Capabilities", EXE_DESCARGAS.trim_end_matches(".exe"));
        ok &= poner(&format!("{cap}\\URLAssociations"), "magnet", PROGID_MAGNET);
        // Si nadie los abre hoy, los toma Vantel. Si ya hay un programa, se respeta.
        if sin_dueno("magnet") {
            for (n, v) in [("", "URL:Magnet"), ("URL Protocol", "")] {
                ok &= poner("Software\\Classes\\magnet", n, v);
            }
            ok &= poner("Software\\Classes\\magnet\\shell\\open\\command", "", &format!("\"{}\" \"%1\"", l.display()));
        }
        if sin_dueno(".torrent") {
            ok &= poner("Software\\Classes\\.torrent", "", PROGID_DESCARGAS);
        }
    }
    ok &= poner(APP, "ApplicationName", "Vantel");
    ok &= poner(APP, "ApplicationDescription", crate::i18n::tr("Barra, explorador de archivos, notas y PDF."));
    ok &= poner("Software\\RegisteredApplications", "Vantel", APP);
    avisar_a_windows();
    ok
}

/// Nadie en este equipo abre esa extension o protocolo.
fn sin_dueno(clase: &str) -> bool {
    let k = HSTRING::from(if clase.starts_with('.') { clase.to_string() } else { format!("{clase}\\shell\\open\\command") });
    unsafe {
        let mut b = [0u16; 400];
        let mut n = std::mem::size_of_val(&b) as u32;
        let r = RegGetValueW(HKEY_CLASSES_ROOT, &k, PCWSTR::null(), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n));
        r.is_err() || b[0] == 0 || String::from_utf16_lossy(&b).contains("Vantel")
    }
}

/// Si ya estaba registrado, rehace lanzadores y rutas (por si Vantel se actualizo o se movio).
pub fn revisar_al_iniciar() {
    // La primera vez se ofrece solo en «Abrir con» (no cambia que programa abre cada cosa). Si la
    // persona lo quita despues en Ajustes, no se vuelve a poner.
    let nunca = leer("Software\\Vantel", "Ofrecido").is_none();
    if (nunca || leer("Software\\RegisteredApplications", "Vantel").is_some()) && !registrado() {
        registrar();
        poner("Software\\Vantel", "Ofrecido", "1");
    } else {
        // Los lanzadores tambien dan nombre e icono propio a cada app de la suite.
        asegurar_lanzadores();
    }
    nombrar_lanzadores();
    // El texto del clic derecho en carpetas sigue el nombre de la app y el idioma.
    let texto = crate::i18n::tr("Abrir con Vantel Archivos");
    for k in [MENU_CARPETA, MENU_UNIDAD, MENU_FONDO] {
        if leer(k, "").is_some_and(|t| t != texto) {
            poner(k, "", texto);
        }
    }
}

/// Quita el registro de tipos (Windows vuelve a ofrecer la aplicacion anterior).
pub fn quitar_tipos() {
    for t in &TIPOS {
        quitar_tipo(t);
        if let Some(l) = lanzador(t.3) {
            let _ = std::fs::remove_file(l);
        }
    }
    borrar_arbol("Software\\Classes\\Applications\\vantel.exe");
    borrar_arbol("Software\\Vantel\\Capabilities");
    borrar_valor("Software\\RegisteredApplications", "Vantel");
    avisar_a_windows();
}

/// ¿Que aplicacion abre hoy una extension? (texto para mostrar; "Vantel" si es la nuestra).
pub fn quien_abre(ext: &str) -> String {
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME};
    unsafe {
        let x = HSTRING::from(format!(".{ext}"));
        let mut buf = vec![0u16; 512];
        if app_que_abre(ext).is_some() {
            return "Vantel".into();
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
    crate::clima::codificar(s)
}

/// Abre la pagina de Vantel en Configuracion > Aplicaciones > Aplicaciones predeterminadas.
pub fn abrir_pagina_windows(app: &str) {
    if !registrado() {
        registrar();
    }
    crate::abrir(&format!("ms-settings:defaultapps?registeredAppUser={}", urlencode(app)), "");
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

/// Agrega (o quita) "Abrir con Vantel Archivos" al menu de carpetas y unidades.
pub fn fijar_menu_carpetas(si: bool) {
    if si {
        let e = exe();
        for (k, arg) in [(MENU_CARPETA, "%1"), (MENU_UNIDAD, "%1"), (MENU_FONDO, "%V")] {
            poner(k, "", crate::i18n::tr("Abrir con Vantel Archivos"));
            poner(k, "Icon", &format!("\"{e}\",0"));
            poner(&format!("{k}\\command"), "", &format!("\"{e}\" --explorador \"{arg}\""));
        }
    } else {
        quitar_carpetas_predeterminadas();
        for k in [MENU_CARPETA, MENU_UNIDAD, MENU_FONDO] {
            borrar_arbol(k);
        }
    }
    avisar_a_windows();
}

/// Hasta la 2.0.1 el doble clic en carpetas se tomaba cambiando su accion principal. Eso bloqueaba
/// unos 20 segundos a los programas con «Mostrar en la carpeta» y perdia el archivo marcado. Lo
/// quita si esta puesto (true) y lo reemplaza `explorador_windows`.
pub fn quitar_carpetas_predeterminadas() -> bool {
    let mut estaba = false;
    for k in ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"] {
        if leer(k, "").as_deref() == Some("VantelExplorador") {
            borrar_valor(k, "");
            estaba = true;
        }
    }
    if estaba {
        avisar_a_windows();
    }
    estaba
}

/// Lo que Windows ejecuta para abrir una carpeta y para abrir el explorador sin carpeta.
const ORDENES: [(&str, bool); 3] = [("Folder\\shell\\open", true), ("Folder\\shell\\explore", true), ("CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow", false)];
/// Lo que habia antes en esas ordenes (por ejemplo, otro explorador).
const PREVIAS: &str = "Software\\Vantel\\CarpetasAntes";

/// Vantel abre las carpetas en lugar del Explorador de Windows. Va en las clases del usuario, que
/// tapan las de Windows sin tocarlas: al quitarlas vuelve el de siempre. `--de-windows` le avisa al
/// explorador que tiene que responder (ver `explorador::responder`).
pub fn fijar_reemplazo(si: bool) {
    let e = exe_para("--explorador").display().to_string();
    let mut cambio = false;
    for (i, (k, carpeta)) in ORDENES.iter().enumerate() {
        let k = format!("Software\\Classes\\{k}\\command");
        let hoy = leer(&k, "").filter(|h| !h.is_empty());
        let quiero = format!("\"{e}\" --de-windows --explorador{}", if *carpeta { " \"%1\"" } else { "" });
        let nuestra = hoy.as_deref().is_some_and(|h| h.contains("--de-windows"));
        if si && hoy.as_deref() != Some(quiero.as_str()) {
            if let Some(h) = hoy.filter(|_| !nuestra) {
                poner(PREVIAS, &i.to_string(), &h);
            }
            // DelegateExecute vacio a proposito: con el de Windows se ignoraria la orden.
            if !(poner(&k, "DelegateExecute", "") && poner(&k, "", &quiero)) {
                crate::config::log("Asociaciones: no se pudo reemplazar el Explorador de Windows");
            }
            cambio = true;
        } else if !si && nuestra {
            match leer(PREVIAS, &i.to_string()) {
                Some(antes) => {
                    poner(&k, "", &antes);
                }
                None => borrar_arbol(&k),
            }
            borrar_valor(PREVIAS, &i.to_string());
            cambio = true;
        }
    }
    if cambio {
        avisar_a_windows();
    }
}

/// ¿Se le paso esta misma carpeta al Explorador de Windows hace un momento?
pub fn repetida(pedido: &str) -> bool {
    let antes = leer("Software\\Vantel", "UltimaWindows").unwrap_or_default();
    poner("Software\\Vantel", "UltimaWindows", &format!("{}|{pedido}", ahora_ms()));
    antes.split_once('|').is_some_and(|(t, p)| p == pedido && ahora_ms().saturating_sub(t.parse().unwrap_or(0)) < 2000)
}

fn ahora_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// La persona pidio el Explorador de Windows desde Vantel: la proxima ventana suya se respeta
/// aunque Vantel lo este reemplazando (ver `explorador_windows`).
pub fn permitir_explorador_windows() {
    poner("Software\\Vantel", "DejarWindows", &ahora_ms().to_string());
}

/// Gasta ese permiso (dura unos segundos y sirve una vez).
pub fn usar_permiso_windows() -> bool {
    let Some(t) = leer("Software\\Vantel", "DejarWindows").and_then(|t| t.parse::<u128>().ok()) else { return false };
    borrar_valor("Software\\Vantel", "DejarWindows");
    ahora_ms().saturating_sub(t) < 8000
}

/// Deshace todo lo de este modulo (desinstalar o `--restaurar`).
pub fn quitar_todo() {
    for (_, exe, ..) in APPS {
        borrar_arbol(&format!("Software\\Classes\\Applications\\{exe}"));
    }
    crate::banners::devolver();
    fijar_reemplazo(false);
    crate::explorador_windows::mostrar_todas();
    quitar_carpetas_predeterminadas();
    fijar_menu_carpetas(false);
    quitar_tipos();
    // No fue la persona quien lo quito en Ajustes: la proxima vez que Vantel arranque se vuelve a
    // ofrecer en «Abrir con». Si no, despues de un rescate o de reinstalar quedaba fuera para siempre.
    borrar_valor("Software\\Vantel", "Ofrecido");
}

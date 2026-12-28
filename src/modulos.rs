//! Registro de modulos: que trae Vantel, que esta instalado y que esta activado.
//!
//! Como esta hecho de verdad: todas las apps son el mismo programa (`vantel.exe`) y cada una se abre
//! en su propio proceso con su propio nombre de exe, un enlace duro que no ocupa espacio. Separarlas
//! en programas distintos repetiria en cada uno la interfaz, las fuentes y los iconos, y la suite
//! entera pesaria varias veces mas. Por eso:
//!
//! - **Nucleo**: `vantel.exe`. Lleva la barra, Ajustes y el codigo de todas las apps.
//! - **Apps** (`Clase::App`): instalarlas crea su exe, su «Abrir con» y su lugar en Inicio y en el
//!   buscador. Quitarlas borra todo eso y los archivos que solo ella usa. Hoy la unica con archivos
//!   propios es PDF (su motor, `pdfium.dll`). Los datos de la persona no se tocan.
//! - **Funciones** (`Clase::Funcion`): dock, notch, buscador... viven dentro de la barra. No se
//!   instalan ni se quitan: se activan o se desactivan.
//!
//! Una app instalada tambien se puede desactivar: sigue en el disco pero no aparece en ningun lado.
//!
//! La configuracion manda (`[modulos]` en `config.toml`, solo con lo que falta: asi una app nueva o una
//! configuracion vieja parten con todo). `sincronizar` deja a Windows igual a lo que ella dice.

use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Modulos {
    /// Apps que no estan instaladas (ids de `LISTA`).
    pub quitados: Vec<String>,
    /// Apps instaladas pero desactivadas.
    pub apagados: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grupo {
    Escritorio,
    Productividad,
    Multimedia,
    Sistema,
}

pub const GRUPOS: [(Grupo, &str); 4] = [(Grupo::Escritorio, "Experiencia de escritorio"), (Grupo::Productividad, "Archivos y productividad"), (Grupo::Multimedia, "Multimedia"), (Grupo::Sistema, "Sistema")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clase {
    /// (bandera con que se abre, ruta en el menu Inicio).
    App(&'static str, &'static str),
    Funcion,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Estado {
    Activo,
    Desactivado,
    NoInstalado,
}

pub struct Modulo {
    pub id: &'static str,
    pub nombre: &'static str,
    pub desc: &'static str,
    /// Icono de las funciones (las apps usan el suyo de marca).
    pub icono: &'static str,
    pub grupo: Grupo,
    pub clase: Clase,
    /// Entra en la seleccion recomendada para quien instala por primera vez.
    pub recomendado: bool,
}

const fn app(id: &'static str, nombre: &'static str, desc: &'static str, grupo: Grupo, bandera: &'static str, ruta: &'static str, recomendado: bool) -> Modulo {
    Modulo { id, nombre, desc, icono: "", grupo, clase: Clase::App(bandera, ruta), recomendado }
}
const fn funcion(id: &'static str, nombre: &'static str, desc: &'static str, icono: &'static str, grupo: Grupo, recomendado: bool) -> Modulo {
    Modulo { id, nombre, desc, icono, grupo, clase: Clase::Funcion, recomendado }
}

/// El catalogo. El instalador (`installer/vantel.iss`) usa los mismos ids; una prueba los compara.
pub const LISTA: [Modulo; 17] = [
    funcion("dock", "Dock", "Tus apps abajo de la pantalla, en lugar de la barra de tareas.", "ventana", Grupo::Escritorio, true),
    funcion("notch", "Notch", "Controles, agenda, música y avisos arriba al centro.", "deslizadores", Grupo::Escritorio, false),
    funcion("inicio", "Menú Inicio", "La tecla Windows abre el menú de Vantel.", "cuadricula", Grupo::Escritorio, true),
    funcion("buscador", "Buscador", "Apps, archivos, cuentas y conversiones con un atajo.", "terminal", Grupo::Escritorio, true),
    funcion("fondos", "Fondos animados", "Fondos de escritorio con movimiento, imágenes o video.", "imagen", Grupo::Escritorio, false),
    app("archivos", "Vantel Archivos", "Explorador con pestañas, doble panel, vista previa, compresión y conversión de archivos.", Grupo::Productividad, "--explorador", "vantel:archivos", true),
    app("notas", "Vantel Notas", "Bloc de notas con pestañas y Markdown.", Grupo::Productividad, "--notas", "vantel:notas", true),
    app("pdf", "Vantel PDF", "Lee, edita, firma, une y comprime PDF.", Grupo::Productividad, "--pdf", "vantel:pdf", true),
    app("mail", "Vantel Mail", "Correo de cualquier proveedor en una sola bandeja.", Grupo::Productividad, "--mail", "vantel:mail", false),
    funcion("portapapeles", "Historial del portapapeles", "Guarda en este PC lo último que copiaste.", "portapapeles", Grupo::Productividad, true),
    funcion("recorte", "Capturas y grabación", "Windows + Shift + S e Imprimir pantalla abren Vantel Recorte.", "camara", Grupo::Productividad, true),
    app("imagenes", "Vantel Imágenes", "Visor de fotos liviano, también para HEIC, AVIF y RAW.", Grupo::Multimedia, "--imagenes", "vantel:imagenes", true),
    app("musica", "Vantel Música", "Tu música con letras, listas y radios.", Grupo::Multimedia, "--musica", "vantel:musica", false),
    app("video", "Vantel Video", "Reproductor con subtítulos que recuerda dónde quedaste.", Grupo::Multimedia, "--video", "vantel:video", false),
    app("descargas", "Vantel Descargas", "Archivos, torrents y carpetas de la nube con varias conexiones.", Grupo::Multimedia, "--descargas", "vantel:descargas", false),
    app("monitor", "Vantel Monitor", "Procesos, rendimiento y qué está gastando tu equipo.", Grupo::Sistema, "--tareas", "vantel:tareas", true),
    app("cleaner", "Vantel Cleaner", "Limpia tu equipo, quita y actualiza programas, y apaga lo que sobra de Windows.", Grupo::Sistema, "--cleaner", "vantel:cleaner", true),
];

pub fn buscar(id: &str) -> Option<&'static Modulo> {
    LISTA.iter().find(|m| m.id == id)
}

/// El Desinstalador y el Actualizador se unieron en Cleaner: lo que se habia elegido para ellos pasa a
/// el. Solo falta si faltaban los dos.
pub fn unir_en_cleaner(m: &mut Modulos) {
    const VIEJOS: [&str; 2] = ["desinstalador", "actualizador"];
    let esta = |l: &[String], id: &str| l.iter().any(|q| q == id);
    if !VIEJOS.iter().any(|v| esta(&m.quitados, v) || esta(&m.apagados, v)) {
        return;
    }
    let quitado = VIEJOS.iter().all(|v| esta(&m.quitados, v));
    let oculto = VIEJOS.iter().all(|v| esta(&m.quitados, v) || esta(&m.apagados, v));
    m.quitados.retain(|q| !VIEJOS.contains(&q.as_str()) && q != "cleaner");
    m.apagados.retain(|q| !VIEJOS.contains(&q.as_str()) && q != "cleaner");
    if quitado {
        m.quitados.push("cleaner".into());
    } else if oculto {
        m.apagados.push("cleaner".into());
    }
}

fn por_app(clave: &str) -> Option<usize> {
    LISTA.iter().position(|m| matches!(m.clase, Clase::App(b, r) if b == clave || r == clave))
}

// ---------------------------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------------------------

/// Un bit por lugar en `LISTA`: apps que no se ofrecen (quitadas o apagadas) y las quitadas.
static OCULTAS: AtomicU32 = AtomicU32::new(0);
static QUITADAS: AtomicU32 = AtomicU32::new(0);

/// Deja el estado para todo el proceso (lo llama `config::cargar`).
pub fn fijar(m: &Modulos) {
    let bits = |v: &[String]| LISTA.iter().enumerate().filter(|(_, x)| x.clase != Clase::Funcion && v.iter().any(|q| q == x.id)).fold(0u32, |a, (i, _)| a | 1 << i);
    let q = bits(&m.quitados);
    QUITADAS.store(q, Ordering::Relaxed);
    OCULTAS.store(q | bits(&m.apagados), Ordering::Relaxed);
}

/// La app (por su bandera «--pdf» o su ruta «vantel:pdf») esta instalada y activa. Lo que no es una
/// app opcional, como Ajustes, siempre lo esta.
pub fn activa(clave: &str) -> bool {
    por_app(clave).is_none_or(|i| OCULTAS.load(Ordering::Relaxed) & (1 << i) == 0)
}

pub fn instalada(clave: &str) -> bool {
    por_app(clave).is_none_or(|i| QUITADAS.load(Ordering::Relaxed) & (1 << i) == 0)
}

pub fn estado(c: &Config, m: &Modulo) -> Estado {
    let si = |v: bool| if v { Estado::Activo } else { Estado::Desactivado };
    match (m.clase, m.id) {
        (Clase::App(..), id) if c.modulos.quitados.iter().any(|q| q == id) => Estado::NoInstalado,
        (Clase::App(..), id) => si(!c.modulos.apagados.iter().any(|q| q == id)),
        (_, "dock") => si(c.barra_tareas.activa),
        (_, "notch") => si(c.notch.activo),
        (_, "inicio") => si(c.inicio.reemplazar_tecla_windows),
        (_, "buscador") => si(c.inicio.atajo_buscador != "ninguno"),
        (_, "fondos") => si(c.fondos.activo),
        (_, "portapapeles") => si(c.portapapeles.activo),
        (_, "recorte") => si(c.inicio.recorte_propio),
        _ => Estado::Activo,
    }
}

/// Cambia el estado en la configuracion. Despues de guardarla hay que llamar a `sincronizar`.
pub fn cambiar(c: &mut Config, m: &Modulo, nuevo: Estado) {
    let si = nuevo == Estado::Activo;
    match (m.clase, m.id) {
        (Clase::App(_, ruta), id) => {
            c.modulos.quitados.retain(|q| q != id);
            c.modulos.apagados.retain(|q| q != id);
            match nuevo {
                Estado::Activo => anclar(c, m, ruta),
                Estado::Desactivado => c.modulos.apagados.push(id.into()),
                Estado::NoInstalado => c.modulos.quitados.push(id.into()),
            }
            if !si {
                c.inicio.ancladas.retain(|x| x.ruta != ruta);
                if id == "archivos" {
                    // Sin la app, las carpetas vuelven al Explorador de Windows.
                    c.explorador.reemplazar = false;
                    c.explorador.predeterminado = false;
                }
            }
        }
        (_, "dock") => c.barra_tareas.activa = si,
        (_, "notch") => c.notch.activo = si,
        (_, "inicio") => c.inicio.reemplazar_tecla_windows = si,
        (_, "buscador") if !si => c.inicio.atajo_buscador = "ninguno".into(),
        (_, "buscador") if c.inicio.atajo_buscador == "ninguno" => c.inicio.atajo_buscador = "alt_espacio".into(),
        (_, "fondos") => c.fondos.activo = si,
        (_, "portapapeles") => c.portapapeles.activo = si,
        (_, "recorte") => c.inicio.recorte_propio = si,
        _ => {}
    }
}

/// Vuelve al menu Inicio, junto a las demas de Vantel.
fn anclar(c: &mut Config, m: &Modulo, ruta: &str) {
    let l = &mut c.inicio.ancladas;
    // Antes del primer arranque la lista la arma `menu_inicio::asegurar_suite`.
    if c.inicio.suite_iniciada && !l.iter().any(|x| x.ruta == ruta) {
        let i = l.iter().rposition(|x| x.ruta.starts_with("vantel:")).map_or(0, |i| i + 1);
        l.insert(i, crate::config::Entrada { nombre: crate::i18n::tr(m.nombre).into(), ruta: ruta.into(), icono: crate::menu_inicio::icono_suite(ruta).into() });
    }
}

/// Deja solo los modulos de `elegidos` (lo que se marco en el instalador o en la bienvenida).
pub fn elegir(c: &mut Config, elegidos: &[&str]) {
    for m in &LISTA {
        let quiero = elegidos.contains(&m.id);
        let hoy = estado(c, m);
        match (m.clase, quiero) {
            (_, true) if hoy != Estado::Activo => cambiar(c, m, Estado::Activo),
            (Clase::App(..), false) if hoy != Estado::NoInstalado => cambiar(c, m, Estado::NoInstalado),
            (Clase::Funcion, false) if hoy == Estado::Activo => cambiar(c, m, Estado::Desactivado),
            _ => {}
        }
    }
}

/// Lo que deja el instalador junto al exe: los ids elegidos, separados por comas. Se aplica una vez.
pub fn del_instalador(texto: &str, c: &mut Config) {
    let partes: Vec<&str> = texto.trim_start_matches('\u{feff}').split(',').map(str::trim).collect();
    let mut ids: Vec<&str> = partes.iter().copied().filter(|i| buscar(i).is_some()).collect();
    if partes.contains(&"conservar") {
        // Venia de una version sin modulos: el instalador no sabia que funciones usaba. Las que
        // siguen marcadas quedan como estaban; las que desmarco se apagan.
        ids.retain(|i| buscar(i).is_some_and(|m| m.clase != Clase::Funcion || estado(c, m) == Estado::Activo));
    }
    elegir(c, &ids);
}

/// Al reves: lo que hay hoy, para que el instalador parta marcado igual si se vuelve a abrir.
fn anotar(c: &Config) {
    let Some(f) = std::env::current_exe().ok().map(|e| e.with_file_name("modulos-actuales")) else { return };
    let v: Vec<&str> = LISTA.iter().filter(|m| estado(c, m) == Estado::Activo).map(|m| m.id).collect();
    let t = v.join(",");
    if instalado_con_instalador() && std::fs::read_to_string(&f).ok().as_deref() != Some(&t) {
        let _ = std::fs::write(f, t);
    }
}

/// Vantel corre desde donde lo dejo el instalador (y no desde una carpeta de compilacion).
pub fn instalado_con_instalador() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists())
}

/// Deja lanzadores, «Abrir con», tareas programadas y archivos propios igual a la configuracion.
/// Toca el disco y el registro: va en un hilo aparte.
pub fn sincronizar(c: &Config) {
    static UNO: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = UNO.lock().unwrap_or_else(|e| e.into_inner());
    fijar(&c.modulos);
    crate::asociaciones::ajustar_a_modulos();
    if !activa("--mail") {
        crate::mail::avisos::quitar_tareas();
    }
    if !instalada("--pdf") && instalado_con_instalador() {
        motor::quitar();
    }
    anotar(c);
}

/// Se pidio abrir una app que no esta instalada (un acceso viejo, otra app). True = no hay que abrirla.
pub fn atajar() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // «--seleccionar» es el cuadro de abrir y guardar que usan las demas apps: es parte del nucleo.
    if args.iter().any(|a| a == "--seleccionar" || a == "--hijo") {
        return false;
    }
    let bandera = LISTA.iter().find_map(|m| match m.clase {
        Clase::App(b, _) if args.iter().any(|a| a == b) => Some(b),
        _ => None,
    });
    let bandera = bandera.or_else(|| crate::asociaciones::modo_por_nombre().filter(|_| !args.iter().any(|a| a.starts_with("--"))));
    let Some(m) = bandera.and_then(por_app).map(|i| &LISTA[i]) else { return false };
    let _ = crate::config::cargar();
    let Clase::App(b, _) = m.clase else { return false };
    if instalada(b) {
        return false;
    }
    if m.id == "archivos" {
        // «Abrir la carpeta» desde otra app: la abre Windows.
        let ruta = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_default();
        let es_carpeta = std::path::Path::new(&ruta).is_dir();
        crate::abrir("explorer.exe", &if ruta.is_empty() { String::new() } else if es_carpeta { format!("\"{ruta}\"") } else { format!("/select,\"{ruta}\"") });
        return true;
    }
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};
    let texto = windows::core::HSTRING::from(crate::i18n::fmt("{} no está instalada. ¿Quieres instalarla?", &[&crate::i18n::tr(m.nombre)]));
    if unsafe { MessageBoxW(None, &texto, windows::core::w!("Vantel"), MB_YESNO | MB_ICONQUESTION) } == IDYES {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe.with_file_name("vantel.exe")).args(["--configurar", "--seccion", "aplicaciones"]).spawn();
        }
    }
    true
}

/// El motor de PDF, el unico archivo que pertenece a una sola app.
pub mod motor {
    use std::path::PathBuf;

    /// Lo que ocupa `pdfium.dll` (para mostrarlo antes de bajarlo).
    pub const PESO: u64 = 8_073_216;

    pub fn ruta() -> Option<PathBuf> {
        std::env::current_exe().ok().map(|e| e.with_file_name("pdfium.dll"))
    }

    pub fn listo() -> bool {
        ruta().is_some_and(|r| r.exists())
    }

    pub(super) fn quitar() {
        let Some(r) = ruta().filter(|r| r.exists()) else { return };
        // Una ventana abierta puede tenerlo cargado: se aparta y se borra en el proximo arranque.
        if std::fs::remove_file(&r).is_err() {
            let _ = std::fs::rename(&r, r.with_extension(format!("{}.viejo", std::process::id())));
        }
    }

    /// Lo vuelve a poner. No hay un paquete aparte que publicar ni firmar: sale del mismo instalador
    /// de esta version, que se baja y se comprueba igual que una actualizacion (firma Ed25519 y
    /// SHA-256), y se abre con `/SOLOMOTOR` para que copie nada mas que ese archivo.
    pub fn instalar() -> Result<(), String> {
        if listo() {
            return Ok(());
        }
        crate::actualizacion::instalar_motor()?;
        let r = ruta().filter(|r| r.exists()).ok_or_else(|| crate::i18n::tr("El motor de PDF no quedó instalado. Inténtalo de nuevo.").to_string())?;
        let esperado = include_str!("../vendor/pdfium/SHA256").split_whitespace().next().unwrap_or_default().to_lowercase();
        if std::fs::read(&r).map(|b| crate::actualizacion::sha256_de(&b)).ok().as_deref() != Some(&esperado) {
            let _ = std::fs::remove_file(&r);
            return Err(crate::i18n::tr("El archivo llego corrupto (no coincide el sha256).").into());
        }
        Ok(())
    }
}

/// Borra lo que quedo apartado por estar en uso (lanzadores y motor viejos).
pub fn limpiar_apartados() {
    let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) else { return };
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        // Solo los nuestros: «VantelNotas.1234.viejo» o «pdfium.1234.viejo».
        if n.ends_with(".viejo") && (n.starts_with("vantel") || n.starts_with("pdfium.")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn catalogo_completo() {
        // Cada app de la suite tiene su modulo, una sola vez, y al reves.
        for a in crate::asociaciones::APPS.iter() {
            assert_eq!(LISTA.iter().filter(|m| matches!(m.clase, Clase::App(b, _) if b == a.0)).count(), 1, "{}", a.0);
        }
        assert_eq!(LISTA.iter().filter(|m| m.clase != Clase::Funcion).count(), crate::asociaciones::APPS.len());
        for m in &LISTA {
            assert_eq!(LISTA.iter().filter(|x| x.id == m.id).count(), 1, "{}", m.id);
            assert!(GRUPOS.iter().any(|g| g.0 == m.grupo));
        }
    }

    /// El instalador ofrece exactamente los mismos modulos y recomienda los mismos.
    #[test]
    fn el_instalador_ofrece_lo_mismo() {
        let iss = include_str!("../installer/vantel.iss");
        for m in &LISTA {
            let l = iss.lines().find(|l| l.starts_with("Name: \"") && l.contains(&format!("\\{}\"", m.id)) && l.contains("Types:")).unwrap_or_else(|| panic!("falta {} en [Components]", m.id));
            assert_eq!(l.contains("recomendada"), m.recomendado, "{}", m.id);
            assert!(iss.contains(&format!("'{}'", m.id)), "{} no se guarda", m.id);
        }
    }

    #[test]
    fn todo_estado_va_y_vuelve() {
        let mut c = crate::config::fabrica().clone();
        c.inicio.suite_iniciada = true;
        for m in &LISTA {
            let estados: &[Estado] = if m.clase == Clase::Funcion { &[Estado::Desactivado, Estado::Activo] } else { &[Estado::NoInstalado, Estado::Desactivado, Estado::Activo, Estado::NoInstalado, Estado::Activo] };
            for e in estados {
                cambiar(&mut c, m, *e);
                assert_eq!(estado(&c, m), *e, "{}", m.id);
                if let Clase::App(_, ruta) = m.clase {
                    assert_eq!(c.inicio.ancladas.iter().filter(|x| x.ruta == ruta).count(), (*e == Estado::Activo) as usize, "{}", m.id);
                }
            }
        }
        assert_eq!(c.modulos, Modulos::default());
    }

    #[test]
    fn lo_del_instalador() {
        let mut c = crate::config::fabrica().clone();
        del_instalador("\u{feff}notas, dock,inventado,pdf\r\n", &mut c);
        let activos: Vec<&str> = LISTA.iter().filter(|m| estado(&c, m) == Estado::Activo).map(|m| m.id).collect();
        assert_eq!(activos, ["dock", "notas", "pdf"]);
        assert_eq!(c.modulos.quitados.len(), 8);
        // Desde la 2.5, con todo marcado menos el dock: lo demas queda como estaba (el notch, apagado).
        let mut c = crate::config::fabrica().clone();
        c.notch.activo = false;
        let todo: Vec<&str> = std::iter::once("conservar").chain(LISTA.iter().map(|m| m.id).filter(|i| *i != "dock")).collect();
        del_instalador(&todo.join(","), &mut c);
        assert!(c.modulos.quitados.is_empty() && !c.notch.activo && !c.barra_tareas.activa && c.inicio.recorte_propio);
        // Una configuracion de antes, sin la seccion, sigue con todas las apps.
        let v: Config = toml::from_str("version = 10").unwrap();
        assert!(LISTA.iter().filter(|m| m.clase != Clase::Funcion).all(|m| estado(&v, m) == Estado::Activo));
    }

    #[test]
    fn de_dos_apps_a_cleaner() {
        let m = |q: &[&str], a: &[&str]| {
            let v = |l: &[&str]| l.iter().map(|x| x.to_string()).collect();
            let mut m = Modulos { quitados: v(q), apagados: v(a) };
            unir_en_cleaner(&mut m);
            (m.quitados.join(","), m.apagados.join(","))
        };
        assert_eq!(m(&["pdf"], &[]), ("pdf".into(), "".into()));
        // Con tener una de las dos, Cleaner esta.
        assert_eq!(m(&["pdf", "actualizador"], &[]), ("pdf".into(), "".into()));
        assert_eq!(m(&["actualizador", "desinstalador"], &["notas"]), ("cleaner".into(), "notas".into()));
        assert_eq!(m(&["actualizador"], &["desinstalador"]), ("".into(), "cleaner".into()));
        // Las listas de antes y las de ahora dan lo mismo al pasar dos veces.
        assert_eq!(m(&["cleaner"], &[]), ("cleaner".into(), "".into()));
    }

    #[test]
    fn quitar_archivos_devuelve_las_carpetas() {
        let mut c = crate::config::fabrica().clone();
        (c.explorador.reemplazar, c.explorador.predeterminado) = (true, true);
        cambiar(&mut c, buscar("archivos").unwrap(), Estado::NoInstalado);
        assert!(!c.explorador.reemplazar && !c.explorador.predeterminado);
    }
}

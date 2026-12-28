//! Que se puede limpiar, cuanto pesa y como se borra.
//!
//! Reglas que se cumplen siempre:
//! - Cada categoria tiene sus carpetas, y nada de afuera se toca: antes de borrar se le pregunta a
//!   Windows la ruta real del archivo abierto. Un enlace puesto ahi no lleva la limpieza a otra parte.
//! - Lo que esta en uso se salta, no se fuerza.
//! - La antiguedad es la fecha mas nueva entre creado y modificado: un temporal recien sacado de un ZIP
//!   puede decir 2015 y estar usandose ahora.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::Nivel;

/// Segundos desde 1970. None = sin tope por ese lado.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rango {
    pub desde: Option<i64>,
    pub hasta: Option<i64>,
}

impl Rango {
    pub fn tiene(&self, t: i64) -> bool {
        self.desde.map_or(true, |d| t >= d) && self.hasta.map_or(true, |h| t <= h)
    }
    pub fn todo(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unidad {
    Minutos,
    Horas,
    Dias,
    Semanas,
    Meses,
    Anios,
}

impl Unidad {
    pub const TODAS: [(Unidad, &'static str); 6] = [(Unidad::Minutos, "minutos"), (Unidad::Horas, "horas"), (Unidad::Dias, "días"), (Unidad::Semanas, "semanas"), (Unidad::Meses, "meses"), (Unidad::Anios, "años")];
    /// Un mes son 30 dias y un año 365.
    pub fn segundos(self) -> i64 {
        match self {
            Unidad::Minutos => 60,
            Unidad::Horas => 3600,
            Unidad::Dias => 86_400,
            Unidad::Semanas => 7 * 86_400,
            Unidad::Meses => 30 * 86_400,
            Unidad::Anios => 365 * 86_400,
        }
    }
}

/// Que tan viejo tiene que ser lo que se limpia.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edad {
    Todo,
    /// De hace mas de…
    MasDe(u32, Unidad),
    /// Solo lo de los ultimos…
    Ultimos(u32, Unidad),
    /// Entre dos dias, ambos incluidos: (año, mes, dia).
    Entre((i32, u32, u32), (i32, u32, u32)),
}

impl Edad {
    pub fn rango(self, ahora: i64) -> Rango {
        match self {
            Edad::Todo => Rango::default(),
            Edad::MasDe(n, u) => Rango { desde: None, hasta: Some(ahora - n as i64 * u.segundos()) },
            Edad::Ultimos(n, u) => Rango { desde: Some(ahora - n as i64 * u.segundos()), hasta: None },
            Edad::Entre(a, b) => {
                let (a, b) = if a <= b { (a, b) } else { (b, a) };
                Rango { desde: Some(medianoche(a)), hasta: Some(medianoche(b) + 86_399) }
            }
        }
    }
}

pub fn ahora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// El comienzo de ese dia en la hora de este equipo.
pub fn medianoche((a, m, d): (i32, u32, u32)) -> i64 {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let l = SYSTEMTIME { wYear: a as u16, wMonth: m as u16, wDay: d as u16, ..Default::default() };
    let (mut u, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &l, &mut u).is_err() || SystemTimeToFileTime(&u, &mut f).is_err() {
            return 0;
        }
    }
    de_filetime((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64)
}

pub fn de_filetime(t: u64) -> i64 {
    (t / 10_000_000) as i64 - 11_644_473_600
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Navegador {
    Chromium,
    Firefox,
}

/// Una carpeta de la que se limpia.
#[derive(Clone, Debug)]
pub struct Raiz {
    pub dir: PathBuf,
    /// Nombres que entran, con `*`. Vacio = todos.
    pub nombres: &'static [&'static str],
    /// Tambien lo que hay en sus carpetas.
    pub hondo: bool,
}

#[derive(Clone, Debug)]
pub enum Que {
    /// Archivos que se borran.
    Archivos(Vec<Raiz>),
    /// Archivos de la persona: van a la papelera.
    APapelera(Vec<Raiz>),
    /// La papelera de reciclaje, por la fecha en que se borro cada cosa.
    Papelera,
    /// Filas de la base de datos de un navegador (historial).
    Historial(Navegador, Vec<PathBuf>),
    Cookies(Navegador, Vec<PathBuf>),
    /// La memoria de direcciones de internet de Windows.
    Dns,
}

#[derive(Clone, Debug)]
pub struct Categoria {
    pub id: String,
    pub grupo: String,
    pub nombre: String,
    pub que: String,
    /// Lo que hay que saber antes de limpiarlo. Vacio si no pasa nada.
    pub aviso: String,
    pub nivel: Nivel,
    /// Windows pide permiso de administrador para borrarlo.
    pub admin: bool,
    /// Programa que tiene que estar cerrado: (nombre, exe).
    pub cerrado: Option<(String, &'static str)>,
    pub fuente: Que,
}

#[derive(Clone, Debug)]
pub struct Hallado {
    pub ruta: PathBuf,
    pub tam: u64,
    pub fecha: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Hallazgo {
    pub archivos: Vec<Hallado>,
    pub tam: u64,
    /// Lo que no son archivos: visitas o cookies.
    pub filas: u64,
}

impl Hallazgo {
    pub fn vacio(&self) -> bool {
        self.archivos.is_empty() && self.filas == 0
    }
}

fn var(n: &str) -> Option<PathBuf> {
    std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn r(dir: Option<PathBuf>, sub: &str, nombres: &'static [&'static str], hondo: bool) -> Option<Raiz> {
    let dir = dir?;
    Some(Raiz { dir: if sub.is_empty() { dir } else { dir.join(sub) }, nombres, hondo })
}

/// Navegadores conocidos: (nombre, exe, motor, carpeta de datos, carpeta de cache si es otra).
fn navegadores() -> Vec<(&'static str, &'static str, Navegador, PathBuf, Option<PathBuf>)> {
    let (l, a) = (var("LOCALAPPDATA"), var("APPDATA"));
    let mut v = Vec::new();
    if let Some(l) = &l {
        for (n, exe, sub) in [
            ("Google Chrome", "chrome.exe", "Google\\Chrome\\User Data"),
            ("Microsoft Edge", "msedge.exe", "Microsoft\\Edge\\User Data"),
            ("Brave", "brave.exe", "BraveSoftware\\Brave-Browser\\User Data"),
            ("Vivaldi", "vivaldi.exe", "Vivaldi\\User Data"),
            ("Chromium", "chromium.exe", "Chromium\\User Data"),
        ] {
            v.push((n, exe, Navegador::Chromium, l.join(sub), None));
        }
    }
    if let (Some(l), Some(a)) = (l, a) {
        v.push(("Opera", "opera.exe", Navegador::Chromium, a.join("Opera Software\\Opera Stable"), Some(l.join("Opera Software\\Opera Stable"))));
        v.push(("Firefox", "firefox.exe", Navegador::Firefox, a.join("Mozilla\\Firefox\\Profiles"), Some(l.join("Mozilla\\Firefox\\Profiles"))));
    }
    v.retain(|x| x.3.is_dir());
    v
}

/// Los perfiles de un navegador: cada uno con su historial y sus cookies.
fn perfiles(m: Navegador, dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    match m {
        Navegador::Chromium => {
            v.retain(|p| p.file_name().is_some_and(|n| n == "Default" || n.to_string_lossy().starts_with("Profile ")));
            // Opera guarda el perfil en la misma carpeta.
            if v.is_empty() {
                v.push(dir.to_path_buf());
            }
        }
        Navegador::Firefox => v.retain(|p| p.join("prefs.js").exists() || p.join("cache2").is_dir()),
    }
    v
}

const CACHE_CHROMIUM: [&str; 6] = ["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"];

/// Todo lo que se puede limpiar en este equipo. Lo que no existe no aparece.
pub fn catalogo() -> Vec<Categoria> {
    use crate::i18n::{fmt, tr};
    let mut v: Vec<Categoria> = Vec::new();
    let (local, roam, win, prog, perfil) = (var("LOCALAPPDATA"), var("APPDATA"), var("WINDIR"), var("ProgramData"), var("USERPROFILE"));
    let mut poner = |id: &str, grupo: &str, nombre: &str, que: &str, aviso: &str, nivel: Nivel, admin: bool, cerrado: Option<(String, &'static str)>, fuente: Que| {
        v.push(Categoria { id: id.into(), grupo: grupo.into(), nombre: nombre.into(), que: que.into(), aviso: aviso.into(), nivel, admin, cerrado, fuente });
    };
    let archivos = |l: Vec<Option<Raiz>>| Que::Archivos(l.into_iter().flatten().collect());
    let g = tr("Windows");
    poner("temp", g, tr("Temporales de tus programas"), tr("Lo que cada programa deja mientras trabaja y no siempre recoge."), "", Nivel::Verde, false, None, archivos(vec![r(var("TEMP"), "", &[], true)]));
    poner("temp_win", g, tr("Temporales de Windows"), tr("Restos de instalaciones y de tareas de Windows."), "", Nivel::Verde, true, None, archivos(vec![r(win.clone(), "Temp", &[], true)]));
    poner("errores", g, tr("Informes de errores"), tr("Copias que Windows guarda cuando un programa se cae."), "", Nivel::Verde, false, None, archivos(vec![r(local.clone(), "CrashDumps", &[], true), r(local.clone(), "Microsoft\\Windows\\WER", &[], true)]));
    poner("inet", g, tr("Caché de internet de Windows"), tr("Copias de páginas que usan los programas, no tu navegador."), "", Nivel::Verde, false, None, archivos(vec![r(local.clone(), "Microsoft\\Windows\\INetCache", &[], true)]));
    poner("miniaturas", g, tr("Miniaturas de archivos"), tr("Las vistas previas del Explorador de Windows. Se vuelven a crear solas."), "", Nivel::Verde, false, None, archivos(vec![r(local.clone(), "Microsoft\\Windows\\Explorer", &["thumbcache_*.db", "iconcache_*.db"], false)]));
    poner("entrega", g, tr("Actualizaciones para compartir"), tr("Copias que Windows guarda para enviarlas a otros equipos."), "", Nivel::Verde, true, None, archivos(vec![r(win.clone(), "ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache", &[], true)]));
    poner("dns", g, tr("Direcciones de internet recordadas"), tr("Ayuda cuando una página cambió de servidor y no abre."), "", Nivel::Verde, false, None, Que::Dns);
    poner("sombras", g, tr("Caché de gráficos de los juegos"), tr("Lo que la tarjeta gráfica prepara para que los juegos carguen rápido."), tr("Los juegos pueden dar tirones la primera vez que los abras, mientras la vuelven a crear."), Nivel::Naranja, false, None, archivos(vec![r(local.clone(), "D3DSCache", &[], true), r(local.clone(), "NVIDIA\\DXCache", &[], true), r(local.clone(), "NVIDIA\\GLCache", &[], true), r(local.clone(), "AMD\\DxCache", &[], true), r(local.clone(), "AMD\\DxcCache", &[], true)]));
    poner("descargas_wu", g, tr("Instaladores de Windows Update"), tr("Actualizaciones bajadas. Las que ya se instalaron no hacen falta."), tr("Si hay una actualización a medias, Windows tendrá que bajarla de nuevo."), Nivel::Naranja, true, None, archivos(vec![r(win.clone(), "SoftwareDistribution\\Download", &[], true)]));
    poner("registros", g, tr("Registros de Windows"), tr("El historial técnico de instalaciones y reparaciones."), tr("Sirven para encontrar la causa si Windows Update o una reparación falla."), Nivel::Naranja, true, None, archivos(vec![r(win.clone(), "Logs", &["*.log", "*.etl", "*.cab"], true), r(prog.clone(), "Microsoft\\Windows\\WER\\ReportArchive", &[], true), r(prog, "Microsoft\\Windows\\WER\\ReportQueue", &[], true)]));
    poner("volcados", g, tr("Copias de pantallazos azules"), tr("Lo que Windows guarda cuando el equipo se cae entero."), tr("Sin ellas no se puede saber qué causó un pantallazo azul. Déjalas si te pasa seguido."), Nivel::Naranja, true, None, archivos(vec![r(win.clone(), "Minidump", &["*.dmp"], false), r(win.clone(), "LiveKernelReports", &["*.dmp"], true), r(win.clone(), "", &["memory.dmp"], false)]));
    poner("recientes", g, tr("Lista de archivos recientes"), tr("Los accesos a lo último que abriste. Tus archivos no se tocan."), tr("Los programas dejan de mostrar «Abiertos hace poco»."), Nivel::Naranja, false, None, archivos(vec![r(roam.clone(), "Microsoft\\Windows\\Recent", &["*.lnk"], false)]));
    poner("prefetch", g, tr("Prefetch"), tr("Lo que Windows aprendió para abrir más rápido tus programas."), tr("No lo recomendamos: pesa poco y todo abre más lento por unos días."), Nivel::Rojo, true, None, archivos(vec![r(win, "Prefetch", &["*.pf"], false)]));

    let g = tr("Tus archivos");
    poner("papelera", g, tr("Papelera de reciclaje"), tr("Lo que borraste, según el día en que lo borraste."), tr("No se puede deshacer: lo que se vacía ya no se recupera."), Nivel::Naranja, false, None, Que::Papelera);
    poner("bajados", g, tr("Descargas olvidadas"), tr("Archivos sueltos de tu carpeta Descargas. Las carpetas no se tocan."), tr("Son archivos tuyos. Van a la papelera, no se borran del todo. Con «Todo» entran también los de hoy."), Nivel::Naranja, false, None, Que::APapelera(vec![r(descargas().or(perfil.map(|p| p.join("Downloads"))), "", &[], false)].into_iter().flatten().collect()));

    for (n, exe, m, dir, cache) in navegadores() {
        let id = exe.trim_end_matches(".exe");
        let ps = perfiles(m, &dir);
        let mut raices = Vec::new();
        match m {
            Navegador::Chromium => {
                let base = cache.unwrap_or_else(|| dir.clone());
                for p in ps.iter().map(|p| p.strip_prefix(&dir).map(|s| base.join(s)).unwrap_or(p.clone())).chain(ps.iter().cloned()) {
                    raices.extend(CACHE_CHROMIUM.iter().filter_map(|c| r(Some(p.clone()), c, &[], true)));
                }
                raices.extend(["ShaderCache", "GrShaderCache", "GraphiteDawnCache"].iter().filter_map(|c| r(Some(dir.clone()), c, &[], true)));
            }
            Navegador::Firefox => {
                for p in cache.iter().flat_map(|c| perfiles(m, c)) {
                    raices.extend(["cache2", "startupCache"].iter().filter_map(|c| r(Some(p.clone()), c, &[], true)));
                }
            }
        }
        raices.sort_by(|a, b| a.dir.cmp(&b.dir));
        raices.dedup_by(|a, b| a.dir == b.dir);
        let cerrado = Some((n.to_string(), exe));
        poner(&format!("cache_{id}"), n, tr("Caché"), tr("Copias de páginas ya vistas. No cierra tus sesiones ni borra tus contraseñas."), "", Nivel::Verde, false, cerrado.clone(), Que::Archivos(raices));
        poner(&format!("historial_{id}"), n, tr("Historial"), tr("Las páginas que visitaste. Los favoritos no se tocan."), &fmt("Si {} está sincronizado, el historial de tus otros equipos no cambia y puede volver.", &[&n]), Nivel::Naranja, false, cerrado.clone(), Que::Historial(m, ps.clone()));
        poner(&format!("cookies_{id}"), n, tr("Cookies"), tr("Lo que cada página recuerda de ti."), tr("Tendrás que volver a iniciar sesión en tus páginas."), Nivel::Naranja, false, cerrado, Que::Cookies(m, ps));
    }

    let g = tr("Programas");
    let electron = |sub: &str| archivos(["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "CachedData", "logs"].iter().map(|c| r(roam.clone().map(|d| d.join(sub)), c, &[], true)).collect());
    for (id, n, exe, sub) in [("discord", "Discord", "discord.exe", "discord"), ("slack", "Slack", "slack.exe", "Slack"), ("code", "Visual Studio Code", "code.exe", "Code"), ("cursor", "Cursor", "cursor.exe", "Cursor"), ("obsidian", "Obsidian", "obsidian.exe", "obsidian"), ("figma", "Figma", "figma.exe", "Figma\\DesktopProfile")] {
        if roam.as_ref().is_some_and(|d| d.join(sub).is_dir()) {
            poner(id, g, n, tr("Imágenes y archivos que ya mostró. No cierra tu sesión."), "", Nivel::Verde, false, Some((n.into(), exe)), electron(sub));
        }
    }
    poner("steam", g, "Steam", tr("La caché de la tienda y la comunidad. Tus juegos no se tocan."), "", Nivel::Verde, false, Some(("Steam".into(), "steam.exe")), archivos(vec![r(local.clone(), "Steam\\htmlcache\\Cache", &[], true), r(local.clone(), "Steam\\htmlcache\\Code Cache", &[], true), r(local.clone(), "Steam\\htmlcache\\Default\\Cache", &[], true), r(local.clone(), "Steam\\htmlcache\\Default\\Code Cache", &[], true)]));
    poner("npm", g, "npm", tr("Paquetes bajados por Node.js."), tr("La próxima instalación de cada proyecto tendrá que bajarlos de nuevo."), Nivel::Naranja, false, None, archivos(vec![r(local.clone(), "npm-cache\\_cacache", &[], true)]));
    poner("pip", g, "pip", tr("Paquetes bajados por Python."), tr("La próxima instalación tendrá que bajarlos de nuevo."), Nivel::Naranja, false, None, archivos(vec![r(local, "pip\\Cache", &[], true)]));
    v.retain(|c| match &c.fuente {
        Que::Archivos(l) | Que::APapelera(l) => l.iter().any(|x| x.dir.is_dir()),
        Que::Historial(_, l) | Que::Cookies(_, l) => !l.is_empty(),
        Que::Papelera | Que::Dns => true,
    });
    v
}

/// La carpeta Descargas, aunque la hayan movido a otro disco.
fn descargas() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let t = p.to_string().ok().map(PathBuf::from);
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        t
    }
}

/// ¿Se puede limpiar de esta carpeta? Nunca un disco entero, ni una que contenga tus carpetas (alguien
/// puede tener TEMP apuntando a cualquier parte).
pub fn segura(z: &Raiz) -> bool {
    let d = &z.dir;
    if !d.is_absolute() || d.components().count() < 3 || d.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return false;
    }
    if !z.hondo && !z.nombres.is_empty() {
        return true;
    }
    let abajo = |p: &Path| {
        let (p, d) = (p.to_string_lossy().to_lowercase(), d.to_string_lossy().to_lowercase());
        p == d || p.starts_with(&format!("{}\\", d.trim_end_matches('\\')))
    };
    let mut mias: Vec<PathBuf> = ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|n| var(n)).collect();
    if let Some(w) = var("WINDIR") {
        mias.push(w.join("System32"));
    }
    if let Some(p) = var("USERPROFILE") {
        mias.extend(["Documents", "Desktop", "Pictures", "Music", "Videos", "OneDrive"].iter().map(|s| p.join(s)));
    }
    if !z.hondo {
        // Una carpeta de la persona, sin entrar a sus carpetas: se acepta Descargas, no el perfil.
        return !mias.iter().any(|m| m.to_string_lossy().eq_ignore_ascii_case(&d.to_string_lossy()));
    }
    !mias.iter().any(|m| abajo(m))
}

/// `*` es cualquier cosa; sin distinguir mayusculas.
pub fn calza(patron: &str, nombre: &str) -> bool {
    let (p, n) = (patron.to_lowercase(), nombre.to_lowercase());
    let partes: Vec<&str> = p.split('*').collect();
    if partes.len() == 1 {
        return p == n;
    }
    let mut resto = n.as_str();
    for (i, x) in partes.iter().enumerate() {
        if i == 0 {
            let Some(s) = resto.strip_prefix(x) else { return false };
            resto = s;
        } else if i == partes.len() - 1 {
            return resto.ends_with(x);
        } else if let Some(k) = resto.find(x) {
            resto = &resto[k + x.len()..];
        } else {
            return false;
        }
    }
    true
}

fn fecha_de(m: &std::fs::Metadata) -> i64 {
    de_filetime(m.last_write_time().max(m.creation_time()))
}

/// Junta lo que hay en una raiz dentro del rango. No sigue enlaces.
fn juntar(z: &Raiz, rango: Rango, parar: &AtomicBool, h: &mut Hallazgo) {
    if !segura(z) {
        return;
    }
    let mut pila = vec![z.dir.clone()];
    while let Some(d) = pila.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if parar.load(Ordering::Relaxed) {
                return;
            }
            // En Windows esto sale de la lista de la carpeta: no abre cada archivo.
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & 0x400 != 0 {
                continue;
            }
            if m.is_dir() {
                if z.hondo {
                    pila.push(e.path());
                }
                continue;
            }
            let n = e.file_name();
            if !z.nombres.is_empty() && !z.nombres.iter().any(|p| calza(p, &n.to_string_lossy())) {
                continue;
            }
            // Descargas: ni accesos ocultos ni desktop.ini.
            if !z.hondo && z.nombres.is_empty() && m.file_attributes() & 0x6 != 0 {
                continue;
            }
            let fecha = fecha_de(&m);
            if rango.tiene(fecha) {
                h.tam += m.len();
                h.archivos.push(Hallado { ruta: e.path(), tam: m.len(), fecha });
            }
        }
    }
}

/// Mide una categoria sin borrar nada.
pub fn medir(c: &Categoria, rango: Rango, parar: &AtomicBool) -> Hallazgo {
    let mut h = Hallazgo::default();
    match &c.fuente {
        Que::Archivos(l) | Que::APapelera(l) => l.iter().for_each(|z| juntar(z, rango, parar, &mut h)),
        Que::Papelera => {
            for (ruta, tam, fecha) in papelera() {
                if rango.tiene(fecha) {
                    h.tam += tam;
                    h.archivos.push(Hallado { ruta, tam, fecha });
                }
            }
        }
        Que::Historial(m, l) => h.filas = l.iter().map(|p| super::navegadores::historial(*m, p, rango, false)).sum(),
        Que::Cookies(m, l) => h.filas = l.iter().map(|p| super::navegadores::cookies(*m, p, rango, false)).sum(),
        Que::Dns => {}
    }
    h.archivos.sort_by(|a, b| b.tam.cmp(&a.tam));
    h
}

/// Lo de la papelera: (archivo «$R…», tamaño, cuando se borro).
fn papelera() -> Vec<(PathBuf, u64, i64)> {
    let mut v = Vec::new();
    for i in 0..26u8 {
        let d = PathBuf::from(format!("{}:\\$Recycle.Bin", (b'A' + i) as char));
        // Cada persona tiene su carpeta: las de otros no dejan entrar.
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                let n = f.file_name().to_string_lossy().to_string();
                let Some(resto) = n.strip_prefix("$I") else { continue };
                let real = f.path().with_file_name(format!("$R{resto}"));
                let Ok(b) = std::fs::read(f.path()) else { continue };
                if b.len() < 24 || !real.exists() {
                    continue;
                }
                let n = |a: usize| u64::from_le_bytes(b[a..a + 8].try_into().unwrap_or_default());
                v.push((real, n(8), de_filetime(n(16))));
            }
        }
    }
    v
}

#[derive(Debug, Default)]
pub struct Avance {
    pub parar: AtomicBool,
    pub hechos: AtomicU64,
    pub total: AtomicU64,
    pub libres: AtomicU64,
    /// En uso o sin permiso.
    pub saltados: AtomicU64,
}

/// Borra lo encontrado. `h` es lo que la persona vio: nada nuevo entra despues de confirmar.
pub fn limpiar(c: &Categoria, h: &Hallazgo, rango: Rango, a: &Avance) {
    let listo = |bien: bool, tam: u64| {
        a.hechos.fetch_add(1, Ordering::Relaxed);
        if bien { a.libres.fetch_add(tam, Ordering::Relaxed) } else { a.saltados.fetch_add(1, Ordering::Relaxed) };
    };
    match &c.fuente {
        Que::Archivos(l) => {
            let raices: Vec<(&Raiz, String)> = l.iter().filter(|z| segura(z)).filter_map(|z| ruta_real_de(&z.dir).map(|r| (z, r))).collect();
            let mut carpetas = std::collections::HashSet::new();
            for x in &h.archivos {
                if a.parar.load(Ordering::Relaxed) {
                    return;
                }
                let z = raices.iter().find(|(z, _)| x.ruta.starts_with(&z.dir));
                let bien = z.is_some_and(|(_, real)| borrar(&x.ruta, real, rango));
                if let (true, Some((z, _)), Some(p)) = (bien, z, x.ruta.parent()) {
                    if z.hondo && p != z.dir {
                        carpetas.insert((p.to_path_buf(), z.dir.clone()));
                    }
                }
                listo(bien, x.tam);
            }
            // Las carpetas que quedaron vacias por esto. `remove_dir` no borra una con algo adentro.
            for (mut d, raiz) in carpetas {
                while d != raiz && d.starts_with(&raiz) && std::fs::remove_dir(&d).is_ok() {
                    if !d.pop() {
                        break;
                    }
                }
            }
        }
        Que::APapelera(l) => {
            let v: Vec<&Hallado> = h.archivos.iter().filter(|x| l.iter().any(|z| segura(z) && x.ruta.parent() == Some(z.dir.as_path())) && std::fs::metadata(&x.ruta).is_ok_and(|m| rango.tiene(fecha_de(&m)))).collect();
            for lote in v.chunks(200) {
                if a.parar.load(Ordering::Relaxed) {
                    return;
                }
                let rutas: Vec<PathBuf> = lote.iter().map(|x| x.ruta.clone()).collect();
                let bien = unsafe { crate::explorador::ops::papelera_sin_dialogo(&rutas).is_ok() };
                for x in lote {
                    listo(bien && !x.ruta.exists(), x.tam);
                }
            }
        }
        Que::Papelera => {
            for x in &h.archivos {
                if a.parar.load(Ordering::Relaxed) {
                    return;
                }
                listo(borrar_de_papelera(&x.ruta), x.tam);
            }
        }
        Que::Historial(m, l) => l.iter().for_each(|p| {
            super::navegadores::historial(*m, p, rango, true);
            listo(true, 0);
        }),
        Que::Cookies(m, l) => l.iter().for_each(|p| {
            super::navegadores::cookies(*m, p, rango, true);
            listo(true, 0);
        }),
        Que::Dns => listo(vaciar_dns(), 0),
    }
}

/// Un elemento de la papelera y su ficha «$I…», que es lo que Windows muestra.
fn borrar_de_papelera(real: &Path) -> bool {
    let Some(n) = real.file_name().map(|n| n.to_string_lossy().to_string()).filter(|n| n.starts_with("$R")) else { return false };
    if !crate::explorador::papelera::adentro(real) {
        return false;
    }
    let Ok(m) = std::fs::symlink_metadata(real) else { return false };
    // `remove_dir_all` no sigue enlaces.
    let bien = if m.is_dir() { std::fs::remove_dir_all(real).is_ok() } else { std::fs::remove_file(real).is_ok() };
    if bien {
        let _ = std::fs::remove_file(real.with_file_name(format!("$I{}", &n[2..])));
    }
    bien
}

fn vaciar_dns() -> bool {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    unsafe {
        let Ok(d) = LoadLibraryExW(w!("dnsapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return false };
        let Some(f) = GetProcAddress(d, s!("DnsFlushResolverCache")) else { return false };
        std::mem::transmute::<_, unsafe extern "system" fn() -> i32>(f)() != 0
    }
}

struct Mango(windows::Win32::Foundation::HANDLE);

impl Drop for Mango {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn abrir(p: &Path, acceso: u32) -> Option<Mango> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::*;
    // Con OPEN_REPARSE_POINT se abre el enlace mismo, no adonde apunta.
    unsafe { CreateFileW(&HSTRING::from(p.as_os_str()), acceso, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, None) }.ok().map(Mango)
}

/// La ruta de verdad de algo ya abierto, en minusculas y con «\» al final.
fn ruta_real(m: &Mango) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED};
    let mut b = vec![0u16; 1024];
    let mut n = unsafe { GetFinalPathNameByHandleW(m.0, &mut b, FILE_NAME_NORMALIZED) } as usize;
    if n > b.len() {
        b.resize(n + 1, 0);
        n = unsafe { GetFinalPathNameByHandleW(m.0, &mut b, FILE_NAME_NORMALIZED) } as usize;
    }
    (n > 0 && n <= b.len()).then(|| format!("{}\\", String::from_utf16_lossy(&b[..n]).to_lowercase()))
}

/// La carpeta raiz puede ser un enlace (TEMP movido a otro disco): vale adonde lleva.
fn ruta_real_de(dir: &Path) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::*;
    let h = unsafe { CreateFileW(&HSTRING::from(dir.as_os_str()), FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok().map(Mango)?;
    ruta_real(&h)
}

/// Borra un archivo ya abierto, si de verdad esta dentro de `raiz` y sigue en el rango. Comprobar y
/// borrar pasa sobre el mismo archivo abierto: nadie puede cambiarlo por otro entremedio.
fn borrar(p: &Path, raiz: &str, rango: Rango) -> bool {
    use windows::Win32::Storage::FileSystem::*;
    let Some(m) = abrir(p, DELETE.0 | FILE_READ_ATTRIBUTES.0) else { return false };
    if !ruta_real(&m).is_some_and(|r| r.starts_with(raiz) && r.len() > raiz.len()) {
        return false;
    }
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(m.0, &mut i) }.is_err() || i.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
        return false;
    }
    let t = |f: windows::Win32::Foundation::FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    if !rango.tiene(de_filetime(t(i.ftLastWriteTime).max(t(i.ftCreationTime)))) {
        return false;
    }
    // 1 borrar, 2 al tiro, 0x10 aunque sea de solo lectura.
    let como = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_INFO_EX_FLAGS(0x13) };
    unsafe { SetFileInformationByHandle(m.0, FileDispositionInfoEx, &como as *const _ as *const _, std::mem::size_of_val(&como) as u32) }.is_ok()
}

/// ¿Esta abierto este programa?
pub fn corriendo(exe: &str) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let s = Mango(s);
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut hay = Process32FirstW(s.0, &mut e).is_ok();
        while hay {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe) {
                return true;
            }
            hay = Process32NextW(s.0, &mut e).is_ok();
        }
        false
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn carpeta(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vantel-cleaner-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn cat(l: Vec<Raiz>) -> Categoria {
        Categoria { id: "x".into(), grupo: String::new(), nombre: String::new(), que: String::new(), aviso: String::new(), nivel: Nivel::Verde, admin: false, cerrado: None, fuente: Que::Archivos(l) }
    }

    fn envejecer(p: &Path, dias: i64) {
        use std::os::windows::fs::FileTimesExt;
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(dias as u64 * 86_400);
        std::fs::File::options().write(true).open(p).unwrap().set_times(std::fs::FileTimes::new().set_modified(t).set_created(t)).unwrap();
    }

    #[test]
    fn edades() {
        let a = 1_000_000_000;
        assert!(Edad::Todo.rango(a).todo());
        let r = Edad::MasDe(3, Unidad::Dias).rango(a);
        assert!(r.tiene(a - 4 * 86_400) && !r.tiene(a - 2 * 86_400));
        let r = Edad::Ultimos(30, Unidad::Minutos).rango(a);
        assert!(r.tiene(a - 60) && !r.tiene(a - 3600));
        // Un dia entero, y da lo mismo el orden en que se pongan.
        let (d1, d2) = ((2026, 12, 1), (2026, 12, 2));
        let r = Edad::Entre(d2, d1).rango(a);
        assert_eq!(r, Edad::Entre(d1, d2).rango(a));
        assert!(r.tiene(medianoche(d1)) && r.tiene(medianoche(d2) + 86_000) && !r.tiene(medianoche(d1) - 1) && !r.tiene(medianoche((2026, 12, 3))));
    }

    #[test]
    fn patrones() {
        assert!(calza("thumbcache_*.db", "Thumbcache_256.db") && !calza("thumbcache_*.db", "thumbs.db"));
        assert!(calza("*.log", "CBS.log") && !calza("*.log", "CBS.log.txt") && calza("memory.dmp", "MEMORY.DMP"));
    }

    /// Una variable TEMP mal puesta no puede llevar la limpieza a los archivos de la persona.
    #[test]
    fn carpetas_que_nunca() {
        let z = |d: &str, hondo| Raiz { dir: d.into(), nombres: &[], hondo };
        let u = std::env::var("USERPROFILE").unwrap();
        for d in ["C:\\", "D:\\", "", "Temp", "C:\\Users", &u, &format!("{u}\\Documents"), &format!("{u}\\AppData"), &format!("{u}\\AppData\\Local\\Temp\\..\\.."), "C:\\Windows", "C:\\Program Files"] {
            assert!(!segura(&z(d, true)), "{d}");
        }
        assert!(!segura(&z(&u, false)) && !segura(&z(&format!("{u}\\Documents"), false)));
        assert!(segura(&z(&format!("{u}\\AppData\\Local\\Temp"), true)) && segura(&z("C:\\Windows\\Temp", true)) && segura(&z(&format!("{u}\\Downloads"), false)));
        // Y todo lo del catalogo de este equipo pasa.
        for c in catalogo() {
            if let Que::Archivos(l) | Que::APapelera(l) = &c.fuente {
                assert!(l.iter().all(segura), "{}: {l:?}", c.id);
            }
            assert!(c.nivel == Nivel::Verde || !c.aviso.is_empty(), "{} necesita su advertencia", c.id);
        }
    }

    #[test]
    fn borra_solo_lo_del_rango() {
        let d = carpeta("rango");
        std::fs::create_dir_all(d.join("a\\b")).unwrap();
        for (n, dias) in [("a\\b\\viejo.tmp", 40), ("a\\nuevo.tmp", 0), ("suelto.tmp", 10)] {
            std::fs::write(d.join(n), "12345").unwrap();
            envejecer(&d.join(n), dias);
        }
        let mut p = std::fs::metadata(d.join("a\\b\\viejo.tmp")).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(d.join("a\\b\\viejo.tmp"), p).unwrap();
        let c = cat(vec![Raiz { dir: d.clone(), nombres: &[], hondo: true }]);
        let r = Edad::MasDe(1, Unidad::Meses).rango(ahora());
        let h = medir(&c, r, &AtomicBool::new(false));
        assert_eq!((h.archivos.len(), h.tam), (1, 5));
        let a = Avance::default();
        limpiar(&c, &h, r, &a);
        assert_eq!((a.libres.load(Ordering::Relaxed), a.saltados.load(Ordering::Relaxed)), (5, 0));
        // La carpeta que quedo vacia se va; la que tiene algo, no.
        assert!(!d.join("a\\b").exists() && d.join("a\\nuevo.tmp").exists() && d.join("suelto.tmp").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Lo que se uso despues de medir ya no es viejo: se queda.
    #[test]
    fn comprueba_antes_de_borrar() {
        let d = carpeta("cambio");
        let f = d.join("x.tmp");
        std::fs::write(&f, "1").unwrap();
        envejecer(&f, 40);
        let c = cat(vec![Raiz { dir: d.clone(), nombres: &[], hondo: true }]);
        let r = Edad::MasDe(1, Unidad::Meses).rango(ahora());
        let h = medir(&c, r, &AtomicBool::new(false));
        std::fs::write(&f, "en uso otra vez").unwrap();
        let a = Avance::default();
        limpiar(&c, &h, r, &a);
        assert!(f.exists() && a.saltados.load(Ordering::Relaxed) == 1);
        // Tampoco lo que otro programa tiene abierto sin dejar borrar.
        use std::os::windows::fs::OpenOptionsExt;
        let abierto = std::fs::File::options().read(true).share_mode(1).open(&f).unwrap();
        let h = medir(&c, Rango::default(), &AtomicBool::new(false));
        limpiar(&c, &h, Rango::default(), &a);
        drop(abierto);
        assert!(f.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Un enlace de carpeta dentro de los temporales no lleva a borrar lo de otra parte.
    #[test]
    fn no_sigue_enlaces() {
        let (d, fuera) = (carpeta("enlace"), carpeta("fuera"));
        std::fs::write(fuera.join("contrato.pdf"), "mio").unwrap();
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(d.join("salto")).arg(&fuera).output().unwrap().status.success();
        assert!(ok);
        let c = cat(vec![Raiz { dir: d.clone(), nombres: &[], hondo: true }]);
        assert!(medir(&c, Rango::default(), &AtomicBool::new(false)).vacio());
        // Ni aunque el enlace aparezca despues de medir.
        let trampa = Hallazgo { archivos: vec![Hallado { ruta: d.join("salto\\contrato.pdf"), tam: 3, fecha: 0 }], ..Default::default() };
        limpiar(&c, &trampa, Rango::default(), &Avance::default());
        assert!(fuera.join("contrato.pdf").exists());
        let _ = std::fs::remove_dir(d.join("salto"));
        let _ = (std::fs::remove_dir_all(&d), std::fs::remove_dir_all(&fuera));
    }
}

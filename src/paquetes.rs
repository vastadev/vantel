//! Actualizaciones de programas: revisa winget, Scoop y Chocolatey, deja elegir que actualizar y
//! lo actualiza uno por uno.
//!
//! Todo corre en hilos propios: la barra y el panel solo leen el estado. Las fuentes que no estan
//! instaladas en el equipo se saltan sin error. Cada cuanto se revisa, que fuentes se usan y que
//! programas se ignoran sale de `config::Paquetes`; el widget "paquetes" lo enciende o lo apaga.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::Paquetes as Cfg;

const SIN_VENTANA: u32 = 0x0800_0000;
/// Tope para revisar una fuente.
const LIMITE_REVISAR: Duration = Duration::from_secs(5 * 60);
/// Tope para actualizar un programa (algunos instaladores son lentos).
const LIMITE_INSTALAR: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Fuente {
    Winget,
    Scoop,
    Choco,
    Pip,
}

impl Fuente {
    pub const TODAS: [Fuente; 4] = [Fuente::Winget, Fuente::Scoop, Fuente::Choco, Fuente::Pip];

    pub fn clave(self) -> &'static str {
        match self {
            Fuente::Winget => "winget",
            Fuente::Scoop => "scoop",
            Fuente::Choco => "choco",
            Fuente::Pip => "pip",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Fuente::Winget => "winget",
            Fuente::Scoop => "Scoop",
            Fuente::Choco => "Chocolatey",
            Fuente::Pip => "pip (Python)",
        }
    }

    fn activa(self, c: &Cfg) -> bool {
        match self {
            Fuente::Winget => c.winget,
            Fuente::Scoop => c.scoop,
            Fuente::Choco => c.choco,
            Fuente::Pip => c.pip,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Paquete {
    pub fuente: Fuente,
    pub id: String,
    pub nombre: String,
    pub actual: String,
    pub nueva: String,
    /// Solo pip: el python.exe al que pertenece, si no es el principal.
    pub donde: String,
}

impl Paquete {
    /// "fuente:id", unica entre fuentes. Es lo que se guarda en la lista de ignorados.
    pub fn clave(&self) -> String {
        if self.donde.is_empty() {
            return format!("{}:{}", self.fuente.clave(), self.id);
        }
        // El mismo paquete en otro Python es otra cosa: se actualiza y se ignora aparte.
        format!("{}:{}@{}", self.fuente.clave(), self.id, self.donde)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Resultado {
    EnCola,
    Instalando,
    Listo,
    Fallo(String),
}

#[derive(Default)]
pub struct Estado {
    pub lista: Vec<Paquete>,
    pub revisando: bool,
    pub instalando: bool,
    /// Segundos Unix de la ultima revision terminada.
    pub ultima: Option<u64>,
    pub elegidos: HashSet<String>,
    pub resultados: HashMap<String, Resultado>,
    pub pagina: usize,
    /// Fuentes encontradas en el equipo (en la ultima revision).
    pub halladas: Vec<Fuente>,
    /// Ignorados que tienen version nueva (para mostrarlos con nombre en el Actualizador).
    pub ocultos: Vec<Paquete>,
    /// Cantidad que ya se aviso, para no repetir el mismo aviso.
    avisado: usize,
}

static INICIADO: AtomicBool = AtomicBool::new(false);
static CFG: Mutex<Option<(Cfg, bool)>> = Mutex::new(None);

fn estado() -> &'static Mutex<Estado> {
    static E: OnceLock<Mutex<Estado>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(Estado::default()))
}

fn cfg() -> (Cfg, bool) {
    CFG.lock().ok().and_then(|c| c.clone()).unwrap_or_else(|| (Cfg::default(), false))
}

fn ahora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Lee el estado para dibujarlo.
pub fn leer<R>(f: impl FnOnce(&Estado) -> R) -> R {
    let e = estado().lock().unwrap_or_else(|p| p.into_inner());
    f(&e)
}

/// Datos de muestra para las fotos de prueba.
#[cfg(test)]
pub(crate) fn ejemplo(lista: Vec<Paquete>, elegidos: &[String]) {
    INICIADO.store(true, Ordering::SeqCst);
    cambiar(|e| {
        e.lista = lista;
        e.elegidos = elegidos.iter().cloned().collect();
        e.halladas = vec![Fuente::Winget, Fuente::Scoop, Fuente::Pip];
        e.ultima = Some(1_790_000_000);
    });
}

fn cambiar<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    let mut e = estado().lock().unwrap_or_else(|p| p.into_inner());
    f(&mut e)
}

/// Pasa las opciones (al iniciar y cada vez que cambia la config). Con el widget activo arranca el hilo.
pub fn configurar(c: &Cfg, activo: bool) {
    if let Ok(mut g) = CFG.lock() {
        *g = Some((c.clone(), activo));
    }
    // Lo recien ignorado sale de la lista al momento.
    cambiar(|e| {
        // Lo recien ignorado pasa a ocultos; lo que se dejo de ignorar vuelve a la lista.
        let (ign, resto): (Vec<Paquete>, Vec<Paquete>) = std::mem::take(&mut e.lista).into_iter().partition(|p| c.ignorados.contains(&p.clave()));
        e.lista = resto;
        e.ocultos.extend(ign);
        let (volver, quedan): (Vec<Paquete>, Vec<Paquete>) = std::mem::take(&mut e.ocultos).into_iter().partition(|p| !c.ignorados.contains(&p.clave()));
        e.ocultos = quedan;
        e.lista.extend(volver);
        e.lista.sort_by_key(|p| p.nombre.to_lowercase());
        let claves: HashSet<String> = e.lista.iter().map(|p| p.clave()).collect();
        e.elegidos.retain(|k| claves.contains(k));
    });
    if activo && !INICIADO.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| loop {
            let (c, activo) = cfg();
            let toca = leer(|e| {
                !e.revisando
                    && !e.instalando
                    && c.cada_horas > 0
                    && e.ultima.map(|u| ahora().saturating_sub(u) >= c.cada_horas as u64 * 3600).unwrap_or(true)
            });
            // El Actualizador (otro proceso) instalo algo: se revisa de nuevo para quedar al dia.
            let marcado = leer(|e| !e.revisando && !e.instalando && marca().is_some_and(|m| e.ultima.is_none_or(|u| m > u)));
            if activo && (toca || marcado) {
                revisar();
            }
            std::thread::sleep(Duration::from_secs(30));
        });
    }
}

/// Revisa ya, en otro hilo (boton Revisar del panel).
pub fn revisar_ahora() {
    if leer(|e| e.revisando || e.instalando) {
        return;
    }
    std::thread::spawn(revisar);
}

fn revisar() {
    cambiar(|e| e.revisando = true);
    let (c, _) = cfg();
    let mut lista = Vec::new();
    let mut halladas = Vec::new();
    for f in Fuente::TODAS {
        if !f.activa(&c) || !existe(f) {
            continue;
        }
        halladas.push(f);
        match buscar(f, &c) {
            Ok(mut v) => lista.append(&mut v),
            Err(err) => crate::config::log(&format!("Paquetes: {} no respondio: {err}", f.nombre())),
        }
    }
    let (ocultos, mut lista): (Vec<Paquete>, Vec<Paquete>) = lista.into_iter().partition(|p| c.ignorados.contains(&p.clave()));
    lista.sort_by_key(|p| p.nombre.to_lowercase());
    let n = lista.len();
    let avisar = cambiar(|e| {
        let antes: HashSet<String> = e.lista.iter().map(|p| p.clave()).collect();
        // Lo nuevo entra elegido; lo que ya estaba conserva lo que eligio el usuario.
        // Las de version desconocida entran sin elegir (pueden ser avisos falsos), salvo que se pida.
        let elegidos: HashSet<String> = lista.iter().filter(|p| if antes.contains(&p.clave()) { e.elegidos.contains(&p.clave()) } else { c.desconocidos || !version_desconocida(&p.actual) }).map(|p| p.clave()).collect();
        e.elegidos = elegidos;
        e.resultados.retain(|_, r| matches!(r, Resultado::Fallo(_)));
        e.lista = lista;
        e.halladas = halladas;
        e.ocultos = ocultos;
        e.revisando = false;
        e.ultima = Some(ahora());
        e.pagina = 0;
        let avisar = c.avisar && n > 0 && n != e.avisado;
        e.avisado = n;
        avisar
    });
    if avisar {
        let cuerpo = if n == 1 { crate::i18n::tr("Hay 1 programa para actualizar.").to_string() } else { crate::i18n::fmt("Hay {} programas para actualizar.", &[&n]) };
        crate::notificaciones::notificar_propio(crate::i18n::tr("Actualizaciones de programas"), &cuerpo);
    }
    if c.auto && n > 0 {
        // Las de version desconocida nunca se actualizan solas (sin opcion): seguirian "desconocidas"
        // despues de actualizar y se reinstalarian en cada revision.
        let todas: Vec<String> = leer(|e| e.lista.iter().filter(|p| c.desconocidos || !version_desconocida(&p.actual)).map(|p| p.clave()).collect());
        if !todas.is_empty() {
            actualizar(todas);
        }
    }
}

/// Actualiza los programas indicados (claves "fuente:id"), uno tras otro, y despues vuelve a revisar.
pub fn actualizar(claves: Vec<String>) {
    let paquetes: Vec<Paquete> = cambiar(|e| {
        if e.instalando || e.revisando {
            return Vec::new();
        }
        let v: Vec<Paquete> = e.lista.iter().filter(|p| claves.contains(&p.clave())).cloned().collect();
        if !v.is_empty() {
            e.instalando = true;
            for p in &v {
                e.resultados.insert(p.clave(), Resultado::EnCola);
            }
        }
        v
    });
    if paquetes.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let (mut ok, mut mal) = (0, 0);
        for p in &paquetes {
            cambiar(|e| e.resultados.insert(p.clave(), Resultado::Instalando));
            let r = instalar(p);
            crate::config::log(&format!("Paquetes: {} {} -> {}: {:?}", p.fuente.nombre(), p.id, p.nueva, r));
            match r {
                Ok(()) => ok += 1,
                Err(_) => mal += 1,
            }
            cambiar(|e| {
                e.resultados.insert(p.clave(), match r {
                    Ok(()) => Resultado::Listo,
                    Err(m) => Resultado::Fallo(m),
                })
            });
        }
        cambiar(|e| e.instalando = false);
        marcar();
        let cuerpo = if mal == 0 { crate::i18n::fmt("{} programas actualizados.", &[&ok]) } else { crate::i18n::fmt("{} actualizados, {} con error.", &[&ok, &mal]) };
        crate::notificaciones::notificar_propio(crate::i18n::tr("Actualizaciones de programas"), &cuerpo);
        revisar();
    });
}

fn ruta_marca() -> std::path::PathBuf {
    crate::config::carpeta().join("paquetes.cambio")
}

/// Deja la marca de "se instalo algo" (segundos Unix), para que la barra vuelva a revisar.
fn marcar() {
    let _ = std::fs::write(ruta_marca(), ahora().to_string());
}

fn marca() -> Option<u64> {
    std::fs::read_to_string(ruta_marca()).ok()?.trim().parse().ok()
}

pub fn actualizar_elegidos() {
    let v = leer(|e| e.lista.iter().map(|p| p.clave()).filter(|k| e.elegidos.contains(k)).collect());
    actualizar(v);
}

pub fn alternar(clave: &str) {
    cambiar(|e| {
        if !e.elegidos.remove(clave) {
            e.elegidos.insert(clave.to_string());
        }
    });
}

/// Elige todos, o ninguno si ya estaban todos.
pub fn alternar_todos() {
    cambiar(|e| {
        if e.elegidos.len() == e.lista.len() {
            e.elegidos.clear();
        } else {
            e.elegidos = e.lista.iter().map(|p| p.clave()).collect();
        }
    });
}

pub fn pagina(delta: i32, por_pagina: usize) {
    cambiar(|e| {
        let paginas = e.lista.len().div_ceil(por_pagina.max(1)).max(1);
        e.pagina = (e.pagina as i32 + delta).clamp(0, paginas as i32 - 1) as usize;
    });
}

/// Texto del widget: cuantos hay (vacio si no hay nada).
pub fn texto() -> String {
    leer(|e| {
        if e.instalando {
            "…".to_string()
        } else if e.lista.is_empty() {
            String::new()
        } else {
            e.lista.len().to_string()
        }
    })
}

pub fn hay_algo() -> bool {
    leer(|e| !e.lista.is_empty() || e.instalando)
}

/// "hace 5 min", para el panel.
pub fn revisado_hace() -> Option<String> {
    let u = leer(|e| e.ultima)?;
    let s = ahora().saturating_sub(u);
    Some(if s < 60 {
        crate::i18n::tr("recién").to_string()
    } else if s < 3600 {
        crate::i18n::fmt("hace {} min", &[&(s / 60)])
    } else {
        crate::i18n::fmt("hace {} h", &[&(s / 3600)])
    })
}

// ---------------------------------------------------------------------------------------------
// Fuentes

fn existe(f: Fuente) -> bool {
    static CACHE: Mutex<Option<(Instant, HashMap<Fuente, bool>)>> = Mutex::new(None);
    if let Ok(mut g) = CACHE.lock() {
        if g.as_ref().map(|(t, _)| t.elapsed() > Duration::from_secs(600)).unwrap_or(true) {
            *g = Some((Instant::now(), HashMap::new()));
        }
        if let Some((_, m)) = g.as_mut() {
            return *m.entry(f).or_insert_with(|| {
                let exe = match f {
                    Fuente::Winget => "winget",
                    Fuente::Scoop => "scoop",
                    Fuente::Choco => "choco",
                    Fuente::Pip => "pip",
                };
                if f == Fuente::Pip && !pythons().is_empty() {
                    return true;
                }
                Command::new("where.exe").arg(exe).creation_flags(SIN_VENTANA).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
            });
        }
    }
    false
}

fn buscar(f: Fuente, c: &Cfg) -> Result<Vec<Paquete>, String> {
    match f {
        Fuente::Winget => {
            // Siempre con versiones desconocidas (como UniGetUI): esas se listan, pero no entran
            // elegidas ni se actualizan solas salvo que el usuario lo pida en Ajustes.
            let _ = c;
            let args = ["upgrade", "--include-unknown", "--accept-source-agreements", "--disable-interactivity"];
            let (_, salida) = correr("winget", &args, LIMITE_REVISAR)?;
            Ok(leer_winget(&salida))
        }
        Fuente::Scoop => {
            let (_, salida) = correr("scoop.cmd", &["status"], LIMITE_REVISAR)?;
            Ok(leer_scoop(&salida))
        }
        Fuente::Choco => {
            let (_, salida) = correr("choco", &["outdated", "-r", "--ignore-pinned", "--no-color"], LIMITE_REVISAR)?;
            Ok(leer_choco(&salida))
        }
        Fuente::Pip => {
            let lista = |prog: &str, antes: &[&str]| -> Result<Vec<Paquete>, String> {
                let a: Vec<&str> = antes.iter().copied().chain(["list", "--outdated", "--format=json", "--disable-pip-version-check", "--no-input"]).collect();
                Ok(leer_pip(&correr(prog, &a, LIMITE_REVISAR)?.1))
            };
            let todos = pythons();
            if todos.is_empty() {
                return lista("pip", &[]);
            }
            let varios = todos.len() > 1;
            let mut v = Vec::new();
            for (i, (ver, exe)) in todos.iter().enumerate() {
                // Uno puede no traer pip: los demas se revisan igual.
                match lista(exe, &["-m", "pip"]) {
                    Ok(l) => v.extend(l.into_iter().map(|p| Paquete { nombre: if varios { format!("{} (Python {ver})", p.nombre) } else { p.nombre.clone() }, donde: if i == 0 { String::new() } else { exe.clone() }, ..p })),
                    Err(e) => crate::config::log(&format!("Paquetes: Python {ver}: {e}")),
                }
            }
            Ok(v)
        }
    }
}

fn instalar(p: &Paquete) -> Result<(), String> {
    if !id_valido(&p.id) {
        return Err(crate::i18n::tr("Nombre de paquete no válido").into());
    }
    let (ok, salida) = match p.fuente {
        Fuente::Winget => {
            let mut a = vec!["upgrade", "--id", &p.id, "--exact", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"];
            // Con version instalada desconocida, winget no actualiza si no se le pide explicitamente.
            if version_desconocida(&p.actual) {
                a.push("--include-unknown");
            }
            correr("winget", &a, LIMITE_INSTALAR)?
        }
        Fuente::Scoop => correr("scoop.cmd", &["update", &p.id], LIMITE_INSTALAR)?,
        // Chocolatey necesita administrador: se pide permiso (UAC) solo para este paquete, directo a
        // Windows (ShellExecuteEx "runas"), sin PowerShell ni consolas ocultas de por medio.
        Fuente::Choco => elevado("choco", &format!("upgrade {} -y --no-progress", p.id), LIMITE_INSTALAR)?,
        Fuente::Pip => {
            let principal = pythons().into_iter().next().map(|x| x.1);
            let a = ["install", "--upgrade", &p.id, "--disable-pip-version-check", "--no-input"];
            match if p.donde.is_empty() { principal } else { Some(p.donde.clone()) } {
                Some(exe) => correr(&exe, &["-m", "pip"].into_iter().chain(a).collect::<Vec<_>>(), LIMITE_INSTALAR)?,
                None => correr("pip", &a, LIMITE_INSTALAR)?,
            }
        }
    };
    if ok {
        Ok(())
    } else {
        let ultima = salida.lines().map(|l| l.rsplit('\r').next().unwrap_or("").trim()).filter(|l| l.len() > 3).last().unwrap_or("").to_string();
        Err(if ultima.is_empty() { crate::i18n::tr("Terminó con error").into() } else { ultima })
    }
}

/// Solo letras, numeros y . - _ + : evita que un nombre raro se cuele en la linea de comandos.
fn id_valido(s: &str) -> bool {
    !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_alphanumeric() || ".-_+".contains(c))
}

/// Corre un programa sin ventana y junta su salida. Devuelve (termino bien, salida).
/// Ejecuta un programa como administrador (pide UAC) y espera a que termine.
fn elevado(prog: &str, args: &str, limite: Duration) -> Result<(bool, String), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SEE_MASK_NO_CONSOLE, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let (exe, par) = (HSTRING::from(prog), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NO_CONSOLE,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(par.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| crate::i18n::tr("Se canceló el permiso de administrador").to_string())?;
        if info.hProcess.is_invalid() {
            return Err(crate::i18n::tr("Terminó con error").into());
        }
        let ok = WaitForSingleObject(info.hProcess, limite.as_millis().min(u32::MAX as u128) as u32) == WAIT_OBJECT_0;
        let mut codigo = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut codigo);
        let _ = CloseHandle(info.hProcess);
        Ok((ok && codigo == 0, String::new()))
    }
}

fn correr(prog: &str, args: &[&str], limite: Duration) -> Result<(bool, String), String> {
    let mut hijo = Command::new(prog)
        .args(args)
        .creation_flags(SIN_VENTANA)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // La salida se lee en otros hilos para que el programa no se trabe con el buffer lleno.
    let mut so = hijo.stdout.take();
    let mut se = hijo.stderr.take();
    let h1 = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(s) = so.as_mut() {
            let _ = s.read_to_end(&mut b);
        }
        b
    });
    let h2 = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(s) = se.as_mut() {
            let _ = s.read_to_end(&mut b);
        }
        b
    });
    let inicio = Instant::now();
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if inicio.elapsed() > limite => {
                let _ = hijo.kill();
                let _ = hijo.wait();
                return Err(crate::i18n::tr("Tardó demasiado y se canceló").into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let mut b = h1.join().unwrap_or_default();
    b.extend(h2.join().unwrap_or_default());
    Ok((estado.success(), String::from_utf8_lossy(&b).into_owned()))
}

// ---------------------------------------------------------------------------------------------
// Lectura de las tablas que imprimen winget y Scoop

/// Busca las tablas (un encabezado, una linea de guiones y filas) y corta cada fila en columnas.
/// Las columnas salen de los grupos de guiones (Scoop) o, si la linea de guiones es continua
/// (winget), de donde empieza cada palabra del encabezado.
fn tablas(s: &str) -> Vec<Vec<Vec<String>>> {
    let lineas: Vec<Vec<char>> = s.lines().map(|l| l.rsplit('\r').next().unwrap_or("").chars().collect()).collect();
    let mut out = Vec::new();
    for i in 1..lineas.len() {
        let guiones = &lineas[i];
        let largo = guiones.iter().rposition(|c| *c != ' ').map(|p| p + 1).unwrap_or(0);
        if largo < 10 || !guiones[..largo].iter().all(|c| *c == '-' || *c == ' ') {
            continue;
        }
        let mut inicios = Vec::new();
        if guiones[..largo].contains(&' ') {
            for (k, c) in guiones[..largo].iter().enumerate() {
                if *c == '-' && (k == 0 || guiones[k - 1] == ' ') {
                    inicios.push(k);
                }
            }
        } else {
            let cab = &lineas[i - 1];
            for (k, c) in cab.iter().enumerate() {
                if !c.is_whitespace() && (k == 0 || cab[k - 1].is_whitespace()) {
                    inicios.push(k);
                }
            }
        }
        if inicios.len() < 3 {
            continue;
        }
        let mut filas = Vec::new();
        for l in &lineas[i + 1..] {
            if l.iter().all(|c| c.is_whitespace()) {
                break;
            }
            let cols: Vec<String> = inicios
                .iter()
                .enumerate()
                .map(|(k, &a)| {
                    let b = inicios.get(k + 1).copied().unwrap_or(l.len()).min(l.len());
                    if a >= b { String::new() } else { l[a..b].iter().collect::<String>().trim().to_string() }
                })
                .collect();
            filas.push(cols);
        }
        out.push(filas);
    }
    out
}

/// "Unknown", "Desconocido", "< 1.2"... (winget no sabe que version esta instalada).
fn version_desconocida(v: &str) -> bool {
    let v = v.trim().to_lowercase();
    v == "unknown" || v.starts_with("descon") || v.starts_with('<')
}

fn leer_winget(s: &str) -> Vec<Paquete> {
    let mut v = Vec::new();
    for t in tablas(s) {
        for f in t {
            // Nombre, Id, Version, Disponible, Origen
            if f.len() < 4 || !id_valido(&f[1]) || f[2].is_empty() || f[3].is_empty() {
                continue;
            }
            v.push(Paquete { fuente: Fuente::Winget, id: f[1].clone(), nombre: f[0].clone(), actual: f[2].clone(), nueva: f[3].clone(), donde: String::new() });
        }
    }
    v
}

fn leer_scoop(s: &str) -> Vec<Paquete> {
    let mut v = Vec::new();
    for t in tablas(s) {
        for f in t {
            // Name, Installed Version, Latest Version, ...
            if f.len() < 3 || !id_valido(&f[0]) || f[2].is_empty() || f[1] == f[2] {
                continue;
            }
            v.push(Paquete { fuente: Fuente::Scoop, id: f[0].clone(), nombre: f[0].clone(), actual: f[1].clone(), nueva: f[2].clone(), donde: String::new() });
        }
    }
    v
}

/// Todos los Python instalados (version, python.exe), el principal primero. Los dice su lanzador.
fn pythons() -> Vec<(String, String)> {
    correr("py", &["-0p"], Duration::from_secs(20)).map(|r| leer_pythons(&r.1)).unwrap_or_default().into_iter().filter(|p| std::path::Path::new(&p.1).is_file()).collect()
}

/// Lineas como « -V:3.14 *        C:\\…\\python.exe»; el asterisco marca el principal.
fn leer_pythons(s: &str) -> Vec<(String, String)> {
    let mut v: Vec<(bool, String, String)> = s
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let ver = l.strip_prefix("-V:").or_else(|| l.strip_prefix('-'))?.split_whitespace().next()?;
            let i = l.find(":\\")?.checked_sub(1)?;
            Some((l[..i].contains('*'), ver.rsplit('/').next().unwrap_or(ver).to_string(), l[i..].trim().to_string()))
        })
        .collect();
    v.sort_by_key(|x| !x.0);
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

/// Salida JSON de `pip list --outdated --format=json`.
fn leer_pip(s: &str) -> Vec<Paquete> {
    let ini = s.find('[').unwrap_or(0);
    let v: Vec<serde_json::Value> = serde_json::from_str(s[ini..].trim()).unwrap_or_default();
    v.iter()
        .filter_map(|e| {
            let id = e.get("name")?.as_str()?.to_string();
            Some(Paquete { fuente: Fuente::Pip, nombre: id.clone(), id, actual: e.get("version")?.as_str()?.into(), nueva: e.get("latest_version")?.as_str()?.into(), donde: String::new() })
        })
        .collect()
}

fn leer_choco(s: &str) -> Vec<Paquete> {
    s.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.trim().split('|').collect();
            if p.len() < 4 || p[3].eq_ignore_ascii_case("true") || !id_valido(p[0]) || p[1] == p[2] {
                return None;
            }
            Some(Paquete { fuente: Fuente::Choco, id: p[0].into(), nombre: p[0].into(), actual: p[1].into(), nueva: p[2].into(), donde: String::new() })
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn winget() {
        let fila = |a: &str, b: &str, c: &str, d: &str, e: &str| format!("{a:<21}{b:<28}{c:<9}{d:<10}{e}\n");
        let s = format!(
            "   - \r   \\ \r{}{}\n{}{}2 upgrades available.\n",
            fila("Name", "Id", "Version", "Available", "Source"),
            "-".repeat(72),
            fila("Visual Studio Code", "Microsoft.VisualStudioCode", "1.90.0", "1.91.0", "winget"),
            fila("7-Zip", "7zip.7zip", "23.01", "24.07", "winget"),
        );
        let v = leer_winget(&s);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].id, "7zip.7zip");
        assert_eq!(v[1].nueva, "24.07");
    }

    #[test]
    fn scoop() {
        let s = "Name   Installed Version Latest Version Missing Dependencies Info\n----   ----------------- -------------- -------------------- ----\ngit    2.44.0            2.45.1\nnodejs 20.1.0            22.2.0\n";
        let v = leer_scoop(s);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].actual, "2.44.0");
        assert_eq!(v[1].nueva, "22.2.0");
    }

    #[test]
    fn pip() {
        let v = leer_pip(r#"[{"name": "pypdf", "version": "7.3.0", "latest_version": "7.3.1", "latest_filetype": "wheel"}]"#);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].id.as_str(), v[0].nueva.as_str()), ("pypdf", "7.3.1"));
    }

    #[test]
    fn varios_python() {
        let v = leer_pythons(" -V:3.12          C:\\Py 312\\python.exe\r\n -V:3.14 *        C:\\Py314\\python.exe\r\n -V:Astral/CPython3.11 D:\\a\\python.exe\r\nNo installed Pythons\r\n");
        assert_eq!(v, [("3.14".to_string(), "C:\\Py314\\python.exe".to_string()), ("3.12".into(), "C:\\Py 312\\python.exe".into()), ("CPython3.11".into(), "D:\\a\\python.exe".into())]);
        let p = |donde: &str| Paquete { fuente: Fuente::Pip, id: "x".into(), nombre: "x".into(), actual: "1".into(), nueva: "2".into(), donde: donde.into() };
        assert_eq!(p("").clave(), "pip:x");
        assert_ne!(p("").clave(), p("C:\\a\\python.exe").clave());
    }

    /// Los de este equipo: cargo test python_reales -- --ignored --nocapture
    #[test]
    #[ignore]
    fn python_reales() {
        println!("{:?}", pythons());
        for p in buscar(Fuente::Pip, &Cfg::default()).unwrap() {
            println!("{} {} → {} [{}]", p.nombre, p.actual, p.nueva, p.clave());
        }
    }

    #[test]
    fn choco() {
        let v = leer_choco("git|2.44.0|2.45.1|false\nnode|20|22|true\n");
        assert_eq!(v.len(), 1);
    }
}

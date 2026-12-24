//! Desinstalador de Vantel (`vantel.exe --desinstalador`), al estilo de Bulk Crap Uninstaller.
//!
//! - Lista los programas instalados: claves Uninstall de HKLM (64 y 32 bits) y HKCU, mas las
//!   apps de la Tienda (MSIX) que se pueden quitar. Nombre, editor, version, tamano, fecha e icono.
//! - Buscar, filtrar (todos, escritorio, Tienda, rotos) y ordenar por cualquier columna.
//! - Seleccion multiple y desinstalacion en cola, una a la vez (UninstallString, o la silenciosa
//!   si se pide y existe). Se espera tambien a los procesos hijos del desinstalador (Inno y NSIS
//!   se copian a Temp y el original sale enseguida).
//! - Al terminar busca restos (carpetas en Program Files, AppData y ProgramData, claves en
//!   Software) y los ofrece; las carpetas van a la papelera y las claves se respaldan en un .reg
//!   antes de borrarse.
//! - Detecta entradas rotas (el desinstalador ya no existe) y permite quitarlas del registro.
//!
//! Nada se borra sin que el usuario lo confirme.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use egui::{Color32, RichText, Sense};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

use crate::ajustes::{mezcla, tarjeta, tenue, texto, verde};
use crate::explorador::datos::tamano;
use crate::kit;

const UNINST: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

fn tr(s: &'static str) -> &'static str {
    crate::i18n::tr(s)
}

/// Abre el desinstalador en un proceso aparte.
pub(crate) fn abrir() {
    crate::asociaciones::lanzar("--desinstalador", &[]);
}

// ---------------------------------------------------------------------------------------------
// Modelo
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Origen {
    Hklm64,
    Hklm32,
    Hkcu,
    Tienda,
}

impl Origen {
    fn raiz(self) -> HKEY {
        if self == Origen::Hkcu { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE }
    }
    fn vista(self) -> REG_SAM_FLAGS {
        match self {
            Origen::Hklm32 => KEY_WOW64_32KEY,
            _ => KEY_WOW64_64KEY,
        }
    }
    fn texto(self) -> &'static str {
        match self {
            Origen::Hklm64 => tr("Equipo"),
            Origen::Hklm32 => tr("Equipo (32 bits)"),
            Origen::Hkcu => tr("Usuario"),
            Origen::Tienda => tr("Tienda"),
        }
    }
}

#[derive(Clone)]
struct Prog {
    id: String,
    nombre: String,
    editor: String,
    version: String,
    /// Bytes (EstimatedSize viene en KB).
    tam: u64,
    /// AAAA-MM-DD (o vacio).
    fecha: String,
    icono: String,
    desinst: String,
    silencioso: String,
    ubicacion: String,
    origen: Origen,
    /// Nombre de la subclave en Uninstall (o PackageFullName en la Tienda).
    clave: String,
    msi: bool,
    roto: bool,
    descripcion: String,
}

impl Prog {
    /// Clase del programa, deducida del nombre y del editor: (etiqueta, explicacion, delicado).
    /// Delicado = conviene no quitarlo sin saber (Windows, controladores, componentes compartidos).
    fn clase(&self) -> Option<(&'static str, &'static str, bool)> {
        let n = self.nombre.to_lowercase();
        let e = self.editor.to_lowercase();
        let c = self.clave.to_lowercase();
        let tiene = |l: &[&str]| l.iter().any(|x| contiene(&n, x) || contiene(&c, x));
        let de = |l: &[&str]| l.iter().any(|x| contiene(&e, x));
        // 1. Componentes compartidos (runtimes, bibliotecas).
        if tiene(&["visual c++", "vc_redist", "vcredist", "redistributable", ".net", "dotnet", "runtime", "directx", "webview2", "vclibs", "ui.xaml", "windowsappruntime", "appruntime", "openal", "physx", "vulkan", "java(tm)", "java 8", "jre", "jdk", "xna framework", "silverlight", "msxml", "sql server compact", "odbc driver", "ole db", "access database engine", "visual studio tools for", "native image", "framework", "sdk arm", "python launcher", "microsoft update health", "edge update", "bonjour", "vclibs", "net native", "services store engagement", "windows desktop runtime", "asp.net", "powershell 7"]) {
            return Some((tr("Componente"), tr("Biblioteca o motor que usan otros programas para funcionar. Quitarlo puede romperlos."), true));
        }
        // 2. Controladores y software de hardware.
        if tiene(&["driver", "controlador", "chipset", "audio", "realtek", "bluetooth", "wireless", "wi-fi", "wifi", "ethernet", "touchpad", "graphics", "geforce", "physx", "radeon", "adrenalin", "ryzen", "management engine", "rapid storage", "serial io", "thunderbolt", "usb", "firmware", "bios", "printer", "impresora", "scanner", "escáner", "webcam", "hp smart", "epson", "canon", "brother", "logi options", "g hub", "icue", "armoury", "synapse", "dragon center", "steelseries", "ivcam"])
            || de(&["nvidia", "advanced micro devices", "amd", "intel", "realtek", "logitech", "synaptics", "elan micro", "qualcomm", "mediatek", "broadcom", "marvell", "hp inc", "hewlett", "corsair", "razer", "asustek", "micro-star", "gigabyte", "dolby", "dts", "conexant", "cirrus", "tobii"]) {
            return Some((tr("Controlador"), tr("Software de un dispositivo (video, sonido, red, chipset, impresora, periférico…). Quitarlo puede dejar ese hardware sin funcionar bien."), true));
        }
        // 3. Partes de Windows.
        if (de(&["microsoft"]) && tiene(&["windows", "update", "edge", "health", "store", "defender", "onedrive", "teams machine", "gaming services", "xbox", "app installer", "desktopappinstaller", "web experience", "widgets", "copilot", "photos", "calculator", "camera", "notepad", "paint", "terminal", "snipping", "screen sketch", "clock", "alarms", "sound recorder", "maps", "weather", "mail", "calendar", "people", "your phone", "phone link", "feedback", "get help", "gethelp", "tips", "getstarted", "sticky", "todos", "zune", "media player", "solitaire", "bing", "outlook for windows", "power automate", "family", "quick assist", "dev home", "cross device", "language experience", "hevc", "heif", "webp", "vp9", "av1", "raw image", "mpeg-2", "extension", "screensketch", "screen sketch", "ink handwriting", "handwriting", "speech", "language pack", "paquete de idioma", "compatibility", "compatibilidad", "storepurchase", "purchase", "secure assessment", "ocr", "sechealth", "security health", "ai.", "client.cbs", "startexperiences", "windowsstore", "gamebar", "game bar", "xbox", "edge"]))
            || tiene(&["windows sdk", "windows software development kit", "windows driver kit", "windows app cert", "windows subsystem", "wsl", "windows pc health", "windows performance toolkit", "windows assessment", "microsoft windows ", "windows application compatibility"]) {
            return Some((tr("Sistema"), tr("Parte de Windows o instalada con él. Mejor no quitarla salvo que sepas para qué es."), true));
        }
        // 4. Categorias comunes (no delicadas).
        const TABLA: &[(&[&str], &[&str], &str, &str)] = &[
            (&["chrome", "firefox", "edge", "opera", "brave", "vivaldi", "tor browser", "arc", "zen browser", "librewolf", "waterfox", "thorium", "chromium", "duckduckgo"], &["mozilla", "opera", "brave", "vivaldi"], "Navegador", "Navegador web para abrir páginas de internet."),
            (&["steam", "epic games", "roblox", "battle.net", "ubisoft", "ea app", "origin", "gog galaxy", "riot", "league of legends", "valorant", "minecraft", "fortnite", "xbox", "playnite", "heroic", "itch", "rockstar", "game", "juego", "over the hill", "genshin", "osu"], &["valve", "epic games", "roblox", "blizzard", "ubisoft", "electronic arts", "riot", "mojang", "rockstar", "cd projekt", "hoyoverse", "bethesda"], "Juego", "Juego o tienda/lanzador de juegos."),
            (&["visual studio", "vs code", "vscode", "cursor", "git", "github", "python", "node", "nodejs", "rust", "rustup", "go programming", "golang", "java", "jetbrains", "intellij", "pycharm", "android studio", "docker", "postman", "inno setup", "nsis", "cmake", "llvm", "mingw", "msys", "anaconda", "miniconda", "sublime", "notepad++", "neovim", "vim", "wireshark", "putty", "winscp", "filezilla", "heidisql", "dbeaver", "mysql", "postgres", "mongodb", "sqlite", "redis", "unity", "unreal", "godot", "blender", "application verifier", "debugg", "sdk", "kit", "compiler", "ide", "windsurf", "zed"], &["jetbrains", "github", "python software", "docker", "the git development", "openjs", "rust", "unity", "epic games"], "Desarrollo", "Herramienta para programar, compilar o administrar código y servidores."),
            (&["discord", "whatsapp", "telegram", "signal", "zoom", "teams", "skype", "slack", "messenger", "line", "viber", "webex", "element", "thunderbird", "outlook", "mailspring", "wechat"], &["discord", "whatsapp", "telegram", "zoom", "slack", "meta"], "Comunicación", "Chat, llamadas, videollamadas o correo."),
            (&["vlc", "spotify", "itunes", "apple music", "obs", "audacity", "foobar", "winamp", "aimp", "musicbee", "mpc-hc", "mpc-be", "potplayer", "kmplayer", "media player", "k-lite", "codec", "handbrake", "shotcut", "davinci", "kdenlive", "premiere", "after effects", "audition", "capcut", "clipchamp", "netflix", "prime video", "disney", "youtube", "plex", "kodi", "jellyfin", "streamlabs", "nvidia broadcast", "voicemeeter", "equalizer apo", "itunes"], &["videolan", "spotify", "obs project"], "Multimedia", "Reproduce, graba o edita audio y video."),
            (&["photoshop", "illustrator", "indesign", "lightroom", "gimp", "inkscape", "krita", "paint.net", "affinity", "figma", "canva", "coreldraw", "sketchup", "autocad", "fusion 360", "irfanview", "xnview", "faststone", "sharex", "greenshot", "lightshot"], &["adobe", "autodesk", "corel", "serif"], "Diseño", "Diseño gráfico, fotos, dibujo o modelado."),
            (&["office", "word", "excel", "powerpoint", "onenote", "libreoffice", "openoffice", "wps", "acrobat", "adobe reader", "foxit", "sumatra", "pdf", "obsidian", "notion", "evernote", "joplin", "calibre", "kindle", "zotero", "mendeley", "grammarly", "deepl", "todoist", "trello"], &["the document foundation", "foxit", "obsidian", "notion"], "Oficina", "Documentos, PDF, notas, hojas de cálculo o productividad."),
            (&["google drive", "onedrive", "dropbox", "mega", "icloud", "box drive", "nextcloud", "pcloud", "sync.com", "syncthing", "resilio"], &["dropbox", "mega limited", "nextcloud"], "Nube", "Sincroniza tus archivos con la nube."),
            (&["antivirus", "defender", "malwarebytes", "avast", "avg", "kaspersky", "norton", "mcafee", "eset", "bitdefender", "avira", "sophos", "panda", "webroot", "trend micro", "comodo", "glasswire", "bitwarden", "1password", "keepass", "lastpass", "dashlane", "proton pass", "vpn", "nordvpn", "expressvpn", "surfshark", "protonvpn", "mullvad", "wireguard", "openvpn", "cloudflare warp", "veracrypt"], &["malwarebytes", "avast", "kaspersky", "nortonlifelock", "mcafee", "eset", "bitdefender", "bitwarden", "agilebits", "proton"], "Seguridad", "Antivirus, contraseñas, VPN o cifrado."),
            (&["teamviewer", "anydesk", "ultraviewer", "rustdesk", "parsec", "chrome remote", "remote desktop", "vnc", "splashtop", "tailscale", "zerotier", "hamachi", "radmin", "moonlight", "sunshine", "teamspeak", "mremoteng"], &["teamviewer", "anydesk", "tailscale", "parsec"], "Acceso remoto", "Controla o conecta equipos a distancia, o crea redes privadas."),
            (&["7-zip", "winrar", "peazip", "bandizip", "nanazip", "ccleaner", "bleachbit", "revo", "bcuninstaller", "bulk crap", "geek uninstaller", "iobit", "everything", "wiztree", "windirstat", "treesize", "powertoys", "autohotkey", "rufus", "ventoy", "balena", "cpu-z", "gpu-z", "hwinfo", "hwmonitor", "crystaldisk", "speccy", "msi afterburner", "rivatuner", "process explorer", "sysinternals", "unigetui", "wingetui", "chocolatey", "scoop", "ninite", "qbittorrent", "utorrent", "bittorrent", "jdownloader", "internet download manager", "free download manager", "backup", "macrium", "acronis", "hasleo", "easeus", "aomei", "minitool", "partition", "recuva", "teracopy", "fastcopy", "files", "rustyfiles", "explorer", "flow launcher", "wox", "keypirinha", "rainmeter", "translucenttb", "startallback", "open-shell", "fancontrol", "hardwaremonitor", "hardware monitor", "libre hardware", "openhardwaremonitor", "f.lux", "lively", "wallpaper engine", "vantel"], &["igor pavlov", "win.rar", "piriform", "voidtools", "marcin szeniak", "hasleo"], "Utilidad", "Herramienta del sistema: compresión, limpieza, discos, copias de seguridad, descargas…"),
            (&["chatgpt", "copilot", "gemini", "perplexity", "grok", "lm studio", "ollama", "jan ai"], &["openai", "anysphere", "xai"], "IA", "Asistente de inteligencia artificial."),
        ];
        for (nombres, editores, et, ex) in TABLA {
            if tiene(nombres) || de(editores) {
                return Some((tr(et), tr(ex), false));
            }
        }
        if de(&["microsoft"]) {
            if self.origen == Origen::Tienda {
                return Some((tr("Windows"), tr("App incluida con Windows. Se puede quitar; si la necesitas, se reinstala desde la Tienda."), false));
            }
            return Some((tr("Microsoft"), tr("Programa de Microsoft."), false));
        }
        None
    }

    /// Linea corta bajo el nombre: el comentario del propio programa o la explicacion de su clase.
    fn descripcion_corta(&self) -> String {
        if !self.descripcion.is_empty() && self.descripcion.to_lowercase() != self.nombre.to_lowercase() {
            return self.descripcion.clone();
        }
        match self.clase() {
            Some((_, ex, _)) => ex.to_string(),
            None if self.origen == Origen::Tienda => tr("App de la Tienda de Microsoft.").to_string(),
            None if !self.editor.is_empty() => crate::i18n::fmt("Programa de {}.", &[&self.editor]),
            None => String::new(),
        }
    }

    fn ruta_reg(&self) -> String {
        let r = if self.origen == Origen::Hkcu { "HKCU" } else { "HKLM" };
        format!("{r}\\{UNINST}\\{}", self.clave)
    }
}

/// `h` contiene `x`; si `x` es corta (4 letras o menos) tiene que ser una palabra entera.
fn contiene(h: &str, x: &str) -> bool {
    if x.chars().count() > 4 {
        return h.contains(x);
    }
    let mut desde = 0;
    while let Some(i) = h[desde..].find(x) {
        let a = desde + i;
        let b = a + x.len();
        let antes = h[..a].chars().next_back().map(|c| c.is_alphanumeric()).unwrap_or(false);
        let despues = h[b..].chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false);
        if !antes && !despues {
            return true;
        }
        desde = b;
    }
    false
}

#[derive(Clone)]
struct Resto {
    marcado: bool,
    /// Carpeta (true) o clave del registro (false).
    carpeta: bool,
    ruta: String,
    tam: u64,
    /// Para claves: raiz, vista y subclave.
    raiz: Option<(Origen, String)>,
    de: String,
    /// Confianza al estilo de Bulk Crap Uninstaller: <0 mala, 0-1 dudosa, 2-4 buena, 5+ muy buena.
    /// Solo se marcan solos los de confianza buena o mejor.
    conf: i32,
}

/// El color de siempre o, en los temas con colores de estado propios, el que se lee sobre su fondo.
fn de_estado(e: crate::tema::Estado, r: u8, g: u8, b: u8) -> egui::Color32 {
    if crate::tema::t().estados.is_some() { crate::ajustes::c32(crate::tema::estado(e)) } else { egui::Color32::from_rgb(r, g, b) }
}

fn nivel_conf(c: i32) -> (&'static str, egui::Color32) {
    use crate::tema::Estado;
    match c {
        x if x >= 5 => ("Muy segura", de_estado(Estado::Bien, 0x4C, 0xD9, 0x64)),
        2..=4 => (crate::i18n::tr("Segura"), de_estado(Estado::Bien, 0x8E, 0xD9, 0x6A)),
        0..=1 => (crate::i18n::tr("Dudosa"), de_estado(Estado::Aviso, 0xFF, 0xB3, 0x40)),
        _ => (crate::i18n::tr("Riesgosa"), de_estado(Estado::Peligro, 0xFF, 0x5F, 0x57)),
    }
}

/// Puntaje de una carpeta o archivo encontrado (reglas inspiradas en BCU).
fn puntaje_ruta(p: &Path, fuerza: i32) -> i32 {
    let mut c = fuerza;
    let n = norm(&p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
    if CUESTIONABLES.contains(&n.as_str()) {
        c -= 3;
    }
    if !p.is_dir() {
        return c + 1;
    }
    let (mut archivos, mut exes, mut subdirs, mut directos) = (0u32, 0u32, 0u32, 0u32);
    let mut pila = vec![(p.to_path_buf(), 0)];
    while let Some((d, nivel)) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let ep = e.path();
            if ep.is_dir() {
                if nivel == 0 {
                    subdirs += 1;
                }
                if archivos < 5000 {
                    pila.push((ep, nivel + 1));
                }
            } else {
                archivos += 1;
                if nivel == 0 {
                    directos += 1;
                }
                let ext = ep.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if matches!(ext.as_str(), "exe" | "dll" | "sys" | "msi") {
                    exes += 1;
                }
            }
        }
    }
    if archivos == 0 {
        c += 4; // carpeta vacia
    } else if exes > 0 {
        c -= 2; // quedan programas adentro
    }
    if subdirs == 0 {
        c += 1;
    }
    if archivos > 100 {
        c -= 1;
    }
    let _ = directos;
    c
}

#[derive(Default)]
struct Cola {
    pendientes: VecDeque<(Prog, bool)>,
    actual: Option<String>,
    hechos: Vec<(String, bool)>,
    activa: bool,
    total: usize,
}

#[derive(Default)]
struct Comp {
    lista: Mutex<Option<Vec<Prog>>>,
    cargando: AtomicBool,
    iconos: Mutex<Vec<(String, u32, u32, Vec<u8>)>>,
    cola: Mutex<Cola>,
    restos: Mutex<Option<Vec<Resto>>>,
    buscando_restos: AtomicBool,
    /// Que se esta escaneando ahora (para mostrarlo mientras busca restos).
    escaneo: Mutex<String>,
    aviso: Mutex<Option<String>>,
    recargar: AtomicBool,
}

// ---------------------------------------------------------------------------------------------
// Registro
// ---------------------------------------------------------------------------------------------

struct Clave(HKEY);

impl Drop for Clave {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn abrir_clave(raiz: HKEY, sub: &str, acceso: REG_SAM_FLAGS) -> Option<Clave> {
    let mut k = HKEY::default();
    unsafe { RegOpenKeyExW(raiz, &HSTRING::from(sub), 0, acceso, &mut k).is_ok().then_some(Clave(k)) }
}

impl Clave {
    fn subclaves(&self) -> Vec<(String, FILETIME)> {
        let mut v = Vec::new();
        let mut buf = vec![0u16; 512];
        for i in 0.. {
            let mut n = buf.len() as u32;
            let mut ft = FILETIME::default();
            let r = unsafe { RegEnumKeyExW(self.0, i, PWSTR(buf.as_mut_ptr()), &mut n, None, PWSTR::null(), None, Some(&mut ft)) };
            if r == ERROR_NO_MORE_ITEMS {
                break;
            }
            if r.is_ok() {
                v.push((String::from_utf16_lossy(&buf[..n as usize]), ft));
            }
            if i > 20000 {
                break;
            }
        }
        v
    }
    fn texto(&self, nombre: &str) -> Option<String> {
        unsafe {
            let n = HSTRING::from(nombre);
            let mut tipo = REG_VALUE_TYPE::default();
            let mut largo = 0u32;
            if RegQueryValueExW(self.0, &n, None, Some(&mut tipo), None, Some(&mut largo)).is_err() || largo == 0 {
                return None;
            }
            if tipo != REG_SZ && tipo != REG_EXPAND_SZ {
                return None;
            }
            let mut buf = vec![0u16; largo as usize / 2 + 1];
            let mut l2 = (buf.len() * 2) as u32;
            RegQueryValueExW(self.0, &n, None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut l2)).ok().ok()?;
            let fin = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..fin]).trim().to_string();
            (!s.is_empty()).then_some(s)
        }
    }
    fn dword(&self, nombre: &str) -> Option<u32> {
        unsafe {
            let mut tipo = REG_VALUE_TYPE::default();
            let mut v = 0u32;
            let mut l = 4u32;
            RegQueryValueExW(self.0, &HSTRING::from(nombre), None, Some(&mut tipo), Some(&mut v as *mut u32 as *mut u8), Some(&mut l)).ok().ok()?;
            (tipo == REG_DWORD).then_some(v)
        }
    }
}

pub(crate) fn expandir(s: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    if !s.contains('%') {
        return s.to_string();
    }
    unsafe {
        let mut buf = vec![0u16; 2048];
        let n = ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut buf)) as usize;
        if n == 0 || n > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..n.saturating_sub(1)])
    }
}

/// Separa una linea de comando en (ejecutable, argumentos).
pub(crate) fn partir(cmd: &str) -> (String, String) {
    let c = cmd.trim();
    if let Some(r) = c.strip_prefix('"') {
        if let Some(f) = r.find('"') {
            return (r[..f].to_string(), r[f + 1..].trim().to_string());
        }
    }
    let l = c.to_lowercase();
    if let Some(p) = l.find(".exe") {
        let e = p + 4;
        return (c[..e].to_string(), c[e..].trim().to_string());
    }
    match c.find(' ') {
        Some(p) => (c[..p].to_string(), c[p + 1..].trim().to_string()),
        None => (c.to_string(), String::new()),
    }
}

fn fecha_de_filetime(ft: FILETIME) -> String {
    use windows::Win32::System::Time::FileTimeToSystemTime;
    let mut st = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut st).is_ok() && st.wYear > 1990 {
            return format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay);
        }
    }
    String::new()
}

fn listar_registro() -> Vec<Prog> {
    let mut v = Vec::new();
    let mut vistos = HashSet::new();
    for origen in [Origen::Hklm64, Origen::Hklm32, Origen::Hkcu] {
        let Some(u) = abrir_clave(origen.raiz(), UNINST, KEY_READ | origen.vista()) else { continue };
        for (nombre_clave, ft) in u.subclaves() {
            let Some(k) = abrir_clave(origen.raiz(), &format!("{UNINST}\\{nombre_clave}"), KEY_READ | origen.vista()) else { continue };
            let Some(nombre) = k.texto("DisplayName") else { continue };
            if k.dword("SystemComponent") == Some(1) || k.texto("ParentKeyName").is_some() {
                continue;
            }
            if matches!(k.texto("ReleaseType").as_deref(), Some("Update" | "Hotfix" | "Security Update")) {
                continue;
            }
            let msi = k.dword("WindowsInstaller") == Some(1);
            let desinst = k.texto("UninstallString").unwrap_or_default();
            // Sin comando para desinstalar: igual se muestra, como rota. Asi quedaba escondida la
            // entrada «roblox-player» que Roblox dejo al borrarse, y winget/UniGetUI seguian
            // ofreciendo actualizarlo.
            let sin_desinst = desinst.is_empty() && !msi;
            let version = k.texto("DisplayVersion").unwrap_or_default();
            // La misma entrada vista desde las dos vistas del registro (equipos de 32 bits).
            if !vistos.insert((origen == Origen::Hkcu, nombre_clave.to_lowercase(), nombre.clone(), version.clone())) {
                continue;
            }
            let fecha = match k.texto("InstallDate") {
                Some(d) if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) => format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]),
                _ => fecha_de_filetime(ft),
            };
            let roto = sin_desinst || !msi && {
                let (exe, _) = partir(&expandir(&desinst));
                (exe.contains('\\') || exe.contains('/')) && !Path::new(&exe).exists()
            };
            let mut icono = k.texto("DisplayIcon").map(|s| expandir(&s)).unwrap_or_default();
            icono = icono.trim_matches('"').to_string();
            if let Some(p) = icono.rfind(',') {
                if icono[p + 1..].trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) {
                    icono.truncate(p);
                }
            }
            let icono = icono.trim_matches('"').to_string();
            v.push(Prog {
                id: format!("{origen:?}:{nombre_clave}"),
                nombre,
                editor: k.texto("Publisher").unwrap_or_default(),
                version,
                tam: k.dword("EstimatedSize").unwrap_or(0) as u64 * 1024,
                fecha,
                icono,
                desinst,
                silencioso: k.texto("QuietUninstallString").unwrap_or_default(),
                ubicacion: k.texto("InstallLocation").map(|s| expandir(s.trim_matches('"'))).unwrap_or_default(),
                origen,
                clave: nombre_clave,
                msi,
                roto,
                descripcion: k.texto("Comments").unwrap_or_default(),
            });
        }
    }
    v
}

fn listar_tienda() -> Vec<Prog> {
    use std::os::windows::process::CommandExt;
    let ps = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-AppxPackage -PackageTypeFilter Main | Where-Object { -not $_.NonRemovable -and $_.SignatureKind -ne 'System' } | Select-Object Name,PackageFullName,PackageFamilyName,Publisher,Version,InstallLocation | ConvertTo-Json -Compress";
    let Ok(out) = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", ps]).creation_flags(0x0800_0000).output() else { return Vec::new() };
    let txt = String::from_utf8_lossy(&out.stdout);
    let Ok(j) = serde_json::from_str::<serde_json::Value>(txt.trim()) else { return Vec::new() };
    let arr = match j {
        serde_json::Value::Array(a) => a,
        o @ serde_json::Value::Object(_) => vec![o],
        _ => return Vec::new(),
    };
    let s = |o: &serde_json::Value, k: &str| o.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    arr.iter()
        .filter_map(|o| {
            let full = s(o, "PackageFullName");
            if full.is_empty() {
                return None;
            }
            let ubic = s(o, "InstallLocation");
            let mut nombre = s(o, "Name");
            let mut icono = String::new();
            let mut editor_m = String::new();
            if let Ok(m) = std::fs::read_to_string(Path::new(&ubic).join("AppxManifest.xml")) {
                let props = m.find("<Properties>").map(|i| &m[i..]).unwrap_or(&m);
                let etiqueta = |t: &str| -> Option<String> {
                    let a = props.find(&format!("<{t}>"))? + t.len() + 2;
                    let b = props[a..].find(&format!("</{t}>"))?;
                    Some(props[a..a + b].trim().replace("&amp;", "&"))
                };
                if let Some(d) = etiqueta("DisplayName").and_then(|d| recurso(&full, &nombre, &d)) {
                    nombre = d;
                }
                if let Some(d) = etiqueta("PublisherDisplayName").and_then(|d| recurso(&full, &nombre, &d)) {
                    editor_m = d;
                }
                // Icono real de la app: shell:AppsFolder\Familia!IdDeLaApp.
                if let Some(a) = m.find("<Application ") {
                    if let Some(i) = m[a..].find("Id=\"") {
                        let r = &m[a + i + 4..];
                        if let Some(f) = r.find('"') {
                            icono = format!("shell:AppsFolder\\{}!{}", s(o, "PackageFamilyName"), &r[..f]);
                        }
                    }
                }
            }
            let pubr = s(o, "Publisher");
            let mut editor = pubr.split(',').next().unwrap_or("").trim_start_matches("CN=").trim_matches('"').to_string();
            if !editor_m.is_empty() {
                editor = editor_m;
            }
            if nombre == s(o, "Name") {
                nombre = bonito(&nombre);
            }
            let fecha = std::fs::metadata(&ubic).and_then(|m| m.modified()).ok().map(|t| {
                let ns = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64 / 100).unwrap_or(0) + 116_444_736_000_000_000;
                fecha_de_filetime(FILETIME { dwLowDateTime: ns as u32, dwHighDateTime: (ns >> 32) as u32 })
            });
            Some(Prog {
                id: format!("Tienda:{full}"),
                nombre,
                editor,
                version: s(o, "Version"),
                tam: 0,
                fecha: fecha.unwrap_or_default(),
                icono,
                desinst: String::new(),
                silencioso: String::new(),
                ubicacion: ubic,
                origen: Origen::Tienda,
                clave: full,
                msi: false,
                roto: false,
                descripcion: String::new(),
            })
        })
        .collect()
}

/// Texto de un manifiesto: tal cual o, si es «ms-resource:…», leido de los recursos del paquete.
fn recurso(full: &str, nombre_paquete: &str, d: &str) -> Option<String> {
    if d.is_empty() {
        return None;
    }
    let Some(clave) = d.strip_prefix("ms-resource:") else { return Some(d.to_string()) };
    use windows::Win32::UI::Shell::SHLoadIndirectString;
    let uris = if clave.starts_with("//") {
        vec![format!("ms-resource:{clave}")]
    } else if clave.contains('/') {
        vec![format!("ms-resource://{nombre_paquete}/{}", clave.trim_start_matches('/'))]
    } else {
        vec![format!("ms-resource://{nombre_paquete}/Resources/{clave}"), format!("ms-resource://{nombre_paquete}/{clave}"), format!("ms-resource:{clave}")]
    };
    for u in uris {
        let fuente = HSTRING::from(format!("@{{{full}?{u}}}"));
        let mut buf = vec![0u16; 512];
        if unsafe { SHLoadIndirectString(&fuente, &mut buf, None) }.is_ok() {
            let fin = buf.iter().position(|c| *c == 0).unwrap_or(0);
            let t = String::from_utf16_lossy(&buf[..fin]);
            if !t.trim().is_empty() && !t.starts_with("ms-resource") {
                return Some(t.trim().to_string());
            }
        }
    }
    None
}

/// «Microsoft.ScreenSketch» -> «Screen Sketch».
fn bonito(n: &str) -> String {
    let n = n.rsplit('.').next().unwrap_or(n);
    let mut out = String::new();
    let cs: Vec<char> = n.chars().collect();
    for (i, c) in cs.iter().enumerate() {
        if i > 0 && c.is_uppercase() && (cs[i - 1].is_lowercase() || cs.get(i + 1).map(|x| x.is_lowercase()).unwrap_or(false) && cs[i - 1].is_uppercase()) {
            out.push(' ');
        }
        out.push(*c);
    }
    out
}

fn existe(p: &Prog) -> bool {
    if p.origen == Origen::Tienda {
        return Path::new(&p.ubicacion).exists();
    }
    abrir_clave(p.origen.raiz(), &format!("{UNINST}\\{}", p.clave), KEY_READ | p.origen.vista()).is_some()
}

// ---------------------------------------------------------------------------------------------
// Ejecutar y esperar
// ---------------------------------------------------------------------------------------------

/// Lanza un programa (con ShellExecuteEx, que pide permisos si el programa los necesita) y espera
/// a que termine el y todos los procesos que abra. Devuelve false si no se pudo lanzar.
fn lanzar_y_esperar(exe: &str, args: &str, verbo: Option<&str>, oculto: bool) -> bool {
    use windows::Win32::System::Threading::{GetProcessId, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
    let f = HSTRING::from(exe);
    let a = HSTRING::from(args);
    let vb = verbo.map(HSTRING::from);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: vb.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
        lpFile: PCWSTR(f.as_ptr()),
        lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
        nShow: if oculto { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut sei).is_err() || sei.hProcess.is_invalid() {
            return false;
        }
        let pid = GetProcessId(sei.hProcess);
        esperar_arbol(pid, || WaitForSingleObject(sei.hProcess, 400).0 != 0x102);
        let _ = WaitForSingleObject(sei.hProcess, INFINITE);
        let _ = CloseHandle(sei.hProcess);
    }
    true
}

/// Espera a que no quede vivo ningun proceso del arbol que nace en `pid`.
fn esperar_arbol(pid: u32, mut termino_raiz: impl FnMut() -> bool) {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut arbol: HashSet<u32> = HashSet::from([pid]);
    let mut raiz_viva = true;
    loop {
        if raiz_viva {
            raiz_viva = !termino_raiz();
        } else {
            std::thread::sleep(Duration::from_millis(400));
        }
        let mut vivos = Vec::new();
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut ok = Process32FirstW(snap, &mut e).is_ok();
                while ok {
                    vivos.push((e.th32ProcessID, e.th32ParentProcessID));
                    ok = Process32NextW(snap, &mut e).is_ok();
                }
                let _ = CloseHandle(snap);
            }
        }
        // Los hijos de procesos del arbol entran al arbol (varias pasadas por los nietos).
        for _ in 0..4 {
            for (p, padre) in &vivos {
                if arbol.contains(padre) {
                    arbol.insert(*p);
                }
            }
        }
        let alguno = vivos.iter().any(|(p, _)| arbol.contains(p) && (*p != pid || raiz_viva));
        if !alguno && !raiz_viva {
            break;
        }
    }
}

/// Cierra todo lo que corre desde estas carpetas (el programa, sus ayudantes y lanzadores).
fn cerrar_procesos_en(dirs: &[String]) {
    let dirs: Vec<String> = dirs.iter().map(|d| d.trim_end_matches('\\').to_string()).filter(|d| d.len() > 3 && Path::new(d).is_dir()).collect();
    if dirs.is_empty() {
        return;
    }
    crate::cierre::cerrar_en(&dirs);
}

/// Quita una app de la Microsoft Store con la API de Windows (lo mismo que hace Configuracion).
fn quitar_de_la_tienda(paquete: &str) -> windows::core::Result<()> {
    use windows::Management::Deployment::PackageManager;
    let paquete = HSTRING::from(paquete);
    // En su propio hilo: esperar el resultado desde un hilo con ventanas lo dejaria trabado.
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let r = PackageManager::new()?.RemovePackageAsync(&paquete)?.get()?;
        r.ExtendedErrorCode()?.ok()
    })
    .join()
    .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
}

fn desinstalar_uno(p: &Prog, silencioso: bool) -> bool {
    // Como BCU: antes de desinstalar se cierra el programa solo, sin pedirlo al usuario.
    {
        let mut dirs = vec![p.ubicacion.clone()];
        for r in [&p.desinst, &p.icono] {
            let (exe, _) = partir(&expandir(r));
            if let Some(d) = Path::new(exe.split(',').next().unwrap_or("")).parent() {
                // La carpeta del desinstalador solo si se llama como el programa (no System32 ni Temp).
                let n = d.file_name().map(|f| norm(&f.to_string_lossy())).unwrap_or_default();
                if n.len() >= 4 && norm(&p.nombre).contains(&n) {
                    dirs.push(d.to_string_lossy().to_string());
                }
            }
        }
        cerrar_procesos_en(&dirs);
    }
    if p.origen == Origen::Tienda {
        if let Err(e) = quitar_de_la_tienda(&p.clave) {
            crate::config::log(&format!("Desinstalador: {}: {e}", p.nombre));
        }
        return !existe(p);
    }
    let (exe, args) = if p.msi && p.clave.starts_with('{') {
        ("msiexec.exe".to_string(), format!("/x {}{}", p.clave, if silencioso { " /qb" } else { "" }))
    } else if silencioso && !p.silencioso.is_empty() {
        partir(&expandir(&p.silencioso))
    } else {
        partir(&expandir(&p.desinst))
    };
    if !lanzar_y_esperar(&exe, &args, None, false) {
        return false;
    }
    // Algunos desinstaladores tardan un poco en borrar su clave despues de cerrar.
    for _ in 0..10 {
        if !existe(p) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Borrar claves (con respaldo) y restos
// ---------------------------------------------------------------------------------------------

fn carpeta_respaldos() -> PathBuf {
    let docs = unsafe {
        use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
        SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
            PathBuf::from(s)
        })
    };
    docs.unwrap_or_else(crate::explorador::datos::inicio).join("Vantel").join("Respaldos del registro")
}

fn bandera_reg(o: Origen) -> &'static str {
    if o == Origen::Hklm32 { "/reg:32" } else { "/reg:64" }
}

/// Respalda la clave en un .reg y la borra (pidiendo permisos de administrador si hace falta).
fn borrar_clave(o: Origen, sub: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let raiz_txt = if o == Origen::Hkcu { "HKCU" } else { "HKLM" };
    let completa = format!("{raiz_txt}\\{sub}");
    let dir = carpeta_respaldos();
    let _ = std::fs::create_dir_all(&dir);
    let limpio: String = sub.rsplit('\\').next().unwrap_or("clave").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let archivo = dir.join(format!("{}{:02}{:02}-{:02}{:02}{:02}-{limpio}.reg", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond));
    let _ = std::process::Command::new("reg.exe").arg("export").arg(&completa).arg(&archivo).arg("/y").arg(bandera_reg(o)).creation_flags(0x0800_0000).output();
    let (padre, hoja) = match sub.rsplit_once('\\') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (String::new(), sub.to_string()),
    };
    if let Some(k) = abrir_clave(o.raiz(), &padre, KEY_ALL_ACCESS | o.vista()) {
        if unsafe { RegDeleteTreeW(k.0, &HSTRING::from(hoja.as_str())) }.is_ok() {
            return true;
        }
    }
    // Sin permisos: reg.exe con elevacion.
    lanzar_y_esperar("reg.exe", &format!("delete \"{completa}\" /f {}", bandera_reg(o)), Some("runas"), true);
    abrir_clave(o.raiz(), sub, KEY_READ | o.vista()).is_none()
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Nombre sin version, arquitectura ni parentesis: «7-Zip 23.01 (x64)» -> «7zip».
fn base(n: &str) -> String {
    let mut s = String::new();
    let mut prof = 0i32;
    for c in n.chars() {
        match c {
            '(' | '[' => prof += 1,
            ')' | ']' => prof = (prof - 1).max(0),
            _ if prof == 0 => s.push(c),
            _ => {}
        }
    }
    let toks: Vec<&str> = s
        .split_whitespace()
        .filter(|t| !t.chars().any(|c| c.is_ascii_digit()) && !matches!(t.to_lowercase().as_str(), "x64" | "x86" | "-" | "version" | "edition" | "for" | "windows"))
        .collect();
    norm(&toks.join(" "))
}

fn base_editor(e: &str) -> String {
    let toks: Vec<&str> = e
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !matches!(t.to_lowercase().trim_end_matches('.'), "inc" | "llc" | "ltd" | "corporation" | "corp" | "gmbh" | "co" | "s.a" | "sa" | "limited" | "software" | ""))
        .collect();
    norm(&toks.join(" "))
}

/// Nombres que casi nunca son de un solo programa (BCU: QuestionableDirectoryNames).
const CUESTIONABLES: &[&str] = &["install", "settings", "config", "configuration", "users", "data", "cache", "logs"];

const PROTEGIDOS: &[&str] = &["common", "clients", "downloads", "installer", "uninstallinformation", "referenceassemblies", "installshieldinstallationinformation", "winsxs", "directx", "directxredist", "internetexplorer", "windowsnt", "windowsdefender", "windowsmediaplayer", "microsoftgames", "virtualstore", "startup", "accessories", "administrativetools", "systemtools", "accessibility", "maintenance", "desktop", "escritorio", "microsoft", "windows", "windowsapps", "commonfiles", "classes", "policies", "wow6432node", "clients", "registeredapplications", "packages", "temp", "programs", "intel", "nvidia", "amd", "google", "mozilla", "apple", "oracle", "adobe", "vantel"];

fn tam_carpeta(p: &Path) -> u64 {
    let mut total = 0;
    let mut pila = vec![p.to_path_buf()];
    let mut n = 0;
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            n += 1;
            if n > 50_000 {
                return total;
            }
            if let Ok(m) = e.metadata() {
                if m.is_dir() {
                    pila.push(e.path());
                } else {
                    total += m.len();
                }
            }
        }
    }
    total
}

fn raices_carpetas() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "APPDATA", "LOCALAPPDATA", "ProgramData"] {
        if let Ok(s) = std::env::var(var) {
            v.push(PathBuf::from(s));
        }
    }
    if let Ok(s) = std::env::var("LOCALAPPDATA") {
        v.push(Path::new(&s).join("Programs"));
        v.push(Path::new(&s).join("Temp"));
        // VirtualStore: copias que Windows hace de lo que los programas viejos escriben en Program Files.
        if let Ok(rd) = std::fs::read_dir(Path::new(&s).join("VirtualStore")) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    v.push(e.path());
                    v.push(e.path().join("Program Files (x86)"));
                }
            }
        }
    }
    if let Ok(s) = std::env::var("USERPROFILE") {
        v.push(Path::new(&s).join("AppData").join("LocalLow"));
        v.push(Path::new(&s).join("Desktop"));
        v.push(Path::new(&s).join("OneDrive").join("Desktop"));
        v.push(Path::new(&s).join("OneDrive").join("Escritorio"));
        v.push(Path::new(&s).join("Escritorio"));
    }
    if let Ok(s) = std::env::var("APPDATA") {
        v.push(Path::new(&s).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Ok(s) = std::env::var("ProgramData") {
        v.push(Path::new(&s).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Ok(s) = std::env::var("PUBLIC") {
        v.push(Path::new(&s).join("Desktop"));
    }
    v.retain(|p| p.is_dir());
    v.sort();
    v.dedup_by(|a, b| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase());
    v
}

/// Busca restos de los programas ya desinstalados. No ofrece nada que use un programa que siga
/// instalado ni las carpetas raiz.
/// Palabras que no sirven para reconocer un programa por si solas.
const GENERICAS: &[&str] = &["the", "free", "player", "studio", "client", "launcher", "app", "update", "updater", "setup", "uninstall", "uninst", "unins", "installer", "install", "tools", "tool", "driver", "drivers", "runtime", "service", "helper", "desktop", "pro", "plus", "home", "online", "game", "games", "manager", "system", "data", "common", "shared", "files"];

/// Todas las formas de reconocer el programa: nombre, nombre sin version, primera palabra,
/// editor (si el nombre lo lleva) y nombres de sus ejecutables.
fn claves_de(q: &Prog, vivos: &HashSet<String>) -> HashSet<String> {
    let mut c: HashSet<String> = HashSet::new();
    // Escaneo a mano: lo escrito es la clave (aunque sea corto, «rob» encuentra Roblox).
    if q.id.starts_with("manual:") {
        let k = norm(&q.nombre);
        if k.len() >= 3 {
            c.insert(format!("^{k}"));
        }
        return c;
    }
    let mut poner = |k: String| {
        if k.len() >= 4 && !GENERICAS.contains(&k.as_str()) && !vivos.contains(&k) && !PROTEGIDOS.contains(&k.as_str()) {
            c.insert(k);
        }
    };
    poner(base(&q.nombre));
    poner(norm(&q.nombre));
    if let Some(p) = q.nombre.split(|ch: char| ch.is_whitespace() || ch == '-' || ch == '_').next() {
        poner(norm(p));
    }
    let ed = base_editor(&q.editor);
    if !ed.is_empty() && norm(&q.nombre).starts_with(&ed) {
        poner(ed);
    }
    for r in [&q.desinst, &q.icono] {
        if r.is_empty() {
            continue;
        }
        let (exe, _) = partir(&expandir(r));
        let exe = exe.split(',').next().unwrap_or("").to_string();
        if let Some(st) = Path::new(&exe).file_stem() {
            let st = norm(&st.to_string_lossy());
            if !st.starts_with("unins") && !st.contains("uninstall") {
                poner(base(&st));
            }
        }
        // Carpeta del ejecutable (p. ej. ...\Roblox\Versions\x\RobloxPlayer.exe -> roblox).
        for d in Path::new(&exe).ancestors().skip(1).take(4) {
            if let Some(n) = d.file_name() {
                let n = norm(&n.to_string_lossy());
                if n.len() >= 4 && norm(&q.nombre).contains(&n) {
                    poner(n);
                }
            }
        }
    }
    c
}

/// ¿El nombre de una carpeta, archivo o clave corresponde a alguna de las claves del programa?
fn coincide(n: &str, claves: &HashSet<String>) -> bool {
    let sin_ext = Path::new(n).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| n.to_string());
    let nn = norm(&sin_ext);
    // Claves de prefijo (escaneo a mano): el nombre empieza con lo escrito.
    if claves.iter().any(|k| k.strip_prefix('^').is_some_and(|p| nn.starts_with(p) || norm(n).starts_with(p))) {
        return true;
    }
    if claves.contains(&nn) || claves.contains(&base(&sin_ext)) {
        return true;
    }
    // «Roblox Player», «roblox-player», «Roblox Studio»: empieza por la clave seguida de otra palabra.
    let l = sin_ext.to_lowercase();
    claves.iter().any(|k| {
        let mut it = l.split(|ch: char| !ch.is_alphanumeric()).filter(|t| !t.is_empty());
        it.next().map(|t| norm(t) == *k).unwrap_or(false)
    })
}

fn buscar_restos(quitados: &[Prog]) -> Vec<Resto> {
    buscar_restos_con(quitados, &|_| {})
}

fn buscar_restos_con(quitados: &[Prog], avance: &dyn Fn(String)) -> Vec<Resto> {
    // Para leer accesos directos (COM) en este hilo.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let instalados = listar_registro();
    let en_uso: Vec<String> = instalados.iter().filter(|p| !p.ubicacion.is_empty()).map(|p| p.ubicacion.trim_end_matches('\\').to_lowercase()).collect();
    // Nombres de lo que sigue instalado, y su primera palabra: «Visual» no puede servir de clave
    // para borrar si «Visual Studio» sigue en el equipo.
    let quitados_ids: HashSet<&str> = quitados.iter().map(|q| q.id.as_str()).collect();
    let nombres_vivos: HashSet<String> = instalados
        .iter()
        .filter(|p| !quitados_ids.contains(p.id.as_str()))
        .flat_map(|p| [base(&p.nombre), norm(p.nombre.split(|c: char| c.is_whitespace() || c == '-' || c == '_').next().unwrap_or(""))])
        .collect();
    let raices = raices_carpetas();
    let raices_l: Vec<String> = raices.iter().map(|r| r.to_string_lossy().trim_end_matches('\\').to_lowercase()).collect();
    let mut out: Vec<Resto> = Vec::new();
    let mut vistos = HashSet::new();
    let mut vistos_reg: HashSet<String> = HashSet::new();
    let mut agregar_carpeta = |out: &mut Vec<Resto>, p: &Path, de: &str, fuerza: i32| {
        let l = p.to_string_lossy().trim_end_matches('\\').to_lowercase();
        if !p.exists() || raices_l.contains(&l) || !raices_l.iter().any(|r| l.starts_with(&format!("{r}\\"))) {
            return;
        }
        if en_uso.iter().any(|u| *u == l || u.starts_with(&format!("{l}\\")) || l.starts_with(&format!("{u}\\"))) {
            return;
        }
        if l.contains("\\windows") || PROTEGIDOS.contains(&norm(&p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()).as_str()) {
            return;
        }
        if vistos.insert(l) {
            let tam = if p.is_dir() { tam_carpeta(p) } else { p.metadata().map(|m| m.len()).unwrap_or(0) };
            let conf = puntaje_ruta(p, fuerza);
            out.push(Resto { marcado: conf >= 2, carpeta: true, ruta: p.to_string_lossy().to_string(), tam, raiz: None, de: de.to_string(), conf });
        }
    };
    for q in quitados {
        let claves = claves_de(q, &nombres_vivos);
        avance(crate::i18n::fmt("Escaneando restos de {}…", &[&q.nombre]));
        if claves.is_empty() {
            continue;
        }
        let ed = base_editor(&q.editor);
        // Carpeta de instalacion y la del desinstalador.
        if !q.ubicacion.is_empty() {
            agregar_carpeta(&mut out, Path::new(&q.ubicacion), &q.nombre, 6);
        }
        if !q.desinst.is_empty() {
            let (exe, _) = partir(&expandir(&q.desinst));
            if let Some(d) = Path::new(&exe).parent() {
                if claves.contains(&base(&d.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())) {
                    agregar_carpeta(&mut out, d, &q.nombre, 6);
                }
            }
        }
        for r in &raices {
            avance(crate::i18n::fmt("Escaneando {}…", &[&r.to_string_lossy()]));
            let Ok(rd) = std::fs::read_dir(r) else { continue };
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                let nn = norm(&n);
                let es_dir = e.path().is_dir();
                // Archivos sueltos: solo accesos directos (escritorio, menu Inicio).
                if !es_dir && !n.to_lowercase().ends_with(".lnk") && !n.to_lowercase().ends_with(".url") {
                    continue;
                }
                if coincide(&n, &claves) {
                    // Nombre exacto: +3 (BCU: coincidencia perfecta); por la primera palabra: dudosa.
                    let sin_ext = Path::new(&n).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                    let exacto = claves.contains(&norm(&sin_ext)) || claves.contains(&base(&sin_ext)) || claves.iter().any(|k| k.starts_with('^'));
                    agregar_carpeta(&mut out, &e.path(), &q.nombre, if exacto { 3 } else { 1 });
                } else if !ed.is_empty() && ed.len() >= 3 && (nn == ed || nn == norm(&q.editor)) && e.path().is_dir() {
                    // Carpeta del editor: sus subcarpetas con el nombre del programa, o ella si quedo vacia.
                    let subs: Vec<_> = std::fs::read_dir(e.path()).map(|d| d.flatten().collect()).unwrap_or_default();
                    if subs.is_empty() {
                        agregar_carpeta(&mut out, &e.path(), &q.nombre, 0);
                    }
                    for s in subs {
                        let sn = s.file_name().to_string_lossy().to_string();
                        if coincide(&sn, &claves) {
                            agregar_carpeta(&mut out, &s.path(), &q.nombre, 3);
                        }
                    }
                } else if es_dir && !PROTEGIDOS.contains(&nn.as_str()) && !CUESTIONABLES.contains(&nn.as_str()) {
                    // Un nivel mas adentro (como BCU): «Fabricante\Programa», «Programs\Programa».
                    // Menos confianza que en la raiz.
                    if let Ok(rd2) = std::fs::read_dir(e.path()) {
                        for s2 in rd2.flatten().take(400) {
                            let sn = s2.file_name().to_string_lossy().to_string();
                            let es_d2 = s2.path().is_dir();
                            if !es_d2 && !sn.to_lowercase().ends_with(".lnk") {
                                continue;
                            }
                            if coincide(&sn, &claves) {
                                agregar_carpeta(&mut out, &s2.path(), &q.nombre, 1);
                            }
                        }
                    }
                }
            }
        }
        // Accesos directos que apuntan a la carpeta del programa (BCU: ShortcutJunk), en el menu
        // Inicio y los escritorios, aunque se llamen distinto.
        let destinos: Vec<String> = [q.ubicacion.clone()].into_iter().filter(|u| u.len() > 3).map(|u| u.trim_end_matches('\\').to_lowercase()).collect();
        if !destinos.is_empty() {
            avance(tr("Escaneando accesos directos…").to_string());
            let mut pila: Vec<(PathBuf, u32)> = raices.iter().filter(|r| { let l = r.to_string_lossy().to_lowercase(); l.contains("start menu") || l.ends_with("desktop") || l.ends_with("escritorio") }).map(|r| (r.clone(), 0)).collect();
            while let Some((d, nivel)) = pila.pop() {
                let Ok(rd) = std::fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        if nivel < 2 {
                            pila.push((p, nivel + 1));
                        }
                    } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                        if let Some(t) = crate::dock::destino_lnk(&p.to_string_lossy()) {
                            let t = t.to_lowercase();
                            if destinos.iter().any(|dd| t.starts_with(&format!("{dd}\\"))) {
                                agregar_carpeta(&mut out, &p, &q.nombre, 5);
                            }
                        }
                    }
                }
            }
        }
        // Protocolos y tipos de archivo propios (roblox-player://, .rbxl…) en Software\Classes.
        avance(crate::i18n::fmt("Escaneando el registro de {}…", &[&q.nombre]));
        for o in [Origen::Hkcu, Origen::Hklm64] {
            let Some(cl) = abrir_clave(o.raiz(), "SOFTWARE\\Classes", KEY_READ | o.vista()) else { continue };
            for (n, _) in cl.subclaves() {
                if n.starts_with('.') || n.len() < 4 || !coincide(&n, &claves) {
                    continue;
                }
                let c = format!("SOFTWARE\\Classes\\{n}");
                let raiz = if o == Origen::Hkcu { "HKCU" } else { "HKLM" };
                if vistos_reg.insert(format!("{raiz}{o:?}{}", c.to_lowercase())) {
                    out.push(Resto { marcado: true, carpeta: false, ruta: format!("{raiz}\\{c}"), tam: 0, raiz: Some((o, c)), de: q.nombre.clone(), conf: 3 });
                }
            }
        }
        // Entradas de desinstalacion huerfanas que quedaron con el mismo nombre.
        for o in [Origen::Hkcu, Origen::Hklm64, Origen::Hklm32] {
            let base_u = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
            let Some(u) = abrir_clave(o.raiz(), base_u, KEY_READ | o.vista()) else { continue };
            for (n, _) in u.subclaves() {
                let nombre = abrir_clave(o.raiz(), &format!("{base_u}\\{n}"), KEY_READ | o.vista()).and_then(|k| k.texto("DisplayName")).unwrap_or_default();
                if coincide(&n, &claves) || (!nombre.is_empty() && coincide(&nombre, &claves)) {
                    let c = format!("{base_u}\\{n}");
                    let raiz = if o == Origen::Hkcu { "HKCU" } else { "HKLM" };
                    if vistos_reg.insert(format!("{raiz}{o:?}{}", c.to_lowercase())) {
                        out.push(Resto { marcado: true, carpeta: false, ruta: format!("{raiz}\\{c}"), tam: 0, raiz: Some((o, c)), de: q.nombre.clone(), conf: 20 });
                    }
                }
            }
        }
        // Claves en Software.
        for o in [Origen::Hkcu, Origen::Hklm64, Origen::Hklm32] {
            let Some(sw) = abrir_clave(o.raiz(), "SOFTWARE", KEY_READ | o.vista()) else { continue };
            for (n, _) in sw.subclaves() {
                let nn = norm(&n);
                if PROTEGIDOS.contains(&nn.as_str()) {
                    continue;
                }
                let mut candidatas = Vec::new();
                if coincide(&n, &claves) {
                    candidatas.push(format!("SOFTWARE\\{n}"));
                } else if ed.len() >= 3 && (nn == ed || nn == norm(&q.editor)) {
                    if let Some(k) = abrir_clave(o.raiz(), &format!("SOFTWARE\\{n}"), KEY_READ | o.vista()) {
                        for (s, _) in k.subclaves() {
                            if coincide(&s, &claves) {
                                candidatas.push(format!("SOFTWARE\\{n}\\{s}"));
                            }
                        }
                    }
                }
                for c in candidatas {
                    let raiz = if o == Origen::Hkcu { "HKCU" } else { "HKLM" };
                    let ruta = format!("{raiz}\\{c}{}", if o == Origen::Hklm32 { "  (32 bits)" } else { "" });
                    // La vista de 32 bits de HKCU y la de 64 son la misma en muchos casos.
                    if vistos_reg.insert(format!("{raiz}{o:?}{}", c.to_lowercase())) {
                        out.push(Resto { marcado: true, carpeta: false, ruta, tam: 0, raiz: Some((o, c)), de: q.nombre.clone(), conf: 3 });
                    }
                }
            }
        }
    }
    // En equipos de 64 bits, HKLM\SOFTWARE en la vista de 32 bits es WOW6432Node: si la misma
    // subclave sale en las dos vistas no son la misma, se dejan ambas.
    out
}

// ---------------------------------------------------------------------------------------------
// Hilos
// ---------------------------------------------------------------------------------------------

fn cargar(c: &Arc<Comp>) {
    if c.cargando.swap(true, Ordering::SeqCst) {
        return;
    }
    let c = c.clone();
    std::thread::spawn(move || {
        let reg = listar_registro();
        // Primero el registro (rapido); la Tienda llega despues.
        *c.lista.lock().unwrap() = Some(reg.clone());
        iconos(&c, &reg);
        let tienda = listar_tienda();
        iconos(&c, &tienda);
        let mut todo = reg;
        todo.extend(tienda);
        *c.lista.lock().unwrap() = Some(todo);
        c.cargando.store(false, Ordering::SeqCst);
    });
}

/// Primer archivo con alguna de estas extensiones en la carpeta (sin bajar), preferido el que
/// se parece al nombre del programa.
fn buscar_en(dir: &Path, exts: &[&str], nombre: &str) -> Option<String> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut mejor: Option<(i32, String)> = None;
    let nb = base(nombre);
    for e in rd.flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !exts.contains(&ext.as_str()) {
            continue;
        }
        let st = p.file_stem().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
        if st.starts_with("unins") || st.contains("uninst") || st.contains("setup") || st.contains("update") || st.contains("crash") || st.contains("helper") {
            continue;
        }
        let ns = norm(&st);
        let puntos = if !nb.is_empty() && (nb.contains(&ns) || ns.contains(&nb)) { 2 } else { 1 };
        if mejor.as_ref().map(|m| puntos > m.0).unwrap_or(true) {
            mejor = Some((puntos, p.to_string_lossy().to_string()));
        }
    }
    mejor.map(|m| m.1)
}

/// Ruta de la que sacar el icono: DisplayIcon, la carpeta del Installer de MSI, el exe principal
/// de la carpeta de instalacion o, al final, el propio desinstalador.
fn ruta_icono(p: &Prog) -> Option<String> {
    if p.icono.starts_with("shell:") {
        return Some(p.icono.clone());
    }
    if !p.icono.is_empty() && Path::new(&p.icono).exists() {
        return Some(p.icono.clone());
    }
    if p.origen == Origen::Tienda {
        return None;
    }
    if p.clave.starts_with('{') {
        if let Ok(w) = std::env::var("WINDIR") {
            if let Some(r) = buscar_en(&Path::new(&w).join("Installer").join(&p.clave), &["ico", "exe"], &p.nombre) {
                return Some(r);
            }
        }
    }
    if !p.ubicacion.is_empty() {
        let d = Path::new(&p.ubicacion);
        if let Some(r) = buscar_en(d, &["exe"], &p.nombre).or_else(|| buscar_en(&d.join("bin"), &["exe"], &p.nombre)).or_else(|| buscar_en(d, &["ico"], &p.nombre)) {
            return Some(r);
        }
    }
    let (exe, _) = partir(&expandir(&p.desinst));
    if Path::new(&exe).exists() && !exe.to_lowercase().ends_with("msiexec.exe") {
        if let Some(d) = Path::new(&exe).parent() {
            if let Some(r) = buscar_en(d, &["exe"], &p.nombre) {
                return Some(r);
            }
        }
        return Some(exe);
    }
    None
}

fn iconos(c: &Arc<Comp>, progs: &[Prog]) {
    let pedidos: Vec<(String, String)> = progs.iter().filter_map(|p| Some((p.id.clone(), ruta_icono(p)?))).collect();
    let c = c.clone();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for (id, ruta) in pedidos {
            if let Some((w, h, mut px)) = crate::explorador::iconos::icono_app(&ruta, 32) {
                for p in px.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                c.iconos.lock().unwrap().push((id, w, h, px));
            }
        }
    });
}

fn iniciar_cola(c: &Arc<Comp>, progs: Vec<Prog>, silencioso: bool) {
    {
        let mut q = c.cola.lock().unwrap();
        q.total += progs.len();
        for p in progs {
            q.pendientes.push_back((p, silencioso));
        }
        if q.activa {
            return;
        }
        q.activa = true;
        q.hechos.clear();
        q.total = q.pendientes.len();
    }
    let c = c.clone();
    std::thread::spawn(move || {
        let mut quitados = Vec::new();
        loop {
            let sig = {
                let mut q = c.cola.lock().unwrap();
                let s = q.pendientes.pop_front();
                q.actual = s.as_ref().map(|(p, _)| p.nombre.clone());
                s
            };
            let Some((p, sil)) = sig else { break };
            let ok = desinstalar_uno(&p, sil);
            if ok {
                quitados.push(p.clone());
            }
            c.cola.lock().unwrap().hechos.push((p.nombre.clone(), ok));
            c.recargar.store(true, Ordering::SeqCst);
        }
        c.cola.lock().unwrap().activa = false;
        if !quitados.is_empty() {
            c.buscando_restos.store(true, Ordering::SeqCst);
            let c2 = c.clone();
            let r = buscar_restos_con(&quitados, &move |t| *c2.escaneo.lock().unwrap() = t);
            if r.is_empty() {
                *c.aviso.lock().unwrap() = Some(tr("Listo. No se encontraron restos.").to_string());
            } else {
                *c.restos.lock().unwrap() = Some(r);
            }
            c.buscando_restos.store(false, Ordering::SeqCst);
        }
        c.recargar.store(true, Ordering::SeqCst);
    });
}

/// Escaneo profundo de restos de un programa que ya no figura (solo por su nombre).
fn escanear_nombre(c: &Arc<Comp>, nombre: &str) {
    if c.buscando_restos.swap(true, Ordering::SeqCst) {
        return;
    }
    let c = c.clone();
    let falso = Prog { id: format!("manual:{nombre}"), nombre: nombre.to_string(), editor: String::new(), version: String::new(), tam: 0, fecha: String::new(), icono: String::new(), desinst: String::new(), silencioso: String::new(), ubicacion: String::new(), origen: Origen::Hkcu, clave: String::new(), msi: false, roto: false, descripcion: String::new() };
    std::thread::spawn(move || {
        let c2 = c.clone();
        let r = buscar_restos_con(&[falso], &move |t| *c2.escaneo.lock().unwrap() = t);
        if r.is_empty() {
            *c.aviso.lock().unwrap() = Some(tr("Escaneo terminado. No se encontraron restos.").to_string());
        } else {
            *c.restos.lock().unwrap() = Some(r);
        }
        c.escaneo.lock().unwrap().clear();
        c.buscando_restos.store(false, Ordering::SeqCst);
    });
}

fn borrar_restos(c: &Arc<Comp>, restos: Vec<Resto>) {
    let c = c.clone();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let carpetas: Vec<PathBuf> = restos.iter().filter(|r| r.carpeta).map(|r| PathBuf::from(&r.ruta)).collect();
        // Cierra lo que siga corriendo desde esas carpetas (si no, Windows no deja moverlas).
        let dirs: Vec<String> = carpetas.iter().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().to_string()).collect();
        crate::cierre::cerrar_en(&dirs);
        let mut fallas = 0;
        if !carpetas.is_empty() && crate::explorador::ops::papelera_sin_dialogo(&carpetas).is_err() {
            fallas += carpetas.iter().filter(|p| p.exists()).count();
        }
        for r in restos.iter().filter(|r| !r.carpeta) {
            if let Some((o, sub)) = &r.raiz {
                if !borrar_clave(*o, sub) {
                    fallas += 1;
                }
            }
        }
        *c.aviso.lock().unwrap() = Some(if fallas == 0 {
            tr("Restos borrados. Las carpetas están en la papelera y las claves respaldadas en Documentos\\Vantel.").to_string()
        } else {
            crate::i18n::fmt("No se pudieron borrar {} restos (pueden necesitar permisos de administrador).", &[&fallas])
        });
    });
}

fn quitar_entradas(c: &Arc<Comp>, progs: Vec<Prog>) {
    let c = c.clone();
    std::thread::spawn(move || {
        let mut ok = 0;
        for p in &progs {
            if p.origen != Origen::Tienda && borrar_clave(p.origen, &format!("{UNINST}\\{}", p.clave)) {
                ok += 1;
            }
        }
        *c.aviso.lock().unwrap() = Some(crate::i18n::fmt("Se quitaron {} de {} entradas (respaldo en Documentos\\Vantel).", &[&ok, &progs.len()]));
        c.recargar.store(true, Ordering::SeqCst);
    });
}

// ---------------------------------------------------------------------------------------------
// Interfaz
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Nombre,
    Editor,
    Version,
    Tam,
    Fecha,
    Origen,
}

#[derive(Clone, Copy, PartialEq)]
enum Filtro {
    Todos,
    Escritorio,
    Tienda,
    Rotos,
}

enum Confirmar {
    Desinstalar(Vec<Prog>),
    QuitarEntradas(Vec<Prog>),
    BorrarRestos,
}

struct App {
    ayuda: bool,
    c: Arc<Comp>,
    progs: Vec<Prog>,
    texturas: HashMap<String, egui::TextureHandle>,
    buscar: String,
    filtro: Filtro,
    col: Col,
    desc: bool,
    sel: HashSet<String>,
    silencioso: bool,
    confirmar: Option<Confirmar>,
    restos: Option<Vec<Resto>>,
    aviso: Option<String>,
}

pub fn ejecutar() {
    let c = Arc::new(Comp::default());
    cargar(&c);
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr("Vantel Desinstalador"))
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-desinstalador-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([1060.0, 700.0])
            .with_min_inner_size([760.0, 460.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            Ok(Box::new(App { ayuda: false, c, progs: Vec::new(), texturas: HashMap::new(), buscar: String::new(), filtro: Filtro::Todos, col: Col::Nombre, desc: false, sel: HashSet::new(), silencioso: false, confirmar: None, restos: None, aviso: None }))
        }),
    );
}

fn boton_peligro(ui: &mut egui::Ui, t: &str, activo: bool) -> bool {
    kit::destructivo(ui, t, activo)
}

impl Filtro {
    fn tiene(self, p: &Prog) -> bool {
        match self {
            Filtro::Todos => true,
            Filtro::Escritorio => p.origen != Origen::Tienda,
            Filtro::Tienda => p.origen == Origen::Tienda,
            Filtro::Rotos => p.roto,
        }
    }
}

impl App {
    fn recoger(&mut self, ctx: &egui::Context) {
        if let Some(l) = self.c.lista.lock().unwrap().take() {
            let ids: HashSet<&String> = l.iter().map(|p| &p.id).collect();
            self.sel.retain(|s| ids.contains(s));
            self.progs = l;
        }
        for (id, w, h, px) in self.c.iconos.lock().unwrap().drain(..) {
            let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px);
            self.texturas.insert(id.clone(), ctx.load_texture(id, img, egui::TextureOptions::LINEAR));
        }
        if let Some(r) = self.c.restos.lock().unwrap().take() {
            self.restos = Some(r);
        }
        if let Some(a) = self.c.aviso.lock().unwrap().take() {
            self.aviso = Some(a);
        }
        if self.c.recargar.swap(false, Ordering::SeqCst) {
            cargar(&self.c);
        }
    }

    fn visibles(&self) -> Vec<&Prog> {
        let f = self.buscar.trim().to_lowercase();
        let mut v: Vec<&Prog> = self
            .progs
            .iter()
            .filter(|p| self.filtro.tiene(p))
            .filter(|p| f.is_empty() || p.nombre.to_lowercase().contains(&f) || p.editor.to_lowercase().contains(&f) || p.clave.to_lowercase().contains(&f))
            .collect();
        v.sort_by(|a, b| {
            let o = match self.col {
                Col::Nombre => a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()),
                Col::Editor => a.editor.to_lowercase().cmp(&b.editor.to_lowercase()),
                Col::Version => a.version.cmp(&b.version),
                Col::Tam => a.tam.cmp(&b.tam),
                Col::Fecha => a.fecha.cmp(&b.fecha),
                Col::Origen => a.origen.texto().cmp(b.origen.texto()),
            };
            if self.desc { o.reverse() } else { o }
        });
        v
    }

    fn elegidos(&self) -> Vec<Prog> {
        self.progs.iter().filter(|p| self.sel.contains(&p.id)).cloned().collect()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.recoger(&ctx);
        let ocupado = self.c.cargando.load(Ordering::SeqCst) || self.c.cola.lock().unwrap().activa || self.c.buscando_restos.load(Ordering::SeqCst);
        ctx.request_repaint_after(Duration::from_millis(if ocupado { 250 } else { 1000 }));

        kit::lienzo(ui);
        kit::panel_lateral(ui, "--desinstalador", |ui| {
            let cuenta = |f: Filtro| self.progs.iter().filter(|p| f.tiene(p)).count();
            for (f, i, n) in [(Filtro::Todos, "cuadricula", tr("Todos")), (Filtro::Escritorio, "monitor", tr("Escritorio")), (Filtro::Tienda, "portatil", tr("Tienda")), (Filtro::Rotos, "enchufe", tr("Rotos"))] {
                if kit::entrada(ui, i, n, Some(cuenta(f)), self.filtro == f).clicked() {
                    self.filtro = f;
                }
            }
        });
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
            let t = match self.filtro {
                Filtro::Todos => tr("Todos"),
                Filtro::Escritorio => tr("Escritorio"),
                Filtro::Tienda => tr("Tienda"),
                Filtro::Rotos => tr("Rotos"),
            };
            let nombre = self.buscar.trim().to_string();
            kit::cabecera(ui, t, "", |ui| {
                if crate::ayuda::boton(ui) {
                    self.ayuda = !self.ayuda;
                }
                if kit::boton_icono(ui, "reiniciar", tr("Actualizar"), false).clicked() {
                    cargar(&self.c);
                }
                kit::buscar(ui, &mut self.buscar, tr("Buscar programa o editor…"), 220.0);
            });
            if self.ayuda {
                let mut a = true;
                crate::ayuda::ventana(
                    ui.ctx(),
                    &mut a,
                    &[
                        (crate::i18n::tr("Buscar"), crate::i18n::tr("Escribe parte del nombre o del editor del programa.")),
                        ("Todos / Escritorio / Tienda / Rotos", crate::i18n::tr("Filtra la lista. «Rotos» son programas cuyo desinstalador ya no existe.")),
                        (crate::i18n::tr("Marcar"), crate::i18n::tr("Clic en una fila. Ctrl+clic o Shift+clic para marcar varios.")),
                        (crate::i18n::tr("Desinstalar"), crate::i18n::tr("Abre el desinstalador de cada programa marcado, uno tras otro. Al terminar busca los restos.")),
                        (crate::i18n::tr("Silencioso"), crate::i18n::tr("Si el programa lo permite, se desinstala sin preguntar nada.")),
                        (crate::i18n::tr("Restos"), crate::i18n::tr("Carpetas y claves del registro que quedaron. Desmarca lo que quieras conservar: las carpetas van a la papelera y el registro se respalda antes.")),
                        (crate::i18n::tr("Quitar entrada"), crate::i18n::tr("Borra de la lista un programa roto (no toca archivos).")),
                        (crate::i18n::tr("Etiqueta naranja"), crate::i18n::tr("Sistema, componente o controlador: mejor no tocarlo.")),
                        (crate::i18n::tr("Clic derecho"), crate::i18n::tr("Abrir la carpeta en Vantel Archivos, copiar el nombre o desinstalar.")),
                    ],
                );
                self.ayuda = a;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let el = self.elegidos();
                let n = el.len();
                if kit::primario(ui, &format!("{} ({n})", tr("Desinstalar")), n > 0) {
                    self.confirmar = Some(Confirmar::Desinstalar(el.clone()));
                }
                let rotos_sel: Vec<Prog> = el.iter().filter(|p| p.roto).cloned().collect();
                if !rotos_sel.is_empty() && kit::secundario(ui, tr("Quitar entrada…"), true) {
                    self.confirmar = Some(Confirmar::QuitarEntradas(rotos_sel));
                }
                // Programas ya quitados (o que se borraron solos): se busca por el nombre escrito.
                let r = ui.scope(|ui| kit::secundario(ui, tr("Escanear restos"), norm(&nombre).len() >= 3 && !ocupado));
                r.response.on_hover_text(tr("Busca carpetas, accesos directos y registro de un programa que ya no está en la lista. Escribe su nombre en el buscador."));
                if r.inner {
                    escanear_nombre(&self.c, &nombre);
                }
                crate::kit::marca(ui, &mut self.silencioso, tr("Silencioso si se puede"));
            });
            ui.add_space(4.0);

            // Avance de la cola.
            {
                let q = self.c.cola.lock().unwrap();
                if q.activa || self.c.buscando_restos.load(Ordering::SeqCst) {
                    kit::marco().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            if let Some(a) = &q.actual {
                                ui.label(crate::i18n::fmt("Desinstalando {} ({} de {})… sigue las ventanas del desinstalador.", &[a, &(q.hechos.len() + 1), &q.total]));
                            } else {
                                let t = self.c.escaneo.lock().unwrap().clone();
                                ui.label(if t.is_empty() { tr("Escaneando restos…").to_string() } else { t });
                            }
                        });
                        kit::avance(ui, Some(q.hechos.len() as f32 / q.total.max(1) as f32), kit::acento());
                    });
                    ui.add_space(4.0);
                } else if !q.hechos.is_empty() && self.aviso.is_none() {
                    let ok = q.hechos.iter().filter(|h| h.1).count();
                    let malos: Vec<&str> = q.hechos.iter().filter(|h| !h.1).map(|h| h.0.as_str()).collect();
                    let mut t = crate::i18n::fmt("Desinstalados: {} de {}.", &[&ok, &q.hechos.len()]);
                    if !malos.is_empty() {
                        t.push_str(&format!("  {} {}", tr("Sin completar o cancelados:"), malos.join(", ")));
                    }
                    ui.label(RichText::new(t).color(tenue()));
                }
            }
            if let Some(a) = self.aviso.clone() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(a).color(tenue()));
                    if ui.small_button("x").clicked() {
                        self.aviso = None;
                    }
                });
            }

            self.tabla(ui);
        });

        self.dialogos(&ctx);
    }
}

impl App {
    fn tabla(&mut self, ui: &mut egui::Ui) {
        let filas: Vec<Prog> = self.visibles().into_iter().cloned().collect();
        // En ventanas angostas se guardan el origen (esta en el menu) y despues la fecha: el nombre manda.
        let ancho = ui.available_width();
        let anchos = [28.0, 0.0, if ancho > 900.0 { 180.0 } else { 140.0 }, 90.0, 86.0, if ancho > 680.0 { 96.0 } else { 0.0 }, if ancho > 1000.0 { 130.0 } else { 0.0 }];
        let ancho_nombre = (ancho - anchos.iter().sum::<f32>() - 28.0 - 12.0).max(160.0);
        let cab = [(Col::Nombre, tr("Nombre")), (Col::Editor, tr("Editor")), (Col::Version, tr("Versión")), (Col::Tam, tr("Tamaño")), (Col::Fecha, tr("Instalado")), (Col::Origen, tr("Origen"))];
        {
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
            let y = r.center().y;
            // Casilla de todos los visibles.
            let todos = !filas.is_empty() && filas.iter().all(|p| self.sel.contains(&p.id));
            let cr = egui::Rect::from_center_size(egui::pos2(r.left() + 14.0, y), egui::vec2(14.0, 14.0));
            let rc = ui.interact(cr.expand(4.0), ui.id().with("todos"), Sense::click());
            kit::casilla(ui.painter(), cr.center(), todos);
            if rc.clicked() {
                for p in &filas {
                    if todos { self.sel.remove(&p.id); } else { self.sel.insert(p.id.clone()); }
                }
            }
            let mut x = r.left() + 6.0 + anchos[0] + 28.0;
            for (k, (c, n)) in cab.iter().enumerate() {
                let w = if k == 0 { ancho_nombre } else { anchos[k + 1] };
                if w == 0.0 {
                    continue;
                }
                let der = *c == Col::Tam;
                let flecha = if self.col == *c { if self.desc { " ↓" } else { " ↑" } } else { "" };
                let zona = egui::Rect::from_min_size(egui::pos2(x - 4.0, r.top()), egui::vec2(w, r.height()));
                let rz = ui.interact(zona, ui.id().with(("col", k)), Sense::click());
                let col = if rz.hovered() || self.col == *c { texto() } else { tenue() };
                let (pos, al) = if der { (egui::pos2(x + w - 14.0, y), egui::Align2::RIGHT_CENTER) } else { (egui::pos2(x, y), egui::Align2::LEFT_CENTER) };
                ui.painter().text(pos, al, format!("{n}{flecha}"), egui::FontId::proportional(13.5), col);
                if rz.clicked() {
                    if self.col == *c {
                        self.desc = !self.desc;
                    } else {
                        self.col = *c;
                        self.desc = matches!(c, Col::Tam | Col::Fecha);
                    }
                }
                x += w;
            }
        }
        ui.separator();
        let alto = 40.0;
        // Pie con el total (se reserva abajo).
        let pie = 22.0;
        let alto_lista = (ui.available_height() - pie).max(60.0);
        egui::ScrollArea::vertical().max_height(alto_lista).auto_shrink([false, false]).show_rows(ui, alto, filas.len(), |ui, rango| {
            for p in &filas[rango] {
                let elegido = self.sel.contains(&p.id);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), alto), Sense::click());
                // Se pueden marcar muchas: un velo del acento y la casilla, en vez del resalte pleno.
                if elegido || resp.hovered() {
                    ui.painter().rect_filled(r, kit::rc(), if elegido { mezcla(kit::hoja(), verde(), 0.14) } else { mezcla(kit::hoja(), texto(), 0.05) });
                }
                let y = r.center().y;
                let mut x = r.left() + 6.0;
                // Casilla.
                let cr = egui::Rect::from_center_size(egui::pos2(x + 8.0, y), egui::vec2(14.0, 14.0));
                kit::casilla(ui.painter(), cr.center(), elegido);
                x += anchos[0];
                // Icono.
                let ir = egui::Rect::from_center_size(egui::pos2(x + 11.0, y), egui::vec2(22.0, 22.0));
                if let Some(t) = self.texturas.get(&p.id) {
                    ui.painter().image(t.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    // Sin icono: cuadro con la inicial.
                    ui.painter().rect_filled(ir, kit::rchico(5), mezcla(tarjeta(), verde(), 0.25));
                    let ini: String = p.nombre.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    ui.painter().text(ir.center(), egui::Align2::CENTER_CENTER, ini, egui::FontId::proportional(13.0), texto());
                }
                x += 28.0;
                let pinta = |x: f32, w: f32, t: &str, col: Color32, der: bool| {
                    if w == 0.0 {
                        return;
                    }
                    if der {
                        ui.painter().text(egui::pos2(x + w - 14.0, y), egui::Align2::RIGHT_CENTER, t, egui::FontId::proportional(13.0), col);
                    } else {
                        kit::recortado(ui.painter(), x, y, w - 12.0, t, 13.0, col);
                    }
                };
                let nombre = if p.roto { format!("⚠ {}", p.nombre) } else { p.nombre.clone() };
                {
                    let w = ancho_nombre - if p.clase().is_some() { 105.0 } else { 0.0 };
                    kit::recortado(ui.painter(), x, y - 8.0, w - 12.0, &nombre, 13.5, if p.roto { de_estado(crate::tema::Estado::Alerta, 232, 150, 60) } else { texto() });
                    let d = p.descripcion_corta();
                    if !d.is_empty() {
                        kit::recortado(ui.painter(), x, y + 9.0, ancho_nombre - 12.0, d.lines().next().unwrap_or(""), 11.5, tenue());
                    }
                }
                x += ancho_nombre;
                pinta(x, anchos[2], &p.editor, tenue(), false);
                x += anchos[2];
                pinta(x, anchos[3], &p.version, tenue(), false);
                x += anchos[3];
                pinta(x, anchos[4], &if p.tam > 0 { tamano(p.tam) } else { String::new() }, texto(), true);
                x += anchos[4];
                pinta(x, anchos[5], &p.fecha, tenue(), false);
                x += anchos[5];
                pinta(x, anchos[6], p.origen.texto(), tenue(), false);

                if let Some((et, _, delicado)) = p.clase() {
                    let col = if delicado { de_estado(crate::tema::Estado::Alerta, 232, 150, 60) } else { tenue() };
                    let g = ui.painter().layout_no_wrap(et.to_string(), egui::FontId::proportional(11.0), col);
                    let bx = egui::Rect::from_min_size(egui::pos2(r.left() + 6.0 + anchos[0] + 28.0 + ancho_nombre - g.size().x - 18.0, y - 17.0), egui::vec2(g.size().x + 10.0, 18.0));
                    ui.painter().rect_filled(bx, kit::rchico(9), mezcla(tarjeta(), col, 0.18));
                    ui.painter().galley(egui::pos2(bx.left() + 5.0, bx.center().y - g.size().y / 2.0), g, col);
                }
                let mut ayuda = String::new();
                if p.roto {
                    ayuda.push_str(tr("Entrada rota: el desinstalador ya no existe."));
                    ayuda.push_str("\n\n");
                }
                if !p.descripcion.is_empty() {
                    ayuda.push_str(&p.descripcion);
                    ayuda.push_str("\n\n");
                }
                if let Some((et, ex, _)) = p.clase() {
                    ayuda.push_str(&format!("{et}: {ex}\n\n"));
                }
                if !p.ubicacion.is_empty() {
                    ayuda.push_str(&format!("{} {}\n", tr("Ubicación:"), p.ubicacion));
                }
                if p.origen != Origen::Tienda {
                    ayuda.push_str(&p.ruta_reg());
                } else {
                    ayuda.push_str(&p.clave);
                }
                let resp = resp.on_hover_text(ayuda);
                if resp.clicked() {
                    // La lista funciona como una lista de casillas: el clic alterna la fila.
                    if elegido { self.sel.remove(&p.id); } else { self.sel.insert(p.id.clone()); }
                }
                if resp.double_clicked() {
                    self.sel.insert(p.id.clone());
                    self.confirmar = Some(Confirmar::Desinstalar(vec![p.clone()]));
                }
                let p2 = p.clone();
                resp.context_menu(|ui| {
                    if ui.button(tr("Desinstalar…")).clicked() {
                        self.confirmar = Some(Confirmar::Desinstalar(vec![p2.clone()]));
                        ui.close();
                    }
                    if p2.roto && ui.button(tr("Quitar entrada del registro…")).clicked() {
                        self.confirmar = Some(Confirmar::QuitarEntradas(vec![p2.clone()]));
                        ui.close();
                    }
                    ui.separator();
                    let ubic = if !p2.ubicacion.is_empty() { p2.ubicacion.clone() } else { Path::new(&partir(&expandir(&p2.desinst)).0).parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default() };
                    if ui.add_enabled(!ubic.is_empty() && Path::new(&ubic).exists(), egui::Button::new(tr("Abrir la ubicación"))).clicked() {
                        if std::env::current_exe().is_ok() {
                            let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&ubic).spawn();
                        }
                        ui.close();
                    }
                    if ui.button(tr("Buscar en la web")).clicked() {
                        let q: String = p2.nombre.chars().map(|c| if c.is_alphanumeric() { c.to_string() } else { "+".into() }).collect();
                        crate::abrir(&format!("https://www.bing.com/search?q={q}"), "");
                        ui.close();
                    }
                    if ui.button(tr("Copiar el nombre")).clicked() {
                        ui.ctx().copy_text(p2.nombre.clone());
                        ui.close();
                    }
                    if p2.origen != Origen::Tienda && ui.button(tr("Copiar la clave del registro")).clicked() {
                        ui.ctx().copy_text(p2.ruta_reg());
                        ui.close();
                    }
                });
            }
        });
        let total: u64 = filas.iter().map(|p| p.tam).sum();
        let cargando = if self.c.cargando.load(Ordering::SeqCst) { format!("   ·   {}", tr("Cargando…")) } else { String::new() };
        ui.label(RichText::new(format!("{} {}   ·   {}   ·   {} {}{cargando}", filas.len(), tr("programas"), tamano(total), self.sel.len(), tr("elegidos"))).color(tenue()));
    }

    fn dialogos(&mut self, ctx: &egui::Context) {
        let mut cerrar = false;
        match &self.confirmar {
            Some(Confirmar::Desinstalar(lista)) => {
                let lista = lista.clone();
                egui::Window::new(tr("Desinstalar")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                    ui.label(crate::i18n::fmt("Se desinstalarán {} programas, uno a la vez:", &[&lista.len()]));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for p in &lista {
                            ui.label(format!("• {}", p.nombre));
                        }
                    });
                    crate::kit::marca(ui, &mut self.silencioso, tr("Silencioso si se puede (sin preguntas del desinstalador)"));
                    ui.label(RichText::new(tr("Al terminar se buscarán restos; nada se borra sin preguntarte.")).color(tenue()));
                    ui.horizontal(|ui| {
                        if boton_peligro(ui, tr("Desinstalar"), true) {
                            iniciar_cola(&self.c, lista.clone(), self.silencioso);
                            for p in &lista {
                                self.sel.remove(&p.id);
                            }
                            self.aviso = None;
                            cerrar = true;
                        }
                        if kit::secundario(ui, tr("Cancelar"), true) {
                            cerrar = true;
                        }
                    });
                });
            }
            Some(Confirmar::QuitarEntradas(lista)) => {
                let lista = lista.clone();
                egui::Window::new(tr("Quitar entradas rotas")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                    ui.label(tr("Se quitarán del registro estas entradas (su desinstalador ya no existe):"));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for p in &lista {
                            ui.label(format!("• {}", p.nombre));
                            ui.label(RichText::new(p.ruta_reg()).small().color(tenue()));
                        }
                    });
                    ui.label(RichText::new(tr("Antes se guarda un respaldo .reg en Documentos\\Vantel\\Respaldos del registro.")).color(tenue()));
                    ui.horizontal(|ui| {
                        if boton_peligro(ui, tr("Quitar"), true) {
                            quitar_entradas(&self.c, lista.clone());
                            cerrar = true;
                        }
                        if kit::secundario(ui, tr("Cancelar"), true) {
                            cerrar = true;
                        }
                    });
                });
            }
            Some(Confirmar::BorrarRestos) => {
                let elegidos: Vec<Resto> = self.restos.as_ref().map(|r| r.iter().filter(|x| x.marcado).cloned().collect()).unwrap_or_default();
                egui::Window::new(tr("Borrar restos")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                    let c = elegidos.iter().filter(|r| r.carpeta).count();
                    ui.label(crate::i18n::fmt("¿Borrar {} carpetas (a la papelera) y {} claves del registro (con respaldo .reg)?", &[&c, &(elegidos.len() - c)]));
                    ui.horizontal(|ui| {
                        if boton_peligro(ui, tr("Borrar"), !elegidos.is_empty()) {
                            borrar_restos(&self.c, elegidos.clone());
                            self.restos = None;
                            cerrar = true;
                        }
                        if kit::secundario(ui, tr("Cancelar"), true) {
                            cerrar = true;
                        }
                    });
                });
            }
            None => {}
        }
        if cerrar {
            self.confirmar = None;
        }

        // Restos encontrados.
        if self.confirmar.is_none() {
            let mut omitir = false;
            let mut borrar = false;
            if let Some(restos) = self.restos.as_mut() {
                egui::Window::new(tr("Restos encontrados")).collapsible(false).resizable(true).default_width(720.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                    ui.label(tr("Quedaron estas carpetas y claves de los programas desinstalados. Revisa y desmarca lo que quieras conservar."));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        for r in restos.iter_mut() {
                            ui.horizontal(|ui| {
                                crate::kit::marca(ui, &mut r.marcado, "");
                                ui.label(if r.carpeta { "📁" } else { "🔑" });
                                ui.label(&r.ruta);
                                if r.tam > 0 {
                                    ui.label(RichText::new(tamano(r.tam)).color(tenue()));
                                }
                                ui.label(RichText::new(format!("· {}", r.de)).small().color(tenue()));
                                let (t, col) = nivel_conf(r.conf);
                                ui.label(RichText::new(tr(t)).small().color(col)).on_hover_text(tr("Confianza de que esto era solo de ese programa. Las seguras vienen marcadas; las dudosas, revísalas."));
                            });
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let n = restos.iter().filter(|r| r.marcado).count();
                        if boton_peligro(ui, &format!("{} ({n})…", tr("Borrar seleccionados")), n > 0) {
                            borrar = true;
                        }
                        if kit::secundario(ui, tr("Conservar todo"), true) {
                            omitir = true;
                        }
                    });
                });
            }
            if omitir {
                self.restos = None;
            }
            if borrar {
                self.confirmar = Some(Confirmar::BorrarRestos);
            }
        }
    }
}

#[cfg(test)]
mod pruebas_tienda {
    /// No quita nada: comprueba que la API de Windows responde y que su error llega hasta aqui.
    #[test]
    fn un_paquete_que_no_existe_da_error() {
        assert!(super::quitar_de_la_tienda("Vantel.NoExiste_1.0.0.0_x64__8wekyb3d8bbwe").is_err());
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let p = |id: &str, nombre: &str, editor: &str, mb: u64, origen, roto| Prog { id: id.into(), nombre: nombre.into(), editor: editor.into(), version: "2.4.1".into(), tam: mb << 20, fecha: "2026-11-08".into(), icono: String::new(), desinst: "x".into(), silencioso: String::new(), ubicacion: String::new(), origen, clave: id.into(), msi: false, roto, descripcion: String::new() };
    let c = Arc::new(Comp::default());
    let progs = vec![p("a", "Blender", "Blender Foundation", 912, Origen::Hklm64, false), p("b", "Inkscape", "Inkscape Project", 540, Origen::Hklm64, false), p("c", "Editor antiguo", "Estudio Sur", 0, Origen::Hkcu, true), p("d", "Calculadora", "Microsoft", 12, Origen::Tienda, false), p("e", "Microsoft Visual C++ 2022 Redistributable", "Microsoft", 24, Origen::Hklm32, false)];
    let mut a = App { ayuda: false, c, progs, texturas: HashMap::new(), buscar: String::new(), filtro: Filtro::Todos, col: Col::Nombre, desc: false, sel: ["b".to_string()].into_iter().collect(), silencioso: false, confirmar: None, restos: None, aviso: None };
    crate::kit_foto::foto(&format!("desinstalador-{tema}"), 1060, 640, tema, |ui| eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest()));
}

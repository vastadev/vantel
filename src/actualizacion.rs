//! Actualizaciones de Vantel: avisa en la barra cuando hay una version nueva y la instala.
//! Las versiones salen de los releases publicados en GitHub (vastadev/vantel); la app revisa al
//! abrir y cada 4 horas, sin token (GitHub permite 60 consultas por hora por IP) y sin mandar
//! ningun dato propio. Si GitHub no responde o limita (403), no se muestra nada.
//! Al instalar, Vantel comprueba el instalador, lo abre y se cierra. El instalador espera ese cierre,
//! pone la version nueva y vuelve a abrir Vantel (ver `EsActualizacion` en installer/vantel.iss).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default)]
pub struct Info {
    pub disponible: bool,
    pub version: String,
    pub notas: String,
    pub descargando: bool,
    pub error: String,
    /// Esta instalacion la gatillo el modo automatico (aviso con cuenta regresiva).
    pub auto: bool,
    /// La instalacion automatica ya se intento para esta version (no reintentar en bucle).
    pub auto_intentado: bool,
}

static INFO: OnceLock<Mutex<Info>> = OnceLock::new();
/// (url del instalador, url de su .sig, sha256 ya verificado, version) de la descarga pendiente.
static DESTINO: OnceLock<Mutex<(String, String, String, String)>> = OnceLock::new();
static CAMBIO: AtomicBool = AtomicBool::new(false);
static INICIADO: AtomicBool = AtomicBool::new(false);
/// El instalador ya quedo listo y verificado: hay que cerrar Vantel para que lo cambie.
static SALIDA: AtomicBool = AtomicBool::new(false);
/// Fin de la cuenta regresiva del reinicio automatico (epoch; 0 = sin cuenta).
static CUENTA_FIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Instalacion automatica pospuesta hasta este momento (epoch; 0 = no pospuesta).
static POSPUESTO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// El usuario ya vio el aviso de esta version ("Despues"): deja de parpadear.
static VISTO: AtomicBool = AtomicBool::new(false);

fn ahora_epoch() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn info() -> &'static Mutex<Info> {
    INFO.get_or_init(|| Mutex::new(Info::default()))
}

fn destino() -> &'static Mutex<(String, String, String, String)> {
    DESTINO.get_or_init(|| Mutex::new((String::new(), String::new(), String::new(), String::new())))
}

pub fn iniciar() {
    if INICIADO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        // Lo que dejo la actualizacion anterior (el instalador, o el .bat de las versiones viejas).
        if !salida_pendiente() {
            let _ = std::fs::remove_dir_all(carpeta_descarga());
        }
        revisar_y_anotar();
        std::thread::sleep(std::time::Duration::from_secs(4 * 3600));
    });
}

/// true una vez cada vez que cambia el aviso (la barra repinta).
pub fn hay_cambio() -> bool {
    CAMBIO.swap(false, Ordering::Relaxed)
}

pub fn estado() -> Info {
    info().lock().map(|i| i.clone()).unwrap_or_default()
}

/// Hay que cerrar Vantel para terminar la instalacion (lo revisa el reloj principal).
pub fn salida_pendiente() -> bool {
    SALIDA.load(Ordering::Relaxed)
}

/// Releases de GitHub. En la compilacion de prueba (`--features prueba-local`) se usa un
/// servidor simulado en este PC; la version normal nunca lo hace.
#[cfg(not(feature = "prueba-local"))]
const API_RELEASES: &str = "https://api.github.com/repos/vastadev/vantel/releases/latest";
#[cfg(feature = "prueba-local")]
const API_RELEASES: &str = "http://127.0.0.1:48765/repos/vastadev/vantel/releases/latest";
#[cfg(not(feature = "prueba-local"))]
const PREFIJO_DESCARGA: &str = "https://github.com/vastadev/vantel/releases/download/";
#[cfg(feature = "prueba-local")]
const PREFIJO_DESCARGA: &str = "http://127.0.0.1:48765/vastadev/vantel/releases/download/";
/// Nombre del instalador adjunto al release (y su firma: el mismo nombre con .sig).
const ASSET: &str = "Vantel-Setup.exe";

/// "1.2.3" -> (1, 2, 3). Acepta "v1.2.3". None si no es una version.
fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.trim().trim_start_matches(['v', 'V']).split('.').map(|x| x.parse::<u32>().ok());
    let v = (p.next()??, p.next().flatten().unwrap_or(0), p.next().flatten().unwrap_or(0));
    p.next().is_none().then_some(v)
}

/// Como va la ultima consulta a GitHub: 0 ninguna, 1 en curso, 2 respondio, 3 fallo.
static CONSULTA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Consulta y deja anotado el resultado para Ajustes. Con una descarga en curso o lista no se toca
/// nada: revisar otra vez borraria el hash ya verificado.
fn revisar_y_anotar() {
    if salida_pendiente() || estado().descargando || CONSULTA.swap(1, Ordering::SeqCst) == 1 {
        return;
    }
    let bien = revisar();
    CONSULTA.store(if bien { 2 } else { 3 }, Ordering::SeqCst);
}

/// Mensaje con que Ajustes (otro proceso) le pregunta o le pide algo a la barra.
pub const WM_ACTUALIZAR: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pedido {
    Estado = 0,
    Revisar = 1,
    Instalar = 2,
    Reiniciar = 3,
    Posponer = 4,
}

/// Lo que Ajustes muestra. Viaja en la respuesta del mensaje: tipo en los 8 bits bajos y dato encima.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Situacion {
    /// La barra no esta abierta (o no responde).
    SinBarra,
    SinRevisar,
    Revisando,
    AlDia,
    Disponible(u32, u32, u32),
    Descargando,
    /// Lista: se reinicia en tantos segundos.
    Lista(u32),
    ErrorRevisar,
    ErrorInstalar,
}

impl Situacion {
    fn a_numero(self) -> isize {
        let (t, d): (u64, u64) = match self {
            Situacion::SinBarra => (0, 0),
            Situacion::SinRevisar => (1, 0),
            Situacion::Revisando => (2, 0),
            Situacion::AlDia => (3, 0),
            Situacion::Disponible(a, b, c) => (4, (a as u64 & 0xFFFF) << 32 | (b as u64 & 0xFFFF) << 16 | (c as u64 & 0xFFFF)),
            Situacion::Descargando => (5, 0),
            Situacion::Lista(s) => (6, s as u64),
            Situacion::ErrorRevisar => (7, 0),
            Situacion::ErrorInstalar => (8, 0),
        };
        (d << 8 | t) as isize
    }
    fn de_numero(n: isize) -> Situacion {
        let d = (n as u64) >> 8;
        match n & 0xFF {
            1 => Situacion::SinRevisar,
            2 => Situacion::Revisando,
            3 => Situacion::AlDia,
            4 => Situacion::Disponible((d >> 32) as u32 & 0xFFFF, (d >> 16) as u32 & 0xFFFF, d as u32 & 0xFFFF),
            5 => Situacion::Descargando,
            6 => Situacion::Lista(d as u32),
            7 => Situacion::ErrorRevisar,
            8 => Situacion::ErrorInstalar,
            _ => Situacion::SinBarra,
        }
    }
}

fn situacion() -> Situacion {
    let i = estado();
    if let Some(s) = cuenta_regresiva() {
        return Situacion::Lista(s.min(600) as u32);
    }
    if i.descargando || salida_pendiente() {
        return Situacion::Descargando;
    }
    if !i.error.is_empty() {
        return Situacion::ErrorInstalar;
    }
    let consulta = CONSULTA.load(Ordering::SeqCst);
    if consulta == 1 {
        return Situacion::Revisando;
    }
    if i.disponible {
        if let Some((a, b, c)) = version(&i.version) {
            return Situacion::Disponible(a, b, c);
        }
    }
    match consulta {
        2 => Situacion::AlDia,
        3 => Situacion::ErrorRevisar,
        _ => Situacion::SinRevisar,
    }
}

/// En la barra: hace lo que pidio Ajustes y responde como quedo. Nunca espera a la red.
pub fn atender(pedido: usize) -> isize {
    let ahora = situacion();
    match pedido {
        1 if !matches!(ahora, Situacion::Revisando | Situacion::Descargando | Situacion::Lista(_)) => {
            if let Ok(mut i) = info().lock() {
                i.error.clear();
            }
            std::thread::spawn(revisar_y_anotar);
            return Situacion::Revisando.a_numero();
        }
        2 if matches!(ahora, Situacion::Disponible(..) | Situacion::ErrorInstalar) => instalar(),
        3 if matches!(ahora, Situacion::Lista(_)) => reiniciar_ya(),
        4 if matches!(ahora, Situacion::Lista(_)) => posponer(),
        _ => return ahora.a_numero(),
    }
    situacion().a_numero()
}

/// En Ajustes: le habla a la barra. Si esta ocupada no se queda esperando.
pub fn preguntar(p: Pedido) -> Situacion {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG};
    unsafe {
        let Ok(h) = FindWindowW(crate::CLASE, None) else { return Situacion::SinBarra };
        let mut r = 0usize;
        if SendMessageTimeoutW(h, WM_ACTUALIZAR, WPARAM(p as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut r)).0 == 0 {
            return Situacion::SinBarra;
        }
        Situacion::de_numero(r as isize)
    }
}

/// true si GitHub respondio algo que se entiende.
fn revisar() -> bool {
    // Cualquier error (sin red, 403 por limite de GitHub, respuesta rara) se ignora en silencio.
    let Ok(r) = ureq::get(API_RELEASES)
        .set("User-Agent", "Vantel")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .call()
    else {
        return false;
    };
    let Ok(v) = r.into_json::<serde_json::Value>() else { return false };
    // /releases/latest ya excluye borradores y pre-releases; se revisa igual por si acaso.
    if v.get("draft").and_then(|x| x.as_bool()).unwrap_or(true) || v.get("prerelease").and_then(|x| x.as_bool()).unwrap_or(true) {
        return false;
    }
    let tag = v.get("tag_name").and_then(|x| x.as_str()).unwrap_or("");
    let (Some(nueva), Some(actual)) = (version(tag), version(env!("CARGO_PKG_VERSION"))) else { return false };
    let ver = format!("{}.{}.{}", nueva.0, nueva.1, nueva.2);
    let notas = v.get("body").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let url_de = |nombre: &str| -> String {
        v.get("assets")
            .and_then(|a| a.as_array())
            .and_then(|a| a.iter().find(|x| x.get("name").and_then(|n| n.as_str()) == Some(nombre)))
            .and_then(|x| x.get("browser_download_url"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };
    let url_exe = url_de(ASSET);
    let url_sig = url_de(&format!("{ASSET}.sig"));
    // Solo cuenta como disponible si es mas nueva y trae el instalador y su firma.
    let disp = nueva > actual && !url_exe.is_empty() && !url_sig.is_empty();
    if let Ok(mut g) = destino().lock() {
        *g = (url_exe, url_sig, String::new(), ver.clone());
    }
    if let Ok(mut i) = info().lock() {
        if i.disponible != disp || i.version != ver {
            i.disponible = disp;
            i.version = ver;
            i.notas = notas;
            // Version distinta: se permite un nuevo intento automatico.
            i.auto_intentado = false;
            i.auto = false;
            VISTO.store(false, Ordering::Relaxed);
            CAMBIO.store(true, Ordering::Relaxed);
        }
    }
    true
}

/// Baja un archivo chico (el .sig) con tope de tamano.
fn bajar_texto(url: &str) -> Result<String, String> {
    let r = ureq::get(url).set("User-Agent", "Vantel").timeout(std::time::Duration::from_secs(30)).call().map_err(|e| e.to_string())?;
    let mut b = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), 16 * 1024), &mut b).map_err(|e| e.to_string())?;
    String::from_utf8(b).map_err(|e| e.to_string())
}

/// Lee el .sig: lineas "version=", "sha256=" y "firma=". Devuelve (version, sha256, firma).
fn leer_sig(t: &str) -> (String, String, String) {
    let campo = |k: &str| t.lines().find_map(|l| l.trim().strip_prefix(k)).map(|x| x.trim().to_string()).unwrap_or_default();
    (campo("version="), campo("sha256=").to_lowercase(), campo("firma="))
}

/// Texto del aviso en la barra (None = sin aviso).
pub fn aviso() -> Option<String> {
    if let Some(falta) = cuenta_regresiva() {
        return Some(crate::i18n::fmt("Actualizando en {} s", &[&falta.max(1)]));
    }
    let i = estado();
    if !i.disponible {
        return None;
    }
    Some(if i.version.is_empty() { crate::i18n::tr("Actualización disponible").to_string() } else { crate::i18n::fmt("Actualización a v{}", &[&i.version]) })
}

/// Descarga la nueva version, verifica su sha256 y prepara el cambio; Vantel se cierra solo al final.
/// No bloquea: el trabajo va en un hilo y el estado se ve en el panel.
pub fn instalar() {
    if let Ok(mut i) = info().lock() {
        i.descargando = true;
        i.error = String::new();
        i.auto = false;
    }
    lanzar_descarga();
}

/// Instalacion automatica (opcion de la app): igual que instalar(),
/// pero al terminar avisa con una cuenta regresiva antes de reiniciar (se puede posponer).
pub fn instalar_auto() {
    if let Ok(mut i) = info().lock() {
        i.descargando = true;
        i.error = String::new();
        i.auto = true;
        i.auto_intentado = true;
    }
    lanzar_descarga();
}

fn lanzar_descarga() {
    CAMBIO.store(true, Ordering::Relaxed);
    std::thread::spawn(|| {
        let r = instalar_trabajo();
        if let Err(e) = r {
            if let Ok(mut i) = info().lock() {
                i.descargando = false;
                i.error = e;
            }
            CAMBIO.store(true, Ordering::Relaxed);
        }
    });
}

fn carpeta_descarga() -> std::path::PathBuf {
    crate::config::carpeta().join("actualizacion")
}

pub(crate) fn sha256_de(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Baja un instalador de las releases y lo devuelve (con su sha256) solo si la firma y el hash calzan.
fn bajar_verificado(url: &str, url_sig: &str, ver: &str) -> Result<(Vec<u8>, String), String> {
    // Solo se baja desde las releases del repo oficial en GitHub.
    if !url_permitida(url) || !url_permitida(url_sig) {
        return Err(crate::i18n::tr("La direccion de descarga no es valida. Intenta mas tarde.").into());
    }
    // Primero la firma (.sig): su version tiene que ser la del release y su sha256 un hash completo.
    let sig = bajar_texto(url_sig).map_err(|_| crate::i18n::tr("No se pudo bajar la actualizacion. Revisa tu internet.").to_string())?;
    let (ver_sig, sha, firma) = leer_sig(&sig);
    if !es_sha256(&sha) || version(&ver_sig) != version(ver) {
        return Err(crate::i18n::tr("La actualizacion no trae una verificacion valida. Intenta mas tarde.").into());
    }
    let ver = ver_sig;
    // La firma Ed25519 de la release se comprueba antes de bajar el instalador: la hace el autor en su
    // PC con installer/firmar-release.py y la clave privada solo esta ahi. Sin firma valida sobre
    // "vantel-release|<version>|stable|<sha256>" no se instala nada: aunque alguien tome la cuenta de
    // GitHub, no puede hacer que las apps instalen un exe suyo.
    if !firma_valida(&ver, &sha, &firma) {
        return Err(crate::i18n::tr("La actualizacion no trae una firma valida. Avisa a soporte.").into());
    }
    let r = ureq::get(url).set("User-Agent", "Vantel").timeout(std::time::Duration::from_secs(120)).call()
        .map_err(|_| "No se pudo bajar la actualizacion. Revisa tu internet.".to_string())?;
    // Tope de tamano: el instalador pesa ~13 MB; nada de llenar la memoria con una descarga enorme.
    const MAX_DESCARGA: u64 = 100 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), MAX_DESCARGA + 1), &mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DESCARGA {
        return Err(crate::i18n::tr("La descarga es demasiado grande. Intenta mas tarde.").into());
    }
    if bytes.len() < 100_000 {
        return Err(crate::i18n::tr("La descarga llego incompleta. Intenta mas tarde.").into());
    }
    // Se compara en memoria: al disco solo llega un instalador que ya calza con lo firmado.
    if sha256_de(&bytes) != sha {
        return Err(crate::i18n::tr("El archivo llego corrupto (no coincide el sha256).").into());
    }
    Ok((bytes, sha))
}

/// Trae el motor de PDF del instalador de esta misma version (ver `modulos::motor`).
pub fn instalar_motor() -> Result<(), String> {
    const V: &str = env!("CARGO_PKG_VERSION");
    let url = format!("{PREFIJO_DESCARGA}v{V}/{ASSET}");
    let (bytes, sha) = bajar_verificado(&url, &format!("{url}.sig"), V)?;
    let destino = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.display().to_string())).ok_or("sin carpeta")?;
    let dir = crate::config::carpeta().join("componentes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let setup = dir.join(ASSET);
    let r = std::fs::write(&setup, &bytes).map_err(|e| e.to_string()).and_then(|_| lanzar_verificado(&setup, &sha, &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCLOSEAPPLICATIONS", "/SOLOMOTOR", &format!("/DIR={destino}")])).and_then(|mut h| h.wait().map_err(|e| e.to_string())).and_then(|s| if s.success() { Ok(()) } else { Err(crate::i18n::tr("El motor de PDF no quedó instalado. Inténtalo de nuevo.").into()) });
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn instalar_trabajo() -> Result<(), String> {
    let (url, url_sig, _, ver) = destino().lock().map(|g| g.clone()).unwrap_or_default();
    if url.is_empty() || url_sig.is_empty() {
        return Err(crate::i18n::tr("No se encontro la descarga. Intenta mas tarde.").into());
    }
    let (bytes, sha) = bajar_verificado(&url, &url_sig, &ver)?;
    let dir = carpeta_descarga();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(ASSET), &bytes).map_err(|e| e.to_string())?;
    if let Ok(mut g) = destino().lock() {
        g.2 = sha;
    }
    // El instalador NO se abre todavia: lo lanza el ciclo principal justo antes de cerrar, asi
    // "Posponer" puede cancelar de verdad.
    SALIDA.store(true, Ordering::Relaxed);
    if info().lock().map(|i| i.auto).unwrap_or(false) {
        // Modo automatico: 60 s de aviso con cuenta regresiva antes de reiniciar.
        CUENTA_FIN.store(ahora_epoch() + 60, Ordering::Relaxed);
    }
    CAMBIO.store(true, Ordering::Relaxed);
    Ok(())
}

/// Segundos que faltan para el reinicio automatico (None si no hay cuenta regresiva).
pub fn cuenta_regresiva() -> Option<u64> {
    let fin = CUENTA_FIN.load(Ordering::Relaxed);
    if fin == 0 {
        return None;
    }
    Some(fin.saturating_sub(ahora_epoch()))
}

/// Se puede gatillar la instalacion automatica (ni pospuesta ni ya lista para reiniciar).
pub fn puede_auto() -> bool {
    let hasta = POSPUESTO.load(Ordering::Relaxed);
    (hasta == 0 || ahora_epoch() >= hasta) && !salida_pendiente()
}

/// Termina la cuenta regresiva: el reinicio ocurre en la proxima pasada del reloj.
pub fn reiniciar_ya() {
    CUENTA_FIN.store(1, Ordering::Relaxed);
    CAMBIO.store(true, Ordering::Relaxed);
}

/// Posponer la actualizacion automatica 4 horas: cancela la cuenta regresiva y el cierre.
pub fn posponer() {
    POSPUESTO.store(ahora_epoch() + 4 * 3600, Ordering::Relaxed);
    CUENTA_FIN.store(0, Ordering::Relaxed);
    SALIDA.store(false, Ordering::Relaxed);
    if let Ok(mut i) = info().lock() {
        i.auto = false;
        i.descargando = false;
        // sin esto, al vencer las 4 h no se reintentaba nunca.
        i.auto_intentado = false;
    }
    CAMBIO.store(true, Ordering::Relaxed);
}

/// El usuario apreto "Despues": el aviso sigue en la barra, pero deja de parpadear.
pub fn marcar_visto() {
    VISTO.store(true, Ordering::Relaxed);
    CAMBIO.store(true, Ordering::Relaxed);
}

/// El aviso debe parpadear (y repintarse cada segundo): hay version nueva sin "Despues",
/// o hay cuenta regresiva en curso.
pub fn parpadea() -> bool {
    cuenta_regresiva().is_some() || (estado().disponible && !VISTO.load(Ordering::Relaxed))
}

/// Solo se descarga por HTTPS desde las releases del repo oficial en GitHub.
fn url_permitida(url: &str) -> bool {
    url.starts_with(PREFIJO_DESCARGA)
        && !url.contains('@')
        && !url.contains('\\')
        && !url.contains("..")
        && !url.to_ascii_lowercase().contains("%2e")
}

/// Clave publica Ed25519 para verificar releases (la privada la guarda el autor fuera de este repo).
#[cfg(not(feature = "prueba-local"))]
const LLAVE_RELEASE: [u8; 32] = [91, 123, 136, 38, 145, 220, 179, 5, 47, 228, 50, 152, 146, 209, 231, 41, 71, 48, 103, 25, 2, 3, 61, 17, 143, 221, 151, 94, 171, 185, 43, 15];

/// Clave de PRUEBA, solo para la compilacion `prueba-local` (su privada es descartable).
#[cfg(feature = "prueba-local")]
const LLAVE_RELEASE: [u8; 32] = include!(env!("VANTEL_LLAVE_PRUEBA"));

/// Verifica la firma de la release sobre "vantel-release|<version>|stable|<sha256>".
fn firma_valida(version: &str, sha: &str, firma_b64: &str) -> bool {
    use base64::Engine;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    if version.is_empty() || firma_b64.trim().is_empty() {
        return false;
    }
    let Ok(firma_bytes) = base64::engine::general_purpose::STANDARD.decode(firma_b64.trim()) else { return false };
    let Ok(firma) = Signature::from_slice(&firma_bytes) else { return false };
    let Ok(llave) = VerifyingKey::from_bytes(&LLAVE_RELEASE) else { return false };
    let texto = format!("vantel-release|{}|stable|{}", version, sha);
    llave.verify(texto.as_bytes(), &firma).is_ok()
}

fn es_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Abre el instalador ya verificado, que espera a que Vantel cierre. Lo llama el ciclo principal justo
/// antes de salir. False si no se pudo: Vantel sigue abierto y lo explica en su panel.
pub fn abrir_instalador() -> bool {
    let sha = destino().lock().map(|g| g.2.clone()).unwrap_or_default();
    // /SILENT muestra el avance (no pregunta nada). /ACTUALIZAR es propio: espera a que Vantel cierre y
    // lo vuelve a abrir al terminar.
    let r = lanzar_verificado(&carpeta_descarga().join(ASSET), &sha, &["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/FORCECLOSEAPPLICATIONS", "/ACTUALIZAR"]);
    if let Err(e) = &r {
        crate::config::log(&format!("Actualizacion: {e}"));
        SALIDA.store(false, Ordering::Relaxed);
        CUENTA_FIN.store(0, Ordering::Relaxed);
        if let Ok(mut i) = info().lock() {
            i.descargando = false;
            i.error = crate::i18n::tr("No se pudo abrir el instalador. Puedes bajarlo desde vantel.capataz.cl.").into();
        }
        CAMBIO.store(true, Ordering::Relaxed);
    }
    r.is_ok()
}

fn lanzar_verificado(setup: &std::path::Path, sha: &str, args: &[&str]) -> Result<std::process::Child, String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    // Entre la descarga y este momento pudo pasar mas de un minuto: se comprueba otra vez, con el
    // archivo abierto de modo que nadie pueda cambiarlo hasta que el instalador ya este corriendo.
    const SOLO_LECTURA: u32 = 1; // FILE_SHARE_READ
    let mut f = std::fs::OpenOptions::new().read(true).share_mode(SOLO_LECTURA).open(setup).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if !es_sha256(sha) || sha256_de(&bytes) != sha {
        return Err("el instalador cambio despues de verificarlo".into());
    }
    let r = std::process::Command::new(setup).args(args).spawn();
    drop(f);
    r.map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas_verificacion {
    use super::*;

    #[test]
    fn sha256_conocido() {
        assert_eq!(sha256_de(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn ajustes_y_la_barra_se_entienden() {
        use Situacion::*;
        for s in [SinBarra, SinRevisar, Revisando, AlDia, Disponible(2, 5, 12), Disponible(65535, 0, 65535), Descargando, Lista(60), ErrorRevisar, ErrorInstalar] {
            assert_eq!(Situacion::de_numero(s.a_numero()), s);
        }
        // Una barra vieja no conoce el mensaje y responde 0.
        assert_eq!(Situacion::de_numero(0), SinBarra);
        // Sin nada disponible, pedir instalar, reiniciar o posponer no hace nada.
        for p in [2, 3, 4, 99] {
            assert_eq!(Situacion::de_numero(atender(p)), SinRevisar);
        }
        assert!(!salida_pendiente() && !estado().descargando);
    }

    #[test]
    fn no_abre_lo_que_no_calza() {
        let f = std::env::temp_dir().join(format!("vantel-setup-{}.exe", std::process::id()));
        std::fs::write(&f, b"abc").unwrap();
        // Otro hash, hash vacio y archivo que no esta: nunca se llega a ejecutar.
        assert!(lanzar_verificado(&f, &"0".repeat(64), &[]).unwrap_err().contains("cambio"));
        assert!(lanzar_verificado(&f, "", &[]).unwrap_err().contains("cambio"));
        assert!(lanzar_verificado(&f.with_extension("nada"), &"0".repeat(64), &[]).is_err());
        // Calza: se intenta abrir (y Windows lo rechaza, porque no es un programa).
        assert!(!lanzar_verificado(&f, &sha256_de(b"abc"), &[]).unwrap_err().contains("cambio"));
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn firma_de_una_release_real() {
        // Vantel-Setup.exe.sig de la 1.0.12 publicada.
        let sig = include_str!("../installer/pruebas/v1.0.12.sig");
        let (v, sha, firma) = leer_sig(sig);
        assert!(firma_valida(&v, &sha, &firma));
        assert!(!firma_valida("9.9.9", &sha, &firma));
        assert!(!firma_valida(&v, &"0".repeat(64), &firma));
    }
}

/// Pruebas contra el servidor simulado (solo con `--features prueba-local`; nunca corre el instalador).
#[cfg(all(test, feature = "prueba-local"))]
mod pruebas {
    use super::*;

    fn escenario(e: &str) {
        std::fs::write(std::env::var("VANTEL_ESCENARIO").unwrap(), e).unwrap();
        if let Ok(mut i) = info().lock() {
            *i = Info::default();
        }
        if let Ok(mut d) = destino().lock() {
            *d = Default::default();
        }
    }

    #[test]
    fn github() {
        crate::i18n::fijar("es");
        // Sin red / 403 / borrador / version vieja: nada disponible y sin errores.
        for e in ["caido", "403", "borrador", "vieja", "sin_sig"] {
            escenario(e);
            revisar();
            let i = estado();
            assert!(!i.disponible && i.error.is_empty(), "{e}");
        }
        // Firma buena: se baja y verifica.
        escenario("ok");
        revisar();
        assert!(estado().disponible);
        assert_eq!(estado().version, "9.0.0");
        assert_eq!(estado().notas, "Notas de prueba");
        assert!(instalar_trabajo().is_ok());
        SALIDA.store(false, Ordering::Relaxed);
        // Firma de otra clave, sha distinto, version cambiada en el .sig, URL ajena: no se instala.
        for (e, msg) in [("firma_mala", "firma"), ("sha_malo", "sha256"), ("version_mala", "verificacion"), ("url_ajena", "direccion")] {
            escenario(e);
            revisar();
            let r = instalar_trabajo();
            assert!(r.as_ref().is_err_and(|m| m.contains(msg)), "{e}: {r:?}");
            assert!(!SALIDA.load(Ordering::Relaxed));
        }
    }
}

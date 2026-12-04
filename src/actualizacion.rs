//! Actualizaciones de Vantel: avisa en la barra cuando hay una version nueva y la instala.
//! El servidor (auth.capataz.cl) publica las versiones; la app revisa al abrir y cada 4 horas.
//! Al instalar, un .bat espera a que Vantel cierre, pone el exe nuevo y lo vuelve a abrir.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Default)]
pub struct Info {
    pub disponible: bool,
    pub version: String,
    pub notas: String,
    pub descargando: bool,
    pub error: String,
    /// El servidor marca la release como obligatoria.
    pub mandatory: bool,
    /// Esta instalacion la gatillo el modo automatico (aviso con cuenta regresiva).
    pub auto: bool,
    /// La instalacion automatica ya se intento para esta version (no reintentar en bucle).
    pub auto_intentado: bool,
}

static INFO: OnceLock<Mutex<Info>> = OnceLock::new();
/// (url, sha256, firma de la release, version) de la descarga pendiente.
static DESTINO: OnceLock<Mutex<(String, String, String, String)>> = OnceLock::new();
static CAMBIO: AtomicBool = AtomicBool::new(false);
static INICIADO: AtomicBool = AtomicBool::new(false);
/// El .bat de instalacion ya quedo listo: hay que cerrar Vantel para que lo cambie.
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
        revisar();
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

fn revisar() {
    let url = format!("{}/v1/version?channel=stable&current={}&codigo={}", crate::datos::BASE, env!("CARGO_PKG_VERSION"), crate::soporte::codigo());
    let Ok(r) = ureq::get(&url).set("User-Agent", "Vantel").timeout(std::time::Duration::from_secs(15)).call() else { return };
    let Ok(v) = r.into_json::<serde_json::Value>() else { return };
    crate::soporte::revisar(&v);
    let disp = v.get("update_available").and_then(|x| x.as_bool()).unwrap_or(false);
    let man = v.get("mandatory_update").and_then(|x| x.as_bool()).unwrap_or(false);
    let ver = v.get("latest_version").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let notas = v.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let url_desc = v.get("download_url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let sha = v.get("sha256").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let firma = v.get("release_signature").and_then(|x| x.as_str()).unwrap_or("").to_string();
    if let Ok(mut g) = destino().lock() {
        *g = (url_desc, sha, firma, ver.clone());
    }
    if let Ok(mut i) = info().lock() {
        i.mandatory = man;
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

/// Instalacion automatica (opcion de la app o release obligatoria): igual que instalar(),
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

fn instalar_trabajo() -> Result<(), String> {
    let (url, sha, firma, ver) = destino().lock().map(|g| g.clone()).unwrap_or_default();
    if url.is_empty() {
        return Err(crate::i18n::tr("No se encontro la descarga. Intenta mas tarde.").into());
    }
    // solo se baja por HTTPS desde el servidor propio, y el sha256 es
    // obligatorio y debe ser un hash completo (64 hex); sin el no se instala nada.
    if !url_permitida(&url) {
        return Err(crate::i18n::tr("La direccion de descarga no es valida. Intenta mas tarde.").into());
    }
    let sha = sha.trim().to_lowercase();
    if !es_sha256(&sha) {
        return Err(crate::i18n::tr("La actualizacion no trae una verificacion valida. Intenta mas tarde.").into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = crate::config::carpeta().join("actualizacion");
    let _ = std::fs::create_dir_all(&dir);
    let setup = dir.join("vantel-setup.exe");
    let r = ureq::get(&url).set("User-Agent", "Vantel").timeout(std::time::Duration::from_secs(120)).call()
        .map_err(|_| "No se pudo bajar la actualizacion. Revisa tu internet.".to_string())?;
    // Tope de tamano: el instalador pesa ~5 MB; nada de llenar la memoria con una descarga enorme.
    const MAX_DESCARGA: u64 = 100 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), MAX_DESCARGA + 1), &mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DESCARGA {
        return Err(crate::i18n::tr("La descarga es demasiado grande. Intenta mas tarde.").into());
    }
    if bytes.len() < 100_000 {
        return Err(crate::i18n::tr("La descarga llego incompleta. Intenta mas tarde.").into());
    }
    std::fs::write(&setup, &bytes).map_err(|e| e.to_string())?;
    // Verifica el sha256 que publica el servidor (con certutil de Windows): igualdad exacta
    // contra la linea del hash, no "contiene".
    let salida = std::process::Command::new("certutil")
        .args(["-hashfile", &setup.to_string_lossy(), "SHA256"])
        .output()
        .map_err(|e| e.to_string())?;
    let calza = String::from_utf8_lossy(&salida.stdout)
        .lines()
        .map(|l| l.replace(' ', "").trim().to_lowercase())
        .any(|l| es_sha256(&l) && l == sha);
    if !calza {
        let _ = std::fs::remove_file(&setup);
        return Err(crate::i18n::tr("El archivo llego corrupto (no coincide el sha256).").into());
    }
    // Firma Ed25519 de la release: la hace el autor en su PC con
    // installer/firmar-release.py y la clave privada NO esta en el servidor. Sin firma
    // valida sobre "vantel-release|<version>|<canal>|<sha256>" no se instala nada: asi,
    // aunque alguien tome el servidor, no puede hacer que las apps instalen un exe suyo.
    if !firma_valida(&ver, &sha, &firma) {
        let _ = std::fs::remove_file(&setup);
        return Err(crate::i18n::tr("La actualizacion no trae una firma valida. Avisa a soporte.").into());
    }
    // .bat: espera a que Vantel cierre, corre el instalador en silencio y vuelve a abrir Vantel.
    // lo que se baja es el instalador (Vantel-Setup.exe);
    // antes el .bat lo movia encima de vantel.exe y Vantel quedaba reemplazado por el instalador.
    // El instalador deja Vantel en su carpeta de siempre (%LOCALAPPDATA%\Programs\Vantel); se abre
    // ese, y si no existe (por ejemplo, una copia de desarrollo), el exe que estaba corriendo.
    let instalado = std::env::var("LOCALAPPDATA").map(|l| std::path::Path::new(&l).join("Programs").join("Vantel").join("vantel.exe")).unwrap_or_else(|_| exe.clone());
    let bat = dir.join("actualizar.bat");
    let contenido = format!(
        // espera como maximo ~60 s (por ejemplo si Configurar quedo abierto)
        // y despues cierra lo que quede de Vantel del usuario, igual que el desinstalador.
        "@echo off\r\nset /a n=0\r\n:espera\r\ntasklist /FI \"IMAGENAME eq vantel.exe\" /FI \"USERNAME eq %USERNAME%\" /NH | find /I \"vantel.exe\" >nul\r\nif errorlevel 1 goto listo\r\nset /a n+=1\r\nif %n% GEQ 60 (taskkill /F /IM vantel.exe /FI \"USERNAME eq %USERNAME%\" >nul 2>&1 & timeout /t 2 /nobreak >nul & goto listo)\r\ntimeout /t 1 /nobreak >nul\r\ngoto espera\r\n:listo\r\n\"{setup}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART\r\nif exist \"{inst}\" (start \"\" \"{inst}\") else (start \"\" \"{exe}\")\r\ndel \"{setup}\"\r\ndel \"%~f0\"\r\n",
        setup = setup.to_string_lossy(), inst = instalado.to_string_lossy(), exe = exe.to_string_lossy());
    std::fs::write(&bat, contenido).map_err(|e| e.to_string())?;
    // El .bat NO queda corriendo: lo lanza el ciclo principal justo antes de cerrar, asi
    // "Posponer" puede cancelar de verdad (si quedara esperando, se aplicaria al primer cierre).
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

/// Solo se descarga por HTTPS desde el servidor de Vantel o las releases del repo oficial en GitHub.
fn url_permitida(url: &str) -> bool {
    let base = format!("{}/", crate::datos::BASE);
    // 1.0.0: tambien se acepta el repo publico de GitHub.
    let github = "https://github.com/vastadev/vantel/releases/download/";
    (url.starts_with(&base) || url.starts_with(github))
        && !url.contains('@')
        && !url.contains('\\')
        && !url.contains("..")
        && !url.to_ascii_lowercase().contains("%2e")
}

/// Clave publica Ed25519 para verificar releases (la privada la guarda el autor fuera del
/// servidor y de este repo).
const LLAVE_RELEASE: [u8; 32] = [91, 123, 136, 38, 145, 220, 179, 5, 47, 228, 50, 152, 146, 209, 231, 41, 71, 48, 103, 25, 2, 3, 61, 17, 143, 221, 151, 94, 171, 185, 43, 15];

/// Verifica la firma de la release sobre "vantel-release|<version>|<canal>|<sha256>".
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

/// Lanza el .bat que aplica la actualizacion cuando Vantel cierre. Lo llama el ciclo
/// principal justo antes de salir (asi el bat no espera en segundo plano).
pub fn lanzar_bat() {
    let bat = crate::config::carpeta().join("actualizacion").join("actualizar.bat");
    if bat.exists() {
        let _ = std::process::Command::new("cmd").args(["/c", "start", "", "/min", &bat.to_string_lossy()]).spawn();
    }
}

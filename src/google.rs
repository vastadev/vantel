//! Cuenta de Google y Google Calendar (leer, crear y borrar eventos).
//! Inicio de sesion OAuth de app de escritorio: se abre el navegador y Google vuelve a 127.0.0.1.
//! La sesion se guarda en %APPDATA%\Vantel\google.json. La red va en un hilo aparte para no trabar la barra.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

/// Credenciales de Vantel en Google Cloud (ID de cliente de OAuth tipo "App de escritorio").
/// El usuario solo ve "Conectar con Google".
/// En apps de escritorio Google no considera confidencial el secreto (no se puede ocultar en un exe).
/// No van escritas en el codigo. Se inyectan al compilar con las
/// variables de entorno VANTEL_GOOGLE_ID y VANTEL_GOOGLE_SECRETO (los builds oficiales las traen);
/// sin ellas, cada quien pone las suyas en Configurar (avanzado).
pub const CLIENTE_ID: &str = match option_env!("VANTEL_GOOGLE_ID") { Some(v) => v, None => "" };
pub const CLIENTE_SECRETO: &str = match option_env!("VANTEL_GOOGLE_SECRETO") { Some(v) => v, None => "" };

/// Credenciales a usar: las propias de Configurar (avanzado) o las de Vantel.
pub fn credenciales(cfg: &crate::config::Google) -> (String, String) {
    if !cfg.cliente_id.trim().is_empty() && !cfg.cliente_secreto.trim().is_empty() {
        (cfg.cliente_id.trim().to_string(), cfg.cliente_secreto.trim().to_string())
    } else {
        (CLIENTE_ID.to_string(), CLIENTE_SECRETO.to_string())
    }
}

/// Inicio de sesion completo directo con Google (queda para la sesion local antigua;
/// la pagina Cuenta de Configurar usa la cuenta de Vantel).
#[allow(dead_code)]
pub fn conectar(cfg: &crate::config::Google) -> Result<String, String> {
    let (id, sec) = credenciales(cfg);
    let s = login(&id, &sec)?;
    guardar_sesion(&s);
    Ok(s.correo)
}

const ALCANCES: &str = "openid email https://www.googleapis.com/auth/calendar.events";

#[derive(Clone, Debug)]
pub struct Evento {
    pub id: String,
    pub titulo: String,
    /// "aaaa-mm-dd"
    pub fecha: String,
    /// "hh:mm"; None si es de todo el dia.
    pub hora: Option<String>,
}

#[derive(Default)]
pub struct Estado {
    pub conectado: bool,
    pub correo: String,
    pub eventos: Vec<Evento>,
    /// Mes cargado (año, mes).
    pub mes: Option<(i32, i32)>,
    pub cargando: bool,
    pub error: Option<String>,
    /// Se acaba de conectar desde la barra: hay que mostrar el calendario.
    pub recien_conectado: bool,
}

enum Pedido {
    Mes(i32, i32),
    Crear { fecha: String, hora: Option<(u32, u32)>, titulo: String },
    Borrar(String),
    Login(String, String),
}

pub struct Google {
    pub estado: Arc<Mutex<Estado>>,
    tx: Sender<Pedido>,
    /// Hay datos nuevos para repintar.
    cambio: Arc<AtomicBool>,
    pedido_mes: std::cell::Cell<Option<(i32, i32)>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Sesion {
    cliente_id: String,
    cliente_secreto: String,
    refresh: String,
    access: String,
    /// Segundos desde 1970 en que vence `access`.
    expira: u64,
    correo: String,
}

fn ruta() -> PathBuf {
    crate::config::carpeta().join("google.json")
}

fn segundos() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn leer_sesion() -> Option<Sesion> {
    std::fs::read_to_string(ruta()).ok().and_then(|t| serde_json::from_str::<Sesion>(&t).ok()).filter(|s| !s.refresh.is_empty())
}

fn guardar_sesion(s: &Sesion) {
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(ruta(), t);
    }
}

fn modificado() -> Option<SystemTime> {
    std::fs::metadata(ruta()).and_then(|m| m.modified()).ok()
}

/// Correo de la cuenta conectada (para Configurar).
#[allow(dead_code)]
pub fn cuenta() -> Option<String> {
    leer_sesion().map(|s| s.correo)
}

/// Cierra la sesion local (borra el archivo).
#[allow(dead_code)]
pub fn desconectar() {
    let _ = std::fs::remove_file(ruta());
}

impl Google {
    pub fn iniciar() -> Self {
        let estado = Arc::new(Mutex::new(Estado::default()));
        let cambio = Arc::new(AtomicBool::new(true));
        let (tx, rx) = channel::<Pedido>();
        let (e2, c2) = (estado.clone(), cambio.clone());
        std::thread::spawn(move || {
            let mut sesion = leer_sesion();
            let mut mtime = modificado();
            let mut mes: Option<(i32, i32)> = None;
            let mut ultima = Instant::now() - Duration::from_secs(3600);
            let fijar = |f: &dyn Fn(&mut Estado)| {
                if let Ok(mut e) = e2.lock() {
                    f(&mut e);
                }
                c2.store(true, Ordering::Relaxed);
            };
            {
                let (con, correo) = (sesion.is_some(), sesion.as_ref().map(|s| s.correo.clone()).unwrap_or_default());
                fijar(&|e| {
                    e.conectado = con;
                    e.correo = correo.clone();
                });
            }
            loop {
                let pedido = match rx.recv_timeout(Duration::from_secs(3)) {
                    Ok(p) => Some(p),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                // Configurar pudo conectar o desconectar la cuenta.
                let m = modificado();
                if m != mtime {
                    mtime = m;
                    sesion = leer_sesion();
                    let (con, correo) = (sesion.is_some(), sesion.as_ref().map(|s| s.correo.clone()).unwrap_or_default());
                    fijar(&|e| {
                        e.conectado = con;
                        e.correo = correo.clone();
                        if !con {
                            e.eventos.clear();
                            e.mes = None;
                        }
                    });
                    ultima = Instant::now() - Duration::from_secs(3600);
                }
                let mut recargar = ultima.elapsed() > Duration::from_secs(300);
                match pedido {
                    Some(Pedido::Mes(a, mm)) => {
                        recargar |= mes != Some((a, mm));
                        mes = Some((a, mm));
                    }
                    Some(Pedido::Login(id, secreto)) => {
                        fijar(&|e| {
                            e.cargando = true;
                            e.error = None;
                        });
                        match login(&id, &secreto) {
                            Ok(s) => {
                                guardar_sesion(&s);
                                mtime = modificado();
                                let correo = s.correo.clone();
                                sesion = Some(s);
                                fijar(&|e| {
                                    e.conectado = true;
                                    e.correo = correo.clone();
                                    e.recien_conectado = true;
                                });
                                recargar = true;
                            }
                            Err(err) => fijar(&|e| e.error = Some(err.clone())),
                        }
                        fijar(&|e| e.cargando = false);
                    }
                    Some(Pedido::Crear { fecha, hora, titulo }) => {
                        if let Some(s) = sesion.as_mut() {
                            if let Err(err) = crear(s, &fecha, hora, &titulo) {
                                fijar(&|e| e.error = Some(err.clone()));
                            }
                            recargar = true;
                        }
                    }
                    Some(Pedido::Borrar(id)) => {
                        if let Some(s) = sesion.as_mut() {
                            if let Err(err) = borrar(s, &id) {
                                fijar(&|e| e.error = Some(err.clone()));
                            }
                            recargar = true;
                        }
                    }
                    None => {}
                }
                if let (true, Some(s), Some((a, mm))) = (recargar, sesion.as_mut(), mes) {
                    fijar(&|e| e.cargando = true);
                    match eventos(s, a, mm) {
                        Ok(v) => fijar(&|e| {
                            e.eventos = v.clone();
                            e.mes = Some((a, mm));
                            e.error = None;
                        }),
                        Err(err) => fijar(&|e| e.error = Some(err.clone())),
                    }
                    fijar(&|e| e.cargando = false);
                    ultima = Instant::now();
                    mtime = modificado();
                }
            }
        });
        Self { estado, tx, cambio, pedido_mes: std::cell::Cell::new(None) }
    }

    /// Pide los eventos de un mes (solo si es otro que el ultimo pedido).
    pub fn ver_mes(&self, a: i32, m: i32) {
        if self.pedido_mes.get() != Some((a, m)) {
            self.pedido_mes.set(Some((a, m)));
            let _ = self.tx.send(Pedido::Mes(a, m));
        }
    }

    pub fn login(&self, id: &str, secreto: &str) {
        let _ = self.tx.send(Pedido::Login(id.trim().to_string(), secreto.trim().to_string()));
    }

    pub fn crear(&self, fecha: String, hora: Option<(u32, u32)>, titulo: String) {
        let _ = self.tx.send(Pedido::Crear { fecha, hora, titulo });
    }

    pub fn borrar(&self, id: &str) {
        if let Ok(mut e) = self.estado.lock() {
            e.eventos.retain(|x| x.id != id);
        }
        let _ = self.tx.send(Pedido::Borrar(id.to_string()));
    }

    /// true una sola vez despues de conectarse desde la barra.
    pub fn recien_conectado(&self) -> bool {
        self.estado.lock().map(|mut e| std::mem::take(&mut e.recien_conectado)).unwrap_or(false)
    }

    /// true una vez cada vez que llegan datos nuevos.
    pub fn hay_cambio(&self) -> bool {
        self.cambio.swap(false, Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------- OAuth

fn codificar(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Abre el navegador, espera la respuesta de Google en 127.0.0.1 y cambia el codigo por los tokens.
fn login(id: &str, secreto: &str) -> Result<Sesion, String> {
    if id.is_empty() || secreto.is_empty() {
        return Err("Esta versión de Vantel no trae credenciales de Google (CLIENTE_ID en google.rs).".into());
    }
    let oyente = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let puerto = oyente.local_addr().map_err(|e| e.to_string())?.port();
    let redir = format!("http://127.0.0.1:{puerto}");
    let estado = format!("{:x}", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(7));
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
        codificar(id),
        codificar(&redir),
        codificar(ALCANCES),
        estado
    );
    crate::abrir(&url, "");
    oyente.set_nonblocking(true).map_err(|e| e.to_string())?;
    let limite = Instant::now() + Duration::from_secs(180);
    let (mut con, _) = loop {
        match oyente.accept() {
            Ok(c) => break c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() > limite {
                    return Err(crate::i18n::tr("Se acabó el tiempo para iniciar sesión").into());
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let _ = con.set_nonblocking(false);
    let _ = con.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 4096];
    let n = con.read(&mut buf).unwrap_or(0);
    let pedido = String::from_utf8_lossy(&buf[..n]).to_string();
    let linea = pedido.lines().next().unwrap_or("");
    let consulta = linea.split_whitespace().nth(1).and_then(|r| r.split_once('?')).map(|(_, q)| q.to_string()).unwrap_or_default();
    let param = |k: &str| consulta.split('&').find_map(|p| p.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| decodificar(v)));
    let ok = param("code").is_some() && param("state").as_deref() == Some(estado.as_str());
    let pagina = if ok { crate::i18n::tr("Listo, Vantel ya está conectado a tu cuenta de Google. Puedes cerrar esta pestaña.") } else { crate::i18n::tr("No se pudo iniciar sesión. Vuelve a intentarlo desde Vantel.") };
    let html = format!("<html><head><meta charset=\"utf-8\"><title>Vantel</title></head><body style=\"font-family:Segoe UI;background:#101013;color:#eee;display:flex;align-items:center;justify-content:center;height:100vh\"><h2 style=\"color:#2fa866\">{pagina}</h2></body></html>");
    let _ = con.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
    let codigo = param("code").filter(|_| ok).ok_or_else(|| param("error").unwrap_or_else(|| "Google no entregó el código".into()))?;
    let r: serde_json::Value = ureq::post("https://oauth2.googleapis.com/token")
        .send_form(&[("code", codigo.as_str()), ("client_id", id), ("client_secret", secreto), ("redirect_uri", redir.as_str()), ("grant_type", "authorization_code")])
        .map_err(error_red)?
        .into_json()
        .map_err(|e| e.to_string())?;
    let mut s = Sesion {
        cliente_id: id.into(),
        cliente_secreto: secreto.into(),
        refresh: r["refresh_token"].as_str().unwrap_or_default().into(),
        access: r["access_token"].as_str().unwrap_or_default().into(),
        expira: segundos() + r["expires_in"].as_u64().unwrap_or(3600),
        correo: String::new(),
    };
    if s.refresh.is_empty() {
        return Err(crate::i18n::tr("Google no entregó la sesión. Vuelve a intentarlo.").into());
    }
    if let Ok(u) = ureq::get("https://openidconnect.googleapis.com/v1/userinfo").set("Authorization", &format!("Bearer {}", s.access)).call() {
        if let Ok(v) = u.into_json::<serde_json::Value>() {
            s.correo = v["email"].as_str().unwrap_or_default().into();
        }
    }
    Ok(s)
}

fn error_red(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(c, r) => {
            let cuerpo = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<serde_json::Value>(&cuerpo).ok().and_then(|v| v["error"]["message"].as_str().or(v["error_description"].as_str()).map(String::from)).unwrap_or(cuerpo);
            format!("Google respondió {c}: {}", crate::portapapeles::vista(&msg, 120))
        }
        ureq::Error::Transport(t) => format!("Sin conexión: {t}"),
    }
}

/// Token de acceso vigente (lo renueva si vencio).
fn token(s: &mut Sesion) -> Result<String, String> {
    if s.refresh.is_empty() {
        return Err(crate::i18n::tr("Conecta tu Google desde el calendario del reloj.").into());
    }
    if s.expira > segundos() + 60 && !s.access.is_empty() {
        return Ok(s.access.clone());
    }
    let r: serde_json::Value = ureq::post("https://oauth2.googleapis.com/token")
        .send_form(&[("client_id", s.cliente_id.as_str()), ("client_secret", s.cliente_secreto.as_str()), ("refresh_token", s.refresh.as_str()), ("grant_type", "refresh_token")])
        .map_err(error_red)?
        .into_json()
        .map_err(|e| e.to_string())?;
    s.access = r["access_token"].as_str().unwrap_or_default().into();
    s.expira = segundos() + r["expires_in"].as_u64().unwrap_or(3600);
    guardar_sesion(s);
    Ok(s.access.clone())
}

// ---------------------------------------------------------------- Calendar

const API: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";

/// Diferencia de la hora local con UTC, como "-03:00".
fn desfase() -> String {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let min = |t: &windows::Win32::Foundation::SYSTEMTIME| t.wHour as i32 * 60 + t.wMinute as i32;
    let mut d = min(&l) - min(&u);
    if l.wDay != u.wDay {
        // Cruzo la medianoche: el dia local es el siguiente o el anterior.
        d += if (l.wDay > u.wDay && !(u.wDay == 1 && l.wDay > 27)) || (l.wDay == 1 && u.wDay > 27) { 1440 } else { -1440 };
    }
    let d = ((d as f32 / 15.0).round() * 15.0) as i32;
    format!("{}{:02}:{:02}", if d < 0 { '-' } else { '+' }, d.abs() / 60, d.abs() % 60)
}

fn eventos(s: &mut Sesion, a: i32, m: i32) -> Result<Vec<Evento>, String> {
    let t = token(s)?;
    let (sa, sm) = if m == 12 { (a + 1, 1) } else { (a, m + 1) };
    let z = desfase();
    let desde = format!("{a}-{m:02}-01T00:00:00{z}");
    let hasta = format!("{sa}-{sm:02}-01T00:00:00{z}");
    let url = format!("{API}?timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=250", codificar(&desde), codificar(&hasta));
    let v: serde_json::Value = ureq::get(&url).set("Authorization", &format!("Bearer {t}")).call().map_err(error_red)?.into_json().map_err(|e| e.to_string())?;
    let mut res = Vec::new();
    for it in v["items"].as_array().cloned().unwrap_or_default() {
        if it["status"].as_str() == Some("cancelled") {
            continue;
        }
        let (fecha, hora) = if let Some(dt) = it["start"]["dateTime"].as_str() {
            (dt.get(..10).unwrap_or_default().to_string(), dt.get(11..16).map(String::from))
        } else {
            (it["start"]["date"].as_str().unwrap_or_default().to_string(), None)
        };
        res.push(Evento {
            id: it["id"].as_str().unwrap_or_default().into(),
            titulo: it["summary"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(crate::i18n::tr("(Sin título)")).into(),
            fecha,
            hora,
        });
    }
    Ok(res)
}

fn crear(s: &mut Sesion, fecha: &str, hora: Option<(u32, u32)>, titulo: &str) -> Result<(), String> {
    let t = token(s)?;
    let cuerpo = match hora {
        Some((h, m)) => {
            let z = desfase();
            let fin = h * 60 + m + 60;
            // Si termina despues de medianoche, se corta a las 23:59 del mismo dia.
            let (fh, fm) = if fin >= 1440 { (23, 59) } else { (fin / 60, fin % 60) };
            serde_json::json!({
                "summary": titulo,
                "start": { "dateTime": format!("{fecha}T{h:02}:{m:02}:00{z}") },
                "end": { "dateTime": format!("{fecha}T{fh:02}:{fm:02}:00{z}") },
            })
        }
        None => {
            let sig = dia_siguiente(fecha);
            serde_json::json!({ "summary": titulo, "start": { "date": fecha }, "end": { "date": sig } })
        }
    };
    ureq::post(API).set("Authorization", &format!("Bearer {t}")).send_json(cuerpo).map_err(error_red)?;
    Ok(())
}

fn borrar(s: &mut Sesion, id: &str) -> Result<(), String> {
    let t = token(s)?;
    ureq::delete(&format!("{API}/{}", codificar(id))).set("Authorization", &format!("Bearer {t}")).call().map_err(error_red)?;
    Ok(())
}

fn dia_siguiente(f: &str) -> String {
    let mut p = f.split('-').filter_map(|x| x.parse::<i32>().ok());
    let (Some(a), Some(m), Some(d)) = (p.next(), p.next(), p.next()) else { return f.to_string() };
    let dm = match m {
        2 if (a % 4 == 0 && a % 100 != 0) || a % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let (a, m, d) = if d < dm { (a, m, d + 1) } else if m < 12 { (a, m + 1, 1) } else { (a + 1, 1, 1) };
    format!("{a}-{m:02}-{d:02}")
}

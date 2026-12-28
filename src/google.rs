//! Cuenta de Google y Google Calendar (leer, crear y borrar eventos).
//! Inicio de sesion OAuth de app de escritorio: se abre el navegador y Google vuelve a 127.0.0.1.
//! La sesion se guarda en %APPDATA%\Vantel\google.json. La red va en un hilo aparte para no trabar la barra.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

const ALCANCES: &str = "openid email https://www.googleapis.com/auth/calendar.events.owned";

#[derive(Clone, Debug, Default)]
pub struct Evento {
    pub id: String,
    pub titulo: String,
    /// "aaaa-mm-dd"
    pub fecha: String,
    /// "hh:mm"; None si es de todo el dia.
    pub hora: Option<String>,
    /// Dia en que termina (en los de todo el dia, el ultimo dia incluido).
    pub fin_fecha: String,
    pub fin_hora: Option<String>,
    pub lugar: String,
    pub descripcion: String,
    /// Enlace a la videollamada, si el evento trae una.
    pub sala: String,
    /// Se puede modificar: el calendario es tuyo y el evento lo organizas tu (o te dejan editarlo).
    pub editable: bool,
    /// Version del evento en Google, para no pisar cambios hechos en otra parte.
    pub etag: String,
}

/// Evento que se esta creando o editando en el panel del reloj.
#[derive(Clone, Debug, PartialEq)]
pub struct Borrador {
    /// None = evento nuevo.
    pub id: Option<String>,
    pub etag: String,
    pub titulo: String,
    pub lugar: String,
    pub descripcion: String,
    /// (año, mes, dia) de inicio.
    pub fecha: (i32, i32, i32),
    /// Dias extra que dura (se conserva al editar un evento de varios dias).
    pub dias_extra: u32,
    pub todo_dia: bool,
    pub inicio: (u32, u32),
    pub fin: (u32, u32),
    pub editable: bool,
    /// Numero de guardado que se espera (mientras Google responde).
    pub esperando: Option<u32>,
    /// Problema detectado antes de enviar (titulo vacio, horas al reves).
    pub aviso: Option<String>,
}

impl Borrador {
    pub fn nuevo(fecha: (i32, i32, i32)) -> Self {
        Self { id: None, etag: String::new(), titulo: String::new(), lugar: String::new(), descripcion: String::new(), fecha, dias_extra: 0, todo_dia: false, inicio: (9, 0), fin: (10, 0), editable: true, esperando: None, aviso: None }
    }

    /// Pone cuando empieza y termina (segundos desde 1970). Sin final: todo el dia.
    pub fn poner_horario(&mut self, desde: i64, hasta: i64) {
        let l = crate::mail::hora_local;
        let (a, b) = (l(desde), l(hasta.max(desde)));
        self.fecha = (a.0, a.1 as i32, a.2 as i32);
        self.inicio = (a.3, a.4);
        self.todo_dia = hasta <= 0;
        if !self.todo_dia {
            self.fin = (b.3, b.4);
            self.dias_extra = ((hasta - desde) / 86_400).clamp(0, 60) as u32 + ((b.3, b.4) < (a.3, a.4)) as u32;
        }
    }

    pub fn desde(e: &Evento) -> Self {
        let hm = |h: &Option<String>, def: (u32, u32)| h.as_deref().and_then(|t| Some((t.get(..2)?.parse().ok()?, t.get(3..5)?.parse().ok()?))).unwrap_or(def);
        let fecha = partes(&e.fecha).unwrap_or((2000, 1, 1));
        let inicio = hm(&e.hora, (9, 0));
        let fin = hm(&e.fin_hora, ((inicio.0 + 1).min(23), inicio.1));
        Self {
            id: Some(e.id.clone()),
            etag: e.etag.clone(),
            titulo: e.titulo.clone(),
            lugar: e.lugar.clone(),
            descripcion: e.descripcion.clone(),
            fecha,
            dias_extra: dias_entre(&e.fecha, &e.fin_fecha),
            todo_dia: e.hora.is_none(),
            inicio,
            fin,
            editable: e.editable,
            esperando: None,
            aviso: None,
        }
    }

    /// Revisa lo que se puede revisar sin preguntar a Google.
    pub fn validar(&self) -> Result<(), &'static str> {
        if self.titulo.trim().is_empty() {
            return Err(crate::i18n::tr("Ponle un nombre al evento."));
        }
        if !self.todo_dia && self.dias_extra == 0 && self.fin.0 * 60 + self.fin.1 <= self.inicio.0 * 60 + self.inicio.1 {
            return Err(crate::i18n::tr("La hora de término debe ser después de la de inicio."));
        }
        Ok(())
    }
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
    /// Hay un guardado (crear, editar o borrar) esperando respuesta de Google.
    pub guardando: bool,
    /// Sube con cada guardado que salio bien.
    pub guardados: u32,
    /// Sube con cada guardado que fallo.
    pub fallidos: u32,
    /// Que fallo en el ultimo guardado (None si salio bien).
    pub ultimo_fallo: Option<Fallo>,
    /// Se acaba de conectar desde la barra: hay que mostrar el calendario.
    pub recien_conectado: bool,
}

enum Pedido {
    Mes(i32, i32),
    Guardar(Borrador),
    Borrar(String),
    Login(String, String),
    /// Se acaba de abrir el calendario: traer lo que cambio en la web.
    Refrescar,
}

/// Cada cuanto se consulta Google: seguido si el calendario esta a la vista, si no de vez en cuando.
fn cada(ahora: u64, mirado: u64) -> Duration {
    Duration::from_secs(if ahora.saturating_sub(mirado) <= 5 { 10 } else { 300 })
}

pub struct Google {
    pub estado: Arc<Mutex<Estado>>,
    tx: Sender<Pedido>,
    /// Hay datos nuevos para repintar.
    cambio: Arc<AtomicBool>,
    pedido_mes: std::cell::Cell<Option<(i32, i32)>>,
    /// Ultima vez (segundos desde 1970) que el calendario estuvo a la vista.
    mirado: Arc<AtomicU64>,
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

/// Como queda en el disco: la sesion entera cifrada con la cuenta de Windows (DPAPI). Copiada a otro
/// equipo o a otra cuenta no se puede abrir.
#[derive(Serialize, Deserialize)]
struct Sobre {
    cifrado: String,
}

fn cerrar(s: &Sesion) -> Option<String> {
    use base64::Engine;
    let c = crate::mail::oauth::dpapi(&serde_json::to_vec(s).ok()?, true)?;
    serde_json::to_string(&Sobre { cifrado: base64::engine::general_purpose::STANDARD.encode(c) }).ok()
}

/// La sesion y si estaba sin cifrar (las de antes de la 2.10).
fn abrir(t: &str) -> Option<(Sesion, bool)> {
    use base64::Engine;
    if let Ok(x) = serde_json::from_str::<Sobre>(t) {
        let c = base64::engine::general_purpose::STANDARD.decode(x.cifrado).ok()?;
        return serde_json::from_slice(&crate::mail::oauth::dpapi(&c, false)?).ok().map(|s| (s, false));
    }
    serde_json::from_str(t).ok().map(|s| (s, true))
}

fn leer_sesion() -> Option<Sesion> {
    let (s, sin_cifrar) = abrir(&std::fs::read_to_string(ruta()).ok()?)?;
    if s.refresh.is_empty() {
        return None;
    }
    if sin_cifrar {
        guardar_sesion(&s);
    }
    Some(s)
}

fn guardar_sesion(s: &Sesion) {
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    // Si Windows no puede cifrar no se guarda: mejor pedir la cuenta otra vez que dejarla a la vista.
    match cerrar(s).map(|t| crate::config::escribir_entero(&ruta(), t.as_bytes())) {
        Some(Ok(())) => {}
        _ => crate::config::log("Google: no se pudo guardar la sesion cifrada"),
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
        let mirado = Arc::new(AtomicU64::new(0));
        let (e2, c2, m2) = (estado.clone(), cambio.clone(), mirado.clone());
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
            // Cierra un guardado: avisa el resultado y, si la sesion ya no sirve, la olvida.
            let terminar = |sesion: &mut Option<Sesion>, mtime: &mut Option<SystemTime>, r: Result<(), Fallo>, id: Option<&str>| {
                if r == Err(Fallo::Sesion) {
                    *sesion = None;
                    desconectar();
                    *mtime = modificado();
                }
                let id = id.map(String::from);
                fijar(&|e| {
                    e.guardando = false;
                    match &r {
                        Ok(()) => {
                            e.guardados += 1;
                            e.error = None;
                            e.ultimo_fallo = None;
                        }
                        Err(f) => {
                            e.fallidos += 1;
                            e.ultimo_fallo = Some(f.clone());
                            e.error = Some(f.mensaje());
                            match f {
                                Fallo::NoExiste => {
                                    if let Some(id) = &id {
                                        e.eventos.retain(|x| &x.id != id);
                                    }
                                }
                                Fallo::Sesion => {
                                    e.conectado = false;
                                    e.eventos.clear();
                                    e.mes = None;
                                }
                                _ => {}
                            }
                        }
                    }
                });
            };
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
                let mut recargar = ultima.elapsed() > cada(segundos(), m2.load(Ordering::Relaxed));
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
                    Some(Pedido::Guardar(b)) => {
                        let r = match sesion.as_mut() {
                            Some(s) => guardar(s, &b),
                            None => Err(Fallo::Sesion),
                        };
                        terminar(&mut sesion, &mut mtime, r, b.id.as_deref());
                        recargar = true;
                    }
                    Some(Pedido::Borrar(id)) => {
                        let r = match sesion.as_mut() {
                            Some(s) => borrar(s, &id),
                            None => Err(Fallo::Sesion),
                        };
                        // Si ya no existia, el resultado es el mismo que se buscaba.
                        let r = if r == Err(Fallo::NoExiste) { Ok(()) } else { r };
                        terminar(&mut sesion, &mut mtime, r, Some(id.as_str()));
                        recargar = true;
                    }
                    Some(Pedido::Refrescar) => recargar |= ultima.elapsed() > Duration::from_secs(2),
                    None => {}
                }
                if let (true, true, Some((a, mm))) = (recargar, sesion.is_some(), mes) {
                    // Al refrescar un mes que ya se ve, los "…" no parpadean.
                    fijar(&|e| e.cargando = e.mes != Some((a, mm)));
                    let r = match sesion.as_mut() {
                        Some(s) => eventos(s, a, mm),
                        None => Err(Fallo::Sesion),
                    };
                    match r {
                        Ok(v) => fijar(&|e| {
                            e.eventos = v.clone();
                            e.mes = Some((a, mm));
                            if !e.guardando {
                                e.error = None;
                            }
                        }),
                        Err(Fallo::Sesion) => {
                            terminar(&mut sesion, &mut mtime, Err(Fallo::Sesion), None);
                        }
                        Err(f) => fijar(&|e| e.error = Some(f.mensaje())),
                    }
                    fijar(&|e| e.cargando = false);
                    ultima = Instant::now();
                    mtime = modificado();
                }
            }
        });
        Self { estado, tx, cambio, pedido_mes: std::cell::Cell::new(None), mirado }
    }

    /// Avisa que el calendario esta a la vista (se llama cada segundo mientras siga abierto).
    pub fn mirar(&self) {
        let ahora = segundos();
        let antes = self.mirado.swap(ahora, Ordering::Relaxed);
        if ahora.saturating_sub(antes) > 5 {
            let _ = self.tx.send(Pedido::Refrescar);
        }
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

    /// Crea o modifica un evento. Devuelve el numero de guardado que hay que esperar.
    pub fn guardar(&self, b: Borrador) -> u32 {
        let n = self.marcar_guardando();
        let _ = self.tx.send(Pedido::Guardar(b));
        n
    }

    /// Borra un evento. Devuelve el numero de guardado que hay que esperar.
    pub fn borrar(&self, id: &str) -> u32 {
        let n = self.marcar_guardando();
        let _ = self.tx.send(Pedido::Borrar(id.to_string()));
        n
    }

    fn marcar_guardando(&self) -> u32 {
        self.cambio.store(true, Ordering::Relaxed);
        self.estado
            .lock()
            .map(|mut e| {
                e.guardando = true;
                e.error = None;
                e.guardados + e.fallidos
            })
            .unwrap_or(0)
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
        return Err(crate::i18n::tr("Esta versión de Vantel no trae credenciales de Google.").into());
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
    let codigo = param("code").filter(|_| ok).ok_or_else(|| param("error").unwrap_or_else(|| crate::i18n::tr("Google no entregó el código").into()))?;
    let r: serde_json::Value = agente().post("https://oauth2.googleapis.com/token")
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
    if let Ok(u) = agente().get("https://openidconnect.googleapis.com/v1/userinfo").set("Authorization", &format!("Bearer {}", s.access)).call() {
        if let Ok(v) = u.into_json::<serde_json::Value>() {
            s.correo = v["email"].as_str().unwrap_or_default().into();
        }
    }
    Ok(s)
}

fn error_red(e: ureq::Error) -> String {
    clasificar(e).mensaje()
}

/// Lo que puede salir mal al hablar con Google, para explicarlo claro.
#[derive(Clone, Debug, PartialEq)]
pub enum Fallo {
    SinConexion,
    /// La sesion vencio o la revocaron: hay que volver a conectar.
    Sesion,
    /// El evento ya no existe (lo borraron en otra parte).
    NoExiste,
    /// Sin permiso para modificarlo.
    SinPermiso,
    /// Alguien lo cambio en otra parte mientras se editaba.
    Cambiado,
    Otro(String),
}

impl Fallo {
    pub fn mensaje(&self) -> String {
        match self {
            Fallo::SinConexion => crate::i18n::tr("Sin conexión a internet. No se guardó nada; inténtalo de nuevo cuando vuelva la red.").into(),
            Fallo::Sesion => crate::i18n::tr("Tu sesión de Google venció o fue revocada. Vuelve a conectar tu cuenta.").into(),
            Fallo::NoExiste => crate::i18n::tr("Este evento ya no existe: lo borraron en otra parte.").into(),
            Fallo::SinPermiso => crate::i18n::tr("No tienes permiso para modificar este evento.").into(),
            Fallo::Cambiado => crate::i18n::tr("El evento cambió en otra parte. Se cargó la versión nueva: revísala y guarda otra vez.").into(),
            Fallo::Otro(m) => crate::i18n::fmt("Google no pudo hacerlo: {}", &[&crate::portapapeles::vista(m, 120)]),
        }
    }
}

fn clasificar(e: ureq::Error) -> Fallo {
    match e {
        ureq::Error::Status(c, r) => {
            let cuerpo = r.into_string().unwrap_or_default();
            let v = serde_json::from_str::<serde_json::Value>(&cuerpo).ok();
            let codigo = v.as_ref().and_then(|v| v["error"].as_str().map(String::from)).unwrap_or_default();
            let msg = v.as_ref().and_then(|v| v["error"]["message"].as_str().or(v["error_description"].as_str()).map(String::from)).unwrap_or(cuerpo);
            match c {
                // invalid_grant: el refresh ya no sirve (revocado o vencido).
                400 if codigo == "invalid_grant" => Fallo::Sesion,
                401 => Fallo::Sesion,
                403 => Fallo::SinPermiso,
                404 | 410 => Fallo::NoExiste,
                412 => Fallo::Cambiado,
                _ => Fallo::Otro(format!("{c} {msg}")),
            }
        }
        ureq::Error::Transport(_) => Fallo::SinConexion,
    }
}

/// Cliente con tiempo maximo: sin red, nada queda esperando para siempre.
fn agente() -> &'static ureq::Agent {
    static A: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    A.get_or_init(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build())
}

/// Hace un pedido con el token; si Google lo rechaza por token vencido, lo renueva y reintenta una vez.
fn con_token<T>(s: &mut Sesion, pedido: impl Fn(&str) -> Result<T, ureq::Error>) -> Result<T, Fallo> {
    let t = token(s)?;
    match pedido(&t) {
        Err(ureq::Error::Status(401, _)) => {
            s.expira = 0;
            let t = token(s)?;
            pedido(&t).map_err(clasificar)
        }
        r => r.map_err(clasificar),
    }
}

/// Token de acceso vigente (lo renueva si vencio).
fn token(s: &mut Sesion) -> Result<String, Fallo> {
    if s.refresh.is_empty() {
        return Err(Fallo::Sesion);
    }
    if s.expira > segundos() + 60 && !s.access.is_empty() {
        return Ok(s.access.clone());
    }
    let r: serde_json::Value = agente()
        .post("https://oauth2.googleapis.com/token")
        .send_form(&[("client_id", s.cliente_id.as_str()), ("client_secret", s.cliente_secreto.as_str()), ("refresh_token", s.refresh.as_str()), ("grant_type", "refresh_token")])
        .map_err(clasificar)?
        .into_json()
        .map_err(|e| Fallo::Otro(e.to_string()))?;
    s.access = r["access_token"].as_str().unwrap_or_default().into();
    if s.access.is_empty() {
        return Err(Fallo::Sesion);
    }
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

fn eventos(s: &mut Sesion, a: i32, m: i32) -> Result<Vec<Evento>, Fallo> {
    let (sa, sm) = if m == 12 { (a + 1, 1) } else { (a, m + 1) };
    let z = desfase();
    let desde = format!("{a}-{m:02}-01T00:00:00{z}");
    let hasta = format!("{sa}-{sm:02}-01T00:00:00{z}");
    let url = format!("{API}?timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=250", codificar(&desde), codificar(&hasta));
    let v: serde_json::Value = con_token(s, |t| agente().get(&url).set("Authorization", &format!("Bearer {t}")).call())?.into_json().map_err(|e| Fallo::Otro(e.to_string()))?;
    // Permiso sobre el calendario: solo dueño o editor pueden modificar.
    let escribe = matches!(v["accessRole"].as_str(), Some("owner") | Some("writer"));
    let mut res = Vec::new();
    for it in v["items"].as_array().cloned().unwrap_or_default() {
        if it["status"].as_str() == Some("cancelled") {
            continue;
        }
        let lado = |k: &str| -> (String, Option<String>) {
            if let Some(dt) = it[k]["dateTime"].as_str() {
                (dt.get(..10).unwrap_or_default().to_string(), dt.get(11..16).map(String::from))
            } else {
                (it[k]["date"].as_str().unwrap_or_default().to_string(), None)
            }
        };
        let (fecha, hora) = lado("start");
        let (mut fin_fecha, fin_hora) = lado("end");
        // En Google el fin de un evento de todo el dia es el dia siguiente (excluido).
        if fin_hora.is_none() && hora.is_none() && fin_fecha > fecha {
            fin_fecha = dia_anterior(&fin_fecha);
        }
        if fin_fecha.is_empty() {
            fin_fecha = fecha.clone();
        }
        let organiza = it["organizer"]["self"].as_bool().unwrap_or(false);
        let invitado_edita = it["guestsCanModify"].as_bool().unwrap_or(false);
        let tipo_normal = matches!(it["eventType"].as_str(), None | Some("default"));
        let bloqueado = it["locked"].as_bool().unwrap_or(false);
        res.push(Evento {
            id: it["id"].as_str().unwrap_or_default().into(),
            titulo: it["summary"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(crate::i18n::tr("(Sin título)")).into(),
            fecha,
            hora,
            fin_fecha,
            fin_hora,
            lugar: it["location"].as_str().unwrap_or_default().into(),
            descripcion: it["description"].as_str().unwrap_or_default().into(),
            sala: it["hangoutLink"].as_str().or_else(|| it["conferenceData"]["entryPoints"].as_array()?.iter().find(|p| p["entryPointType"] == "video")?["uri"].as_str()).filter(|u| u.starts_with("https://")).unwrap_or_default().into(),
            editable: escribe && (organiza || invitado_edita) && tipo_normal && !bloqueado,
            etag: it["etag"].as_str().unwrap_or_default().into(),
        });
    }
    Ok(res)
}

/// Cuerpo JSON de un evento a partir del borrador.
fn cuerpo(b: &Borrador) -> serde_json::Value {
    let (a, m, d) = b.fecha;
    let fecha = format!("{a}-{m:02}-{d:02}");
    let (start, end) = if b.todo_dia {
        // Google pide el dia siguiente al ultimo como fin.
        let fin = sumar_dias(&fecha, b.dias_extra + 1);
        (serde_json::json!({ "date": fecha, "dateTime": null }), serde_json::json!({ "date": fin, "dateTime": null }))
    } else {
        let z = desfase();
        let fin_fecha = sumar_dias(&fecha, b.dias_extra);
        let ((h, mi), (fh, fm)) = (b.inicio, b.fin);
        (
            serde_json::json!({ "dateTime": format!("{fecha}T{h:02}:{mi:02}:00{z}"), "date": null }),
            serde_json::json!({ "dateTime": format!("{fin_fecha}T{fh:02}:{fm:02}:00{z}"), "date": null }),
        )
    };
    serde_json::json!({
        "summary": b.titulo.trim(),
        "location": b.lugar.trim(),
        "description": b.descripcion.trim(),
        "start": start,
        "end": end,
    })
}

fn guardar(s: &mut Sesion, b: &Borrador) -> Result<(), Fallo> {
    if !b.editable {
        return Err(Fallo::SinPermiso);
    }
    let c = cuerpo(b);
    match &b.id {
        None => con_token(s, |t| agente().post(API).set("Authorization", &format!("Bearer {t}")).send_json(c.clone())).map(|_| ()),
        Some(id) => {
            let url = format!("{API}/{}", codificar(id));
            con_token(s, |t| {
                let mut r = agente().request("PATCH", &url).set("Authorization", &format!("Bearer {t}"));
                // Si alguien lo cambio en otra parte, Google responde 412 en vez de pisarlo.
                if !b.etag.is_empty() {
                    r = r.set("If-Match", &b.etag);
                }
                r.send_json(c.clone())
            })
            .map(|_| ())
        }
    }
}

fn borrar(s: &mut Sesion, id: &str) -> Result<(), Fallo> {
    let url = format!("{API}/{}", codificar(id));
    con_token(s, |t| agente().delete(&url).set("Authorization", &format!("Bearer {t}")).call()).map(|_| ())
}

fn partes(f: &str) -> Option<(i32, i32, i32)> {
    let mut p = f.split('-').filter_map(|x| x.parse::<i32>().ok());
    Some((p.next()?, p.next()?, p.next()?))
}

fn sumar_dias(f: &str, n: u32) -> String {
    let mut f = f.to_string();
    for _ in 0..n.min(366) {
        f = dia_siguiente(&f);
    }
    f
}

/// Dias entre dos fechas "aaaa-mm-dd" (0 si la segunda no es posterior).
fn dias_entre(a: &str, b: &str) -> u32 {
    let mut f = a.to_string();
    for n in 0..366 {
        if f.as_str() >= b {
            return n;
        }
        f = dia_siguiente(&f);
    }
    0
}

fn dia_anterior(f: &str) -> String {
    let Some((a, m, d)) = partes(f) else { return f.to_string() };
    if d > 1 {
        return format!("{a}-{m:02}-{:02}", d - 1);
    }
    let (a, m) = if m > 1 { (a, m - 1) } else { (a - 1, 12) };
    format!("{a}-{m:02}-{:02}", dias_mes(a, m))
}

fn dias_mes(a: i32, m: i32) -> i32 {
    match m {
        2 if (a % 4 == 0 && a % 100 != 0) || a % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Mueve una fecha n dias (para el selector de fecha del editor).
pub fn mover_fecha((a, m, d): (i32, i32, i32), n: i32) -> (i32, i32, i32) {
    let (mut a, mut m, mut d) = (a, m, d + n);
    while d < 1 {
        m -= 1;
        if m < 1 {
            m = 12;
            a -= 1;
        }
        d += dias_mes(a, m);
    }
    while d > dias_mes(a, m) {
        d -= dias_mes(a, m);
        m += 1;
        if m > 12 {
            m = 1;
            a += 1;
        }
    }
    (a, m, d)
}

fn dia_siguiente(f: &str) -> String {
    let mut p = f.split('-').filter_map(|x| x.parse::<i32>().ok());
    let (Some(a), Some(m), Some(d)) = (p.next(), p.next(), p.next()) else { return f.to_string() };
    let dm = dias_mes(a, m);
    let (a, m, d) = if d < dm { (a, m, d + 1) } else if m < 12 { (a, m + 1, 1) } else { (a + 1, 1, 1) };
    format!("{a}-{m:02}-{d:02}")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// En el disco no se ve ni el correo ni los permisos, y las sesiones de antes se siguen leyendo.
    #[test]
    fn sesion_cifrada() {
        let s = Sesion { refresh: "1//refresco".into(), access: "ya29.acceso".into(), correo: "ana@x.cl".into(), expira: 9, ..Default::default() };
        let t = cerrar(&s).unwrap();
        assert!(!["1//refresco", "ya29", "ana@"].iter().any(|x| t.contains(x)), "{t}");
        let (leida, vieja) = abrir(&t).unwrap();
        assert!(!vieja && leida.refresh == s.refresh && leida.access == s.access && leida.correo == s.correo && leida.expira == 9);
        let (leida, vieja) = abrir(&serde_json::to_string_pretty(&s).unwrap()).unwrap();
        assert!(vieja && leida.refresh == s.refresh);
        assert!(abrir("{\"cifrado\":\"AAAA\"}").is_none() && abrir("nada").is_none());
    }

    #[test]
    fn ritmo() {
        assert_eq!(cada(1000, 999), Duration::from_secs(10));
        assert_eq!(cada(1000, 900), Duration::from_secs(300));
        assert_eq!(cada(1000, 0), Duration::from_secs(300));
    }

    #[test]
    fn fechas() {
        assert_eq!(dia_anterior("2026-03-01"), "2026-02-28");
        assert_eq!(dias_entre("2026-12-30", "2027-01-02"), 3);
        assert_eq!(sumar_dias("2026-12-31", 1), "2027-01-01");
        assert_eq!(mover_fecha((2026, 1, 1), -1), (2025, 12, 31));
        assert_eq!(mover_fecha((2024, 2, 28), 1), (2024, 2, 29));
    }

    #[test]
    fn validar() {
        let mut b = Borrador::nuevo((2026, 12, 9));
        assert!(b.validar().is_err());
        b.titulo = "x".into();
        assert!(b.validar().is_ok());
        b.fin = (8, 0);
        assert!(b.validar().is_err());
        b.todo_dia = true;
        assert!(b.validar().is_ok());
    }
}

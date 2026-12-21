//! OAuth 2.0 con PKCE: la contraseña se escribe en la pagina del proveedor y Vantel nunca la ve.
//!
//! DEPENDENCIAS EXTERNAS (registros gratuitos, sin servidores de Vantel):
//! - Microsoft (Outlook, Hotmail, Microsoft 365): app publica en Microsoft Entra, redireccion
//!   `http://localhost`, compilando con VANTEL_MICROSOFT_ID. Sus cuentas ya no aceptan contraseñas.
//! - Google (Gmail, Workspace): cliente «App de escritorio» PROPIO de Mail, con VANTEL_GMAIL_ID y
//!   VANTEL_GMAIL_SECRETO. No se reusa el de Google Calendar a proposito: IMAP y SMTP piden el permiso
//!   `https://mail.google.com/`, que Google clasifica como restringido y exige otra verificacion.
//!
//! Sin esos datos, cada quien puede poner los suyos; Gmail funciona ademas con contraseña de aplicacion.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use base64::Engine;
use sha2::Digest;

use super::modelo::{ahora, Conexion, Emisor, Secreto};
use super::red::Res;
use crate::i18n::{fmt, tr};

const MICROSOFT_ID: &str = match option_env!("VANTEL_MICROSOFT_ID") { Some(v) => v, None => "" };
const GMAIL_ID: &str = match option_env!("VANTEL_GMAIL_ID") { Some(v) => v, None => "" };
const GMAIL_SECRETO: &str = match option_env!("VANTEL_GMAIL_SECRETO") { Some(v) => v, None => "" };

/// Con que credenciales se presenta Vantel.
#[derive(Clone, Debug, PartialEq)]
pub struct Cliente {
    pub emisor: Emisor,
    pub id: String,
    secreto: String,
}

impl Emisor {
    pub fn nombre(self) -> &'static str {
        match self {
            Emisor::Microsoft => "Microsoft",
            Emisor::Google => "Google",
        }
    }
    fn autorizar(self) -> &'static str {
        match self {
            Emisor::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            Emisor::Google => "https://accounts.google.com/o/oauth2/v2/auth",
        }
    }
    fn canje(self) -> &'static str {
        match self {
            Emisor::Microsoft => "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            Emisor::Google => "https://oauth2.googleapis.com/token",
        }
    }
    fn alcances(self) -> &'static str {
        match self {
            Emisor::Microsoft => "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send",
            Emisor::Google => "https://mail.google.com/",
        }
    }
    /// ¿Esta version de Vantel ya trae su registro?
    pub fn incluido(self) -> bool {
        !match self {
            Emisor::Microsoft => MICROSOFT_ID,
            Emisor::Google => GMAIL_ID,
        }
        .is_empty()
    }
}

/// Las credenciales a usar: las que puso la persona o las de Vantel.
pub fn cliente(c: &Conexion) -> Option<Cliente> {
    let (id, sec) = match c.emisor {
        Emisor::Microsoft => (MICROSOFT_ID, ""),
        Emisor::Google => (GMAIL_ID, GMAIL_SECRETO),
    };
    let propio = c.cliente_id.trim();
    let (id, secreto) = if propio.is_empty() { (id, sec) } else { (propio, c.cliente_secreto.trim()) };
    (!id.is_empty()).then(|| Cliente { emisor: c.emisor, id: id.into(), secreto: secreto.into() })
}

/// Texto al azar (criptografico) para URL: `n` bytes.
pub fn azar(n: usize) -> Res<String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = vec![0u8; n];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

pub fn xoauth2(usuario: &str, acceso: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("user={usuario}\x01auth=Bearer {acceso}\x01\x01"))
}

pub fn codificar(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let (mut v, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        v.push(hex.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// Un Content-ID dentro de «cid:…»: con %40 en vez de @, pero un «+» es un «+».
pub fn decodificar_cid(s: &str) -> String {
    decodificar(&s.replace('+', "%2B"))
}

fn pedir(c: &Cliente, campos: &[(&str, &str)], antes: &Secreto) -> Res<Secreto> {
    let mut campos = campos.to_vec();
    campos.push(("client_id", &c.id));
    if !c.secreto.is_empty() {
        campos.push(("client_secret", &c.secreto));
    }
    let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).redirects(0).build().post(c.emisor.canje()).send_form(&campos);
    let v: serde_json::Value = match r {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(_, r)) => {
            let v: serde_json::Value = r.into_json().unwrap_or_default();
            return Err(if v["error"] == "invalid_grant" { tr("La sesión venció. Vuelve a conectar la cuenta.").into() } else { fmt("{} respondió: {}", &[&c.emisor.nombre(), &v["error"].as_str().unwrap_or("?")]) });
        }
        Err(_) => return Err(tr("Sin conexión a internet.").into()),
    };
    let t = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let renovar = t("refresh_token");
    Ok(Secreto { clave: String::new(), acceso: t("access_token"), renovar: if renovar.is_empty() { antes.renovar.clone() } else { renovar }, expira: ahora() + v["expires_in"].as_i64().unwrap_or(3600) })
}

pub fn renovar(c: &Cliente, s: &Secreto) -> Res<Secreto> {
    let mut v = vec![("grant_type", "refresh_token"), ("refresh_token", s.renovar.as_str())];
    if c.emisor == Emisor::Microsoft {
        v.push(("scope", c.emisor.alcances()));
    }
    pedir(c, &v, s)
}

/// La pagina de inicio de sesion que se abre en el navegador.
fn pagina(c: &Cliente, redir: &str, estado: &str, reto: &str, correo: &str) -> String {
    let extra = match c.emisor {
        Emisor::Microsoft => "&prompt=select_account",
        // Sin esto Google no entrega la credencial de renovacion la segunda vez.
        Emisor::Google => "&access_type=offline&prompt=consent",
    };
    format!("{}?client_id={}&response_type=code&redirect_uri={}&scope={}&state={estado}&code_challenge={reto}&code_challenge_method=S256{extra}&login_hint={}", c.emisor.autorizar(), codificar(&c.id), codificar(redir), codificar(c.emisor.alcances()), codificar(correo))
}

/// Abre el navegador y espera la respuesta en este equipo.
pub fn iniciar(c: &Cliente, correo: &str) -> Res<Secreto> {
    let oyente = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let puerto = oyente.local_addr().map_err(|e| e.to_string())?.port();
    // Microsoft solo acepta «localhost» con cualquier puerto; Google recomienda la direccion.
    let redir = match c.emisor {
        Emisor::Microsoft => format!("http://localhost:{puerto}"),
        Emisor::Google => format!("http://127.0.0.1:{puerto}"),
    };
    let (estado, verif) = (azar(24)?, azar(48)?);
    let reto = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verif.as_bytes()));
    crate::abrir(&pagina(c, &redir, &estado, &reto, correo), "");
    oyente.set_nonblocking(true).map_err(|e| e.to_string())?;
    let hasta = Instant::now() + Duration::from_secs(240);
    while Instant::now() < hasta {
        let Ok((mut s, _)) = oyente.accept() else {
            std::thread::sleep(Duration::from_millis(150));
            continue;
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut b = [0u8; 8192];
        let n = s.read(&mut b).unwrap_or(0);
        let p = String::from_utf8_lossy(&b[..n]).into_owned();
        let q = p.split_whitespace().nth(1).and_then(|r| r.split_once('?')).map(|r| r.1.to_string()).unwrap_or_default();
        let dato = |k: &str| q.split('&').find_map(|x| x.split_once('=').filter(|x| x.0 == k).map(|x| decodificar(x.1)));
        // Otra pagina abierta podria llamar a este puerto: sin el estado correcto no cuenta.
        let propia = dato("state").as_deref() == Some(estado.as_str());
        let html = format!("<meta charset=\"utf-8\"><body style=\"font-family:Segoe UI;background:#101013;color:#eee;display:grid;place-items:center;height:95vh\"><h2>{}</h2>", if propia && dato("code").is_some() { tr("Listo. Puedes cerrar esta pestaña y volver a Vantel Mail.") } else { tr("No se pudo iniciar sesión. Vuelve a intentarlo desde Vantel.") });
        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
        if !propia {
            continue;
        }
        let codigo = dato("code").ok_or_else(|| tr("No se pudo iniciar sesión. Vuelve a intentarlo desde Vantel.").to_string())?;
        return pedir(c, &[("grant_type", "authorization_code"), ("code", &codigo), ("redirect_uri", &redir), ("code_verifier", &verif)], &Secreto::default());
    }
    Err(tr("Se acabó el tiempo para iniciar sesión").into())
}
/// Cifra o descifra con la sesion de Windows (DPAPI): solo esta persona, en este equipo, lo puede leer.
pub fn dpapi(datos: &[u8], cifrar: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let ent = CRYPT_INTEGER_BLOB { cbData: datos.len() as u32, pbData: datos.as_ptr() as *mut u8 };
        let mut sal = CRYPT_INTEGER_BLOB::default();
        let r = if cifrar { CryptProtectData(&ent, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sal) } else { CryptUnprotectData(&ent, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sal) };
        r.ok()?;
        let v = std::slice::from_raw_parts(sal.pbData, sal.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(sal.pbData as *mut _));
        Some(v)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_emisor_con_lo_suyo() {
        let c = Conexion { emisor: Emisor::Google, cliente_id: " mio ".into(), cliente_secreto: "s".into(), ..Default::default() };
        let g = cliente(&c).unwrap();
        assert_eq!((g.id.as_str(), g.secreto.as_str()), ("mio", "s"));
        let u = pagina(&g, "http://127.0.0.1:1", "e", "r", "ana+x@gmail.com");
        assert!(u.contains("code_challenge_method=S256") && u.contains("access_type=offline") && u.contains("ana%2Bx%40gmail.com") && !u.contains("client_secret"));
        // El permiso de Calendar y el del correo no se mezclan.
        assert!(u.contains("scope=https%3A%2F%2Fmail.google.com%2F&"));
        assert_eq!(cliente(&Conexion::default()).is_some(), Emisor::Microsoft.incluido());
    }

    #[test]
    fn piezas() {
        assert_eq!(decodificar("a%20b%2Bc+d%"), "a b+c d%");
        assert_eq!(codificar("a b/ñ"), "a%20b%2F%C3%B1");
        assert_ne!(azar(16).unwrap(), azar(16).unwrap());
        let c = dpapi(b"clave", true).unwrap();
        assert!(!c.windows(5).any(|w| w == b"clave"));
        assert_eq!(dpapi(&c, false).unwrap(), b"clave");
        assert_eq!(format!("{:?}", Secreto { clave: "x".into(), ..Default::default() }), "Secreto(…)");
    }
}

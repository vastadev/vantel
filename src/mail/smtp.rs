//! Envio de correos por SMTP (RFC 5321), siempre cifrado.

use base64::Engine;

use super::modelo::{Cifrado, Servidor};
use super::red::{Linea, Res};
use crate::i18n::{fmt, tr};

pub enum Entrada<'a> {
    Clave(&'a str, &'a str),
    OAuth(&'a str, &'a str),
}

fn leer(l: &mut Linea) -> Res<(u32, Vec<String>)> {
    let raro = || tr("El servidor respondió algo que no se entiende.").to_string();
    let mut v = Vec::new();
    loop {
        let mut b = Vec::new();
        l.leer_linea(&mut b)?;
        let t = String::from_utf8_lossy(&b).trim_end().to_string();
        let cod = t.get(..3).and_then(|c| c.parse().ok()).ok_or_else(raro)?;
        v.push(t.get(4..).unwrap_or("").to_string());
        if t.as_bytes().get(3) != Some(&b'-') {
            return Ok((cod, v));
        }
        if v.len() > 200 {
            return Err(raro());
        }
    }
}

/// Por que no salio un correo. De esto depende si se puede volver a intentar sin mandarlo dos veces.
#[derive(Clone, Debug, PartialEq)]
pub enum Fallo {
    /// No salio, y otro intento puede funcionar (sin red, servidor ocupado).
    Pasajero(String),
    /// No salio y no va a salir asi (direccion que no existe, contraseña cambiada).
    Definitivo(String),
    /// Se mando completo, pero la respuesta no llego: pudo salir.
    Incierto(String),
}

/// Como `orden`, distinguiendo lo pasajero (4xx o la red) de lo definitivo (5xx).
fn paso(l: &mut Linea, o: &str, espera: u32) -> Result<(), Fallo> {
    l.enviar(format!("{o}\r\n").as_bytes()).map_err(Fallo::Pasajero)?;
    let (c, v) = leer(l).map_err(Fallo::Pasajero)?;
    if c / 100 == espera {
        return Ok(());
    }
    let t = fmt("El servidor respondió: {}", &[&format!("{c} {}", v.join(" "))]);
    Err(if c / 100 == 5 { Fallo::Definitivo(t) } else { Fallo::Pasajero(t) })
}

fn orden(l: &mut Linea, o: &str, espera: u32) -> Res<Vec<String>> {
    l.enviar(format!("{o}\r\n").as_bytes())?;
    let (c, v) = leer(l)?;
    if c / 100 == espera { Ok(v) } else { Err(fmt("El servidor respondió: {}", &[&format!("{c} {}", v.join(" "))])) }
}

/// Una direccion que se puede poner dentro de una orden.
pub fn direccion_valida(d: &str) -> bool {
    let Some((loc, dom)) = d.rsplit_once('@') else { return false };
    !loc.is_empty() && !dom.is_empty() && !d.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';'))
}

/// Una linea que empieza con punto lleva otro: un punto solo termina el correo.
pub fn con_puntos(b: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(b.len() + 64);
    let mut antes = b'\n';
    for &c in b {
        if antes == b'\n' && c == b'.' {
            v.push(b'.');
        }
        if c == b'\n' && antes != b'\r' {
            v.push(b'\r');
        }
        v.push(c);
        antes = c;
    }
    if !v.ends_with(b"\r\n") {
        v.extend_from_slice(b"\r\n");
    }
    v
}

fn entrar(s: &Servidor, e: &Entrada) -> Res<Linea> {
    let mut l = Linea::conectar(s)?;
    let (c, v) = leer(&mut l)?;
    if c != 220 {
        return Err(fmt("El servidor no acepta conexiones: {}", &[&v.join(" ")]));
    }
    // Un nombre fijo: el del equipo no tiene por que viajar en cada correo.
    let mut cap = orden(&mut l, "EHLO [127.0.0.1]", 2)?;
    if s.cifrado == Cifrado::StartTls {
        orden(&mut l, "STARTTLS", 2)?;
        l = l.cifrar()?;
        cap = orden(&mut l, "EHLO [127.0.0.1]", 2)?;
    }
    let b64 = |t: &str| base64::engine::general_purpose::STANDARD.encode(t);
    let auth = cap.iter().map(|x| x.to_uppercase()).find(|x| x.starts_with("AUTH")).unwrap_or_default();
    let mal = |_| tr("El servidor no aceptó el usuario o la contraseña. Gmail, Yahoo e iCloud piden una contraseña de aplicación, no la de siempre.").to_string();
    match e {
        Entrada::OAuth(u, a) => {
            orden(&mut l, &format!("AUTH XOAUTH2 {}", super::oauth::xoauth2(u, a)), 2).map_err(|_| tr("La sesión venció. Vuelve a conectar la cuenta.").to_string())?;
        }
        Entrada::Clave(u, p) if auth.contains("PLAIN") || !auth.contains("LOGIN") => {
            orden(&mut l, &format!("AUTH PLAIN {}", b64(&format!("\0{u}\0{p}"))), 2).map_err(mal)?;
        }
        Entrada::Clave(u, p) => {
            orden(&mut l, "AUTH LOGIN", 3)?;
            orden(&mut l, &b64(u), 3).map_err(mal)?;
            orden(&mut l, &b64(p), 2).map_err(mal)?;
        }
    }
    Ok(l)
}

/// Entra y sale, para revisar la cuenta.
pub fn probar(s: &Servidor, e: &Entrada) -> Res<()> {
    let mut l = entrar(s, e)?;
    let _ = orden(&mut l, "QUIT", 2);
    Ok(())
}

pub fn enviar(s: &Servidor, e: &Entrada, de: &str, para: &[String], correo: &[u8]) -> Result<(), Fallo> {
    if para.is_empty() {
        return Err(Fallo::Definitivo(tr("Falta el destinatario.").into()));
    }
    if let Some(m) = para.iter().map(String::as_str).chain([de]).find(|d| !direccion_valida(d)) {
        return Err(Fallo::Definitivo(fmt("«{}» no es una dirección de correo.", &[&m])));
    }
    let mut l = entrar(s, e).map_err(|t| if super::es_de_acceso(&t) { Fallo::Definitivo(t) } else { Fallo::Pasajero(t) })?;
    paso(&mut l, &format!("MAIL FROM:<{de}>"), 2)?;
    for p in para {
        paso(&mut l, &format!("RCPT TO:<{p}>"), 2).map_err(|x| match x {
            Fallo::Definitivo(t) => Fallo::Definitivo(format!("{p}: {t}")),
            x => x,
        })?;
    }
    paso(&mut l, "DATA", 3)?;
    // Sin el punto final el servidor no lo acepta: hasta aqui, si se corta, seguro que no salio.
    l.enviar(&con_puntos(correo)).map_err(Fallo::Pasajero)?;
    l.enviar(b".\r\n").map_err(Fallo::Incierto)?;
    let (c, v) = leer(&mut l).map_err(Fallo::Incierto)?;
    if c / 100 != 2 {
        let t = fmt("El servidor respondió: {}", &[&format!("{c} {}", v.join(" "))]);
        return Err(if c / 100 == 5 { Fallo::Definitivo(t) } else { Fallo::Pasajero(t) });
    }
    let _ = orden(&mut l, "QUIT", 2);
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn puntos_y_direcciones() {
        assert_eq!(con_puntos(b"hola\r\n.fin\n..x"), b"hola\r\n..fin\r\n...x\r\n");
        assert!(direccion_valida("ana@ejemplo.cl"));
        assert!(!direccion_valida("ana@ejemplo.cl>\r\nRCPT TO:<x@y.z"));
        assert!(!direccion_valida("ana"));
    }
}

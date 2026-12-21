//! Con que servidores habla cada direccion. Primero una tabla propia con los servicios conocidos; para
//! los dominios propios se pregunta, en orden: al mismo dominio (autoconfig), a la lista publica y
//! gratuita de Thunderbird, y a quien recibe su correo (registro MX). Solo viaja el dominio, nunca la
//! direccion completa.

use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::modelo::*;

/// Como entra la gente a un servicio.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Acceso {
    Clave,
    /// Pide una contraseña creada aparte, en esta pagina.
    ClaveDeAplicacion(&'static str),
    /// Solo con la pagina del proveedor.
    Pagina,
}

pub struct Proveedor {
    pub nombre: &'static str,
    dominios: &'static [&'static str],
    imap: (&'static str, u16),
    smtp: (&'static str, u16),
    /// Con que termina el servidor que recibe el correo de los dominios propios que aloja.
    mx: &'static [&'static str],
    pub acceso: Acceso,
}

pub const PROVEEDORES: &[Proveedor] = &[
    Proveedor { nombre: "Gmail", dominios: &["gmail.com", "googlemail.com"], imap: ("imap.gmail.com", 993), smtp: ("smtp.gmail.com", 465), mx: &["google.com", "googlemail.com"], acceso: Acceso::ClaveDeAplicacion("https://myaccount.google.com/apppasswords") },
    Proveedor { nombre: "Outlook", dominios: &["outlook.*", "hotmail.*", "live.*", "msn.com", "passport.com", "windowslive.com"], imap: ("outlook.office365.com", 993), smtp: ("smtp-mail.outlook.com", 587), mx: &[], acceso: Acceso::Pagina },
    Proveedor { nombre: "Microsoft 365", dominios: &["onmicrosoft.com"], imap: ("outlook.office365.com", 993), smtp: ("smtp.office365.com", 587), mx: &["protection.outlook.com", "mx.microsoft"], acceso: Acceso::Pagina },
    Proveedor { nombre: "Yahoo", dominios: &["yahoo.*", "ymail.com", "rocketmail.com"], imap: ("imap.mail.yahoo.com", 993), smtp: ("smtp.mail.yahoo.com", 465), mx: &["yahoodns.net"], acceso: Acceso::ClaveDeAplicacion("https://login.yahoo.com/account/security") },
    Proveedor { nombre: "AOL", dominios: &["aol.com"], imap: ("imap.aol.com", 993), smtp: ("smtp.aol.com", 465), mx: &[], acceso: Acceso::ClaveDeAplicacion("https://login.aol.com/account/security") },
    Proveedor { nombre: "iCloud", dominios: &["icloud.com", "me.com", "mac.com"], imap: ("imap.mail.me.com", 993), smtp: ("smtp.mail.me.com", 587), mx: &["mail.icloud.com"], acceso: Acceso::ClaveDeAplicacion("https://account.apple.com/account/manage") },
    Proveedor { nombre: "Fastmail", dominios: &["fastmail.com", "fastmail.fm"], imap: ("imap.fastmail.com", 993), smtp: ("smtp.fastmail.com", 465), mx: &["messagingengine.com"], acceso: Acceso::ClaveDeAplicacion("https://app.fastmail.com/settings/security") },
    Proveedor { nombre: "Zoho", dominios: &["zoho.com", "zohomail.com"], imap: ("imap.zoho.com", 993), smtp: ("smtp.zoho.com", 465), mx: &["zoho.com"], acceso: Acceso::Clave },
    Proveedor { nombre: "GMX", dominios: &["gmx.com", "gmx.us"], imap: ("imap.gmx.com", 993), smtp: ("mail.gmx.com", 587), mx: &[], acceso: Acceso::Clave },
    Proveedor { nombre: "Hostinger", dominios: &[], imap: ("imap.hostinger.com", 993), smtp: ("smtp.hostinger.com", 465), mx: &["hostinger.com"], acceso: Acceso::Clave },
    Proveedor { nombre: "Titan", dominios: &[], imap: ("imap.titan.email", 993), smtp: ("smtp.titan.email", 465), mx: &["titan.email"], acceso: Acceso::Clave },
    Proveedor { nombre: "Namecheap", dominios: &[], imap: ("mail.privateemail.com", 993), smtp: ("mail.privateemail.com", 465), mx: &["privateemail.com"], acceso: Acceso::Clave },
    Proveedor { nombre: "IONOS", dominios: &[], imap: ("imap.ionos.com", 993), smtp: ("smtp.ionos.com", 465), mx: &["ionos.com", "1and1.com"], acceso: Acceso::Clave },
];

impl Proveedor {
    fn conexion(&self, correo: &str) -> Conexion {
        let cif = |p| if p == 587 { Cifrado::StartTls } else { Cifrado::Tls };
        Conexion {
            imap: Servidor { host: self.imap.0.into(), puerto: self.imap.1, cifrado: Cifrado::Tls },
            smtp: Servidor { host: self.smtp.0.into(), puerto: self.smtp.1, cifrado: cif(self.smtp.1) },
            usuario: correo.trim().into(),
            oauth: self.acceso == Acceso::Pagina,
            emisor: if self.nombre == "Gmail" { Emisor::Google } else { Emisor::Microsoft },
            ..Default::default()
        }
    }
}

fn dominio(correo: &str) -> String {
    correo.rsplit('@').next().unwrap_or("").trim().to_lowercase()
}

/// El proveedor de una conexion ya configurada, por su servidor.
pub fn de_conexion(c: &Conexion) -> Option<&'static Proveedor> {
    if c.protocolo == Protocolo::Jmap {
        return PROVEEDORES.iter().find(|p| p.nombre == "Fastmail" && c.jmap.contains("fastmail"));
    }
    PROVEEDORES.iter().find(|p| p.imap.0 == c.imap.host && (p.smtp.0 == c.smtp.host || p.nombre != "Outlook"))
}

fn conocido(d: &str) -> Option<&'static Proveedor> {
    PROVEEDORES.iter().find(|p| p.dominios.iter().any(|x| x.strip_suffix('*').map_or(d == *x || d.ends_with(&format!(".{x}")), |b| d.starts_with(b))))
}

/// Lo que se sabe sin preguntarle a nadie: se usa mientras la persona escribe.
pub fn al_tiro(correo: &str) -> Conexion {
    let d = dominio(correo);
    match conocido(&d) {
        Some(p) => p.conexion(correo),
        None => Conexion { imap: Servidor { host: format!("imap.{d}"), puerto: 993, cifrado: Cifrado::Tls }, smtp: Servidor { host: format!("smtp.{d}"), puerto: 465, cifrado: Cifrado::Tls }, usuario: correo.trim().into(), ..Default::default() },
    }
}
pub fn es_conocido(correo: &str) -> bool {
    conocido(&dominio(correo)).is_some()
}

/// Averigua los servidores de un dominio propio. Puede tardar unos segundos: va en un hilo aparte.
pub fn buscar(correo: &str) -> Option<Conexion> {
    let d = dominio(correo);
    if d.is_empty() || !d.contains('.') || !d.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-')) {
        return None;
    }
    if let Some(p) = conocido(&d) {
        return Some(p.conexion(correo));
    }
    // Todo por HTTPS: una respuesta sin cifrar la podria cambiar cualquiera en el camino.
    let pedir = |u: &str| -> Option<Conexion> {
        let r = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(4)).timeout(Duration::from_secs(7)).redirects(3).build().get(u).call().ok()?;
        let mut t = String::new();
        r.into_reader().take(200_000).read_to_string(&mut t).ok()?;
        leer_autoconfig(&t, correo)
    };
    let hospeda = mx(&d);
    let por_mx = hospeda.iter().find_map(|h| PROVEEDORES.iter().find(|p| p.mx.iter().any(|m| h == m || h.ends_with(&format!(".{m}")))));
    if let Some(p) = por_mx {
        return Some(p.conexion(correo));
    }
    pedir(&format!("https://autoconfig.{d}/mail/config-v1.1.xml"))
        .or_else(|| pedir(&format!("https://{d}/.well-known/autoconfig/mail/config-v1.1.xml")))
        .or_else(|| pedir(&format!("https://autoconfig.thunderbird.net/v1.1/{d}")))
        .or_else(|| probar_nombres(&d, correo, &hospeda))
}

/// Los nombres de costumbre, comprobando que alguien conteste.
fn probar_nombres(d: &str, correo: &str, mx: &[String]) -> Option<Conexion> {
    let responde = |h: &str, p: u16| (h, p).to_socket_addrs().ok().and_then(|mut a| a.next()).is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok());
    let nombres: Vec<String> = [format!("imap.{d}"), format!("mail.{d}")].into_iter().chain(mx.first().cloned()).chain([d.to_string()]).collect();
    let imap = nombres.iter().find(|h| responde(h, 993))?.clone();
    let salida: Vec<String> = [format!("smtp.{d}"), imap.clone()].into_iter().collect();
    let (smtp, puerto) = salida.iter().find_map(|h| [465, 587].into_iter().find(|p| responde(h, *p)).map(|p| (h.clone(), p)))?;
    Some(Conexion { imap: Servidor { host: imap, puerto: 993, cifrado: Cifrado::Tls }, smtp: Servidor { host: smtp, puerto, cifrado: if puerto == 587 { Cifrado::StartTls } else { Cifrado::Tls } }, usuario: correo.trim().into(), ..Default::default() })
}

/// El formato de autoconfig de Mozilla.
fn leer_autoconfig(t: &str, correo: &str) -> Option<Conexion> {
    let x = roxmltree::Document::parse_with_options(t, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() }).ok()?;
    let usuario = |n: &roxmltree::Node| {
        let (l, d) = correo.trim().rsplit_once('@').unwrap_or((correo, ""));
        hijo(n, "username").unwrap_or("%EMAILADDRESS%".into()).replace("%EMAILADDRESS%", correo.trim()).replace("%EMAILLOCALPART%", l).replace("%EMAILDOMAIN%", d)
    };
    let servidor = |tag: &str, tipo: &str| {
        let mut v: Vec<_> = x
            .descendants()
            .filter(|n| n.has_tag_name(tag) && n.attribute("type") == Some(tipo))
            .filter_map(|n| {
                let cifrado = match hijo(&n, "socketType")?.as_str() { "SSL" => Cifrado::Tls, "STARTTLS" => Cifrado::StartTls, _ => return None };
                let host = hijo(&n, "hostname")?.replace("%EMAILDOMAIN%", &dominio(correo));
                Some((Servidor { host, puerto: hijo(&n, "port")?.parse().ok()?, cifrado }, usuario(&n)))
            })
            .collect();
        v.sort_by_key(|s| s.0.cifrado != Cifrado::Tls);
        v.into_iter().next()
    };
    let ((imap, usuario), (smtp, _)) = (servidor("incomingServer", "imap")?, servidor("outgoingServer", "smtp")?);
    // La lista puede apuntar a un servicio que solo acepta su propia pagina.
    let p = PROVEEDORES.iter().find(|p| p.imap.0 == imap.host);
    Some(Conexion { imap, smtp, usuario, oauth: p.is_some_and(|p| p.acceso == Acceso::Pagina), emisor: if p.is_some_and(|p| p.nombre == "Gmail") { Emisor::Google } else { Emisor::Microsoft }, ..Default::default() })
}

fn hijo(n: &roxmltree::Node, k: &str) -> Option<String> {
    n.children().find(|c| c.has_tag_name(k)).and_then(|c| c.text()).map(|t| t.trim().to_string())
}

/// Quien recibe el correo de un dominio, del preferido al ultimo.
fn mx(d: &str) -> Vec<String> {
    use windows::core::HSTRING;
    use windows::Win32::NetworkManagement::Dns::{DnsFree, DnsFreeRecordList, DnsQuery_W, DNS_QUERY_STANDARD, DNS_RECORDW, DNS_TYPE_MX};
    let mut v: Vec<(u16, String)> = Vec::new();
    unsafe {
        let mut p: *mut windows::Win32::NetworkManagement::Dns::DNS_RECORDA = std::ptr::null_mut();
        if DnsQuery_W(&HSTRING::from(d), DNS_TYPE_MX, DNS_QUERY_STANDARD, None, &mut p, None).is_err() {
            return Vec::new();
        }
        let mut r = p as *const DNS_RECORDW;
        while !r.is_null() {
            if (*r).wType == DNS_TYPE_MX.0 {
                let m = (*r).Data.MX;
                if let Ok(h) = m.pNameExchange.to_string() {
                    v.push((m.wPreference, h.trim_end_matches('.').to_lowercase()));
                }
            }
            r = (*r).pNext;
        }
        DnsFree(Some(p as *const _), DnsFreeRecordList);
    }
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn conocidos() {
        for (c, n) in [("ana@gmail.com", "Gmail"), ("ana@hotmail.cl", "Outlook"), ("ana@outlook.es", "Outlook"), ("ana@yahoo.com.ar", "Yahoo"), ("a@me.com", "iCloud"), ("a@empresa.onmicrosoft.com", "Microsoft 365"), ("a@fastmail.fm", "Fastmail")] {
            assert_eq!(conocido(&dominio(c)).map(|p| p.nombre), Some(n), "{c}");
        }
        assert!(conocido("notgmail.com").is_none() && al_tiro("a@hotmail.com").oauth);
        assert_eq!(al_tiro("Ana@Ejemplo.cl").imap.host, "imap.ejemplo.cl");
        assert!(buscar("ana@x/../y").is_none() && buscar("ana").is_none());
    }

    #[test]
    fn autoconfig() {
        let x = r#"<clientConfig version="1.1"><emailProvider id="x.cl"><incomingServer type="pop3"><hostname>pop.x.cl</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
            <incomingServer type="imap"><hostname>correo.%EMAILDOMAIN%</hostname><port>143</port><socketType>plain</socketType></incomingServer>
            <incomingServer type="imap"><hostname>correo.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType><username>%EMAILLOCALPART%</username></incomingServer>
            <outgoingServer type="smtp"><hostname>sal.x.cl</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer></emailProvider></clientConfig>"#;
        let c = leer_autoconfig(x, "ana@x.cl").unwrap();
        assert_eq!((c.imap.host.as_str(), c.imap.puerto, c.usuario.as_str(), c.smtp.cifrado), ("correo.x.cl", 993, "ana", Cifrado::StartTls));
        // Sin ninguna opcion cifrada no hay configuracion.
        assert!(leer_autoconfig(&x.replace("SSL", "plain"), "ana@x.cl").is_none() && leer_autoconfig("<html>", "a@x.cl").is_none());
    }

    /// Toca internet: solo a mano. Solo viajan nombres de dominio.
    #[test]
    #[ignore]
    fn de_verdad() {
        assert_eq!(buscar("x@google.com").unwrap().imap.host, "imap.gmail.com");
        assert!(buscar("x@microsoft.com").unwrap().oauth);
        assert_eq!(buscar("x@posteo.de").unwrap().imap.puerto, 993);
    }
}

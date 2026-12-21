//! Conexion a los servidores de correo: TCP con TLS (rustls) y lectura por lineas.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use super::modelo::{Cifrado, Servidor};
use crate::i18n::{fmt, tr};

pub type Res<T> = Result<T, String>;

/// Lo mas largo que se acepta en una linea o un bloque: un servidor roto no puede llenar la memoria.
pub const MAX_LINEA: usize = 4 << 20;
pub const MAX_BLOQUE: usize = 128 << 20;

enum Flujo {
    Plano(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Flujo {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Flujo::Plano(s) => s.read(b),
            Flujo::Tls(s) => s.read(b),
        }
    }
}
impl Write for Flujo {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Flujo::Plano(s) => s.write(b),
            Flujo::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Flujo::Plano(s) => s.flush(),
            Flujo::Tls(s) => s.flush(),
        }
    }
}

pub struct Linea {
    f: BufReader<Flujo>,
    host: String,
}

fn config() -> Arc<ClientConfig> {
    static C: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    C.get_or_init(|| {
        let raices = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        // El proveedor va explicito: con dos compilados (ring y aws-lc) rustls no elige solo.
        let c = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("versiones de TLS")
            .with_root_certificates(raices)
            .with_no_client_auth();
        Arc::new(c)
    })
    .clone()
}

pub fn es_local(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub fn error_red(e: std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        TimedOut | WouldBlock => tr("El servidor no respondió a tiempo.").into(),
        ConnectionRefused => tr("El servidor rechazó la conexión. Revisa la dirección y el puerto.").into(),
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe => tr("El servidor cerró la conexión.").into(),
        InvalidData => fmt("La conexión segura falló: {}", &[&e]),
        _ => fmt("No se pudo conectar: {}", &[&e]),
    }
}

impl Linea {
    pub fn conectar(s: &Servidor) -> Res<Linea> {
        if s.cifrado == Cifrado::Ninguno && !es_local(&s.host) {
            return Err(tr("Mail no envía contraseñas sin cifrar. Elige TLS o STARTTLS.").into());
        }
        let no_esta = || fmt("No se encontró el servidor «{}».", &[&s.host]);
        let dirs: Vec<_> = (s.host.as_str(), s.puerto).to_socket_addrs().map_err(|_| no_esta())?.collect();
        let mut ultimo = no_esta();
        for d in dirs {
            match TcpStream::connect_timeout(&d, Duration::from_secs(12)) {
                Ok(t) => {
                    let _ = t.set_read_timeout(Some(Duration::from_secs(45)));
                    let _ = t.set_write_timeout(Some(Duration::from_secs(45)));
                    let _ = t.set_nodelay(true);
                    let l = Linea { f: BufReader::with_capacity(64 << 10, Flujo::Plano(t)), host: s.host.clone() };
                    return if s.cifrado == Cifrado::Tls { l.cifrar() } else { Ok(l) };
                }
                Err(e) => ultimo = error_red(e),
            }
        }
        Err(ultimo)
    }

    /// Sube a TLS. Lo que el servidor haya mandado antes sin cifrar se rechaza: pudo ponerlo otro.
    pub fn cifrar(self) -> Res<Linea> {
        if !self.f.buffer().is_empty() {
            return Err(tr("El servidor mandó datos antes de cifrar la conexión.").into());
        }
        let Flujo::Plano(mut t) = self.f.into_inner() else { return Err("TLS".into()) };
        let nombre = ServerName::try_from(self.host.clone()).map_err(|_| fmt("No se encontró el servidor «{}».", &[&self.host]))?;
        let mut c = ClientConnection::new(config(), nombre).map_err(|e| e.to_string())?;
        // Aqui se revisa el certificado: si no es valido, no se manda nada.
        while c.is_handshaking() {
            c.complete_io(&mut t).map_err(error_red)?;
        }
        Ok(Linea { f: BufReader::with_capacity(64 << 10, Flujo::Tls(Box::new(StreamOwned::new(c, t)))), host: self.host })
    }

    pub fn enviar(&mut self, b: &[u8]) -> Res<()> {
        let w = self.f.get_mut();
        w.write_all(b).and_then(|_| w.flush()).map_err(error_red)
    }

    /// Agrega una linea (con su fin) a `sal`.
    pub fn leer_linea(&mut self, sal: &mut Vec<u8>) -> Res<()> {
        let n = (&mut self.f).take(MAX_LINEA as u64).read_until(b'\n', sal).map_err(error_red)?;
        if n == 0 {
            return Err(tr("El servidor cerró la conexión.").into());
        }
        if sal.last() != Some(&b'\n') {
            return Err(tr("El servidor respondió algo que no se entiende.").into());
        }
        Ok(())
    }

    /// Espera una linea hasta `cuanto`. Lo que llegue a medias queda en `sal` para la proxima vez.
    pub fn esperar_linea(&mut self, cuanto: Duration, sal: &mut Vec<u8>) -> Res<bool> {
        let fijar = |f: &Flujo, d| match f {
            Flujo::Plano(t) => t.set_read_timeout(Some(d)),
            Flujo::Tls(t) => t.sock.set_read_timeout(Some(d)),
        };
        fijar(self.f.get_ref(), cuanto).map_err(error_red)?;
        let r = (&mut self.f).take(MAX_LINEA as u64).read_until(b'\n', sal);
        let _ = fijar(self.f.get_ref(), Duration::from_secs(45));
        match r {
            Ok(0) => Err(tr("El servidor cerró la conexión.").into()),
            Ok(_) => Ok(sal.last() == Some(&b'\n')),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => Ok(false),
            Err(e) => Err(error_red(e)),
        }
    }

    pub fn leer_bloque(&mut self, n: usize, sal: &mut Vec<u8>) -> Res<()> {
        if n > MAX_BLOQUE {
            return Err(tr("El servidor respondió algo que no se entiende.").into());
        }
        let antes = sal.len();
        (&mut self.f).take(n as u64).read_to_end(sal).map_err(error_red)?;
        if sal.len() - antes != n {
            return Err(tr("El servidor cerró la conexión.").into());
        }
        Ok(())
    }
}

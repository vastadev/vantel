//! Bajar por FTP: una sola conexion, en modo pasivo, y sigue donde quedo.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;

use super::motor::{llave, Fallo, Motor, Tarea, BLOQUE};
use super::nombres::{decodificar, limpiar, nombre_de_url};
use crate::i18n::{fmt, tr};

pub fn es_ftp(u: &str) -> bool {
    u.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("ftp://")) && u.len() > 8 && !u.contains(char::is_whitespace)
}

#[derive(Debug, PartialEq)]
struct Lugar {
    servidor: String,
    puerto: u16,
    usuario: String,
    clave: String,
    ruta: String,
}

fn partir(u: &str) -> Option<Lugar> {
    let r = u.get(6..)?;
    let (host, ruta) = r.split_once('/').unwrap_or((r, ""));
    let (quien, host) = host.rsplit_once('@').map(|(q, h)| (Some(q), h)).unwrap_or((None, host));
    let (usuario, clave) = quien.map(|q| q.split_once(':').unwrap_or((q, ""))).unwrap_or(("anonymous", "vantel@"));
    let (servidor, puerto) = match host.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') || h.ends_with(']') => (h, p.parse().ok()?),
        _ => (host, 21),
    };
    let l = Lugar { servidor: servidor.trim_matches(['[', ']']).into(), puerto, usuario: decodificar(usuario), clave: decodificar(clave), ruta: decodificar(ruta) };
    // Un salto de linea en la ruta seria otra orden para el servidor.
    (!l.servidor.is_empty() && !l.ruta.is_empty() && ![&l.usuario, &l.clave, &l.ruta].iter().any(|t| t.contains(['\r', '\n']))).then_some(l)
}

struct Charla {
    r: BufReader<TcpStream>,
}

impl Charla {
    fn abrir(l: &Lugar) -> Result<Self, Fallo> {
        let mut error = None;
        for d in (l.servidor.as_str(), l.puerto).to_socket_addrs().map_err(|e| Fallo::Error(fmt("No se pudo conectar: {}", &[&e])))? {
            match TcpStream::connect_timeout(&d, Duration::from_secs(15)) {
                Ok(s) => {
                    s.set_read_timeout(Some(Duration::from_secs(30)))?;
                    s.set_write_timeout(Some(Duration::from_secs(30)))?;
                    return Ok(Charla { r: BufReader::new(s) });
                }
                Err(e) => error = Some(e),
            }
        }
        Err(Fallo::Error(fmt("No se pudo conectar: {}", &[&error.map(|e| e.to_string()).unwrap_or_default()])))
    }
    /// La respuesta: codigo y texto. Las de varias lineas terminan con «123 ».
    fn leer(&mut self) -> Result<(u32, String), Fallo> {
        let mut todo = String::new();
        for _ in 0..500 {
            let mut b = Vec::new();
            if (&mut self.r).take(8192).read_until(b'\n', &mut b)? == 0 {
                break;
            }
            let l = String::from_utf8_lossy(&b).trim_end().to_string();
            todo.push_str(&l);
            if l.len() >= 4 && l.as_bytes()[3] == b' ' {
                if let Ok(c) = l[..3].parse() {
                    return Ok((c, todo));
                }
            }
        }
        Err(Fallo::Error(tr("El servidor cortó la conexión.").into()))
    }
    fn pedir(&mut self, o: &str) -> Result<(u32, String), Fallo> {
        self.r.get_mut().write_all(format!("{o}\r\n").as_bytes())?;
        self.leer()
    }
    /// Abre el canal por donde viene el archivo. Siempre hacia el mismo servidor: no se le cree si
    /// manda a conectarse a otro equipo.
    fn canal(&mut self) -> Result<TcpStream, Fallo> {
        let mal = || Fallo::Error(tr("El servidor no acepta conexiones pasivas.").into());
        let (c, t) = self.pedir("EPSV")?;
        let puerto = if c == 229 {
            t.rsplit("|||").next().and_then(|x| x.split('|').next()).and_then(|x| x.parse::<u16>().ok())
        } else {
            let (c, t) = self.pedir("PASV")?;
            if c != 227 {
                return Err(mal());
            }
            let n: Vec<u16> = t.rsplit('(').next().unwrap_or("").split(')').next().unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (n.len() == 6 && n[4] < 256 && n[5] < 256).then(|| n[4] * 256 + n[5])
        };
        let mut d = self.r.get_ref().peer_addr()?;
        d.set_port(puerto.ok_or_else(mal)?);
        let s = TcpStream::connect_timeout(&d, Duration::from_secs(15))?;
        s.set_read_timeout(Some(Duration::from_secs(30)))?;
        Ok(s)
    }
}

pub(super) fn bajar(m: &Arc<Motor>, t: &Arc<Tarea>) -> Result<(), Fallo> {
    let l = partir(&llave(&t.d).url).ok_or_else(|| Fallo::Error(tr("Ese enlace FTP no lleva a un archivo.").into()))?;
    let mut c = Charla::abrir(&l)?;
    let no = |e: (u32, String)| {
        Fallo::Error(match e.0 {
            530 | 332 => tr("El servidor pide usuario y contraseña. Escríbelos en el enlace: ftp://usuario:clave@servidor/…").into(),
            550 => tr("El archivo ya no está en el servidor.").to_string(),
            n => fmt("El servidor respondió con el error {}.", &[&n]),
        })
    };
    let r = c.leer()?;
    if r.0 != 220 {
        return Err(no(r));
    }
    let r = c.pedir(&format!("USER {}", l.usuario))?;
    let r = if r.0 == 331 { c.pedir(&format!("PASS {}", l.clave))? } else { r };
    if r.0 != 230 && r.0 != 202 {
        return Err(no(r));
    }
    let _ = c.pedir("OPTS UTF8 ON")?;
    c.pedir("TYPE I")?;
    let (s, x) = c.pedir(&format!("SIZE {}", l.ruta))?;
    let total: u64 = if s == 213 { x[3..].trim().parse().unwrap_or(0) } else { 0 };
    let (parcial, mut desde) = {
        let mut d = llave(&t.d);
        if d.nombre.is_empty() || !d.nombre_fijo && d.bajado == 0 {
            // Sin el usuario ni la clave que pudiera llevar el enlace.
            d.nombre = limpiar(&nombre_de_url(&d.url));
        }
        d.total = total;
        d.reanudable = true;
        (d.parcial(), d.bajado)
    };
    let mut f = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&parcial)?;
    desde = desde.min(f.metadata()?.len());
    let datos = c.canal()?;
    if desde > 0 && c.pedir(&format!("REST {desde}"))?.0 != 350 {
        desde = 0;
    }
    f.set_len(desde)?;
    f.seek(SeekFrom::Start(desde))?;
    llave(&t.d).bajado = desde;
    let r = c.pedir(&format!("RETR {}", l.ruta))?;
    if !(r.0 == 125 || r.0 == 150) {
        return Err(no(r));
    }
    t.conexiones.store(1, Relaxed);
    let (mut datos, mut b) = (datos, vec![0u8; BLOQUE]);
    loop {
        if t.parada() {
            return Err(Fallo::Parada);
        }
        let n = datos.read(&mut b)?;
        if n == 0 {
            break;
        }
        f.write_all(&b[..n])?;
        t.contador.fetch_add(n as u64, Relaxed);
        llave(&t.d).bajado += n as u64;
        m.sucio.store(true, Relaxed);
        m.gastar(n);
    }
    drop(datos);
    f.sync_all()?;
    let van = llave(&t.d).bajado;
    if total > 0 && van != total {
        return Err(Fallo::Error(tr("Se cortó antes de terminar. Dale a Reintentar y sigue donde quedó.").into()));
    }
    let _ = c.pedir("QUIT");
    Ok(())
}

#[cfg(test)]
pub(super) mod pruebas {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parte_el_enlace() {
        let p = partir("ftp://ana:cl%40ve@ftp.ejemplo.cl:2121/dir/a%20b.zip").unwrap();
        assert_eq!((p.servidor.as_str(), p.puerto, p.usuario.as_str(), p.clave.as_str(), p.ruta.as_str()), ("ftp.ejemplo.cl", 2121, "ana", "cl@ve", "dir/a b.zip"));
        let p = partir("FTP://ftp.ejemplo.cl/x").unwrap();
        assert_eq!((p.puerto, p.usuario.as_str()), (21, "anonymous"));
        assert_eq!(partir("ftp://ftp.ejemplo.cl/"), None);
        assert_eq!(partir("ftp://h/a%0d%0aDELE%20b"), None);
        assert!(es_ftp("ftp://a.cl/x") && !es_ftp("http://a.cl/x"));
    }

    /// Un servidor de mentira que la primera vez corta a la mitad.
    pub fn servidor(datos: Vec<u8>) -> u16 {
        let s = TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = s.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (vez, c) in s.incoming().flatten().enumerate() {
                let datos = datos.clone();
                std::thread::spawn(move || {
                    let (mut w, r) = (c.try_clone().unwrap(), BufReader::new(c));
                    let (mut canal, mut desde) = (None, 0usize);
                    let _ = w.write_all(b"220-Hola\r\n220 listo\r\n");
                    for l in r.lines().map_while(Result::ok) {
                        let (o, a) = l.split_once(' ').unwrap_or((&l, ""));
                        let x = match o {
                            "USER" => "331 clave".to_string(),
                            "PASS" if a == "secreta" => "230 ok".into(),
                            "PASS" => "530 no".into(),
                            "SIZE" => format!("213 {}", datos.len()),
                            "EPSV" => "500 no se".into(),
                            "PASV" => {
                                let d = TcpListener::bind("127.0.0.1:0").unwrap();
                                let p = d.local_addr().unwrap().port();
                                canal = Some(d);
                                // Manda a otro equipo a proposito: hay que ignorarlo.
                                format!("227 Pasivo (10,9,8,7,{},{})", p / 256, p % 256)
                            }
                            "REST" => {
                                desde = a.parse().unwrap();
                                "350 ok".into()
                            }
                            "RETR" => {
                                let _ = w.write_all(b"150 va\r\n");
                                let (mut d, _) = canal.take().unwrap().accept().unwrap();
                                let fin = if vez == 0 { datos.len() / 2 } else { datos.len() };
                                let _ = d.write_all(&datos[desde..fin]);
                                "226 listo".into()
                            }
                            _ => "200 ok".into(),
                        };
                        if w.write_all(format!("{x}\r\n").as_bytes()).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        puerto
    }
}

//! Las imagenes de los correos: las que vienen adentro y, solo si la persona lo permite, las de
//! internet. Se bajan sin galletas ni procedencia, y nunca de este equipo ni de la red de la casa.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use base64::Engine;
use eframe::egui;

use super::red::Res;

const MAX_BYTES: u64 = 12 << 20;
const HILOS: usize = 4;

#[derive(Clone)]
pub enum Foto {
    /// De internet y sin permiso.
    Bloqueada,
    Pidiendo,
    Lista(egui::TextureHandle),
    Mala,
}

enum Fuente {
    Red(String),
    Bytes(Vec<u8>),
}

type Hecho = (String, Option<crate::imagenes::Mini>);

#[derive(Default)]
struct Cola {
    v: Mutex<(VecDeque<(String, Fuente)>, bool)>,
    hay: Condvar,
    hechos: Mutex<Vec<Hecho>>,
}

/// Las de un mensaje abierto.
pub struct Fotos {
    mapa: HashMap<String, Foto>,
    pub permitir: bool,
    cola: Arc<Cola>,
    ctx: egui::Context,
    hilos: usize,
}

impl Drop for Fotos {
    fn drop(&mut self) {
        let mut c = self.cola.v.lock().unwrap_or_else(|e| e.into_inner());
        c.0.clear();
        c.1 = true;
        self.cola.hay.notify_all();
    }
}

impl Fotos {
    pub fn nuevas(ctx: &egui::Context, permitir: bool) -> Fotos {
        Fotos { mapa: HashMap::new(), permitir, cola: Arc::default(), ctx: ctx.clone(), hilos: 0 }
    }

    pub fn ver(&mut self, src: &str) -> Foto {
        if let Some(f) = self.mapa.get(src).filter(|f| !(self.permitir && matches!(f, Foto::Bloqueada))) {
            return f.clone();
        }
        let min = src.get(..5).unwrap_or(src).to_ascii_lowercase();
        let f = if min.starts_with("cid:") {
            // La entrega `poner` cuando el adjunto llega.
            Foto::Pidiendo
        } else if min == "data:" {
            match datos(src) {
                Some(b) => self.pedir(src, Fuente::Bytes(b)),
                None => Foto::Mala,
            }
        } else if self.permitir {
            self.pedir(src, Fuente::Red(src.to_string()))
        } else {
            Foto::Bloqueada
        };
        self.mapa.insert(src.to_string(), f.clone());
        f
    }

    /// Una imagen que venia en el correo.
    pub fn poner(&mut self, cid: &str, b: Vec<u8>) {
        for k in self.claves(cid) {
            let f = self.pedir(&k, Fuente::Bytes(b.clone()));
            self.mapa.insert(k, f);
        }
    }
    /// Como esta escrito ese `cid:` en el correo (puede venir codificado).
    fn claves(&self, cid: &str) -> Vec<String> {
        self.mapa.keys().filter(|k| k.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("cid:")) && super::oauth::decodificar_cid(&k[4..]) == cid).cloned().collect()
    }
    pub fn falta(&self, cid: &str) -> bool {
        self.claves(cid).iter().any(|k| matches!(self.mapa.get(k), Some(Foto::Pidiendo)))
    }

    fn pedir(&mut self, src: &str, f: Fuente) -> Foto {
        self.cola.v.lock().unwrap_or_else(|e| e.into_inner()).0.push_back((src.to_string(), f));
        if self.hilos < HILOS {
            self.hilos += 1;
            let (c, ctx) = (self.cola.clone(), self.ctx.clone());
            std::thread::spawn(move || trabajar(&c, &ctx));
        }
        self.cola.hay.notify_one();
        Foto::Pidiendo
    }

    pub fn esperando(&self) -> bool {
        self.mapa.values().any(|f| matches!(f, Foto::Pidiendo))
    }

    /// Cuantas hay listas. De paso recoge las que terminaron.
    pub fn listas(&mut self) -> usize {
        for (k, m) in std::mem::take(&mut *self.cola.hechos.lock().unwrap_or_else(|e| e.into_inner())) {
            let f = match m {
                Some(m) => Foto::Lista(self.ctx.load_texture("correo", egui::ColorImage::from_rgba_premultiplied([m.w, m.h], &m.px), egui::TextureOptions::LINEAR)),
                None => Foto::Mala,
            };
            self.mapa.insert(k, f);
        }
        self.mapa.values().filter(|f| matches!(f, Foto::Lista(_))).count()
    }
}

fn trabajar(c: &Cola, ctx: &egui::Context) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    loop {
        let (k, f) = {
            let mut v = c.v.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(x) = v.0.pop_front() {
                    break x;
                }
                if v.1 {
                    return;
                }
                v = c.hay.wait(v).unwrap_or_else(|e| e.into_inner());
            }
        };
        let b = match f {
            Fuente::Bytes(b) => Some(b),
            Fuente::Red(u) => bajar(&u).ok(),
        };
        // 1600 puntos bastan para cualquier ancho de lectura, y una foto de camara no llena la memoria.
        let m = b.and_then(|b| crate::imagenes::mini_de_bytes(&b, 1600));
        c.hechos.lock().unwrap_or_else(|e| e.into_inner()).push((k, m));
        ctx.request_repaint();
    }
}

fn datos(src: &str) -> Option<Vec<u8>> {
    let (cab, d) = src.split_once(',')?;
    if d.len() as u64 > MAX_BYTES * 4 / 3 || !cab.to_ascii_lowercase().ends_with(";base64") {
        return None;
    }
    let d: String = d.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(d).ok()
}

/// ¿Una direccion de internet de verdad? Un correo no tiene por que tocar el router ni otro equipo.
fn publica(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || v.is_multicast() || v.is_documentation() || o[0] == 0 || o[0] >= 240 || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0) || (o[0] == 198 && (o[1] & 0xfe) == 18))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => publica(IpAddr::V4(v4)),
            None => {
                let s = v.segments();
                !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] == 0x64 && s[1] == 0xff9b) || s[0] == 0x2002)
            }
        },
    }
}

fn resolver(h: &str) -> std::io::Result<Vec<SocketAddr>> {
    let v: Vec<SocketAddr> = h.to_socket_addrs()?.filter(|a| publica(a.ip())).collect();
    if v.is_empty() { Err(std::io::Error::other("direccion local")) } else { Ok(v) }
}

pub fn bajar(u: &str) -> Res<Vec<u8>> {
    // El filtro va en la resolucion de nombres: asi tambien vale para cada redireccion.
    let a = ureq::AgentBuilder::new().resolver(resolver).timeout_connect(Duration::from_secs(8)).timeout(Duration::from_secs(25)).redirects(4).user_agent("Mozilla/5.0").build();
    let r = a.get(u).set("Accept", "image/*").call().map_err(|_| "red".to_string())?;
    if !r.content_type().starts_with("image/") && r.content_type() != "application/octet-stream" {
        return Err("no es una imagen".into());
    }
    let mut b = Vec::new();
    r.into_reader().take(MAX_BYTES + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_BYTES { Err("muy grande".into()) } else { Ok(b) }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn no_toca_la_red_de_la_casa() {
        for malo in ["127.0.0.1", "192.168.1.1", "10.0.0.5", "169.254.169.254", "172.16.0.1", "100.64.0.1", "0.0.0.0", "::1", "fe80::1", "fd00::1", "::ffff:192.168.0.1"] {
            assert!(!publica(malo.parse().unwrap()), "{malo}");
        }
        for bueno in ["8.8.8.8", "2606:4700::1111"] {
            assert!(publica(bueno.parse().unwrap()), "{bueno}");
        }
        assert!(resolver("localhost:80").is_err());
        // Un servidor en este equipo no recibe nada, ni escrito como direccion ni como nombre.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        l.set_nonblocking(true).unwrap();
        assert!(bajar(&format!("http://127.0.0.1:{p}/x.png")).is_err() && bajar(&format!("http://localhost:{p}/x.png")).is_err());
        assert!(l.accept().is_err());
        assert_eq!(datos("data:image/png;base64,AAEC\r\n").unwrap(), [0, 1, 2]);
        assert!(datos("data:image/svg+xml,<svg>").is_none());
    }
}

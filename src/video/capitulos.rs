//! Los capitulos de un video: los que trae un .mkv o un .mp4. Se lee solo el indice del archivo.

use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::subtitulos::Ebml;

#[derive(Clone, Debug, PartialEq)]
pub struct Capitulo {
    pub ini: f64,
    pub nombre: String,
}

pub fn leer(ruta: &Path) -> Vec<Capitulo> {
    let e = ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let Ok(f) = std::fs::File::open(ruta) else { return Vec::new() };
    let total = f.metadata().map(|m| m.len()).unwrap_or(0);
    let f = BufReader::with_capacity(16 * 1024, f);
    let mut v = match e.as_str() {
        "mkv" | "webm" => de_mkv(f, total),
        "mp4" | "m4v" | "mov" => de_mp4(f, total),
        _ => None,
    }
    .unwrap_or_default();
    v.sort_by(|a, b| a.ini.total_cmp(&b.ini));
    v.dedup_by(|a, b| (a.ini - b.ini).abs() < 0.05);
    for (i, c) in v.iter_mut().enumerate() {
        if c.nombre.is_empty() {
            c.nombre = crate::i18n::fmt("Capítulo {}", &[&(i + 1)]);
        }
    }
    // Uno solo no divide nada.
    if v.len() > 1 { v } else { Vec::new() }
}

fn de_mkv<R: Read + Seek>(r: R, total: u64) -> Option<Vec<Capitulo>> {
    let mut e = Ebml { r, pos: 0 };
    let mut segmento = 0;
    // Donde dice el indice que estan los capitulos.
    let mut lugar = None;
    while e.pos < total {
        let id = e.numero(true)?;
        let largo = e.numero(false)?;
        let fin = e.pos.saturating_add(largo).min(total);
        match id {
            0x18538067 => {
                segmento = e.pos;
                continue;
            }
            0x114D9B74 => {
                let (mut cual, mut donde) = (0, 0);
                while e.pos < fin {
                    let (i, n) = (e.numero(true)?, e.numero(false)?);
                    match i {
                        0x4DBB => continue,
                        0x53AB => cual = e.entero(n)?,
                        0x53AC => donde = e.entero(n)?,
                        _ => {
                            let p = e.pos + n;
                            e.ir(p)?;
                        }
                    }
                    if cual == 0x1043A770 && donde > 0 {
                        lugar = Some(segmento + donde);
                        (cual, donde) = (0, 0);
                    }
                }
            }
            0x1043A770 => return atomos(&mut e, fin),
            // Empieza la imagen: si el indice no los nombro antes, no hay.
            0x1F43B675 => {
                e.ir(lugar?)?;
                lugar = None;
                continue;
            }
            _ => {}
        }
        e.ir(fin)?;
    }
    None
}

fn atomos<R: Read + Seek>(e: &mut Ebml<R>, fin: u64) -> Option<Vec<Capitulo>> {
    let mut v: Vec<Capitulo> = Vec::new();
    while e.pos < fin {
        let (id, n) = (e.numero(true)?, e.numero(false)?);
        match id {
            // Edicion y nombre: se entra.
            0x45B9 | 0x80 => {}
            0xB6 => v.push(Capitulo { ini: 0.0, nombre: String::new() }),
            0x91 => v.last_mut()?.ini = e.entero(n)? as f64 / 1e9,
            0x85 => {
                let t = String::from_utf8_lossy(&e.datos(n)?).trim_matches(['\0', ' ']).to_string();
                let c = v.last_mut()?;
                if c.nombre.is_empty() {
                    c.nombre = t;
                }
            }
            _ => {
                let p = e.pos + n;
                e.ir(p)?;
            }
        }
    }
    Some(v)
}

/// En un .mp4 van en moov > udta > chpl.
fn de_mp4<R: Read + Seek>(mut r: R, total: u64) -> Option<Vec<Capitulo>> {
    let (mut pos, mut fin) = (0u64, total);
    let mut busca = [*b"moov", *b"udta", *b"chpl"].into_iter();
    let mut quiero = busca.next()?;
    while pos + 8 <= fin {
        r.seek(SeekFrom::Start(pos)).ok()?;
        let mut c = [0u8; 16];
        r.read_exact(&mut c[..8]).ok()?;
        let mut largo = u32::from_be_bytes([c[0], c[1], c[2], c[3]]) as u64;
        let mut cab = 8;
        if largo == 1 {
            r.read_exact(&mut c[8..]).ok()?;
            largo = u64::from_be_bytes(c[8..].try_into().ok()?);
            cab = 16;
        } else if largo == 0 {
            largo = fin - pos;
        }
        if largo < cab {
            return None;
        }
        if c[4..8] != quiero {
            pos = pos.checked_add(largo)?;
            continue;
        }
        fin = (pos + largo).min(fin);
        pos += cab;
        match busca.next() {
            Some(q) => quiero = q,
            None => {
                let mut b = vec![0; (fin - pos).min(1 << 20) as usize];
                r.read_exact(&mut b).ok()?;
                // Version 1 trae cuatro bytes de mas antes de la cuenta.
                let mut i = if b.first() == Some(&1) { 8 } else { 4 };
                let n = *b.get(i)?;
                i += 1;
                let mut v = Vec::new();
                for _ in 0..n {
                    let ini = u64::from_be_bytes(b.get(i..i + 8)?.try_into().ok()?) as f64 / 1e7;
                    let l = *b.get(i + 8)? as usize;
                    v.push(Capitulo { ini, nombre: String::from_utf8_lossy(b.get(i + 9..i + 9 + l)?).trim().to_string() });
                    i += 9 + l;
                }
                return Some(v);
            }
        }
    }
    None
}

/// En que capitulo cae el segundo `t`.
pub fn en(v: &[Capitulo], t: f64) -> Option<usize> {
    v.partition_point(|c| c.ini <= t + 0.05).checked_sub(1)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Un elemento de Matroska: identificador, largo y contenido.
    fn el(id: u32, d: &[u8]) -> Vec<u8> {
        let mut v: Vec<u8> = id.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
        v.extend((d.len() as u32 | 0x1000_0000).to_be_bytes());
        v.extend(d);
        v
    }
    fn cap(t: u64, n: &str) -> Vec<u8> {
        el(0xB6, &[el(0x73C4, &[1]), el(0x91, &t.to_be_bytes()), el(0x80, &[el(0x85, n.as_bytes()), el(0x437C, b"spa")].concat())].concat())
    }

    #[test]
    fn mkv_antes_y_despues_de_la_imagen() {
        let caps = el(0x1043A770, &el(0x45B9, &[cap(0, "Inicio"), cap(90_500_000_000, "La carta"), cap(200_000_000_000, "")].concat()));
        let bien = |b: Vec<u8>| {
            let n = b.len() as u64;
            de_mkv(std::io::Cursor::new(b), n).unwrap()
        };
        let v = bien([el(0x1A45DFA3, &[0]), el(0x18538067, &[el(0x1549A966, &[0; 5]), caps.clone(), el(0x1F43B675, &[0; 50])].concat())].concat());
        assert_eq!(v, [Capitulo { ini: 0.0, nombre: "Inicio".into() }, Capitulo { ini: 90.5, nombre: "La carta".into() }, Capitulo { ini: 200.0, nombre: String::new() }]);
        assert_eq!((en(&v, 0.0), en(&v, 95.0), en(&v, 500.0)), (Some(0), Some(1), Some(2)));
        // Al final del archivo: solo se llega por el indice.
        let grupo = el(0x1F43B675, &[0; 5000]);
        let indice = |p: u32| el(0x114D9B74, &el(0x4DBB, &[el(0x53AB, &0x1043A770u32.to_be_bytes()), el(0x53AC, &p.to_be_bytes())].concat()));
        let p = (indice(0).len() + grupo.len()) as u32;
        assert_eq!(bien(el(0x18538067, &[indice(p), grupo.clone(), caps].concat())), v);
        let sin = el(0x18538067, &grupo);
        assert_eq!(de_mkv(std::io::Cursor::new(&sin), sin.len() as u64), None);
    }

    #[test]
    fn mp4() {
        let caja = |t: &[u8; 4], d: &[u8]| [&(d.len() as u32 + 8).to_be_bytes()[..], t, d].concat();
        let mut c = vec![1, 0, 0, 0, 0, 0, 0, 0, 2];
        for (t, n) in [(0u64, "Uno"), (60 * 10_000_000, "Dos ñ")] {
            c.extend(t.to_be_bytes());
            c.push(n.len() as u8);
            c.extend(n.as_bytes());
        }
        let b = [caja(b"ftyp", &[0; 8]), caja(b"mdat", &[7; 300]), caja(b"moov", &[caja(b"mvhd", &[0; 100]), caja(b"udta", &caja(b"chpl", &c))].concat())].concat();
        let v = de_mp4(std::io::Cursor::new(&b), b.len() as u64).unwrap();
        assert_eq!(v, [Capitulo { ini: 0.0, nombre: "Uno".into() }, Capitulo { ini: 60.0, nombre: "Dos ñ".into() }]);
        // Cortado a la mitad no se cuelga ni revienta.
        for n in 0..b.len() {
            let _ = de_mp4(std::io::Cursor::new(&b[..n]), n as u64);
        }
    }
}

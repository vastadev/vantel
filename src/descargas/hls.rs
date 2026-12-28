//! Video por trozos (HLS, .m3u8): elige la mejor calidad que traiga sonido, descifra AES-128 y junta
//! los trozos en un solo archivo. Lo protegido con DRM y lo que esta en vivo se rechaza con un aviso.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::windows::fs::FileExt;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

use super::motor::{con_reintentos, llave, pausa, Fallo, Motor, Tarea, BLOQUE, REINTENTOS};
use super::nombres::partir;

#[derive(Debug, PartialEq, Clone)]
pub(super) struct Trozo {
    url: String,
    rango: Option<(u64, u64)>,
    clave: Option<(String, [u8; 16])>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Lista {
    /// Calidades: (ancho de banda, url, donde esta el sonido si va aparte).
    Maestra(Vec<(u64, String, Option<String>)>),
    Trozos(Vec<Trozo>),
}

fn atributo<'a>(linea: &'a str, nombre: &str) -> Option<&'a str> {
    let mut resto = linea.split_once(':')?.1;
    while !resto.is_empty() {
        let (k, v) = resto.split_once('=')?;
        let (valor, sigue) = match v.strip_prefix('"') {
            Some(q) => q.split_once('"').map(|(a, b)| (a, b.trim_start_matches(',')))?,
            None => v.split_once(',').unwrap_or((v, "")),
        };
        if k.trim() == nombre {
            return Some(valor.trim());
        }
        resto = sigue;
    }
    None
}

/// Une una direccion relativa con la de su lista.
pub(super) fn unir(base: &str, rel: &str) -> String {
    if rel.contains("://") {
        return rel.to_string();
    }
    let sin = base.split(['?', '#']).next().unwrap_or(base);
    let esquema = sin.find("://").map(|i| i + 3).unwrap_or(0);
    if let Some(r) = rel.strip_prefix("//") {
        return format!("{}{r}", &sin[..esquema]);
    }
    let host = sin[esquema..].find('/').map(|i| esquema + i).unwrap_or(sin.len());
    if rel.starts_with('/') {
        return format!("{}{rel}", &sin[..host]);
    }
    let mut partes: Vec<&str> = sin[host..].split('/').skip(1).collect();
    partes.pop();
    for p in rel.split('/') {
        match p {
            ".." => {
                partes.pop();
            }
            "." => {}
            p => partes.push(p),
        }
    }
    format!("{}/{}", &sin[..host], partes.join("/"))
}

pub(super) fn leer(base: &str, txt: &str) -> Result<Lista, String> {
    let tr = crate::i18n::tr;
    if !txt.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
        return Err(tr("La lista de video no es válida.").into());
    }
    let lineas: Vec<&str> = txt.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lineas.iter().any(|l| l.starts_with("#EXT-X-STREAM-INF")) {
        // Los sonidos aparte: (grupo, url). El que viene marcado por defecto va primero.
        let mut aparte: Vec<(&str, String, bool)> = lineas.iter().filter(|l| l.starts_with("#EXT-X-MEDIA:") && atributo(l, "TYPE") == Some("AUDIO")).filter_map(|l| Some((atributo(l, "GROUP-ID")?, unir(base, atributo(l, "URI")?), atributo(l, "DEFAULT") == Some("YES")))).collect();
        aparte.sort_by_key(|a| !a.2);
        let v = lineas
            .windows(2)
            .filter(|w| w[0].starts_with("#EXT-X-STREAM-INF") && !w[1].starts_with('#'))
            .map(|w| (atributo(w[0], "BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0), unir(base, w[1]), atributo(w[0], "AUDIO").and_then(|a| aparte.iter().find(|x| x.0 == a)).map(|x| x.1.clone())))
            .collect();
        return Ok(Lista::Maestra(v));
    }
    if !lineas.contains(&"#EXT-X-ENDLIST") {
        return Err(tr("Es una transmisión en vivo: todavía no tiene final para descargar.").into());
    }
    let (mut v, mut sec, mut sigue) = (Vec::new(), 0u64, 0u64);
    let mut clave: Option<(String, Option<[u8; 16]>)> = None;
    let mut rango: Option<(u64, Option<u64>)> = None;
    for l in lineas {
        if let Some(n) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sec = n.parse().unwrap_or(0);
        } else if l.starts_with("#EXT-X-KEY:") {
            clave = match atributo(l, "METHOD") {
                Some("NONE") => None,
                Some("AES-128") if atributo(l, "KEYFORMAT").is_none_or(|f| f == "identity") => {
                    let iv = atributo(l, "IV").and_then(|h| u128::from_str_radix(h.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()).map(|n| n.to_be_bytes());
                    Some((unir(base, atributo(l, "URI").unwrap_or("")), iv))
                }
                _ => return Err(tr("Este video está protegido y no se puede descargar.").into()),
            };
        } else if let Some(r) = l.strip_prefix("#EXT-X-BYTERANGE:") {
            rango = partir_rango(r);
        } else if l.starts_with("#EXT-X-MAP:") {
            let r = atributo(l, "BYTERANGE").and_then(partir_rango).map(|(n, o)| (o.unwrap_or(0), o.unwrap_or(0) + n));
            v.push(Trozo { url: unir(base, atributo(l, "URI").unwrap_or("")), rango: r, clave: None });
        } else if !l.starts_with('#') {
            let r = rango.take().map(|(n, o)| {
                let a = o.unwrap_or(sigue);
                sigue = a + n;
                (a, a + n)
            });
            v.push(Trozo { url: unir(base, l), rango: r, clave: clave.clone().map(|(u, iv)| (u, iv.unwrap_or((sec as u128).to_be_bytes()))) });
            sec += 1;
        }
    }
    Ok(Lista::Trozos(v))
}

fn partir_rango(r: &str) -> Option<(u64, Option<u64>)> {
    let (n, o) = r.split_once('@').map(|(n, o)| (n, o.parse().ok())).unwrap_or((r, None));
    Some((n.trim().parse().ok()?, o))
}

fn descifrar(datos: &mut Vec<u8>, clave: &[u8; 16], iv: &[u8; 16]) -> Result<(), String> {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
    if datos.len() % 16 != 0 || datos.is_empty() {
        return Err(crate::i18n::tr("Un trozo del video llegó incompleto.").into());
    }
    let c = aes::Aes128::new(clave.into());
    let mut previo = *iv;
    for b in datos.chunks_exact_mut(16) {
        let mut cifrado = [0u8; 16];
        cifrado.copy_from_slice(b);
        c.decrypt_block(GenericArray::from_mut_slice(b));
        for (x, p) in b.iter_mut().zip(previo) {
            *x ^= p;
        }
        previo = cifrado;
    }
    let n = datos[datos.len() - 1] as usize;
    if (1..=16).contains(&n) && datos[datos.len() - n..].iter().all(|x| *x as usize == n) {
        datos.truncate(datos.len() - n);
    }
    Ok(())
}

pub(super) fn bajar(m: &Arc<Motor>, t: &Arc<Tarea>, url: &str) -> Result<(), Fallo> {
    let cred = llave(&t.d).credencial();
    let texto = |u: &str| con_reintentos(t, u, &cred, None)?.into_string().map_err(Fallo::from);
    let mut lista = leer(url, &texto(url)?).map_err(Fallo::Error)?;
    let mut sonido = Vec::new();
    if let Lista::Maestra(mut v) = lista {
        v.sort_by_key(|x| x.0);
        let mejor = v.pop().ok_or_else(|| Fallo::Error(crate::i18n::tr("La lista de video no es válida.").into()))?;
        lista = leer(&mejor.1, &texto(&mejor.1)?).map_err(Fallo::Error)?;
        if let Some(a) = mejor.2 {
            let Lista::Trozos(s) = leer(&a, &texto(&a)?).map_err(Fallo::Error)? else { return Err(Fallo::Error(crate::i18n::tr("La lista de video no es válida.").into())) };
            sonido = s;
        }
    }
    let Lista::Trozos(trozos) = lista else { return Err(Fallo::Error(crate::i18n::tr("La lista de video no es válida.").into())) };
    let mp4 = trozos.iter().take(2).any(|x| [".mp4", ".m4s", ".m4v"].iter().any(|e| x.url.split('?').next().unwrap_or("").ends_with(e)));
    let (parcial, hechos, largo, conexiones) = {
        let mut d = llave(&t.d);
        let todos = trozos.len() + sonido.len();
        let h = d.hls.filter(|h| h.1 == todos).map(|h| h.0).unwrap_or(0);
        if h == 0 {
            let (b, e) = partir(&d.nombre);
            let b = if matches!(e.to_lowercase().as_str(), "m3u8" | "m3u" | "ts" | "mp4") { b } else { d.nombre.clone() };
            d.nombre = format!("{b}.{}", if mp4 || !sonido.is_empty() { "mp4" } else { "ts" });
            d.bajado = 0;
        }
        // Si se habia cortado bajando el sonido, ese parte de nuevo: es la parte chica.
        let h = h.min(trozos.len());
        d.hls = Some((h, todos));
        d.reanudable = true;
        (d.parcial(), h, d.bajado, d.conexiones.clamp(1, 8) as usize)
    };
    let largo = if hechos == trozos.len() { std::fs::metadata(&parcial).map_or(0, |m| m.len()) } else { largo };
    let todos = trozos.len() + sonido.len();
    let f = OpenOptions::new().create(true).write(true).truncate(false).open(&parcial)?;
    f.set_len(largo)?;
    let claves: Mutex<std::collections::HashMap<String, [u8; 16]>> = Default::default();
    let uno = |x: &Trozo| -> Result<Vec<u8>, Fallo> {
        let mut n = 0;
        let mut b = loop {
            let r = con_reintentos(t, &x.url, &cred, x.rango.map(|(a, b)| (a, Some(b.saturating_sub(1)))))?;
            let mut b = Vec::new();
            let mut r = r.into_reader();
            let mut buf = vec![0u8; BLOQUE];
            let fin = loop {
                if t.parada() {
                    return Err(Fallo::Parada);
                }
                match r.read(&mut buf) {
                    Ok(0) => break Ok(()),
                    Ok(k) => {
                        b.extend_from_slice(&buf[..k]);
                        t.contador.fetch_add(k as u64, Relaxed);
                        m.gastar(k);
                    }
                    Err(e) => break Err(e),
                }
            };
            match fin {
                Ok(()) => break b,
                Err(e) => {
                    n += 1;
                    if n >= REINTENTOS {
                        return Err(e.into());
                    }
                    pausa(t, n)?;
                }
            }
        };
        if let Some((u, iv)) = &x.clave {
            let k = llave(&claves).get(u).copied();
            let k = match k {
                Some(k) => k,
                None => {
                    let mut k = [0u8; 16];
                    con_reintentos(t, u, &cred, None)?.into_reader().read_exact(&mut k)?;
                    llave(&claves).insert(u.clone(), k);
                    k
                }
            };
            descifrar(&mut b, &k, iv).map_err(Fallo::Error)?;
        }
        Ok(b)
    };
    let mut listos = hechos;
    let mut juntar = |f: &std::fs::File, mut pos: u64, base: u64, trozos: &[Trozo]| -> Result<u64, Fallo> {
        for grupo in trozos.chunks(conexiones) {
        t.conexiones.store(grupo.len() as u64, Relaxed);
        let r: Vec<_> = std::thread::scope(|s| grupo.iter().map(|x| s.spawn(|| uno(x))).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap_or(Err(Fallo::Parada))).collect());
        for b in r {
            let b = b?;
            let mut k = 0;
            while k < b.len() {
                k += f.seek_write(&b[k..], pos + k as u64)?;
            }
            pos += b.len() as u64;
            listos += 1;
            let mut d = llave(&t.d);
            d.bajado = base + pos;
            d.hls = Some((listos, todos));
        }
        m.sucio.store(true, Relaxed);
        }
        Ok(pos)
    };
    let pos = juntar(&f, largo, 0, &trozos[hechos..])?;
    if sonido.is_empty() {
        return Ok(());
    }
    // El sonido va en su propio archivo y al final Windows junta los dos.
    let al_lado = |s: &str| {
        let mut p = parcial.clone().into_os_string();
        p.push(s);
        std::path::PathBuf::from(p)
    };
    let (aparte, junto) = (al_lado(".sonido"), al_lado(".junto.mp4"));
    let r = (|| {
        juntar(&std::fs::File::create(&aparte)?, 0, pos, &sonido)?;
        drop(f);
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        crate::convertir::medios::unir(&parcial, &aparte, &junto).map_err(Fallo::Error)?;
        std::fs::rename(&junto, &parcial).map_err(Fallo::from)
    })();
    let _ = std::fs::remove_file(&aparte);
    let _ = std::fs::remove_file(&junto);
    r
}

//! Guardar un PDF con contrasena (AES-256, revision 6 del estandar: la que abren los lectores de hoy).
//!
//! PDFium sabe abrirlos pero no hacerlos. Aqui se toma el archivo que escribe PDFium, con cada objeto
//! suelto y sin comprimir, y se vuelve a escribir con sus textos y flujos cifrados.

use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use sha2::{Digest, Sha256, Sha384, Sha512};

fn azar<const N: usize>() -> Result<[u8; N], String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut b = [0u8; N];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| e.to_string())?;
    Ok(b)
}

/// AES en cadena, sin relleno: `d` mide un multiplo de 16.
fn cbc<C: KeyInit + BlockEncrypt>(clave: &[u8], iv: [u8; 16], d: &mut [u8]) {
    let c = C::new(GenericArray::from_slice(clave));
    let mut antes = iv;
    for b in d.chunks_exact_mut(16) {
        b.iter_mut().zip(antes).for_each(|(x, y)| *x ^= y);
        c.encrypt_block(GenericArray::from_mut_slice(b));
        antes.copy_from_slice(b);
    }
}

fn cifrar(clave: &[u8; 32], d: &[u8]) -> Result<Vec<u8>, String> {
    let iv: [u8; 16] = azar()?;
    let falta = 16 - d.len() % 16;
    let mut v = d.to_vec();
    v.resize(d.len() + falta, falta as u8);
    cbc::<aes::Aes256>(clave, iv, &mut v);
    Ok([&iv[..], &v].concat())
}

/// La huella de la contrasena (algoritmo 2.B de ISO 32000-2).
fn huella(clave: &[u8], sal: &[u8], u: &[u8]) -> [u8; 32] {
    let mut k = Sha256::digest([clave, sal, u].concat()).to_vec();
    let mut ronda = 0;
    loop {
        ronda += 1;
        let mut e = [clave, &k, u].concat().repeat(64);
        let iv: [u8; 16] = k[16..32].try_into().unwrap_or_default();
        cbc::<aes::Aes128>(&k[..16], iv, &mut e);
        k = match e[..16].iter().map(|b| *b as u32).sum::<u32>() % 3 {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };
        if ronda >= 64 && *e.last().unwrap_or(&0) as i32 <= ronda - 32 {
            break;
        }
    }
    k[..32].try_into().unwrap_or_default()
}

fn blanco(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0 | 12)
}

fn hex(d: &[u8]) -> Vec<u8> {
    let mut v = vec![b'<'];
    v.extend(d.iter().flat_map(|b| format!("{b:02X}").into_bytes()));
    v.push(b'>');
    v
}

/// Copia un objeto desde `i` cifrando sus textos. Devuelve donde termino y, si trae flujo, su largo
/// como venia escrito: un numero o la referencia a otro objeto.
fn copiar(b: &[u8], mut i: usize, clave: &[u8; 32], out: &mut Vec<u8>) -> Result<(usize, Option<(usize, bool)>), String> {
    let mal = || crate::i18n::tr("No se pudo cifrar este PDF").to_string();
    let (mut nivel, mut largo) = (0, None);
    let numero = |mut j: usize| {
        while b.get(j).is_some_and(|c| blanco(*c)) {
            j += 1;
        }
        let a = j;
        while b.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        std::str::from_utf8(&b[a..j]).ok().and_then(|s| s.parse::<usize>().ok()).map(|n| (n, j))
    };
    loop {
        let c = *b.get(i).ok_or_else(mal)?;
        match c {
            b'(' | b'<' if b.get(i..i + 2) != Some(b"<<") => {
                let (t, fin) = super::gotoe::cadena(b, i);
                out.extend(hex(&cifrar(clave, &t)?));
                i = fin;
            }
            b'<' | b'>' if b.get(i + 1) == Some(&c) => {
                nivel += if c == b'<' { 1 } else { -1 };
                out.extend([c, c]);
                i += 2;
            }
            b'%' => {
                while b.get(i).is_some_and(|c| !matches!(c, b'\n' | b'\r')) {
                    i += 1;
                }
            }
            b'/' if nivel == 1 && b[i..].starts_with(b"/Length") && !b.get(i + 7).is_some_and(u8::is_ascii_alphanumeric) => {
                let (n, j) = numero(i + 7).ok_or_else(mal)?;
                // "12 0 R": el largo esta en otro objeto.
                let r = numero(j).map(|x| x.1).filter(|k| b[*k..].iter().find(|c| !blanco(**c)) == Some(&b'R'));
                largo = Some((n, r.is_some()));
                i = match r {
                    Some(k) => b[k..].iter().position(|c| *c == b'R').map(|p| k + p + 1).ok_or_else(mal)?,
                    None => j,
                };
            }
            b'/' => {
                // Un nombre entero, para no confundirse con lo que lleve adentro.
                out.push(c);
                i += 1;
                while b.get(i).is_some_and(|c| !blanco(*c) && !b"()<>[]{}/%".contains(c)) {
                    out.push(b[i]);
                    i += 1;
                }
            }
            b'e' if nivel == 0 && b[i..].starts_with(b"endobj") => return Ok((i, None)),
            b's' if nivel == 0 && b[i..].starts_with(b"stream") => return Ok((i, Some(largo.ok_or_else(mal)?))),
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
}

fn num(s: &[u8]) -> Option<usize> {
    std::str::from_utf8(s).ok().and_then(|s| s.trim().parse().ok())
}

/// La tabla del final: donde empieza cada objeto (numero, posicion, generacion), y el cierre del archivo.
fn tabla(b: &[u8]) -> Option<(Vec<(usize, usize, usize)>, &[u8])> {
    let fin = b.windows(9).rposition(|w| w == b"startxref")?;
    let desde = b[fin + 9..].split(|c| matches!(c, b'\r' | b'\n')).find_map(num)?;
    let tabla = b.get(desde..fin).filter(|t| t.starts_with(b"xref"))?;
    let trailer = tabla.windows(7).rposition(|w| w == b"trailer")?;
    let mut lugares = Vec::new();
    let mut partes = std::str::from_utf8(&tabla[4..trailer]).ok()?.split_ascii_whitespace();
    while let (Some(a), Some(n)) = (partes.next(), partes.next()) {
        let (a, n) = (a.parse::<usize>().ok()?, n.parse::<usize>().ok()?);
        for k in 0..n {
            let (p, g, t) = (partes.next()?, partes.next()?, partes.next()?);
            if t == "n" {
                lugares.push((a + k, p.parse().ok()?, g.parse().ok()?));
            }
        }
    }
    Some((lugares, &tabla[trailer + 7..]))
}

/// Donde empieza el contenido del objeto que esta en `p`: despues de "12 0 obj".
fn cuerpo(b: &[u8], p: usize) -> Option<usize> {
    b.get(p..).and_then(|s| s.windows(3).take(40).position(|w| w == b"obj")).map(|k| p + k + 3)
}

/// A que objetos apunta lo que empieza en `i`, hasta que termina el objeto o empieza su flujo.
fn referencias(b: &[u8], mut i: usize) -> Vec<usize> {
    let (mut v, mut antes) = (Vec::new(), [None, None]);
    while let Some(c) = b.get(i).copied() {
        match c {
            b'(' | b'<' if b.get(i..i + 2) != Some(b"<<") => {
                i = super::gotoe::cadena(b, i).1;
                antes = [None, None];
            }
            _ if blanco(c) => i += 1,
            // De a dos: el segundo "<" solo pareceria el comienzo de un texto.
            b'<' => i += 2,
            _ => {
                let a = i;
                i += 1;
                if !b"()<>[]{}/%".contains(&c) {
                    while b.get(i).is_some_and(|c| !blanco(*c) && !b"()<>[]{}/%".contains(c)) {
                        i += 1;
                    }
                }
                match &b[a..i] {
                    b"endobj" | b"stream" | b"startxref" => break,
                    b"R" => v.extend(antes[0].filter(|_| antes[1].is_some())),
                    _ => {}
                }
                antes = [antes[1], num(&b[a..i])];
            }
        }
    }
    v
}

/// El mismo archivo sin los objetos que ya nadie usa. PDFium los sigue escribiendo, y ahi quedaria lo
/// que se borro.
pub fn barrer(b: &[u8]) -> Option<Vec<u8>> {
    let (mut lugares, t) = tabla(b)?;
    let mut por_ver = referencias(t, 0);
    let mut usados = std::collections::HashSet::new();
    while let Some(n) = por_ver.pop() {
        if usados.insert(n) {
            if let Some(p) = lugares.iter().find(|l| l.0 == n).and_then(|l| cuerpo(b, l.1)) {
                por_ver.extend(referencias(b, p));
            }
        }
    }
    // Cada objeto llega hasta donde empieza el siguiente.
    let fin = b.windows(9).rposition(|w| w == b"startxref")?;
    let xref = b[fin + 9..].split(|c| matches!(c, b'\r' | b'\n')).find_map(num)?;
    lugares.sort_by_key(|l| l.1);
    let mut out = b.get(..lugares.first()?.1)?.to_vec();
    let mut nuevos = Vec::new();
    for (i, (n, p, g)) in lugares.iter().enumerate() {
        if usados.contains(n) {
            nuevos.push((*n, out.len(), *g));
            out.extend(b.get(*p..lugares.get(i + 1).map_or(xref, |s| s.1))?);
        }
    }
    let inicio = out.len();
    nuevos.sort();
    out.extend(b"xref\r\n0 1\r\n0000000000 65535 f\r\n");
    for (n, p, g) in &nuevos {
        out.extend(format!("{n} 1\r\n{p:010} {g:05} n\r\n").into_bytes());
    }
    out.extend(b"trailer");
    out.extend(t);
    out.extend(format!("startxref\r\n{inicio}\r\n%%EOF\r\n").into_bytes());
    Some(out)
}

/// `b`: un PDF escrito por PDFium. `clave`: la que se pedira para abrirlo.
pub fn proteger(b: &[u8], clave: &str) -> Result<Vec<u8>, String> {
    let mal = || crate::i18n::tr("No se pudo cifrar este PDF").to_string();
    let clave_txt = &clave.as_bytes()[..clave.len().min(127)];
    if clave_txt.is_empty() {
        return Err(crate::i18n::tr("Escribe una contraseña").into());
    }
    // La llave de los datos es al azar; la contrasena solo la guarda bajo llave.
    let llave: [u8; 32] = azar()?;
    let guardar = |u: &[u8]| -> Result<(Vec<u8>, Vec<u8>), String> {
        let sales: [u8; 16] = azar()?;
        let v = [&huella(clave_txt, &sales[..8], u)[..], &sales].concat();
        let mut e = llave.to_vec();
        cbc::<aes::Aes256>(&huella(clave_txt, &sales[8..], u), [0; 16], &mut e);
        Ok((v, e))
    };
    let (u, ue) = guardar(&[])?;
    let (o, oe) = guardar(&u)?;
    let permisos = -4i32;
    let mut perms = [0u8; 16];
    perms[..4].copy_from_slice(&permisos.to_le_bytes());
    perms[4..8].fill(0xFF);
    perms[8..12].copy_from_slice(b"Tadb");
    perms[12..].copy_from_slice(&azar::<4>()?);
    cbc::<aes::Aes256>(&llave, [0; 16], &mut perms);

    let (lugares, t) = tabla(b).ok_or_else(mal)?;
    let lugar = |n: usize| lugares.iter().find(|l| l.0 == n).map(|l| l.1);
    let cuerpo = |p: usize| cuerpo(b, p);

    let mut out = b"%PDF-2.0\r\n%\xE2\xE3\xCF\xD3\r\n".to_vec();
    let mut nuevos = Vec::with_capacity(lugares.len() + 1);
    for (n, p, g) in &lugares {
        nuevos.push((*n, out.len(), *g));
        out.extend(format!("{n} {g} obj\r\n").into_bytes());
        let mut obj = Vec::new();
        let (i, flujo) = copiar(b, cuerpo(*p).ok_or_else(mal)?, &llave, &mut obj)?;
        if let Some((l, aparte)) = flujo {
            let l = if aparte { lugar(l).and_then(cuerpo).and_then(|c| b[c..].split(|c| blanco(*c)).find_map(num)).ok_or_else(mal)? } else { l };
            let mut a = i + 6;
            a += if b[a..].starts_with(b"\r\n") { 2 } else { 1 };
            let datos = cifrar(&llave, b.get(a..a + l).ok_or_else(mal)?)?;
            // El largo nuevo va al cierre del diccionario.
            let cierre = obj.windows(2).rposition(|w| w == b">>").ok_or_else(mal)?;
            obj.truncate(cierre);
            out.extend(obj);
            out.extend(format!("/Length {}>>stream\r\n", datos.len()).into_bytes());
            out.extend(datos);
            out.extend(b"\r\nendstream");
        } else {
            out.extend(obj);
        }
        out.extend(b"\r\nendobj\r\n");
    }
    let cifrado = nuevos.iter().map(|x| x.0).max().unwrap_or(0) + 1;
    nuevos.push((cifrado, out.len(), 0));
    let h = |d: &[u8]| String::from_utf8(hex(d)).unwrap_or_default();
    out.extend(format!("{cifrado} 0 obj\r\n<</Filter/Standard/V 5/R 6/Length 256/P {permisos}/CF<</StdCF<</CFM/AESV3/AuthEvent/DocOpen/Length 32>>>>/StmF/StdCF/StrF/StdCF/U{}/UE{}/O{}/OE{}/Perms{}>>\r\nendobj\r\n", h(&u), h(&ue), h(&o), h(&oe), h(&perms)).into_bytes());
    let inicio = out.len();
    nuevos.sort();
    out.extend(b"xref\r\n0 1\r\n0000000000 65535 f\r\n");
    for (n, p, g) in &nuevos {
        out.extend(format!("{n} 1\r\n{p:010} {g:05} n\r\n").into_bytes());
    }
    // El final conserva la raiz y los datos del documento, y suma el cifrado.
    let referencia = |k: &str| {
        let p = t.windows(k.len()).position(|w| w == k.as_bytes())? + k.len();
        let s = String::from_utf8_lossy(&t[p..]).into_owned();
        let mut q = s.split_ascii_whitespace();
        Some(format!("{k} {} {} R", q.next()?.parse::<u32>().ok()?, q.next()?.parse::<u32>().ok()?))
    };
    let id = h(&azar::<16>()?);
    out.extend(format!("trailer\r\n<<{}{}/Size {}/ID[{id}{id}]/Encrypt {cifrado} 0 R>>\r\nstartxref\r\n{inicio}\r\n%%EOF\r\n", referencia("/Root").ok_or_else(mal)?, referencia("/Info").unwrap_or_default(), cifrado + 1).into_bytes());
    Ok(out)
}

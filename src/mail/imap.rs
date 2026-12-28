//! Cliente IMAP4rev1 (RFC 3501, con UIDPLUS, MOVE, CONDSTORE, IDLE y las extensiones de Gmail).
//! Siempre lee con BODY.PEEK y EXAMINE: mirar un correo no lo marca como leido en el servidor.

use base64::Engine;

use super::mime;
use super::modelo::{Cifrado, Cuerpos, Nuevo, NuevoAdjunto, ParteTexto, Servidor, Tipo};
use super::red::{Linea, Res};
use crate::i18n::{fmt, tr};

/// Un valor de una respuesta.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Nil,
    Atomo(String),
    Texto(Vec<u8>),
    Lista(Vec<V>),
}

impl V {
    pub fn texto(&self) -> String {
        match self {
            V::Nil | V::Lista(_) => String::new(),
            V::Atomo(a) => a.clone(),
            V::Texto(t) => String::from_utf8_lossy(t).into_owned(),
        }
    }
    pub fn lista(&self) -> &[V] {
        if let V::Lista(l) = self { l } else { &[] }
    }
    fn num(&self) -> u64 {
        self.texto().parse().unwrap_or(0)
    }
}

/// Convierte una respuesta completa (con sus bloques dentro) en valores.
pub fn valores(b: &[u8]) -> Vec<V> {
    let mut i = 0;
    lista(b, &mut i, 0)
}

fn lista(b: &[u8], i: &mut usize, nivel: usize) -> Vec<V> {
    let mut v = Vec::new();
    while *i < b.len() {
        match b[*i] {
            b' ' | b'\r' | b'\n' => *i += 1,
            b')' => {
                *i += 1;
                if nivel > 0 {
                    return v;
                }
            }
            b'(' => {
                *i += 1;
                if nivel > 60 {
                    return v;
                }
                v.push(V::Lista(lista(b, i, nivel + 1)));
            }
            b'"' => {
                *i += 1;
                let mut t = Vec::new();
                while *i < b.len() && b[*i] != b'"' {
                    if b[*i] == b'\\' && *i + 1 < b.len() {
                        *i += 1;
                    }
                    t.push(b[*i]);
                    *i += 1;
                }
                *i += 1;
                v.push(V::Texto(t));
            }
            b'{' => {
                let Some(p) = b[*i..].iter().position(|c| *c == b'\n') else { return v };
                let desde = *i + p + 1;
                let hasta = (desde + numero(&b[*i + 1..])).min(b.len());
                v.push(V::Texto(b[desde..hasta].to_vec()));
                *i = hasta;
            }
            _ => {
                let ini = *i;
                // Los corchetes de «BODY[HEADER.FIELDS (…)]» son parte del nombre.
                let mut cor = 0i32;
                while *i < b.len() {
                    match b[*i] {
                        b'[' => cor += 1,
                        b']' => cor -= 1,
                        b' ' | b'(' | b')' if cor <= 0 => break,
                        b'\r' | b'\n' => break,
                        _ => {}
                    }
                    *i += 1;
                }
                let a = String::from_utf8_lossy(&b[ini..*i]).into_owned();
                v.push(if a.eq_ignore_ascii_case("NIL") { V::Nil } else { V::Atomo(a) });
            }
        }
    }
    v
}

fn numero(b: &[u8]) -> usize {
    b.iter().take_while(|c| c.is_ascii_digit()).take(10).fold(0usize, |n, c| n * 10 + (*c - b'0') as usize)
}

/// Largo del bloque anunciado al final de una linea: «{123}\r\n».
fn bloque(l: &[u8]) -> Option<usize> {
    let l = l.strip_suffix(b"\r\n").or_else(|| l.strip_suffix(b"\n"))?;
    let l = l.strip_suffix(b"}")?;
    let l = l.strip_suffix(b"+").unwrap_or(l);
    let i = l.iter().rposition(|c| *c == b'{')?;
    let n = &l[i + 1..];
    (!n.is_empty() && n.len() < 11 && n.iter().all(|c| c.is_ascii_digit())).then(|| numero(n))
}

/// Comillas para un argumento. Los saltos de linea se quitan: nadie puede colar otra orden.
fn comillas(s: &str) -> String {
    let t: String = s.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect();
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}

/// El nombre de una carpeta, como lo pide IMAP.
pub fn a_utf7(s: &str) -> String {
    let mut out = String::new();
    let mut junto: Vec<u8> = Vec::new();
    let cerrar = |j: &mut Vec<u8>, out: &mut String| {
        if !j.is_empty() {
            out.push_str(&format!("&{}-", base64::engine::general_purpose::STANDARD_NO_PAD.encode(&*j).replace('/', ",")));
            j.clear();
        }
    };
    for c in s.chars() {
        if (' '..='~').contains(&c) {
            cerrar(&mut junto, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            junto.extend(c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_be_bytes()));
        }
    }
    cerrar(&mut junto, &mut out);
    out
}

/// Nombres de carpeta: IMAP los manda en una variante de UTF-7.
pub fn utf7(s: &str) -> String {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    // Algunos servidores dejan bits sueltos al final.
    let b64 = GeneralPurpose::new(&base64::alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true).with_decode_padding_mode(DecodePaddingMode::Indifferent));
    let mut out = String::new();
    let mut r = s;
    while let Some(i) = r.find('&') {
        out.push_str(&r[..i]);
        let Some(f) = r[i..].find('-') else {
            out.push_str(&r[i..]);
            return out;
        };
        let c = &r[i + 1..i + f];
        if c.is_empty() {
            out.push('&');
        } else {
            match b64.decode(c.replace(',', "/")) {
                Ok(b) => out.push_str(&String::from_utf16_lossy(&b.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect::<Vec<_>>())),
                Err(_) => out.push_str(&r[i..i + f + 1]),
            }
        }
        r = &r[i + f + 1..];
    }
    out.push_str(r);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remota {
    pub remoto: String,
    pub nombre: String,
    pub tipo: Tipo,
}

/// Para que sirve una carpeta: lo que dice el servidor (RFC 6154) y si no, su nombre.
fn tipo_de(marcas: &[String], nombre: &str) -> Tipo {
    if nombre.eq_ignore_ascii_case("INBOX") {
        return Tipo::Entrada;
    }
    for (a, t) in [("\\Sent", Tipo::Enviados), ("\\Drafts", Tipo::Borradores), ("\\Trash", Tipo::Papelera), ("\\Junk", Tipo::Spam), ("\\Archive", Tipo::Archivados), ("\\All", Tipo::Archivados)] {
        if marcas.iter().any(|m| m.eq_ignore_ascii_case(a)) {
            return t;
        }
    }
    match nombre.rsplit('/').next().unwrap_or(nombre).to_lowercase().as_str() {
        "sent" | "sent items" | "sent messages" | "sent mail" | "enviados" | "elementos enviados" | "correo enviado" => Tipo::Enviados,
        "drafts" | "draft" | "borradores" => Tipo::Borradores,
        "trash" | "deleted" | "deleted items" | "deleted messages" | "bin" | "papelera" | "elementos eliminados" => Tipo::Papelera,
        "junk" | "spam" | "junk email" | "junk e-mail" | "bulk mail" | "correo no deseado" => Tipo::Spam,
        "archive" | "archives" | "archivo" | "archivados" | "all mail" => Tipo::Archivados,
        _ => Tipo::Otra,
    }
}

pub struct Imap {
    /// None solo mientras sube a TLS.
    l: Option<Linea>,
    n: u32,
    capaz: String,
    abierta: Option<(String, bool)>,
}

/// Estado de la carpeta abierta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Abierta {
    pub uidvalidity: i64,
    pub total: u64,
    pub proximo: u64,
    /// Sube con cada cambio de la carpeta (CONDSTORE). 0 si el servidor no lo dice.
    pub modseq: u64,
    /// Acepta palabras clave propias: sirve para guardar etiquetas.
    pub claves: bool,
}

impl Abierta {
    /// Si es igual a la de la vez pasada, en la carpeta no cambio nada. Vacia: no se puede saber.
    pub fn huella(&self) -> String {
        if self.modseq > 0 && self.proximo > 0 { format!("{}/{}/{}/{}", self.uidvalidity, self.modseq, self.proximo, self.total) } else { String::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marcas {
    pub uid: i64,
    pub leido: bool,
    pub importante: bool,
    pub respondido: bool,
    /// Etiquetas de Gmail o palabras clave.
    pub etiquetas: Vec<String>,
}

impl Imap {
    pub fn conectar(s: &Servidor) -> Res<Imap> {
        let mut l = Linea::conectar(s)?;
        let mut b = Vec::new();
        l.leer_linea(&mut b)?;
        if !b.to_ascii_uppercase().starts_with(b"* OK") {
            return Err(fmt("El servidor no acepta conexiones: {}", &[&String::from_utf8_lossy(&b).trim()]));
        }
        let mut i = Imap { l: Some(l), n: 0, capaz: String::new(), abierta: None };
        if s.cifrado == Cifrado::StartTls {
            i.orden("STARTTLS")?;
            i.l = Some(i.l.take().ok_or("TLS")?.cifrar()?);
        }
        i.capacidades()?;
        Ok(i)
    }

    fn capacidades(&mut self) -> Res<()> {
        let r = self.orden("CAPABILITY")?;
        self.capaz = r.iter().filter(|x| x.starts_with(b"* CAPABILITY")).map(|x| String::from_utf8_lossy(x).to_uppercase()).collect();
        Ok(())
    }
    pub fn puede(&self, c: &str) -> bool {
        self.capaz.split_whitespace().any(|x| x == c)
    }

    /// Manda una orden y junta las respuestas hasta su «OK». Cada respuesta trae sus bloques.
    pub fn orden(&mut self, o: &str) -> Res<Vec<Vec<u8>>> {
        self.orden_con(o, &[])
    }

    fn orden_con(&mut self, o: &str, datos: &[&[u8]]) -> Res<Vec<Vec<u8>>> {
        self.n += 1;
        let et = format!("V{}", self.n);
        let l = self.l.as_mut().ok_or("TLS")?;
        l.enviar(format!("{et} {o}\r\n").as_bytes())?;
        let mut v = Vec::new();
        let mut total = 0usize;
        let mut datos = datos.iter();
        loop {
            let mut r = Vec::new();
            loop {
                let ini = r.len();
                l.leer_linea(&mut r)?;
                match bloque(&r[ini..]) {
                    Some(n) => l.leer_bloque(n, &mut r)?,
                    None => break,
                }
            }
            if r.starts_with(b"+") {
                // Sin datos: OAuth rechazado. El detalle llega aqui y se contesta una linea vacia.
                let d = datos.next().copied().unwrap_or_default();
                l.enviar(d)?;
                // Si quedan bloques, este ya trae la continuacion de la orden con su fin de linea.
                if datos.len() == 0 {
                    l.enviar(b"\r\n")?;
                }
                continue;
            }
            if let Some(x) = r.strip_prefix(et.as_bytes()).filter(|x| x.first() == Some(&b' ')) {
                let t = String::from_utf8_lossy(x).trim().to_string();
                let (estado, resto) = t.split_once(' ').unwrap_or((&t, ""));
                if !estado.eq_ignore_ascii_case("OK") {
                    return Err(fmt("El servidor respondió: {}", &[&resto]));
                }
                v.push(r);
                return Ok(v);
            }
            total += r.len();
            if total > super::red::MAX_BLOQUE {
                return Err(tr("El servidor respondió algo que no se entiende.").into());
            }
            v.push(r);
        }
    }

    pub fn entrar(&mut self, usuario: &str, clave: &str) -> Res<()> {
        let mal = |_| tr("El servidor no aceptó el usuario o la contraseña. Gmail, Yahoo e iCloud piden una contraseña de aplicación, no la de siempre.").to_string();
        if self.puede("AUTH=PLAIN") {
            let t = base64::engine::general_purpose::STANDARD.encode(format!("\0{usuario}\0{clave}"));
            self.orden_con("AUTHENTICATE PLAIN", &[t.as_bytes()]).map_err(mal)?;
        } else if self.puede("LOGINDISABLED") {
            return Err(tr("El servidor no permite entrar con contraseña.").into());
        } else {
            self.orden(&format!("LOGIN {} {}", comillas(usuario), comillas(clave))).map_err(mal)?;
        }
        self.capacidades()
    }

    pub fn entrar_oauth(&mut self, usuario: &str, acceso: &str) -> Res<()> {
        self.orden(&format!("AUTHENTICATE XOAUTH2 {}", super::oauth::xoauth2(usuario, acceso))).map_err(|_| tr("La sesión venció. Vuelve a conectar la cuenta.").to_string())?;
        self.capacidades()
    }

    pub fn carpetas(&mut self) -> Res<Vec<Remota>> {
        let r = self.orden("LIST \"\" \"*\"")?;
        let mut v: Vec<Remota> = Vec::new();
        for x in r.iter().filter(|x| x.starts_with(b"* LIST ")) {
            let t = valores(&x[7..]);
            let (Some(m), Some(nom)) = (t.first(), t.get(2)) else { continue };
            let marcas: Vec<String> = m.lista().iter().map(V::texto).collect();
            if marcas.iter().any(|a| a.eq_ignore_ascii_case("\\Noselect") || a.eq_ignore_ascii_case("\\NonExistent")) {
                continue;
            }
            let remoto = nom.texto();
            let legible = utf7(&remoto);
            let sep = t[1].texto();
            // Adentro las subcarpetas se separan siempre con «/».
            let legible = if sep.is_empty() || sep == "/" { legible } else { legible.replace('/', "∕").replace(&sep, "/") };
            let corto = ["INBOX/", "[Gmail]/", "[Google Mail]/"].iter().find_map(|p| legible.strip_prefix(p)).unwrap_or(&legible).to_string();
            v.push(Remota { tipo: tipo_de(&marcas, &legible), nombre: corto, remoto });
        }
        // Una sola carpeta por funcion: si hay dos «enviados», la segunda es una carpeta comun.
        for t in [Tipo::Enviados, Tipo::Borradores, Tipo::Papelera, Tipo::Spam, Tipo::Archivados] {
            v.iter_mut().filter(|c| c.tipo == t).skip(1).for_each(|c| c.tipo = Tipo::Otra);
        }
        Ok(v)
    }

    pub fn abrir(&mut self, carpeta: &str, escribir: bool) -> Res<Abierta> {
        self.abierta = None;
        let r = self.orden(&format!("{} {}{}", if escribir { "SELECT" } else { "EXAMINE" }, comillas(carpeta), if self.puede("CONDSTORE") { " (CONDSTORE)" } else { "" }))?;
        let mut a = Abierta::default();
        for x in &r {
            let t = String::from_utf8_lossy(x);
            let dato = |k: &str| t.find(k).map(|p| t[p + k.len()..].bytes().take_while(u8::is_ascii_digit).fold(0u64, |n, c| n.wrapping_mul(10).wrapping_add((c - b'0') as u64)));
            a.uidvalidity = dato("[UIDVALIDITY ").map_or(a.uidvalidity, |n| n as i64);
            a.proximo = dato("[UIDNEXT ").unwrap_or(a.proximo);
            a.modseq = dato("[HIGHESTMODSEQ ").unwrap_or(a.modseq);
            a.claves |= t.contains("[PERMANENTFLAGS") && t.contains("\\*");
            let mut p = t.split_whitespace();
            if let (Some("*"), Some(n), Some("EXISTS")) = (p.next(), p.next(), p.next()) {
                a.total = n.parse().unwrap_or(0);
            }
        }
        self.abierta = Some((carpeta.into(), escribir));
        Ok(a)
    }

    /// Abre la carpeta si no estaba abierta ya.
    pub fn asegurar(&mut self, carpeta: &str, escribir: bool) -> Res<()> {
        if self.abierta.as_ref().is_some_and(|a| a.0 == carpeta && (a.1 || !escribir)) {
            return Ok(());
        }
        self.abrir(carpeta, escribir).map(|_| ())
    }

    /// Numeros de los mensajes que cumplen el criterio, de menor a mayor.
    pub fn buscar(&mut self, criterio: &str) -> Res<Vec<i64>> {
        let r = self.orden(&format!("UID SEARCH {criterio}"))?;
        Ok(numeros(&r))
    }

    fn pedir(&mut self, uids: &str, que: &str) -> Res<Vec<Vec<(String, V)>>> {
        let r = self.orden(&format!("UID FETCH {uids} ({que})"))?;
        Ok(r.iter()
            .filter(|x| x.starts_with(b"* "))
            .filter_map(|x| {
                let v = valores(&x[2..]);
                if !v.get(1)?.texto().eq_ignore_ascii_case("FETCH") {
                    return None;
                }
                Some(v.get(2)?.lista().chunks_exact(2).map(|p| (p[0].texto().to_uppercase(), p[1].clone())).collect())
            })
            .collect())
    }

    /// Busca en el servidor: cada par es una clave de IMAP («TEXT», «FROM») y lo que se busca.
    pub fn buscar_texto(&mut self, v: &[(&str, &str)], resto: &str) -> Res<Vec<i64>> {
        if v.iter().all(|x| x.1.is_ascii()) {
            let t: Vec<String> = v.iter().map(|(k, x)| format!("{k} {}", comillas(x))).chain((!resto.is_empty()).then(|| resto.to_string())).collect();
            return self.buscar(&t.join(" "));
        }
        // Con tildes el texto tiene que ir en bloques aparte.
        let mut o = String::from("UID SEARCH CHARSET UTF-8");
        let mut datos: Vec<Vec<u8>> = Vec::new();
        for (i, (k, x)) in v.iter().enumerate() {
            let x: String = x.chars().filter(|c| !c.is_control()).collect();
            let inicio = format!(" {k} {{{}}}", x.len());
            if i == 0 { o += &inicio } else if let Some(u) = datos.last_mut() { u.extend(inicio.bytes().chain(*b"\r\n")) }
            datos.push(x.into_bytes());
        }
        if let Some(u) = datos.last_mut().filter(|_| !resto.is_empty()) {
            u.extend(format!(" {resto}").bytes());
        }
        let d: Vec<&[u8]> = datos.iter().map(Vec::as_slice).collect();
        let r = self.orden_con(&o, &d)?;
        Ok(numeros(&r))
    }

    /// Los datos de cada mensaje, sin su contenido.
    pub fn cabeceras(&mut self, uids: &[i64]) -> Res<Vec<Nuevo>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let gmail = if self.puede("X-GM-EXT-1") { " X-GM-THRID X-GM-LABELS" } else { "" };
        let r = self.pedir(&conjunto(uids), &format!("UID FLAGS INTERNALDATE RFC822.SIZE{gmail} BODYSTRUCTURE BODY.PEEK[HEADER.FIELDS (FROM TO CC BCC REPLY-TO SUBJECT DATE MESSAGE-ID IN-REPLY-TO REFERENCES LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST)]"))?;
        Ok(r.into_iter().filter_map(|f| nuevo(&f)).collect())
    }

    /// Leido e importante de los mensajes desde `desde`.
    pub fn marcas(&mut self, desde: i64) -> Res<Vec<Marcas>> {
        let r = self.pedir(&format!("{desde}:*"), if self.puede("X-GM-EXT-1") { "UID FLAGS X-GM-LABELS" } else { "UID FLAGS" })?;
        Ok(r.iter()
            .filter_map(|f| {
                let uid = f.iter().find(|x| x.0 == "UID")?.1.num() as i64;
                let b = banderas(f);
                (uid >= desde).then_some(Marcas { uid, ..b })
            })
            .collect())
    }

    /// Una parte del mensaje tal como viaja (sin decodificar). None si ya no esta en el servidor.
    pub fn parte(&mut self, uid: i64, parte: &str) -> Res<Option<Vec<u8>>> {
        if !parte.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(tr("El servidor respondió algo que no se entiende.").into());
        }
        let r = self.pedir(&uid.to_string(), &format!("UID BODY.PEEK[{parte}]"))?;
        Ok(r.into_iter().flatten().find(|x| x.0.starts_with("BODY[")).and_then(|x| match x.1 {
            V::Texto(t) => Some(t),
            _ => None,
        }))
    }

    pub fn marcar(&mut self, uids: &[i64], marca: &str, si: bool) -> Res<()> {
        self.orden(&format!("UID STORE {} {}FLAGS.SILENT ({marca})", conjunto(uids), if si { '+' } else { '-' })).map(|_| ())
    }
    /// Pone o quita una etiqueta: de las de Gmail o, en los demas, una palabra clave (ver `palabra`).
    pub fn etiquetar(&mut self, uids: &[i64], nombre: &str, si: bool) -> Res<()> {
        if self.puede("X-GM-EXT-1") {
            return self.orden(&format!("UID STORE {} {}X-GM-LABELS.SILENT ({})", conjunto(uids), if si { '+' } else { '-' }, comillas(&a_utf7(nombre)))).map(|_| ());
        }
        self.marcar(uids, nombre, si)
    }

    pub fn crear_carpeta(&mut self, remoto: &str) -> Res<()> {
        self.orden(&format!("CREATE {}", comillas(remoto)))?;
        // Muchos programas solo muestran las suscritas.
        let _ = self.orden(&format!("SUBSCRIBE {}", comillas(remoto)));
        Ok(())
    }
    pub fn renombrar_carpeta(&mut self, de: &str, a: &str) -> Res<()> {
        self.abierta = None;
        self.orden(&format!("RENAME {} {}", comillas(de), comillas(a)))?;
        let _ = self.orden(&format!("SUBSCRIBE {}", comillas(a)));
        Ok(())
    }
    pub fn borrar_carpeta(&mut self, remoto: &str) -> Res<()> {
        self.abierta = None;
        let _ = self.orden(&format!("UNSUBSCRIBE {}", comillas(remoto)));
        self.orden(&format!("DELETE {}", comillas(remoto))).map(|_| ())
    }
    /// Con que separa las subcarpetas este servidor.
    pub fn separador(&mut self) -> Res<String> {
        let r = self.orden("LIST \"\" \"\"")?;
        Ok(r.iter().find(|x| x.starts_with(b"* LIST ")).and_then(|x| valores(&x[7..]).get(1).map(V::texto)).filter(|s| !s.is_empty()).unwrap_or_else(|| "/".into()))
    }

    /// Espera novedades en la carpeta abierta (RFC 2177). Devuelve si hubo alguna antes de `hasta`.
    pub fn esperar(&mut self, hasta: std::time::Instant, parar: &dyn Fn() -> bool) -> Res<bool> {
        self.n += 1;
        let et = format!("V{}", self.n);
        let l = self.l.as_mut().ok_or("TLS")?;
        l.enviar(format!("{et} IDLE\r\n").as_bytes())?;
        let (mut b, mut hubo, mut lista) = (Vec::new(), false, false);
        while !hubo && !parar() && std::time::Instant::now() < hasta {
            if !l.esperar_linea(std::time::Duration::from_secs(2), &mut b)? {
                continue;
            }
            let t = String::from_utf8_lossy(&b).to_uppercase();
            b.clear();
            if t.starts_with(&et) {
                return Err(fmt("El servidor respondió: {}", &[&t.trim()]));
            }
            lista |= t.starts_with('+');
            hubo = t.starts_with("* ") && ["EXISTS", "EXPUNGE", "FETCH"].iter().any(|k| t.contains(k));
        }
        if !lista && !hubo {
            return Err(tr("El servidor no respondió a tiempo.").into());
        }
        l.enviar(b"DONE\r\n")?;
        loop {
            let mut b = Vec::new();
            l.leer_linea(&mut b)?;
            if b.starts_with(et.as_bytes()) {
                return Ok(hubo);
            }
            hubo |= String::from_utf8_lossy(&b).to_uppercase().contains("EXISTS");
        }
    }

    /// Mueve mensajes. Devuelve (numero viejo, numero en la carpeta nueva), si el servidor lo dice.
    pub fn mover(&mut self, uids: &[i64], destino: &str) -> Res<Vec<(i64, i64)>> {
        let c = conjunto(uids);
        if self.puede("MOVE") {
            let r = self.orden(&format!("UID MOVE {c} {}", comillas(destino)))?;
            return Ok(copyuid(&r));
        }
        let r = self.orden(&format!("UID COPY {c} {}", comillas(destino)))?;
        self.borrar(uids)?;
        Ok(copyuid(&r))
    }

    /// Borra un mensaje del servidor. Sin UIDPLUS queda marcado como borrado: un EXPUNGE a secas
    /// se llevaria tambien los que haya marcado otro programa.
    pub fn borrar(&mut self, uids: &[i64]) -> Res<()> {
        self.marcar(uids, "\\Deleted", true)?;
        if self.puede("UIDPLUS") {
            self.orden(&format!("UID EXPUNGE {}", conjunto(uids)))?;
        }
        Ok(())
    }

    /// Deja un correo en una carpeta. Devuelve su numero, si el servidor lo dice.
    pub fn agregar(&mut self, carpeta: &str, marcas: &str, correo: &[u8]) -> Res<Option<i64>> {
        let r = self.orden_con(&format!("APPEND {} ({marcas}) {{{}}}", comillas(carpeta), correo.len()), &[correo])?;
        Ok(r.iter().find_map(|x| {
            let t = String::from_utf8_lossy(x);
            let p = t.find("[APPENDUID ")?;
            t[p + 11..].split([' ', ']']).nth(1)?.parse().ok()
        }))
    }

    pub fn viva(&mut self) -> bool {
        self.orden("NOOP").is_ok()
    }
}

/// «1:5,9» en vez de «1,2,3,4,5,9».
pub fn conjunto(uids: &[i64]) -> String {
    let mut v = uids.to_vec();
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j { v[i].to_string() } else { format!("{}:{}", v[i], v[j]) });
        i = j + 1;
    }
    out.join(",")
}

fn numeros(r: &[Vec<u8>]) -> Vec<i64> {
    let mut v: Vec<i64> = r.iter().filter(|x| x.starts_with(b"* SEARCH")).flat_map(|x| String::from_utf8_lossy(&x[8..]).split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<_>>()).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// «1:3,9» en numeros. El orden se respeta: COPYUID empareja uno a uno.
fn abrir_conjunto(t: &str) -> Vec<i64> {
    let mut v = Vec::new();
    for p in t.split(',') {
        let (a, b) = p.split_once(':').unwrap_or((p, p));
        let (Ok(a), Ok(b)) = (a.parse::<i64>(), b.parse::<i64>()) else { continue };
        v.extend((a.min(b)..=a.max(b)).take(100_000));
    }
    v
}

fn copyuid(r: &[Vec<u8>]) -> Vec<(i64, i64)> {
    r.iter()
        .find_map(|x| {
            let t = String::from_utf8_lossy(x);
            let p = t.find("[COPYUID ")?;
            let mut q = t[p + 9..].split([' ', ']']).skip(1);
            let (a, b) = (abrir_conjunto(q.next()?), abrir_conjunto(q.next()?));
            (a.len() == b.len()).then(|| a.into_iter().zip(b).collect())
        })
        .unwrap_or_default()
}

/// Una etiqueta como palabra clave de IMAP: solo letras y numeros sencillos.
pub fn palabra(n: &str) -> String {
    let t: String = a_utf7(n).chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '&' | '+' | ',' | '$') { c } else { '_' }).collect();
    if t.is_empty() { "_".into() } else { t }
}

fn banderas(f: &[(String, V)]) -> Marcas {
    let g = |k: &str| f.iter().find(|x| x.0 == k).map(|x| x.1.lista().iter().map(V::texto).collect::<Vec<_>>());
    let m = g("FLAGS").unwrap_or_default();
    let hay = |k: &str| m.iter().any(|x| x.eq_ignore_ascii_case(k));
    let etiquetas = match g("X-GM-LABELS") {
        Some(v) => v.into_iter().filter(|x| !x.starts_with('\\')).map(|x| utf7(&x)).collect(),
        // Las que empiezan con $ o hablan de spam las ponen los programas, no las personas.
        None => m.iter().filter(|x| !x.starts_with(['\\', '$']) && !["junk", "nonjunk", "notjunk", "old"].contains(&x.to_lowercase().as_str())).cloned().collect(),
    };
    Marcas { uid: 0, leido: hay("\\Seen"), importante: hay("\\Flagged"), respondido: hay("\\Answered"), etiquetas }
}

fn nuevo(f: &[(String, V)]) -> Option<Nuevo> {
    let g = |k: &str| f.iter().find(|x| x.0 == k).map(|x| &x.1);
    let uid = g("UID")?.num();
    let V::Texto(cab) = &f.iter().find(|x| x.0.starts_with("BODY[HEADER"))?.1 else { return None };
    let mut n = mime::cabeceras(cab);
    n.remoto = uid.to_string();
    let b = banderas(f);
    (n.leido, n.importante, n.respondido, n.etiquetas) = (b.leido, b.importante, b.respondido, b.etiquetas);
    n.hilo = g("X-GM-THRID").map(V::texto).unwrap_or_default();
    n.tam = g("RFC822.SIZE").map(V::num).unwrap_or(0);
    if let Some(d) = g("INTERNALDATE").and_then(|d| mime::fecha_interna(&d.texto())) {
        // La fecha del correo la escribe quien lo manda. Si viene del futuro, vale la de llegada.
        if n.fecha <= 0 || n.fecha > d + 2 * 86_400 {
            n.fecha = d;
        }
    }
    if let Some(e) = g("BODYSTRUCTURE") {
        let baja = std::mem::take(&mut n.cuerpo.baja);
        (n.cuerpo, n.adjuntos) = estructura(e);
        n.cuerpo.baja = baja;
    }
    Some(n)
}

/// Que partes tiene un correo: el texto, el HTML y los adjuntos.
pub fn estructura(v: &V) -> (Cuerpos, Vec<NuevoAdjunto>) {
    let (mut c, mut a) = (Cuerpos::default(), Vec::new());
    recorrer(v, "", &mut c, &mut a, 0);
    (c, a)
}

fn params(v: Option<&V>) -> Vec<(String, String)> {
    v.map(|v| v.lista().chunks_exact(2).map(|p| (p[0].texto().to_lowercase(), p[1].texto())).collect()).unwrap_or_default()
}

fn recorrer(v: &V, pref: &str, c: &mut Cuerpos, a: &mut Vec<NuevoAdjunto>, nivel: usize) {
    let l = v.lista();
    if l.is_empty() || nivel > 30 {
        return;
    }
    if matches!(l[0], V::Lista(_)) {
        for (i, x) in l.iter().take_while(|x| matches!(x, V::Lista(_))).enumerate() {
            let hijo = if pref.is_empty() { (i + 1).to_string() } else { format!("{pref}.{}", i + 1) };
            recorrer(x, &hijo, c, a, nivel + 1);
        }
        return;
    }
    let parte = if pref.is_empty() { "1".to_string() } else { pref.to_string() };
    let g = |i: usize| l.get(i).map(V::texto).unwrap_or_default().to_lowercase();
    let (tipo, sub) = (g(0), g(1));
    let p = params(l.get(2));
    let (codif, tam) = (g(5), l.get(6).map(V::num).unwrap_or(0));
    // La disposicion es una lista («attachment» («filename» …)); su lugar depende del tipo.
    let disp = l.iter().skip(7).map(V::lista).find(|x| matches!(x, [V::Texto(t), V::Nil | V::Lista(_)] if t.eq_ignore_ascii_case(b"attachment") || t.eq_ignore_ascii_case(b"inline")));
    let dp = params(disp.and_then(|d| d.get(1)));
    let es_adjunto = disp.is_some_and(|d| d[0].texto().eq_ignore_ascii_case("attachment"));
    let nombre = mime::nombre_adjunto(&dp, "filename").or_else(|| mime::nombre_adjunto(&p, "name"));
    if tipo == "text" && (sub == "plain" || sub == "html") && !es_adjunto && nombre.is_none() {
        let hueco = if sub == "html" { &mut c.html } else { &mut c.texto };
        if hueco.is_none() {
            let juego = p.iter().find(|x| x.0 == "charset").map(|x| x.1.clone()).unwrap_or_default();
            *hueco = Some(ParteTexto { parte, juego, codif, tam });
            return;
        }
    }
    let nombre = nombre.unwrap_or_else(|| {
        let ext = match sub.as_str() {
            "plain" => "txt",
            "rfc822" => "eml",
            s => s.split(['-', '+', '.']).next_back().filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or("dat"),
        };
        format!("{} {parte}.{ext}", tr("Adjunto"))
    });
    // En base64 viajan 4 bytes por cada 3 (y los fines de linea).
    let real = if codif == "base64" { tam * 73 / 100 } else { tam };
    let cid = l.get(3).map(V::texto).unwrap_or_default().trim_matches(['<', '>', ' ']).to_string();
    a.push(NuevoAdjunto { parte, nombre, tipo: format!("{tipo}/{sub}"), codif, tam: real, cid });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn respuestas() {
        let v = valores(b"12 FETCH (UID 7 FLAGS (\\Seen) BODY[1] {5}\r\nho)la X NIL)\r\n");
        assert_eq!(v[2].lista()[5], V::Texto(b"ho)la".to_vec()));
        assert_eq!(v[2].lista()[7], V::Nil);
        assert_eq!(bloque(b"* 1 FETCH (BODY[] {42}\r\n"), Some(42));
        assert_eq!(bloque(b"* OK {no}\r\n"), None);
        assert_eq!(conjunto(&[5, 1, 2, 3, 9]), "1:3,5,9");
        assert_eq!(comillas("a\"b\r\nV2 DELETE"), "\"a\\\"bV2 DELETE\"");
        assert_eq!(copyuid(&[b"V3 OK [COPYUID 33 12,14:15 99:101] listo\r\n".to_vec()]), [(12, 99), (14, 100), (15, 101)]);
        let b = banderas(&[("FLAGS".into(), valores(b"(\\Seen \\Answered Trabajo $Forwarded NonJunk)")[0].clone())]);
        assert!(b.leido && b.respondido && !b.importante && b.etiquetas == ["Trabajo"]);
    }

    #[test]
    fn nombres_de_carpeta() {
        assert_eq!(utf7("Entw&APw-rfe"), "Entwürfe");
        assert_eq!(utf7("A &- B"), "A & B");
        for n in ["Entwürfe", "A & B", "日本語 x", "Año/Nuevo 😀"] {
            assert_eq!(utf7(&a_utf7(n)), n);
        }
        assert_eq!(tipo_de(&["\\Sent".into()], "Cualquiera"), Tipo::Enviados);
        assert_eq!(tipo_de(&[], "INBOX/Papelera"), Tipo::Papelera);
        assert_eq!(tipo_de(&[], "Facturas"), Tipo::Otra);
    }

    #[test]
    fn partes() {
        let e = valores(b"(((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"QUOTED-PRINTABLE\" 120 4 NIL NIL NIL)(\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"BASE64\" 900 20 NIL NIL NIL) \"ALTERNATIVE\")(\"APPLICATION\" \"PDF\" (\"NAME\" \"x.pdf\") NIL NIL \"BASE64\" 4000 NIL (\"ATTACHMENT\" (\"FILENAME\" \"=?UTF-8?Q?Informe_a=C3=B1o.pdf?=\")) NIL) \"MIXED\")");
        let (c, a) = estructura(&e[0]);
        assert_eq!(c.texto.unwrap().parte, "1.1");
        assert_eq!(c.html.unwrap().parte, "1.2");
        assert_eq!((a[0].parte.as_str(), a[0].nombre.as_str(), a[0].tam), ("2", "Informe año.pdf", 2920));
        let (c, a) = estructura(&valores(b"(\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 10 1)")[0]);
        assert_eq!((c.texto.unwrap().parte.as_str(), a.len()), ("1", 0));
    }
}

//! Leer y armar correos (MIME). El formato lo entienden `mail-parser` y `mail-builder`; aqui se
//! junta con lo que entrega IMAP, que manda cada parte suelta y sin decodificar.

use mail_parser::{DateTime, HeaderForm, MessageParser};

use super::modelo::{Borrador, Firma, Nuevo, ParteTexto};
use super::rico::{enlace_valido, escapar};
use super::red::Res;
use crate::i18n::{fmt, tr};

/// Lo mas largo que se guarda de un texto o un HTML.
pub const MAX_TEXTO: usize = 2 << 20;

fn lista(l: Option<mail_parser::AddressList<'_>>) -> String {
    l.map(|l| {
        l.mailboxes()
            .filter_map(|m| {
                let d = m.address()?;
                Some(match m.name().map(str::trim).filter(|n| !n.is_empty() && *n != d) {
                    Some(n) => format!("{} <{d}>", n.replace([',', ';', '<', '>', '"'], " ").split_whitespace().collect::<Vec<_>>().join(" ")),
                    None => d.to_string(),
                })
            })
            .collect::<Vec<_>>()
            .join(", ")
    })
    .unwrap_or_default()
}

/// Sin saltos ni caracteres de control (que podrian desordenar la lista o esconder el nombre real).
pub fn una_linea(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn cabeceras(b: &[u8]) -> Nuevo {
    let mut v = b.to_vec();
    if !v.ends_with(b"\r\n\r\n") {
        v.extend_from_slice(b"\r\n");
    }
    let mut n = Nuevo::default();
    let Some(m) = MessageParser::new().parse(&v) else { return n };
    if let Some(f) = m.from().and_then(|f| f.first()) {
        n.de_nombre = una_linea(f.name().unwrap_or_default());
        n.de_dir = una_linea(f.address().unwrap_or_default());
    }
    n.responder_a = lista(m.reply_to());
    n.para = lista(m.to());
    n.cc = lista(m.cc());
    n.cco = lista(m.bcc());
    n.asunto = una_linea(m.subject().unwrap_or_default());
    n.msgid = m.message_id().unwrap_or_default().to_string();
    let mut refs: Vec<String> = m.references().map(|r| r.iter().map(str::to_string).collect()).unwrap_or_default();
    for r in m.in_reply_to().into_iter().flat_map(|r| r.iter().map(str::to_string).collect::<Vec<_>>()) {
        if !refs.contains(&r) {
            refs.push(r);
        }
    }
    n.refs = refs.join(" ");
    n.fecha = m.date().map(|d| d.to_timestamp()).unwrap_or(0);
    let g = |k: &str| cabecera_cruda(b, k);
    n.cuerpo.baja = baja(&g("List-Unsubscribe"), &g("List-Unsubscribe-Post"));
    n
}

/// El valor de una cabecera tal como viene, uniendo las lineas partidas.
fn cabecera_cruda(b: &[u8], nombre: &str) -> String {
    let t = String::from_utf8_lossy(&b[..b.len().min(256 << 10)]);
    let mut v = String::new();
    let mut dentro = false;
    for l in t.lines() {
        if l.is_empty() {
            break;
        }
        if dentro && l.starts_with([' ', '\t']) {
            v.push_str(l);
        } else {
            dentro = l.split_once(':').is_some_and(|x| x.0.trim().eq_ignore_ascii_case(nombre)) && v.is_empty();
            if dentro {
                v.push_str(l.split_once(':').map_or("", |x| x.1));
            }
        }
    }
    una_linea(&v)
}

/// Junta las dos cabeceras de baja en un solo texto.
pub fn baja(donde: &str, post: &str) -> String {
    let d = donde.trim();
    if d.is_empty() || d.len() > 4000 { String::new() } else if post.to_lowercase().contains("one-click") { format!("1 {d}") } else { d.into() }
}

/// «17-Jul-1996 02:44:25 -0700» (INTERNALDATE).
pub fn fecha_interna(t: &str) -> Option<i64> {
    let (d, h) = t.trim().split_once(' ')?;
    DateTime::parse_rfc822(&format!("{} {h}", d.replace('-', " "))).map(|d| d.to_timestamp())
}

/// El nombre de un adjunto, en cualquiera de las formas en que puede venir escrito.
pub fn nombre_adjunto(params: &[(String, String)], clave: &str) -> Option<String> {
    let mios: Vec<_> = params.iter().filter(|p| p.0 == clave || p.0.starts_with(&format!("{clave}*"))).collect();
    if mios.is_empty() {
        return None;
    }
    let mut c = String::from("Content-Disposition: attachment");
    for (k, v) in &mios {
        let v = una_linea(v);
        let k = k.replacen(clave, "filename", 1);
        if k.ends_with('*') { c.push_str(&format!(";\r\n {k}={v}")) } else { c.push_str(&format!(";\r\n {k}=\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))) }
    }
    c.push_str("\r\n\r\n");
    let m = MessageParser::new().parse(c.as_bytes())?;
    let n = m.parts().next()?.attachment_name()?.to_string();
    // «=?UTF-8?Q?…?=» entre comillas no es estandar, pero es lo que manda medio mundo.
    let n = if n.contains("=?") { decodificar(&n) } else { n };
    Some(una_linea(&n)).filter(|n| !n.is_empty())
}

fn decodificar(t: &str) -> String {
    let b = format!(" {t}\r\n");
    HeaderForm::Text.parse(b.as_bytes()).value().as_text().unwrap_or(t).to_string()
}

fn sintetico(tipo: &str, juego: &str, codif: &str, datos: &[u8]) -> Vec<u8> {
    let limpio = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '+')).collect::<String>();
    let mut v = format!("Content-Type: {tipo}; charset=\"{}\"\r\nContent-Transfer-Encoding: {}\r\n\r\n", limpio(juego), limpio(codif)).into_bytes();
    v.extend_from_slice(datos);
    v
}

/// Texto de una parte tal como llego de IMAP.
pub fn texto_parte(p: &ParteTexto, html: bool, datos: &[u8]) -> String {
    let v = sintetico(if html { "text/html" } else { "text/plain" }, if p.juego.is_empty() { "utf-8" } else { &p.juego }, &p.codif, datos);
    let t = MessageParser::new().parse(&v).and_then(|m| m.parts().next().and_then(|p| p.text().map(|t| t.into_owned()))).unwrap_or_default();
    recortar(t.replace("\r\n", "\n").replace('\0', ""))
}

pub fn recortar(mut t: String) -> String {
    if t.len() > MAX_TEXTO {
        let mut i = MAX_TEXTO;
        while !t.is_char_boundary(i) {
            i -= 1;
        }
        t.truncate(i);
        t.push('…');
    }
    t
}

/// Los bytes de un adjunto. Decodifica y revisa que venga entero.
pub fn bytes_parte(codif: &str, datos: &[u8]) -> Vec<u8> {
    let v = sintetico("application/octet-stream", "", codif, datos);
    MessageParser::new().parse(&v).and_then(|m| m.parts().next().map(|p| p.decoded().into_owned())).unwrap_or_default()
}

pub fn html_a_texto(h: &str) -> String {
    // Las lineas en blanco seguidas (tablas de maquetacion) se reducen a una.
    let mut out = String::new();
    let mut vacias = 0;
    for l in mail_parser::html_to_text(h).lines() {
        let l = l.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\u{200b}' | '\u{200c}' | '\u{feff}' | '\u{34f}' | '\u{ad}'));
        if l.is_empty() {
            vacias += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if vacias > 0 { "\n\n" } else { "\n" });
        }
        vacias = 0;
        out.push_str(l);
    }
    out
}

/// Primeras palabras, para la lista.
pub fn vista(t: &str) -> String {
    una_linea(&t.lines().filter(|l| !l.trim_start().starts_with('>')).take(12).collect::<Vec<_>>().join(" ")).chars().take(160).collect()
}

/// «Ana <ana@x.cl>, beto@y.cl» en partes: (nombre, direccion).
pub fn direcciones(t: &str) -> Vec<(String, String)> {
    t.split([',', ';'])
        .filter_map(|p| {
            let p = una_linea(p);
            if p.is_empty() {
                return None;
            }
            Some(match p.rsplit_once('<') {
                Some((n, d)) => (n.trim().trim_matches('"').to_string(), d.trim_end_matches('>').trim().to_string()),
                None => (String::new(), p),
            })
        })
        .collect()
}

/// Un archivo que va con el correo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pieza {
    pub nombre: String,
    pub tipo: String,
    /// Content-ID: con el, el propio correo muestra la imagen.
    pub cid: String,
    pub datos: Vec<u8>,
}

/// Todos los destinatarios, revisados.
pub fn destinatarios(b: &Borrador) -> Res<Vec<String>> {
    let mut v: Vec<String> = Vec::new();
    for d in [&b.para, &b.cc, &b.cco].iter().flat_map(|t| direcciones(t)) {
        if !super::smtp::direccion_valida(&d.1) {
            return Err(fmt("«{}» no es una dirección de correo.", &[&d.1]));
        }
        if !v.iter().any(|x| x.eq_ignore_ascii_case(&d.1)) {
            v.push(d.1);
        }
    }
    if v.is_empty() { Err(tr("Falta el destinatario.").into()) } else { Ok(v) }
}

pub const CID_FIRMA: &str = "firma@vantel.mail";

pub fn firma_html(f: &Firma) -> String {
    let mut h = String::from("<div class=\"vantel_firma\"><br>");
    if !f.cuerpo.vacio() {
        h += &f.cuerpo.a_html();
    }
    if !f.imagen.is_empty() {
        let i = format!("<img src=\"cid:{CID_FIRMA}\" alt=\"\" style=\"max-width:320px\">");
        h += &if enlace_valido(&f.enlace) { format!("<div><a href=\"{}\">{i}</a></div>", escapar(&f.enlace)) } else { format!("<div>{i}</div>") };
    }
    h + "</div>"
}

/// El cuerpo completo: lo escrito, la firma y el mensaje citado tal como llego.
pub fn cuerpo_html(b: &Borrador, f: Option<&Firma>) -> String {
    let mut h = b.cuerpo.a_html();
    h += &f.map(firma_html).unwrap_or_default();
    if !b.cita.is_empty() {
        h += &format!("<br><div class=\"vantel_cita gmail_quote\">{}</div>", b.cita);
    }
    format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head><body>{h}</body></html>")
}

/// Arma el correo: texto y HTML juntos, las imagenes que muestra y los adjuntos. Los de copia oculta no
/// aparecen en el: van solo en el sobre. `oculta`: deja la copia oculta escrita, para un borrador.
pub fn armar(b: &Borrador, nombre: &str, direccion: &str, firma: Option<&Firma>, piezas: Vec<Pieza>, fecha: i64, oculta: bool) -> Res<Vec<u8>> {
    use mail_builder::headers::address::Address;
    use mail_builder::mime::{BodyPart, MimePart};
    let dir = |t: &str| -> Address<'static> {
        direcciones(t).into_iter().map(|(n, d)| if n.is_empty() { Address::from(d) } else { (n, d).into() }).collect::<Vec<_>>().into()
    };
    let mut m = mail_builder::MessageBuilder::new().from((nombre.to_string(), direccion.to_string())).subject(una_linea(&b.asunto)).message_id(b.msgid.clone()).date(fecha);
    if !direcciones(&b.para).is_empty() {
        m = m.to(dir(&b.para));
    }
    if !direcciones(&b.cc).is_empty() {
        m = m.cc(dir(&b.cc));
    }
    if oculta && !direcciones(&b.cco).is_empty() {
        m = m.bcc(dir(&b.cco));
    }
    if !b.responde_a.is_empty() {
        m = m.in_reply_to(b.responde_a.clone());
        let mut refs: Vec<String> = b.refs.split_whitespace().map(str::to_string).collect();
        refs.retain(|r| *r != b.responde_a);
        refs.push(b.responde_a.clone());
        // Con hilos larguisimos basta el principio y lo ultimo.
        if refs.len() > 20 {
            refs.drain(1..refs.len() - 19);
        }
        m = m.references(refs);
    }
    let html = cuerpo_html(b, firma);
    let mut texto = b.cuerpo.a_texto();
    if let Some(f) = firma.filter(|f| !f.cuerpo.vacio()) {
        texto += &format!("\n\n-- \n{}", f.cuerpo.a_texto());
    }
    if !b.cita.is_empty() {
        texto += &format!("\n\n{}", html_a_texto(&b.cita).lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"));
    }
    let alterna = MimePart::new("multipart/alternative", BodyPart::Multipart(vec![MimePart::new("text/plain", BodyPart::Text(texto.into())), MimePart::new("text/html", BodyPart::Text(html.into()))]));
    let parte = |p: Pieza| {
        let x = MimePart::new(p.tipo, BodyPart::Binary(p.datos.into()));
        if p.cid.is_empty() { x.attachment(una_linea(&p.nombre)) } else { x.inline().cid(p.cid) }
    };
    let (dentro, fuera): (Vec<Pieza>, Vec<Pieza>) = piezas.into_iter().partition(|p| !p.cid.is_empty());
    let mut cuerpo = alterna;
    if !dentro.is_empty() {
        cuerpo = MimePart::new("multipart/related", BodyPart::Multipart([cuerpo].into_iter().chain(dentro.into_iter().map(parte)).collect()));
    }
    if !fuera.is_empty() {
        cuerpo = MimePart::new("multipart/mixed", BodyPart::Multipart([cuerpo].into_iter().chain(fuera.into_iter().map(parte)).collect()));
    }
    m.body(cuerpo).write_to_vec().map_err(|e| e.to_string())
}

/// Lee un archivo de la persona para adjuntarlo.
pub fn pieza_de_archivo(r: &str) -> Res<Pieza> {
    let p = std::path::Path::new(r);
    let datos = std::fs::read(p).map_err(|_| fmt("No se pudo leer «{}».", &[&r]))?;
    let nombre = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // La respuesta a una invitacion se anuncia como tal: asi el otro calendario la anota sola.
    let tipo = if nombre.ends_with(".ics") && datos.windows(12).any(|w| w == b"METHOD:REPLY") { "text/calendar; method=REPLY; charset=utf-8" } else { tipo_mime(&nombre) };
    Ok(Pieza { tipo: tipo.into(), nombre, cid: String::new(), datos })
}

/// Archivos que al abrirlos ejecutan algo: se pueden guardar, pero Mail no los abre.
pub fn peligroso(n: &str) -> bool {
    const X: &[&str] = &["exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp", "msix", "appx", "jar", "lnk", "url", "reg", "cpl", "dll", "sys", "inf", "scf", "iso", "img", "vhd", "vhdx", "chm", "gadget", "application", "appref-ms", "settingcontent-ms", "library-ms", "search-ms", "msc", "xll", "one", "docm", "xlsm", "pptm", "dotm", "xltm", "xlam", "ppam", "svg", "htm", "html", "xhtml", "mht", "mhtml", "diagcab", "theme", "website", "py", "pyw"];
    X.contains(&n.trim_end_matches(['.', ' ']).rsplit('.').next().unwrap_or("").to_lowercase().as_str())
}

pub fn tipo_mime(n: &str) -> &'static str {
    match n.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "zip" => "application/zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "ics" => "text/calendar; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn leer_cabeceras() {
        let n = cabeceras("From: =?UTF-8?Q?Jos=C3=A9?= <jose@x.cl>\r\nTo: ana@y.cl, \"Beto, S.\" <b@z.cl>\r\nSubject: =?utf-8?b?SG9sYSDDsQ==?=\r\nDate: Sat, 20 Nov 2021 14:22:01 -0800\r\nMessage-ID: <a@b>\r\nIn-Reply-To: <c@d>\r\n\r\n".as_bytes());
        assert_eq!((n.de_nombre.as_str(), n.de_dir.as_str(), n.asunto.as_str()), ("José", "jose@x.cl", "Hola ñ"));
        assert_eq!((n.fecha, n.msgid.as_str(), n.refs.as_str()), (1_637_446_921, "a@b", "c@d"));
        assert_eq!(direcciones(&n.para), vec![(String::new(), "ana@y.cl".into()), ("Beto S.".into(), "b@z.cl".into())]);
        assert_eq!(fecha_interna("17-Jul-1996 02:44:25 -0700"), Some(837_596_665));
    }

    #[test]
    fn partes_sueltas() {
        let p = ParteTexto { juego: "iso-8859-1".into(), codif: "quoted-printable".into(), ..Default::default() };
        assert_eq!(texto_parte(&p, false, b"Caf=E9"), "Café");
        assert_eq!(bytes_parte("base64", b"AAEC\r\nAwQF\r\n"), [0, 1, 2, 3, 4, 5]);
        assert_eq!(nombre_adjunto(&[("filename*".into(), "UTF-8''a%C3%B1o.pdf".into())], "filename").as_deref(), Some("año.pdf"));
        assert_eq!(html_a_texto("<style>x</style><p>Hola</p><p></p><p>&ntilde;</p>"), "Hola\nñ");
    }

    #[test]
    fn armar_sin_delatar_la_copia_oculta() {
        use super::super::rico::Rico;
        let mut cuerpo = Rico::de_texto("ñandú\n.punto");
        cuerpo.aplicar(0..6, |e| e.negrita = true);
        let b = Borrador { para: "Ana <ana@x.cl>".into(), cco: "oculto@x.cl".into(), asunto: "Hola\r\nBcc: otro@x.cl".into(), cuerpo, cita: "<table><tr><td>Original <img src=\"cid:foto@x\"></td></tr></table>".into(), responde_a: "c@d".into(), refs: "a@d".into(), msgid: "yo@x.cl".into(), ..Default::default() };
        let f = Firma { cuerpo: Rico::de_texto("Yo, gerente"), imagen: vec![1, 2, 3], enlace: "https://x.cl".into(), ..Default::default() };
        let p = |n: &str, cid: &str| Pieza { nombre: n.into(), tipo: "image/png".into(), cid: cid.into(), datos: vec![9; 100] };
        let m = armar(&b, "Yo", "yo@x.cl", Some(&f), vec![p("", CID_FIRMA), p("", "foto@x"), p("año.png", "")], 1_800_000_000, false).unwrap();
        let t = String::from_utf8_lossy(&m).to_string();
        assert!(!t.contains("oculto@x.cl") && !t.lines().any(|l| l.starts_with("Bcc")), "{t}");
        assert_eq!(destinatarios(&b).unwrap(), ["ana@x.cl", "oculto@x.cl"]);
        // Ida y vuelta por otro lector: nada se rompe por el camino.
        let l = MessageParser::new().parse(&m).unwrap();
        assert_eq!((l.subject(), l.message_id(), l.date().unwrap().to_timestamp()), (Some("Hola Bcc: otro@x.cl"), Some("yo@x.cl"), 1_800_000_000));
        let partes: Vec<String> = l.parts().filter_map(|p| p.text().map(|t| t.replace("\r\n", "\n"))).collect();
        assert!(partes.iter().any(|t| t.contains("<b>ñandú</b>") && t.contains("<table><tr><td>Original") && t.contains("cid:firma@vantel.mail")), "{partes:?}");
        assert!(partes.iter().any(|t| t.starts_with("ñandú") && t.contains("-- \nYo, gerente") && t.contains("> Original")));
        assert_eq!(t.matches("Content-ID: <").count(), 2);
        assert!(t.contains("References: <a@d>") && t.contains("multipart/related") && t.contains("multipart/mixed"));
        assert!(String::from_utf8_lossy(&armar(&b, "", "yo@x.cl", None, vec![], 0, true).unwrap()).contains("oculto@x.cl"));
        assert!(destinatarios(&Borrador { para: "mal".into(), ..Default::default() }).is_err());
        assert!(peligroso("Factura.pdf.exe") && peligroso("x.JS") && !peligroso("informe.pdf"));
    }
}

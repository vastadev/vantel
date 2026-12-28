//! Pruebas de punta a punta contra servidores simulados en este equipo (IMAP, SMTP y JMAP). El de IMAP
//! anota cada orden: asi se comprueba que limpiar no le pide nada al servidor.

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use serde_json::{json, Value};

use super::almacen::{heredar, nombre_seguro, Almacen, Consulta, Filtro, Marca};
use super::filtros::{Accion, Campo, Condicion, Modo as ModoRegla, Regla};
use super::imap::Remota;
use super::modelo::*;
use super::motor::{Como, Motor, Orden};
use super::retencion::*;
use super::rico::Rico;

#[derive(Default, Clone)]
struct Carta {
    uid: i64,
    marcas: HashSet<String>,
    asunto: String,
    de: String,
    texto: String,
    html: Option<String>,
    adjunto: Option<Vec<u8>>,
    dias: i64,
    msgid: String,
    refs: String,
}

#[derive(Default)]
struct Buzon {
    cajas: BTreeMap<String, Vec<Carta>>,
    ordenes: Vec<String>,
    proximo: i64,
    validez: i64,
    modseq: i64,
    enviados: Vec<(Vec<String>, String)>,
    /// El SMTP recibe el correo y corta sin contestar.
    corta: bool,
    /// El SMTP esta ocupado.
    ocupado: bool,
    /// Milisegundos que tarda el IMAP en cada orden.
    lento: u64,
    /// El IMAP rechaza los cambios.
    terco: bool,
}
type B = Arc<Mutex<Buzon>>;

fn b64(d: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(d)
}

impl Buzon {
    fn meter(&mut self, caja: &str, c: Carta) -> i64 {
        self.proximo += 1;
        self.modseq += 1;
        let uid = self.proximo;
        let msgid = if c.msgid.is_empty() { format!("{uid}@y.cl") } else { c.msgid.clone() };
        let de = if c.de.is_empty() { "Ana <ana@y.cl>".into() } else { c.de.clone() };
        self.cajas.entry(caja.into()).or_default().push(Carta { uid, msgid, de, ..c });
        uid
    }
    fn poner(&mut self, caja: &str, asunto: &str, texto: &str, adjunto: Option<Vec<u8>>, dias: i64) -> i64 {
        self.meter(caja, Carta { asunto: asunto.into(), texto: texto.into(), adjunto, dias, ..Default::default() })
    }
}

fn servir(atender: impl Fn(TcpStream) + Send + Sync + 'static) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = l.local_addr().unwrap().port();
    let f = Arc::new(atender);
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let f = f.clone();
            std::thread::spawn(move || f(s));
        }
    });
    p
}

fn en(conj: &str, uid: i64, max: i64) -> bool {
    conj.split(',').any(|p| match p.split_once(':') {
        Some((a, b)) => {
            let (a, b) = (a.parse::<i64>().unwrap(), if b == "*" { max } else { b.parse().unwrap() });
            uid >= a.min(b) && uid <= a.max(b)
        }
        None => p.parse() == Ok(uid),
    })
}

fn fecha(dias: i64) -> String {
    mail_parser::DateTime::from_timestamp(ahora() - dias * DIA).to_rfc822()
}

/// Un servidor IMAP chico, pero que contesta como uno de verdad.
fn imap(b: B) -> u16 {
    servir(move |s| {
        let mut w = s.try_clone().unwrap();
        let mut r = BufReader::new(s);
        let _ = w.write_all(b"* OK listo\r\n");
        let mut caja = String::new();
        loop {
            let mut l = String::new();
            if r.read_line(&mut l).unwrap_or(0) == 0 {
                return;
            }
            let l = l.trim_end().to_string();
            let (et, o) = l.split_once(' ').unwrap();
            let comillas = |t: &str| t.rsplit('"').nth(1).unwrap_or("").to_string();
            if o == "IDLE" {
                // Avisa cuando el buzon cambia, como un servidor de verdad.
                let antes = b.lock().unwrap().modseq;
                let _ = w.write_all(b"+ espera\r\n");
                for _ in 0..400 {
                    std::thread::sleep(Duration::from_millis(25));
                    if b.lock().unwrap().modseq != antes {
                        let _ = w.write_all(b"* 9 EXISTS\r\n");
                        break;
                    }
                }
                let mut d = String::new();
                let _ = r.read_line(&mut d);
                let _ = w.write_all(format!("{et} OK fin\r\n").as_bytes());
                continue;
            }
            let pausa = b.lock().unwrap().lento;
            std::thread::sleep(Duration::from_millis(pausa));
            let mut b = b.lock().unwrap();
            if !o.starts_with("AUTHENTICATE") {
                b.ordenes.push(o.to_string());
            }
            let mut out: Vec<u8> = Vec::new();
            let mut fin = "OK hecho".to_string();
            let cambia = ["UID STORE", "UID MOVE", "UID EXPUNGE"].iter().any(|k| o.starts_with(k));
            if o == "CAPABILITY" {
                out.extend(b"* CAPABILITY IMAP4rev1 AUTH=PLAIN UIDPLUS MOVE CONDSTORE IDLE\r\n");
            } else if o == "AUTHENTICATE PLAIN" {
                let _ = w.write_all(b"+ \r\n");
                let mut c = String::new();
                let _ = r.read_line(&mut c);
                if c.trim() != b64(b"\0yo@x.cl\0clave") {
                    fin = "NO mal".into();
                }
            } else if o == "LIST \"\" \"\"" {
                out.extend(b"* LIST (\\Noselect) \"/\" \"\"\r\n");
            } else if o.starts_with("LIST") {
                let propias: Vec<String> = b.cajas.keys().filter(|k| !["INBOX", "Sent", "Trash", "Archivo", "Drafts"].contains(&k.as_str())).cloned().collect();
                for (n, m) in [("INBOX", ""), ("Sent", "\\Sent"), ("Trash", "\\Trash"), ("Archivo", "\\Archive"), ("Drafts", "\\Drafts")].into_iter().chain(propias.iter().map(|p| (p.as_str(), ""))) {
                    out.extend(format!("* LIST (\\HasNoChildren {m}) \"/\" \"{n}\"\r\n").bytes());
                }
            } else if o.starts_with("EXAMINE") || o.starts_with("SELECT") {
                caja = comillas(o);
                let n = b.cajas.get(&caja).map_or(0, Vec::len);
                out.extend(format!("* {n} EXISTS\r\n* OK [UIDVALIDITY {}] x\r\n* OK [UIDNEXT {}] x\r\n* OK [HIGHESTMODSEQ {}] x\r\n* OK [PERMANENTFLAGS (\\Seen \\*)] x\r\n", b.validez, b.proximo + 1, b.modseq).bytes());
            } else if let Some(c) = o.strip_prefix("UID SEARCH ") {
                let v = b.cajas.entry(caja.clone()).or_default();
                let max = v.iter().map(|c| c.uid).max().unwrap_or(0);
                let t = comillas(c);
                let u: Vec<String> = v
                    .iter()
                    .filter(|x| if let Some(c) = c.strip_prefix("UID ") { en(c, x.uid, max) } else if c.starts_with("HEADER Message-ID") { x.msgid == t } else if c.starts_with("TEXT") { x.texto.contains(&t) || x.asunto.contains(&t) } else { true })
                    .map(|c| c.uid.to_string())
                    .collect();
                out.extend(format!("* SEARCH {}\r\n", u.join(" ")).bytes());
            } else if let Some(c) = o.strip_prefix("UID FETCH ") {
                let (conj, que) = c.split_once(' ').unwrap();
                let v = b.cajas.entry(caja.clone()).or_default();
                let max = v.iter().map(|c| c.uid).max().unwrap_or(0);
                for (i, x) in v.iter().enumerate().filter(|x| en(conj, x.1.uid, max)) {
                    let m = x.marcas.iter().cloned().collect::<Vec<_>>().join(" ");
                    let (txt, htm) = (b64(x.texto.as_bytes()), x.html.as_ref().map(|h| b64(h.as_bytes())));
                    let adj = x.adjunto.as_ref().map(|a| b64(a));
                    if que.contains("HEADER") {
                        let h = format!("From: {}\r\nTo: yo@x.cl\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: <{}>\r\n{}\r\n", x.de, x.asunto, fecha(x.dias), x.msgid, if x.refs.is_empty() { String::new() } else { format!("References: <{}>\r\n", x.refs) });
                        let t = format!("(\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"BASE64\" {} 1 NIL NIL NIL)", txt.len());
                        let t = htm.as_ref().map_or(t.clone(), |h| format!("({t}(\"TEXT\" \"HTML\" (\"CHARSET\" \"utf-8\") NIL NIL \"BASE64\" {} 1 NIL NIL NIL) \"ALTERNATIVE\")", h.len()));
                        // Con diseño, el adjunto es una imagen que el propio correo muestra.
                        let a = if htm.is_some() { "\"IMAGE\" \"PNG\" NIL \"<foto@y>\" NIL \"BASE64\" {} NIL (\"INLINE\" NIL) NIL NIL" } else { "\"APPLICATION\" \"PDF\" NIL NIL NIL \"BASE64\" {} NIL (\"ATTACHMENT\" (\"FILENAME\" \"../informe.pdf\")) NIL NIL" };
                        let e = adj.as_ref().map_or(t.clone(), |d| format!("({t}({}) \"MIXED\")", a.replace("{}", &d.len().to_string())));
                        out.extend(format!("* {} FETCH (UID {} FLAGS ({m}) INTERNALDATE \"17-Jul-2036 02:44:25 -0700\" RFC822.SIZE 900 BODYSTRUCTURE {e} BODY[HEADER.FIELDS (FROM)] {{{}}}\r\n{h})\r\n", i + 1, x.uid, h.len()).bytes());
                    } else if let Some(p) = que.split("PEEK[").nth(1) {
                        let d = match p.trim_end_matches([')', ']']) {
                            "2" if adj.is_some() => adj.unwrap_or_default(),
                            "2" | "1.2" => htm.unwrap_or_default(),
                            _ => txt,
                        };
                        out.extend(format!("* {} FETCH (UID {} BODY[1] {{{}}}\r\n{d})\r\n", i + 1, x.uid, d.len()).bytes());
                    } else {
                        out.extend(format!("* {} FETCH (UID {} FLAGS ({m}))\r\n", i + 1, x.uid).bytes());
                    }
                }
            } else if cambia && b.terco {
                fin = "NO no quiero".into();
            } else if let Some(c) = o.strip_prefix("UID STORE ") {
                let p: Vec<&str> = c.split(' ').collect();
                let m = p[2].trim_matches(['(', ')']).to_string();
                for x in b.cajas.entry(caja.clone()).or_default().iter_mut().filter(|x| en(p[0], x.uid, i64::MAX)) {
                    if p[1].starts_with('+') { x.marcas.insert(m.clone()) } else { x.marcas.remove(&m) };
                }
            } else if let Some(c) = o.strip_prefix("UID MOVE ") {
                let conj = c.split(' ').next().unwrap().to_string();
                let v = b.cajas.entry(caja.clone()).or_default();
                let (van, quedan): (Vec<Carta>, Vec<Carta>) = std::mem::take(v).into_iter().partition(|x| en(&conj, x.uid, i64::MAX));
                *v = quedan;
                let (mut de, mut a) = (Vec::new(), Vec::new());
                for mut x in van {
                    b.proximo += 1;
                    de.push(x.uid.to_string());
                    x.uid = b.proximo;
                    a.push(x.uid.to_string());
                    b.cajas.entry(comillas(o)).or_default().push(x);
                }
                out.extend(format!("* OK [COPYUID 1 {} {}] movido\r\n", de.join(","), a.join(",")).bytes());
            } else if let Some(c) = o.strip_prefix("UID EXPUNGE ") {
                b.cajas.entry(caja.clone()).or_default().retain(|x| !en(c, x.uid, i64::MAX));
            } else if o.starts_with("CREATE") {
                b.cajas.entry(comillas(o)).or_default();
            } else if o.starts_with("RENAME") {
                let p: Vec<&str> = o.split('"').collect();
                let v = b.cajas.remove(p[1]).unwrap_or_default();
                b.cajas.insert(p[3].into(), v);
            } else if o.starts_with("DELETE") {
                b.cajas.remove(&comillas(o));
            } else if o.starts_with("APPEND") {
                let n: usize = o.rsplit('{').next().unwrap().trim_end_matches('}').parse().unwrap();
                let _ = w.write_all(b"+ dale\r\n");
                let mut d = vec![0; n + 2];
                let _ = r.read_exact(&mut d);
                let m = super::mime::cabeceras(&d);
                let u = b.meter(&comillas(o), Carta { asunto: m.asunto, msgid: m.msgid, de: "Yo <yo@x.cl>".into(), texto: String::from_utf8_lossy(&d).into_owned(), ..Default::default() });
                fin = format!("OK [APPENDUID 7 {u}] hecho");
            }
            b.modseq += cambia as i64;
            out.extend(format!("{et} {fin}\r\n").bytes());
            drop(b);
            if w.write_all(&out).is_err() {
                return;
            }
        }
    })
}

fn smtp(b: B) -> u16 {
    servir(move |s| {
        let mut w = s.try_clone().unwrap();
        let mut r = BufReader::new(s);
        let _ = w.write_all(b"220 hola\r\n");
        let mut para = Vec::new();
        loop {
            let mut l = String::new();
            if r.read_line(&mut l).unwrap_or(0) == 0 {
                return;
            }
            let l = l.trim_end();
            let resp = if l.starts_with("EHLO") {
                "250-hola\r\n250 AUTH PLAIN LOGIN"
            } else if l.starts_with("AUTH") {
                "235 ok"
            } else if l.starts_with("MAIL") && b.lock().unwrap().ocupado {
                "451 vuelve despues"
            } else if let Some(d) = l.strip_prefix("RCPT TO:") {
                if d.contains("nadie") {
                    "550 no existe"
                } else {
                    para.push(d.trim_matches(['<', '>']).to_string());
                    "250 ok"
                }
            } else if l == "DATA" {
                let _ = w.write_all(b"354 dale\r\n");
                let mut t = String::new();
                loop {
                    let mut x = String::new();
                    if r.read_line(&mut x).unwrap_or(0) == 0 || x == ".\r\n" {
                        break;
                    }
                    t.push_str(&x);
                }
                let mut b = b.lock().unwrap();
                b.enviados.push((std::mem::take(&mut para), t));
                if b.corta {
                    return;
                }
                "250 ok"
            } else {
                "250 ok"
            };
            let _ = w.write_all(format!("{resp}\r\n").as_bytes());
        }
    })
}

struct Banco {
    m: Arc<Motor>,
    b: B,
    cuenta: i64,
    dir: PathBuf,
}
impl Drop for Banco {
    fn drop(&mut self) {
        self.m.cerrar();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn carpeta(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vantel-mail-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Las pruebas no tocan el Programador de tareas ni muestran avisos.
fn motor(dir: &std::path::Path) -> Arc<Motor> {
    let m = Motor::abrir(dir).unwrap();
    m.mudo.store(true, Relaxed);
    m
}

impl Banco {
    fn nuevo(n: &str) -> Banco {
        let dir = carpeta(n);
        let b: B = Arc::new(Mutex::new(Buzon { validez: 7, proximo: 10, ..Default::default() }));
        let s = |puerto| Servidor { host: "127.0.0.1".into(), puerto, cifrado: Cifrado::Ninguno };
        let m = motor(&dir);
        let c = Cuenta { espacio: 1, nombre: "Yo".into(), direccion: "yo@x.cl".into(), con: Conexion { imap: s(imap(b.clone())), smtp: s(smtp(b.clone())), usuario: "yo@x.cl".into(), ..Default::default() }, ..Default::default() };
        let cuenta = m.al().guardar_cuenta(&c, Some(&Secreto { clave: "clave".into(), ..Default::default() })).unwrap();
        Banco { m, b, cuenta, dir }
    }
    /// Atiende todo lo que haya en cola, aqui mismo y sin hilos. Devuelve los errores.
    fn todo(&self) -> Vec<String> {
        while self.m.en_cola() > 0 {
            self.m.atender(Duration::from_millis(10));
        }
        self.m.estado().avisos.drain(..).filter(|a| a.1).map(|a| a.0).collect()
    }
    fn hacer(&self, o: Orden) -> Vec<String> {
        let c = if matches!(o, Orden::Medir | Orden::Previa { .. } | Orden::Limpiar { .. } | Orden::Vaciar(_) | Orden::Mantenimiento) { 0 } else { self.cuenta };
        self.m.pedir(c, o);
        self.todo()
    }
    fn sincronizar(&self) {
        self.hacer(Orden::Sincronizar { completa: true });
        assert_eq!(self.m.al().cuentas()[0].error, "");
    }
    fn consulta(&self, f: Filtro, busca: &str, hilos: bool) -> Vec<Resumen> {
        self.m.al().lista(&Consulta { filtro: f, cuentas: None, rapidos: Default::default(), busca: busca.into(), hilos, max: 999 })
    }
    fn lista(&self, t: Tipo) -> Vec<Resumen> {
        self.consulta(Filtro::Tipo(t), "", false)
    }
    fn id(&self, t: Tipo, asunto: &str) -> i64 {
        self.lista(t).iter().find(|m| m.asunto == asunto).unwrap_or_else(|| panic!("{asunto}")).id
    }
    fn mensaje(&self, id: i64) -> Mensaje {
        self.m.al().mensaje(id).unwrap()
    }
    fn reglas(&self, f: impl FnOnce(&mut Reglas)) {
        let mut r = self.m.al().reglas();
        f(&mut r);
        self.m.al().guardar_reglas(&r).unwrap();
    }
    fn ordenes(&self) -> Vec<String> {
        std::mem::take(&mut self.b.lock().unwrap().ordenes)
    }
    fn borrador(&self, para: &str) -> Borrador {
        Borrador { cuenta: self.cuenta, para: para.into(), asunto: "Hola".into(), cuerpo: Rico::de_texto(".punto\nfin"), ..Default::default() }
    }
    fn enviar(&self, b: &Borrador, cuando: i64) -> (i64, Vec<String>) {
        let id = self.m.al().guardar_borrador(b).unwrap();
        self.m.pedir_envio(self.cuenta, id, cuando);
        let mut e = self.todo();
        e.extend(self.despachar());
        (id, e)
    }
    fn despachar(&self) -> Vec<String> {
        let v = self.m.al().por_enviar();
        v.into_iter().for_each(|(id, c)| self.m.pedir(c, Orden::Enviar(id)));
        self.todo()
    }
}

fn politica(r: &mut Reglas, c: Categoria) -> &mut Politica {
    r.general.entry(c).or_default()
}

#[test]
fn recibir_leer_y_sincronizar() {
    let t = Banco::nuevo("recibir");
    let (u1, u2) = {
        let mut b = t.b.lock().unwrap();
        (b.poner("INBOX", "Hola", "Primer mensaje ñ", None, 3), b.poner("INBOX", "Factura", "Va adjunta", Some(vec![7; 3000]), 1))
    };
    t.sincronizar();
    let l = t.lista(Tipo::Entrada);
    assert_eq!(l.iter().map(|m| m.asunto.as_str()).collect::<Vec<_>>(), ["Factura", "Hola"]);
    assert_eq!((l[1].vista.as_str(), l[0].adjuntos, l[0].de.as_str()), ("Primer mensaje ñ", 1, "Ana"));
    // Leer no marca nada en el servidor; marcarlo si.
    assert!(t.b.lock().unwrap().cajas["INBOX"].iter().all(|c| c.marcas.is_empty()));
    t.m.marcar(&[l[1].id], Marca::Leido, true);
    assert!(t.todo().is_empty());
    assert!(t.b.lock().unwrap().cajas["INBOX"][0].marcas.contains("\\Seen"));
    // Lo que cambia en otra parte llega: uno se borra y al otro le ponen estrella.
    {
        let mut b = t.b.lock().unwrap();
        let v = b.cajas.get_mut("INBOX").unwrap();
        v.retain(|c| c.uid != u1);
        v[0].marcas.insert("\\Flagged".into());
        b.poner("INBOX", "Nuevo", "x", None, 0);
    }
    t.sincronizar();
    let l = t.lista(Tipo::Entrada);
    assert_eq!(l.iter().map(|m| (m.asunto.as_str(), m.importante)).collect::<Vec<_>>(), [("Nuevo", false), ("Factura", true)]);
    assert_eq!(t.mensaje(l[1].id).remoto, u2.to_string());
    // Si nada cambio, no se pide nada mas que abrir la carpeta.
    t.ordenes();
    t.sincronizar();
    assert!(!t.ordenes().iter().any(|o| o.starts_with("UID")), "una carpeta igual no se vuelve a leer");
    // El servidor renumera la carpeta: se vuelve a leer, sin repetir.
    t.b.lock().unwrap().validez = 8;
    t.sincronizar();
    assert_eq!(t.lista(Tipo::Entrada).len(), 2);
}

#[test]
fn buscar_con_indice() {
    let t = Banco::nuevo("buscar");
    {
        let mut b = t.b.lock().unwrap();
        b.poner("INBOX", "Factura de diciembre", "El camión llegó a Ñuñoa", Some(vec![7; 3000]), 40);
        b.meter("INBOX", Carta { asunto: "Oferta".into(), texto: "camiones baratos".into(), de: "Tienda <ventas@tienda.cl>".into(), dias: 1, ..Default::default() });
        b.poner("Trash", "Camion viejo", "camion", None, 1);
    }
    t.sincronizar();
    let n = |q: &str| t.consulta(Filtro::Tipo(Tipo::Entrada), q, false).into_iter().map(|m| m.asunto).collect::<Vec<_>>();
    // Sin tildes y por el comienzo de la palabra; la papelera no estorba.
    assert_eq!(n("camion"), ["Oferta", "Factura de diciembre"]);
    assert_eq!(n("nunoa"), ["Factura de diciembre"]);
    assert_eq!(n("camion in:trash"), ["Camion viejo"]);
    assert_eq!(n("camion -de:tienda"), ["Factura de diciembre"]);
    assert_eq!(n("de:ventas@tienda.cl OR archivo:informe"), ["Oferta", "Factura de diciembre"]);
    assert_eq!(n("tiene:adjunto older_than:1m"), ["Factura de diciembre"]);
    assert_eq!(n("\"baratos camiones\""), Vec::<String>::new());
    for raro in ["%", "'", "\"", "*", "a AND", "NEAR("] {
        n(raro);
    }
    // El indice sigue a los datos: lo que se limpia deja de encontrarse.
    let id = t.id(Tipo::Entrada, "Oferta");
    t.m.al().quitar_mensaje(id).unwrap();
    assert_eq!(n("camion"), ["Factura de diciembre"]);
    // Lo que no esta aqui se puede buscar en el servidor.
    t.hacer(Orden::Buscar("baratos".into()));
    assert_eq!(n("baratos"), ["Oferta"]);
}

#[test]
fn conversaciones() {
    let t = Banco::nuevo("hilos");
    {
        let mut b = t.b.lock().unwrap();
        let c = |a: &str, id: &str, r: &str, dias| Carta { asunto: a.into(), msgid: id.into(), refs: r.into(), dias, texto: a.into(), ..Default::default() };
        // Llegan desordenados: la respuesta antes que el original, y otro que une los dos.
        b.meter("INBOX", c("Re: Asado", "b@y", "a@y", 2));
        b.meter("INBOX", c("Otra cosa", "z@y", "", 5));
        b.meter("INBOX", c("Asado", "a@y", "", 3));
        b.meter("Sent", c("Re: Asado (yo)", "c@y", "b@y", 1));
    }
    t.sincronizar();
    let l = t.consulta(Filtro::Tipo(Tipo::Entrada), "", true);
    assert_eq!(l.iter().map(|m| (m.asunto.as_str(), m.cuantos)).collect::<Vec<_>>(), [("Re: Asado", 2), ("Otra cosa", 1)]);
    let ids = t.m.al().hilo(l[0].id);
    let h: Vec<String> = ids.into_iter().map(|i| t.mensaje(i).asunto).collect();
    assert_eq!(h, ["Asado", "Re: Asado", "Re: Asado (yo)"], "con lo enviado, y en orden");
    assert_eq!(t.lista(Tipo::Entrada).len(), 3);
    // El mismo mensaje en dos carpetas se ve una vez.
    t.b.lock().unwrap().meter("Archivo", Carta { asunto: "Asado".into(), msgid: "a@y".into(), ..Default::default() });
    t.sincronizar();
    assert_eq!(t.m.al().hilo(l[0].id).len(), 3);
}

#[test]
fn cambios_sin_conexion() {
    let t = Banco::nuevo("cola");
    for i in 0..3 {
        t.b.lock().unwrap().poner("INBOX", &format!("M{i}"), "x", None, i);
    }
    t.sincronizar();
    let id = |n: &str| t.id(Tipo::Entrada, n);
    let (a, b, c) = (id("M0"), id("M1"), id("M2"));
    // Sin atender la cola es como no tener red: aqui se ve al tiro y alla todavia no.
    let antes = t.m.mover_a(&[a, b], Tipo::Archivados);
    t.m.marcar(&[c], Marca::Leido, true);
    assert_eq!((t.lista(Tipo::Entrada).len(), t.lista(Tipo::Archivados).len()), (1, 2));
    assert_eq!(t.b.lock().unwrap().cajas["INBOX"].len(), 3);
    // Deshacer antes de que salga anula el pedido; un cambio contrario, tambien.
    t.m.mover(&antes[..1]);
    t.m.marcar(&[c], Marca::Leido, false);
    assert!(t.mensaje(a).remoto.parse::<i64>().is_ok());
    assert_eq!(t.m.al().operaciones(t.cuenta), 2);
    t.ordenes();
    assert!(t.todo().is_empty());
    assert_eq!(t.ordenes().iter().filter(|o| o.starts_with("UID MOVE")).count(), 1);
    let k = |n: &str| t.b.lock().unwrap().cajas.get(n).map_or(0, Vec::len);
    assert_eq!((k("INBOX"), k("Archivo"), t.m.al().operaciones(t.cuenta)), (2, 1, 0));
    // Sigue siendo el mismo mensaje, y sincronizar no lo repite.
    t.sincronizar();
    assert_eq!((t.lista(Tipo::Archivados)[0].id, t.lista(Tipo::Archivados).len(), t.lista(Tipo::Entrada).len()), (b, 1, 2));
    // Mientras un cambio espera, lo que diga el servidor no lo pisa.
    t.m.marcar(&[a], Marca::Importante, true);
    t.b.lock().unwrap().terco = true;
    t.m.pedir(t.cuenta, Orden::Sincronizar { completa: true });
    t.todo();
    assert!(t.mensaje(a).importante);
    // Si lo rechaza una y otra vez, se deshace aqui en vez de mentir.
    t.m.mover_a(&[a], Tipo::Papelera);
    for _ in 0..8 {
        t.hacer(Orden::Cola);
    }
    assert_eq!(t.m.al().operaciones(t.cuenta), 0);
    assert_eq!((t.lista(Tipo::Papelera).len(), t.lista(Tipo::Entrada).len()), (0, 2));
}

#[test]
fn eliminar_solo_si_se_pide() {
    let t = Banco::nuevo("eliminar");
    t.b.lock().unwrap().poner("INBOX", "Uno", "x", None, 1);
    t.sincronizar();
    let id = t.id(Tipo::Entrada, "Uno");
    t.m.marcar(&[id], Marca::Fijado, true);
    t.m.mover_a(&[id], Tipo::Papelera);
    assert!(t.todo().is_empty());
    assert!(t.lista(Tipo::Papelera)[0].fijado);
    // Borrarlo del servidor deja la copia fijada, que ya no se puede volver a pedir.
    t.m.eliminar(&[id]);
    t.todo();
    assert!(t.b.lock().unwrap().cajas["Trash"].is_empty());
    assert!(t.mensaje(id).remoto.starts_with("local-"));
    t.m.mover_a(&[id], Tipo::Entrada);
    assert_eq!(t.todo().len(), 1);
}

#[test]
fn etiquetas_y_carpetas() {
    let t = Banco::nuevo("etiquetas");
    let u = t.b.lock().unwrap().poner("INBOX", "Uno", "x", None, 1);
    t.sincronizar();
    let id = t.id(Tipo::Entrada, "Uno");
    t.m.etiquetar(&[id], "Niños", true);
    t.todo();
    assert!(t.b.lock().unwrap().cajas["INBOX"][0].marcas.contains("Ni&APE-os"), "{:?}", t.b.lock().unwrap().cajas["INBOX"][0].marcas);
    assert_eq!(t.consulta(Filtro::Etiqueta("Niños".into()), "", true).len(), 1);
    // La quitan y ponen otra desde el telefono.
    {
        let mut b = t.b.lock().unwrap();
        b.cajas.get_mut("INBOX").unwrap()[0].marcas = HashSet::from(["Trabajo".to_string()]);
        b.modseq += 1;
    }
    t.sincronizar();
    assert_eq!((t.consulta(Filtro::Etiqueta("Niños".into()), "", true).len(), t.consulta(Filtro::Etiqueta("Trabajo".into()), "", true).len()), (0, 1));
    // Carpetas: crear, llevar algo, cambiar el nombre sin volver a bajar, y no borrar si tiene correos.
    assert!(t.hacer(Orden::CrearCarpeta("Clientes/Ñandú".into())).is_empty());
    let f = t.m.al().carpetas().into_iter().find(|c| c.nombre == "Clientes/Ñandú").unwrap();
    t.m.mover(&[(id, f.id)]);
    t.todo();
    assert!(t.hacer(Orden::RenombrarCarpeta(f.id, "Viejos".into())).is_empty());
    let g = t.m.al().carpeta(f.id).unwrap();
    assert_eq!((g.nombre.as_str(), t.mensaje(id).carpeta), ("Clientes/Viejos", f.id));
    assert_eq!(t.hacer(Orden::BorrarCarpeta(f.id)).len(), 1);
    t.m.mover_a(&[id], Tipo::Entrada);
    t.todo();
    assert!(t.hacer(Orden::BorrarCarpeta(f.id)).is_empty());
    assert!(t.m.al().carpeta(f.id).is_none());
    let e = t.m.al().carpeta_tipo(t.cuenta, Tipo::Entrada).unwrap().id;
    assert_eq!(t.hacer(Orden::BorrarCarpeta(e)).len(), 1, "las del sistema no se tocan");
    let _ = u;
}

#[test]
fn reglas_pospuestos_y_seguimiento() {
    let t = Banco::nuevo("reglas");
    t.b.lock().unwrap().poner("INBOX", "Boleta vieja", "x", None, 9);
    t.sincronizar();
    let c = |campo, v: &str| Condicion { campo, modo: ModoRegla::Contiene, valor: v.into() };
    t.m.al().guardar_filtro(&Regla { nombre: "Boletas".into(), activa: true, condiciones: vec![c(Campo::Asunto, "boleta"), c(Campo::Contenido, "total")], acciones: vec![Accion::Archivar, Accion::Leido, Accion::Etiqueta("Plata".into())], ..Default::default() }).unwrap();
    t.b.lock().unwrap().poner("INBOX", "Boleta de luz", "El total es 10", None, 0);
    t.b.lock().unwrap().poner("INBOX", "Boleta rara", "nada", None, 1);
    t.sincronizar();
    let l = t.lista(Tipo::Archivados);
    assert_eq!((l.len(), l[0].asunto.as_str(), l[0].leido, l[0].etiquetas.len()), (1, "Boleta de luz", true, 1));
    assert_eq!(t.b.lock().unwrap().cajas["Archivo"].len(), 1, "tambien en el servidor");
    assert_eq!(t.lista(Tipo::Entrada).len(), 2, "lo que ya estaba no se toca solo");
    // Posponer lo saca de la bandeja sin tocar el servidor, y vuelve arriba.
    let id = t.id(Tipo::Entrada, "Boleta vieja");
    t.ordenes();
    t.m.posponer(&[id], ahora() + 100);
    t.todo();
    assert!(t.ordenes().is_empty());
    assert_eq!((t.lista(Tipo::Entrada).len(), t.consulta(Filtro::Pospuestos, "", true).len()), (1, 1));
    assert!(t.m.al().despertar().is_empty());
    assert!(t.m.al().proximo_despertar().is_some());
    t.m.posponer(&[id], ahora() - 1);
    assert_eq!(t.m.al().despertar(), [id]);
    assert_eq!(t.lista(Tipo::Entrada)[0].id, id);
    // Avisar si nadie responde: contestado se olvida; sin contestar queda pendiente.
    let al = t.m.al();
    for (m, a) in [("p@x", "Con respuesta"), ("q@x", "Sin respuesta")] {
        al.seguir(&Borrador { cuenta: t.cuenta, msgid: m.into(), asunto: a.into(), para: "ana@y.cl".into(), ..Default::default() }).unwrap();
    }
    drop(al);
    t.b.lock().unwrap().meter("INBOX", Carta { asunto: "Re".into(), refs: "p@x".into(), ..Default::default() });
    t.sincronizar();
    assert_eq!(t.m.al().sin_respuesta().into_iter().map(|x| x.0).collect::<Vec<_>>(), ["Sin respuesta"]);
}

#[test]
fn enviar_y_guardar_lo_que_falla() {
    let t = Banco::nuevo("enviar");
    t.b.lock().unwrap().meter("INBOX", Carta { asunto: "Pregunta".into(), msgid: "preg@y".into(), ..Default::default() });
    t.sincronizar();
    let b = Borrador { cco: "oculto@y.cl".into(), responde_a: "preg@y".into(), ..t.borrador("Ana <ana@y.cl>") };
    let (_, e) = t.enviar(&b, ahora());
    assert!(e.is_empty(), "{e:?}");
    {
        let b = t.b.lock().unwrap();
        assert_eq!(b.enviados[0].0, ["ana@y.cl", "oculto@y.cl"]);
        assert!(!b.enviados[0].1.contains("oculto") && b.enviados[0].1.contains("Subject: Hola") && b.enviados[0].1.contains("multipart/alternative"));
        assert_eq!(b.cajas["Sent"].len(), 1);
        assert!(b.cajas["INBOX"][0].marcas.contains("\\Answered"));
    }
    assert!(t.m.al().borradores().is_empty() && std::fs::read_dir(t.dir.join("salida")).unwrap().count() == 0);
    assert_eq!(t.m.al().sugerir("ana")[0].veces, 1);
    // Una direccion que no existe: vuelve a borradores con su motivo, y no insiste.
    let (_, e) = t.enviar(&t.borrador("nadie@y.cl"), ahora());
    assert_eq!(e.len(), 1);
    let q = t.m.al().borradores()[0].clone();
    assert!(q.estado == Salida::Borrador && q.error.contains("550") && q.cuerpo.texto.contains("punto"));
}

#[test]
fn nunca_sale_dos_veces() {
    let t = Banco::nuevo("dos-veces");
    t.sincronizar();
    let enviados = || t.b.lock().unwrap().enviados.len();
    // Programado: no sale antes de su hora y se puede cancelar.
    let (id, _) = t.enviar(&t.borrador("ana@y.cl"), ahora() + 3600);
    assert_eq!((enviados(), t.m.al().borrador(id).unwrap().estado), (0, Salida::EnCola));
    assert!(t.m.al().cancelar_envio(id) && !t.dir.join("salida").join(format!("{id}.eml")).exists());
    // Dos procesos a la vez (la ventana y la tarea de Windows): solo uno se lo lleva.
    t.m.pedir_envio(t.cuenta, id, ahora());
    t.todo();
    let otro = motor(&t.dir);
    assert_eq!([&t.m, &otro].iter().filter(|m| m.al().tomar_envio(id)).count(), 1);
    assert!(!t.m.al().cancelar_envio(id), "ya se esta enviando");
    t.m.al().envio_fallido(id, Salida::EnCola, "x");
    assert!(t.m.al().borrador(id).unwrap().enviar_en >= ahora() + 59, "espera antes de insistir");
    t.m.al().borrar_borrador(id).unwrap();
    // Ocupado: no salio, asi que se reintenta solo y sale una vez.
    t.b.lock().unwrap().ocupado = true;
    let (id, _) = t.enviar(&t.borrador("ana@y.cl"), ahora());
    assert_eq!((enviados(), t.m.al().borrador(id).unwrap().estado), (0, Salida::EnCola));
    t.b.lock().unwrap().ocupado = false;
    t.m.al().adelantar(id);
    assert!(t.despachar().is_empty() && enviados() == 1);
    // Se corta justo despues de entregarlo: queda en duda y no se reenvia solo, pase lo que pase.
    t.b.lock().unwrap().corta = true;
    let (id, e) = t.enviar(&t.borrador("ana@y.cl"), ahora());
    assert!(e.len() == 1 && enviados() == 2);
    t.b.lock().unwrap().corta = false;
    assert!(t.despachar().is_empty());
    assert_eq!((enviados(), t.m.al().borrador(id).unwrap().estado), (2, Salida::Incierto));
    // La persona confirma que llego.
    let b = t.m.al().borrador(id).unwrap();
    t.m.dar_por_enviado(&b);
    t.todo();
    assert!(t.m.al().borradores().is_empty() && enviados() == 2);
    // Cambiar el borrador despues de programarlo no cambia lo que sale.
    let id = t.m.al().guardar_borrador(&t.borrador("ana@y.cl")).unwrap();
    t.m.pedir_envio(t.cuenta, id, ahora());
    t.todo();
    let mut b = t.m.al().borrador(id).unwrap();
    b.asunto = "Otro".into();
    assert!(t.m.al().guardar_borrador(&b).is_err());
    t.despachar();
    assert!(t.b.lock().unwrap().enviados[2].1.contains("Subject: Hola"));
}

/// Enviar y abrir no esperan a que termine la primera descarga de una cuenta grande.
#[test]
fn enviar_mientras_se_descarga() {
    let t = Banco::nuevo("a-la-vez");
    {
        let mut b = t.b.lock().unwrap();
        b.lento = 120;
        for c in 0..25 {
            for i in 0..4 {
                b.poner(&format!("Carpeta{c}"), &format!("{c}-{i}"), "x", None, 1);
            }
        }
    }
    t.m.iniciar();
    let espera = |f: &dyn Fn() -> bool, seg: u64| {
        let t0 = std::time::Instant::now();
        while !f() && t0.elapsed().as_secs() < seg {
            std::thread::sleep(Duration::from_millis(30));
        }
        f()
    };
    assert!(espera(&|| t.m.estado().avance.values().any(|a| a.1 > 3), 20), "esta descargando");
    let id = t.m.al().guardar_borrador(&t.borrador("ana@y.cl")).unwrap();
    t.m.pedir_envio(t.cuenta, id, ahora());
    assert_eq!(t.m.al().borrador(id).unwrap().estado, Salida::EnCola, "se ve en la salida desde el primer momento");
    assert!(espera(&|| t.b.lock().unwrap().enviados.len() == 1, 8), "sale sin esperar");
    assert!(t.m.estado().sincronizando.contains(&t.cuenta), "y la descarga sigue");
    t.m.cerrar();
}

/// Se cierra Mail justo despues de pulsar «Enviar»: al volver, sale.
#[test]
fn enviar_y_cerrar_al_tiro() {
    let t = Banco::nuevo("cerrar-al-tiro");
    t.sincronizar();
    let id = t.m.al().guardar_borrador(&t.borrador("ana@y.cl")).unwrap();
    t.m.al().pedir_envio(id, ahora());
    let v = t.m.al().envios_pedidos();
    assert_eq!(v.len(), 1);
    // Un envio normal no se ve como programado; uno con fecha, o uno que espera reintento, si.
    let b = t.m.al().borrador(id).unwrap();
    // Cualquiera de las esperas para deshacer cuenta como envio normal, tambien la de cinco minutos.
    for s in super::opciones::ESPERAS {
        t.m.al().pedir_envio(id, ahora() + s as i64);
        assert!(t.m.al().borrador(id).unwrap().saliendo(), "{s}");
    }
    t.m.al().pedir_envio(id, ahora());
    assert!(b.saliendo() && !Borrador { enviar_en: ahora() + 3600, ..b.clone() }.saliendo() && !Borrador { intentos: 1, ..b }.saliendo());
    t.hacer(Orden::Programar(v[0].0, v[0].2));
    t.despachar();
    assert_eq!(t.b.lock().unwrap().enviados.len(), 1);
    // Y deshacerlo antes de que se arme lo detiene.
    let id = t.m.al().guardar_borrador(&t.borrador("ana@y.cl")).unwrap();
    t.m.al().pedir_envio(id, ahora());
    assert!(t.m.al().cancelar_envio(id));
    t.hacer(Orden::Programar(id, ahora()));
    t.despachar();
    assert_eq!((t.b.lock().unwrap().enviados.len(), t.m.al().borrador(id).unwrap().estado), (1, Salida::Borrador));
}

#[test]
fn borradores_en_el_servidor() {
    let t = Banco::nuevo("borradores");
    t.sincronizar();
    let id = t.m.al().guardar_borrador(&Borrador { cco: "oculto@y.cl".into(), ..t.borrador("ana@y.cl, a medias") }).unwrap();
    let k = || t.b.lock().unwrap().cajas.get("Drafts").map_or(0, Vec::len);
    assert!(t.hacer(Orden::SubirBorrador(id)).is_empty() && k() == 1);
    assert!(t.b.lock().unwrap().cajas["Drafts"][0].texto.contains("oculto@y.cl"), "un borrador si guarda la copia oculta");
    // Al cambiarlo queda uno solo, y sincronizar no lo muestra repetido.
    let mut b = t.m.al().borrador(id).unwrap();
    b.asunto = "Cambiado".into();
    std::thread::sleep(Duration::from_millis(1100));
    t.m.al().guardar_borrador(&b).unwrap();
    t.hacer(Orden::SubirBorrador(id));
    assert_eq!((k(), t.b.lock().unwrap().cajas["Drafts"][0].asunto.as_str()), (1, "Cambiado"));
    t.sincronizar();
    assert!(t.lista(Tipo::Borradores).is_empty() && t.m.al().borradores().len() == 1);
    // Al enviarlo se va tambien del servidor.
    b.para = "ana@y.cl".into();
    let b = Borrador { remoto: t.m.al().borrador(id).unwrap().remoto, ..b };
    t.enviar(&b, ahora());
    assert_eq!((k(), t.b.lock().unwrap().enviados.len()), (0, 1));
}

#[test]
fn responder_sin_romper_el_original() {
    let t = Banco::nuevo("responder");
    let foto = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
    t.b.lock().unwrap().meter("INBOX", Carta { asunto: "Diseño".into(), msgid: "d@y".into(), texto: "plano".into(), html: Some("<style>.r{color:red}</style><table width=300><tr><td class=r>Oferta <img src='cid:foto@y'></td></tr></table><script>malo()</script>".into()), adjunto: Some(foto.clone()), ..Default::default() });
    t.sincronizar();
    let id = t.id(Tipo::Entrada, "Diseño");
    t.hacer(Orden::Texto(id));
    let m = t.mensaje(id);
    assert!(m.html.as_ref().unwrap().contains("class=r") && m.adjuntos[0].cid == "foto@y" && t.lista(Tipo::Entrada)[0].adjuntos == 0);
    // Responder como lo hace la ventana.
    let mut a = super::App::nueva(t.m.clone());
    a.refrescar(&egui::Context::default());
    a.responder(&m, false);
    let r = a.redactor.as_mut().unwrap();
    r.b.cuerpo = Rico::de_texto("Gracias");
    assert_eq!((r.b.asunto.as_str(), r.b.para.as_str()), ("Re: Diseño", "Ana <ana@y.cl>"));
    let b = r.b.clone();
    a.redactor = None;
    let (_, e) = t.enviar(&b, ahora());
    assert!(e.is_empty(), "{e:?}");
    let crudo = t.b.lock().unwrap().enviados[0].1.clone();
    let l = mail_parser::MessageParser::new().parse(crudo.as_bytes()).unwrap();
    let h = l.parts().filter_map(|p| p.text().map(|t| t.into_owned())).find(|t| t.contains("<table")).unwrap();
    assert!(h.contains("Gracias") && h.contains("width=\"300\"") && h.contains("color:red") && h.contains("cid:foto@y") && !h.contains("malo()"), "{h}");
    assert!(l.parts().any(|p| p.decoded().as_ref() == foto.as_slice()), "la imagen viaja con la respuesta");
    assert!(crudo.contains("In-Reply-To: <d@y>"));
    // Reenviar con un adjunto del servidor, que aqui no estaba.
    t.b.lock().unwrap().poner("INBOX", "Con archivo", "x", Some(vec![9; 500]), 0);
    t.sincronizar();
    let m = t.mensaje(t.id(Tipo::Entrada, "Con archivo"));
    a.reenviar(&m);
    let mut b = a.redactor.take().unwrap().b;
    b.para = "beto@y.cl".into();
    assert!(t.enviar(&b, ahora()).1.is_empty());
    let crudo = t.b.lock().unwrap().enviados[1].1.clone();
    let l = mail_parser::MessageParser::new().parse(crudo.as_bytes()).unwrap();
    assert!(l.parts().any(|p| p.decoded().as_ref() == [9; 500]) && crudo.contains("informe.pdf"));
}

#[test]
fn limpiar_no_toca_el_servidor_y_se_puede_recuperar() {
    let t = Banco::nuevo("limpiar");
    {
        let mut b = t.b.lock().unwrap();
        for (n, d) in [("Viejo", 200), ("Fijado", 200), ("Importante", 200), ("Abierto", 200), ("Nuevo", 1)] {
            b.poner("INBOX", n, &n.repeat(100), Some(vec![1; 900]), d);
        }
        b.poner("Drafts", "Borrador remoto", "a medias", None, 300);
    }
    t.sincronizar();
    let id = |n: &str| t.id(Tipo::Entrada, n);
    let (fijado, importante) = (id("Fijado"), id("Importante"));
    t.m.al().marcar(fijado, Marca::Fijado, true).unwrap();
    t.m.al().marcar(importante, Marca::Importante, true).unwrap();
    t.m.a_la_vista(HashSet::from([id("Abierto")]));
    let propio = t.dir.parent().unwrap().join(format!("vantel-mail-propio-{}.txt", std::process::id()));
    std::fs::write(&propio, "mio").unwrap();
    let b = Borrador { adjuntos: vec![propio.display().to_string()], ..t.borrador("ana@y.cl") };
    t.m.al().guardar_borrador(&b).unwrap();
    t.enviar(&b, ahora() + 9000);
    for m in t.lista(Tipo::Entrada) {
        assert!(t.hacer(Orden::Adjunto(t.mensaje(m.id).adjuntos[0].id, Como::Guardar)).is_empty());
    }
    t.reglas(|r| {
        r.general.values_mut().for_each(|p| *p = Politica { dias: Some(30), ..Default::default() });
        r.general.insert(Categoria::Borradores, Politica { dias: Some(1), max_bytes: Some(0), ..Default::default() });
        politica(r, Categoria::Adjuntos).max_bytes = Some(1);
    });
    t.ordenes();
    t.hacer(Orden::Previa { irrecuperables: false });
    let p = t.m.estado().previa.clone().unwrap();
    // El texto del viejo y los adjuntos del viejo y del nuevo.
    assert_eq!((p.por_categoria[&Categoria::Entrada], p.por_categoria[&Categoria::Adjuntos]), ((1, 500), (2, 1800)));
    let antes = suma(&t.m.al().usos(), |_| true);
    t.hacer(Orden::Limpiar { irrecuperables: false });
    assert_eq!(antes - suma(&t.m.al().usos(), |_| true), p.bytes, "se libera lo que se anuncio");
    assert!(t.ordenes().is_empty(), "limpiar no habla con el servidor");
    assert_eq!(t.b.lock().unwrap().cajas["INBOX"].len(), 5);
    assert_eq!(std::fs::read_dir(t.dir.join("archivos")).unwrap().count(), 3);
    assert_eq!(std::fs::read_dir(t.dir.join("salida")).unwrap().count(), 1, "lo programado no se limpia");
    let m = |n: &str| t.mensaje(id(n));
    assert!(m("Viejo").texto.is_none() && m("Viejo").adjuntos[0].archivo.is_none());
    for n in ["Fijado", "Importante", "Abierto"] {
        assert!(m(n).texto.is_some() && m(n).adjuntos[0].archivo.is_some(), "{n}");
    }
    assert!(m("Nuevo").texto.is_some());
    assert!(t.lista(Tipo::Borradores)[0].vista.contains("a medias"));
    assert_eq!(t.m.al().borradores().len(), 2);
    assert_eq!(std::fs::read_to_string(&propio).unwrap(), "mio", "los archivos de la persona no se tocan");
    std::fs::remove_file(propio).unwrap();
    // Vuelve del proveedor, y su plazo empieza de nuevo.
    t.hacer(Orden::Texto(id("Viejo")));
    assert!(m("Viejo").texto.unwrap().starts_with("ViejoViejo"));
    t.hacer(Orden::Limpiar { irrecuperables: false });
    assert!(m("Viejo").texto.is_some());
    // Con el historial vencido la ficha se va de la lista, y vuelve con «Cargar anteriores».
    t.reglas(|r| {
        politica(r, Categoria::Entrada).historial = Some(30);
        politica(r, Categoria::Entrada).dias = None;
    });
    t.m.a_la_vista(HashSet::new());
    t.hacer(Orden::Limpiar { irrecuperables: false });
    let l = t.lista(Tipo::Entrada);
    assert!(l.iter().any(|x| x.asunto == "Nuevo") && !l.iter().any(|x| x.asunto == "Abierto"));
    t.hacer(Orden::Anteriores(m("Nuevo").carpeta));
    assert!(t.lista(Tipo::Entrada).iter().any(|x| x.asunto == "Abierto"));
}

#[test]
fn limites_al_descargar() {
    let t = Banco::nuevo("descargar");
    t.b.lock().unwrap().poner("INBOX", "Grande", "x", Some(vec![5; 60_000]), 2);
    t.b.lock().unwrap().poner("INBOX", "Otro", "x", Some(vec![6; 60_000]), 1);
    t.sincronizar();
    let adj = |n: &str| t.mensaje(t.id(Tipo::Entrada, n)).adjuntos[0].clone();
    assert_eq!(adj("Grande").nombre, "_informe.pdf", "el nombre no puede salir de la carpeta");
    t.reglas(|r| politica(r, Categoria::Adjuntos).max_adjunto = Some(1000));
    assert_eq!(t.hacer(Orden::Adjunto(adj("Grande").id, Como::Guardar)).len(), 1);
    assert!(!adj("Grande").motivo.is_empty());
    // Guardarlo afuera si se puede: es de la persona, y no ocupa los limites. Dos iguales no se pisan.
    let d = t.dir.join("afuera.pdf");
    assert!(t.hacer(Orden::Adjunto(adj("Grande").id, Como::Exportar(d.clone()))).is_empty());
    assert_eq!(std::fs::read(&d).unwrap().len(), 60_000);
    for _ in 0..2 {
        assert!(t.hacer(Orden::Adjuntos(t.id(Tipo::Entrada, "Grande"), t.dir.clone())).is_empty());
    }
    assert!(t.dir.join("_informe.pdf").exists() && t.dir.join("_informe (2).pdf").exists());
    assert!(adj("Grande").archivo.is_none());
    // Sin limpieza automatica no cabe el segundo; con ella, sale el primero.
    t.reglas(|r| *politica(r, Categoria::Adjuntos) = Politica { max_bytes: Some(100_000), ..Default::default() });
    assert!(t.hacer(Orden::Adjunto(adj("Grande").id, Como::Guardar)).is_empty());
    assert_eq!(t.hacer(Orden::Adjunto(adj("Otro").id, Como::Guardar)).len(), 1);
    t.reglas(|r| politica(r, Categoria::Adjuntos).limpieza = Limpieza::Automatica);
    assert!(t.hacer(Orden::Adjunto(adj("Otro").id, Como::Guardar)).is_empty());
    assert!(adj("Otro").archivo.is_some() && adj("Grande").archivo.is_none());
    // Un texto que no cabe se muestra, pero no se guarda.
    t.reglas(|r| politica(r, Categoria::Entrada).max_bytes = Some(10));
    let m = t.lista(Tipo::Entrada)[0].id;
    t.hacer(Orden::Vaciar(Categoria::Entrada));
    assert!(t.mensaje(m).texto.is_none());
    t.hacer(Orden::Texto(m));
    assert!(t.mensaje(m).texto.is_none() && t.m.estado().sueltos.contains_key(&m));
}

#[test]
fn temporales_editados_o_abiertos_se_quedan() {
    let d = carpeta("temporales");
    let mut a = Almacen::abrir(&d).unwrap();
    let r: Vec<PathBuf> = ["suelto.txt", "editado.txt", "abierto.txt"].iter().map(|n| a.temporal(0, 0, n, b"hola").unwrap()).collect();
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(&r[1], "mis cambios").unwrap();
    let mano = std::fs::File::open(&r[2]).unwrap();
    let el = a.elementos(&HashSet::new()).unwrap();
    assert_eq!(el.iter().map(|e| e.proteccion).collect::<Vec<_>>(), [None, Some(Proteccion::Editado), Some(Proteccion::EnUso)]);
    a.limpiar(&el.iter().collect::<Vec<_>>(), &HashSet::new()).unwrap();
    assert!(!r[0].exists() && r[1].exists() && r[2].exists());
    drop(mano);
    drop(a);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn la_base_no_borra_fuera_de_su_carpeta() {
    let d = carpeta("rutas");
    let a = Almacen::abrir(&d).unwrap();
    for malo in ["../x.dat", "a1.dat/../../x", "C:\\x", "a.dat", "a1.exe", ""] {
        assert!(a.ruta(malo).is_none(), "{malo}");
    }
    assert!(a.ruta("a12.dat").is_some());
    for (n, q) in [("../../x.exe", "_.._x.exe"), ("CON.txt", "archivo_CON.txt"), ("", "archivo_"), ("a:b?.pdf ", "a_b_.pdf"), ("fin\u{202e}fdp.exe", "finfdp.exe")] {
        assert_eq!(nombre_seguro(n), q);
    }
    drop(a);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn quitar_una_cuenta() {
    let t = Banco::nuevo("quitar");
    t.b.lock().unwrap().poner("INBOX", "Uno", "x", Some(vec![1; 50]), 1);
    t.sincronizar();
    let a = t.mensaje(t.id(Tipo::Entrada, "Uno")).adjuntos[0].id;
    t.hacer(Orden::Adjunto(a, Como::Descargas));
    t.m.al().guardar_borrador(&t.borrador("ana@y.cl")).unwrap();
    t.reglas(|r| {
        r.cuentas.insert(t.cuenta, GB);
    });
    t.ordenes();
    t.m.quitar_cuenta(t.cuenta);
    assert!(t.m.al().cuentas().is_empty() && t.lista(Tipo::Entrada).is_empty() && t.m.al().reglas().cuentas.is_empty());
    assert_eq!(std::fs::read_dir(t.dir.join("archivos")).unwrap().count(), 0);
    assert_eq!(t.m.al().borradores().len(), 1);
    assert!(t.ordenes().is_empty() && t.b.lock().unwrap().cajas["INBOX"].len() == 1);
}

/// Los datos de Vantel Connect pasan a Mail sin tocar los originales.
#[test]
fn heredar_de_connect() {
    let raiz = carpeta("heredar");
    let de = raiz.join("connect");
    std::fs::create_dir_all(de.join("archivos")).unwrap();
    std::fs::write(de.join("archivos").join("a1.dat"), "pdf").unwrap();
    let c = rusqlite::Connection::open(de.join("connect.db")).unwrap();
    c.execute_batch(super::almacen::ESQUEMA).unwrap();
    c.execute_batch(
        "PRAGMA user_version=1;
         INSERT INTO cuentas(id, espacio, servicio, nombre, direccion, conexion) VALUES(1,1,'correo','Ana','ana@x.cl','{\"usuario\":\"ana\",\"base\":\"\",\"yo\":\"\"}'),(2,1,'telegram','Bot','@bot','{}');
         INSERT INTO carpetas(id, cuenta, remoto, nombre, tipo) VALUES(1,1,'INBOX','INBOX',0),(2,2,'9','Chat',7);
         INSERT INTO mensajes(id, cuenta, carpeta, remoto, msgid, refs, de_nombre, de_dir, responder_a, para, cc, asunto, vista, fecha, leido, importante, mio, cuerpo, texto, n_ficha, llego) VALUES(1,1,1,'5','a@b','','Beto','b@x.cl','','','','Viejo','',100,1,0,0,'{}','texto antiguo',1,1),(2,2,2,'6','','','X','x','','','','','',100,1,0,0,'{}','chat',1,1);
         INSERT INTO borradores(cuenta, para, cc, cco, asunto, texto, adjuntos, responde_a, refs, error, fecha) VALUES(1,'z@x.cl','','','A medias','hola','[]','','','',5);",
    )
    .unwrap();
    drop(c);
    for _ in 0..2 {
        heredar(&raiz).unwrap();
    }
    let a = Almacen::abrir(&raiz.join("mail")).unwrap();
    let q = |b: &str| a.lista(&Consulta { filtro: Filtro::Tipo(Tipo::Entrada), cuentas: None, rapidos: Default::default(), busca: b.into(), hilos: true, max: 9 });
    assert_eq!((a.cuentas().len(), a.cuentas()[0].con.usuario.as_str(), q("").len(), q("antiguo").len()), (1, "ana", 1, 1));
    assert_eq!(a.borradores()[0].cuerpo.texto, "hola");
    assert!(raiz.join("mail/archivos/a1.dat").exists() && de.join("connect.db").exists() && de.join("archivos/a1.dat").exists());
    drop(a);
    let _ = std::fs::remove_dir_all(raiz);
}

#[test]
fn muchas_cuentas_a_la_vez() {
    let t = Banco::nuevo("muchas");
    t.b.lock().unwrap().poner("INBOX", "Uno", "x", None, 1);
    let c = t.m.al().cuentas()[0].clone();
    for i in 0..39 {
        t.m.al().guardar_cuenta(&Cuenta { id: 0, direccion: format!("c{i}@x.cl"), ..c.clone() }, Some(&Secreto { clave: "clave".into(), ..Default::default() })).unwrap();
    }
    // Una con la clave mal: las demas siguen como si nada.
    let mala = t.m.al().guardar_cuenta(&Cuenta { id: 0, direccion: "mala@x.cl".into(), ..c.clone() }, Some(&Secreto { clave: "otra".into(), ..Default::default() })).unwrap();
    t.m.iniciar();
    let espera = |f: &dyn Fn() -> bool| {
        let t0 = std::time::Instant::now();
        while !f() && t0.elapsed().as_secs() < 40 {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(f());
    };
    espera(&|| t.lista(Tipo::Entrada).len() == 40);
    espera(&|| !t.m.al().cuenta(mala).unwrap().error.is_empty());
    // Llega uno nuevo: el servidor avisa (IDLE) y aparece sin esperar los minutos de siempre.
    std::thread::sleep(Duration::from_millis(2500));
    t.b.lock().unwrap().poner("INBOX", "Al instante", "x", None, 0);
    espera(&|| t.lista(Tipo::Entrada).iter().any(|m| m.asunto == "Al instante"));
    t.m.cerrar();
}

#[test]
fn senales_medidas() {
    let t = Banco::nuevo("senales");
    for i in 0..20 {
        t.b.lock().unwrap().poner("INBOX", "x", "hola", Some(vec![1; 300]), i);
    }
    t.sincronizar();
    let l = t.lista(Tipo::Entrada);
    l.iter().for_each(|m| t.m.al().tocar(m.id));
    t.m.al().medir();
    let s = t.m.al().senales((100 * GB, 500 * GB));
    assert_eq!((s.mensajes, s.cuentas, s.dias_de_uso, s.accesos[&Categoria::Entrada].len()), (20, 1, 1, 20));
    assert!(s.por_dia > 0.9 && s.por_dia < 1.2 && s.adjunto_medio > 250 && s.antiguedad_p90 >= 17, "{s:?}");
}

/// Cincuenta mil mensajes: la lista y la busqueda siguen siendo instantaneas.
#[test]
fn buzon_grande() {
    let dir = carpeta("grande");
    let mut a = Almacen::abrir(&dir).unwrap();
    let c = a.guardar_cuenta(&Cuenta { espacio: 1, direccion: "yo@x.cl".into(), ..Default::default() }, None).unwrap();
    a.fijar_carpetas(c, &[Remota { remoto: "INBOX".into(), nombre: "INBOX".into(), tipo: Tipo::Entrada }]).unwrap();
    let f = a.carpeta_tipo(c, Tipo::Entrada).unwrap().id;
    let v: Vec<Nuevo> = (0..50_000i64).map(|i| Nuevo { remoto: (i + 1).to_string(), msgid: format!("m{i}@x"), refs: if i % 3 > 0 { format!("m{}@x", i - i % 3) } else { String::new() }, de_nombre: format!("Persona {}", i % 900), de_dir: format!("p{}@x.cl", i % 900), asunto: format!("Asunto {i}"), texto: Some(format!("palabra{} comun", i % 5000)), fecha: 1_700_000_000 + i, ..Default::default() }).collect();
    for t in v.chunks(5000) {
        a.insertar(c, f, t, false).unwrap();
    }
    let q = |b: &str| {
        let t = std::time::Instant::now();
        let n = a.lista(&Consulta { filtro: Filtro::Tipo(Tipo::Entrada), cuentas: None, rapidos: Default::default(), busca: b.into(), hilos: true, max: 200 }).len();
        (n, t.elapsed().as_millis())
    };
    let (l, b) = (q(""), q("palabra77"));
    eprintln!("lista {l:?} busqueda {b:?}");
    assert_eq!((l.0, b.0 > 10), (200, true));
    // Sin optimizar es varias veces mas lento que el programa final.
    assert!(l.1 < 1500 && b.1 < 1500, "{l:?} {b:?}");
    drop(a);
    let _ = std::fs::remove_dir_all(dir);
}

// ------------------------------------------------------------------------------------------- JMAP

/// Un servidor JMAP chico: carpetas, mensajes, cambios, subir, importar y enviar.
#[derive(Default)]
struct Servicio {
    correos: BTreeMap<String, Value>,
    blobs: BTreeMap<String, Vec<u8>>,
    /// Que correo cambio en cada estado.
    cambios: Vec<(String, bool)>,
    enviados: Vec<Value>,
    n: usize,
}

fn jmap(s: Arc<Mutex<Servicio>>) -> u16 {
    let puerto = Arc::new(Mutex::new(0u16));
    let mio = puerto.clone();
    let p = servir(move |c| {
        let mut w = c.try_clone().unwrap();
        let mut r = BufReader::new(c);
        loop {
            let (mut l, mut largo, mut auth) = (String::new(), 0usize, false);
            if r.read_line(&mut l).unwrap_or(0) == 0 {
                return;
            }
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                    break;
                }
                let m = h.to_lowercase();
                if let Some(x) = m.strip_prefix("content-length:") {
                    largo = x.trim().parse().unwrap();
                }
                auth |= h.trim() == format!("Authorization: Basic {}", b64(b"yo@x.cl:clave"));
            }
            let mut cuerpo = vec![0; largo];
            let _ = r.read_exact(&mut cuerpo);
            let ruta = l.split(' ').nth(1).unwrap_or("").to_string();
            let mut s = s.lock().unwrap();
            let (cod, sal): (&str, Vec<u8>) = if !auth {
                ("401 No", b"{}".to_vec())
            } else if ruta == "/.well-known/jmap" {
                let b = format!("http://127.0.0.1:{}", mio.lock().unwrap());
                ("200 OK", json!({ "username": "yo@x.cl", "apiUrl": "/api", "downloadUrl": format!("{b}/baja/{{accountId}}/{{blobId}}?n={{name}}&t={{type}}"), "uploadUrl": format!("{b}/sube/{{accountId}}"), "primaryAccounts": { "urn:ietf:params:jmap:mail": "A1" }, "capabilities": {} }).to_string().into_bytes())
            } else if let Some(x) = ruta.strip_prefix("/baja/A1/") {
                ("200 OK", s.blobs.get(x.split('?').next().unwrap()).cloned().unwrap_or_default())
            } else if ruta.starts_with("/sube/") {
                s.n += 1;
                let id = format!("B{}", s.n);
                s.blobs.insert(id.clone(), cuerpo);
                ("201 OK", json!({ "blobId": id }).to_string().into_bytes())
            } else {
                let v: Value = serde_json::from_slice(&cuerpo).unwrap();
                let r: Vec<Value> = v["methodCalls"].as_array().unwrap().iter().map(|m| json!([m[0], contestar(&mut s, m[0].as_str().unwrap(), &m[1]), m[2]])).collect();
                ("200 OK", json!({ "methodResponses": r }).to_string().into_bytes())
            };
            let _ = w.write_all(format!("HTTP/1.1 {cod}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", sal.len()).as_bytes());
            let _ = w.write_all(&sal);
        }
    });
    *puerto.lock().unwrap() = p;
    p
}

fn contestar(s: &mut Servicio, m: &str, a: &Value) -> Value {
    let lista = |v: &Value| v.as_array().cloned().unwrap_or_default().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
    match m {
        "Mailbox/get" => json!({ "list": [{ "id": "mi", "name": "Inbox", "role": "inbox" }, { "id": "ms", "name": "Sent", "role": "sent" }, { "id": "ma", "name": "Archive", "role": "archive" }, { "id": "md", "name": "Drafts", "role": "drafts" }, { "id": "mc", "name": "Casa", "parentId": "ma" }] }),
        "Email/query" => json!({ "ids": s.correos.iter().filter(|(_, c)| a["filter"]["inMailbox"].as_str().is_none_or(|b| c["mailboxIds"][b] == true)).map(|x| x.0.clone()).collect::<Vec<_>>() }),
        "Email/get" => json!({ "state": s.cambios.len().to_string(), "list": lista(&a["ids"]).iter().filter_map(|i| s.correos.get(i).cloned()).collect::<Vec<_>>() }),
        "Email/changes" => {
            let d: usize = a["sinceState"].as_str().unwrap().parse().unwrap();
            let v = &s.cambios[d..];
            let de = |b: bool| v.iter().filter(|c| c.1 == b).map(|c| c.0.clone()).collect::<Vec<_>>();
            json!({ "newState": s.cambios.len().to_string(), "hasMoreChanges": false, "created": [], "updated": de(true), "destroyed": de(false) })
        }
        "Email/set" => {
            for (i, c) in a["update"].as_object().into_iter().flatten() {
                let e = s.correos.get_mut(i).unwrap();
                for (k, v) in c.as_object().unwrap() {
                    let (g, n) = k.split_once('/').unwrap();
                    if v.is_null() { e[g].as_object_mut().unwrap().remove(n); } else { e[g][n] = v.clone(); }
                }
                s.cambios.push((i.clone(), true));
            }
            for i in lista(&a["destroy"]) {
                s.correos.remove(&i);
                s.cambios.push((i, false));
            }
            json!({ "notUpdated": null })
        }
        "Email/import" => {
            let e = &a["emails"]["e"];
            s.n += 1;
            let id = format!("E{}", s.n);
            let n = super::mime::cabeceras(&s.blobs[e["blobId"].as_str().unwrap()]);
            s.correos.insert(id.clone(), json!({ "id": id, "threadId": id, "mailboxIds": e["mailboxIds"], "keywords": e["keywords"], "subject": n.asunto, "messageId": [n.msgid], "from": [{ "email": n.de_dir }], "receivedAt": "2026-12-20T10:00:00Z" }));
            s.cambios.push((id.clone(), true));
            json!({ "created": { "e": { "id": id } } })
        }
        "Identity/get" => json!({ "list": [{ "id": "I1", "email": "yo@x.cl" }] }),
        "EmailSubmission/set" => {
            let e = a["create"]["s"].clone();
            let mal = e["envelope"]["rcptTo"].to_string().contains("nadie");
            s.enviados.push(e);
            if mal { json!({ "notCreated": { "s": { "type": "invalidRecipients" } } }) } else { json!({ "created": { "s": { "id": "S1" } } }) }
        }
        _ => json!({}),
    }
}

#[test]
fn jmap_completo() {
    let dir = carpeta("jmap");
    let s: Arc<Mutex<Servicio>> = Default::default();
    {
        let mut s = s.lock().unwrap();
        for (i, a) in [("M1", "Primero"), ("M2", "Segundo")] {
            s.blobs.insert(format!("T{i}"), format!("texto de {a} ñ").into_bytes());
            s.correos.insert(i.into(), json!({ "id": i, "threadId": "H1", "mailboxIds": { "mi": true }, "keywords": {}, "size": 500, "receivedAt": "2026-12-19T10:00:00Z", "messageId": [format!("{i}@y")], "from": [{ "name": "Ana", "email": "ana@y.cl" }], "to": [{ "email": "yo@x.cl" }], "subject": a, "textBody": [{ "type": "text/plain", "blobId": format!("T{i}"), "charset": "utf-8", "size": 20 }] }));
        }
    }
    let p = jmap(s.clone());
    let m = motor(&dir);
    let c = Cuenta { espacio: 1, nombre: "Yo".into(), direccion: "yo@x.cl".into(), con: Conexion { protocolo: Protocolo::Jmap, jmap: format!("http://127.0.0.1:{p}"), usuario: "yo@x.cl".into(), ..Default::default() }, ..Default::default() };
    let cuenta = m.al().guardar_cuenta(&c, Some(&Secreto { clave: "clave".into(), ..Default::default() })).unwrap();
    let t = Banco { m, b: Default::default(), cuenta, dir };
    t.sincronizar();
    let l = t.consulta(Filtro::Tipo(Tipo::Entrada), "", true);
    assert_eq!((l.len(), l[0].cuantos), (1, 2), "el hilo lo dice el servidor");
    assert!(t.lista(Tipo::Entrada).iter().any(|m| m.vista == "texto de Primero ñ"));
    assert!(t.m.al().carpetas().iter().any(|c| c.nombre == "Archive/Casa"));
    // Marcar, etiquetar y mover llegan al servidor; lo de alla llega aqui.
    let id = t.id(Tipo::Entrada, "Primero");
    t.m.marcar(&[id], Marca::Leido, true);
    t.m.etiquetar(&[id], "Casa", true);
    t.m.mover_a(&[id], Tipo::Archivados);
    assert!(t.todo().is_empty());
    let e = s.lock().unwrap().correos["M1"].clone();
    assert!(e["mailboxIds"] == json!({ "ma": true }) && e["keywords"] == json!({ "$seen": true, "casa": true }), "{e}");
    {
        let mut s = s.lock().unwrap();
        s.correos.remove("M2");
        s.correos.get_mut("M1").unwrap()["keywords"]["$flagged"] = json!(true);
        s.cambios.extend([("M2".into(), false), ("M1".into(), true)]);
    }
    t.sincronizar();
    let l = t.lista(Tipo::Archivados);
    assert!(t.lista(Tipo::Entrada).is_empty() && l.len() == 1 && l[0].id == id && l[0].importante);
    // Enviar: queda una copia en Enviados. Si lo rechazan, no queda ninguna.
    assert!(t.enviar(&Borrador { cco: "o@y.cl".into(), ..t.borrador("ana@y.cl") }, ahora()).1.is_empty());
    let en_enviados = || s.lock().unwrap().correos.values().filter(|c| c["mailboxIds"]["ms"] == true).count();
    assert_eq!(en_enviados(), 1);
    assert!(s.lock().unwrap().enviados[0]["envelope"]["rcptTo"].to_string().contains("o@y.cl"));
    assert_eq!(t.enviar(&t.borrador("nadie@y.cl"), ahora()).1.len(), 1);
    assert_eq!((en_enviados(), t.m.al().borradores().len()), (1, 1));
    // Con la clave mal dice que es eso.
    assert!(super::es_de_acceso(&super::jmap::Jmap::conectar(&c.con.jmap, "yo@x.cl", "mal").err().unwrap()));
}

/// Toca internet: solo a mano (`cargo test -- --ignored tls_de_verdad`). No inicia sesion.
#[test]
#[ignore]
fn tls_de_verdad() {
    let s = |host: &str, puerto, cifrado| Servidor { host: host.into(), puerto, cifrado };
    for h in ["imap.gmail.com", "outlook.office365.com", "imap.mail.yahoo.com", "imap.mail.me.com", "imap.fastmail.com"] {
        assert!(super::imap::Imap::conectar(&s(h, 993, Cifrado::Tls)).unwrap().puede("IMAP4REV1"), "{h}");
    }
    let mut v = Vec::new();
    let mut l = super::red::Linea::conectar(&s("smtp.gmail.com", 465, Cifrado::Tls)).unwrap();
    l.leer_linea(&mut v).unwrap();
    assert!(v.starts_with(b"220"));
    assert!(super::red::Linea::conectar(&s("expired.badssl.com", 443, Cifrado::Tls)).is_err(), "un certificado vencido no pasa");
}

// ---------------------------------------------------------------------------------------- fotos

const BOLETIN: &str = r##"<html><head><style>.btn{background:#ff5a1f;color:#fff;padding:10px 20px;border-radius:20px;font-weight:bold} h1{font-size:28px;color:#111}</style></head><body style="background:#eef1f6;margin:0">
<table width="100%" cellpadding="0" cellspacing="0" bgcolor="#eef1f6"><tr><td align="center" style="padding:16px">
<table width="560" cellpadding="0" cellspacing="0" style="background:#ffffff;border-radius:14px"><tr><td style="padding:28px 32px;background:#fff3d6;border-radius:14px">
<p style="margin:0;color:#8a6d1a;font-size:12px;letter-spacing:1px">RESUMEN SEMANAL</p><h1 style="margin:6px 0">Una semana más rápida</h1><p style="color:#444">El tráfico creció y todo siguió <b>estable</b>.</p><a class="btn" href="https://ejemplo.cl/informe">Ver el informe</a></td></tr>
<tr><td style="padding:24px 32px"><table width="100%" cellspacing="10"><tr><td style="border:1px solid #ccd2dd;border-radius:10px;padding:14px;color:#222"><span style="font-size:11px">VISITAS</span><br><b style="font-size:24px">1,24 M</b><br><span style="color:#1f9d55">+18,2 %</span></td><td style="border:1px solid #ccd2dd;border-radius:10px;padding:14px;color:#222"><span style="font-size:11px">DATOS</span><br><b style="font-size:24px">38,6 GB</b><br><span style="color:#1f9d55">+9,4 %</span></td><td style="border:1px solid #ccd2dd;border-radius:10px;padding:14px;color:#222"><span style="font-size:11px">AMENAZAS</span><br><b style="font-size:24px">2.849</b><br><span style="color:#1f9d55">99,98 %</span></td></tr></table>
<p style="color:#333">Lo más importante:</p><ul style="color:#333"><li>Nueva región en Santiago</li><li>Menos errores en la API</li></ul><img src="https://ejemplo.cl/grafico.png" alt="Gráfico de visitas" width="480" height="90"></td></tr></table></td></tr></table></body></html>"##;

/// Las pantallas con datos de ejemplo, para revisarlas sin abrir nada.
fn ejemplo(dir: &std::path::Path) -> Arc<Motor> {
    let m = motor(dir);
    {
        let mut al = m.al();
        al.guardar_espacio(&Espacio { id: 0, nombre: "Trabajo".into() }).unwrap();
        let correo = |n: &str, e, q: &str, k| Cuenta { espacio: e, nombre: q.into(), direccion: n.into(), pref: Preferencias { color: k, ..Default::default() }, con: super::proveedores::al_tiro(n), ..Default::default() };
        let a = al.guardar_cuenta(&correo("ana@gmail.com", 1, "Ana Soto", 0), None).unwrap();
        let b = al.guardar_cuenta(&correo("ana@oficina.cl", 2, "Oficina", 2), None).unwrap();
        let r = |n: &str, t| Remota { remoto: n.into(), nombre: n.into(), tipo: t };
        for x in [a, b] {
            al.fijar_carpetas(x, &[r("INBOX", Tipo::Entrada), r("Enviados", Tipo::Enviados), r("Archivo", Tipo::Archivados), r("Papelera", Tipo::Papelera), r("Spam", Tipo::Spam), r("Facturas", Tipo::Otra), r("Facturas/2026", Tipo::Otra)]).unwrap();
            al.estado_cuenta(x, if x == b { "El servidor no respondió a tiempo." } else { "" });
        }
        let h = ahora();
        let n = |i: i64, de: &str, as_: &str, t: &str, hace: i64, adj: bool, etq: &[&str]| Nuevo { remoto: i.to_string(), msgid: format!("{i}@x"), de_nombre: de.into(), de_dir: format!("{}@ejemplo.cl", de.to_lowercase().replace(' ', ".")), para: "Ana Soto <ana@gmail.com>, Diego Rojas <diego@ejemplo.cl>".into(), asunto: as_.into(), texto: Some(t.into()), fecha: h - hace, leido: i % 3 != 1, importante: i == 2, etiquetas: etq.iter().map(|x| x.to_string()).collect(), tam: 48_000, adjuntos: if adj { vec![NuevoAdjunto { parte: "2".into(), nombre: "Presupuesto 2027.pdf".into(), tam: 2_400_000, ..Default::default() }, NuevoAdjunto { parte: "3".into(), nombre: "Planos.zip".into(), tam: 84_000_000, ..Default::default() }, NuevoAdjunto { parte: "4".into(), nombre: "instalador.exe".into(), tam: 900_000, ..Default::default() }] } else { vec![] }, ..Default::default() };
        let larga = "Hola Ana:\n\nTe mando el presupuesto con los cambios que pediste. Lo más importante está en la página 3.\n\nEl detalle también está en https://ejemplo.cl/presupuesto y lo puedes comentar ahí.\n\nUn abrazo,\nMarcela\n\n> El lunes escribiste:\n> ¿Me puedes mandar la última versión?";
        let caja = |al: &Almacen, c, t| al.carpeta_tipo(c, t).unwrap().id;
        let e = caja(&al, a, Tipo::Entrada);
        let mut v = vec![n(11, "Andes Cloud", "Tu informe semanal", "El tráfico creció y todo siguió estable.", 300, false, &["Informes", "Marketing"]), n(1, "Marcela Soto", "Presupuesto final", larga, 600, true, &["Trabajo"]), n(2, "Banco", "Tu cartola de noviembre", "Ya puedes ver tu cartola en el sitio del banco.", 9000, false, &[]), n(3, "Diego Rojas", "¿Almorzamos el jueves?", "Hay un lugar nuevo cerca de la oficina, ¿te tinca?", 90_000, false, &[]), n(4, "Tienda", "Tu pedido va en camino", "Llega entre hoy y mañana.", 180_000, false, &[])];
        v[4].refs = String::new();
        v.push(Nuevo { refs: "3@x".into(), ..n(5, "Diego Rojas", "Re: ¿Almorzamos el jueves?", "Reservé a las 13:30. Nos vemos ahí.", 80_000, false, &[]) });
        let ids = al.insertar(a, e, &v, false).unwrap();
        al.guardar_texto(ids[0], "El tráfico creció y todo siguió estable.", Some(BOLETIN), false).unwrap();
        al.motivo(al.mensaje(ids[1]).unwrap().adjuntos[1].id, "No se descargó: pesa más que el máximo por archivo (25 MB).");
        let p = al.mensaje(ids[1]).unwrap().adjuntos[0].id;
        al.guardar_adjunto(p, &vec![0; 2_400_000], false).unwrap();
        al.marcar(ids[3], Marca::Pendiente, true).unwrap();
        let o = caja(&al, b, Tipo::Entrada);
        al.insertar(b, o, &[n(9, "Recursos Humanos", "Vacaciones", &"Recuerda pedir tus días. ".repeat(9000), 400_000, false, &[])], false).unwrap();
        let mut f = Rico::de_texto("Ana Soto\nJefa de proyectos · Andes\nandes.cl");
        f.aplicar(0..8, |e| e.negrita = true);
        let l = f.texto.len();
        f.aplicar(l - 8..l, |e| e.enlace = "https://andes.cl".into());
        let firma = al.guardar_firma(&Firma { nombre: "Trabajo".into(), cuerpo: f, ..Default::default() }).unwrap();
        let mut c = al.cuenta(a).unwrap();
        (c.pref.firma_nuevo, c.pref.firma_respuesta) = (firma, firma);
        al.guardar_cuenta(&c, None).unwrap();
        for (n, t, r) in [("Gracias", "¡Muchas gracias, {{nombre}}!", true), ("Lo veo mañana", "Hola {{nombre}}: lo reviso mañana y te cuento.", true), ("Cotización", "Hola {{nombre}}:\n\nAdjunto la cotización para {{empresa}}.", false)] {
            al.guardar_plantilla(&Plantilla { nombre: n.into(), cuerpo: Rico::de_texto(t), rapida: r, ..Default::default() }).unwrap();
        }
        al.guardar_filtro(&Regla { nombre: "Boletas".into(), activa: true, condiciones: vec![Condicion { campo: Campo::Asunto, valor: "boleta".into(), ..Default::default() }], acciones: vec![Accion::Mover("Facturas".into()), Accion::Leido], ..Default::default() }).unwrap();
        for (n, d, f) in [("Marcela Soto", "marcela.soto@ejemplo.cl", true), ("Diego Rojas", "diego.rojas@ejemplo.cl", false), ("Beatriz Paz", "bea@andes.cl", false)] {
            al.guardar_contacto(&Contacto { nombre: n.into(), correo: d.into(), empresa: "Andes".into(), favorito: f, ..Default::default() }).unwrap();
        }
        let mut g = Reglas { global: Some(5 * MB), ..Default::default() };
        g.general.insert(Categoria::Adjuntos, Politica { max_bytes: Some(2_500_000), dias: Some(60), ..Default::default() });
        g.general.insert(Categoria::Entrada, Politica { max_bytes: Some(270_000), dias: Some(180), ..Default::default() });
        al.guardar_reglas(&g).unwrap();
        let id = al.guardar_borrador(&Borrador { cuenta: a, para: "Beatriz Paz <bea@andes.cl>".into(), asunto: "Reunión del martes".into(), cuerpo: Rico::de_texto("Te confirmo la reunión."), ..Default::default() }).unwrap();
        al.pedir_envio(id, h + DIA);
        al.programar(id, b"x", h + DIA).unwrap();
    }
    m.medir();
    m
}

#[test]
fn lo_que_manda_otra_app() {
    use super::App;
    let dir = carpeta("enviar-a");
    let adj = dir.join("Informe ñandú.txt");
    std::fs::write(&adj, "hola").unwrap();
    let p = crate::enviar::Paquete { archivos: vec![adj.clone()], titulo: "Informe".into(), texto: "Va adjunto.".into(), ..Default::default() };
    // Sin cuentas no se pierde: espera a que se conecte una.
    let vacio = carpeta("enviar-a-vacio");
    let mut b = App::nueva(motor(&vacio));
    b.entrantes.lock().unwrap().push(crate::enviar::argumento(&p));
    b.atender_pedidos(&egui::Context::default());
    assert!(b.redactor.is_none());
    let pedidos = std::mem::take(&mut *b.entrantes.lock().unwrap());
    assert_eq!(pedidos.len(), 1);
    // Con cuenta, abre un correo nuevo con todo puesto y sin enviarlo a nadie.
    let mut a = App::nueva(ejemplo(&dir));
    a.refrescar(&egui::Context::default());
    a.entrantes.lock().unwrap().extend(pedidos);
    a.atender_pedidos(&egui::Context::default());
    let r = &a.redactor.as_ref().unwrap().b;
    assert_eq!((r.asunto.as_str(), r.adjuntos.as_slice(), r.para.is_empty()), ("Informe", &[adj.display().to_string()][..], true));
    assert!(r.cuerpo.texto.contains("Va adjunto."));
}

/// Un correo guardado en un archivo, sin ninguna cuenta: se lee, muestra su invitacion y no se guarda nada.
#[test]
fn un_eml_sin_cuentas() {
    use super::App;
    let dir = carpeta("eml");
    let f = dir.join("reunion.eml");
    let ics = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART:20270105T130000Z\r\nDTEND:20270105T140000Z\r\nSUMMARY:Reunión de obra\r\nLOCATION:Sala 3\r\nORGANIZER;CN=Ana Soto:mailto:ana@x.cl\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:beto@x.cl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    std::fs::write(&f, format!("From: Ana Soto <ana@x.cl>\r\nTo: beto@x.cl\r\nSubject: Reunion\r\nDate: Thu, 24 Dec 2026 10:00:00 -0300\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=B\r\n\r\n--B\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nNos vemos el martes.\r\n--B\r\nContent-Type: text/calendar; method=REQUEST; name=\"invite.ics\"\r\nContent-Disposition: attachment; filename=\"invite.ics\"\r\n\r\n{ics}\r\n--B--\r\n")).unwrap();
    let mut a = App::nueva(motor(&dir));
    a.entrantes.lock().unwrap().push(f.display().to_string());
    a.atender_pedidos(&egui::Context::default());
    let x = a.hilo.first().unwrap();
    assert!(x.m.id < 0 && x.m.texto.as_deref().unwrap().contains("martes") && x.sueltos.len() == 1);
    assert_eq!(x.invitacion.as_ref().unwrap().as_ref().unwrap().titulo, "Reunión de obra");
    crate::kit_foto::foto("mail-eml-premium_claro", 900, 620, "premium_claro", |ui| {
        a.pintar(ui);
        a.hilo.iter_mut().filter(|x| x.doc.is_none() && x.abierto()).for_each(|x| x.esperar());
    });
    assert!(a.hilo.first().is_some_and(|x| x.m.id < 0), "refrescar no lo cierra");
    let m = a.hilo[0].m.clone();
    a.responder(&m, false);
    assert!(a.redactor.is_none() && a.abierta.is_none() && matches!(a.vista, super::Vista::Opciones(_)));
    let _ = std::fs::remove_dir_all(dir);
}

pub(crate) fn foto(tema: &str) {
    use super::opciones::Pagina;
    use super::{App, Vista};
    let dir = carpeta(&format!("foto-{tema}"));
    let m = ejemplo(&dir);
    m.estado().pendiente = 1_800_000;
    let mut a = App::nueva(m.clone());
    a.refrescar(&egui::Context::default());
    let sacar = |a: &mut App, n: &str, w, h| {
        // Cada foto es una ventana nueva: las texturas y los documentos se vuelven a armar en ella.
        a.hilo.clear();
        a.releer();
        crate::kit_foto::foto(&format!("mail-{n}-{tema}"), w, h, tema, |ui| {
            a.pintar(ui);
            a.hilo.iter_mut().filter(|x| x.doc.is_none() && x.m.texto.is_some() && x.abierto()).for_each(|x| x.esperar());
            let ctx = ui.ctx().clone();
            a.encima(&ctx);
        })
    };
    let abrir = |a: &mut App, n: &str| {
        a.refrescar(&egui::Context::default());
        let r = a.lista.iter().find(|m| m.asunto.contains(n)).unwrap().clone();
        a.abrir(&r);
    };
    abrir(&mut a, "informe");
    sacar(&mut a, "boletin", 1320, 820);
    abrir(&mut a, "Presupuesto");
    sacar(&mut a, "correo", 1320, 820);
    abrir(&mut a, "Almorzamos");
    sacar(&mut a, "hilo", 1320, 820);
    let x = a.hilo.last().unwrap().m.clone();
    a.responder(&x, true);
    {
        let r = &mut a.redactor.as_mut().unwrap().b;
        r.cuerpo = Rico::de_texto("Perfecto, Diego.\n\n• Llevo los planos\n• Beatriz llega a las 14\n\nNos vemos.");
        r.cuerpo.aplicar(0..9, |e| e.negrita = true);
        r.adjuntos.push("adj:1|2400000|Presupuesto 2027.pdf".into());
    }
    sacar(&mut a, "redactar", 1320, 820);
    a.redactor = None;
    a.ajustes.disposicion = Disposicion::Lista;
    a.cerrar_lectura();
    a.elegidos = a.lista.iter().take(2).map(|m| m.id).collect();
    sacar(&mut a, "elegidos", 900, 620);
    a.ajustes.disposicion = Disposicion::Dividida;
    for (v, n) in [(Vista::Programados, "programados"), (Vista::Contactos, "contactos"), (Vista::Opciones(Pagina::Cuentas), "cuentas"), (Vista::Opciones(Pagina::General), "general"), (Vista::Opciones(Pagina::Avisos), "avisos"), (Vista::Opciones(Pagina::Firmas), "firmas"), (Vista::Opciones(Pagina::Reglas), "reglas"), (Vista::Opciones(Pagina::Almacen), "almacen")] {
        a.ir(v);
        sacar(&mut a, n, 1320, 820);
    }
    a.editar_limite(Categoria::Entrada);
    sacar(&mut a, "limite", 1320, 820);
    a.panel = Default::default();
    a.ir(Vista::Opciones(Pagina::Cuentas));
    a.alta.abrir();
    sacar(&mut a, "alta", 1320, 820);
    let vacio = carpeta(&format!("foto-vacia-{tema}"));
    let mut b = App::nueva(motor(&vacio));
    sacar(&mut b, "vacio", 1000, 640);
    drop((a, b));
    for d in [dir, vacio] {
        let _ = std::fs::remove_dir_all(d);
    }
}

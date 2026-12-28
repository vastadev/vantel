//! Cliente JMAP (RFC 8620 y 8621): el correo por HTTPS y JSON, como en Fastmail o Stalwart. Aqui un
//! mensaje tiene un identificador propio y puede estar en varias carpetas, asi que no hay numeros (UID)
//! que seguir: el servidor dice que cambio desde un «estado».

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use base64::Engine;
use serde_json::{json, Value};

use super::imap::Remota;
use super::modelo::*;
use super::red::{es_local, Res, MAX_BLOQUE};
use super::smtp::Fallo;
use crate::i18n::{fmt, tr};

const CORREO: &str = "urn:ietf:params:jmap:mail";
const ENVIO: &str = "urn:ietf:params:jmap:submission";

pub struct Jmap {
    a: ureq::Agent,
    auth: String,
    api: String,
    bajada: String,
    subida: String,
    cuenta: String,
    cuenta_envio: String,
    /// Mensajes que se pueden pedir de una vez.
    lote: usize,
}

/// Un mensaje con las carpetas en que esta.
pub struct Correo {
    pub nuevo: Nuevo,
    pub carpetas: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Cambios {
    pub estado: String,
    pub traer: Vec<String>,
    pub idos: Vec<String>,
    /// El servidor ya no recuerda desde donde contar: hay que empezar de nuevo.
    pub perdido: bool,
}

fn raro() -> String {
    tr("El servidor respondió algo que no se entiende.").into()
}
fn texto(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(401 | 403, _) => tr("El servidor no aceptó el usuario o la contraseña.").into(),
        ureq::Error::Status(429, _) => tr("El proveedor pide esperar un poco antes de seguir.").into(),
        ureq::Error::Status(c, _) => fmt("El servidor respondió: {}", &[&c]),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Dns => tr("No se encontró el servidor.").into(),
            _ => tr("No se pudo conectar con el servidor.").into(),
        },
    }
}

/// Solo cifrado, salvo hacia este mismo equipo.
fn cifrada(u: &str) -> bool {
    u.starts_with("https://") || u.strip_prefix("http://").is_some_and(|r| es_local(r.split(['/', ':']).next().unwrap_or("")))
}

impl Jmap {
    /// `sesion`: la direccion de la sesion o solo el servidor. Con usuario va como Basic; sin el, la
    /// clave es un token.
    pub fn conectar(sesion: &str, usuario: &str, clave: &str) -> Res<Jmap> {
        let s = sesion.trim().trim_end_matches('/');
        let s = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
        if !cifrada(&s) {
            return Err(tr("Mail no envía contraseñas sin cifrar. Elige TLS o STARTTLS.").into());
        }
        let camino = s.split_once("://").map_or("", |x| x.1);
        let u = if camino.contains('/') { s.clone() } else { format!("{s}/.well-known/jmap") };
        // Los tokens de API van como Bearer; las contraseñas, con su usuario.
        let token = clave.starts_with("fmu1-") || usuario.trim().is_empty();
        let auth = if token { format!("Bearer {}", clave.trim()) } else { format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{usuario}:{clave}"))) };
        let a = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(12)).timeout(Duration::from_secs(60)).redirects(3).redirect_auth_headers(ureq::RedirectAuthHeaders::SameHost).build();
        let r = a.get(&u).set("Authorization", &auth).set("Accept", "application/json").call().map_err(error)?;
        let final_ = r.get_url().to_string();
        let v: Value = r.into_json().map_err(|_| raro())?;
        let cuenta = texto(&v["primaryAccounts"][CORREO]);
        let envio = texto(&v["primaryAccounts"][ENVIO]);
        let absoluta = |k: &str| -> Res<String> {
            let t = texto(&v[k]);
            let r = if t.starts_with('/') { final_.splitn(4, '/').take(3).collect::<Vec<_>>().join("/") + &t } else { t };
            if cifrada(&r) { Ok(r) } else { Err(raro()) }
        };
        if cuenta.is_empty() {
            return Err(tr("Esa cuenta no entrega correo por JMAP.").into());
        }
        let lote = v["capabilities"]["urn:ietf:params:jmap:core"]["maxObjectsInGet"].as_u64().unwrap_or(100).clamp(10, 100) as usize;
        Ok(Jmap { a, auth, api: absoluta("apiUrl")?, bajada: absoluta("downloadUrl")?, subida: absoluta("uploadUrl")?, cuenta_envio: if envio.is_empty() { cuenta.clone() } else { envio }, cuenta, lote })
    }

    /// Manda varias ordenes juntas y devuelve sus respuestas. Un error en cualquiera es un error.
    fn llamar(&self, ordenes: Vec<(&str, Value)>) -> Res<Vec<Value>> {
        let n = ordenes.len();
        let c: Vec<Value> = ordenes
            .into_iter()
            .enumerate()
            .map(|(i, (m, mut a))| {
                let cta = if m.starts_with("EmailSubmission") || m.starts_with("Identity") { &self.cuenta_envio } else { &self.cuenta };
                a["accountId"] = json!(cta);
                json!([m, a, i.to_string()])
            })
            .collect();
        let r = self.a.post(&self.api).set("Authorization", &self.auth).send_json(json!({ "using": ["urn:ietf:params:jmap:core", CORREO, ENVIO], "methodCalls": c })).map_err(error)?;
        let v: Value = r.into_json().map_err(|_| raro())?;
        let mut v: Vec<Value> = v["methodResponses"].as_array().cloned().ok_or_else(raro)?;
        if let Some(e) = v.iter().find(|x| x[0] == "error") {
            return Err(fmt("El servidor respondió: {}", &[&e[1]["type"].as_str().unwrap_or("?")]));
        }
        if v.len() < n {
            return Err(raro());
        }
        Ok(v.iter_mut().map(|x| x[1].take()).collect())
    }
    fn una(&self, m: &str, a: Value) -> Res<Value> {
        self.llamar(vec![(m, a)])?.pop().ok_or_else(raro)
    }

    pub fn carpetas(&self) -> Res<Vec<Remota>> {
        let v = self.una("Mailbox/get", json!({ "ids": null, "properties": ["id", "name", "parentId", "role"] }))?;
        let l = v["list"].as_array().ok_or_else(raro)?;
        let padre: HashMap<&str, (&str, &str)> = l.iter().filter_map(|m| Some((m["id"].as_str()?, (m["name"].as_str()?, m["parentId"].as_str().unwrap_or(""))))).collect();
        Ok(l.iter()
            .filter_map(|m| {
                let id = m["id"].as_str()?;
                let (mut nombre, mut p) = (padre.get(id)?.0.replace('/', "∕"), padre.get(id)?.1);
                for _ in 0..20 {
                    let Some((n, q)) = padre.get(p) else { break };
                    nombre = format!("{}/{nombre}", n.replace('/', "∕"));
                    p = q;
                }
                let tipo = match m["role"].as_str().unwrap_or("") {
                    "inbox" => Tipo::Entrada,
                    "sent" => Tipo::Enviados,
                    "drafts" => Tipo::Borradores,
                    "archive" => Tipo::Archivados,
                    "trash" => Tipo::Papelera,
                    "junk" => Tipo::Spam,
                    _ => Tipo::Otra,
                };
                Some(Remota { remoto: id.into(), nombre, tipo })
            })
            .collect())
    }

    /// Los mensajes mas nuevos de una carpeta, desde `salta`.
    pub fn consultar(&self, carpeta: &str, desde: Option<i64>, salta: usize, max: usize) -> Res<Vec<String>> {
        let mut f = json!({ "inMailbox": carpeta });
        if let Some(d) = desde {
            f["after"] = json!(utc(d));
        }
        self.ids(f, salta, max)
    }
    pub fn buscar(&self, t: &str) -> Res<Vec<String>> {
        self.ids(json!({ "text": t }), 0, 60)
    }
    fn ids(&self, f: Value, salta: usize, max: usize) -> Res<Vec<String>> {
        let v = self.una("Email/query", json!({ "filter": f, "sort": [{ "property": "receivedAt", "isAscending": false }], "position": salta, "limit": max }))?;
        Ok(v["ids"].as_array().ok_or_else(raro)?.iter().map(texto).collect())
    }
    pub fn estado(&self) -> Res<String> {
        Ok(texto(&self.una("Email/get", json!({ "ids": [] }))?["state"]))
    }
    /// Que cambio desde un estado anterior.
    pub fn cambios(&self, desde: &str) -> Res<Cambios> {
        let mut c = Cambios { estado: desde.into(), ..Default::default() };
        for _ in 0..40 {
            let v = match self.una("Email/changes", json!({ "sinceState": c.estado, "maxChanges": 500 })) {
                Err(e) if e.contains("cannotCalculateChanges") => return Ok(Cambios { perdido: true, ..Default::default() }),
                r => r?,
            };
            for k in ["created", "updated"] {
                c.traer.extend(v[k].as_array().into_iter().flatten().map(texto));
            }
            c.idos.extend(v["destroyed"].as_array().into_iter().flatten().map(texto));
            c.estado = texto(&v["newState"]);
            if v["hasMoreChanges"] != true {
                break;
            }
        }
        c.traer.sort();
        c.traer.dedup();
        c.traer.retain(|x| !c.idos.contains(x));
        Ok(c)
    }

    pub fn traer(&self, ids: &[String]) -> Res<Vec<Correo>> {
        let mut r = Vec::new();
        for t in ids.chunks(self.lote) {
            let v = self.una(
                "Email/get",
                json!({ "ids": t, "properties": ["id", "threadId", "mailboxIds", "keywords", "size", "receivedAt", "messageId", "inReplyTo", "references", "from", "to", "cc", "bcc", "replyTo", "subject", "textBody", "htmlBody", "attachments", "header:List-Unsubscribe:asRaw", "header:List-Unsubscribe-Post:asRaw"],
                    "bodyProperties": ["partId", "blobId", "size", "name", "type", "charset", "disposition", "cid"] }),
            )?;
            r.extend(v["list"].as_array().ok_or_else(raro)?.iter().map(correo));
        }
        Ok(r)
    }

    pub fn blob(&self, id: &str, max: usize) -> Res<Vec<u8>> {
        let u = self.bajada.replace("{accountId}", &super::oauth::codificar(&self.cuenta)).replace("{blobId}", &super::oauth::codificar(id)).replace("{type}", "application%2Foctet-stream").replace("{name}", "parte");
        let r = self.a.get(&u).set("Authorization", &self.auth).call().map_err(error)?;
        let mut b = Vec::new();
        r.into_reader().take(max.min(MAX_BLOQUE) as u64 + 1).read_to_end(&mut b).map_err(super::red::error_red)?;
        if b.len() > max { Err(raro()) } else { Ok(b) }
    }

    /// Aplica el mismo cambio a varios mensajes. Devuelve los que el servidor rechazo.
    pub fn cambiar(&self, ids: &[String], cambio: &Value) -> Res<Vec<String>> {
        let u: serde_json::Map<String, Value> = ids.iter().map(|i| (i.clone(), cambio.clone())).collect();
        let v = self.una("Email/set", json!({ "update": u }))?;
        Ok(v["notUpdated"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default())
    }
    pub fn mover(&self, ids: &[String], de: &str, a: &str) -> Res<Vec<String>> {
        self.cambiar(ids, &json!({ format!("mailboxIds/{}", puntero(de)): null, format!("mailboxIds/{}", puntero(a)): true }))
    }
    pub fn clave(&self, ids: &[String], clave: &str, si: bool) -> Res<Vec<String>> {
        self.cambiar(ids, &json!({ format!("keywords/{}", puntero(clave)): if si { json!(true) } else { Value::Null } }))
    }
    pub fn borrar(&self, ids: &[String]) -> Res<()> {
        self.una("Email/set", json!({ "destroy": ids })).map(|_| ())
    }

    pub fn crear_carpeta(&self, nombre: &str, padre: Option<&str>) -> Res<()> {
        self.carpeta(json!({ "create": { "n": { "name": nombre, "parentId": padre } } }))
    }
    pub fn renombrar_carpeta(&self, id: &str, nombre: &str) -> Res<()> {
        self.carpeta(json!({ "update": { id: { "name": nombre } } }))
    }
    /// No borra una carpeta con mensajes: el servidor lo rechaza.
    pub fn borrar_carpeta(&self, id: &str) -> Res<()> {
        self.carpeta(json!({ "destroy": [id], "onDestroyRemoveEmails": false }))
    }
    fn carpeta(&self, a: Value) -> Res<()> {
        let v = self.una("Mailbox/set", a)?;
        let mal = ["notCreated", "notUpdated", "notDestroyed"].iter().filter_map(|k| v[k].as_object()?.values().next()).map(|e| e["type"].as_str().unwrap_or("?").to_string()).next();
        mal.map_or(Ok(()), |e| Err(fmt("El servidor respondió: {}", &[&e])))
    }

    /// Deja un correo completo en una carpeta. Devuelve su identificador.
    pub fn agregar(&self, carpeta: &str, claves: &[&str], correo: &[u8]) -> Res<String> {
        let u = self.subida.replace("{accountId}", &super::oauth::codificar(&self.cuenta));
        let r = self.a.post(&u).set("Authorization", &self.auth).set("Content-Type", "message/rfc822").send_bytes(correo).map_err(error)?;
        let blob = texto(&r.into_json::<Value>().map_err(|_| raro())?["blobId"]);
        let k: serde_json::Map<String, Value> = claves.iter().map(|c| (c.to_string(), json!(true))).collect();
        let v = self.una("Email/import", json!({ "emails": { "e": { "blobId": blob, "mailboxIds": { carpeta: true }, "keywords": k } } }))?;
        // El mismo correo ya estaba: sirve el que hay.
        let id = v["created"]["e"]["id"].as_str().or(v["notCreated"]["e"]["existingId"].as_str());
        id.map(str::to_string).ok_or_else(|| fmt("El servidor respondió: {}", &[&v["notCreated"]["e"]["type"].as_str().unwrap_or("?")]))
    }

    /// Envia un correo que ya esta en el servidor.
    pub fn enviar(&self, id: &str, de: &str, para: &[String]) -> Result<(), Fallo> {
        let v = self.una("Identity/get", json!({ "ids": null })).map_err(Fallo::Pasajero)?;
        let l = v["list"].as_array().cloned().unwrap_or_default();
        let i = l.iter().find(|i| texto(&i["email"]).eq_ignore_ascii_case(de)).or(l.iter().find(|i| texto(&i["email"]).strip_prefix('*').is_some_and(|d| de.ends_with(d)))).or(l.first());
        let Some(i) = i.map(|i| texto(&i["id"])) else { return Err(Fallo::Definitivo(tr("El proveedor no permite enviar desde esa dirección.").into())) };
        let sobre = json!({ "mailFrom": { "email": de }, "rcptTo": para.iter().map(|p| json!({ "email": p })).collect::<Vec<_>>() });
        // Si se corta esperando la respuesta, el servidor pudo haberlo despachado.
        let v = self.una("EmailSubmission/set", json!({ "create": { "s": { "emailId": id, "identityId": i, "envelope": sobre } } })).map_err(|e| if e == error_de_red() { Fallo::Incierto(e) } else { Fallo::Pasajero(e) })?;
        match v["notCreated"]["s"].as_object() {
            Some(e) => Err(Fallo::Definitivo(fmt("El servidor respondió: {}", &[&e.get("description").or(e.get("type")).and_then(Value::as_str).unwrap_or("?")]))),
            None => Ok(()),
        }
    }
}

fn error_de_red() -> String {
    tr("No se pudo conectar con el servidor.").into()
}

/// Un nombre dentro de un camino JSON.
fn puntero(t: &str) -> String {
    t.replace('~', "~0").replace('/', "~1")
}

fn utc(t: i64) -> String {
    mail_parser::DateTime::from_timestamp(t).to_rfc3339()
}

fn correo(m: &Value) -> Correo {
    let dir = |k: &str| -> String {
        m[k].as_array()
            .into_iter()
            .flatten()
            .map(|d| {
                let (n, c) = (super::mime::una_linea(&texto(&d["name"])).replace([',', ';', '<', '>', '"'], " "), super::mime::una_linea(&texto(&d["email"])));
                if n.trim().is_empty() || n == c { c } else { format!("{} <{c}>", n.trim()) }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let k = |c: &str| m["keywords"][c] == true;
    let refs: Vec<String> = ["references", "inReplyTo"].iter().flat_map(|k| m[k].as_array().into_iter().flatten().map(texto)).fold(Vec::new(), |mut v, r| {
        if !v.contains(&r) {
            v.push(r);
        }
        v
    });
    let parte = |k: &str, tipo: &str| {
        let p = m[k].as_array()?.iter().find(|p| p["type"] == tipo)?;
        Some(ParteTexto { parte: texto(&p["blobId"]), juego: p["charset"].as_str().unwrap_or("utf-8").into(), codif: String::new(), tam: p["size"].as_u64().unwrap_or(0) })
    };
    let f = &m["from"][0];
    let nuevo = Nuevo {
        remoto: texto(&m["id"]),
        hilo: texto(&m["threadId"]),
        msgid: texto(&m["messageId"][0]),
        refs: refs.join(" "),
        de_nombre: super::mime::una_linea(&texto(&f["name"])),
        de_dir: super::mime::una_linea(&texto(&f["email"])),
        responder_a: dir("replyTo"),
        para: dir("to"),
        cc: dir("cc"),
        cco: dir("bcc"),
        asunto: super::mime::una_linea(&texto(&m["subject"])),
        fecha: m["receivedAt"].as_str().and_then(mail_parser::DateTime::parse_rfc3339).map_or(0, |d| d.to_timestamp()),
        leido: k("$seen"),
        importante: k("$flagged"),
        respondido: k("$answered"),
        tam: m["size"].as_u64().unwrap_or(0),
        etiquetas: m["keywords"].as_object().into_iter().flatten().filter(|(n, v)| **v == json!(true) && !n.starts_with('$') && !["junk", "nonjunk", "notjunk"].contains(&n.to_lowercase().as_str())).map(|x| x.0.clone()).collect(),
        // Si solo hay HTML, «textBody» tambien apunta a el.
        cuerpo: Cuerpos { texto: parte("textBody", "text/plain"), html: parte("htmlBody", "text/html"), baja: super::mime::baja(&super::mime::una_linea(&texto(&m["header:List-Unsubscribe:asRaw"])), &texto(&m["header:List-Unsubscribe-Post:asRaw"])) },
        adjuntos: m["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, a)| NuevoAdjunto { parte: texto(&a["blobId"]), nombre: a["name"].as_str().map(super::mime::una_linea).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} {}", tr("Adjunto"), i + 1)), tipo: texto(&a["type"]), codif: String::new(), tam: a["size"].as_u64().unwrap_or(0), cid: if a["disposition"] == "attachment" { String::new() } else { texto(&a["cid"]) } })
            .collect(),
        ..Default::default()
    };
    Correo { nuevo, carpetas: m["mailboxIds"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default() }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn leer_un_correo() {
        let m = json!({ "id": "M1", "threadId": "T1", "mailboxIds": { "a": true }, "keywords": { "$seen": true, "trabajo": true, "NonJunk": true }, "size": 900, "receivedAt": "2026-12-20T14:00:00Z", "messageId": ["x@y"], "inReplyTo": ["r@y"], "references": ["q@y", "r@y"],
            "from": [{ "name": "Ana", "email": "ana@y.cl" }], "to": [{ "name": "Soto, B", "email": "b@y.cl" }, { "email": "c@y.cl" }], "subject": "Hola\r\nBcc: x", "textBody": [{ "type": "text/html", "blobId": "B1" }], "htmlBody": [{ "type": "text/html", "blobId": "B1", "charset": "iso-8859-1", "size": 10 }],
            "attachments": [{ "blobId": "B2", "name": "a.pdf", "type": "application/pdf", "size": 5, "disposition": "attachment", "cid": "z" }] });
        let c = correo(&m);
        let n = &c.nuevo;
        assert_eq!((n.refs.as_str(), n.para.as_str(), n.asunto.as_str(), n.leido, n.fecha), ("q@y r@y", "Soto  B <b@y.cl>, c@y.cl", "Hola Bcc: x", true, 1_797_775_200));
        assert!(n.cuerpo.texto.is_none() && n.cuerpo.html.as_ref().unwrap().juego == "iso-8859-1" && n.etiquetas == ["trabajo"] && n.adjuntos[0].cid.is_empty());
        assert_eq!((puntero("a/b~c"), cifrada("http://x.cl/"), cifrada("http://127.0.0.1:80/")), ("a~1b~0c".into(), false, true));
        assert!(Jmap::conectar("http://x.cl", "a", "b").is_err());
    }
}

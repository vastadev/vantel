//! El buscador: palabras, «frases» y operadores, traducidos a una condicion de SQL. Nada de lo que se
//! escribe llega al SQL: va siempre como parametro.

use rusqlite::types::Value;

use super::modelo::*;

#[derive(Debug, Clone, PartialEq)]
struct Pieza {
    no: bool,
    /// Vacia: palabra suelta.
    clave: String,
    valor: String,
    frase: bool,
}

/// Los operadores, en ingles (como Gmail) y en español.
const CLAVES: &[(&str, &str)] = &[
    ("from", "de"), ("de", "de"), ("remitente", "de"), ("to", "para"), ("para", "para"), ("cc", "para"), ("subject", "asunto"), ("asunto", "asunto"), ("body", "texto"), ("texto", "texto"),
    ("has", "tiene"), ("tiene", "tiene"), ("is", "es"), ("es", "es"), ("in", "en"), ("en", "en"), ("label", "etiqueta"), ("etiqueta", "etiqueta"), ("account", "cuenta"), ("cuenta", "cuenta"),
    ("after", "desde"), ("desde", "desde"), ("before", "hasta"), ("hasta", "hasta"), ("antes", "hasta"), ("newer_than", "menos"), ("menos_de", "menos"), ("older_than", "mas"), ("mas_de", "mas"),
    ("larger", "mayor"), ("mayor", "mayor"), ("smaller", "menor"), ("menor", "menor"), ("filename", "archivo"), ("archivo", "archivo"),
];

/// Grupos que deben cumplirse todos; dentro de cada uno basta con una pieza (OR).
fn piezas(t: &str) -> Vec<Vec<Pieza>> {
    let comilla = |c: &char| matches!(c, '"' | '“' | '”' | '«' | '»');
    let mut v: Vec<Vec<Pieza>> = Vec::new();
    let mut o = false;
    let mut it = t.chars().peekable();
    loop {
        while it.next_if(|c| c.is_whitespace()).is_some() {}
        if it.peek().is_none() {
            return v;
        }
        let no = it.next_if_eq(&'-').is_some();
        let (mut s, mut clave, mut frase) = (String::new(), String::new(), false);
        while let Some(c) = it.next_if(|c| !c.is_whitespace()) {
            let conocida = || CLAVES.iter().find(|k| k.0 == s.to_lowercase()).map(|k| k.1.to_string());
            if comilla(&c) {
                frase = true;
                while let Some(c) = it.next_if(|c| !comilla(c)) {
                    s.push(c);
                }
                it.next();
            } else if let Some(k) = conocida().filter(|_| c == ':' && clave.is_empty()) {
                clave = k;
                s.clear();
            } else {
                s.push(c);
            }
        }
        if !frase && clave.is_empty() && s == "OR" && !v.is_empty() {
            o = true;
            continue;
        }
        if s.trim().is_empty() {
            continue;
        }
        let p = Pieza { no, clave, valor: s.trim().to_string(), frase };
        match v.last_mut().filter(|_| o) {
            Some(u) => u.push(p),
            None => v.push(vec![p]),
        }
        o = false;
    }
}

pub fn nombra_carpeta(t: &str) -> bool {
    piezas(t).iter().flatten().any(|p| p.clave == "en")
}

/// «2026-12-20», «2026/12/20» o «20/12/2026».
fn fecha(t: &str) -> Option<i64> {
    let n: Vec<i32> = t.split(['-', '/', '.']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = n[..] else { return None };
    let (a, d) = if a > 31 { (a, c) } else { (c, a) };
    de_local(a, u32::try_from(b).ok()?, u32::try_from(d).ok()?, 0, 0)
}

/// «7d», «2s» o «2w», «3m», «1a» o «1y».
fn plazo(t: &str) -> Option<i64> {
    let i = t.find(|c: char| !c.is_ascii_digit())?;
    let n: i64 = t[..i].parse().ok()?;
    Some(n.min(100_000) * DIA * match &t[i..] { "d" => 1, "s" | "w" => 7, "m" => 30, "a" | "y" => 365, _ => return None })
}

/// «5M», «100K» o «2G».
fn tamano(t: &str) -> Option<i64> {
    let t = t.to_lowercase();
    let t = t.trim_end_matches('b');
    let (n, k) = [('k', 10), ('m', 20), ('g', 30)].iter().find_map(|(c, p)| t.strip_suffix(*c).map(|n| (n, 1i64 << p))).unwrap_or((t, 1));
    n.parse::<f64>().ok().filter(|n| *n >= 0.0).map(|n| (n * k as f64) as i64)
}

/// Para FTS5: las palabras entre comillas (asi nada es un operador) y la ultima por su comienzo.
fn fts(p: &Pieza, col: &str) -> Option<Value> {
    let limpio: Vec<&str> = p.valor.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    if limpio.is_empty() {
        return None;
    }
    let t = format!("\"{}\"{}", limpio.join(" "), if p.frase { "" } else { "*" });
    Some(Value::Text(if col.is_empty() { t } else { format!("{{{col}}}: {t}") }))
}

fn como(t: &str) -> Value {
    Value::Text(format!("%{}%", t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
}

fn una(p: &Pieza, v: &mut Vec<Value>) -> String {
    const NADA: &str = "0";
    let x = p.valor.to_lowercase();
    let tipo = |n: i64| format!("m.carpeta IN (SELECT id FROM carpetas WHERE tipo={n})");
    let c = match p.clave.as_str() {
        "" | "de" | "para" | "asunto" | "texto" => match fts(p, &p.clave) {
            Some(x) => {
                v.push(x);
                "m.id IN (SELECT rowid FROM fts WHERE fts MATCH ?)".to_string()
            }
            None => NADA.into(),
        },
        "tiene" => match x.as_str() {
            "attachment" | "adjunto" | "adjuntos" | "archivo" => "EXISTS(SELECT 1 FROM adjuntos a WHERE a.mensaje=m.id AND a.cid='')".into(),
            "etiqueta" | "label" => "EXISTS(SELECT 1 FROM mensaje_etiqueta x WHERE x.mensaje=m.id)".into(),
            _ => NADA.into(),
        },
        "es" => match x.as_str() {
            "unread" | "noleido" | "sinleer" => "m.leido=0",
            "read" | "leido" | "leído" => "m.leido=1",
            "starred" | "important" | "importante" | "favorito" => "m.importante=1",
            "pinned" | "fijado" => "m.fijado=1",
            "pending" | "pendiente" => "m.pendiente=1",
            "answered" | "respondido" => "m.respondido=1",
            "snoozed" | "pospuesto" => "m.pospuesto>0",
            _ => NADA,
        }
        .into(),
        "en" => match x.as_str() {
            "inbox" | "entrada" => tipo(0),
            "sent" | "enviados" => tipo(1),
            "drafts" | "borradores" => tipo(2),
            "archive" | "archivados" => tipo(3),
            "trash" | "papelera" => tipo(4),
            "spam" => tipo(5),
            "anywhere" | "todo" | "todos" => "1".into(),
            _ => {
                v.push(como(&p.valor));
                "m.carpeta IN (SELECT id FROM carpetas WHERE nombre LIKE ? ESCAPE '\\')".into()
            }
        },
        "etiqueta" => {
            v.push(como(&p.valor));
            "m.id IN (SELECT x.mensaje FROM mensaje_etiqueta x JOIN etiquetas t ON t.id=x.etiqueta WHERE t.nombre LIKE ? ESCAPE '\\')".into()
        }
        "cuenta" => {
            v.push(como(&p.valor));
            "m.cuenta IN (SELECT id FROM cuentas WHERE direccion LIKE ? ESCAPE '\\')".into()
        }
        "archivo" => {
            v.push(como(&p.valor));
            "EXISTS(SELECT 1 FROM adjuntos a WHERE a.mensaje=m.id AND a.nombre LIKE ? ESCAPE '\\')".into()
        }
        "desde" | "hasta" => fecha(&x).map_or(NADA.into(), |t| format!("m.fecha{}{t}", if p.clave == "desde" { ">=" } else { "<" })),
        "menos" | "mas" => plazo(&x).map_or(NADA.into(), |d| format!("m.fecha{}{}", if p.clave == "menos" { ">=" } else { "<" }, ahora() - d)),
        _ => tamano(&x).map_or(NADA.into(), |b| format!("m.tam{}{b}", if p.clave == "mayor" { ">=" } else { "<" })),
    };
    if p.no { format!("NOT ({c})") } else { c }
}

/// La condicion (sobre `mensajes m`) y sus parametros.
pub fn compilar(t: &str) -> (String, Vec<Value>) {
    let mut v = Vec::new();
    let c: Vec<String> = piezas(t).iter().map(|g| format!("({})", g.iter().map(|p| una(p, &mut v)).collect::<Vec<_>>().join(" OR "))).collect();
    (if c.is_empty() { "1".into() } else { c.join(" AND ") }, v)
}

/// Lo mismo para pedirselo al servidor: (clave de IMAP, texto) y criterios sin texto. Lo que el servidor
/// no sabe buscar (adjuntos, etiquetas) se deja fuera: el resultado trae de mas, nunca de menos.
pub fn para_imap(t: &str) -> (Vec<(&'static str, String)>, String) {
    let (mut v, mut r) = (Vec::new(), Vec::new());
    for g in piezas(t).iter().filter(|g| g.len() == 1 && !g[0].no) {
        let p = &g[0];
        let x = p.valor.to_lowercase();
        let dia = super::motor::fecha_imap;
        match p.clave.as_str() {
            "" => v.push(("TEXT", p.valor.clone())),
            "de" => v.push(("FROM", p.valor.clone())),
            "para" => v.push(("TO", p.valor.clone())),
            "asunto" => v.push(("SUBJECT", p.valor.clone())),
            "texto" => v.push(("BODY", p.valor.clone())),
            "desde" => r.extend(fecha(&x).map(|t| format!("SINCE {}", dia(t)))),
            "hasta" => r.extend(fecha(&x).map(|t| format!("BEFORE {}", dia(t)))),
            "menos" => r.extend(plazo(&x).map(|d| format!("SINCE {}", dia(ahora() - d)))),
            "mas" => r.extend(plazo(&x).map(|d| format!("BEFORE {}", dia(ahora() - d)))),
            "mayor" => r.extend(tamano(&x).map(|b| format!("LARGER {b}"))),
            "menor" => r.extend(tamano(&x).map(|b| format!("SMALLER {b}"))),
            "es" if ["unread", "noleido", "sinleer"].contains(&x.as_str()) => r.push("UNSEEN".into()),
            "es" if ["starred", "importante", "favorito"].contains(&x.as_str()) => r.push("FLAGGED".into()),
            _ => {}
        }
    }
    (v, r.join(" "))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn operadores() {
        let (s, v) = compilar("factura from:ana -asunto:oferta has:attachment larger:5M");
        assert_eq!(v, [Value::Text("\"factura\"*".into()), Value::Text("{de}: \"ana\"*".into()), Value::Text("{asunto}: \"oferta\"*".into())]);
        assert!(s.contains("NOT (m.id IN") && s.contains("m.tam>=5242880"), "{s}");
        let (s, v) = compilar("\"hola mundo\" OR chao");
        assert!(s.matches(" OR ").count() == 1 && v[0] == Value::Text("\"hola mundo\"".into()));
        // Nada de lo escrito llega al SQL ni a la sintaxis de FTS5.
        for malo in ["' OR 1=1 --", "\"", "*", "NEAR(", "etiqueta:';DROP TABLE x", "desde:ayer", ":", "-", "mayor:-1"] {
            let (s, _) = compilar(malo);
            assert!(!s.contains("DROP") && !s.contains("1=1"), "{s}");
        }
        assert_eq!(compilar("  ").0, "1");
        assert!(nombra_carpeta("in:spam x") && !nombra_carpeta("https://x.cl"));
    }

    #[test]
    fn fechas_y_tamanos() {
        assert_eq!(fecha("20/12/2026"), fecha("2026-12-20"));
        assert!(fecha("hoy").is_none() && fecha("2026-13-45").is_none());
        assert_eq!((plazo("2s"), plazo("x"), tamano("1.5kb")), (Some(14 * DIA), None, Some(1536)));
        let (v, r) = para_imap("ñandú from:ana after:2026-12-04 has:attachment");
        assert_eq!((v[0].clone(), v[1].clone(), r.as_str()), (("TEXT", "ñandú".into()), ("FROM", "ana".into()), "SINCE 4-Dec-2026"));
    }
}

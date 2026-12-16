//! Convertir tablas: CSV, TSV, Excel (XLSX, XLS), OpenDocument (ODS) y JSON, a cualquiera de ellos, HTML
//! o Markdown. Se convierte la primera hoja que tenga datos, con los valores (no las formulas).

use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Celda {
    Nada,
    Texto(String),
    Numero(f64),
    Si(bool),
}

impl Celda {
    fn texto(&self) -> String {
        match self {
            Celda::Nada => String::new(),
            Celda::Texto(t) => t.clone(),
            Celda::Numero(n) => n.to_string(),
            Celda::Si(b) => b.to_string(),
        }
    }
    /// De un archivo de texto: solo es numero si al escribirlo queda igual (0012 o +56 9… son texto).
    fn de_texto(t: &str) -> Celda {
        if t.is_empty() {
            return Celda::Nada;
        }
        match t.parse::<f64>() {
            Ok(n) if n.is_finite() && n.to_string() == t => Celda::Numero(n),
            _ => Celda::Texto(t.into()),
        }
    }
}

pub type Tabla = Vec<Vec<Celda>>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Formato {
    Csv,
    Tsv,
    Xlsx,
    Ods,
    Json,
    Html,
    Markdown,
}

impl Formato {
    pub fn ext(self) -> &'static str {
        match self {
            Formato::Csv => "csv",
            Formato::Tsv => "tsv",
            Formato::Xlsx => "xlsx",
            Formato::Ods => "ods",
            Formato::Json => "json",
            Formato::Html => "html",
            Formato::Markdown => "md",
        }
    }
}

pub const ABRE: &[&str] = &["csv", "tsv", "xlsx", "xlsm", "xls", "xlsb", "ods", "json"];

pub fn es_tabla(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ABRE.contains(&e.as_str())
}

pub fn abrir(p: &Path) -> Result<Tabla, String> {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut t = match e.as_str() {
        "csv" | "tsv" => leer_csv(&texto_de(&std::fs::read(p).map_err(|e| e.to_string())?), e == "tsv"),
        "json" => leer_json(&texto_de(&std::fs::read(p).map_err(|e| e.to_string())?))?,
        _ => leer_planilla(p)?,
    };
    while t.last().is_some_and(|f| f.iter().all(|c| *c == Celda::Nada)) {
        t.pop();
    }
    if t.is_empty() {
        return Err(crate::i18n::tr("La tabla está vacía.").into());
    }
    let n = t.iter().map(Vec::len).max().unwrap_or(0);
    t.iter_mut().for_each(|f| f.resize(n, Celda::Nada));
    Ok(t)
}

/// UTF-8, UTF-16 o el alfabeto occidental de Windows (Excel guarda asi los CSV).
fn texto_de(b: &[u8]) -> String {
    match b {
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into(),
        [0xFF, 0xFE, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => std::str::from_utf8(b).map(str::to_string).unwrap_or_else(|_| b.iter().map(|c| if *c == 0x80 { '€' } else { *c as char }).collect()),
    }
}

/// El separador que mas se repite en las primeras lineas (en espanol suele ser el punto y coma).
fn separador(t: &str) -> char {
    let cabeza: Vec<&str> = t.lines().take(10).collect();
    [';', ',', '\t', '|'].into_iter().max_by_key(|s| cabeza.iter().map(|l| l.matches(*s).count()).min().unwrap_or(0) * 1000 + cabeza.iter().map(|l| l.matches(*s).count()).sum::<usize>()).unwrap_or(',')
}

fn leer_csv(t: &str, tab: bool) -> Tabla {
    let sep = if tab { '\t' } else { separador(t) };
    let (mut filas, mut fila, mut campo) = (Vec::new(), Vec::new(), String::new());
    let (mut dentro, mut comillas) = (false, false);
    let mut it = t.chars().peekable();
    // Lo que iba entre comillas es texto aunque parezca numero.
    let cerrar = |campo: &mut String, comillas: &mut bool| if std::mem::take(comillas) { Celda::Texto(std::mem::take(campo)) } else { Celda::de_texto(std::mem::take(campo).trim()) };
    while let Some(c) = it.next() {
        match c {
            '"' if dentro => {
                if it.peek() == Some(&'"') {
                    campo.push('"');
                    it.next();
                } else {
                    dentro = false;
                }
            }
            '"' if campo.trim().is_empty() && !comillas => {
                campo.clear();
                dentro = true;
                comillas = true;
            }
            c if dentro => campo.push(c),
            c if c == sep => fila.push(cerrar(&mut campo, &mut comillas)),
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                fila.push(cerrar(&mut campo, &mut comillas));
                filas.push(std::mem::take(&mut fila));
            }
            c => campo.push(c),
        }
    }
    if !campo.is_empty() || !fila.is_empty() || comillas {
        fila.push(cerrar(&mut campo, &mut comillas));
        filas.push(fila);
    }
    filas
}

fn leer_json(t: &str) -> Result<Tabla, String> {
    use serde_json::Value;
    let v: Value = serde_json::from_str(t).map_err(|e| crate::i18n::fmt("El JSON tiene un error: {}", &[&e]))?;
    let celda = |v: &Value| match v {
        Value::Null => Celda::Nada,
        Value::Bool(b) => Celda::Si(*b),
        Value::Number(n) => n.as_f64().map(Celda::Numero).unwrap_or(Celda::Nada),
        Value::String(s) => Celda::Texto(s.clone()),
        v => Celda::Texto(v.to_string()),
    };
    // Una lista, o un objeto que trae la lista adentro ({"datos": [...]}).
    let lista = match &v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => match o.values().find_map(|v| v.as_array().filter(|a| a.iter().any(Value::is_object))) {
            Some(a) => a.clone(),
            None => vec![v.clone()],
        },
        _ => return Err(crate::i18n::tr("Este JSON no es una tabla.").into()),
    };
    let mut cols: Vec<String> = Vec::new();
    for f in lista.iter().filter_map(Value::as_object) {
        for k in f.keys() {
            if !cols.contains(k) {
                cols.push(k.clone());
            }
        }
    }
    let mut out = Vec::new();
    if !cols.is_empty() {
        out.push(cols.iter().cloned().map(Celda::Texto).collect());
    }
    for f in &lista {
        out.push(match f {
            Value::Object(o) => cols.iter().map(|c| o.get(c).map(celda).unwrap_or(Celda::Nada)).collect(),
            Value::Array(a) => a.iter().map(celda).collect(),
            v => vec![celda(v)],
        });
    }
    Ok(out)
}

fn leer_planilla(p: &Path) -> Result<Tabla, String> {
    use calamine::{open_workbook_auto, Data, Reader};
    let mut l = open_workbook_auto(p).map_err(|e| crate::i18n::fmt("No se pudo abrir la planilla: {}", &[&e]))?;
    for n in l.sheet_names() {
        let Ok(r) = l.worksheet_range(&n) else { continue };
        if r.is_empty() {
            continue;
        }
        return Ok(r
            .rows()
            .map(|f| {
                f.iter()
                    .map(|c| match c {
                        Data::Empty => Celda::Nada,
                        Data::String(s) => Celda::Texto(s.clone()),
                        Data::Float(n) => Celda::Numero(*n),
                        Data::Int(n) => Celda::Numero(*n as f64),
                        Data::Bool(b) => Celda::Si(*b),
                        Data::DateTime(d) => Celda::Texto(fecha(d.as_f64())),
                        Data::DateTimeIso(s) | Data::DurationIso(s) => Celda::Texto(s.clone()),
                        c => Celda::Texto(c.to_string()),
                    })
                    .collect()
            })
            .collect());
    }
    Err(crate::i18n::tr("La tabla está vacía.").into())
}

/// Dias desde el 30-12-1899 (como cuenta Excel) a «2026-12-15» o «2026-12-15 18:30:00».
fn fecha(d: f64) -> String {
    let seg = (d.fract() * 86400.0).round() as i64;
    let dias = d.floor() as i64 + seg / 86400;
    let seg = seg % 86400;
    let hora = format!("{:02}:{:02}:{:02}", seg / 3600, seg / 60 % 60, seg % 60);
    if dias == 0 {
        return hora;
    }
    // Dias civiles (Howard Hinnant) a partir del 1-1-1970.
    let z = dias - 25569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (dia, mes) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let f = format!("{:04}-{mes:02}-{dia:02}", yoe + era * 400 + (mes <= 2) as i64);
    if seg == 0 { f } else { format!("{f} {hora}") }
}

fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn escribir(t: &Tabla, f: Formato, titulo: &str) -> Result<Vec<u8>, String> {
    Ok(match f {
        Formato::Csv | Formato::Tsv => {
            let sep = if f == Formato::Csv { ',' } else { '\t' };
            // Con esta marca Excel reconoce las tildes.
            let mut s = if f == Formato::Csv { "\u{feff}".to_string() } else { String::new() };
            for fila in t {
                let c: Vec<String> = fila
                    .iter()
                    .map(|c| {
                        let x = c.texto();
                        if x.contains([sep, '"', '\n', '\r']) || x != x.trim() { format!("\"{}\"", x.replace('"', "\"\"")) } else { x }
                    })
                    .collect();
                s += &c.join(&sep.to_string());
                s += "\r\n";
            }
            s.into_bytes()
        }
        Formato::Json => {
            use serde_json::{json, Map, Value};
            let v = |c: &Celda| match c {
                Celda::Nada => Value::Null,
                Celda::Texto(t) => json!(t),
                Celda::Numero(n) if n.fract() == 0.0 && n.abs() < 9e15 => json!(*n as i64),
                Celda::Numero(n) => json!(n),
                Celda::Si(b) => json!(b),
            };
            // La primera fila son los nombres, si todos son distintos y tienen texto.
            let cab: Vec<String> = t[0].iter().map(|c| c.texto()).collect();
            let sirve = t.len() > 1 && cab.iter().all(|c| !c.is_empty()) && cab.iter().enumerate().all(|(i, c)| !cab[..i].contains(c));
            let l: Vec<Value> = if sirve { t[1..].iter().map(|f| Value::Object(cab.iter().cloned().zip(f.iter().map(v)).collect::<Map<_, _>>())).collect() } else { t.iter().map(|f| Value::Array(f.iter().map(v).collect())).collect() };
            serde_json::to_vec_pretty(&l).map_err(|e| e.to_string())?
        }
        Formato::Html => {
            let fila = |f: &[Celda], e: &str| format!("<tr>{}</tr>\n", f.iter().map(|c| format!("<{e}>{}</{e}>", html(&c.texto()))).collect::<String>());
            let cuerpo: String = t[1..].iter().map(|f| fila(f, "td")).collect();
            format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title><style>body{{font:15px system-ui,sans-serif;margin:2rem}}table{{border-collapse:collapse}}th,td{{border:1px solid #ccc;padding:.4rem .7rem;text-align:left}}th{{background:#f2f2f2}}</style></head><body><table>\n<thead>{}</thead>\n<tbody>\n{cuerpo}</tbody></table></body></html>\n", html(titulo), fila(&t[0], "th")).into_bytes()
        }
        Formato::Markdown => {
            let fila = |f: &[Celda]| format!("| {} |\n", f.iter().map(|c| c.texto().replace('|', "\\|").replace(['\n', '\r'], " ")).collect::<Vec<_>>().join(" | "));
            let mut s = fila(&t[0]);
            s += &format!("|{}\n", " --- |".repeat(t[0].len()));
            t[1..].iter().for_each(|f| s += &fila(f));
            s.into_bytes()
        }
        Formato::Xlsx => xlsx(t)?,
        Formato::Ods => ods(t)?,
    })
}

fn xlsx(t: &Tabla) -> Result<Vec<u8>, String> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut l = Workbook::new();
    let negrita = Format::new().set_bold();
    let r = (|| {
        let h = l.add_worksheet();
        for (y, f) in t.iter().enumerate() {
            for (x, c) in f.iter().enumerate() {
                let (y, x) = (y as u32, x as u16);
                match c {
                    Celda::Nada => {}
                    // Excel no acepta mas de 32 767 letras por celda.
                    Celda::Texto(s) if y == 0 => {
                        h.write_string_with_format(y, x, s.chars().take(32_000).collect::<String>(), &negrita)?;
                    }
                    Celda::Texto(s) => {
                        h.write_string(y, x, s.chars().take(32_000).collect::<String>())?;
                    }
                    Celda::Numero(n) => {
                        h.write_number(y, x, *n)?;
                    }
                    Celda::Si(b) => {
                        h.write_boolean(y, x, *b)?;
                    }
                }
            }
        }
        h.autofit();
        h.set_freeze_panes(1, 0)?;
        l.save_to_buffer()
    })();
    r.map_err(|e: rust_xlsxwriter::XlsxError| e.to_string())
}

fn ods(t: &Tabla) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" office:version=\"1.2\"><office:body><office:spreadsheet><table:table table:name=\"Hoja1\">");
    for f in t {
        x += "<table:table-row>";
        for c in f {
            x += &match c {
                Celda::Nada => "<table:table-cell/>".to_string(),
                Celda::Numero(n) => format!("<table:table-cell office:value-type=\"float\" office:value=\"{n}\"><text:p>{n}</text:p></table:table-cell>"),
                Celda::Si(b) => format!("<table:table-cell office:value-type=\"boolean\" office:boolean-value=\"{b}\"><text:p>{b}</text:p></table:table-cell>"),
                Celda::Texto(s) => format!("<table:table-cell office:value-type=\"string\">{}</table:table-cell>", s.lines().map(|l| format!("<text:p>{}</text:p>", html(&l.replace(|c: char| c.is_control() && c != '\t', "")))).collect::<String>()),
            };
        }
        x += "</table:table-row>";
    }
    x += "</table:table></office:spreadsheet></office:body></office:document-content>";
    const TIPO: &str = "application/vnd.oasis.opendocument.spreadsheet";
    let manifiesto = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.2\"><manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"{TIPO}\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>");
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let r = (|| -> zip::result::ZipResult<Vec<u8>> {
        // El tipo va primero y sin comprimir, como pide el formato.
        z.start_file("mimetype", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
        z.write_all(TIPO.as_bytes())?;
        for (n, d) in [("content.xml", &x), ("META-INF/manifest.xml", &manifiesto)] {
            z.start_file(n, SimpleFileOptions::default())?;
            z.write_all(d.as_bytes())?;
        }
        Ok(z.finish()?.into_inner())
    })();
    r.map_err(|e| e.to_string())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let t = leer_csv("Nombre;Edad;Nota\nAna \"La Ñata\";31;\"a;b\"\"c\"\r\nLuis;0012;\n\"77\";2.5;\"dos\nlíneas\"\n", false);
        assert_eq!(t[1], vec![Celda::Texto("Ana \"La Ñata\"".into()), Celda::Numero(31.0), Celda::Texto("a;b\"c".into())]);
        assert_eq!(t[2][1], Celda::Texto("0012".into()));
        assert_eq!(t[3][0], Celda::Texto("77".into()));
        let dir = std::env::temp_dir().join(format!("vantel-tabla-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in [Formato::Csv, Formato::Tsv, Formato::Xlsx, Formato::Ods, Formato::Json] {
            let p = dir.join(format!("a.{}", f.ext()));
            std::fs::write(&p, escribir(&t, f, "Prueba").unwrap()).unwrap();
            let v = abrir(&p).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!((v.len(), v[0].len()), (4, 3), "{f:?}");
            for (a, b) in t.iter().flatten().zip(v.iter().flatten()) {
                assert_eq!(a.texto().replace("\r\n", "\n"), b.texto(), "{f:?}");
            }
        }
        let h = String::from_utf8(escribir(&vec![vec![Celda::Texto("<b>".into())], vec![Celda::Texto("x|y".into())]], Formato::Html, "t").unwrap()).unwrap();
        assert!(h.contains("&lt;b&gt;") && !h.contains("<b>"));
        let m = String::from_utf8(escribir(&t, Formato::Markdown, "").unwrap()).unwrap();
        assert_eq!(m.lines().nth(1), Some("| --- | --- | --- |"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fechas_y_json() {
        assert_eq!(fecha(46371.0), "2026-12-15");
        assert_eq!(fecha(46371.75), "2026-12-15 18:00:00");
        assert_eq!(fecha(0.5), "12:00:00");
        let t = leer_json(r#"{"total":2,"filas":[{"a":1,"b":"x"},{"a":null,"c":true}]}"#).unwrap();
        assert_eq!(t[0].len(), 3);
        assert_eq!(t[2], vec![Celda::Nada, Celda::Nada, Celda::Si(true)]);
        assert!(leer_json("5").is_err());
    }
}

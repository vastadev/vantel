//! Documentos (Word, Markdown, HTML y texto) a PDF o HTML.
//!
//! Word y Markdown se pasan primero a HTML aqui mismo. El PDF lo arma Microsoft Edge, que viene con
//! Windows, sin abrir ninguna ventana y con una carpeta propia que se borra al terminar.

pub use super::rusty::doc::DocFormat;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const ABRE: &[&str] = &["docx", "odt", "epub", "md", "markdown", "html", "htm", "txt"];

pub fn es_documento(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ABRE.contains(&e.as_str())
}

const ESTILO: &str = "body{font:11pt/1.5 'Segoe UI',system-ui,sans-serif;color:#1a1a1a;max-width:46rem;margin:2rem auto;padding:0 1rem}@media print{body{margin:0;max-width:none;padding:0}}@page{margin:2cm}h1,h2,h3,h4{line-height:1.25;break-after:avoid}table{border-collapse:collapse;margin:1rem 0}td,th{border:1px solid #bbb;padding:.35rem .6rem;vertical-align:top}pre{background:#f4f4f4;padding:.8rem;white-space:pre-wrap;border-radius:6px}code{font-family:Consolas,monospace;font-size:.92em}blockquote{border-left:3px solid #bbb;margin-left:0;padding-left:1rem;color:#555}img{max-width:100%}p.centro{text-align:center}p.derecha{text-align:right}p.justo{text-align:justify}";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn pagina(titulo: &str, cuerpo: &str) -> String {
    format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{}</title><style>{ESTILO}</style></head><body>\n{cuerpo}\n</body></html>\n", esc(titulo))
}

/// El documento como HTML. `None` si ya era HTML y se usa tal cual.
pub fn a_html(p: &Path) -> Result<Option<String>, String> {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let titulo = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let texto = || std::fs::read(p).map(|b| String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)).to_string()).map_err(|e| e.to_string());
    Ok(Some(match e.as_str() {
        "html" | "htm" => return Ok(None),
        "md" | "markdown" => pagina(&titulo, &de_markdown(&texto()?)),
        "txt" => pagina(&titulo, &format!("<pre style=\"background:none;padding:0;font-family:inherit\">{}</pre>", esc(&texto()?))),
        "docx" => pagina(&titulo, &de_word(p)?),
        "odt" | "epub" => String::from_utf8(otro(p, DocFormat::Html)?).map_err(|e| e.to_string())?,
        _ => return Err(crate::i18n::tr("Este tipo de documento no se puede convertir.").into()),
    }))
}

/// A Word, Markdown, HTML o texto, con el lector de documentos de RustyFiles.
pub fn otro(p: &Path, a: DocFormat) -> Result<Vec<u8>, String> {
    let p = p.to_path_buf();
    // Recorre el documento por dentro: uno hecho con mala intencion no debe agotar la pila.
    std::thread::Builder::new()
        .stack_size(128 << 20)
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let d = super::rusty::doc::read_document(&p)?;
            super::rusty::doc::write_document(&d, a, &mut Vec::new())
        })
        .map_err(|e| e.to_string())?
        .join()
        .map_err(|_| crate::i18n::tr("No se pudo leer el documento.").to_string())?
        .map_err(|_| crate::i18n::tr("No se pudo leer el documento. Puede estar dañado o protegido.").to_string())
}

/// Solo el texto de un Word, un parrafo por linea (para la vista previa).
pub fn a_texto(p: &Path) -> Option<String> {
    let mut v = Vec::new();
    zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(p).ok()?)).ok()?.by_name("word/document.xml").ok()?.take(50 << 20).read_to_end(&mut v).ok()?;
    let (mut s, mut en_texto) = (String::new(), false);
    recorrer(&String::from_utf8_lossy(&v), |n, e, t| match (n, e, t) {
        (_, _, Some(t)) if en_texto => s += &t,
        ("t", e, None) => en_texto = e.is_some(),
        ("tab", Some(_), _) => s.push(' '),
        ("p", None, None) | ("br", Some(_), _) => s.push('\n'),
        _ => {}
    })?;
    Some(s)
}

fn de_markdown(t: &str) -> String {
    use pulldown_cmark::{html, Event, Options, Parser};
    let op = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    // El HTML suelto dentro del documento se muestra como texto: un .md ajeno no debe ejecutar nada.
    let ev = Parser::new_ext(t, op).map(|e| match e {
        Event::Html(h) | Event::InlineHtml(h) => Event::Text(h),
        e => e,
    });
    let mut s = String::new();
    html::push_html(&mut s, ev);
    s
}

// ---------------------------------------------------------------------------------------------
// Word
// ---------------------------------------------------------------------------------------------

fn de_word(p: &Path) -> Result<String, String> {
    let mal = || crate::i18n::tr("No se pudo leer el documento de Word.").to_string();
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| mal())?;
    let mut leer = |n: &str| -> Option<Vec<u8>> {
        let mut v = Vec::new();
        z.by_name(n).ok()?.take(200 << 20).read_to_end(&mut v).ok()?;
        Some(v)
    };
    let doc = leer("word/document.xml").ok_or_else(mal)?;
    let rel = relaciones(&String::from_utf8_lossy(&leer("word/_rels/document.xml.rels").unwrap_or_default()));
    let estilos = titulos(&String::from_utf8_lossy(&leer("word/styles.xml").unwrap_or_default()));
    let numeradas = numeracion(&String::from_utf8_lossy(&leer("word/numbering.xml").unwrap_or_default()));
    let mut imagen = |id: &str| -> Option<String> {
        use base64::Engine;
        let r = rel.get(id)?;
        let n = if let Some(a) = r.strip_prefix('/') { a.to_string() } else { format!("word/{r}") };
        let tipo = match n.rsplit('.').next()?.to_lowercase().as_str() {
            "png" => "png",
            "jpg" | "jpeg" => "jpeg",
            "gif" => "gif",
            "webp" => "webp",
            "svg" => "svg+xml",
            _ => return None,
        };
        Some(format!("data:image/{tipo};base64,{}", base64::engine::general_purpose::STANDARD.encode(leer(&n)?)))
    };
    cuerpo_word(&String::from_utf8_lossy(&doc), &rel, &estilos, &numeradas, &mut imagen).ok_or_else(mal)
}

/// Valor de un atributo sin importar su prefijo (`w:val`, `r:id`).
fn atr(e: &quick_xml::events::BytesStart, n: &str) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.local_name().as_ref() == n).map(|a| desescapar(&a.value))
}

fn desescapar(s: &str) -> String {
    quick_xml::escape::unescape(s).map(|c| c.into_owned()).unwrap_or_else(|_| s.to_string())
}

/// Recorre el XML avisando cada apertura (`true`) y cierre. Los elementos vacios avisan las dos cosas.
fn recorrer(x: &str, mut f: impl FnMut(&str, Option<&quick_xml::events::BytesStart>, Option<String>)) -> Option<()> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(x);
    loop {
        match r.read_event().ok()? {
            Event::Start(e) => f(e.local_name().as_ref(), Some(&e), None),
            Event::Empty(e) => {
                f(e.local_name().as_ref(), Some(&e), None);
                f(e.local_name().as_ref(), None, None);
            }
            Event::End(e) => f(e.local_name().as_ref(), None, None),
            Event::Text(t) => f("", None, Some(desescapar(&t))),
            Event::GeneralRef(t) => f("", None, Some(desescapar(&format!("&{};", &*t)))),
            Event::CData(t) => f("", None, Some(t.to_string())),
            Event::Eof => return Some(()),
            _ => {}
        }
    }
}

fn relaciones(x: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    recorrer(x, |n, e, _| {
        if let ("Relationship", Some(e)) = (n, e) {
            if let (Some(a), Some(b)) = (atr(e, "Id"), atr(e, "Target")) {
                m.insert(a, b);
            }
        }
    });
    m
}

/// Que estilos son titulos y de que nivel (en un Word en espanol se llaman «Ttulo1»).
fn titulos(x: &str) -> HashMap<String, u8> {
    let mut m = HashMap::new();
    let mut id = String::new();
    recorrer(x, |n, e, _| match (n, e) {
        ("style", Some(e)) => id = atr(e, "styleId").unwrap_or_default(),
        ("name", Some(e)) => {
            let v = atr(e, "val").unwrap_or_default().to_lowercase();
            if let Some(k) = v.strip_prefix("heading ").and_then(|k| k.parse::<u8>().ok()) {
                m.insert(id.clone(), k.clamp(1, 6));
            } else if v == "title" {
                m.insert(id.clone(), 1);
            }
        }
        _ => {}
    });
    m
}

/// Listas que llevan numero (las demas llevan vineta): (lista, nivel).
fn numeracion(x: &str) -> HashMap<(String, u8), bool> {
    let mut abstractas: HashMap<(String, u8), bool> = HashMap::new();
    let mut usa: Vec<(String, String)> = Vec::new();
    let (mut a, mut l, mut num) = (String::new(), 0u8, String::new());
    recorrer(x, |n, e, _| {
        let Some(e) = e else { return };
        match n {
            "abstractNum" => a = atr(e, "abstractNumId").unwrap_or_default(),
            "lvl" => l = atr(e, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0),
            "numFmt" => {
                abstractas.insert((a.clone(), l), atr(e, "val").as_deref() != Some("bullet"));
            }
            "num" => num = atr(e, "numId").unwrap_or_default(),
            "abstractNumId" => usa.push((num.clone(), atr(e, "val").unwrap_or_default())),
            _ => {}
        }
    });
    usa.into_iter().flat_map(|(n, a)| abstractas.iter().filter(move |x| x.0 .0 == a).map(|x| ((n.clone(), x.0 .1), *x.1)).collect::<Vec<_>>()).collect()
}

#[derive(Default, Clone, PartialEq)]
struct Letra {
    negrita: bool,
    cursiva: bool,
    subrayada: bool,
    tachada: bool,
    color: String,
    altura: u8,
}

impl Letra {
    fn pintar(&self, t: &str) -> String {
        let mut s = t.to_string();
        for (si, e) in [(self.negrita, "strong"), (self.cursiva, "em"), (self.subrayada, "u"), (self.tachada, "s"), (self.altura == 1, "sup"), (self.altura == 2, "sub")] {
            if si {
                s = format!("<{e}>{s}</{e}>");
            }
        }
        if !self.color.is_empty() {
            s = format!("<span style=\"color:#{}\">{s}</span>", self.color);
        }
        s
    }
}

fn cuerpo_word(x: &str, rel: &HashMap<String, String>, titulos: &HashMap<String, u8>, numeradas: &HashMap<(String, u8), bool>, imagen: &mut dyn FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::new();
    // Listas abiertas, por nivel. En una tabla anidada se guarda lo de afuera.
    let mut listas: Vec<&'static str> = Vec::new();
    let mut guardadas: Vec<Vec<&'static str>> = Vec::new();
    let (mut parrafo, mut letra) = (String::new(), Letra::default());
    let (mut titulo, mut lista, mut nivel, mut alinea) = (0u8, String::new(), 0u8, "");
    let (mut en_texto, mut en_letra, mut enlace, mut salto, mut borrado) = (false, false, false, false, 0u32);
    fn cerrar(out: &mut String, l: &mut Vec<&'static str>, hasta: usize) {
        while l.len() > hasta {
            out.push_str(&format!("</li></{}>\n", l.pop().unwrap()));
        }
    }
    recorrer(x, |n, e, t| {
        if let Some(t) = t {
            if en_texto && borrado == 0 {
                parrafo += &letra.pintar(&esc(&t));
            }
            return;
        }
        // Las marcas sueltas (<w:b/>) pueden venir con «0» para apagarlas.
        let si = |e: &quick_xml::events::BytesStart| !matches!(atr(e, "val").as_deref(), Some("0" | "false" | "none"));
        match (n, e) {
            ("p", Some(_)) => {
                parrafo.clear();
                (titulo, nivel, alinea) = (0, 0, "");
                lista.clear();
            }
            ("pStyle", Some(e)) => titulo = atr(e, "val").and_then(|v| titulos.get(&v).copied()).unwrap_or(0),
            ("numId", Some(e)) => lista = atr(e, "val").filter(|v| v != "0").unwrap_or_default(),
            ("ilvl", Some(e)) => nivel = atr(e, "val").and_then(|v| v.parse().ok()).unwrap_or(0).min(8),
            ("jc", Some(e)) => {
                alinea = match atr(e, "val").as_deref() {
                    Some("center") => "centro",
                    Some("right" | "end") => "derecha",
                    Some("both") => "justo",
                    _ => "",
                }
            }
            ("r", Some(_)) => letra = Letra::default(),
            ("rPr", e) => en_letra = e.is_some(),
            ("b", Some(e)) if en_letra => letra.negrita = si(e),
            ("i", Some(e)) if en_letra => letra.cursiva = si(e),
            ("u", Some(e)) if en_letra => letra.subrayada = si(e),
            ("strike", Some(e)) if en_letra => letra.tachada = si(e),
            ("color", Some(e)) if en_letra => letra.color = atr(e, "val").filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()) && c != "000000").unwrap_or_default(),
            ("vertAlign", Some(e)) if en_letra => {
                letra.altura = match atr(e, "val").as_deref() {
                    Some("superscript") => 1,
                    Some("subscript") => 2,
                    _ => 0,
                }
            }
            // Lo borrado con el control de cambios no se muestra.
            ("del" | "moveFrom", Some(_)) => borrado += 1,
            ("del" | "moveFrom", None) => borrado = borrado.saturating_sub(1),
            ("t", e) => en_texto = e.is_some(),
            ("tab", Some(_)) if !en_letra && !parrafo.is_empty() => parrafo += "&emsp;",
            ("br", Some(e)) => {
                if atr(e, "type").as_deref() == Some("page") {
                    salto = true;
                } else {
                    parrafo += "<br>";
                }
            }
            ("hyperlink", Some(e)) => {
                if let Some(u) = atr(e, "id").and_then(|i| rel.get(&i).cloned()).filter(|u| u.starts_with("http") || u.starts_with("mailto:")) {
                    parrafo += &format!("<a href=\"{}\">", esc(&u));
                    enlace = true;
                }
            }
            ("hyperlink", None) if enlace => {
                parrafo += "</a>";
                enlace = false;
            }
            ("blip", Some(e)) => {
                if let Some(d) = atr(e, "embed").and_then(|i| imagen(&i)) {
                    parrafo += &format!("<img src=\"{d}\" alt=\"\">");
                }
            }
            ("p", None) => {
                let p = std::mem::take(&mut parrafo);
                if !lista.is_empty() && titulo == 0 {
                    let tipo = if numeradas.get(&(lista.clone(), nivel)).copied().unwrap_or(false) { "ol" } else { "ul" };
                    cerrar(&mut out, &mut listas, nivel as usize + 1);
                    if listas.len() == nivel as usize + 1 && listas.last() != Some(&tipo) {
                        cerrar(&mut out, &mut listas, nivel as usize);
                    }
                    if listas.len() == nivel as usize + 1 {
                        out += "</li>\n";
                    }
                    while listas.len() < nivel as usize + 1 {
                        out += &format!("<{tipo}>");
                        listas.push(tipo);
                        if listas.len() < nivel as usize + 1 {
                            out += "<li>";
                        }
                    }
                    out += &format!("<li>{p}");
                } else {
                    cerrar(&mut out, &mut listas, 0);
                    let clase = if alinea.is_empty() { String::new() } else { format!(" class=\"{alinea}\"") };
                    if titulo > 0 {
                        out += &format!("<h{titulo}>{p}</h{titulo}>\n");
                    } else if p.is_empty() {
                        out += "<p>&nbsp;</p>\n";
                    } else {
                        out += &format!("<p{clase}>{p}</p>\n");
                    }
                }
                if std::mem::take(&mut salto) {
                    cerrar(&mut out, &mut listas, 0);
                    out += "<div style=\"break-after:page\"></div>\n";
                }
            }
            ("tbl", Some(_)) => {
                cerrar(&mut out, &mut listas, 0);
                out += "<table>\n";
            }
            ("tbl", None) => out += "</table>\n",
            ("tr", Some(_)) => out += "<tr>",
            ("tr", None) => out += "</tr>\n",
            ("tc", Some(_)) => {
                out += "<td>";
                guardadas.push(std::mem::take(&mut listas));
            }
            ("gridSpan", Some(e)) => {
                // El ancho viene justo despues de abrir la celda.
                if let (Some(v), true) = (atr(e, "val").and_then(|v| v.parse::<u32>().ok()), out.ends_with("<td>")) {
                    out.truncate(out.len() - 1);
                    out += &format!(" colspan=\"{v}\">");
                }
            }
            ("tc", None) => {
                cerrar(&mut out, &mut listas, 0);
                out += "</td>";
                listas = guardadas.pop().unwrap_or_default();
            }
            _ => {}
        }
    })?;
    cerrar(&mut out, &mut listas, 0);
    Some(out)
}

// ---------------------------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------------------------

fn edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("Microsoft\\Edge\\Application\\msedge.exe")).find(|p| p.exists())
}

fn direccion(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut u = String::from(if s.starts_with("//") { "file:" } else { "file:///" });
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) {
            u.push(b as char);
        } else {
            u += &format!("%{b:02X}");
        }
    }
    u
}

pub fn a_pdf(p: &Path, destino: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let edge = edge().ok_or_else(|| crate::i18n::tr("Hace falta Microsoft Edge para crear el PDF.").to_string())?;
    let tmp = std::env::temp_dir().join(format!("vantel-pdf-{}-{}", std::process::id(), Instant::now().elapsed().as_nanos() as u64 ^ p.as_os_str().len() as u64));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let r = (|| {
        let origen = match a_html(p)? {
            Some(h) => {
                let f = tmp.join("documento.html");
                std::fs::write(&f, h).map_err(|e| e.to_string())?;
                f
            }
            None => std::path::absolute(p).map_err(|e| e.to_string())?,
        };
        let sal = tmp.join("salida.pdf");
        let mut c = std::process::Command::new(edge)
            .args(["--headless", "--disable-gpu", "--no-first-run", "--disable-extensions", "--disable-sync", "--no-pdf-header-footer"])
            .arg(format!("--user-data-dir={}", tmp.join("perfil").display()))
            .arg(format!("--print-to-pdf={}", sal.display()))
            .arg(direccion(&origen))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| e.to_string())?;
        let t = Instant::now();
        loop {
            if c.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            if t.elapsed() > Duration::from_secs(90) {
                let _ = c.kill();
                return Err(crate::i18n::tr("El documento tardó demasiado en convertirse.").into());
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        // Edge puede terminar de escribir un momento despues de cerrar.
        for _ in 0..40 {
            if std::fs::metadata(&sal).is_ok_and(|m| m.len() > 100) {
                return std::fs::copy(&sal, destino).map(|_| ()).map_err(|e| e.to_string());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(crate::i18n::tr("No se pudo crear el PDF.").into())
    })();
    // Los procesos de Edge sueltan su carpeta de a poco.
    std::thread::spawn(move || {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&tmp).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Write;

    #[test]
    fn markdown_sin_scripts() {
        let h = de_markdown("# Hola\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<script>alert(1)</script>\n\n- [x] listo");
        assert!(h.contains("<h1>Hola</h1>") && h.contains("<table>") && h.contains("checkbox"));
        assert!(!h.contains("<script>"));
        assert_eq!(direccion(Path::new("C:\\Mis cosas\\ñ#1.html")), "file:///C:/Mis%20cosas/%C3%B1%231.html");
    }

    fn word(dir: &Path) -> PathBuf {
        let doc = r#"<w:document xmlns:w="w" xmlns:r="r" xmlns:a="a"><w:body>
<w:p><w:pPr><w:pStyle w:val="Ttulo1"/></w:pPr><w:r><w:t>Informe &amp; más</w:t></w:r></w:p>
<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:b/><w:color w:val="FF0000"/></w:rPr><w:t>rojo</w:t></w:r><w:r><w:rPr><w:b w:val="0"/></w:rPr><w:t xml:space="preserve"> normal</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>uno</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>adentro</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>dos</w:t></w:r></w:p>
<w:p><w:hyperlink r:id="rId5"><w:r><w:t>enlace</w:t></w:r></w:hyperlink><w:del><w:r><w:delText>viejo</w:delText><w:t>viejo</w:t></w:r></w:del></w:p>
<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>celda</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
        let p = dir.join("informe.docx");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        for (n, d) in [
            ("word/document.xml", doc),
            ("word/styles.xml", r#"<w:styles xmlns:w="w"><w:style w:styleId="Ttulo1"><w:name w:val="heading 1"/></w:style></w:styles>"#),
            ("word/numbering.xml", r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#),
            ("word/_rels/document.xml.rels", r#"<Relationships><Relationship Id="rId5" Target="https://ejemplo.cl/?a=1&amp;b=2"/></Relationships>"#),
        ] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        p
    }

    #[test]
    fn word_a_html_y_pdf() {
        let dir = std::env::temp_dir().join(format!("vantel-doc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = word(&dir);
        let h = a_html(&p).unwrap().unwrap();
        assert!(a_texto(&p).unwrap().starts_with("Informe & más\nrojo normal\nuno\n"));
        for t in ["<h1>Informe &amp; más</h1>", "<p class=\"centro\"><span style=\"color:#FF0000\"><strong>rojo</strong></span> normal</p>", "<ol><li>uno<ul><li>adentro</li></ul>\n</li>\n<li>dos</li></ol>", "<a href=\"https://ejemplo.cl/?a=1&amp;b=2\">enlace</a>", "<td colspan=\"2\"><p>celda</p>\n</td>"] {
            assert!(h.contains(t), "falta {t}\n{h}");
        }
        assert!(!h.contains("viejo"));
        if edge().is_none() {
            eprintln!("saltada: sin Edge");
        } else {
            let s = dir.join("s.pdf");
            a_pdf(&p, &s).unwrap();
            assert!(std::fs::read(&s).unwrap().starts_with(b"%PDF"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

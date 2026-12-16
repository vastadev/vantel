//! Enlaces que son una carpeta o que esconden el archivo: se mira que hay adentro y se ofrece.
//!
//! La idea es la de las extensiones de Gopeed, pero ya incluidas. Cada sitio se consulta por donde
//! lo hace su propia pagina:
//! - MediaFire, Pixeldrain, MEGA: su interfaz publica.
//! - Carpetas publicas de Google Drive: la lista simple que Drive ofrece para incrustar.
//! - GoFile: pide los permisos con JavaScript; se abre la pagina sin mostrarla (`navegador`) y se lee
//!   la misma respuesta que recibe ella.
//!
//! Nada de esto salta claves, limites ni esperas: si el sitio las pide, se abre la pagina.

use std::io::Read;

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::motor::{con_reintentos, Credencial, Fallo, Tarea};
use super::nombres::{decodificar, limpiar};
use crate::i18n::tr;

/// Algo que se puede bajar de una carpeta, una pagina o un torrent.
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Elemento {
    /// Con «/» si va dentro de una subcarpeta.
    pub nombre: String,
    /// 0 = no se sabe.
    pub tam: u64,
    pub url: String,
    pub referer: String,
    pub cookies: String,
    pub agente: String,
    /// Clave de MEGA (32 bytes en base64).
    pub clave: String,
}

/// Lo que se encontro: nombre de la carpeta y sus archivos.
pub struct Hallado {
    pub nombre: String,
    pub lista: Vec<Elemento>,
}

#[derive(Debug, PartialEq, Clone)]
enum Que {
    GoFile(String),
    MediaFire(String),
    Pixeldrain(String),
    Drive(String),
    /// (carpeta, clave, subcarpeta o archivo elegido)
    MegaCarpeta(String, String, String),
    MegaArchivo(String, String),
}

fn que(url: &str) -> Option<Que> {
    let (_, r) = url.split_once("://")?;
    let (host, ruta) = r.split_once('/')?;
    let host = host.to_lowercase();
    let host = host.trim_start_matches("www.");
    let (camino, marca) = ruta.split_once('#').unwrap_or((ruta, ""));
    let p: Vec<&str> = camino.split('?').next().unwrap_or("").split('/').filter(|x| !x.is_empty()).collect();
    let s = |x: &str| x.to_string();
    Some(match (host, &p[..]) {
        ("gofile.io", ["d", id, ..]) => Que::GoFile(s(id)),
        ("mediafire.com", ["folder", id, ..]) => Que::MediaFire(s(id)),
        ("pixeldrain.com", ["l", id, ..]) => Que::Pixeldrain(s(id)),
        ("drive.google.com", ["drive", .., "folders", id]) => Que::Drive(s(id)),
        ("mega.nz" | "mega.io" | "mega.co.nz", ["folder", id]) => {
            let mut m = marca.split('/');
            let clave = s(m.next()?);
            Que::MegaCarpeta(s(id), clave, s(m.nth(1).unwrap_or("")))
        }
        ("mega.nz" | "mega.io" | "mega.co.nz", ["file", id]) => Que::MegaArchivo(s(id), s(marca)),
        ("mega.nz" | "mega.io" | "mega.co.nz", []) => {
            let m: Vec<&str> = marca.split('!').collect();
            match m[..] {
                ["", id, k] => Que::MegaArchivo(s(id), s(k)),
                ["F", id, k, ..] => Que::MegaCarpeta(s(id), s(k), String::new()),
                _ => return None,
            }
        }
        _ => return None,
    })
}

pub fn es_conocido(url: &str) -> bool {
    que(url).is_some()
}

fn mal<T>(t: &str) -> Result<T, Fallo> {
    Err(Fallo::Error(t.to_string()))
}

fn pedir(t: &Tarea, url: &str) -> Result<String, Fallo> {
    let mut b = Vec::new();
    con_reintentos(t, url, &Credencial::default(), None)?.into_reader().take(32 << 20).read_to_end(&mut b)?;
    Ok(String::from_utf8_lossy(&b).to_string())
}
fn pedir_json(t: &Tarea, url: &str) -> Result<Value, Fallo> {
    serde_json::from_str(&pedir(t, url)?).map_err(|_| Fallo::Pagina)
}

/// `None` si el sitio no es de los conocidos. `Fallo::Pagina` = hay que abrirla a mano.
pub fn escanear(t: &Tarea, url: &str) -> Option<Result<Hallado, Fallo>> {
    Some(match que(url)? {
        Que::GoFile(id) => gofile(t, &id),
        Que::MediaFire(id) => mediafire(t, &id),
        Que::Pixeldrain(id) => pixeldrain(t, &id),
        Que::Drive(id) => drive(t, &id),
        Que::MegaCarpeta(id, k, elegido) => mega_carpeta(&id, &k, &elegido),
        // Un archivo de MEGA se baja directo: ver `mega_enlace`.
        Que::MegaArchivo(..) => return None,
    })
}

fn num(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0)
}
fn texto(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
/// Cada parte de la ruta, con un nombre valido en Windows.
fn unir(dir: &str, n: &str) -> String {
    let n = limpiar(n);
    if dir.is_empty() { n } else { format!("{dir}/{n}") }
}

/// Subcarpetas que se recorren como maximo, para no dar vueltas sin fin.
const MAX_CARPETAS: usize = 200;

fn pixeldrain(t: &Tarea, id: &str) -> Result<Hallado, Fallo> {
    let v = pedir_json(t, &format!("https://pixeldrain.com/api/list/{id}"))?;
    let lista = v["files"].as_array().map(|l| l.iter().map(|f| Elemento { nombre: limpiar(&texto(&f["name"])), tam: num(&f["size"]), url: format!("https://pixeldrain.com/api/file/{}?download", texto(&f["id"])), ..Default::default() }).collect()).unwrap_or_default();
    Ok(Hallado { nombre: texto(&v["title"]), lista })
}

fn mediafire(t: &Tarea, id: &str) -> Result<Hallado, Fallo> {
    let api = |que: &str, k: &str, extra: &str| format!("https://www.mediafire.com/api/1.5/folder/{que}.php?folder_key={k}&response_format=json{extra}");
    let nombre = pedir_json(t, &api("get_info", id, "")).map(|v| texto(&v["response"]["folder_info"]["name"])).unwrap_or_default();
    let mut lista = Vec::new();
    let mut faltan = vec![(id.to_string(), String::new())];
    let mut vistas = 0;
    while let Some((k, dir)) = faltan.pop() {
        vistas += 1;
        if vistas > MAX_CARPETAS {
            break;
        }
        for tipo in ["files", "folders"] {
            for parte in 1..100 {
                let v = pedir_json(t, &api("get_content", &k, &format!("&content_type={tipo}&chunk={parte}&chunk_size=1000")))?;
                let c = &v["response"]["folder_content"];
                for x in c[tipo].as_array().into_iter().flatten() {
                    if tipo == "folders" {
                        faltan.push((texto(&x["folderkey"]), unir(&dir, &texto(&x["name"]))));
                    } else {
                        lista.push(Elemento { nombre: unir(&dir, &texto(&x["filename"])), tam: num(&x["size"]), url: texto(&x["links"]["normal_download"]), ..Default::default() });
                    }
                }
                if c["more_chunks"].as_str() != Some("yes") {
                    break;
                }
            }
        }
    }
    Ok(Hallado { nombre, lista })
}

/// El archivo de verdad detras de una pagina de MediaFire. El enlace vence: se busca en cada bajada.
pub fn mediafire_directo(html: &str) -> Option<String> {
    // Los atributos del boton grande. A veces la direccion viene en base64 en otro atributo.
    let i = html.find("id=\"downloadButton\"")?;
    let ini = html[..i].rfind('<')?;
    let boton = &html[ini..i + html[i..].find('>')?];
    let atr = |n: &str| boton.split_once(&format!("{n}=\"")).and_then(|x| x.1.split('"').next()).map(str::to_string);
    atr("data-scrambled-url").and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok()).and_then(|b| String::from_utf8(b).ok()).or_else(|| atr("href")).filter(|u| u.starts_with("https://"))
}

fn drive(t: &Tarea, id: &str) -> Result<Hallado, Fallo> {
    let (mut lista, mut raiz) = (Vec::new(), String::new());
    let mut faltan = vec![(id.to_string(), String::new())];
    let mut vistas = 0;
    while let Some((k, dir)) = faltan.pop() {
        vistas += 1;
        if vistas > MAX_CARPETAS {
            break;
        }
        let h = pedir(t, &format!("https://drive.google.com/embeddedfolderview?id={k}#list"))?;
        let (n, v) = leer_drive(&h);
        if raiz.is_empty() {
            raiz = n;
        }
        for (es_dir, id, n) in v {
            if es_dir {
                faltan.push((id, unir(&dir, &n)));
            } else {
                lista.push(Elemento { nombre: unir(&dir, &n), url: format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"), ..Default::default() });
            }
        }
    }
    if lista.is_empty() { Err(Fallo::Pagina) } else { Ok(Hallado { nombre: raiz, lista }) }
}

/// (titulo, [(es carpeta, id, nombre)])
fn leer_drive(h: &str) -> (String, Vec<(bool, String, String)>) {
    let limpio = |t: &str| t.replace("&amp;", "&").replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").trim().to_string();
    let titulo = h.split_once("<title>").and_then(|x| x.1.split("</title>").next()).map(limpio).unwrap_or_default();
    let mut v = Vec::new();
    for e in h.split("id=\"entry-").skip(1) {
        let Some(nombre) = e.split_once("flip-entry-title\">").and_then(|x| x.1.split('<').next()).map(limpio) else { continue };
        let id = e.split('"').next().unwrap_or("").to_string();
        let a = e.split_once("href=\"").and_then(|x| x.1.split('"').next()).unwrap_or("");
        // Los documentos de Google no son archivos: se abren en su editor.
        if a.contains("docs.google.com") || id.is_empty() {
            continue;
        }
        v.push((a.contains("/folders/"), id, nombre));
    }
    (titulo, v)
}

// ---------------------------------------------------------------------------------------------
// GoFile
// ---------------------------------------------------------------------------------------------

/// Guarda lo que la pagina recibe de su servidor. Pide la lista entera de una vez (ella la pide de a 100).
pub const OIR_GOFILE: &str = "(()=>{const f=window.fetch;window.__vt=[];window.fetch=async function(a,b){let u=String((a&&a.url)||a);if(typeof a==='string')a=a.replace('pageSize=100','pageSize=1000');const r=await f.call(this,a,b);if(u.includes('/contents/'))r.clone().json().then(j=>window.__vt.push(j)).catch(()=>{});return r}})()";

fn gofile(t: &Tarea, id: &str) -> Result<Hallado, Fallo> {
    let mut raiz = String::new();
    let mut lista = Vec::new();
    let mut faltan = vec![(id.to_string(), String::new())];
    let mut vistas = 0;
    while let Some((id, dir)) = faltan.pop() {
        vistas += 1;
        if vistas > 40 {
            break;
        }
        let pagina = format!("https://gofile.io/d/{id}");
        let r = super::navegador::leer(&pagina, OIR_GOFILE, "JSON.stringify(window.__vt||[])", |s| serde_json::from_str::<Value>(s).is_ok_and(|v| v.as_array().is_some_and(|l| !l.is_empty())), &|| t.parada())?;
        let v: Value = serde_json::from_str(&r.texto).unwrap_or_default();
        let d = v.as_array().and_then(|l| l.iter().find(|x| x["status"] == "ok")).map(|x| x["data"].clone()).unwrap_or_default();
        if vistas == 1 {
            raiz = texto(&d["name"]);
        }
        let (archivos, carpetas) = leer_gofile(&d, &dir);
        // Con clave, o si cambiaron algo: que la persona lo vea en la pagina.
        if vistas == 1 && archivos.is_empty() && carpetas.is_empty() {
            return Err(if v.as_array().is_some_and(|l| l.iter().any(|x| x["status"] == "error-notFound")) { Fallo::Error(tr("El archivo ya no está en el servidor.").into()) } else { Fallo::Pagina });
        }
        lista.extend(archivos.into_iter().map(|e| Elemento { referer: pagina.clone(), cookies: r.cookies.clone(), agente: r.agente.clone(), ..e }));
        faltan.extend(carpetas);
    }
    Ok(Hallado { nombre: if raiz == id { String::new() } else { raiz }, lista })
}

fn leer_gofile(d: &Value, dir: &str) -> (Vec<Elemento>, Vec<(String, String)>) {
    let (mut a, mut c) = (Vec::new(), Vec::new());
    let hijos: Vec<&Value> = d["children"].as_object().map(|o| o.values().collect()).or_else(|| d["children"].as_array().map(|l| l.iter().collect())).unwrap_or_default();
    for x in hijos {
        let n = unir(dir, &texto(&x["name"]));
        if x["type"] == "folder" {
            c.push((texto(if x["code"].is_string() { &x["code"] } else { &x["id"] }), n));
        } else if x["link"].as_str().is_some_and(|l| l.starts_with("https://")) {
            a.push(Elemento { nombre: n, tam: num(&x["size"]), url: texto(&x["link"]), ..Default::default() });
        }
    }
    (a, c)
}

// ---------------------------------------------------------------------------------------------
// MEGA: los archivos viajan cifrados y la clave va en el enlace, despues del «#».
// ---------------------------------------------------------------------------------------------

fn b64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

/// De la clave del archivo (32 bytes) salen la de cifrado y el comienzo del contador.
fn partes(clave: &[u8]) -> Option<([u8; 16], [u8; 8])> {
    let c: &[u8; 32] = clave.try_into().ok()?;
    let mut k = [0u8; 16];
    for i in 0..16 {
        k[i] = c[i] ^ c[i + 16];
    }
    Some((k, c[16..24].try_into().unwrap()))
}

/// Descifra un pedazo que empieza en el byte `pos` del archivo.
pub fn mega_descifrar(clave: &str, pos: u64, b: &mut [u8]) {
    let Some((k, n)) = b64(clave).and_then(|c| partes(&c)) else { return };
    let aes = Aes128::new(&k.into());
    let (mut i, mut corrido) = (pos / 16, (pos % 16) as usize);
    let mut hecho = 0;
    while hecho < b.len() {
        let mut c = [0u8; 16];
        c[..8].copy_from_slice(&n);
        c[8..].copy_from_slice(&i.to_be_bytes());
        let mut g = GenericArray::from(c);
        aes.encrypt_block(&mut g);
        for x in &g[corrido..] {
            if hecho == b.len() {
                break;
            }
            b[hecho] ^= x;
            hecho += 1;
        }
        corrido = 0;
        i += 1;
    }
}

fn ecb(clave: &[u8], b: &mut [u8]) {
    let aes = Aes128::new(GenericArray::from_slice(clave));
    b.chunks_exact_mut(16).for_each(|c| aes.decrypt_block(GenericArray::from_mut_slice(c)));
}

/// El nombre va cifrado en «at»: «MEGA{"n":"archivo.zip"}» con ceros al final.
fn mega_nombre(at: &str, k: &[u8; 16]) -> Option<String> {
    let mut b = b64(at)?;
    let aes = Aes128::new(&(*k).into());
    let mut antes = [0u8; 16];
    for c in b.chunks_exact_mut(16) {
        let cifrado: [u8; 16] = (&*c).try_into().unwrap();
        aes.decrypt_block(GenericArray::from_mut_slice(c));
        c.iter_mut().zip(antes).for_each(|(x, y)| *x ^= y);
        antes = cifrado;
    }
    let t = String::from_utf8_lossy(&b).trim_end_matches('\0').to_string();
    serde_json::from_str::<Value>(t.strip_prefix("MEGA")?).ok()?["n"].as_str().map(str::to_string)
}

fn mega_api(carpeta: &str, pedido: Value) -> Result<Value, Fallo> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + std::process::id() as u64 * 1000;
    let mut u = format!("https://g.api.mega.co.nz/cs?id={id}");
    if !carpeta.is_empty() {
        u += &format!("&n={carpeta}");
    }
    let r: Value = ureq::post(&u).timeout(std::time::Duration::from_secs(40)).send_json(json!([pedido])).map_err(|_| Fallo::Error(tr("MEGA no respondió. Prueba más tarde.").into()))?.into_json().map_err(|_| Fallo::Error(tr("MEGA no respondió. Prueba más tarde.").into()))?;
    let r = if r.is_array() { r[0].clone() } else { r };
    match r.as_i64() {
        Some(-9 | -16 | -15 | -11) => mal(tr("El archivo ya no está en MEGA, o el enlace no está completo.")),
        Some(-17 | -24) => mal(tr("MEGA llegó al límite de descarga de hoy para tu conexión. Sigue más tarde.")),
        Some(_) => mal(tr("MEGA no respondió. Prueba más tarde.")),
        None => Ok(r),
    }
}

fn mega_carpeta(id: &str, clave: &str, elegido: &str) -> Result<Hallado, Fallo> {
    let k = b64(clave).filter(|k| k.len() == 16).ok_or_else(|| Fallo::Error(tr("Al enlace de MEGA le falta la clave (lo que va después de #).").into()))?;
    let v = mega_api(id, json!({"a": "f", "c": 1, "r": 1, "ca": 1}))?;
    Ok(leer_mega(&v, id, clave, &k, elegido))
}

fn leer_mega(v: &Value, carpeta: &str, clave: &str, k: &[u8], elegido: &str) -> Hallado {
    use std::collections::HashMap;
    let mut dirs: HashMap<String, (String, String)> = HashMap::new();
    let mut archivos = Vec::new();
    let mut raiz = None;
    for x in v["f"].as_array().into_iter().flatten() {
        let (h, p) = (texto(&x["h"]), texto(&x["p"]));
        // «dueno:clave/dueno:clave»: sirve la primera que calce de largo.
        let largo = if x["t"] == 1 { 16 } else { 32 };
        let Some(mut c) = x["k"].as_str().and_then(|t| t.split('/').find_map(|p| b64(p.rsplit(':').next()?).filter(|b| b.len() == largo))) else { continue };
        ecb(k, &mut c);
        if x["t"] == 1 {
            let Some(n) = mega_nombre(&texto(&x["a"]), &c[..16].try_into().unwrap()) else { continue };
            // La primera carpeta es la compartida.
            raiz.get_or_insert_with(|| (h.clone(), n.clone()));
            dirs.insert(h, (p, n));
        } else if let Some((ka, _)) = partes(&c) {
            let Some(n) = mega_nombre(&texto(&x["a"]), &ka) else { continue };
            archivos.push((h, p, n, num(&x["s"]), base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&c)));
        }
    }
    let (raiz_h, mut nombre) = raiz.unwrap_or_default();
    // La raiz que se muestra: la compartida, o la subcarpeta del enlace.
    let tope = if dirs.contains_key(elegido) { elegido.to_string() } else { raiz_h };
    if let Some(d) = dirs.get(&tope) {
        nombre = d.1.clone();
    }
    let ruta = |p: &str| -> Option<String> {
        let (mut v, mut h) = (Vec::new(), p.to_string());
        while h != tope {
            let (padre, n) = dirs.get(&h)?;
            v.push(limpiar(n));
            h = padre.clone();
            if v.len() > 50 {
                return None;
            }
        }
        v.reverse();
        Some(v.join("/"))
    };
    let uno = archivos.iter().any(|a| a.0 == elegido);
    let lista = archivos
        .iter()
        .filter(|a| !uno || a.0 == elegido)
        .filter_map(|(h, p, n, tam, c)| Some(Elemento { nombre: unir(&ruta(p)?, n), tam: *tam, url: format!("https://mega.nz/folder/{carpeta}#{clave}/file/{h}"), clave: c.clone(), ..Default::default() }))
        .collect();
    Hallado { nombre, lista }
}

/// Para bajar un archivo de MEGA: direccion temporal, clave, nombre y tamano.
pub fn mega_enlace(url: &str, clave: &str) -> Option<Result<(String, String, String, u64), Fallo>> {
    let (carpeta, k, pedido) = match que(url)? {
        Que::MegaArchivo(id, k) => (String::new(), k, json!({"a": "g", "g": 1, "ssl": 2, "p": id})),
        Que::MegaCarpeta(id, _, h) if !clave.is_empty() => (id, clave.to_string(), json!({"a": "g", "g": 1, "ssl": 2, "n": h})),
        _ => return None,
    };
    let Some((ka, _)) = b64(&k).and_then(|c| partes(&c)) else { return Some(mal(tr("Al enlace de MEGA le falta la clave (lo que va después de #)."))) };
    Some(mega_api(&carpeta, pedido).and_then(|v| {
        let g = texto(&v["g"]);
        if g.is_empty() {
            return mal(tr("MEGA llegó al límite de descarga de hoy para tu conexión. Sigue más tarde."));
        }
        Ok((g, k, mega_nombre(&texto(&v["at"]), &ka).map(|n| limpiar(&n)).unwrap_or_default(), num(&v["s"])))
    }))
}

/// Un nombre para la tarea mientras se mira que hay adentro.
pub fn nombre_provisorio(url: &str) -> Option<String> {
    Some(match que(url)? {
        Que::GoFile(i) => format!("GoFile {i}"),
        Que::MediaFire(i) => format!("MediaFire {i}"),
        Que::Pixeldrain(i) => format!("Pixeldrain {i}"),
        Que::Drive(_) => "Google Drive".into(),
        Que::MegaCarpeta(i, ..) | Que::MegaArchivo(i, _) => format!("MEGA {i}"),
    })
}

/// El ultimo trozo de una direccion, para mostrarlo.
pub fn nombre_de(e: &Elemento) -> String {
    decodificar(e.nombre.rsplit('/').next().unwrap_or(&e.nombre))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reconoce_los_sitios() {
        assert_eq!(que("https://gofile.io/d/abc"), Some(Que::GoFile("abc".into())));
        assert_eq!(que("https://www.mediafire.com/folder/k1/Nombre"), Some(Que::MediaFire("k1".into())));
        assert_eq!(que("https://drive.google.com/drive/u/0/folders/ID?usp=sharing"), Some(Que::Drive("ID".into())));
        assert_eq!(que("https://mega.nz/folder/ID#KEY/file/F1"), Some(Que::MegaCarpeta("ID".into(), "KEY".into(), "F1".into())));
        assert_eq!(que("https://mega.nz/#!ID!KEY"), Some(Que::MegaArchivo("ID".into(), "KEY".into())));
        assert_eq!(que("https://mega.nz/#F!ID!KEY"), Some(Que::MegaCarpeta("ID".into(), "KEY".into(), String::new())));
        assert!(!es_conocido("https://ejemplo.cl/a.zip") && !es_conocido("https://www.mediafire.com/file/x/a.zip/file"));
    }

    /// Cifra como lo haria MEGA y comprueba nombre, carpetas y contenido (tambien a medio bloque).
    #[test]
    fn mega_ida_y_vuelta() {
        let enc = |b: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b);
        let maestra = [7u8; 16];
        let cifra_ecb = |k: &[u8], b: &[u8]| {
            let mut v = b.to_vec();
            let aes = Aes128::new(GenericArray::from_slice(k));
            v.chunks_exact_mut(16).for_each(|c| aes.encrypt_block(GenericArray::from_mut_slice(c)));
            v
        };
        let atributo = |k: &[u8; 16], n: &str| {
            let mut b = format!("MEGA{}", json!({"n": n})).into_bytes();
            b.resize(b.len().div_ceil(16) * 16, 0);
            let aes = Aes128::new(&(*k).into());
            let mut antes = [0u8; 16];
            for c in b.chunks_exact_mut(16) {
                c.iter_mut().zip(antes).for_each(|(x, y)| *x ^= y);
                aes.encrypt_block(GenericArray::from_mut_slice(c));
                antes = (&*c).try_into().unwrap();
            }
            enc(&b)
        };
        let clave: Vec<u8> = (0..32).map(|i| i * 3 + 1).collect();
        let (ka, _) = partes(&clave).unwrap();
        let (d1, d2) = ([9u8; 16], [4u8; 16]);
        let v = json!({"f": [
            {"h": "R", "p": "x", "t": 1, "a": atributo(&d1, "Fotos"), "k": format!("R:{}", enc(&cifra_ecb(&maestra, &d1)))},
            {"h": "S", "p": "R", "t": 1, "a": atributo(&d2, "Año 1"), "k": format!("R:{}", enc(&cifra_ecb(&maestra, &d2)))},
            {"h": "A", "p": "S", "t": 0, "s": 100, "a": atributo(&ka, "playa ñ.jpg"), "k": format!("R:{}", enc(&cifra_ecb(&maestra, &clave)))},
        ]});
        let h = leer_mega(&v, "ID", "K", &maestra, "");
        assert_eq!((h.nombre.as_str(), h.lista.len(), h.lista[0].nombre.as_str(), h.lista[0].tam), ("Fotos", 1, "Año 1/playa ñ.jpg", 100));
        assert_eq!(leer_mega(&v, "ID", "K", &maestra, "S").lista[0].nombre, "playa ñ.jpg");
        assert_eq!(h.lista[0].clave, enc(&clave));
        // Cifrar y descifrar es lo mismo; de a pedazos da igual que entero.
        let original: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let mut c = original.clone();
        mega_descifrar(&enc(&clave), 0, &mut c);
        assert_ne!(c, original);
        let (a, b) = c.split_at_mut(333);
        mega_descifrar(&enc(&clave), 333, b);
        mega_descifrar(&enc(&clave), 0, a);
        assert_eq!(c, original);
    }

    #[test]
    fn lee_gofile_drive_y_mediafire() {
        let d = json!({"children": {"1": {"type": "file", "name": "a:b.rar", "size": 5, "link": "https://s/x"}, "2": {"type": "folder", "name": "Extra", "code": "zz"}}});
        let (a, c) = leer_gofile(&d, "Raíz");
        assert_eq!((a[0].nombre.as_str(), a[0].tam), ("Raíz/a_b.rar", 5));
        assert_eq!(c, [("zz".to_string(), "Raíz/Extra".to_string())]);
        let h = r#"<title>Mis cosas</title><div class="flip-entry" id="entry-F1"><a href="https://drive.google.com/file/d/F1/view"><div class="flip-entry-title">uno &amp; dos.pdf</div></a></div>
            <div id="entry-D1"><a href="https://drive.google.com/drive/folders/D1"><div class="flip-entry-title">Sub</div></a></div><div id="entry-G1"><a href="https://docs.google.com/document/d/G1"><div class="flip-entry-title">Doc</div></a></div>"#;
        let (t, v) = leer_drive(h);
        assert_eq!(t, "Mis cosas");
        assert_eq!(v, [(false, "F1".into(), "uno & dos.pdf".into()), (true, "D1".into(), "Sub".into())]);
        assert_eq!(mediafire_directo(r#"<a class="input" href="https://download1.mediafire.com/x/a.zip" id="downloadButton">"#).as_deref(), Some("https://download1.mediafire.com/x/a.zip"));
        assert_eq!(mediafire_directo(r##"<a href="#" data-scrambled-url="aHR0cHM6Ly9kLmNsL2E=" id="downloadButton">"##).as_deref(), Some("https://d.cl/a"));
    }
}

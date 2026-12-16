//! Cuando el enlace lleva a una pagina y no a un archivo.
//!
//! Primero se prueban los atajos de sitios conocidos (la misma direccion, en su forma directa).
//! Despues se miran los enlaces que trae la pagina. Si no hay nada claro, la persona la abre en
//! `navegador` y elige ahi.

use super::nombres::{nombre_de_url, tipo_de, Tipo};

/// La direccion directa de un enlace para compartir, si el sitio tiene una.
pub fn directo(url: &str) -> Option<String> {
    let (_, resto) = url.split_once("://")?;
    let (host, ruta) = resto.split_once('/').unwrap_or((resto, ""));
    let host = host.to_lowercase();
    let partes: Vec<&str> = ruta.split(['?', '#']).next().unwrap_or("").split('/').collect();
    let parametro = |n: &str| ruta.split_once('?').and_then(|q| q.1.split(['&', '#']).find_map(|p| p.strip_prefix(n)?.strip_prefix('=')));
    match host.trim_start_matches("www.") {
        "dropbox.com" if matches!(partes.first(), Some(&"s" | &"scl" | &"sh")) => {
            let (base, q) = url.split_once('?').unwrap_or((url, ""));
            let q: Vec<&str> = q.split('&').filter(|p| !p.is_empty() && !p.starts_with("dl=")).chain(["dl=1"]).collect();
            (parametro("dl") != Some("1")).then(|| format!("{base}?{}", q.join("&")))
        }
        "drive.google.com" => {
            let id = match partes[..] {
                ["file", "d", id, ..] => id,
                ["open" | "uc"] => parametro("id")?,
                _ => return None,
            };
            Some(format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"))
        }
        "github.com" => match partes[..] {
            [u, r, "blob", ref mas @ ..] if mas.len() > 1 => Some(format!("https://raw.githubusercontent.com/{u}/{r}/{}", mas.join("/"))),
            _ => None,
        },
        "pixeldrain.com" => match partes[..] {
            ["u", id] if !id.is_empty() => Some(format!("https://pixeldrain.com/api/file/{id}?download")),
            _ => None,
        },
        _ => None,
    }
}

/// Si la direccion pide una pagina a proposito («algo.html»).
pub fn pide_pagina(url: &str) -> bool {
    let n = nombre_de_url(url).to_lowercase();
    [".html", ".htm", ".xhtml", ".mhtml"].iter().any(|e| n.ends_with(e))
}

/// Une un enlace de la pagina con la direccion de la pagina.
fn unir(base: &str, r: &str) -> Option<String> {
    let r = r.trim().replace("&amp;", "&");
    if r.starts_with("http://") || r.starts_with("https://") {
        return Some(r);
    }
    let (esquema, resto) = base.split_once("://")?;
    let sin = resto.split(['?', '#']).next()?;
    let (host, ruta) = sin.split_once('/').unwrap_or((sin, ""));
    if let Some(x) = r.strip_prefix("//") {
        return Some(format!("{esquema}://{x}"));
    }
    if r.is_empty() || r.starts_with('#') || r.split(['/', '?']).next().is_some_and(|p| p.contains(':')) {
        return None;
    }
    if let Some(x) = r.strip_prefix('/') {
        return Some(format!("{esquema}://{host}/{x}"));
    }
    let mut v: Vec<&str> = ruta.split('/').collect();
    v.pop();
    for p in r.split('/') {
        match p {
            "." => {}
            ".." => {
                v.pop();
            }
            p => v.push(p),
        }
    }
    Some(format!("{esquema}://{host}/{}", v.join("/")))
}

/// Los archivos para bajar que enlaza la pagina (no sus adornos: fotos, estilos o programas).
pub fn archivos(html: &str, base: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let min = html.to_ascii_lowercase();
    for (atributo, solo_medios) in [("href", false), ("src", true)] {
        let mut i = 0;
        while let Some(k) = min[i..].find(atributo) {
            i += k + atributo.len();
            let Some(resto) = html[i..].trim_start().strip_prefix('=') else { continue };
            let resto = resto.trim_start();
            let Some(q) = resto.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
            let Some(u) = resto[1..].split(q).next().and_then(|r| unir(base, r)) else { continue };
            let sirve = match tipo_de(&nombre_de_url(&u)) {
                Tipo::Video | Tipo::Musica => true,
                Tipo::Comprimido | Tipo::Programa | Tipo::Documento => !solo_medios,
                Tipo::Imagen | Tipo::Otro => false,
            };
            if sirve && !v.contains(&u) {
                v.push(u);
            }
        }
    }
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn enlaces_para_compartir() {
        let d = |u| directo(u).unwrap_or_default();
        assert_eq!(d("https://www.dropbox.com/scl/fi/abc/a.zip?rlkey=x&dl=0"), "https://www.dropbox.com/scl/fi/abc/a.zip?rlkey=x&dl=1");
        assert_eq!(d("https://www.dropbox.com/s/abc/a.zip?dl=1"), "");
        assert_eq!(d("https://drive.google.com/file/d/ID1/view?usp=sharing"), "https://drive.usercontent.google.com/download?id=ID1&export=download&confirm=t");
        assert_eq!(d("https://drive.google.com/open?id=ID2"), "https://drive.usercontent.google.com/download?id=ID2&export=download&confirm=t");
        assert_eq!(d("https://drive.google.com/drive/folders/x"), "");
        assert_eq!(d("https://github.com/u/r/blob/main/a/b.rs"), "https://raw.githubusercontent.com/u/r/main/a/b.rs");
        assert_eq!(d("https://ejemplo.cl/a.zip"), "");
        assert!(pide_pagina("https://a.cl/x/manual.html?v=1") && !pide_pagina("https://gofile.io/d/abc"));
    }

    #[test]
    fn busca_en_la_pagina() {
        let h = r##"<a href="/f/Juego v1.zip?t=1&amp;k=2">x</a><img src="logo.png"><link href="a.css"><a href='../b/info.pdf'>y</a>
            <a href="#x">z</a><a href="javascript:ir()">n</a><video src="//cdn.cl/v.mp4"></video><script src="m.js"></script><a HREF = "/f/Juego v1.zip?t=1&amp;k=2">otra vez</a>"##;
        assert_eq!(archivos(h, "https://a.cl/d/e/pag?q=1"), ["https://a.cl/f/Juego v1.zip?t=1&k=2", "https://a.cl/d/b/info.pdf", "https://cdn.cl/v.mp4"]);
        assert!(archivos("ñ<a href=>ñ href", "https://a.cl").is_empty());
    }
}

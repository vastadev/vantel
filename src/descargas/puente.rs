//! La conexion con el navegador. La extension (carpeta `extension`) le habla a Vantel por el canal que
//! los navegadores tienen para eso: abren este programa y le pasan el enlace por la entrada estandar.
//! Ninguna pagina puede usarlo: el navegador solo se lo permite a la extension de Vantel.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::navegador::Captura;
use crate::i18n::tr;

const NOMBRE: &str = "com.vantel.descargas";
/// Sale de la clave publica del manifiesto: es la misma en todos los equipos.
const ID_CHROME: &str = "anbpojhhbogliiphbnnhmghmkaiojgja";
const ID_FIREFOX: &str = "descargas@vantel.app";
/// Con esto empieza lo que se le pasa a la ventana de Descargas.
const PREFIJO: &str = "vantel-captura:";

const ARCHIVOS: [(&str, &[u8]); 6] = [
    ("manifest.json", include_bytes!("../../extension/manifest.json")),
    ("fondo.js", include_bytes!("../../extension/fondo.js")),
    ("panel.html", include_bytes!("../../extension/panel.html")),
    ("panel.js", include_bytes!("../../extension/panel.js")),
    ("icono-48.png", include_bytes!("../../extension/icono-48.png")),
    ("icono-96.png", include_bytes!("../../extension/icono-96.png")),
];

/// (nombre, clave del registro)
const NAVEGADORES: [(&str, &str); 5] = [
    ("Chrome", "Software\\Google\\Chrome\\NativeMessagingHosts"),
    ("Edge", "Software\\Microsoft\\Edge\\NativeMessagingHosts"),
    ("Brave", "Software\\BraveSoftware\\Brave-Browser\\NativeMessagingHosts"),
    ("Chromium", "Software\\Chromium\\NativeMessagingHosts"),
    ("Firefox", "Software\\Mozilla\\NativeMessagingHosts"),
];

#[derive(Deserialize, Serialize, Default, Debug, PartialEq)]
#[serde(default)]
struct Pedido {
    url: String,
    referer: String,
    nombre: String,
    agente: String,
    cookies: String,
}

fn carpeta() -> PathBuf {
    crate::config::carpeta().join("extension-navegador")
}
fn buzon() -> PathBuf {
    crate::config::carpeta().join("descargas-capturas")
}

fn manifiesto(firefox: bool, exe: &Path) -> String {
    let mut m = serde_json::json!({ "name": NOMBRE, "description": "Vantel Descargas", "path": exe, "type": "stdio" });
    if firefox {
        m["allowed_extensions"] = serde_json::json!([ID_FIREFOX]);
    } else {
        m["allowed_origins"] = serde_json::json!([format!("chrome-extension://{ID_CHROME}/")]);
    }
    serde_json::to_string_pretty(&m).unwrap_or_default()
}

/// Deja la extension en una carpeta y le dice a los navegadores con que programa habla.
pub fn conectar() -> Result<PathBuf, String> {
    let d = carpeta();
    let mal = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&d).map_err(mal)?;
    for (n, b) in ARCHIVOS {
        std::fs::write(d.join(n), b).map_err(mal)?;
    }
    let exe = crate::asociaciones::exe_para("--descargas");
    for f in [false, true] {
        let p = crate::config::carpeta().join(if f { "puente-firefox.json" } else { "puente-chrome.json" });
        std::fs::write(&p, manifiesto(f, &exe)).map_err(mal)?;
        for (n, k) in NAVEGADORES {
            if (n == "Firefox") == f {
                crate::asociaciones::poner(&format!("{k}\\{NOMBRE}"), "", &p.display().to_string());
            }
        }
    }
    Ok(d)
}

/// Al apagarlo o desinstalar Vantel: no queda nada apuntando a este programa.
pub fn desconectar() {
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
    for (_, k) in NAVEGADORES {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(format!("{k}\\{NOMBRE}")));
        }
    }
    for n in ["puente-firefox.json", "puente-chrome.json"] {
        let _ = std::fs::remove_file(crate::config::carpeta().join(n));
    }
    let _ = std::fs::remove_dir_all(carpeta());
}

pub fn conectado() -> bool {
    crate::config::carpeta().join("puente-chrome.json").exists()
}

/// Lo abrio un navegador: Chrome pasa el origen de la extension; Firefox, la ruta del manifiesto y su id.
pub fn me_llama_un_navegador() -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    a.iter().any(|a| *a == format!("chrome-extension://{ID_CHROME}/") || a == ID_FIREFOX)
}

fn leer(r: &mut impl Read) -> Option<Pedido> {
    let mut n = [0u8; 4];
    r.read_exact(&mut n).ok()?;
    let n = u32::from_le_bytes(n) as usize;
    if n > 1 << 20 {
        return None;
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}

/// Un salto de linea en una cabecera se meteria en el pedido al sitio.
fn sano(p: Pedido) -> Option<Pedido> {
    let malo = |t: &str| t.chars().any(|c| c.is_control());
    // Solo direcciones de internet: un archivo del equipo no se pide desde el navegador.
    let sirve = super::nombres::es_enlace(&p.url) || super::ftp::es_ftp(&p.url) || super::torrent::es_magnet(&p.url);
    (sirve && ![&p.url, &p.referer, &p.agente, &p.cookies].iter().any(|t| malo(t))).then_some(p)
}

/// Atiende un pedido del navegador y termina.
pub fn atender() {
    let r = leer(&mut std::io::stdin().lock()).and_then(sano).ok_or(tr("Ese enlace no se puede descargar.").to_string()).and_then(|p| {
        let d = buzon();
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        // El nombre no se adivina: otro programa no puede dejar uno en su lugar.
        let n = crate::mail::oauth::azar(16).map_err(|e| e.to_string())?.replace(|c: char| !c.is_ascii_alphanumeric(), "");
        let f = d.join(format!("{n}.json"));
        std::fs::write(&f, serde_json::to_vec(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::process::Command::new(crate::asociaciones::exe_para("--descargas")).arg("--descargas").arg(format!("{PREFIJO}{n}")).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
    });
    let t = match r {
        Ok(()) => serde_json::json!({ "ok": true }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    }
    .to_string();
    let mut s = std::io::stdout().lock();
    let _ = s.write_all(&(t.len() as u32).to_le_bytes());
    let _ = s.write_all(t.as_bytes());
    let _ = s.flush();
}

pub fn es_captura(a: &str) -> bool {
    a.strip_prefix(PREFIJO).is_some_and(|n| n.len() > 8 && n.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Lo que dejo el navegador; se borra al leerlo, porque puede traer la sesion de un sitio.
pub fn recoger(a: &str) -> Option<Captura> {
    let f = buzon().join(format!("{}.json", a.strip_prefix(PREFIJO).filter(|_| es_captura(a))?));
    let b = std::fs::read(&f);
    let _ = std::fs::remove_file(&f);
    let p = sano(serde_json::from_slice(&b.ok()?).ok()?)?;
    Some(Captura { url: p.url, nombre: p.nombre, pagina: p.referer, cookies: p.cookies, agente: p.agente })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_id_sale_de_la_clave() {
        use base64::Engine;
        use sha2::Digest;
        let m: serde_json::Value = serde_json::from_slice(ARCHIVOS[0].1).unwrap();
        let k = base64::engine::general_purpose::STANDARD.decode(m["key"].as_str().unwrap()).unwrap();
        let id: String = sha2::Sha256::digest(k)[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect();
        assert_eq!(id, ID_CHROME);
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], ID_FIREFOX);
        for (n, _) in ARCHIVOS.iter().skip(1) {
            let t = ARCHIVOS.iter().take(3).map(|a| String::from_utf8_lossy(a.1)).collect::<String>();
            assert!(t.contains(n), "{n} no se usa");
        }
        let c = manifiesto(false, Path::new("C:\\V\\VantelDescargas.exe"));
        assert!(c.contains(&format!("chrome-extension://{ID_CHROME}/")) && c.contains("C:\\\\V\\\\VantelDescargas.exe") && !manifiesto(true, Path::new("x")).contains("allowed_origins"));
    }

    #[test]
    fn lee_solo_pedidos_sanos() {
        let m = |j: &str| {
            let mut b = (j.len() as u32).to_le_bytes().to_vec();
            b.extend(j.as_bytes());
            leer(&mut &b[..]).and_then(sano)
        };
        let p = m(r#"{"url":"https://a.cl/x.zip","referer":"https://a.cl/","cookies":"s=1","nombre":"x.zip"}"#).unwrap();
        assert_eq!((p.url.as_str(), p.cookies.as_str()), ("https://a.cl/x.zip", "s=1"));
        assert_eq!(m(r#"{"url":"https://a.cl/x","cookies":"s=1\r\nHost: otro"}"#), None);
        // Un archivo del equipo no se pide desde el navegador.
        assert_eq!(m(r#"{"url":"C:\\Windows\\x.torrent"}"#), None);
        assert_eq!(m(r#"{"url":"javascript:alert(1)"}"#), None);
        assert_eq!(leer(&mut &[255u8, 255, 255, 255, 1][..]), None);
        assert!(es_captura("vantel-captura:abcdef123456") && !es_captura("vantel-captura:../../x") && !es_captura("https://a.cl"));
    }
}

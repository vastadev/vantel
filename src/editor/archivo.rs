//! Leer y guardar archivos de texto respetando como venian (codificacion y fin de linea), y la
//! sesion de Notas: al cerrar se guardan las pestanas abiertas, incluido el texto que no se
//! guardo en ningun archivo, y vuelven tal cual al abrir (como el Bloc de notas de Windows 11).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, Default)]
pub enum Codif {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// La pagina de codigos de Windows del equipo (por ejemplo Windows-1252).
    Ansi,
}

impl Codif {
    pub fn nombre(self) -> &'static str {
        match self {
            Codif::Utf8 => "UTF-8",
            Codif::Utf8Bom => "UTF-8 BOM",
            Codif::Utf16Le => "UTF-16 LE",
            Codif::Utf16Be => "UTF-16 BE",
            Codif::Ansi => "ANSI",
        }
    }
}

/// Tope para abrir: 64 MB (mas que eso no es una nota).
const MAX: u64 = 64 * 1024 * 1024;

pub struct Leido {
    pub texto: String,
    pub codif: Codif,
    pub fin: &'static str,
}

fn ansi_a_texto(b: &[u8]) -> String {
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        if n <= 0 {
            return String::from_utf8_lossy(b).into_owned();
        }
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}

/// Texto a la pagina de codigos del equipo. None si alguna letra no existe en ella.
fn texto_a_ansi(s: &str) -> Option<Vec<u8>> {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        return Some(Vec::new());
    }
    unsafe {
        let mut perdio = windows::Win32::Foundation::BOOL(0);
        let n = WideCharToMultiByte(CP_ACP, 0, &w, None, None, Some(&mut perdio));
        if n <= 0 || perdio.as_bool() {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        WideCharToMultiByte(CP_ACP, 0, &w, Some(&mut b), None, None);
        Some(b)
    }
}

pub fn decodificar(b: &[u8]) -> (String, Codif) {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(r).into_owned(), Codif::Utf8Bom);
    }
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return (String::from_utf16_lossy(&u), if le { Codif::Utf16Le } else { Codif::Utf16Be });
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_string(), Codif::Utf8),
        Err(_) => (ansi_a_texto(b), Codif::Ansi),
    }
}

pub fn leer(ruta: &Path) -> Result<Leido, String> {
    let meta = std::fs::metadata(ruta).map_err(|e| e.to_string())?;
    if meta.len() > MAX {
        return Err(crate::i18n::tr("El archivo es demasiado grande para Notas (más de 64 MB).").into());
    }
    let b = std::fs::read(ruta).map_err(|e| e.to_string())?;
    // Un archivo con muchos bytes nulos (y sin BOM UTF-16) no es texto.
    let nulos = b.iter().take(8192).filter(|x| **x == 0).count();
    if nulos > 8 && !(b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF])) {
        return Err(crate::i18n::tr("Esto no parece un archivo de texto.").into());
    }
    let (texto, codif) = decodificar(&b);
    let fin = if texto.contains("\r\n") {
        "\r\n"
    } else if texto.contains('\n') {
        "\n"
    } else {
        "\r\n"
    };
    Ok(Leido { texto, codif, fin })
}

/// Guarda de forma segura: escribe un archivo temporal al lado y despues lo cambia por el
/// original, asi un corte de luz nunca deja el archivo a medias. Si el texto ya no cabe en ANSI,
/// se guarda en UTF-8 y se devuelve la codificacion usada.
pub fn guardar(ruta: &Path, texto: &str, codif: Codif) -> Result<Codif, String> {
    let (bytes, usada) = match codif {
        Codif::Utf8 => (texto.as_bytes().to_vec(), Codif::Utf8),
        Codif::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(texto.as_bytes());
            (v, Codif::Utf8Bom)
        }
        Codif::Utf16Le | Codif::Utf16Be => {
            let le = codif == Codif::Utf16Le;
            let mut v = if le { vec![0xFF, 0xFE] } else { vec![0xFE, 0xFF] };
            for u in texto.encode_utf16() {
                v.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
            }
            (v, codif)
        }
        Codif::Ansi => match texto_a_ansi(texto) {
            Some(b) => (b, Codif::Ansi),
            None => (texto.as_bytes().to_vec(), Codif::Utf8),
        },
    };
    let tmp = ruta.with_extension(format!("{}.vantel-tmp", ruta.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    // `sync_all`: el contenido llega al disco antes de cambiar uno por otro.
    std::fs::File::create(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, &bytes).and_then(|_| f.sync_all())).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    if let Err(e) = std::fs::rename(&tmp, ruta) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(usada)
}

// ---------------------------------------------------------------------------------------------
// Sesion
// ---------------------------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct PestanaGuardada {
    pub ruta: Option<String>,
    /// Texto sin guardar (solo si la pestana tenia cambios o nunca se guardo).
    pub texto: Option<String>,
    pub codif: Codif,
    pub crlf: bool,
    pub linea: usize,
    pub col: usize,
    /// Numero de las notas sin nombre ("Sin título 3").
    pub numero: usize,
    /// Es la nota rapida con este id: su texto vive en notas.json.
    #[serde(default)]
    pub rapida: Option<u64>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Sesion {
    pub pestanas: Vec<PestanaGuardada>,
    pub activa: usize,
    pub zoom: f32,
    pub ajuste: bool,
}

fn archivo_sesion() -> PathBuf {
    crate::config::carpeta().join("notas_sesion.json")
}

pub fn cargar_sesion() -> Sesion {
    std::fs::read_to_string(archivo_sesion()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn guardar_sesion(s: &Sesion) {
    if let Ok(t) = serde_json::to_string(s) {
        let _ = crate::config::escribir_entero(&archivo_sesion(), t.as_bytes());
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn codificaciones() {
        assert_eq!(decodificar("hola ñ".as_bytes()).1, Codif::Utf8);
        assert_eq!(decodificar(&[0xEF, 0xBB, 0xBF, b'a']), ("a".to_string(), Codif::Utf8Bom));
        assert_eq!(decodificar(&[0xFF, 0xFE, b'a', 0]), ("a".to_string(), Codif::Utf16Le));
        assert_eq!(decodificar(&[0xFE, 0xFF, 0, b'a']), ("a".to_string(), Codif::Utf16Be));
        // 0xF1 suelto no es UTF-8: se lee como ANSI.
        assert_eq!(decodificar(&[b'a', 0xF1]).1, Codif::Ansi);
    }

    #[test]
    fn guardar_y_leer() {
        let dir = std::env::temp_dir().join(format!("vantel-notas-prueba-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let r = dir.join("a.txt");
        for c in [Codif::Utf8, Codif::Utf8Bom, Codif::Utf16Le, Codif::Utf16Be] {
            assert_eq!(guardar(&r, "línea 1\r\nlínea 2", c).unwrap(), c);
            let l = leer(&r).unwrap();
            assert_eq!(l.texto, "línea 1\r\nlínea 2");
            assert_eq!(l.codif, c);
            assert_eq!(l.fin, "\r\n");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

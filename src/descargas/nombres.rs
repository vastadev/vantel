//! Nombres de archivo seguros a partir de enlaces y cabeceras, y de que tipo es cada archivo.

pub fn es_enlace(s: &str) -> bool {
    let b = s.to_lowercase();
    let resto = b.strip_prefix("https://").or_else(|| b.strip_prefix("http://"));
    resto.is_some_and(|r| r.len() > 3 && !r.starts_with('/')) && !s.contains(char::is_whitespace)
}

pub(super) fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = if b[i] == b'%' { b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None };
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|e| e.into_bytes().iter().map(|c| *c as char).collect())
}

pub fn nombre_de_url(url: &str) -> String {
    let sin = url.split(['?', '#']).next().unwrap_or(url);
    let ruta = sin.split_once("://").map(|x| x.1).unwrap_or(sin).trim_end_matches('/');
    limpiar(&decodificar(ruta.rsplit_once('/').map(|x| x.1).unwrap_or(ruta)))
}

pub fn nombre_de_cabecera(c: &str) -> Option<String> {
    // filename*=UTF-8''… manda sobre filename="…".
    let min = c.to_ascii_lowercase();
    if let Some(i) = min.find("filename*=") {
        let p = c[i + 10..].split(';').next().unwrap_or("").trim().trim_matches('"');
        if let Some((_, n)) = p.split_once("''").filter(|x| !x.1.is_empty()) {
            return Some(decodificar(n));
        }
    }
    let r = c[min.find("filename=")? + 9..].trim();
    let n = match r.strip_prefix('"') {
        Some(q) => q.split('"').next().unwrap_or(""),
        None => r.split(';').next().unwrap_or("").trim(),
    };
    (!n.is_empty()).then(|| decodificar(n))
}

/// Nombre valido en Windows: sin rutas, sin caracteres prohibidos ni nombres reservados.
pub fn limpiar(n: &str) -> String {
    // Los caracteres que invierten el texto sirven para disfrazar un .exe de otra cosa.
    let s: String = n.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) || ('\u{202A}'..='\u{202E}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).trim_start();
    let (mut base, ext) = partir(s);
    if base.chars().count() > 150 {
        base = base.chars().take(150).collect();
    }
    let r = base.to_uppercase();
    let puerto = r.len() == 4 && (r.starts_with("COM") || r.starts_with("LPT")) && r.as_bytes()[3].is_ascii_digit();
    if puerto || matches!(r.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        base.insert(0, '_');
    }
    let s = if ext.is_empty() { base } else { format!("{base}.{ext}") };
    if s.is_empty() { "descarga".into() } else { s }
}

/// (nombre, extension).
pub fn partir(n: &str) -> (String, String) {
    match n.rsplit_once('.') {
        Some((b, e)) if !b.is_empty() && !e.is_empty() && e.len() <= 10 && !e.contains(' ') => (b.into(), e.into()),
        _ => (n.into(), String::new()),
    }
}

pub fn extension_de(tipo: &str) -> Option<&'static str> {
    Some(match tipo {
        "application/pdf" => "pdf",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-7z-compressed" => "7z",
        "application/json" => "json",
        "text/html" => "html",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/flac" => "flac",
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tipo {
    Video,
    Musica,
    Imagen,
    Documento,
    Comprimido,
    Programa,
    Otro,
}

impl Tipo {
    pub fn carpeta(self) -> Option<&'static str> {
        let tr = crate::i18n::tr;
        Some(match self {
            Tipo::Video => tr("Videos"),
            Tipo::Musica => tr("Música"),
            Tipo::Imagen => tr("Imágenes"),
            Tipo::Documento => tr("Documentos"),
            Tipo::Comprimido => tr("Comprimidos"),
            Tipo::Programa => tr("Programas"),
            Tipo::Otro => return None,
        })
    }
    pub fn icono(self) -> &'static str {
        match self {
            Tipo::Video => "video",
            Tipo::Musica => "musica",
            Tipo::Imagen => "imagen",
            Tipo::Documento => "documento",
            Tipo::Comprimido => "carpeta",
            Tipo::Programa => "ventana",
            Tipo::Otro => "bajada",
        }
    }
}

pub fn tipo_de(nombre: &str) -> Tipo {
    match partir(nombre).1.to_lowercase().as_str() {
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" | "wmv" | "flv" | "m3u8" => Tipo::Video,
        "mp3" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wav" | "wma" => Tipo::Musica,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "svg" | "bmp" | "tif" | "tiff" | "heic" | "ico" => Tipo::Imagen,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" | "epub" | "odt" | "ods" => Tipo::Documento,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "iso" | "tgz" => Tipo::Comprimido,
        "exe" | "msi" | "msix" | "appx" | "apk" | "dmg" | "deb" | "jar" => Tipo::Programa,
        _ => Tipo::Otro,
    }
}

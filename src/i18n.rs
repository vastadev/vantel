//! Idiomas de Vantel (1.0.0): ingles (por defecto), espanol, portugues de Brasil, chino simplificado,
//! ruso, aleman, frances y japones. El texto base del codigo esta en espanol: `tr("frase")` devuelve
//! la frase en el idioma activo y, si falta la traduccion, la misma frase en espanol (nunca falla).
//! Idioma activo: el de `config.idioma` ("" = el de Windows; si no es uno de los 8, ingles).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// (codigo, nombre en su propio idioma, etiqueta BCP 47)
pub const IDIOMAS: [(&str, &str, &str); 8] = [
    ("en", "English", "en"),
    ("es", "Español", "es"),
    ("pt", "Português", "pt-BR"),
    ("zh", "简体中文", "zh-CN"),
    ("ru", "Русский", "ru"),
    ("de", "Deutsch", "de"),
    ("fr", "Français", "fr"),
    ("ja", "日本語", "ja"),
];

static ACTUAL: AtomicU8 = AtomicU8::new(0); // indice en IDIOMAS

pub fn indice_de(codigo: &str) -> Option<usize> {
    IDIOMAS.iter().position(|(c, _, _)| *c == codigo)
}

/// Idioma de Windows (idioma de la interfaz del usuario) reducido a uno de los 8; ingles si no hay.
pub fn detectar_windows() -> &'static str {
    let l = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match l & 0x3ff {
        0x09 => "en",
        0x0a => "es",
        0x16 => "pt",
        0x04 => "zh",
        0x19 => "ru",
        0x07 => "de",
        0x0c => "fr",
        0x11 => "ja",
        _ => "en",
    }
}

/// Fija el idioma activo desde el valor guardado en la config ("" = el de Windows).
pub fn fijar(config_idioma: &str) {
    let cod = if config_idioma.is_empty() { detectar_windows() } else { config_idioma };
    ACTUAL.store(indice_de(cod).unwrap_or(0) as u8, Ordering::Relaxed);
}

pub fn codigo() -> &'static str {
    IDIOMAS[ACTUAL.load(Ordering::Relaxed) as usize].0
}

pub fn nombre_nativo(codigo: &str) -> &'static str {
    indice_de(codigo).map(|i| IDIOMAS[i].1).unwrap_or("English")
}

fn tabla(i: usize) -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<Vec<HashMap<&'static str, &'static str>>> = OnceLock::new();
    &T.get_or_init(|| {
        use crate::i18n_tablas as t;
        [t::EN, t::ES, t::PT, t::ZH, t::RU, t::DE, t::FR, t::JA]
            .iter()
            .map(|p| p.iter().cloned().collect())
            .collect()
    })[i]
}

/// Traduce una frase (la clave es el texto en espanol del codigo).
pub fn tr(es: &'static str) -> &'static str {
    let i = ACTUAL.load(Ordering::Relaxed) as usize;
    if i == 1 {
        return es;
    }
    tabla(i).get(es).copied().unwrap_or(es)
}

/// Traduce una frase con huecos `{}` y los rellena en orden con `args` (reemplaza a `format!`).
pub fn fmt(es: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let t = tr(es);
    let mut out = String::with_capacity(t.len() + 16);
    let mut it = args.iter();
    let mut resto = t;
    while let Some(p) = resto.find("{}") {
        out.push_str(&resto[..p]);
        match it.next() {
            Some(a) => out.push_str(&a.to_string()),
            None => out.push_str("{}"),
        }
        resto = &resto[p + 2..];
    }
    out.push_str(resto);
    out
}

/// Frase traducida como texto ancho de Windows (para dialogos que piden PCWSTR). Cada frase se
/// convierte una sola vez y queda guardada mientras dure el programa.
pub fn w(es: &'static str) -> windows::core::PCWSTR {
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<(u8, &'static str), &'static windows::core::HSTRING>>> = OnceLock::new();
    let clave = (ACTUAL.load(Ordering::Relaxed), es);
    let mut m = CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let h = *m.entry(clave).or_insert_with(|| Box::leak(Box::new(windows::core::HSTRING::from(tr(es)))));
    windows::core::PCWSTR(h.as_ptr())
}

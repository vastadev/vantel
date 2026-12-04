//! Datos locales de Vantel.
//!
//! Vantel ya no tiene cuentas ni guarda nada en la nube. Lo unico que habla con el servidor
//! (mod) es el soporte, cuando la persona lo pide, y las actualizaciones. Para llevarse su
//! configuracion a otro PC, cada quien la exporta a un archivo y la importa alla.

use std::path::PathBuf;

/// Servidor de Vantel: solo soporte y actualizaciones.
pub const BASE: &str = "https://auth.capataz.cl";

/// Archivos que viajan en una exportacion: nombre dentro del paquete y archivo real.
fn archivos() -> Vec<(&'static str, PathBuf)> {
    let c = crate::config::carpeta();
    vec![
        ("config.toml", c.join("config.toml")),
        ("notas.json", c.join("notas.json")),
        ("tareas.json", c.join("tareas.json")),
        ("portapapeles.json", c.join("portapapeles.json")),
    ]
}

/// Guarda la configuracion (y opcionalmente notas, tareas y portapapeles) en un archivo .vantel.
pub fn exportar(destino: &std::path::Path, con_datos: bool) -> Result<String, String> {
    let mut paquete = serde_json::Map::new();
    paquete.insert("vantel".into(), serde_json::Value::String(env!("CARGO_PKG_VERSION").into()));
    let mut incluidos = Vec::new();
    for (nombre, ruta) in archivos() {
        if !con_datos && nombre != "config.toml" {
            continue;
        }
        if let Ok(contenido) = std::fs::read_to_string(&ruta) {
            paquete.insert(nombre.to_string(), serde_json::Value::String(contenido));
            incluidos.push(nombre);
        }
    }
    if incluidos.is_empty() {
        return Err(crate::i18n::tr("Todavía no hay nada que exportar.").into());
    }
    let texto = serde_json::to_string_pretty(&serde_json::Value::Object(paquete))
        .map_err(|_| "No se pudo armar el archivo.".to_string())?;
    std::fs::write(destino, texto).map_err(|e| format!("No se pudo guardar el archivo: {e}"))?;
    Ok(crate::i18n::fmt("Exportado: {}.", &[&incluidos.join(", ")]))
}

/// Lee un archivo .vantel y reemplaza los datos locales (deja copia .bak-importar de cada uno).
pub fn importar(origen: &std::path::Path) -> Result<String, String> {
    let texto = std::fs::read_to_string(origen).map_err(|e| format!("No se pudo leer el archivo: {e}"))?;
    let paquete: serde_json::Value = serde_json::from_str(&texto)
        .map_err(|_| "Ese archivo no es una exportación de Vantel.".to_string())?;
    let Some(obj) = paquete.as_object().filter(|o| o.contains_key("vantel")) else {
        return Err(crate::i18n::tr("Ese archivo no es una exportación de Vantel.").into());
    };
    let mut restaurados = Vec::new();
    for (nombre, ruta) in archivos() {
        let Some(contenido) = obj.get(nombre).and_then(|x| x.as_str()) else { continue };
        if nombre == "config.toml" && toml::from_str::<toml::Value>(contenido).is_err() {
            return Err(crate::i18n::tr("La configuración del archivo está dañada; no se importó nada.").into());
        }
        if ruta.exists() {
            let _ = std::fs::copy(&ruta, ruta.with_extension("bak-importar"));
        }
        if std::fs::write(&ruta, contenido).is_ok() {
            restaurados.push(nombre);
        }
    }
    if restaurados.is_empty() {
        return Err(crate::i18n::tr("El archivo no traía datos de Vantel.").into());
    }
    Ok(crate::i18n::fmt("Importado: {}. Reinicia Vantel para ver todos los cambios.", &[&restaurados.join(", ")]))
}

//! Datos locales de Vantel.
//!
//! Vantel ya no tiene cuentas ni guarda nada en la nube. Lo unico que sale a internet es la
//! consulta de actualizaciones a GitHub (y Google, si la persona lo conecta). Para llevarse su
//! configuracion a otro PC, cada quien la exporta a un archivo y la importa alla.

use std::path::PathBuf;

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
    // Los temas propios van con la configuracion: sin ellos, el que se esta usando no existiria alla.
    let temas = crate::temas_propios::lista();
    if !temas.is_empty() {
        paquete.insert("temas".into(), serde_json::Value::Array(temas.iter().filter_map(|t| serde_json::to_value((&t.0, &t.1)).ok()).collect()));
    }
    if incluidos.is_empty() {
        return Err(crate::i18n::tr("Todavía no hay nada que exportar.").into());
    }
    let texto = serde_json::to_string_pretty(&serde_json::Value::Object(paquete))
        .map_err(|_| crate::i18n::tr("No se pudo armar el archivo.").to_string())?;
    std::fs::write(destino, texto).map_err(|e| crate::i18n::fmt("No se pudo guardar el archivo: {}", &[&e]))?;
    Ok(crate::i18n::fmt("Exportado: {}.", &[&incluidos.join(", ")]))
}

/// Lee un archivo .vantel y reemplaza los datos locales (deja copia .bak-importar de cada uno).
pub fn importar(origen: &std::path::Path) -> Result<String, String> {
    let texto = std::fs::read_to_string(origen).map_err(|e| crate::i18n::fmt("No se pudo leer el archivo: {}", &[&e]))?;
    let paquete: serde_json::Value = serde_json::from_str(&texto)
        .map_err(|_| crate::i18n::tr("Ese archivo no es una exportación de Vantel.").to_string())?;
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
        if crate::config::escribir_entero(&ruta, contenido.as_bytes()).is_ok() {
            restaurados.push(nombre);
        }
    }
    // Cada tema se comprueba igual que uno importado suelto; el que no sirve se salta.
    for t in obj.get("temas").and_then(|t| t.as_array()).into_iter().flatten().take(200) {
        if let Ok((id, p)) = serde_json::from_value::<(String, crate::temas_propios::Propio)>(t.clone()) {
            let _ = crate::temas_propios::guardar(&p, Some(&id));
        }
    }
    if restaurados.is_empty() {
        return Err(crate::i18n::tr("El archivo no traía datos de Vantel.").into());
    }
    Ok(crate::i18n::fmt("Importado: {}. Reinicia Vantel para ver todos los cambios.", &[&restaurados.join(", ")]))
}

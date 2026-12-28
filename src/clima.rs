//! Clima con Open-Meteo (gratis, sin cuenta). Se actualiza cada 15 minutos en segundo plano.

use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Dia {
    pub fecha: String,
    pub codigo: i64,
    pub max: f64,
    pub min: f64,
    pub lluvia: i64,
    pub mm: f64,
    pub uv: f64,
    pub amanecer: String,
    pub atardecer: String,
}

#[derive(Clone, Default)]
pub struct Datos {
    pub ciudad: String,
    pub temp: f64,
    pub sensacion: f64,
    pub humedad: i64,
    pub viento: f64,
    pub codigo: i64,
    pub es_dia: bool,
    pub dias: Vec<Dia>,
}

#[derive(Clone, PartialEq)]
pub struct Lugar {
    /// El clima se ve en alguna parte (widget o notch). Si no, no se consulta nada.
    pub activo: bool,
    pub automatico: bool,
    pub ciudad: String,
    pub lat: f64,
    pub lon: f64,
}

impl Lugar {
    /// Apagado, o sin ubicacion automatica y sin ciudad elegida: no hay nada que preguntar.
    pub fn consulta(&self) -> bool {
        self.activo && (self.automatico || !self.ciudad.is_empty())
    }
}

pub struct Clima {
    pub datos: Arc<Mutex<Option<Datos>>>,
    lugar: Arc<Mutex<(Lugar, bool)>>,
}

fn agente() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).build()
}

pub fn codificar(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn ubicar_por_ip() -> Option<(f64, f64, String)> {
    let v: Value = agente().get("https://get.geojs.io/v1/ip/geo.json").call().ok()?.into_json().ok()?;
    // Vienen como texto.
    let n = |k: &str| v[k].as_f64().or_else(|| v[k].as_str()?.parse().ok());
    Some((n("latitude")?, n("longitude")?, v["city"].as_str().unwrap_or("").to_string()))
}

fn consultar(lat: f64, lon: f64, ciudad: String) -> Option<Datos> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=5"
    );
    let v: Value = agente().get(&url).call().ok()?.into_json().ok()?;
    let c = &v["current"];
    let d = &v["daily"];
    let mut dias = Vec::new();
    for i in 0..d["time"].as_array().map(|a| a.len()).unwrap_or(0) {
        dias.push(Dia {
            fecha: d["time"][i].as_str().unwrap_or("").to_string(),
            codigo: d["weather_code"][i].as_i64().unwrap_or(0),
            max: d["temperature_2m_max"][i].as_f64().unwrap_or(0.0),
            min: d["temperature_2m_min"][i].as_f64().unwrap_or(0.0),
            lluvia: d["precipitation_probability_max"][i].as_i64().unwrap_or(0),
            mm: d["precipitation_sum"][i].as_f64().unwrap_or(0.0),
            uv: d["uv_index_max"][i].as_f64().unwrap_or(0.0),
            amanecer: d["sunrise"][i].as_str().and_then(|t| t.split('T').nth(1)).unwrap_or("").to_string(),
            atardecer: d["sunset"][i].as_str().and_then(|t| t.split('T').nth(1)).unwrap_or("").to_string(),
        });
    }
    Some(Datos {
        ciudad,
        temp: c["temperature_2m"].as_f64()?,
        sensacion: c["apparent_temperature"].as_f64().unwrap_or(0.0),
        humedad: c["relative_humidity_2m"].as_i64().unwrap_or(0),
        viento: c["wind_speed_10m"].as_f64().unwrap_or(0.0),
        codigo: c["weather_code"].as_i64().unwrap_or(0),
        es_dia: c["is_day"].as_i64().unwrap_or(1) == 1,
        dias,
    })
}

impl Clima {
    pub fn new(lugar: Lugar) -> Self {
        let datos = Arc::new(Mutex::new(None));
        let lugar = Arc::new(Mutex::new((lugar, true)));
        let (d2, l2) = (datos.clone(), lugar.clone());
        std::thread::spawn(move || {
            let mut ultima: Option<Instant> = None;
            loop {
                let (l, forzar) = {
                    let mut g = l2.lock().unwrap_or_else(|e| e.into_inner());
                    let r = (g.0.clone(), g.1);
                    g.1 = false;
                    r
                };
                let toca = forzar || ultima.map(|u| u.elapsed() > Duration::from_secs(15 * 60)).unwrap_or(true);
                if !l.consulta() {
                    if forzar {
                        *d2.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                } else if toca {
                    let destino = if l.automatico { ubicar_por_ip() } else { Some((l.lat, l.lon, l.ciudad.clone())) };
                    if let Some((lat, lon, ciudad)) = destino {
                        if let Some(r) = consultar(lat, lon, ciudad) {
                            *d2.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                            ultima = Some(Instant::now());
                        } else {
                            // Sin internet: reintenta en 1 minuto.
                            ultima = Some(Instant::now() - Duration::from_secs(14 * 60));
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        Self { datos, lugar }
    }

    /// Cambia la ubicacion y fuerza una actualizacion si cambio.
    pub fn ubicar(&self, l: Lugar) {
        let mut g = self.lugar.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 != l {
            g.0 = l;
            g.1 = true;
        }
    }

    pub fn leer(&self) -> Option<Datos> {
        self.datos.lock().ok().and_then(|g| g.clone())
    }
}

/// Busca ciudades por nombre (para la configuracion).
pub fn buscar_ciudades(nombre: &str) -> Vec<(String, f64, f64)> {
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=es", codificar(nombre));
    let Some(v) = agente().get(&url).call().ok().and_then(|r| r.into_json::<Value>().ok()) else { return Vec::new() };
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let n = r["name"].as_str()?;
                    let region = r["admin1"].as_str().unwrap_or("");
                    let pais = r["country"].as_str().unwrap_or("");
                    let etiqueta = [n, region, pais].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
                    Some((etiqueta, r["latitude"].as_f64()?, r["longitude"].as_f64()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Descripcion y clave de icono para un codigo WMO.
pub fn estado(codigo: i64, dia: bool) -> (&'static str, &'static str) {
    match codigo {
        0 => (crate::i18n::tr("Despejado"), if dia { "sol" } else { "luna" }),
        1 => (crate::i18n::tr("Mayormente despejado"), if dia { "sol" } else { "luna" }),
        2 => (crate::i18n::tr("Parcialmente nublado"), "nube_sol"),
        3 => (crate::i18n::tr("Nublado"), "nube"),
        45 | 48 => (crate::i18n::tr("Niebla"), "niebla"),
        51..=57 => (crate::i18n::tr("Llovizna"), "lluvia"),
        61..=67 => (crate::i18n::tr("Lluvia"), "lluvia"),
        71..=77 | 85 | 86 => (crate::i18n::tr("Nieve"), "nieve"),
        80..=82 => (crate::i18n::tr("Chubascos"), "lluvia"),
        95..=99 => (crate::i18n::tr("Tormenta"), "tormenta"),
        _ => (crate::i18n::tr("Sin datos"), "nube"),
    }
}

#[cfg(test)]
mod pruebas {
    use super::Lugar;

    #[test]
    fn solo_pregunta_si_hace_falta() {
        let l = |activo, automatico, ciudad: &str| Lugar { activo, automatico, ciudad: ciudad.into(), lat: 0.0, lon: 0.0 }.consulta();
        assert!(l(true, true, "") && l(true, false, "Talca"));
        assert!(!l(false, true, "") && !l(false, false, "Talca") && !l(true, false, ""));
    }
}

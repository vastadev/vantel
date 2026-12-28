//! Musica y radios de internet, solo de servicios abiertos y legales, sin cuentas ni claves:
//! - Audius: canciones que sus propios autores publican para escuchar gratis.
//! - Radio Browser: directorio comunitario de radios.
//! - Directorio de podcasts de Apple: solo para encontrar la direccion de cada programa.
//! - LRCLIB: letras sincronizadas.
//! - YouTube: solo el titulo y el autor de un video bajado de ahi, para buscar su letra.
//!
//! Solo se consulta cuando la persona busca algo; no se manda nada mas que lo buscado.

use std::time::Duration;

use serde_json::Value;

use super::biblioteca::{plano, Cancion, Origen};

fn pedir(url: &str, args: &[(&str, &str)]) -> Result<Value, String> {
    let mut p = ureq::get(url).set("User-Agent", "Vantel").timeout(Duration::from_secs(15));
    for (a, b) in args {
        p = p.query(a, b);
    }
    match p.call() {
        Ok(r) => r.into_json().map_err(|_| crate::i18n::tr("El servicio respondió algo que no se entiende.").into()),
        Err(ureq::Error::Status(404, _)) => Err(crate::i18n::tr("No se encontró.").into()),
        Err(ureq::Error::Status(c, _)) => Err(crate::i18n::fmt("El servidor respondió con el error {}.", &[&c])),
        Err(_) => Err(crate::i18n::tr("Sin conexión con el servicio.").into()),
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").trim().to_string()
}

const AUDIUS: &str = "https://api.audius.co/v1";

/// Canciones de Audius: lo buscado o, sin texto, lo mas escuchado de la semana.
pub fn canciones(q: &str) -> Result<Vec<Cancion>, String> {
    let r = if q.trim().is_empty() { pedir(&format!("{AUDIUS}/tracks/trending"), &[("app_name", "Vantel"), ("time", "week")]) } else { pedir(&format!("{AUDIUS}/tracks/search"), &[("app_name", "Vantel"), ("query", q)]) }?;
    Ok(leer_audius(&r))
}

fn leer_audius(r: &Value) -> Vec<Cancion> {
    r["data"]
        .as_array()
        .map(|l| {
            l.iter()
                // Las que se pagan no se pueden escuchar enteras.
                .filter(|t| t["is_streamable"].as_bool() != Some(false) && t["is_stream_gated"].as_bool() != Some(true) && !s(t, "id").is_empty())
                .map(|t| Cancion {
                    ruta: format!("{AUDIUS}/tracks/{}/stream?app_name=Vantel", s(t, "id")),
                    titulo: s(t, "title"),
                    artista: s(&t["user"], "name"),
                    dura: t["duration"].as_f64().unwrap_or(0.0),
                    portada: s(&t["artwork"], "480x480"),
                    origen: Origen::Internet,
                    ..Default::default()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Radios por nombre o, sin texto, las mas votadas del pais.
pub fn radios(q: &str, pais: &str) -> Result<Vec<Cancion>, String> {
    let mut a = vec![("limit", "80"), ("order", "votes"), ("reverse", "true"), ("hidebroken", "true")];
    if q.trim().is_empty() {
        a.push(("countrycode", pais));
    } else {
        a.push(("name", q));
    }
    let r = pedir("https://all.api.radio-browser.info/json/stations/search", &a).or_else(|_| pedir("https://de1.api.radio-browser.info/json/stations/search", &a))?;
    Ok(leer_radios(&r))
}

fn leer_radios(r: &Value) -> Vec<Cancion> {
    r.as_array()
        .map(|l| {
            l.iter()
                .filter(|e| s(e, "url_resolved").starts_with("http"))
                .map(|e| {
                    let kbps = e["bitrate"].as_u64().filter(|b| *b > 0).map(|b| format!("{b} kbps")).unwrap_or_default();
                    let estilo = s(e, "tags").split(',').take(3).map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
                    Cancion { ruta: s(e, "url_resolved"), titulo: s(e, "name"), artista: if estilo.is_empty() { s(e, "country") } else { estilo }, album: kbps, portada: s(e, "favicon"), origen: Origen::Radio, ..Default::default() }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Un programa y la direccion donde publica sus episodios.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Podcast {
    pub nombre: String,
    pub autor: String,
    pub feed: String,
    pub imagen: String,
}

pub fn podcasts(q: &str) -> Result<Vec<Podcast>, String> {
    let r = pedir("https://itunes.apple.com/search", &[("media", "podcast"), ("limit", "60"), ("country", &pais()), ("term", q)])?;
    Ok(leer_podcasts(&r))
}

fn leer_podcasts(r: &Value) -> Vec<Podcast> {
    let l = r["results"].as_array().map(|l| l.as_slice()).unwrap_or_default();
    l.iter().map(|p| Podcast { nombre: s(p, "collectionName"), autor: s(p, "artistName"), feed: s(p, "feedUrl"), imagen: s(p, "artworkUrl600") }).filter(|p| p.feed.starts_with("http") && !p.nombre.is_empty()).collect()
}

/// Los episodios de un programa, del mas nuevo al mas viejo.
pub fn episodios(feed: &str, p: &Podcast) -> Result<Vec<Cancion>, String> {
    use std::io::Read;
    let r = ureq::get(feed).set("User-Agent", "Vantel").timeout(Duration::from_secs(25)).call().map_err(|_| crate::i18n::tr("Sin conexión con el servicio.").to_string())?;
    let mut t = Vec::new();
    r.into_reader().take(30 << 20).read_to_end(&mut t).map_err(|_| crate::i18n::tr("Se cortó la conexión.").to_string())?;
    leer_feed(&String::from_utf8_lossy(&t), p).ok_or_else(|| crate::i18n::tr("El servicio respondió algo que no se entiende.").into())
}

fn leer_feed(t: &str, p: &Podcast) -> Option<Vec<Cancion>> {
    let d = roxmltree::Document::parse_with_options(t.trim_start(), roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).ok()?;
    let texto = |n: &roxmltree::Node, k: &str| n.children().find(|c| c.tag_name().name() == k).and_then(|c| c.text()).unwrap_or("").trim().to_string();
    Some(
        d.descendants()
            .filter(|n| n.tag_name().name() == "item")
            .take(1000)
            .filter_map(|i| {
                let u = i.children().find(|c| c.tag_name().name() == "enclosure")?.attribute("url")?.trim().to_string();
                // «1:02:03», «62:03» o segundos.
                let dura = texto(&i, "duration").split(':').try_fold(0.0, |a, x| x.trim().parse::<f64>().ok().map(|x| a * 60.0 + x)).unwrap_or(0.0);
                // «Tue, 02 Dec 2025 08:00:00 GMT»: basta el dia.
                let fecha = texto(&i, "pubDate").split_whitespace().skip(1).take(3).collect::<Vec<_>>().join(" ");
                let imagen = i.children().find(|c| c.tag_name().name() == "image").and_then(|c| c.attribute("href")).unwrap_or(&p.imagen).to_string();
                u.starts_with("http").then(|| Cancion { ruta: u, titulo: texto(&i, "title"), artista: if fecha.is_empty() { p.nombre.clone() } else { format!("{} · {fecha}", p.nombre) }, album: p.nombre.clone(), dura, portada: imagen, origen: Origen::Internet, ..Default::default() })
            })
            .collect(),
    )
}

/// Pais de Windows, en dos letras («CL»).
pub fn pais() -> String {
    let mut b = [0u16; 10];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultGeoName(&mut b) };
    let p = String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    if p.len() == 2 { p } else { "US".into() }
}

// ---------------------------------------------------------------------------------------------
// Letras
// ---------------------------------------------------------------------------------------------

/// Una letra: (segundo, linea). Sin tiempos, el segundo es negativo.
pub type Letra = Vec<(f64, String)>;

pub fn leer_lrc(t: &str) -> Letra {
    let mut v: Letra = Vec::new();
    let mut corre = 0.0;
    for l in t.lines() {
        let mut resto = l.trim();
        let mut tiempos = Vec::new();
        while let Some((marca, r)) = resto.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(o) = marca.strip_prefix("offset:") {
                corre = o.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            }
            let Some((m, s)) = marca.split_once(':') else { break };
            match (m.parse::<f64>(), s.replace(',', ".").parse::<f64>()) {
                (Ok(m), Ok(s)) => tiempos.push(m * 60.0 + s),
                // Titulo, autor y demas datos.
                _ => {}
            }
            resto = r.trim_start();
        }
        v.extend(tiempos.into_iter().map(|t| ((t - corre).max(0.0), resto.to_string())));
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

fn sin_tiempos(t: &str) -> Letra {
    t.lines().map(|l| (-1.0, l.trim().to_string())).collect()
}

/// La letra de un archivo .lrc o .txt con el mismo nombre que la cancion.
pub fn letra_local(c: &Cancion) -> Option<Letra> {
    if c.origen != Origen::Archivo {
        return None;
    }
    let p = std::path::Path::new(&c.ruta);
    let t = std::fs::read_to_string(p.with_extension("lrc")).ok()?;
    let v = leer_lrc(&t);
    Some(if v.is_empty() { sin_tiempos(&t) } else { v })
}

/// Quita del titulo lo que no es parte del nombre: «(Video Oficial)», «[HD]», «feat. …».
fn titulo_limpio(t: &str) -> String {
    const SOBRA: &[&str] = &["video", "oficial", "official", "lyric", "letra", "audio", "visualizer", "remaster", "hd", "hq", "4k", "feat", "ft", "con", "prod", "explicit"];
    let mut out = String::new();
    let mut resto = t;
    while let Some(i) = resto.find(['(', '[']) {
        let cierra = if resto[i..].starts_with('(') { ')' } else { ']' };
        let Some(f) = resto[i..].find(cierra).map(|f| i + f) else { break };
        let dentro = plano(&resto[i + 1..f]);
        out.push_str(&resto[..i]);
        if !dentro.split(|c: char| !c.is_alphanumeric()).any(|p| SOBRA.iter().any(|s| p == *s || (s.len() > 4 && p.starts_with(s)))) {
            out.push_str(&resto[i..=f]);
        }
        resto = &resto[f + 1..];
    }
    out.push_str(resto);
    // «Tema feat. Otro» sin parentesis. Se busca en el propio texto: al quitar tildes cambian los largos.
    for m in [" feat. ", " ft. ", " feat ", " ft ", " Feat. ", " Ft. ", " FEAT. ", " FT. "] {
        if let Some((a, _)) = out.split_once(m) {
            out = a.to_string();
        }
    }
    let l = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if l.is_empty() { t.trim().into() } else { l }
}

/// Solo letras y numeros, para comparar nombres.
fn pelado(t: &str) -> String {
    plano(t).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Los nombres que hay en «Zion & Lennox feat. Daddy Yankee», sin las palabras que unen.
fn nombres(a: &str) -> Vec<String> {
    plano(a).split(|c: char| !c.is_alphanumeric()).filter(|p| p.len() > 2 && !["feat", "the", "los", "las", "and", "topic", "vevo", "music"].contains(p)).map(str::to_string).collect()
}

/// Elige entre lo que devolvio LRCLIB. Sin artista seguro, la duracion tiene que calzar, y gana el
/// artista que mas se repite. Devuelve la letra y si sus tiempos sirven.
fn elegir(r: &[Value], titulo: &str, artista: &str, dura: f64) -> Option<Letra> {
    let t = pelado(&titulo_limpio(titulo));
    let mios = nombres(artista);
    let quien = |x: &Value| nombres(&s(x, "artistName"));
    let buenos: Vec<(&Value, bool, f64)> = r
        .iter()
        .filter(|x| !t.is_empty() && pelado(&titulo_limpio(&s(x, "trackName"))) == t && (!s(x, "syncedLyrics").is_empty() || !s(x, "plainLyrics").is_empty()))
        .map(|x| (x, quien(x).iter().any(|n| mios.contains(n)), if dura > 1.0 { (x["duration"].as_f64().unwrap_or(0.0) - dura).abs() } else { f64::MAX }))
        .filter(|(_, mismo, dif)| *mismo || *dif <= 2.5)
        .collect();
    let votos = |x: &Value| {
        let q = quien(x);
        buenos.iter().filter(|o| quien(o.0).iter().any(|n| q.contains(n))).count()
    };
    let (x, _, dif) = buenos.iter().max_by(|a, b| {
        let nota = |o: &(&Value, bool, f64)| (o.1, o.2 <= 3.0 && !s(o.0, "syncedLyrics").is_empty(), if o.1 { 0 } else { votos(o.0) });
        nota(a).cmp(&nota(b)).then(b.2.total_cmp(&a.2))
    })?;
    // En otra version de la cancion los tiempos no calzan: se muestra la letra quieta.
    let con = if *dif <= 3.0 || dura <= 1.0 { leer_lrc(&s(x, "syncedLyrics")) } else { Vec::new() };
    let v = if !con.is_empty() {
        con
    } else if !s(x, "plainLyrics").is_empty() {
        sin_tiempos(&s(x, "plainLyrics"))
    } else {
        leer_lrc(&s(x, "syncedLyrics")).into_iter().map(|l| (-1.0, l.1)).collect()
    };
    (!v.iter().all(|l| l.1.is_empty())).then_some(v)
}

/// El codigo de YouTube que dejan los bajadores en el nombre: «Down [MUqtcxE78GA].mp4».
fn codigo_youtube(ruta: &str) -> Option<&str> {
    let n = std::path::Path::new(ruta).file_stem()?.to_str()?;
    let id = n.strip_suffix(']')?.rsplit_once('[')?.1;
    (id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then_some(id)
}

/// Titulo y autor de un video, segun la consulta publica de YouTube.
fn datos_youtube(id: &str) -> Option<(String, String)> {
    let r = pedir("https://www.youtube.com/oembed", &[("format", "json"), ("url", &format!("https://www.youtube.com/watch?v={id}"))]).ok()?;
    let a = s(&r, "author_name");
    Some((s(&r, "title"), a.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim().to_string()))
}

/// Busca la letra. Prueba con lo que dice el archivo y, si falta el artista, con lo que dice
/// YouTube de ese video; al final, solo con el titulo y la duracion.
pub fn letra(c: &Cancion) -> Result<Letra, String> {
    let mut pares = vec![(c.artista.clone(), c.titulo.clone())];
    if c.artista.is_empty() {
        if let Some((t, a)) = codigo_youtube(&c.ruta).filter(|_| c.origen == Origen::Archivo).and_then(datos_youtube) {
            pares.insert(0, (a, t));
        }
    }
    // «Artista - Titulo» dentro del titulo.
    for i in 0..pares.len() {
        if let Some((a, t)) = pares[i].1.split_once(" - ") {
            pares.push((a.trim().into(), t.trim().into()));
        }
    }
    pares.dedup();
    let (mut contesto, mut falla) = (false, String::new());
    for (a, t) in &pares {
        let l = titulo_limpio(t);
        let mut pruebas = Vec::new();
        if !a.is_empty() {
            pruebas.push(vec![("track_name", l.clone()), ("artist_name", a.clone())]);
            pruebas.push(vec![("q", format!("{l} {}", nombres(a).first().cloned().unwrap_or_default()))]);
        }
        pruebas.push(vec![("track_name", l)]);
        for p in pruebas {
            let args: Vec<(&str, &str)> = p.iter().map(|x| (x.0, x.1.as_str())).collect();
            match pedir("https://lrclib.net/api/search", &args) {
                Ok(r) => {
                    contesto = true;
                    if let Some(v) = r.as_array().and_then(|r| elegir(r, t, a, c.dura)) {
                        return Ok(v);
                    }
                }
                Err(e) => falla = e,
            }
        }
    }
    Err(if contesto { crate::i18n::tr("No se encontró.").into() } else { falla })
}

/// Baja una portada (hasta 4 MB). Si falla, prueba una vez mas: estos servidores a veces cortan.
pub fn bajar_imagen(url: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let una = || {
        let mut b = Vec::new();
        ureq::get(url).set("User-Agent", "Vantel").timeout(Duration::from_secs(15)).call().ok()?.into_reader().take(4 << 20).read_to_end(&mut b).ok()?;
        (b.len() > 100).then_some(b)
    };
    una().or_else(|| {
        std::thread::sleep(Duration::from_secs(1));
        una()
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn letras_y_respuestas() {
        let l = leer_lrc("[ti:Algo]\n[00:12.50]Uno\n[00:20.00][01:00.00]Coro\n[00:15]Dos\n");
        assert_eq!(l, vec![(12.5, "Uno".into()), (15.0, "Dos".into()), (20.0, "Coro".into()), (60.0, "Coro".into())]);
        let a = serde_json::json!({"data": [{"id": "x1", "title": "Tema", "duration": 100, "user": {"name": "Ana"}, "artwork": {"480x480": "https://i/p.jpg"}}, {"id": "x2", "title": "Pago", "is_stream_gated": true}]});
        let c = leer_audius(&a);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].titulo.as_str(), c[0].artista.as_str(), c[0].dura), ("Tema", "Ana", 100.0));
        let r = serde_json::json!([{"name": " Radio ", "url_resolved": "http://a/b", "tags": "jazz,blues", "bitrate": 128, "favicon": ""}, {"name": "x", "url_resolved": "ftp://"}]);
        let r = leer_radios(&r);
        assert_eq!((r.len(), r[0].titulo.as_str(), r[0].artista.as_str()), (1, "Radio", "jazz, blues"));
        assert_eq!(pais().len(), 2);
    }

    #[test]
    fn elige_la_letra_correcta() {
        assert_eq!(titulo_limpio("Yo Voy (feat. Daddy Yankee)"), "Yo Voy");
        assert_eq!(titulo_limpio("Tema [Video Oficial] (Remix)"), "Tema (Remix)");
        assert_eq!(titulo_limpio("Única ft. Otro"), "Única");
        assert_eq!(titulo_limpio("Concierto (Contigo)"), "Concierto (Contigo)");
        assert_eq!(codigo_youtube("C:\\a\\Down [MUqtcxE78GA].mp4"), Some("MUqtcxE78GA"));
        assert_eq!(codigo_youtube("C:\\a\\Down [en vivo].mp4"), None);
        let x = |a: &str, t: &str, d: f64, l: &str| serde_json::json!({"artistName": a, "trackName": t, "duration": d, "syncedLyrics": format!("[00:05.00]{l}"), "plainLyrics": l});
        let r = [x("Otro", "Down", 226.0, "mala"), x("Rakim & Ken-Y", "Down", 227.0, "buena"), x("Rakim", "Down Down", 226.0, "no")];
        assert_eq!(elegir(&r, "Down", "Rakim & Ken-Y", 226.0), Some(vec![(5.0, "buena".into())]));
        // Otra version: la letra si, los tiempos no.
        assert_eq!(elegir(&r, "Down", "Ken-Y", 300.0), Some(vec![(-1.0, "buena".into())]));
        // Sin artista y con otra duracion no se adivina; con la misma, gana el mas repetido.
        assert_eq!(elegir(&r, "Down", "", 300.0), None);
        let r = [x("Otro", "Tema", 196.0, "mala"), x("Alexis & Fido", "Tema", 196.0, "buena"), x("Alexis y Fido", "Tema", 197.0, "buena")];
        assert_eq!(elegir(&r, "Tema", "", 196.0).unwrap()[0].1, "buena");
    }

    /// Las canciones de una carpeta: VANTEL_CARPETA=… cargo test letras_reales -- --ignored --nocapture
    #[test]
    #[ignore = "necesita internet"]
    fn letras_reales() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        for p in std::fs::read_dir(std::env::var("VANTEL_CARPETA").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| super::super::biblioteca::es_musica(p)) {
            let c = super::super::biblioteca::leer(&p);
            let t = std::time::Instant::now();
            let r = letra(&c).map(|l| (l.len(), l.iter().any(|x| x.0 > 0.0)));
            println!("letra de «{}»: {r:?} en {:.1} s", c.titulo, t.elapsed().as_secs_f32());
        }
    }

    /// Contra los servicios de verdad. Se corre a mano: `cargo test en_la_red -- --ignored`.
    #[test]
    fn lee_podcasts() {
        let v = serde_json::json!({"results": [{"collectionName": "Ciencia", "artistName": "Ana", "feedUrl": "https://x.cl/feed", "artworkUrl600": "https://x.cl/a.jpg"}, {"collectionName": "Sin feed"}]});
        let p = leer_podcasts(&v);
        assert_eq!((p.len(), p[0].feed.as_str()), (1, "https://x.cl/feed"));
        let f = r#"<?xml version="1.0"?><rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel><title>Ciencia</title><item><title>Uno &amp; dos</title><enclosure url="https://x.cl/1.mp3" type="audio/mpeg"/><itunes:duration>1:02:03</itunes:duration><pubDate>Tue, 02 Dec 2025 08:00:00 GMT</pubDate></item><item><title>Sin sonido</title></item><item><title>Tres</title><enclosure url="https://x.cl/3.mp3"/><itunes:duration>95</itunes:duration><itunes:image href="https://x.cl/3.jpg"/></item></channel></rss>"#;
        let l = leer_feed(f, &p[0]).unwrap();
        assert_eq!(l.iter().map(|c| (c.titulo.as_str(), c.dura, c.artista.as_str())).collect::<Vec<_>>(), [("Uno & dos", 3723.0, "Ciencia · 02 Dec 2025"), ("Tres", 95.0, "Ciencia")]);
        assert_eq!((l[0].portada.as_str(), l[1].portada.as_str()), ("https://x.cl/a.jpg", "https://x.cl/3.jpg"));
        assert!(leer_feed("<html", &p[0]).is_none());
    }

    #[test]
    #[ignore = "necesita internet"]
    fn en_la_red() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let suena = |u: &str| {
            let m = crate::medios::Reproductor::nuevo(None, |_| {}).unwrap();
            m.volumen(0.0);
            m.abrir(u).unwrap();
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(100));
                if m.pos() > 0.5 {
                    return true;
                }
            }
            println!("no sonó: {:?}", m.error());
            false
        };
        let c = canciones("ambient").unwrap();
        println!("audius {} «{}» suena {}", c.len(), c[0].titulo, suena(&c[0].ruta));
        println!("portada {:?}", bajar_imagen(&c[0].portada).and_then(|b| crate::imagenes::mini_de_bytes(&b, 200)).map(|m| (m.w, m.h)));
        let r = radios("", "CL").unwrap();
        let n = r.iter().take(6).filter(|r| suena(&r.ruta)).count();
        println!("radios {} «{}»; de las 6 primeras suenan {n}", r.len(), r[0].titulo);
        let l = letra(&Cancion { titulo: "Bohemian Rhapsody".into(), artista: "Queen".into(), dura: 355.0, ..Default::default() }).unwrap();
        println!("letra: {} líneas, con tiempo: {}", l.len(), l.iter().any(|x| x.0 > 0.0));
    }
}

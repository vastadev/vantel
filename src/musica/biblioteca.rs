//! La musica del equipo: busca archivos, lee sus datos y arma albumes y artistas.
//!
//! Los datos (titulo, artista, duracion…) los lee Windows, que entiende todos los formatos. Se
//! guardan en un archivo y la proxima vez solo se miran los archivos nuevos o cambiados.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Origen {
    #[default]
    Archivo,
    Internet,
    Radio,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cancion {
    /// Ruta del archivo o direccion de internet.
    pub ruta: String,
    pub titulo: String,
    pub artista: String,
    pub album: String,
    /// Artista del album, si el archivo lo dice (en los compilados cambia el de cada cancion).
    pub de: String,
    pub pista: u32,
    pub dura: f64,
    pub cambio: u64,
    pub portada: String,
    pub origen: Origen,
}

impl Cancion {
    pub fn artista_album(&self) -> &str {
        if self.de.is_empty() { &self.artista } else { &self.de }
    }
    /// De donde sale su portada.
    pub fn clave_portada(&self) -> &str {
        if self.portada.is_empty() { if self.origen == Origen::Archivo { &self.ruta } else { "" } } else { &self.portada }
    }
    fn contiene(&self, q: &str) -> bool {
        plano(&self.titulo).contains(q) || plano(&self.artista).contains(q) || plano(&self.album).contains(q)
    }
}

/// Minusculas y sin tildes, para buscar.
pub fn plano(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

pub fn es_musica(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::asociaciones::MUSICA.contains(&e.as_str()) || VIDEOS.contains(&e.as_str())
}

/// Videos musicales: muchas canciones bajadas de internet vienen asi. Se escucha solo el sonido.
const VIDEOS: &[&str] = &["mp4", "m4v", "webm", "mkv", "mov"];

fn es_video(p: &Path) -> bool {
    p.extension().is_some_and(|e| VIDEOS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Un video de mas de 20 minutos es una pelicula o una clase, y uno sin sonido (`dura` < 0) no es
/// una cancion: no se muestran. Igual se guardan, para no leerlos cada vez.
fn es_cancion(c: &Cancion) -> bool {
    !es_video(Path::new(&c.ruta)) || (0.0..=1200.0).contains(&c.dura)
}

#[derive(Clone, Default)]
pub struct Album {
    pub nombre: String,
    pub artista: String,
    pub canciones: Vec<usize>,
}

/// Canciones ordenadas y agrupadas.
#[derive(Default)]
pub struct Biblioteca {
    pub canciones: Vec<Cancion>,
    pub albumes: Vec<Album>,
    /// Artista y sus canciones.
    pub artistas: Vec<(String, Vec<usize>)>,
}

/// En que orden se ven las canciones.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Orden {
    #[default]
    Titulo,
    Artista,
    Album,
    /// Las ultimas que llegaron a la carpeta, primero.
    Nuevas,
    /// Como la persona las fue dejando.
    Mio,
}

/// Saca lo que esta en `de` y lo deja en `a`.
pub fn mover<T>(v: &mut Vec<T>, de: usize, a: usize) {
    if de < v.len() && a < v.len() {
        let x = v.remove(de);
        v.insert(a, x);
    }
}

impl Biblioteca {
    /// `mio` son las rutas en el orden de la persona; las que no estan ahi van al final.
    pub fn armar(mut v: Vec<Cancion>, orden: Orden, mio: &[String]) -> Biblioteca {
        v.sort_by_cached_key(|c| (plano(&c.titulo), plano(&c.artista)));
        match orden {
            Orden::Titulo => {}
            // El orden es estable: dentro de cada artista quedan por titulo.
            Orden::Artista => v.sort_by_cached_key(|c| (c.artista.is_empty(), plano(&c.artista))),
            Orden::Album => v.sort_by_cached_key(|c| (c.album.is_empty(), plano(&c.album), c.pista)),
            Orden::Nuevas => v.sort_by_key(|c| std::cmp::Reverse(c.cambio)),
            Orden::Mio => {
                let lugar: HashMap<&str, usize> = mio.iter().enumerate().map(|(i, r)| (r.as_str(), i)).collect();
                v.sort_by_key(|c| lugar.get(c.ruta.as_str()).copied().unwrap_or(usize::MAX));
            }
        }
        let mut al: BTreeMap<(String, String), Album> = BTreeMap::new();
        let mut ar: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
        for (i, c) in v.iter().enumerate() {
            if !c.album.is_empty() {
                // Sin artista de album, los compilados se juntan por carpeta.
                let quien = if c.de.is_empty() { Path::new(&c.ruta).parent().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default() } else { plano(&c.de) };
                let a = al.entry((plano(&c.album), quien)).or_insert_with(|| Album { nombre: c.album.clone(), artista: c.artista_album().to_string(), canciones: Vec::new() });
                if a.artista != c.artista_album() {
                    a.artista = crate::i18n::tr("Varios artistas").into();
                }
                a.canciones.push(i);
            }
            if !c.artista.is_empty() {
                ar.entry(plano(&c.artista)).or_insert_with(|| (c.artista.clone(), Vec::new())).1.push(i);
            }
        }
        let mut albumes: Vec<Album> = al.into_values().collect();
        for a in &mut albumes {
            a.canciones.sort_by_key(|i| (v[*i].pista == 0, v[*i].pista, *i));
        }
        Biblioteca { canciones: v, albumes, artistas: ar.into_values().collect() }
    }

    pub fn buscar(&self, q: &str) -> Vec<usize> {
        let palabras: Vec<String> = plano(q).split_whitespace().map(str::to_string).collect();
        self.canciones.iter().enumerate().filter(|(_, c)| palabras.iter().all(|p| c.contiene(p))).map(|x| x.0).collect()
    }
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("musica-biblioteca.json")
}

/// Lo que se sabia la vez anterior (para mostrar algo al instante).
pub fn guardada() -> Vec<Cancion> {
    let mut v = leidas();
    v.retain(es_cancion);
    v
}

fn leidas() -> Vec<Cancion> {
    std::fs::read(archivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn carpeta_musica() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Music, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    unsafe {
        SHGetKnownFolderPath(&FOLDERID_Music, KNOWN_FOLDER_FLAG(0), None)
            .ok()
            .and_then(|p| {
                let s = p.to_string().ok();
                windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
                s
            })
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Music"))
    }
}

fn recorrer(dir: &Path, out: &mut Vec<(PathBuf, u64)>, nivel: u32) {
    use std::os::windows::fs::MetadataExt;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        // Los enlaces no se siguen (podrian dar vueltas sin fin); lo oculto tampoco. Las carpetas de
        // OneDrive no son enlaces, aunque se marquen parecido.
        if m.is_symlink() || m.file_attributes() & 0x2 != 0 {
            continue;
        }
        let p = e.path();
        if m.is_dir() {
            if nivel < 12 {
                recorrer(&p, out, nivel + 1);
            }
        } else if es_musica(&p) && m.len() > if es_video(&p) { 300_000 } else { 10_000 } {
            out.push((p, m.last_write_time()));
        }
    }
}

/// Revisa las carpetas y devuelve todo. `avance` recibe (leidas, total).
pub fn escanear(carpetas: &[PathBuf], previas: Vec<Cancion>, avance: impl Fn(usize, usize) + Sync) -> Vec<Cancion> {
    let mut rutas = Vec::new();
    for c in carpetas {
        recorrer(c, &mut rutas, 0);
    }
    rutas.sort();
    rutas.dedup();
    let mut antes: HashMap<String, Cancion> = leidas().into_iter().chain(previas).map(|c| (c.ruta.clone(), c)).collect();
    let (mut listas, mut faltan) = (Vec::new(), Vec::new());
    for (p, t) in rutas {
        match antes.remove(&p.to_string_lossy().to_string()).filter(|c| c.cambio == t) {
            Some(c) => listas.push(c),
            None => faltan.push((p, t)),
        }
    }
    let (total, sig) = (faltan.len(), AtomicUsize::new(0));
    let nuevas = Arc::new(Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..4.min(total) {
            s.spawn(|| {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                }
                loop {
                    let i = sig.fetch_add(1, Relaxed);
                    let Some((p, t)) = faltan.get(i) else { break };
                    let mut c = leer(p);
                    c.cambio = *t;
                    nuevas.lock().unwrap().push(c);
                    if i % 20 == 0 {
                        avance(i, total);
                    }
                }
            });
        }
    });
    listas.append(&mut nuevas.lock().unwrap());
    if let Ok(b) = serde_json::to_vec(&listas) {
        let _ = std::fs::create_dir_all(crate::config::carpeta());
        let _ = std::fs::write(archivo(), b);
    }
    listas.retain(es_cancion);
    listas
}

/// Quita el codigo que dejan los programas para bajar videos: «Down [MUqtcxE78GA]».
fn sin_codigo(n: &str) -> &str {
    match n.strip_suffix(']').and_then(|s| s.rsplit_once(" [")) {
        Some((t, id)) if id.len() == 11 && !t.trim().is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') => t.trim_end(),
        _ => n,
    }
}

/// Lee los datos de un archivo. Si no trae, los saca de su nombre («Artista - Titulo»).
pub fn leer(p: &Path) -> Cancion {
    use windows::core::{GUID, HSTRING};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT, PROPERTYKEY};
    const MUSICA: u128 = 0x56A3372E_CE9C_11D2_9F0E_006097C686F6;
    let mut c = Cancion { ruta: p.to_string_lossy().to_string(), ..Default::default() };
    unsafe {
        if let Ok(s) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(p.as_os_str()), None, GPS_DEFAULT) {
            let v = |f: u128, pid: u32| s.GetValue(&PROPERTYKEY { fmtid: GUID::from_u128(f), pid }).ok().filter(|v| !v.is_empty());
            let t = |f, pid| v(f, pid).map(|x| x.to_string().trim().to_string()).unwrap_or_default();
            c.titulo = t(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9, 2);
            c.artista = t(MUSICA, 2);
            c.album = t(MUSICA, 4);
            c.de = t(MUSICA, 13);
            c.pista = v(MUSICA, 7).and_then(|x| u32::try_from(&x).ok()).unwrap_or(0);
            c.dura = v(0x64440490_4C8B_11D1_8B70_080036B11A03, 3).and_then(|x| u64::try_from(&x).ok()).unwrap_or(0) as f64 / 1e7;
            // Sin formato de sonido pero con duracion: es un video mudo.
            if es_video(p) && c.dura > 0.0 && v(0x64440490_4C8B_11D1_8B70_080036B11A03, 2).is_none() {
                c.dura = -1.0;
            }
        }
    }
    if c.titulo.is_empty() {
        let n = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let n = sin_codigo(&n).to_string();
        // «03 - Artista - Titulo» o «03. Titulo».
        let sin = n.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ' ', '-', '_']);
        let n = if sin.is_empty() || (!n.contains(" - ") && sin.len() < n.len() && n[..n.len() - sin.len()].trim_end_matches(' ').chars().all(|c| c.is_ascii_digit())) { &n } else { sin };
        match n.split_once(" - ") {
            Some((a, t)) if c.artista.is_empty() => {
                c.artista = a.trim().into();
                c.titulo = t.trim().into();
            }
            _ => c.titulo = n.into(),
        }
    }
    c
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn agrupa_y_busca() {
        let c = |r: &str, t: &str, a: &str, al: &str, p: u32| Cancion { ruta: r.into(), titulo: t.into(), artista: a.into(), album: al.into(), pista: p, ..Default::default() };
        let b = Biblioteca::armar(vec![c("a\\2", "Último", "Björk", "Uno", 2), c("a\\1", "Primero", "Björk", "Uno", 1), c("b\\1", "Canción", "Otra", "Mezcla", 1), c("b\\2", "Ñandú", "Más", "Mezcla", 2), c("c", "Suelta", "", "", 0)], Orden::Titulo, &[]);
        assert_eq!(b.albumes.len(), 2);
        assert_eq!(b.albumes[1].canciones.iter().map(|i| b.canciones[*i].titulo.as_str()).collect::<Vec<_>>(), ["Primero", "Último"]);
        // Otra prueba puede cambiar el idioma a la vez: basta con que no sea el de una sola cancion.
        assert!(!["Otra", "Más"].contains(&b.albumes[0].artista.as_str()));
        assert_eq!(b.artistas.len(), 3);
        assert_eq!(b.buscar("bjork ult").len(), 1);
        assert_eq!(b.buscar("nandu").len(), 1);
        // A gusto: lo que no se ha ordenado va al final, y los albumes no cambian.
        let t = |b: &Biblioteca| b.canciones.iter().map(|c| c.titulo.clone()).collect::<Vec<_>>();
        let m = Biblioteca::armar(b.canciones, Orden::Mio, &["c".into(), "b\\2".into()]);
        assert_eq!(t(&m)[..2], ["Suelta", "Ñandú"]);
        assert_eq!(m.albumes[1].canciones.iter().map(|i| m.canciones[*i].pista).collect::<Vec<_>>(), [1, 2]);
        let mut v = vec![0, 1, 2, 3];
        mover(&mut v, 0, 2);
        assert_eq!(v, [1, 2, 0, 3]);
        mover(&mut v, 3, 0);
        assert_eq!(v, [3, 1, 2, 0]);
    }

    #[test]
    fn lee_un_mp3() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Some(r) = crate::medios::muestra("mp3") else { return eprintln!("saltada: no hay mp3") };
        let c = leer(Path::new(&r));
        assert!(c.dura > 0.5, "{c:?}");
        assert!(!c.titulo.is_empty());
        let x = leer(Path::new("C:\\no\\07 - Los Tres - Déjate Caer.mp3"));
        assert_eq!((x.artista.as_str(), x.titulo.as_str()), ("Los Tres", "Déjate Caer"));
        for (a, t) in [("5 Letras [oKfihIsNg80]", "5 Letras"), ("Down [MUqtcxE78GA]", "Down"), ("03. Tema", "Tema"), ("Tema [en vivo]", "Tema [en vivo]")] {
            assert_eq!(leer(Path::new(&format!("C:\\no\\{a}.mp4"))).titulo, t);
        }
    }

    /// Los videos musicales cuentan; los largos, los mudos y lo que no es musica no.
    #[test]
    fn encuentra_videos_musicales() {
        let d = std::env::temp_dir().join(format!("vantel-musica-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for n in ["a.mp4", "sub/b.webm", "c.txt"] {
            std::fs::write(d.join(n), vec![0u8; 400_000]).unwrap();
        }
        std::fs::write(d.join("chico.mp4"), [0u8; 900]).unwrap();
        let mut v = Vec::new();
        recorrer(&d, &mut v, 0);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(v.len(), 2);
        let c = |dura| es_cancion(&Cancion { ruta: "x.mp4".into(), dura, ..Default::default() });
        assert!(c(200.0) && c(0.0) && !c(5000.0) && !c(-1.0));
    }

    /// Con una carpeta de verdad: VANTEL_CARPETA=… cargo test carpeta_real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn carpeta_real() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let mut v = Vec::new();
        recorrer(Path::new(&std::env::var("VANTEL_CARPETA").unwrap()), &mut v, 0);
        for (p, _) in v {
            let c = leer(&p);
            let (tx, rx) = std::sync::mpsc::channel();
            let r = crate::medios::Reproductor::nuevo(None, move |a| drop(tx.send(format!("{a:?}")))).unwrap();
            let _ = r.abrir(&c.ruta);
            let _ = rx.recv_timeout(std::time::Duration::from_secs(8));
            r.volumen(0.0);
            r.seguir();
            std::thread::sleep(std::time::Duration::from_secs(3));
            println!("avanza hasta {:.1} de {:.0} s, error {:?}", r.pos(), r.dura(), r.error());
            println!("{:?} / {:?} / {:.0} s / se muestra: {} / {:?} / portada {}", c.titulo, c.artista, c.dura, es_cancion(&c), rx.recv_timeout(std::time::Duration::from_secs(8)), crate::imagenes::mini_de_archivo(&c.ruta, 400).is_some());
        }
    }
}

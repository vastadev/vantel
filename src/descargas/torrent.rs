//! Torrents y enlaces magnet, con `librqbit` (Apache-2.0, en Rust).
//!
//! El cliente arranca recien con el primer torrent. No abre puertos ni toca el firewall: solo se
//! conecta hacia afuera. Mientras baja tambien comparte (asi funcionan los torrents), con un tope de
//! subida; al terminar deja de compartir.
//!
//! Se baja a la carpeta «nombre.N.vdescarga» y al terminar lo de adentro toma su lugar. Si se corta,
//! al seguir se revisa lo que ya estaba y solo se pide lo que falta.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions, TorrentStatsState};

use super::motor::{llave, Fallo, Motor, Tarea};
use super::nombres::limpiar;
use crate::i18n::tr;

/// Tope de subida, para no ocupar toda la conexion.
const SUBIDA: u32 = 1024 * 1024;

pub enum Fuente {
    Magnet(String),
    Archivo(Vec<u8>),
}

pub fn es_magnet(s: &str) -> bool {
    let b = s.trim().to_lowercase();
    b.starts_with("magnet:?") && b.contains("xt=urn:btih:")
}

/// El nombre que trae el magnet («dn=»).
pub fn nombre_de_magnet(s: &str) -> Option<String> {
    let n = s.split(['?', '&']).find_map(|p| p.strip_prefix("dn="))?;
    Some(limpiar(&super::nombres::decodificar(&n.replace('+', " "))))
}

type Cliente = (tokio::runtime::Handle, Arc<Session>);

fn cliente() -> Result<Cliente, Fallo> {
    static C: Mutex<Option<(tokio::runtime::Runtime, Arc<Session>)>> = Mutex::new(None);
    let mut c = llave(&C);
    if c.is_none() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).max_blocking_threads(8).thread_name("torrent").enable_all().build()?;
        let mut o = SessionOptions { listen: None, persistence: None, disable_local_service_discovery: true, client_name_and_version: Some("Vantel 2".into()), ..Default::default() };
        o.ratelimits.upload_bps = NonZeroU32::new(SUBIDA);
        if let Some(d) = &mut o.dht {
            d.persistence = None;
        }
        let s = rt.block_on(Session::new_with_opts(std::env::temp_dir(), o)).map_err(explicar)?;
        *c = Some((rt, s));
    }
    c.as_ref().map(|(r, s)| (r.handle().clone(), s.clone())).ok_or(Fallo::Error(String::new()))
}

fn explicar(e: impl std::fmt::Display) -> Fallo {
    Fallo::Error(crate::i18n::fmt("No se pudo con el torrent: {}", &[&e]))
}

/// El .torrent se guarda mientras dura la bajada: con un magnet, buscarlo de nuevo puede tardar.
fn copia(url: &str) -> PathBuf {
    // Por el contenido del enlace y no por el numero de tarea: dos torrents nunca se confunden.
    let huella = match url.split("urn:btih:").nth(1).and_then(|h| h.split('&').next()) {
        Some(h) => h.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect::<String>().to_lowercase(),
        None => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            url.hash(&mut h);
            format!("{:016x}", h.finish())
        }
    };
    crate::config::carpeta().join("torrents").join(format!("{huella}.torrent"))
}
pub fn olvidar(url: &str) {
    let _ = std::fs::remove_file(copia(url));
}

/// Espera `f`, atento a si hay que parar o si tarda demasiado.
async fn con_paciencia<T>(t: &Tarea, max: Option<Duration>, f: impl std::future::Future<Output = T>) -> Result<T, Fallo> {
    tokio::pin!(f);
    let t0 = Instant::now();
    loop {
        if let Ok(r) = tokio::time::timeout(Duration::from_millis(200), &mut f).await {
            return Ok(r);
        }
        if t.parada() {
            return Err(Fallo::Parada);
        }
        if max.is_some_and(|m| t0.elapsed() > m) {
            return Err(Fallo::Error(tr("No se encontró a nadie que comparta este torrent. Prueba más tarde.").into()));
        }
    }
}

pub fn bajar(m: &Arc<Motor>, t: &Arc<Tarea>, de: Fuente) -> Result<(), Fallo> {
    let (rt, ses) = cliente()?;
    rt.block_on(correr(m, t, &ses, de))
}

async fn correr(m: &Arc<Motor>, t: &Arc<Tarea>, ses: &Arc<Session>, de: Fuente) -> Result<(), Fallo> {
    let d = t.datos();
    ses.ratelimits.set_download_bps(NonZeroU32::new((m.opciones().limite_kb * 1024).min(u32::MAX as u64) as u32));
    let bytes = match de {
        Fuente::Archivo(b) => b,
        Fuente::Magnet(u) => match std::fs::read(copia(&d.url)) {
            Ok(b) => b,
            Err(_) => {
                let o = AddTorrentOptions { list_only: true, ..Default::default() };
                match con_paciencia(t, Some(Duration::from_secs(180)), ses.add_torrent(AddTorrent::from_url(u), Some(o))).await?.map_err(explicar)? {
                    AddTorrentResponse::ListOnly(l) => l.torrent_bytes.to_vec(),
                    _ => return Err(Fallo::Error(tr("Ese torrent ya se está bajando.").into())),
                }
            }
        },
    };
    let o = AddTorrentOptions { list_only: true, ..Default::default() };
    let l = match ses.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(o)).await.map_err(explicar)? {
        AddTorrentResponse::ListOnly(l) => l,
        _ => return Err(Fallo::Error(tr("Ese torrent ya se está bajando.").into())),
    };
    let c = copia(&d.url);
    let _ = std::fs::create_dir_all(c.parent().unwrap_or(Path::new("")));
    let _ = std::fs::write(c, &bytes);
    let archivos: Vec<(String, u64)> = l.info.iter_file_details().map(|f| (f.filename.to_vec().join("/"), f.len)).collect();
    // Los indices vienen de una lista guardada: si no calzan, se vuelve a preguntar.
    let elegidos = d.elegidos.clone().filter(|v| !v.is_empty() && v.iter().all(|i| *i < archivos.len()));
    let total: u64 = archivos.iter().enumerate().filter(|(i, _)| elegidos.as_ref().is_none_or(|v| v.contains(i))).map(|x| x.1 .1).sum();
    let nombre = l.info.name().map(|n| limpiar(&n)).unwrap_or_else(|| d.nombre.clone());
    let parcial = {
        let mut g = llave(&t.d);
        if !g.nombre_fijo && g.bajado == 0 && !g.parcial().exists() {
            g.nombre = nombre;
        }
        g.total = total;
        g.torrent = true;
        if elegidos.is_none() && m.opciones().preguntar {
            g.elementos = archivos.iter().map(|(n, t)| super::sitios::Elemento { nombre: n.clone(), tam: *t, ..Default::default() }).collect();
            return Err(Fallo::Elegir);
        }
        g.parcial()
    };
    if let Some(libre) = espacio(&d.carpeta) {
        let hay = t.datos().bajado;
        if total.saturating_sub(hay) > libre {
            return Err(Fallo::Error(tr("No queda espacio en el disco.").into()));
        }
    }
    let o = AddTorrentOptions { overwrite: true, output_folder: Some(parcial.to_string_lossy().to_string()), only_files: elegidos.clone(), ..Default::default() };
    let (id, h) = match ses.add_torrent(AddTorrent::from_bytes(bytes), Some(o)).await.map_err(explicar)? {
        AddTorrentResponse::Added(id, h) => (id, h),
        _ => return Err(Fallo::Error(tr("Ese torrent ya se está bajando.").into())),
    };
    let mut antes = 0;
    let r = loop {
        tokio::time::sleep(Duration::from_millis(400)).await;
        let s = h.stats();
        if let Some(e) = s.error {
            break Err(explicar(e));
        }
        // Al partir se revisa lo que ya habia: eso no cuenta como velocidad.
        if !matches!(s.state, TorrentStatsState::Initializing { .. }) {
            llave(&t.d).bajado = s.progress_bytes;
        }
        if let Some(v) = &s.live {
            t.contador.fetch_add(v.snapshot.fetched_bytes.saturating_sub(antes), Relaxed);
            antes = v.snapshot.fetched_bytes;
            t.conexiones.store(v.snapshot.peer_stats.live as u64, Relaxed);
        }
        m.sucio.store(true, Relaxed);
        if s.finished {
            break Ok(());
        }
        if t.parada() {
            break Err(Fallo::Parada);
        }
    };
    let _ = ses.delete(TorrentIdOrHash::Id(id), false).await;
    drop(h);
    r?;
    let quedo = std::fs::read(copia(&d.url)).ok();
    // Los que no se eligieron pueden haber quedado a medias: comparten pedazos con los vecinos.
    if let Some(v) = &elegidos {
        for (_, (n, _)) in archivos.iter().enumerate().filter(|(i, _)| !v.contains(i)) {
            let p = parcial.join(n.replace('/', "\\"));
            for k in 0..10 {
                if std::fs::remove_file(&p).is_ok() || !p.exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100 * k)).await;
            }
            // Las carpetas que quedaron vacias (las que no, Windows no las borra).
            for a in p.ancestors().skip(1).take_while(|a| *a != parcial) {
                if std::fs::remove_dir(a).is_err() {
                    break;
                }
            }
        }
    }
    colocar(t)?;
    // Entero y a pedido: se sigue compartiendo desde donde quedo.
    if let (true, None, Some(b)) = (m.opciones().compartir, &elegidos, quedo) {
        let d = t.datos();
        // Los archivos sueltos van directo en la carpeta; los demas, en la suya.
        let suelto = d.destino().is_file();
        let mismo = archivos.len() == 1 && archivos[0].0 == d.nombre || !suelto;
        if mismo {
            let o = AddTorrentOptions { overwrite: true, output_folder: Some(if suelto { d.carpeta.clone() } else { d.destino() }.to_string_lossy().to_string()), ..Default::default() };
            if let Ok(AddTorrentResponse::Added(id, _)) = ses.add_torrent(AddTorrent::from_bytes(b), Some(o)).await.map_err(explicar) {
                llave(&COMPARTIDOS).push((d.id, id));
            }
        }
    }
    Ok(())
}

/// (descarga, numero en la sesion) de lo que se sigue compartiendo.
static COMPARTIDOS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

pub fn se_comparte(id: u64) -> bool {
    llave(&COMPARTIDOS).iter().any(|c| c.0 == id)
}

/// Deja de compartirlo; el archivo queda.
pub fn dejar_de_compartir(id: u64) {
    let Some(n) = ({
        let mut c = llave(&COMPARTIDOS);
        c.iter().position(|c| c.0 == id).map(|i| c.remove(i).1)
    }) else {
        return;
    };
    if let Ok((rt, ses)) = cliente() {
        rt.spawn(async move {
            let _ = ses.delete(TorrentIdOrHash::Id(n), false).await;
        });
    }
}

fn espacio(d: &Path) -> Option<u64> {
    let mut n = 0;
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&windows::core::HSTRING::from(d.as_os_str()), Some(&mut n), None, None) }.ok()?;
    Some(n)
}

/// Lleva lo bajado a su lugar: un archivo suelto, o la carpeta entera.
fn colocar(t: &Arc<Tarea>) -> Result<(), Fallo> {
    let d = t.datos();
    let parcial = d.parcial();
    marcar(&parcial, 0);
    let dentro: Vec<PathBuf> = std::fs::read_dir(&parcial)?.flatten().map(|e| e.path()).collect();
    let suelto = match &dentro[..] {
        [uno] if uno.is_file() => Some(uno.clone()),
        _ => None,
    };
    // Un archivo solo conserva su nombre; el del torrent es el de la carpeta.
    let nombre = suelto.as_ref().and_then(|s| s.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| d.nombre.clone());
    let destino = super::motor::libre(&d.carpeta, &nombre);
    super::motor::mudar(suelto.as_ref().unwrap_or(&parcial), &destino)?;
    if suelto.is_some() {
        let _ = std::fs::remove_dir(&parcial);
    }
    olvidar(&d.url);
    let mut g = llave(&t.d);
    g.nombre = destino.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    g.bajado = g.total;
    g.elegidos = None;
    Ok(())
}

/// Avisa a Windows que estos archivos vienen de internet, para que los revise al abrirlos.
fn marcar(d: &Path, nivel: u32) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() && nivel < 20 {
            marcar(&p, nivel + 1);
        } else if p.is_file() {
            let mut z = p.into_os_string();
            z.push(":Zone.Identifier");
            let _ = std::fs::write(PathBuf::from(z), "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
    }
}

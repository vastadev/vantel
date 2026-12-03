//! Lo que se esta reproduciendo en cualquier app (controles multimedia de Windows).

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::Interface;
use windows::Foundation::IAsyncOperation;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;

#[derive(Clone, Default)]
pub struct Media {
    pub titulo: String,
    pub artista: String,
    pub app: String,
    pub reproduciendo: bool,
    pub posicion: f64,
    pub duracion: f64,
    /// Clave de la cancion y bytes de la caratula (si la app entrega una).
    pub portada: Option<(String, Arc<Vec<u8>>)>,
}

pub enum Orden {
    PlayPausa,
    Siguiente,
    Anterior,
    Ir(f64),
}

pub struct Multimedia {
    pub estado: Arc<Mutex<Option<Media>>>,
    tx: Sender<Orden>,
}

fn nombre_app(aumid: &str) -> String {
    let base = aumid.rsplit(['!', '\\']).next().unwrap_or(aumid);
    let base = base.trim_end_matches(".exe").trim_end_matches(".EXE");
    let base = base.split('.').find(|p| !p.is_empty() && p.len() > 3 && !p.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(base);
    let mut c = base.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn leer_portada(p: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    let s = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let tam = s.Size().ok()? as u32;
    if tam == 0 || tam > 8_000_000 {
        return None;
    }
    let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    let op: IAsyncOperation<u32> = r.LoadAsync(tam).ok()?.cast().ok()?;
    let n = op.get().ok()?;
    let mut buf = vec![0u8; n as usize];
    r.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn ciclo(estado: Arc<Mutex<Option<Media>>>, rx: Receiver<Orden>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mut gestor: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut ultima_clave = String::new();
    let mut portada: Option<Arc<Vec<u8>>> = None;
    loop {
        if gestor.is_none() {
            gestor = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.get()).ok();
        }
        let sesion = gestor.as_ref().and_then(|g| g.GetCurrentSession().ok());
        while let Ok(o) = rx.try_recv() {
            if let Some(s) = &sesion {
                let _ = match o {
                    Orden::PlayPausa => s.TryTogglePlayPauseAsync().and_then(|a| a.get()),
                    Orden::Siguiente => s.TrySkipNextAsync().and_then(|a| a.get()),
                    Orden::Anterior => s.TrySkipPreviousAsync().and_then(|a| a.get()),
                    Orden::Ir(seg) => s.TryChangePlaybackPositionAsync((seg * 10_000_000.0) as i64).and_then(|a| a.get()),
                };
            }
        }
        let nuevo = sesion.as_ref().and_then(|s| {
            let p = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let titulo = p.Title().ok()?.to_string();
            if titulo.is_empty() {
                return None;
            }
            let artista = p.Artist().map(|a| a.to_string()).unwrap_or_default();
            let clave = format!("{titulo}|{artista}");
            if clave != ultima_clave {
                portada = leer_portada(&p).map(Arc::new);
                ultima_clave = clave.clone();
            }
            let reproduciendo = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|e| e == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false);
            let (posicion, duracion) = s
                .GetTimelineProperties()
                .map(|t| (t.Position().map(|x| x.Duration as f64 / 1e7).unwrap_or(0.0), t.EndTime().map(|x| x.Duration as f64 / 1e7).unwrap_or(0.0)))
                .unwrap_or((0.0, 0.0));
            Some(Media {
                titulo,
                artista,
                app: s.SourceAppUserModelId().map(|a| nombre_app(&a.to_string())).unwrap_or_default(),
                reproduciendo,
                posicion,
                duracion,
                portada: portada.clone().map(|b| (clave, b)),
            })
        });
        *estado.lock().unwrap_or_else(|e| e.into_inner()) = nuevo;
        std::thread::sleep(Duration::from_millis(800));
    }
}

impl Multimedia {
    pub fn new() -> Self {
        let estado = Arc::new(Mutex::new(None));
        let (tx, rx) = channel();
        let e = estado.clone();
        std::thread::spawn(move || ciclo(e, rx));
        Self { estado, tx }
    }

    pub fn leer(&self) -> Option<Media> {
        self.estado.lock().ok().and_then(|g| g.clone())
    }

    pub fn orden(&self, o: Orden) {
        let _ = self.tx.send(o);
    }
}

pub fn tiempo(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

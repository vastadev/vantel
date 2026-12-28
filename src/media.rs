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
    /// Parece musica (o un video largo de verdad) y no un clip de una red social.
    pub musica: bool,
    pub posicion: f64,
    pub duracion: f64,
    /// Clave de la cancion y bytes de la caratula (si la app entrega una).
    pub portada: Option<(String, Arc<Vec<u8>>)>,
    /// Cuando se leyo `posicion` (para seguir avanzandola mientras suena).
    pub leido: Option<std::time::Instant>,
}

impl Media {
    /// Posicion real ahora: los navegadores (YouTube) solo avisan la posicion al pausar o saltar,
    /// asi que mientras suena se le suma el tiempo que paso desde la ultima lectura.
    pub fn posicion_ahora(&self) -> f64 {
        let extra = if self.reproduciendo { self.leido.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0) } else { 0.0 };
        let p = self.posicion + extra;
        if self.duracion > 0.0 { p.clamp(0.0, self.duracion) } else { p.max(0.0) }
    }
}

/// Segundos que pasaron desde un DateTime de WinRT (centenas de ns desde 1601).
fn desde_winrt(t: i64) -> Option<f64> {
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
    let unix = t as f64 / 1e7 - 11_644_473_600.0;
    let s = ahora - unix;
    (t > 0 && (0.0..86_400.0).contains(&s)).then_some(s)
}

const NAVEGADORES: &[&str] = &["chrome", "edge", "firefox", "brave", "opera", "vivaldi", "chromium", "308046b0af4a39cb", "arc", "zen"];
const REDES: &[&str] = &["instagram", "tiktok", "facebook", "twitter", "x.com", "reddit", "threads", "whatsapp", "telegram", "snapchat", "pinterest", "linkedin", "9gag", "discord", "bluesky", "bsky", "tumblr", "messenger", "/ x"];

/// Si lo que suena es para el notch. De una app de musica o de video, siempre. De un navegador hay
/// que adivinar: las paginas de musica dicen el artista; un clip suelto trae la direccion del sitio
/// o nada. `ventana` es el titulo de la ventana del navegador cuando empezo a sonar.
fn es_musica(app: &str, titulo: &str, artista: &str, dura: f64, ventana: &str) -> bool {
    let app = app.to_lowercase();
    if REDES.iter().any(|r| app.contains(r)) {
        return false;
    }
    if !NAVEGADORES.iter().any(|n| app.contains(n)) {
        return true;
    }
    let (t, a, v) = (titulo.to_lowercase(), artista.to_lowercase(), ventana.to_lowercase());
    if REDES.iter().any(|r| t.contains(r) || a.contains(r) || v.contains(r)) {
        return false;
    }
    // En YouTube, lo largo es casi siempre un programa, una clase o un partido: solo cuenta si dice que es
    // musica. (Si la ventana no se alcanzo a ver, se juzga igual.)
    const MUSICAL: [&str; 21] = ["music", "músic", "musica", "mix", "playlist", "album", "álbum", "concert", "concierto", "live at", "en vivo", "set ", "dj ", "lofi", "lo-fi", "session", "sesión", "beats", "ost", "karaoke", "instrumental"];
    if dura > 720.0 && (v.is_empty() || v.contains("youtube")) && !v.contains("youtube music") && !a.ends_with("- topic") && !MUSICAL.iter().any(|m| t.contains(m) || a.contains(m)) {
        return false;
    }
    // Sin artista, el navegador pone el sitio («www.sitio.com»).
    let es_sitio = !a.contains(' ') && a.contains('.') && a.rsplit('.').next().is_some_and(|f| (2..=6).contains(&f.len()));
    !a.trim().is_empty() && !es_sitio && !(dura > 0.0 && dura < 60.0)
}

/// El titulo de la ventana que tiene la persona delante.
fn ventana_activa() -> String {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    let mut b = [0u16; 300];
    let n = unsafe { GetWindowTextW(GetForegroundWindow(), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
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
    // Las apps de Vantel, con su nombre en el idioma activo (su id empieza con el del editor).
    match aumid {
        "Capataz.Vantel.Musica" => return crate::i18n::tr("Vantel Música").into(),
        "Capataz.Vantel.Video" => return crate::i18n::tr("Vantel Video").into(),
        _ => {}
    }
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

fn suena(s: &GlobalSystemMediaTransportControlsSession) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|e| e == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// Otra app que este tocando musica ahora.
fn otra_musica(g: &GlobalSystemMediaTransportControlsSessionManager) -> Option<GlobalSystemMediaTransportControlsSession> {
    g.GetSessions().ok()?.into_iter().filter(suena).find(|s| {
        let Some(p) = s.TryGetMediaPropertiesAsync().ok().and_then(|a| a.get().ok()) else { return false };
        let t = |x: windows::core::Result<windows::core::HSTRING>| x.map(|x| x.to_string()).unwrap_or_default();
        let d = s.GetTimelineProperties().and_then(|t| t.EndTime()).map(|x| x.Duration as f64 / 1e7).unwrap_or(0.0);
        es_musica(&t(s.SourceAppUserModelId()), &t(p.Title()), &t(p.Artist()), d, "")
    })
}

fn ciclo(estado: Arc<Mutex<Option<Media>>>, rx: Receiver<Orden>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mut gestor: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut ultima_clave = String::new();
    let mut portada: Option<Arc<Vec<u8>>> = None;
    // Vueltas que quedan para volver a pedir la caratula: muchas apps la entregan despues del titulo.
    let mut intentos = 0u8;
    // Ventana que estaba delante cuando aparecio lo que suena.
    let mut ventana = String::new();
    // Si lo actual es un clip de una red y hay musica sonando en otra app, manda la musica.
    let mut otra: Option<GlobalSystemMediaTransportControlsSession> = None;
    loop {
        if gestor.is_none() {
            gestor = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.get()).ok();
        }
        let actual = gestor.as_ref().and_then(|g| g.GetCurrentSession().ok());
        let sesion = otra.take().filter(suena).or(actual);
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
                portada = None;
                intentos = 12;
                ventana = ventana_activa();
                ultima_clave = clave.clone();
            }
            if portada.is_none() && intentos > 0 {
                intentos -= 1;
                portada = leer_portada(&p).map(Arc::new);
            }
            let reproduciendo = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|e| e == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false);
            let (posicion, duracion) = s
                .GetTimelineProperties()
                .map(|t| {
                    let mut p = t.Position().map(|x| x.Duration as f64 / 1e7).unwrap_or(0.0);
                    // La posicion es la de la ultima vez que la app aviso: se adelanta lo que paso desde entonces.
                    if reproduciendo {
                        if let Some(s) = t.LastUpdatedTime().ok().and_then(|u| desde_winrt(u.UniversalTime)) {
                            p += s;
                        }
                    }
                    (p, t.EndTime().map(|x| x.Duration as f64 / 1e7).unwrap_or(0.0))
                })
                .unwrap_or((0.0, 0.0));
            let id = s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default();
            Some(Media {
                musica: es_musica(&id, &titulo, &artista, duracion, &ventana),
                titulo,
                artista,
                app: nombre_app(&id),
                reproduciendo,
                posicion,
                duracion,
                portada: portada.clone().map(|b| (clave, b)),
                leido: Some(std::time::Instant::now()),
            })
        });
        match (&nuevo, &sesion) {
            (Some(n), Some(s)) if n.musica => otra = Some(s.clone()),
            _ => otra = gestor.as_ref().and_then(otra_musica),
        }
        *estado.lock().unwrap_or_else(|e| e.into_inner()) = nuevo;
        // Espera la proxima vuelta, pero una orden (play, siguiente…) despierta al tiro: antes
        // esperaba hasta 0,8 s en hacerla y otro tanto en mostrar el cambio.
        match rx.recv_timeout(Duration::from_millis(800)) {
            Ok(o) => {
                if let Some(s) = otra.clone().or_else(|| gestor.as_ref().and_then(|g| g.GetCurrentSession().ok())) {
                    let _ = match o {
                        Orden::PlayPausa => s.TryTogglePlayPauseAsync().and_then(|a| a.get()),
                        Orden::Siguiente => s.TrySkipNextAsync().and_then(|a| a.get()),
                        Orden::Anterior => s.TrySkipPreviousAsync().and_then(|a| a.get()),
                        Orden::Ir(seg) => s.TryChangePlaybackPositionAsync((seg * 10_000_000.0) as i64).and_then(|a| a.get()),
                    };
                }
                // La app tarda un poco en reflejar el cambio.
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            Err(_) => {}
        }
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

#[cfg(test)]
mod pruebas {
    use super::{es_musica, nombre_app};

    #[test]
    fn nombres_de_las_apps() {
        assert!(!nombre_app("Capataz.Vantel.Musica").contains("Capataz"));
        assert!(nombre_app("Capataz.Vantel.Video").contains("Video"));
        assert_eq!(nombre_app("Spotify.exe"), "Spotify");
    }

    /// Con algo sonando en el equipo, lo que recibe el notch:
    /// cargo test --release suena_en_vivo -- --ignored --nocapture
    #[test]
    #[ignore]
    fn suena_en_vivo() {
        let m = super::Multimedia::new();
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Some(x) = m.leer() {
                println!("{} | {} | caratula: {:?} bytes", x.titulo, x.app, x.portada.as_ref().map(|p| p.1.len()));
            }
        }
    }

    #[test]
    fn distingue_musica_de_clips() {
        assert!(es_musica("Spotify.exe", "Tema", "Banda", 200.0, ""));
        assert!(es_musica("Capataz.Vantel.Musica", "Radio", "", 0.0, "Instagram"));
        assert!(es_musica("Chrome", "Zun Da Da", "Zion", 304.0, "Zun Da Da - YouTube - Google Chrome"));
        // Largo, pero de musica.
        assert!(es_musica("Chrome", "Lofi hip hop mix", "Chill", 7200.0, "Lofi hip hop mix - YouTube - Google Chrome"));
        assert!(es_musica("Chrome", "Zun Da Da", "Zion", 304.0, ""));
        for (t, a, d, v) in [
            ("Cómo funciona un motor", "Canal de ciencia", 1860.0, "Cómo funciona un motor - YouTube - Google Chrome"),
            ("Entrevista completa", "Noticias", 3600.0, ""),
            ("Reel de alguien", "www.instagram.com", 30.0, ""),
            ("Instagram", "", 0.0, ""),
            ("Un video", "usuario", 25.0, ""),
            ("Un video", "usuario", 90.0, "(3) Facebook - Google Chrome"),
            ("Un video", "usuario", 90.0, "Inicio / X - Google Chrome"),
            ("video.mp4", "sitio.com", 300.0, ""),
            ("Algo", "", 300.0, ""),
        ] {
            assert!(!es_musica("Chrome", t, a, d, v), "{t} {a}");
        }
    }
}

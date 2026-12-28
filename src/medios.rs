//! Reproduccion comun de Vantel Video y Vantel Musica: el motor multimedia de Windows (Media
//! Foundation) y los controles del sistema (teclas multimedia, pantalla de bloqueo y notch).
//!
//! Se usa el motor de Windows y no uno propio: no agrega peso, decodifica con la tarjeta grafica y
//! abre MP4, MKV, WebM, AVI, MOV, MP3, FLAC, AAC, Opus y mas. Algunos formatos (HEVC, AV1) dependen
//! de la extension gratuita de la Microsoft Store.

use std::sync::{Arc, Mutex, OnceLock};

use windows::core::{implement, Interface, Result, BSTR, GUID, HSTRING};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton as Boton, SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

/// Lo que avisa el motor mientras trabaja (llega desde otro hilo).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aviso {
    /// Ya se sabe cuanto dura y que trae.
    Listo,
    Termino,
    Error,
    /// Empezo, se detuvo, busco una posicion, cambio el volumen…
    Cambio,
}

#[implement(IMFMediaEngineNotify)]
struct Oyente(Box<dyn Fn(Aviso) + Send + Sync>);

impl IMFMediaEngineNotify_Impl for Oyente_Impl {
    fn EventNotify(&self, evento: u32, _p1: usize, _p2: u32) -> Result<()> {
        let a = match MF_MEDIA_ENGINE_EVENT(evento as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Aviso::Listo,
            MF_MEDIA_ENGINE_EVENT_ENDED => Aviso::Termino,
            MF_MEDIA_ENGINE_EVENT_ERROR => Aviso::Error,
            MF_MEDIA_ENGINE_EVENT_PLAYING | MF_MEDIA_ENGINE_EVENT_PAUSE | MF_MEDIA_ENGINE_EVENT_SEEKED | MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY | MF_MEDIA_ENGINE_EVENT_FRAMESTEPCOMPLETED | MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE | MF_MEDIA_ENGINE_EVENT_WAITING => Aviso::Cambio,
            _ => return Ok(()),
        };
        (self.0)(a);
        Ok(())
    }
}

fn iniciar_mf() -> Result<()> {
    // Se inicia una vez y queda hasta cerrar el proceso.
    static R: OnceLock<bool> = OnceLock::new();
    let ok = *R.get_or_init(|| unsafe { MFStartup(0x0002_0070, MFSTARTUP_FULL).is_ok() });
    if ok { Ok(()) } else { Err(E_FAIL.into()) }
}

pub struct Reproductor {
    pub m: IMFMediaEngineEx,
}

impl Reproductor {
    /// Con `d3d`, los cuadros quedan en la tarjeta grafica; sin el, solo sonido.
    pub fn nuevo(d3d: Option<&ID3D11Device>, avisar: impl Fn(Aviso) + Send + Sync + 'static) -> Result<Reproductor> {
        iniciar_mf()?;
        unsafe {
            let mut attr: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attr, 4)?;
            let attr = attr.ok_or(windows::core::Error::from(E_FAIL))?;
            let oyente: IMFMediaEngineNotify = Oyente(Box::new(avisar)).into();
            attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &oyente)?;
            if let Some(d) = d3d {
                let mut token = 0u32;
                let mut man: Option<IMFDXGIDeviceManager> = None;
                MFCreateDXGIDeviceManager(&mut token, &mut man)?;
                let man = man.ok_or(windows::core::Error::from(E_FAIL))?;
                man.ResetDevice(d, token)?;
                attr.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &man)?;
                attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            }
            let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let m = f.CreateInstance(if d3d.is_some() { 0 } else { MF_MEDIA_ENGINE_AUDIOONLY.0 as u32 }, &attr)?;
            let m: IMFMediaEngineEx = m.cast()?;
            crate::ecualizador::conectar(&m);
            Ok(Reproductor { m })
        }
    }

    /// Abre un archivo o una direccion de internet y empieza.
    pub fn abrir(&self, que: &str) -> Result<()> {
        unsafe {
            self.m.SetSource(&BSTR::from(que))?;
            self.m.Play()
        }
    }
    /// Lo abre dejando fuera las pistas Dolby y DTS, que Windows ya no sabe leer y hacen fallar el archivo
    /// entero. None si no trae ninguna.
    pub fn abrir_sin_dolby(&self, ruta: &std::path::Path) -> Option<Result<()>> {
        let s = crate::medios_mkv::sin_dolby(ruta)?;
        Some(unsafe { self.m.SetSourceFromByteStream(&s, &BSTR::from(&*ruta.to_string_lossy())).and_then(|_| self.m.Play()) })
    }
    /// Abre sin empezar: suena al pedir `seguir`.
    pub fn preparar(&self, que: &str) -> Result<()> {
        unsafe {
            self.m.SetAutoPlay(false)?;
            self.m.SetSource(&BSTR::from(que))
        }
    }
    pub fn seguir(&self) {
        unsafe {
            let _ = self.m.Play();
        }
    }
    pub fn pausar(&self) {
        unsafe {
            let _ = self.m.Pause();
        }
    }
    pub fn pausado(&self) -> bool {
        unsafe { self.m.IsPaused().as_bool() || self.m.IsEnded().as_bool() }
    }
    /// Llego al final (y no esta en bucle).
    pub fn terminado(&self) -> bool {
        unsafe { self.m.IsEnded().as_bool() }
    }
    pub fn pos(&self) -> f64 {
        unsafe { self.m.GetCurrentTime() }
    }
    /// 0 si no se sabe (o es una radio en vivo).
    pub fn dura(&self) -> f64 {
        let d = unsafe { self.m.GetDuration() };
        if d.is_finite() { d } else { 0.0 }
    }
    pub fn ir(&self, s: f64) {
        let d = self.dura();
        let s = if d > 0.0 { s.clamp(0.0, (d - 0.05).max(0.0)) } else { s.max(0.0) };
        unsafe {
            let _ = self.m.SetCurrentTime(s);
        }
    }
    /// 0 a 1. Se aplica una curva para que el cambio se oiga parejo en todo el recorrido.
    pub fn volumen(&self, v: f32) {
        unsafe {
            let _ = self.m.SetVolume((v.clamp(0.0, 1.0) as f64).powi(2));
        }
    }
    pub fn velocidad(&self, v: f64) {
        unsafe {
            let _ = self.m.SetDefaultPlaybackRate(v);
            let _ = self.m.SetPlaybackRate(v);
        }
    }

    /// Por que no se pudo abrir, en palabras.
    pub fn error(&self) -> Option<String> {
        let tr = crate::i18n::tr;
        let e = unsafe { self.m.GetError() }.ok()?;
        Some(match MF_MEDIA_ENGINE_ERR(unsafe { e.GetErrorCode() } as i32) {
            MF_MEDIA_ENGINE_ERR_NETWORK => tr("Se cortó la conexión.").into(),
            MF_MEDIA_ENGINE_ERR_ENCRYPTED => tr("Está protegido contra copia y no se puede reproducir.").into(),
            MF_MEDIA_ENGINE_ERR_DECODE => tr("El archivo está dañado o usa un formato que Windows no sabe leer.").into(),
            _ => tr("Windows no puede abrir este formato. Si es HEVC o AV1, falta su extensión de la Microsoft Store.").into(),
        })
    }

    /// Pistas de sonido: (numero de flujo, idioma, si esta elegida).
    pub fn pistas(&self) -> Vec<(u32, String, bool)> {
        let mut v = Vec::new();
        unsafe {
            for i in 0..self.m.GetNumberOfStreams().unwrap_or(0) {
                let Ok(t) = self.m.GetStreamAttribute(i, &MF_MT_MAJOR_TYPE) else { continue };
                if guid_de(&t) != Some(MFMediaType_Audio) {
                    continue;
                }
                let idioma = self.m.GetStreamAttribute(i, &MF_SD_LANGUAGE).map(|p| p.to_string()).unwrap_or_default();
                v.push((i, idioma, self.m.GetStreamSelection(i).map(|b| b.as_bool()).unwrap_or(false)));
            }
        }
        v
    }
    pub fn elegir_pista(&self, cual: u32) {
        unsafe {
            for (i, ..) in self.pistas() {
                let _ = self.m.SetStreamSelection(i, i == cual);
            }
            let _ = self.m.ApplyStreamSelections();
        }
    }
}

impl Drop for Reproductor {
    fn drop(&mut self) {
        unsafe {
            let _ = self.m.Shutdown();
        }
    }
}

/// El GUID que viene dentro de un PROPVARIANT (VT_CLSID = 72).
fn guid_de(p: &windows::core::PROPVARIANT) -> Option<GUID> {
    let r = p.as_raw();
    unsafe {
        if r.Anonymous.Anonymous.vt != 72 {
            return None;
        }
        let g = r.Anonymous.Anonymous.Anonymous.puuid as *const GUID;
        g.as_ref().copied()
    }
}

// ---------------------------------------------------------------------------------------------
// Controles del sistema
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Orden {
    Seguir,
    Pausar,
    Siguiente,
    Anterior,
    Detener,
}

/// Lo que Windows muestra de esta app: titulo, artista, portada y posicion.
pub struct Sistema {
    c: SystemMediaTransportControls,
    _t: EventRegistrationToken,
}

impl Sistema {
    pub fn nuevo(hwnd: HWND, orden: impl Fn(Orden) + Send + Sync + 'static) -> Result<Sistema> {
        unsafe {
            let i: ISystemMediaTransportControlsInterop = windows::core::factory::<SystemMediaTransportControls, _>()?;
            let c: SystemMediaTransportControls = i.GetForWindow(hwnd)?;
            c.SetIsEnabled(true)?;
            c.SetIsPlayEnabled(true)?;
            c.SetIsPauseEnabled(true)?;
            c.SetIsNextEnabled(true)?;
            c.SetIsPreviousEnabled(true)?;
            let t = c.ButtonPressed(&TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, a| {
                if let Some(a) = a {
                    let o = match a.Button()? {
                        Boton::Play => Orden::Seguir,
                        Boton::Pause => Orden::Pausar,
                        Boton::Next => Orden::Siguiente,
                        Boton::Previous => Orden::Anterior,
                        Boton::Stop => Orden::Detener,
                        _ => return Ok(()),
                    };
                    orden(o);
                }
                Ok(())
            }))?;
            Ok(Sistema { c, _t: t })
        }
    }

    pub fn estado(&self, suena: bool) {
        let _ = self.c.SetPlaybackStatus(if suena { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused });
    }

    pub fn que_suena(&self, video: bool, titulo: &str, artista: &str, album: &str, portada: Option<&[u8]>) {
        let hacer = || -> Result<()> {
            let d = self.c.DisplayUpdater()?;
            d.ClearAll()?;
            if video {
                d.SetType(MediaPlaybackType::Video)?;
                d.VideoProperties()?.SetTitle(&HSTRING::from(titulo))?;
            } else {
                d.SetType(MediaPlaybackType::Music)?;
                let m = d.MusicProperties()?;
                m.SetTitle(&HSTRING::from(titulo))?;
                m.SetArtist(&HSTRING::from(artista))?;
                m.SetAlbumTitle(&HSTRING::from(album))?;
            }
            if let Some(p) = portada {
                use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
                let s = InMemoryRandomAccessStream::new()?;
                let w = DataWriter::CreateDataWriter(&s)?;
                w.WriteBytes(p)?;
                w.StoreAsync()?.get()?;
                w.DetachStream()?;
                s.Seek(0)?;
                d.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&s)?)?;
            }
            d.Update()
        };
        let _ = hacer();
    }

    pub fn tiempo(&self, pos: f64, dura: f64) {
        let t = |s: f64| windows::Foundation::TimeSpan { Duration: (s.max(0.0) * 1e7) as i64 };
        let hacer = || -> Result<()> {
            let p = SystemMediaTransportControlsTimelineProperties::new()?;
            p.SetStartTime(t(0.0))?;
            p.SetMinSeekTime(t(0.0))?;
            p.SetEndTime(t(dura))?;
            p.SetMaxSeekTime(t(dura))?;
            p.SetPosition(t(pos))?;
            self.c.UpdateTimelineProperties(&p)
        };
        let _ = hacer();
    }
}

/// Buzon para avisos que llegan desde otros hilos.
pub type Buzon<T> = Arc<Mutex<Vec<T>>>;

pub fn vaciar<T>(b: &Buzon<T>) -> Vec<T> {
    std::mem::take(&mut *b.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
pub(crate) fn muestra(ext: &str) -> Option<String> {
    // Videos y sonidos que trae Windows, para probar con archivos de verdad.
    [
        "C:\\Windows\\SystemApps\\Microsoft.Windows.CloudExperienceHost_cw5n1h2txyewy\\media\\oobe-intro.mp4",
        "C:\\Windows\\SystemResources\\Windows.UI.SettingsAppThreshold\\SystemSettings\\Assets\\SDRSample.mkv",
        "C:\\Windows\\SystemApps\\MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy\\DiscoveryOverlay\\Assets\\TutorialMode\\TutorialModeFirstLast_Dark.webm",
        "C:\\Windows\\ImmersiveControlPanel\\SystemSettings\\Assets\\Aria.mp3",
    ]
    .into_iter()
    .find(|r| r.ends_with(ext) && std::path::Path::new(r).exists())
    .map(str::to_string)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn suena_un_mp3() {
        let Some(r) = muestra("mp3") else { return eprintln!("saltada: no hay mp3 de muestra") };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let b: Buzon<Aviso> = Default::default();
        let b2 = b.clone();
        let m = Reproductor::nuevo(None, move |a| b2.lock().unwrap().push(a)).unwrap();
        unsafe {
            m.m.SetMuted(true).unwrap();
        }
        m.abrir(&r).unwrap();
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if m.pos() > 0.3 {
                break;
            }
        }
        assert!(m.dura() > 0.5 && m.pos() > 0.0, "dura {} pos {} {:?}", m.dura(), m.pos(), m.error());
        assert!(b.lock().unwrap().contains(&Aviso::Listo));
        // Uno que no existe avisa con un texto.
        m.abrir("C:\\no-existe.mp3").ok();
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if b.lock().unwrap().contains(&Aviso::Error) {
                break;
            }
        }
        assert!(m.error().is_some());
    }
}

//! Convertir audio y video con lo que trae Windows (Media Foundation), sin programas aparte.
//!
//! Lo que se aprendio de RustyFiles (MIT): Windows 11 no trae codificador MP3 (se usa el de ellos, en
//! Rust), un MKV puede declarar la mitad de sus cuadros por segundo (se miden), y los videos grabados
//! de lado ya salen derechos del lector.
//!
//! OGG y Opus no se ofrecen como destino: Windows no los sabe escribir.

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::OnceLock;

use windows::core::{GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::*;

use super::imagen;
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Salida {
    Mp4,
    Hevc,
    Av1,
    Mp3,
    M4a,
    Flac,
    Wav,
    Gif,
    Png,
    Jpeg,
}

impl Salida {
    pub fn ext(self) -> &'static str {
        use Salida::*;
        match self {
            Mp4 | Hevc | Av1 => "mp4",
            Mp3 => "mp3",
            M4a => "m4a",
            Flac => "flac",
            Wav => "wav",
            Gif => "gif",
            Png => "png",
            Jpeg => "jpg",
        }
    }
    pub fn es_video(self) -> bool {
        matches!(self, Salida::Mp4 | Salida::Hevc | Salida::Av1)
    }
    pub fn es_sonido(self) -> bool {
        matches!(self, Salida::Mp3 | Salida::M4a | Salida::Flac | Salida::Wav)
    }
    /// Se puede elegir entre mas liviano y mejor calidad.
    pub fn con_calidad(self) -> bool {
        self.es_video() || matches!(self, Salida::Mp3 | Salida::M4a | Salida::Jpeg)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opciones {
    pub salida: Salida,
    /// 60 liviana, 85 normal, 95 alta (como en las imagenes).
    pub calidad: u32,
    /// Lado corto del video (1080, 720…) o lado largo del GIF. 0 = el suyo.
    pub lado: u32,
    /// Desde y hasta que segundo. `hasta` 0 = el final.
    pub desde: f64,
    pub hasta: f64,
}

pub fn es_audio(p: &Path) -> bool {
    crate::asociaciones::MUSICA.contains(&ext(p).as_str()) || matches!(ext(p).as_str(), "aif" | "aiff" | "amr" | "ac3" | "mka" | "oga" | "m4b")
}
pub fn es_video(p: &Path) -> bool {
    crate::asociaciones::VIDEO.contains(&ext(p).as_str()) && !es_typescript(p)
}
/// «.ts» tambien es TypeScript: un video de ese tipo empieza siempre con la letra G.
fn es_typescript(p: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 1];
    ext(p) == "ts" && (std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_err() || b[0] != 0x47)
}
fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Por que no se pudo: `None` es que la persona cancelo.
type Res<T> = Result<T, Option<String>>;
fn mal<T>(t: &str) -> Res<T> {
    Err(Some(t.to_string()))
}
trait Explica<T> {
    fn o(self, t: &str) -> Res<T>;
}
impl<T> Explica<T> for windows::core::Result<T> {
    fn o(self, t: &str) -> Res<T> {
        self.map_err(|e| Some(format!("{t} (0x{:08X})", e.code().0)))
    }
}

pub(crate) fn empezar() {
    static UNA: OnceLock<()> = OnceLock::new();
    UNA.get_or_init(|| unsafe {
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    });
}

/// Si Windows (o la tarjeta grafica) sabe escribir este formato de video.
pub fn sabe_escribir(s: Salida) -> bool {
    fn hay(sub: GUID) -> bool {
        empezar();
        unsafe {
            let t = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: sub };
            let (mut l, mut n) = (std::ptr::null_mut(), 0);
            let f = MFT_ENUM_FLAG(MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_ASYNCMFT.0 | MFT_ENUM_FLAG_HARDWARE.0);
            if MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, f, None, Some(&t), &mut l, &mut n).is_err() || l.is_null() {
                return false;
            }
            (0..n as usize).for_each(|i| drop(std::ptr::read(l.add(i))));
            windows::Win32::System::Com::CoTaskMemFree(Some(l as *const _));
            n > 0
        }
    }
    static H: OnceLock<bool> = OnceLock::new();
    static A: OnceLock<bool> = OnceLock::new();
    match s {
        Salida::Hevc => *H.get_or_init(|| hay(MFVideoFormat_HEVC)),
        Salida::Av1 => *A.get_or_init(|| hay(MFVideoFormat_AV1)),
        _ => true,
    }
}

const TODAS: u32 = 0xFFFF_FFFE;

struct Fuente {
    r: IMFSourceReader,
    video: Option<u32>,
    audio: Option<u32>,
    dura: i64,
}

fn abrir(p: &Path) -> Res<Fuente> {
    empezar();
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 2).o("")?;
        let a: IMFAttributes = a.ok_or(Some(String::new()))?;
        let _ = a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
        let _ = a.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1);
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(p.as_os_str()), &a).o(tr("Windows no puede abrir este archivo. Puede estar dañado o faltar su extensión de la Microsoft Store."))?;
        let (mut video, mut audio) = (None, None);
        for i in 0..64 {
            match r.GetNativeMediaType(i, 0) {
                Ok(t) => {
                    let m = t.GetGUID(&MF_MT_MAJOR_TYPE).unwrap_or_default();
                    if m == MFMediaType_Video && video.is_none() {
                        video = Some(i);
                    } else if m == MFMediaType_Audio && audio.is_none() {
                        audio = Some(i);
                    }
                }
                Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => break,
                Err(_) => {}
            }
        }
        let dura = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).unwrap_or(0) as i64;
        Ok(Fuente { r, video, audio, dura })
    }
}

impl Fuente {
    fn solo(&self, v: &[u32]) -> Res<()> {
        unsafe {
            self.r.SetStreamSelection(TODAS, false).o("")?;
            for i in v {
                self.r.SetStreamSelection(*i, true).o("")?;
            }
        }
        Ok(())
    }
    fn ir(&self, s: f64) {
        if s > 0.0 {
            let v = windows::core::PROPVARIANT::from((s * 1e7) as i64);
            unsafe {
                let _ = self.r.SetCurrentPosition(&GUID::zeroed(), &v);
            }
        }
    }
    /// Lo siguiente de una pista (o de cualquiera): (pista, tiempo, datos, termino).
    fn leer(&self, de: u32) -> Res<(u32, i64, Option<IMFSample>, bool)> {
        let (mut i, mut f, mut t, mut s) = (0, 0, 0, None);
        unsafe { self.r.ReadSample(de, 0, Some(&mut i), Some(&mut f), Some(&mut t), Some(&mut s)) }.o(tr("No se pudo leer hasta el final."))?;
        if f & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            return mal(tr("No se pudo leer hasta el final."));
        }
        Ok((i, t, s, f & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0))
    }
}

fn par(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}
fn separar(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// Sonido sin comprimir de 16 bits.
pub(crate) fn pcm(rate: u32, can: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        for (k, v) in [(&MF_MT_AUDIO_NUM_CHANNELS, can), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate), (&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_BLOCK_ALIGNMENT, can * 2), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * can * 2), (&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)] {
            t.SetUINT32(k, v)?;
        }
        Ok(t)
    }
}

/// Pide el sonido en 44,1 o 48 kHz, mono o estereo: lo que aceptan los codificadores. Para WAV y
/// FLAC se deja la frecuencia original.
fn sonido(f: &Fuente, i: u32, original: bool) -> Res<(u32, u32)> {
    unsafe {
        let n = f.r.GetNativeMediaType(i, 0).o("")?;
        let nr = n.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48_000).max(8_000);
        let nc = n.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1);
        let r = if nr == 44_100 || nr == 48_000 || original { nr } else { 48_000 };
        for (r, c) in [(r, nc.min(2)), (nr, nc.min(2)), (nr, nc)] {
            if pcm(r, c).and_then(|t| f.r.SetCurrentMediaType(i, None, &t)).is_ok() {
                let t = f.r.GetCurrentMediaType(i).o("")?;
                return Ok((t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(r), t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(c)));
            }
        }
        mal(tr("Windows no sabe leer el sonido de este archivo."))
    }
}

/// (ancho, alto, cuadros por segundo en fraccion) de como se ve, ya derecho.
fn imagen_de(f: &Fuente, p: &Path) -> Res<(u32, u32, u32, u32)> {
    let i = f.video.ok_or_else(|| Some(tr("Este archivo no tiene imagen.").to_string()))?;
    unsafe {
        let t = f.r.GetNativeMediaType(i, 0).o("")?;
        let (w, h) = separar(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0));
        if w == 0 || h == 0 {
            return mal(tr("Este archivo no tiene imagen."));
        }
        let (a, b) = separar(t.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO).unwrap_or(0));
        let w = if a > b && b > 0 { (w as u64 * a as u64 / b as u64) as u32 } else { w };
        let (w, h) = if t.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0) % 180 == 90 { (h, w) } else { (w, h) };
        let (mut n, mut d) = separar(t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0));
        if n == 0 || d == 0 {
            (n, d) = (30, 1);
        }
        if let Some(m) = medir(p) {
            let dice = n as f64 / d as f64;
            if (m - dice).abs() > dice * 0.03 {
                let comunes: [(u32, u32); 8] = [(24_000, 1001), (24, 1), (25, 1), (30_000, 1001), (30, 1), (50, 1), (60, 1), (120, 1)];
                (n, d) = comunes.into_iter().find(|(a, b)| (m - *a as f64 / *b as f64).abs() < m * 0.015).unwrap_or((m.round().clamp(1.0, 120.0) as u32, 1));
            }
        }
        Ok((w, h, n, d))
    }
}

/// Los cuadros por segundo de verdad, segun los primeros.
fn medir(p: &Path) -> Option<f64> {
    let f = abrir(p).ok()?;
    let i = f.video?;
    f.solo(&[i]).ok()?;
    let mut t = Vec::new();
    while t.len() < 24 {
        let (_, k, s, fin) = f.leer(i).ok()?;
        if s.is_some() {
            t.push(k);
        }
        if fin {
            break;
        }
    }
    t.sort_unstable();
    let mut d: Vec<i64> = t.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0).collect();
    d.sort_unstable();
    (d.len() > 6).then(|| 1e7 / d[d.len() / 2] as f64)
}

pub(crate) fn cuadro(sub: &GUID, w: u32, h: u32, n: u32, d: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, par(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, par(n, d))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}

/// Ancho y alto con el lado corto en `lado`, sin agrandar y en numeros pares.
fn medida(w: u32, h: u32, lado: u32) -> (u32, u32) {
    let corto = w.min(h);
    let k = if lado >= 2 && lado < corto { lado as f64 / corto as f64 } else { 1.0 };
    let f = |v: u32| if k < 1.0 { ((v as f64 * k / 2.0).round() * 2.0) as u32 } else { v & !1 }.max(2);
    (f(w), f(h))
}

/// Convierte `p` en `dest`. `avance` recibe de 0 a 1 y responde si se sigue. `Ok(false)` = cancelado.
/// Si no termina, no deja nada.
pub fn convertir(p: &Path, dest: &Path, o: &Opciones, avance: &dyn Fn(f32) -> bool) -> Result<bool, String> {
    let r = match o.salida {
        s if s.es_video() => a_video(p, dest, o, avance),
        s if s.es_sonido() => a_sonido(p, dest, o, avance),
        Salida::Gif => a_gif(p, dest, o, avance),
        _ => a_cuadro(p, dest, o),
    };
    match r {
        Ok(()) => {
            if o.salida.es_sonido() {
                copiar_datos(p, dest);
            }
            Ok(true)
        }
        Err(e) => {
            let _ = std::fs::remove_file(dest);
            match e {
                None => Ok(false),
                Some(t) => Err(t),
            }
        }
    }
}

fn escritor(dest: &Path, cont: &GUID, tarjeta: bool) -> Res<IMFSinkWriter> {
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 3).o("")?;
        let a: IMFAttributes = a.ok_or(Some(String::new()))?;
        let _ = a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, cont);
        let _ = a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, tarjeta as u32);
        let _ = a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1);
        MFCreateSinkWriterFromURL(&HSTRING::from(dest.as_os_str()), None, &a).o(tr("Windows no pudo crear el archivo."))
    }
}

pub(crate) fn aac(rate: u32, can: u32, calidad: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        // Windows acepta 96, 128, 160 y 192 kbps.
        let b = if calidad < 70 {
            12_000
        } else if calidad < 90 {
            20_000
        } else {
            24_000
        };
        for (k, v) in [(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate), (&MF_MT_AUDIO_NUM_CHANNELS, can), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, b), (&MF_MT_AUDIO_BLOCK_ALIGNMENT, 1), (&MF_MT_AAC_PAYLOAD_TYPE, 0), (&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)] {
            t.SetUINT32(k, v)?;
        }
        Ok(t)
    }
}

/// El pedazo pedido, en unidades de 100 ns: (desde, hasta, largo).
fn tramo(f: &Fuente, o: &Opciones) -> (i64, i64, f64) {
    let ini = (o.desde.max(0.0) * 1e7) as i64;
    let fin = if o.hasta > o.desde { (o.hasta * 1e7) as i64 } else { i64::MAX };
    let real = if f.dura > 0 { fin.min(f.dura) } else { fin };
    (ini, fin, real.saturating_sub(ini).max(1) as f64)
}

/// Pasa todo lo leido al escritor. `pistas`: (en el lector, en el escritor).
fn pasar(f: &Fuente, w: &IMFSinkWriter, pistas: &[(u32, u32)], o: &Opciones, avance: &dyn Fn(f32) -> bool) -> Res<()> {
    let (ini, fin, largo) = tramo(f, o);
    f.ir(o.desde);
    let mut abiertas: Vec<(u32, u32)> = pistas.to_vec();
    while !abiertas.is_empty() {
        let (i, t, s, acabo) = f.leer(TODAS)?;
        let Some(k) = abiertas.iter().position(|a| a.0 == i) else { continue };
        let sale = abiertas[k].1;
        if acabo || t >= fin {
            unsafe {
                let _ = w.NotifyEndOfSegment(sale);
                let _ = f.r.SetStreamSelection(i, false);
            }
            abiertas.remove(k);
            continue;
        }
        if let Some(s) = s.filter(|_| t + 10_000 >= ini) {
            unsafe {
                let _ = s.SetSampleTime((t - ini).max(0));
                w.WriteSample(sale, &s).o(tr("El codificador de Windows no pudo seguir."))?;
            }
        }
        if !avance(((t - ini).max(0) as f64 / largo) as f32 * 0.98) {
            return Err(None);
        }
    }
    unsafe { w.Finalize() }.o(tr("Windows no pudo terminar el archivo."))
}

fn a_video(p: &Path, dest: &Path, o: &Opciones, avance: &dyn Fn(f32) -> bool) -> Res<()> {
    let f = abrir(p)?;
    let (w0, h0, n, d) = imagen_de(&f, p)?;
    let v = f.video.unwrap_or(0);
    let (w, h) = medida(w0, h0, o.lado);
    // Si Windows no entiende el sonido, es mejor decirlo que entregar un video mudo.
    let son = match f.audio {
        Some(a) => {
            f.solo(&[v, a])?;
            Some((a, sonido(&f, a, false)?))
        }
        None => {
            f.solo(&[v])?;
            None
        }
    };
    let no = tr("El codificador de video de este equipo no acepta este tamaño o formato. Prueba con MP4 normal o un tamaño más chico.");
    let sal = escritor(dest, &MFTranscodeContainerType_MPEG4, true)?;
    let (sub, parte) = match o.salida {
        Salida::Hevc => (MFVideoFormat_HEVC, 0.65),
        Salida::Av1 => (MFVideoFormat_AV1, 0.55),
        _ => (MFVideoFormat_H264, 1.0),
    };
    let bpp = if o.calidad < 70 {
        0.05
    } else if o.calidad < 90 {
        0.1
    } else {
        0.18
    };
    let mut bits = (w as f64 * h as f64 * (n as f64 / d as f64).clamp(1.0, 120.0) * bpp * parte) as u64;
    // No tiene sentido usar muchos mas bits que el original.
    if f.dura > 0 {
        let antes = (std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) as f64 * 8e7 / f.dura as f64) as u64;
        bits = bits.min((antes * 5 / 4).max(250_000));
    }
    unsafe {
        let t = || -> windows::core::Result<u32> {
            f.r.SetCurrentMediaType(v, None, &cuadro(&MFVideoFormat_NV12, w, h, n, d)?)?;
            let t = cuadro(&sub, w, h, n, d)?;
            t.SetUINT32(&MF_MT_AVG_BITRATE, bits.clamp(250_000, 60_000_000) as u32)?;
            if o.salida == Salida::Mp4 {
                t.SetUINT32(&MF_MT_MPEG2_PROFILE, 100)?;
            }
            let i = sal.AddStream(&t)?;
            sal.SetInputMediaType(i, &cuadro(&MFVideoFormat_NV12, w, h, n, d)?, None)?;
            Ok(i)
        };
        let mut pistas = vec![(v, t().o(no)?)];
        if let Some((a, (r, c))) = son {
            let t = || -> windows::core::Result<u32> {
                let i = sal.AddStream(&aac(r, c, o.calidad)?)?;
                sal.SetInputMediaType(i, &pcm(r, c)?, None)?;
                Ok(i)
            };
            pistas.push((a, t().o(tr("El codificador de sonido de Windows no acepta este archivo."))?));
        }
        sal.BeginWriting().o(no)?;
        pasar(&f, &sal, &pistas, o, avance)
    }
}

/// Los bytes de una muestra.
fn bytes<R>(s: &IMFSample, g: impl FnOnce(&[u8]) -> R) -> Res<R> {
    unsafe {
        let b = s.ConvertToContiguousBuffer().o("")?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        b.Lock(&mut p, None, Some(&mut n)).o("")?;
        let r = g(if p.is_null() { &[] } else { std::slice::from_raw_parts(p, n as usize) });
        let _ = b.Unlock();
        Ok(r)
    }
}

fn disco(e: std::io::Error) -> Option<String> {
    Some(e.to_string())
}

fn a_sonido(p: &Path, dest: &Path, o: &Opciones, avance: &dyn Fn(f32) -> bool) -> Res<()> {
    let f = abrir(p)?;
    let a = f.audio.ok_or_else(|| Some(tr("Este archivo no tiene sonido.").to_string()))?;
    f.solo(&[a])?;
    let (r, c) = sonido(&f, a, matches!(o.salida, Salida::Wav | Salida::Flac))?;
    let no = tr("El codificador de sonido de Windows no acepta este archivo.");
    if matches!(o.salida, Salida::M4a | Salida::Flac) {
        let flac = o.salida == Salida::Flac;
        let sal = escritor(dest, if flac { &MFTranscodeContainerType_FLAC } else { &MFTranscodeContainerType_MPEG4 }, false)?;
        unsafe {
            let t = || -> windows::core::Result<u32> {
                let t = if flac {
                    let t = pcm(r, c)?;
                    t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_FLAC)?;
                    t
                } else {
                    aac(r, c, o.calidad)?
                };
                let i = sal.AddStream(&t)?;
                sal.SetInputMediaType(i, &pcm(r, c)?, None)?;
                Ok(i)
            };
            let i = t().o(no)?;
            sal.BeginWriting().o(no)?;
        return pasar(&f, &sal, &[(a, i)], o, avance);
        }
    }
    // WAV y MP3 se escriben aqui.
    let mut sale = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(dest).map_err(disco)?);
    let kbps = if o.calidad < 70 {
        128
    } else if o.calidad < 90 {
        192
    } else {
        320
    };
    let mut mp3 = if o.salida == Salida::Mp3 {
        Some(super::rusty::mp3::Mp3Encoder::new(r, c as usize, kbps).map_err(|_| Some(no.to_string()))?)
    } else {
        sale.write_all(&cabecera_wav(r, c, 0)).map_err(disco)?;
        None
    };
    let (ini, fin, largo) = tramo(&f, o);
    f.ir(o.desde);
    let mut total = 0u64;
    loop {
        let (_, t, s, acabo) = f.leer(a)?;
        if let Some(s) = s.filter(|_| t < fin && t + 10_000 >= ini) {
            let r = bytes(&s, |b| match &mut mp3 {
                Some(m) => {
                    let can: Vec<Vec<f32>> = (0..c as usize).map(|k| b.chunks_exact(c as usize * 2).map(|m| i16::from_le_bytes([m[k * 2], m[k * 2 + 1]]) as f32 / 32768.0).collect()).collect();
                    sale.write_all(&m.encode(&can.iter().map(|v| &v[..]).collect::<Vec<_>>()))
                }
                None => {
                    total += b.len() as u64;
                    sale.write_all(b)
                }
            })?;
            r.map_err(disco)?;
            if total > u32::MAX as u64 - 64 {
                return mal(tr("Es demasiado largo para un WAV (máximo 4 GB). Usa FLAC."));
            }
        }
        if acabo || t >= fin {
            break;
        }
        if !avance(((t - ini).max(0) as f64 / largo) as f32 * 0.98) {
            return Err(None);
        }
    }
    if let Some(m) = &mut mp3 {
        sale.write_all(&m.finish()).map_err(disco)?;
    }
    let mut arch = sale.into_inner().map_err(|e| Some(e.to_string()))?;
    if let Some(m) = &mp3 {
        // La primera trama lleva el largo y las sumas de todo el archivo.
        drop(arch);
        let mut b = std::fs::read(dest).map_err(disco)?;
        m.info(&mut b);
        std::fs::write(dest, b).map_err(disco)
    } else {
        arch.seek(SeekFrom::Start(0)).and_then(|_| arch.write_all(&cabecera_wav(r, c, total as u32))).map_err(disco)
    }
}

fn cabecera_wav(rate: u32, can: u32, n: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((n + 36).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend((can as u16).to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * can * 2).to_le_bytes());
    h.extend((can as u16 * 2).to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(n.to_le_bytes());
    h
}

/// Titulo, artista, album y demas: se copian con las propiedades de Windows. Si no se puede, no
/// importa: el sonido ya esta.
fn copiar_datos(de: &Path, a: &Path) {
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT, GPS_READWRITE, PROPERTYKEY};
    const MUSICA: u128 = 0x56A3372E_CE9C_11D2_9F0E_006097C686F6;
    const TEXTO: u128 = 0xF29F85E0_4FF9_1068_AB91_08002B27B3D9;
    unsafe {
        let Ok(o) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(de.as_os_str()), None, GPS_DEFAULT) else { return };
        let Ok(d) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(a.as_os_str()), None, GPS_READWRITE) else { return };
        // Titulo, artista, año, album, pista, genero, artista del album y portada.
        for (f, pid) in [(TEXTO, 2), (MUSICA, 2), (MUSICA, 5), (MUSICA, 4), (MUSICA, 7), (MUSICA, 11), (MUSICA, 13), (TEXTO, 27)] {
            let k = PROPERTYKEY { fmtid: GUID::from_u128(f), pid };
            if let Ok(v) = o.GetValue(&k) {
                if !v.is_empty() {
                    let _ = d.SetValue(&k, &v);
                }
            }
        }
        let _ = d.Commit();
    }
}

/// Junta la imagen de un archivo con el sonido de otro en un MP4. La imagen no se vuelve a comprimir.
pub fn unir(video: &Path, audio: &Path, dest: &Path) -> Result<(), String> {
    let r = (|| -> Res<()> {
        let (v, a) = (abrir(video)?, abrir(audio)?);
        let iv = v.video.ok_or_else(|| Some(tr("Este archivo no tiene imagen.").to_string()))?;
        let ia = a.audio.ok_or_else(|| Some(tr("Este archivo no tiene sonido.").to_string()))?;
        v.solo(&[iv])?;
        a.solo(&[ia])?;
        let (hz, c) = sonido(&a, ia, false)?;
        let no = tr("Windows no pudo juntar la imagen con el sonido.");
        let sal = escritor(dest, &MFTranscodeContainerType_MPEG4, false)?;
        let (sv, sa) = unsafe {
            (|| -> windows::core::Result<(u32, u32)> {
                let t = v.r.GetNativeMediaType(iv, 0)?;
                v.r.SetCurrentMediaType(iv, None, &t)?;
                let sv = sal.AddStream(&t)?;
                sal.SetInputMediaType(sv, &t, None)?;
                let sa = sal.AddStream(&aac(hz, c, 90)?)?;
                sal.SetInputMediaType(sa, &pcm(hz, c)?, None)?;
                sal.BeginWriting()?;
                Ok((sv, sa))
            })()
            .o(no)?
        };
        // Los dos avanzan parejos: el escritor no guarda de mas.
        let mut pistas = [(&v, iv, sv, 0i64, None::<i64>, false), (&a, ia, sa, 0, None, false)];
        while let Some(p) = pistas.iter_mut().filter(|p| !p.5).min_by_key(|p| p.3) {
            let (_, t, s, fin) = p.0.leer(p.1)?;
            if let Some(s) = s {
                // Cada uno puede partir en un momento distinto.
                let cero = *p.4.get_or_insert(t);
                p.3 = t - cero;
                unsafe {
                    let _ = s.SetSampleTime((t - cero).max(0));
                    sal.WriteSample(p.2, &s).o(no)?;
                }
            }
            if fin {
                p.5 = true;
                unsafe {
                    let _ = sal.NotifyEndOfSegment(p.2);
                }
            }
        }
        unsafe { sal.Finalize() }.o(no)
    })();
    r.map_err(|e| {
        let _ = std::fs::remove_file(dest);
        e.unwrap_or_default()
    })
}

/// Que tan fuerte suena un archivo, en LUFS.
pub fn sonoridad(p: &Path) -> Option<f32> {
    let f = abrir(p).ok()?;
    let a = f.audio?;
    f.solo(&[a]).ok()?;
    let (r, c) = sonido(&f, a, false).ok()?;
    let mut m = crate::ecualizador::Medidor::nuevo(r as f32, c as usize);
    loop {
        let (_, _, s, acabo) = f.leer(a).ok()?;
        if let Some(s) = s {
            bytes(&s, |b| m.sumar(&b.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]])).collect::<Vec<_>>())).ok()?;
        }
        if acabo {
            return m.terminar();
        }
    }
}

/// La primera camara del equipo: entrega cuadros (ancho, alto, BGRA) hasta que `f` diga que no. None si
/// no hay camara, otra app la tiene tomada o Windows no la presta.
pub fn camara(mut f: impl FnMut(u32, u32, Vec<u8>) -> bool) -> Option<()> {
    empezar();
    unsafe {
        let mut a = None;
        MFCreateAttributes(&mut a, 1).ok()?;
        let a: IMFAttributes = a?;
        a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).ok()?;
        let (mut l, mut n) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&a, &mut l, &mut n).ok()?;
        let v: Vec<Option<IMFActivate>> = (0..n as usize).map(|i| std::ptr::read(l.add(i))).collect();
        windows::Win32::System::Com::CoTaskMemFree(Some(l as *const _));
        let fuente: IMFMediaSource = v.into_iter().flatten().next()?.ActivateObject().ok()?;
        let r = (|| {
            let mut a = None;
            MFCreateAttributes(&mut a, 1).ok()?;
            let a: IMFAttributes = a?;
            let _ = a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1);
            let r = MFCreateSourceReaderFromMediaSource(&fuente, &a).ok()?;
            let i = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            // La medida mas cercana a 640 de ancho: alcanza para un espejo.
            let (mut w, mut h, mut mejor) = (640, 480, u32::MAX);
            for k in 0..200 {
                let Ok(t) = r.GetNativeMediaType(i, k) else { break };
                let (a, b) = separar(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0));
                if a > 0 && a.abs_diff(640) < mejor {
                    (w, h, mejor) = (a, b, a.abs_diff(640));
                }
            }
            let t = cuadro(&MFVideoFormat_RGB32, w, h, 30, 1).ok()?;
            r.SetCurrentMediaType(i, None, &t).ok()?;
            let t = r.GetCurrentMediaType(i).ok()?;
            let (w, h) = separar(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(par(w, h)));
            let de_abajo = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).is_ok_and(|s| (s as i32) < 0);
            loop {
                let (mut marcas, mut s) = (0u32, None);
                r.ReadSample(i, 0, None, Some(&mut marcas), None, Some(&mut s)).ok()?;
                if marcas & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                    return None;
                }
                let Some(s) = s else { continue };
                let (cw, ch) = (w as usize * 4, h as usize);
                let px = bytes(&s, |b| (b.len() >= cw * ch).then(|| (0..ch).flat_map(|y| { let y = if de_abajo { ch - 1 - y } else { y }; b[y * cw..(y + 1) * cw].iter().copied() }).collect::<Vec<u8>>())).ok()??;
                let mut px = px;
                px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                if !f(w, h, px) {
                    return Some(());
                }
            }
        })();
        let _ = fuente.Shutdown();
        r
    }
}

/// Cuadros chicos de un video, para verlos al pasar por la linea de tiempo.
pub struct Miniaturas(Cuadros);

impl Miniaturas {
    /// `lado`: ancho de cada una.
    pub fn abrir(p: &Path, lado: u32) -> Option<Self> {
        cuadros(p, |w, h| (lado & !1, ((lado as f64 * h as f64 / w as f64) as u32).max(2) & !1)).ok().map(Self)
    }
    /// El cuadro del segundo `t`. Se avanza desde el cuadro clave anterior, pero sin tardar mas de un
    /// momento: si el video tiene pocos cuadros clave, sale uno cercano. (ancho, alto, BGRA)
    pub fn en(&self, t: f64) -> Option<(u32, u32, Vec<u8>)> {
        let c = &self.0;
        let v = windows::core::PROPVARIANT::from((t.max(0.0) * 1e7) as i64);
        unsafe { c.f.r.SetCurrentPosition(&GUID::zeroed(), &v) }.ok()?;
        let (plazo, meta) = (std::time::Instant::now(), (t * 1e7) as i64);
        let mut mejor = None;
        for _ in 0..2000 {
            let (_, t, s, fin) = c.f.leer(c.v).ok()?;
            mejor = s.or(mejor);
            if fin || mejor.is_some() && (t + 10_000 >= meta || plazo.elapsed().as_millis() > 180) {
                break;
            }
        }
        let mut px = c.rgba(&mejor?).ok()?;
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        Some((c.w, c.h, px))
    }
}

/// Lector de cuadros sueltos en RGBA.
struct Cuadros {
    f: Fuente,
    v: u32,
    w: u32,
    h: u32,
    de_abajo: bool,
}

fn cuadros(p: &Path, tam: impl Fn(u32, u32) -> (u32, u32)) -> Res<Cuadros> {
    let f = abrir(p)?;
    let (w, h, n, d) = imagen_de(&f, p)?;
    let v = f.video.unwrap_or(0);
    f.solo(&[v])?;
    let (w, h) = tam(w, h);
    unsafe {
        cuadro(&MFVideoFormat_RGB32, w, h, n, d).and_then(|t| f.r.SetCurrentMediaType(v, None, &t)).o(tr("Windows no sabe leer la imagen de este video."))?;
        let t = f.r.GetCurrentMediaType(v).o("")?;
        let (w, h) = separar(t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(par(w, h)));
        let de_abajo = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).is_ok_and(|s| (s as i32) < 0);
        Ok(Cuadros { f, v, w, h, de_abajo })
    }
}

impl Cuadros {
    fn rgba(&self, s: &IMFSample) -> Res<Vec<u8>> {
        let (w, h) = (self.w as usize, self.h as usize);
        bytes(s, |b| {
            (b.len() >= w * h * 4).then(|| {
                let mut v = Vec::with_capacity(w * h * 4);
                for y in 0..h {
                    let y = if self.de_abajo { h - 1 - y } else { y };
                    v.extend(b[y * w * 4..(y + 1) * w * 4].chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]));
                }
                v
            })
        })?
        .ok_or_else(|| Some(tr("Windows no sabe leer la imagen de este video.").to_string()))
    }
}

fn a_cuadro(p: &Path, dest: &Path, o: &Opciones) -> Res<()> {
    let c = cuadros(p, |w, h| if o.lado > 0 { medida(w, h, o.lado) } else { (w, h) })?;
    c.f.ir(o.desde);
    let meta = (o.desde.max(0.0) * 1e7) as i64;
    let mut mejor = None;
    // Se avanza desde el cuadro clave anterior hasta el pedido.
    for _ in 0..50_000 {
        let (_, t, s, fin) = c.f.leer(c.v)?;
        let llego = t + 10_000 >= meta && s.is_some();
        mejor = s.or(mejor);
        if llego || fin {
            break;
        }
    }
    let s = mejor.ok_or_else(|| Some(tr("Este archivo no tiene imagen.").to_string()))?;
    let i = imagen::Imagen { w: c.w, h: c.h, px: c.rgba(&s)? };
    let b = imagen::codificar(&i, if o.salida == Salida::Jpeg { imagen::Formato::Jpeg } else { imagen::Formato::Png }, o.calidad).map_err(Some)?;
    std::fs::write(dest, b).map_err(disco)
}

/// Mas cuadros que esto serian cientos de megas: un video largo queda con menos por segundo.
const MAX_GIF: f64 = 600.0;

fn a_gif(p: &Path, dest: &Path, o: &Opciones, avance: &dyn Fn(f32) -> bool) -> Res<()> {
    let lado = if o.lado == 0 { 480 } else { o.lado };
    let c = cuadros(p, |w, h| {
        let k = (lado as f64 / w.max(h) as f64).min(1.0);
        (((w as f64 * k) as u32).max(2) & !1, ((h as f64 * k) as u32).max(2) & !1)
    })?;
    let (ini, fin, largo) = tramo(&c.f, o);
    let fps = 12f64.min(MAX_GIF * 1e7 / largo).max(1.0);
    c.f.ir(o.desde);
    let gif = |e: gif::EncodingError| Some(e.to_string());
    let arch = std::io::BufWriter::new(std::fs::File::create(dest).map_err(disco)?);
    let mut g = gif::Encoder::new(arch, c.w as u16, c.h as u16, &[]).map_err(gif)?;
    g.set_repeat(gif::Repeat::Infinite).map_err(gif)?;
    let cs = |n: i64| (100.0 * n as f64 / fps).round() as i64;
    let mut guardar = |celda: i64, hasta: i64, px: &mut Vec<u8>| {
        let mut f = gif::Frame::from_rgba_speed(c.w as u16, c.h as u16, px, 10);
        f.delay = (cs(hasta) - cs(celda)).clamp(2, 65_535) as u16;
        g.write_frame(&f).map_err(gif)
    };
    let mut previo: Option<(i64, Vec<u8>)> = None;
    loop {
        let (_, t, s, acabo) = c.f.leer(c.v)?;
        if let Some(s) = s.filter(|_| t + 10_000 >= ini && t < fin) {
            let celda = ((t - ini).max(0) as f64 * fps / 1e7) as i64;
            if previo.as_ref().is_none_or(|p| celda > p.0) {
                let px = c.rgba(&s)?;
                if let Some((k, mut v)) = previo.replace((celda, px)) {
                    guardar(k, celda, &mut v)?;
                }
            }
        }
        if acabo || t >= fin {
            break;
        }
        if !avance(((t - ini).max(0) as f64 / largo) as f32 * 0.98) {
            return Err(None);
        }
    }
    match previo {
        Some((k, mut v)) => guardar(k, k + 1, &mut v),
        None => mal(tr("Este archivo no tiene imagen.")),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn dura(p: &Path) -> (f64, bool, bool) {
        let f = abrir(p).unwrap();
        (f.dura as f64 / 1e7, f.video.is_some(), f.audio.is_some())
    }

    #[test]
    fn junta_imagen_y_sonido() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let (Some(v), Some(a)) = (crate::medios::muestra("mp4"), crate::medios::muestra("mp3")) else { return eprintln!("saltada: faltan muestras") };
        let d = std::env::temp_dir().join(format!("vantel-unir-{}.mp4", std::process::id()));
        unir(Path::new(&v), Path::new(&a), &d).unwrap();
        let (n, video, audio) = dura(&d);
        assert!(video && audio && n > 1.0, "{n} {video} {audio}");
        assert!(sonoridad(&d).is_some());
        assert!(unir(Path::new(&a), Path::new(&a), &d).is_err() && !d.exists());
    }

    #[test]
    fn audio_y_video() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let d = std::env::temp_dir().join(format!("vantel-medios-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let op = |salida| Opciones { salida, calidad: 85, lado: 0, desde: 0.0, hasta: 0.0 };
        let Some(m) = crate::medios::muestra("mp3") else { return eprintln!("saltada: no hay mp3") };
        let m = std::path::PathBuf::from(m);
        let (antes, ..) = dura(&m);
        for s in [Salida::Wav, Salida::Mp3, Salida::M4a, Salida::Flac] {
            let a = d.join(format!("s.{}", s.ext()));
            let r = convertir(&m, &a, &op(s), &|_| true);
            assert_eq!(r, Ok(true), "{s:?}");
            let (n, v, son) = dura(&a);
            println!("{s:?}: {antes:.2} s → {n:.2} s, {} KB", std::fs::metadata(&a).unwrap().len() / 1024);
            // El FLAC de Windows informa segundos enteros: se cuenta lo que de verdad trae.
            let vuelta = d.join("vuelta.wav");
            convertir(&a, &vuelta, &op(Salida::Wav), &|_| true).unwrap();
            let n = if s == Salida::Flac { dura(&vuelta).0 } else { n };
            if s == Salida::Flac {
                let b = std::fs::read(&a).unwrap();
                println!("muestras en la cabecera: {}, de vuelta {n:.2} s", u64::from_be_bytes(b[18..26].try_into().unwrap()) & 0xF_FFFF_FFFF);
            }
            assert!((n - antes).abs() < 0.2 && son && !v, "{s:?} {antes} {n}");
        }
        // Cancelar no deja nada.
        let x = d.join("x.wav");
        assert_eq!(convertir(&m, &x, &op(Salida::Wav), &|_| false), Ok(false));
        assert!(!x.exists());
        let Some(v) = crate::medios::muestra("mp4") else { return eprintln!("saltada: no hay mp4") };
        let v = std::path::PathBuf::from(v);
        let (antes, _, con_sonido) = dura(&v);
        for s in [Salida::Mp4, Salida::Hevc, Salida::Av1, Salida::Gif, Salida::Png, Salida::Jpeg] {
            if !sabe_escribir(s) {
                println!("{s:?}: este equipo no lo escribe");
                continue;
            }
            let a = d.join(format!("{s:?}.{}", s.ext()));
            let o = Opciones { lado: if s == Salida::Gif { 320 } else { 240 }, desde: 1.0, hasta: 3.0, ..op(s) };
            let r = convertir(&v, &a, &o, &|_| true);
            println!("{s:?}: {r:?} {} KB", std::fs::metadata(&a).map(|m| m.len() / 1024).unwrap_or(0));
            if s.es_video() {
                if r.is_err() && s != Salida::Mp4 {
                    continue;
                }
                let (n, v, son) = dura(&a);
                assert!(antes < 3.0 || (n - 2.0).abs() < 0.3, "{s:?} dura {n}");
                assert!(v && son == con_sonido);
            } else {
                assert_eq!(r, Ok(true));
                let i = imagen::abrir(&a).unwrap();
                assert!(i.px.chunks_exact(4).any(|p| p[0] > 30), "{s:?} negro");
            }
        }
        assert_eq!(medida(1920, 1080, 720), (1280, 720));
        assert_eq!(medida(641, 481, 720), (640, 480));
        if let Some(f) = std::env::var_os("VANTEL_FOTOS") {
            for n in ["Png.png", "Gif.gif"] {
                let _ = std::fs::copy(d.join(n), std::path::PathBuf::from(&f).join(format!("video-{n}")));
            }
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}

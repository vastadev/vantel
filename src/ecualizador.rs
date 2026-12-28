//! Ecualizador de diez bandas para Vantel Musica y Vantel Video, y la medida de que tan fuerte suena
//! una cancion.
//!
//! Va como un efecto dentro del reproductor de Windows (un «MFT»): recibe el sonido, le pasa un
//! filtro por banda y lo devuelve. Los cambios se oyen al momento, sin cortar lo que suena.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

use windows::core::{implement, Error, Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;

pub const BANDAS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// (nombre, decibeles por banda)
pub const AJUSTES: [(&str, [f32; 10]); 8] = [
    ("Plano", [0.0; 10]),
    ("Más graves", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Más agudos", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Voces", [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0, 2.0, 0.0, -1.0]),
    ("Rock", [4.0, 3.0, 2.0, 0.0, -1.0, 0.0, 2.0, 3.0, 4.0, 4.0]),
    ("Electrónica", [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0]),
    ("Clásica", [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 2.0, 3.0]),
    ("De noche", [-6.0, -5.0, -3.0, 0.0, 2.0, 3.0, 2.0, 0.0, -2.0, -3.0]),
];

static ACTIVO: AtomicBool = AtomicBool::new(false);
static GANANCIAS: [AtomicU32; 10] = [const { AtomicU32::new(0) }; 10];
/// Cambia con cada ajuste: cada efecto recalcula sus filtros al verlo distinto.
static VERSION: AtomicU32 = AtomicU32::new(1);

/// Pone el ecualizador de todo lo que suene en este programa. Decibeles de -12 a 12.
pub fn poner(activo: bool, db: &[f32; 10]) {
    for (g, v) in GANANCIAS.iter().zip(db) {
        g.store(v.clamp(-12.0, 12.0).to_bits(), Relaxed);
    }
    ACTIVO.store(activo, Relaxed);
    VERSION.fetch_add(1, Relaxed);
}

/// Cuanto sonido paso por aqui, para comprobar que Windows de verdad usa el efecto.
#[cfg(test)]
static PASARON: AtomicU32 = AtomicU32::new(0);

/// Un filtro de segundo orden (formulas de Robert Bristow-Johnson).
#[derive(Clone, Copy, Default)]
struct Filtro {
    b: [f32; 3],
    a: [f32; 2],
}

impl Filtro {
    /// Campana: sube o baja lo que esta cerca de `f`.
    fn campana(f: f32, hz: f32, db: f32) -> Self {
        let g = 10f32.powf(db / 40.0);
        let w = std::f32::consts::TAU * (f / hz).min(0.49);
        let al = w.sin() / (2.0 * 1.1);
        let n = 1.0 + al / g;
        Self { b: [(1.0 + al * g) / n, -2.0 * w.cos() / n, (1.0 - al * g) / n], a: [-2.0 * w.cos() / n, (1.0 - al / g) / n] }
    }
    fn paso(&self, z: &mut [f32; 2], x: f32) -> f32 {
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Los filtros de una reproduccion, con la memoria de cada canal.
#[derive(Default)]
struct Cadena {
    version: u32,
    hz: f32,
    filtros: Vec<Filtro>,
    /// Por canal y por filtro.
    z: Vec<Vec<[f32; 2]>>,
    /// Baja todo lo que suba la banda mas alta, para que no sature.
    baja: f32,
}

impl Cadena {
    fn procesar(&mut self, m: &mut [f32], canales: usize, hz: f32) {
        let v = VERSION.load(Relaxed);
        if v != self.version || hz != self.hz || self.z.len() != canales {
            let g: Vec<f32> = GANANCIAS.iter().map(|g| f32::from_bits(g.load(Relaxed))).collect();
            let activo = ACTIVO.load(Relaxed);
            self.filtros = if activo { BANDAS.iter().zip(&g).filter(|(f, g)| g.abs() > 0.05 && **f < hz * 0.49).map(|(f, g)| Filtro::campana(*f, hz, *g)).collect() } else { Vec::new() };
            self.baja = if activo { 10f32.powf(-g.iter().cloned().fold(0.0, f32::max) / 20.0) } else { 1.0 };
            let n = self.filtros.len();
            self.z.resize(canales, Vec::new());
            self.z.iter_mut().for_each(|z| z.resize(n, [0.0; 2]));
            (self.version, self.hz) = (v, hz);
        }
        if self.filtros.is_empty() {
            return;
        }
        for t in m.chunks_exact_mut(canales) {
            for (x, z) in t.iter_mut().zip(&mut self.z) {
                let mut y = *x * self.baja;
                for (f, z) in self.filtros.iter().zip(z) {
                    y = f.paso(z, y);
                }
                *x = y.clamp(-1.0, 1.0);
            }
        }
    }
}

#[derive(Default)]
struct Estado {
    tipo: Option<IMFMediaType>,
    canales: usize,
    hz: f32,
    /// Lo que entro y espera a que lo pidan.
    lleno: Option<IMFSample>,
    cadena: Cadena,
}

#[implement(IMFTransform)]
pub struct Efecto(Mutex<Estado>);

/// El efecto listo para ponerlo en un reproductor.
pub fn efecto() -> IMFTransform {
    Efecto(Mutex::default()).into()
}

fn e<T>(h: windows::core::HRESULT) -> Result<T> {
    Err(Error::from(h))
}

impl Efecto {
    fn con<R>(&self, f: impl FnOnce(&mut Estado) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Sonido en numeros con coma de 32 bits: es lo que usa el reproductor por dentro.
fn tipo(hz: u32, canales: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        for (k, v) in [(&MF_MT_AUDIO_NUM_CHANNELS, canales), (&MF_MT_AUDIO_SAMPLES_PER_SECOND, hz), (&MF_MT_AUDIO_BITS_PER_SAMPLE, 32), (&MF_MT_AUDIO_BLOCK_ALIGNMENT, canales * 4), (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, hz * canales * 4), (&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)] {
            t.SetUINT32(k, v)?;
        }
        Ok(t)
    }
}

#[allow(non_snake_case)]
impl IMFTransform_Impl for Efecto_Impl {
    fn GetStreamLimits(&self, a: *mut u32, b: *mut u32, c: *mut u32, d: *mut u32) -> Result<()> {
        for p in [a, b, c, d] {
            if !p.is_null() {
                unsafe { *p = 1 };
            }
        }
        Ok(())
    }
    fn GetStreamCount(&self, a: *mut u32, b: *mut u32) -> Result<()> {
        self.GetStreamLimits(a, b, std::ptr::null_mut(), std::ptr::null_mut())
    }
    fn GetStreamIDs(&self, _: u32, _: *mut u32, _: u32, _: *mut u32) -> Result<()> {
        e(E_NOTIMPL)
    }
    fn GetInputStreamInfo(&self, _: u32, i: *mut MFT_INPUT_STREAM_INFO) -> Result<()> {
        let n = self.con(|s| s.canales as u32 * 4);
        unsafe { *i = MFT_INPUT_STREAM_INFO { hnsMaxLatency: 0, dwFlags: (MFT_INPUT_STREAM_WHOLE_SAMPLES.0 | MFT_INPUT_STREAM_FIXED_SAMPLE_SIZE.0) as u32, cbSize: n, cbMaxLookahead: 0, cbAlignment: 0 } };
        Ok(())
    }
    fn GetOutputStreamInfo(&self, _: u32) -> Result<MFT_OUTPUT_STREAM_INFO> {
        let n = self.con(|s| s.canales as u32 * 4);
        Ok(MFT_OUTPUT_STREAM_INFO { dwFlags: (MFT_OUTPUT_STREAM_WHOLE_SAMPLES.0 | MFT_OUTPUT_STREAM_FIXED_SAMPLE_SIZE.0 | MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0) as u32, cbSize: n, cbAlignment: 0 })
    }
    fn GetAttributes(&self) -> Result<IMFAttributes> {
        e(E_NOTIMPL)
    }
    fn GetInputStreamAttributes(&self, _: u32) -> Result<IMFAttributes> {
        e(E_NOTIMPL)
    }
    fn GetOutputStreamAttributes(&self, _: u32) -> Result<IMFAttributes> {
        e(E_NOTIMPL)
    }
    fn DeleteInputStream(&self, _: u32) -> Result<()> {
        e(E_NOTIMPL)
    }
    fn AddInputStreams(&self, _: u32, _: *const u32) -> Result<()> {
        e(E_NOTIMPL)
    }
    fn GetInputAvailableType(&self, _: u32, i: u32) -> Result<IMFMediaType> {
        if let Some(t) = self.con(|s| s.tipo.clone()) {
            return if i == 0 { Ok(t) } else { e(MF_E_NO_MORE_TYPES) };
        }
        match i {
            0 => tipo(48_000, 2),
            1 => tipo(44_100, 2),
            _ => e(MF_E_NO_MORE_TYPES),
        }
    }
    fn GetOutputAvailableType(&self, _: u32, i: u32) -> Result<IMFMediaType> {
        match (self.con(|s| s.tipo.clone()), i) {
            (Some(t), 0) => Ok(t),
            (Some(_), _) => e(MF_E_NO_MORE_TYPES),
            _ => e(MF_E_TRANSFORM_TYPE_NOT_SET),
        }
    }
    fn SetInputType(&self, _: u32, t: Option<&IMFMediaType>, f: u32) -> Result<()> {
        let Some(t) = t else {
            self.con(|s| s.tipo = None);
            return Ok(());
        };
        unsafe {
            let (c, hz) = (t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0), t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0));
            if t.GetGUID(&MF_MT_MAJOR_TYPE)? != MFMediaType_Audio || t.GetGUID(&MF_MT_SUBTYPE)? != MFAudioFormat_Float || c == 0 || c > 8 || hz == 0 {
                return e(MF_E_INVALIDMEDIATYPE);
            }
            if f & MFT_SET_TYPE_TEST_ONLY.0 as u32 == 0 {
                self.con(|s| (s.tipo, s.canales, s.hz) = (Some(t.clone()), c as usize, hz as f32));
            }
        }
        Ok(())
    }
    fn SetOutputType(&self, i: u32, t: Option<&IMFMediaType>, f: u32) -> Result<()> {
        // Sale igual que entra.
        match (t, self.con(|s| s.tipo.is_some())) {
            (Some(_), false) => e(MF_E_TRANSFORM_TYPE_NOT_SET),
            (Some(t), true) => {
                let (c, hz) = self.con(|s| (s.canales as u32, s.hz as u32));
                let igual = unsafe { t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0) == c && t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0) == hz };
                if igual { self.SetInputType(i, Some(t), f | MFT_SET_TYPE_TEST_ONLY.0 as u32) } else { e(MF_E_INVALIDMEDIATYPE) }
            }
            _ => Ok(()),
        }
    }
    fn GetInputCurrentType(&self, _: u32) -> Result<IMFMediaType> {
        self.con(|s| s.tipo.clone()).ok_or(MF_E_TRANSFORM_TYPE_NOT_SET.into())
    }
    fn GetOutputCurrentType(&self, i: u32) -> Result<IMFMediaType> {
        self.GetInputCurrentType(i)
    }
    fn GetInputStatus(&self, _: u32) -> Result<u32> {
        Ok(if self.con(|s| s.lleno.is_none()) { MFT_INPUT_STATUS_ACCEPT_DATA.0 as u32 } else { 0 })
    }
    fn GetOutputStatus(&self) -> Result<u32> {
        Ok(if self.con(|s| s.lleno.is_some()) { MFT_OUTPUT_STATUS_SAMPLE_READY.0 as u32 } else { 0 })
    }
    fn SetOutputBounds(&self, _: i64, _: i64) -> Result<()> {
        e(E_NOTIMPL)
    }
    fn ProcessEvent(&self, _: u32, _: Option<&IMFMediaEvent>) -> Result<()> {
        e(E_NOTIMPL)
    }
    fn ProcessMessage(&self, m: MFT_MESSAGE_TYPE, _: usize) -> Result<()> {
        if m == MFT_MESSAGE_COMMAND_FLUSH || m == MFT_MESSAGE_NOTIFY_BEGIN_STREAMING {
            // Al saltar a otra parte, los filtros parten de cero.
            self.con(|s| {
                s.lleno = None;
                s.cadena.z.iter_mut().flatten().for_each(|z| *z = [0.0; 2]);
            });
        }
        Ok(())
    }
    fn ProcessInput(&self, _: u32, m: Option<&IMFSample>, _: u32) -> Result<()> {
        let Some(m) = m else { return e(E_POINTER) };
        self.con(|s| {
            if s.tipo.is_none() {
                return e(MF_E_TRANSFORM_TYPE_NOT_SET);
            }
            if s.lleno.is_some() {
                return e(MF_E_NOTACCEPTING);
            }
            s.lleno = Some(m.clone());
            Ok(())
        })
    }
    fn ProcessOutput(&self, _: u32, n: u32, sale: *mut MFT_OUTPUT_DATA_BUFFER, estado: *mut u32) -> Result<()> {
        if n != 1 || sale.is_null() {
            return e(E_INVALIDARG);
        }
        self.con(|s| unsafe {
            let Some(m) = s.lleno.take() else { return e(MF_E_TRANSFORM_NEED_MORE_INPUT) };
            let viejo = m.ConvertToContiguousBuffer()?;
            let (mut p, mut largo) = (std::ptr::null_mut(), 0);
            viejo.Lock(&mut p, None, Some(&mut largo))?;
            // Se copia: lo que entra puede estar usandolo alguien mas.
            let mut v: Vec<f32> = std::slice::from_raw_parts(p, largo as usize).chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
            viejo.Unlock()?;
            let (c, hz) = (s.canales, s.hz);
            s.cadena.procesar(&mut v, c, hz);
            let b = MFCreateMemoryBuffer((v.len() * 4).max(4) as u32)?;
            b.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(v.as_ptr() as *const u8, p, v.len() * 4);
            b.Unlock()?;
            b.SetCurrentLength(v.len() as u32 * 4)?;
            let nuevo = MFCreateSample()?;
            m.CopyAllItems(&nuevo)?;
            nuevo.AddBuffer(&b)?;
            if let Ok(t) = m.GetSampleTime() {
                nuevo.SetSampleTime(t)?;
            }
            if let Ok(t) = m.GetSampleDuration() {
                nuevo.SetSampleDuration(t)?;
            }
            #[cfg(test)]
            PASARON.fetch_add(v.len() as u32, Relaxed);
            (*sale).pSample = std::mem::ManuallyDrop::new(Some(nuevo));
            (*sale).dwStatus = 0;
            if !estado.is_null() {
                *estado = 0;
            }
            Ok(())
        })
    }
}

/// Pone el efecto en un reproductor. Hay que hacerlo antes de abrir el archivo.
pub fn conectar(m: &IMFMediaEngineEx) {
    unsafe {
        if let Ok(u) = efecto().cast::<windows::core::IUnknown>() {
            // Opcional: si no se puede, suena igual, sin ecualizador.
            let _ = m.InsertAudioEffect(&u, TRUE);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Que tan fuerte suena
// ---------------------------------------------------------------------------------------------

/// Mide como oye una persona (ITU-R BS.1770, en LUFS): pesa cada frecuencia y no cuenta los silencios.
pub struct Medidor {
    filtros: [Filtro; 2],
    z: Vec<[[f32; 2]; 2]>,
    /// Trozos de 100 ms: suma de cuadrados.
    trozos: Vec<f64>,
    suma: f64,
    van: usize,
    largo: usize,
}

impl Medidor {
    pub fn nuevo(hz: f32, canales: usize) -> Self {
        // Realce de agudos de la cabeza y corte de los graves que casi no se oyen.
        let agudos = {
            let (f, g, q) = (1681.97f32, 4.0f32, 0.7072f32);
            let k = (std::f32::consts::PI * f / hz).tan();
            let (vh, a0) = (10f32.powf(g / 20.0), 1.0 + k / q + k * k);
            let vb = vh.powf(0.4997);
            Filtro { b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] }
        };
        let graves = {
            let (f, q) = (38.135f32, 0.5003f32);
            let k = (std::f32::consts::PI * f / hz).tan();
            let a0 = 1.0 + k / q + k * k;
            Filtro { b: [1.0, -2.0, 1.0], a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] }
        };
        Self { filtros: [agudos, graves], z: vec![[[0.0; 2]; 2]; canales], trozos: Vec::new(), suma: 0.0, van: 0, largo: (hz / 10.0) as usize }
    }

    pub fn sumar(&mut self, m: &[i16]) {
        for t in m.chunks_exact(self.z.len()) {
            for (x, z) in t.iter().zip(&mut self.z) {
                let mut y = *x as f32 / 32768.0;
                for (f, z) in self.filtros.iter().zip(z) {
                    y = f.paso(z, y);
                }
                self.suma += (y * y) as f64;
            }
            self.van += 1;
            if self.van == self.largo {
                self.trozos.push(self.suma / self.largo as f64);
                (self.suma, self.van) = (0.0, 0);
            }
        }
    }

    pub fn terminar(self) -> Option<f32> {
        let lufs = |p: f64| -0.691 + 10.0 * p.max(1e-12).log10();
        // Bloques de 400 ms, cada 100.
        let b: Vec<f64> = self.trozos.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).filter(|p| lufs(*p) > -70.0).collect();
        let media = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let piso = lufs(media(&b)) - 10.0;
        let b: Vec<f64> = b.into_iter().filter(|p| lufs(*p) > piso).collect();
        (!b.is_empty()).then(|| lufs(media(&b)) as f32)
    }
}

/// A cuanto queda todo con «volumen parejo». Solo se baja lo que suena mas fuerte: subir saturaria.
pub const META: f32 = -16.0;

/// Por cuanto multiplicar el volumen de una cancion que mide `lufs`.
pub fn factor(lufs: f32) -> f32 {
    10f32.powf((META - lufs).clamp(-24.0, 0.0) / 20.0)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn tono(f: f32, hz: f32, n: usize) -> Vec<f32> {
        (0..n).flat_map(|i| [(std::f32::consts::TAU * f * i as f32 / hz).sin() * 0.2; 2]).collect()
    }
    fn fuerza(v: &[f32]) -> f32 {
        let v = &v[v.len() / 2..];
        20.0 * (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt().log10()
    }

    #[test]
    fn cada_banda_sube_lo_suyo() {
        let mut db = [0.0; 10];
        db[5] = 9.0;
        poner(true, &db);
        let cambio = |f: f32| {
            let mut v = tono(f, 48_000.0, 48_000);
            let antes = fuerza(&v);
            Cadena::default().procesar(&mut v, 2, 48_000.0);
            fuerza(&v) - antes
        };
        // Todo baja 9 dB para no saturar; 1 kHz los recupera.
        assert!(cambio(1000.0).abs() < 0.3, "{}", cambio(1000.0));
        assert!((cambio(60.0) + 9.0).abs() < 0.5 && (cambio(12_000.0) + 9.0).abs() < 0.5);
        poner(false, &db);
        assert_eq!(cambio(1000.0), 0.0);
    }

    #[test]
    fn mide_como_el_estandar() {
        // Referencia de la norma: un tono de 1 kHz a -20 dBFS en los dos canales mide -20 LUFS.
        let m = |amp: f32, silencio: bool| {
            let mut x = Medidor::nuevo(48_000.0, 2);
            let v: Vec<i16> = (0..48_000 * 5).flat_map(|i| [((std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * amp * 32767.0) as i16; 2]).collect();
            x.sumar(&v);
            if silencio {
                x.sumar(&vec![0; 48_000 * 2 * 10]);
            }
            x.terminar().unwrap()
        };
        assert!((m(0.1, false) + 20.0).abs() < 0.2, "{}", m(0.1, false));
        // Un final en silencio no la hace mas suave.
        assert!((m(0.1, true) + 20.0).abs() < 0.3, "{}", m(0.1, true));
        assert!((factor(-10.0) - 0.501).abs() < 0.01 && factor(-20.0) == 1.0);
        assert_eq!(Medidor::nuevo(48_000.0, 2).terminar(), None);
    }

    /// El efecto dentro del reproductor de Windows de verdad: abre y suena.
    #[test]
    fn suena_con_el_efecto() {
        let Some(r) = crate::medios::muestra("mp3") else { return eprintln!("saltada: no hay mp3") };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let rep = crate::medios::Reproductor::nuevo(None, |_| {}).unwrap();
        rep.volumen(0.0);
        rep.abrir(&r).unwrap();
        for _ in 0..100 {
            if rep.pos() > 0.3 {
                assert!(PASARON.load(Relaxed) > 1000, "Windows no paso el sonido por el ecualizador");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("no avanza: {:?}", rep.error());
    }
}

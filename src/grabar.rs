//! Grabar la pantalla (o una zona) en MP4, con lo que trae Windows.
//!
//! - La imagen sale de Windows.Graphics.Capture y va de la tarjeta grafica al codificador sin pasar
//!   por la memoria: grabar en 4K casi no usa el procesador.
//! - El sonido del equipo (lo que se escucha) y el microfono se mezclan en una sola pista.
//! - Mientras graba hay una pastilla con el tiempo y «Detener», que no sale en el video, y un marco
//!   rojo por fuera de la zona.
//!
//! Todo corre en un hilo propio: captura, sonido y la pastilla.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::convertir::medios;
use crate::i18n::tr;

const HZ: u32 = 48_000;
/// El sonido se escribe con este atraso (en muestras): da tiempo a que lleguen los paquetes.
const COLCHON: i64 = HZ as i64 / 10;

static GRABANDO: AtomicBool = AtomicBool::new(false);
static PARAR: AtomicBool = AtomicBool::new(false);
/// Que sonido se graba. Se recuerda hasta cerrar Vantel; el microfono parte apagado.
pub static SONIDO: AtomicBool = AtomicBool::new(true);
pub static MICROFONO: AtomicBool = AtomicBool::new(false);
/// 60 cuadros por segundo en vez de 30.
pub static SESENTA: AtomicBool = AtomicBool::new(false);
/// Al terminar, la grabacion queda como GIF.
pub static GIF: AtomicBool = AtomicBool::new(false);
/// Un circulo donde se hace clic, que si sale en el video.
pub static CLICS: AtomicBool = AtomicBool::new(false);
static PAUSA: AtomicBool = AtomicBool::new(false);

pub fn grabando() -> bool {
    GRABANDO.load(Ordering::SeqCst)
}

pub fn parar() {
    PARAR.store(true, Ordering::SeqCst);
}

/// Al salir de Vantel: un MP4 sin cerrar no se puede abrir, asi que se espera a que termine.
pub fn terminar() {
    parar();
    let t = Instant::now();
    while grabando() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Graba la zona (en pixeles de la pantalla). Si cruza monitores, la parte que cae en el principal de ellos.
pub fn empezar(zona: RECT) {
    if GRABANDO.swap(true, Ordering::SeqCst) {
        return;
    }
    PARAR.store(false, Ordering::SeqCst);
    PAUSA.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        // Que el recorte termine de irse de la pantalla.
        std::thread::sleep(Duration::from_millis(250));
        let dest = destino();
        let (son, mic) = (SONIDO.load(Ordering::Relaxed), MICROFONO.load(Ordering::Relaxed));
        let r = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
            let r = grabar(zona, &dest, son, mic, None);
            SetThreadExecutionState(ES_CONTINUOUS);
            r
        };
        GRABANDO.store(false, Ordering::SeqCst);
        crate::avances::poner(crate::avances::Avance { clave: "grabar".into(), fin: true, ..Default::default() });
        match r {
            Ok(sin_mic) => {
                let dest = if GIF.load(Ordering::Relaxed) { a_gif(&dest) } else { dest };
                let ruta = dest.to_string_lossy().to_string();
                let nota = if sin_mic { format!("{} {ruta}", tr("No se pudo usar el micrófono.")) } else { ruta.clone() };
                crate::notificaciones::notificar_archivo(tr("Grabación guardada"), &nota, &ruta);
                crate::abrir("explorer.exe", &format!("/select,\"{ruta}\""));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&dest);
                crate::notificaciones::notificar_propio(tr("No se pudo grabar la pantalla"), &e.message().to_string());
            }
        }
    });
}

/// La grabacion como GIF. Si no se puede, queda el video.
fn a_gif(video: &Path) -> PathBuf {
    crate::notificaciones::notificar_propio(tr("Grabación"), tr("Convirtiendo a GIF…"));
    let gif = video.with_extension("gif");
    let o = medios::Opciones { salida: medios::Salida::Gif, calidad: 90, lado: 960, desde: 0.0, hasta: 0.0 };
    match medios::convertir(video, &gif, &o, &|_| true) {
        Ok(true) => {
            let _ = std::fs::remove_file(video);
            gif
        }
        _ => video.to_path_buf(),
    }
}

fn destino() -> PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    let videos = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Videos, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        })
    };
    let d = videos.map(PathBuf::from).unwrap_or_else(|| std::env::var("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Videos")).join("Vantel");
    let _ = std::fs::create_dir_all(&d);
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    d.join(format!("{} {:04}-{:02}-{:02} {:02}{:02}{:02}.mp4", tr("Grabación"), t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond))
}

/// La zona dentro de su monitor, con medidas pares y no mas chica de lo que acepta el codificador.
fn ajustar(z: RECT, m: RECT) -> RECT {
    let eje = |a: i32, b: i32, lo: i32, hi: i32| {
        let (a, b) = (a.max(lo), b.min(hi));
        let largo = ((b - a).max(160).min(hi - lo)) & !1;
        let a = a.min(hi - largo).max(lo);
        (a, a + largo)
    };
    let (l, r) = eje(z.left, z.right, m.left, m.right);
    let (t, b) = eje(z.top, z.bottom, m.top, m.bottom);
    RECT { left: l, top: t, right: r, bottom: b }
}

/// Graba hasta que se pida parar (o hasta `limite`). Responde si faltó el microfono pedido.
unsafe fn grabar(zona: RECT, dest: &Path, son: bool, mic: bool, limite: Option<Duration>) -> windows::core::Result<bool> {
    let mon = MonitorFromRect(&zona, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut mi);
    let z = ajustar(zona, mi.rcMonitor);
    let (w, h) = ((z.right - z.left) as u32, (z.bottom - z.top) as u32);
    let fps: u32 = if SESENTA.load(Ordering::Relaxed) { 60 } else { 30 };

    // Tarjeta grafica, compartida entre la captura y el codificador.
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    let (Some(dev), Some(ctx)): (Option<ID3D11Device>, Option<ID3D11DeviceContext>) = (dev, ctx) else { return Err(E_FAIL.into()) };
    let _ = ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);

    medios::empezar();
    let (mut token, mut dm) = (0, None);
    MFCreateDXGIDeviceManager(&mut token, &mut dm)?;
    let dm = dm.ok_or(E_FAIL)?;
    dm.ResetDevice(&dev, token)?;

    // Escritor MP4.
    let mut at = None;
    MFCreateAttributes(&mut at, 4)?;
    let at: IMFAttributes = at.ok_or(E_FAIL)?;
    at.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
    at.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
    at.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
    at.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &dm)?;
    let sal = MFCreateSinkWriterFromURL(&HSTRING::from(dest.as_os_str()), None, &at)?;

    // H.264 llega a 4096 de ancho: mas grande, HEVC.
    let hevc = w > 4096 || h > 2304;
    let t = medios::cuadro(if hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 }, w, h, fps, 1)?;
    let bits = (w as f64 * h as f64 * fps as f64 * 0.08) as u32;
    t.SetUINT32(&MF_MT_AVG_BITRATE, bits.clamp(3_000_000, 40_000_000))?;
    if !hevc {
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, 100)?;
    }
    t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    let pv = sal.AddStream(&t)?;
    let ent = medios::cuadro(&MFVideoFormat_ARGB32, w, h, fps, 1)?;
    sal.SetInputMediaType(pv, &ent, None)?;
    let pa = if son || mic {
        let i = sal.AddStream(&medios::aac(HZ, 2, 90)?)?;
        sal.SetInputMediaType(i, &medios::pcm(HZ, 2)?, None)?;
        Some(i)
    } else {
        None
    };
    sal.BeginWriting()?;

    // Cuadros reutilizables: vuelven solos cuando el codificador los suelta.
    let mut al = std::ptr::null_mut();
    MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut al)?;
    let al = IMFVideoSampleAllocatorEx::from_raw(al);
    al.SetDirectXManager(&dm)?;
    let mut aa = None;
    MFCreateAttributes(&mut aa, 1)?;
    let aa: IMFAttributes = aa.ok_or(E_FAIL)?;
    aa.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32)?;
    al.InitializeSampleAllocatorEx(4, 12, &aa, &ent)?;

    // Captura del monitor.
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = interop.CreateForMonitor(mon)?;
    let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dev.cast::<IDXGIDevice>()?)?.cast()?;
    let tam = item.Size()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, tam)?;
    let sesion: GraphicsCaptureSession = pool.CreateCaptureSession(&item)?;
    // Sin el borde amarillo de Windows, donde deja quitarlo.
    let _ = sesion.SetIsBorderRequired(false);
    sesion.StartCapture()?;
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let mut ultima = None;
    dev.CreateTexture2D(&desc, None, Some(&mut ultima))?;
    let ultima = ultima.ok_or(E_FAIL)?;
    let (cx, cy) = ((z.left - mi.rcMonitor.left) as u32, (z.top - mi.rcMonitor.top) as u32);
    let caja = D3D11_BOX { left: cx, top: cy, front: 0, right: cx + w, bottom: cy + h, back: 1 };

    let entera = z == mi.rcMonitor;
    let pastilla = limite.is_none().then(|| Pastilla::abrir(&z, &mi.rcMonitor, entera));
    let mut anillo = CLICS.load(Ordering::Relaxed).then(|| Anillo::abrir()).flatten();
    let mut fuentes: Vec<Fuente> = Vec::new();
    if son {
        fuentes.push(Fuente::nueva(true));
    }
    if mic {
        fuentes.push(Fuente::nueva(false));
    }

    let mut hay = false;
    let mut ini = Instant::now();
    let espera = Instant::now();
    let mut n: u64 = 0;
    let mut emitido: i64 = 0;
    let paso = 10_000_000 / fps as i64;
    let mut res: windows::core::Result<()> = Ok(());
    while !PARAR.load(Ordering::SeqCst) && limite.is_none_or(|l| !hay || ini.elapsed() < l) {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // El cuadro mas nuevo. Si nada cambio en pantalla no llega ninguno y se repite el ultimo.
        while let Ok(f) = pool.TryGetNextFrame() {
            let tex: ID3D11Texture2D = f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            ctx.CopySubresourceRegion(&ultima, 0, 0, 0, 0, &tex, 0, Some(&caja));
            if !hay {
                hay = true;
                ini = Instant::now();
            }
        }
        if !hay {
            if espera.elapsed() > Duration::from_secs(5) {
                res = Err(E_FAIL.into());
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        if let Some(a) = anillo.as_mut() {
            a.seguir();
        }
        // En pausa el reloj se corre: lo grabado sigue pegado a lo anterior.
        if PAUSA.load(Ordering::SeqCst) {
            let t = Instant::now();
            std::thread::sleep(Duration::from_millis(20));
            for f in fuentes.iter_mut() {
                f.leer(0, 0);
                f.cola.clear();
            }
            ini += t.elapsed();
            continue;
        }
        // Sin cuadros libres el codificador va atrasado: se salta este y sigue.
        if let Ok(m) = al.AllocateSample() {
            let r = (|| -> windows::core::Result<()> {
                let b = m.GetBufferByIndex(0)?;
                let db: IMFDXGIBuffer = b.cast()?;
                let mut p = std::ptr::null_mut();
                db.GetResource(&ID3D11Texture2D::IID, &mut p)?;
                let tex = ID3D11Texture2D::from_raw(p);
                ctx.CopySubresourceRegion(&tex, db.GetSubresourceIndex()?, 0, 0, 0, &ultima, 0, None);
                b.SetCurrentLength(w * h * 4)?;
                m.SetSampleTime(n as i64 * paso)?;
                m.SetSampleDuration(paso)?;
                sal.WriteSample(pv, &m)
            })();
            if r.is_err() {
                res = r;
                break;
            }
        }
        if let Some(pa) = pa {
            let ahora = (ini.elapsed().as_secs_f64() * HZ as f64) as i64;
            for f in fuentes.iter_mut() {
                f.leer(ahora, emitido);
            }
            if let Err(e) = sonido(&sal, pa, &mut fuentes, &mut emitido, ahora - COLCHON) {
                res = Err(e);
                break;
            }
        }
        if let Some(p) = &pastilla {
            let s = ini.elapsed().as_secs();
            p.tiempo(s);
            crate::avances::poner(crate::avances::Avance { clave: "grabar".into(), app: "--grabar".into(), titulo: crate::i18n::tr("Grabando la pantalla").into(), detalle: format!("{}:{:02}", s / 60, s % 60), ..Default::default() });
        }
        // El cuadro siguiente, segun el reloj (si se atraso, no intenta recuperar los perdidos).
        n = (n + 1).max((ini.elapsed().as_secs_f64() * fps as f64) as u64);
        let toca = ini + Duration::from_secs_f64(n as f64 / fps as f64);
        std::thread::sleep(toca.saturating_duration_since(Instant::now()));
    }
    drop(pastilla);
    let _ = sesion.Close();
    let _ = pool.Close();
    if let (Some(pa), true) = (pa, hay && res.is_ok()) {
        let fin = n as i64 * HZ as i64 / fps as i64;
        for f in fuentes.iter_mut() {
            f.leer((ini.elapsed().as_secs_f64() * HZ as f64) as i64, emitido);
        }
        res = sonido(&sal, pa, &mut fuentes, &mut emitido, fin);
    }
    let cierre = sal.Finalize();
    res.and(cierre)?;
    Ok(fuentes.iter().any(|f| !f.salida && !f.sirvio))
}

/// Mezcla y escribe el sonido hasta la muestra `hasta`.
unsafe fn sonido(sal: &IMFSinkWriter, pista: u32, fuentes: &mut [Fuente], emitido: &mut i64, hasta: i64) -> windows::core::Result<()> {
    let n = hasta - *emitido;
    if n <= 0 {
        return Ok(());
    }
    let mut mezcla = vec![0i32; n as usize * 2];
    for f in fuentes.iter_mut() {
        let k = mezcla.len().min(f.cola.len());
        for (m, v) in mezcla.iter_mut().zip(f.cola.drain(..k)) {
            *m += v as i32;
        }
    }
    let bytes: Vec<u8> = mezcla.iter().flat_map(|v| ((*v).clamp(-32768, 32767) as i16).to_le_bytes()).collect();
    let b = MFCreateMemoryBuffer(bytes.len() as u32)?;
    let mut p = std::ptr::null_mut();
    b.Lock(&mut p, None, None)?;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    b.Unlock()?;
    b.SetCurrentLength(bytes.len() as u32)?;
    let m = MFCreateSample()?;
    m.AddBuffer(&b)?;
    let t = |x: i64| x * 10_000_000 / HZ as i64;
    m.SetSampleTime(t(*emitido))?;
    m.SetSampleDuration(t(hasta) - t(*emitido))?;
    sal.WriteSample(pista, &m)?;
    *emitido = hasta;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Sonido
// ---------------------------------------------------------------------------------------------

/// Lo que se escucha (`salida`) o el microfono, en 48 kHz estereo.
struct Fuente {
    salida: bool,
    abierto: Option<(IAudioClient, IAudioCaptureClient)>,
    id: Option<String>,
    revisado: Instant,
    /// Alguna vez se pudo abrir.
    sirvio: bool,
    /// Muestras (izquierda y derecha) por escribir: la primera va en el punto ya emitido.
    cola: VecDeque<i16>,
}

impl Fuente {
    unsafe fn nueva(salida: bool) -> Self {
        let mut f = Self { salida, abierto: None, id: None, revisado: Instant::now(), sirvio: false, cola: VecDeque::new() };
        f.conectar();
        f
    }

    fn dispositivo(&self) -> windows::core::Result<(IMMDevice, Option<String>)> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let d = e.GetDefaultAudioEndpoint(if self.salida { eRender } else { eCapture }, eConsole)?;
            let id = d.GetId().ok().and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
            Ok((d, id))
        }
    }

    unsafe fn conectar(&mut self) {
        self.revisado = Instant::now();
        self.abierto = (|| -> windows::core::Result<_> {
            let (d, id) = self.dispositivo()?;
            let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
            let f = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: HZ, nAvgBytesPerSec: HZ * 4, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
            let mut fl = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if self.salida {
                fl |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, fl, 5_000_000, 0, &f, None)?;
            let cap: IAudioCaptureClient = c.GetService()?;
            c.Start()?;
            self.id = id;
            Ok((c, cap))
        })()
        .ok();
        self.sirvio |= self.abierto.is_some();
    }

    /// Pasa a la cola lo que haya llegado. `ahora` y `emitido` van en muestras desde el inicio.
    unsafe fn leer(&mut self, ahora: i64, emitido: i64) {
        // Se desconecto, o ahora suena por otro lado (audifonos): se sigue desde ahi.
        if self.revisado.elapsed() > Duration::from_secs(2) {
            self.revisado = Instant::now();
            if self.abierto.is_none() || self.dispositivo().is_ok_and(|(_, id)| id != self.id) {
                self.conectar();
            }
        }
        let Some((_, cap)) = &self.abierto else { return };
        let mut v: Vec<i16> = Vec::new();
        let vivo = loop {
            match cap.GetNextPacketSize() {
                Ok(0) => break true,
                Err(_) => break false,
                Ok(_) => {}
            }
            let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
            if cap.GetBuffer(&mut p, &mut n, &mut fl, None, None).is_err() {
                break false;
            }
            if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                v.resize(v.len() + n as usize * 2, 0);
            } else {
                v.extend_from_slice(std::slice::from_raw_parts(p as *const i16, n as usize * 2));
            }
            let _ = cap.ReleaseBuffer(n);
        };
        if !vivo {
            self.abierto = None;
        }
        if !v.is_empty() {
            let salto = calzar(ahora, emitido, self.cola.len() as i64 / 2, v.len() as i64 / 2);
            if salto > 0 {
                self.cola.extend(std::iter::repeat_n(0, salto as usize * 2));
            }
            self.cola.extend(&v[((-salto).max(0) as usize * 2).min(v.len())..]);
        }
    }
}

/// Windows no manda nada mientras no suena nada: al volver el sonido hay que ponerlo en su momento.
/// Positivo: muestras de silencio que faltan antes. Negativo: muestras que sobran.
fn calzar(ahora: i64, emitido: i64, en_cola: i64, llegan: i64) -> i64 {
    let dif = (ahora - llegan) - (emitido + en_cola);
    if dif > HZ as i64 / 20 || dif < -(HZ as i64) / 10 {
        dif
    } else {
        0
    }
}

// ---------------------------------------------------------------------------------------------
// Pastilla y marco
// ---------------------------------------------------------------------------------------------

struct Pastilla {
    hwnd: HWND,
    marco: HWND,
}

thread_local! {
    /// (texto del tiempo, mouse encima)
    static TIEMPO: RefCell<String> = const { RefCell::new(String::new()) };
}

const ROJO: COLORREF = COLORREF(0x00303BFF);

impl Pastilla {
    unsafe fn abrir(z: &RECT, m: &RECT, entera: bool) -> Self {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_pastilla), hInstance: hinst.into(), lpszClassName: w!("VantelGrabando"), hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_marco), hInstance: hinst.into(), lpszClassName: w!("VantelGrabandoMarco"), hbrBackground: CreateSolidBrush(ROJO), ..Default::default() };
        RegisterClassW(&wc);
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(ex, w!("VantelGrabando"), PCWSTR::null(), WS_POPUP, m.left, m.top, 10, 10, None, None, hinst, None).unwrap_or_default();
        let s = GetDpiForWindow(hwnd) as f32 / 96.0;
        let (pw, ph) = ((222.0 * s) as i32, (38.0 * s) as i32);
        // Debajo de la zona si cabe; si no, abajo al centro por dentro.
        let aire = (12.0 * s) as i32;
        let y = if !entera && z.bottom + aire + ph < m.bottom { z.bottom + aire } else { z.bottom - ph - aire * 6 };
        let x = ((z.left + z.right - pw) / 2).clamp(m.left, (m.right - pw).max(m.left));
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y.max(m.top), pw, ph, SWP_NOACTIVATE);
        let _ = SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, pw + 1, ph + 1, ph, ph), false);
        // No sale en el video. Donde Windows no sabe hacerlo, se queda a la vista igual.
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        TIEMPO.with(|t| *t.borrow_mut() = "0:00".into());
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut marco = HWND::default();
        if !entera {
            let g = (3.0 * s).max(2.0) as i32;
            let (mw, mh) = (z.right - z.left + g * 2, z.bottom - z.top + g * 2);
            marco = CreateWindowExW(ex | WS_EX_TRANSPARENT | WS_EX_LAYERED, w!("VantelGrabandoMarco"), PCWSTR::null(), WS_POPUP, z.left - g, z.top - g, mw, mh, None, None, hinst, None).unwrap_or_default();
            let _ = SetLayeredWindowAttributes(marco, COLORREF(0), 255, LWA_ALPHA);
            let fuera = CreateRectRgn(0, 0, mw, mh);
            let dentro = CreateRectRgn(g, g, mw - g, mh - g);
            let _ = CombineRgn(fuera, fuera, dentro, RGN_DIFF);
            let _ = DeleteObject(dentro);
            let _ = SetWindowRgn(marco, fuera, false);
            let _ = SetWindowDisplayAffinity(marco, WDA_EXCLUDEFROMCAPTURE);
            let _ = ShowWindow(marco, SW_SHOWNOACTIVATE);
        }
        Self { hwnd, marco }
    }

    unsafe fn tiempo(&self, s: u64) {
        let t = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
        if TIEMPO.with(|v| *v.borrow() != t) {
            TIEMPO.with(|v| *v.borrow_mut() = t);
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }
}

impl Drop for Pastilla {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.marco.is_invalid() {
                let _ = DestroyWindow(self.marco);
            }
        }
    }
}

/// El circulo que muestra los clics. Es una ventana normal: por eso sale en el video.
struct Anillo {
    hwnd: HWND,
    lado: i32,
    hasta: Option<Instant>,
}

impl Anillo {
    unsafe fn abrir() -> Option<Self> {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_marco), hInstance: hinst.into(), lpszClassName: w!("VantelGrabandoClic"), hbrBackground: CreateSolidBrush(COLORREF(0x0000D7FF)), ..Default::default() };
        RegisterClassW(&wc);
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let hwnd = CreateWindowExW(ex, w!("VantelGrabandoClic"), PCWSTR::null(), WS_POPUP, 0, 0, 10, 10, None, None, hinst, None).ok()?;
        let lado = (44.0 * GetDpiForWindow(hwnd) as f32 / 96.0) as i32;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 130, LWA_ALPHA);
        let _ = SetWindowRgn(hwnd, CreateEllipticRgn(0, 0, lado + 1, lado + 1), false);
        Some(Self { hwnd, lado, hasta: None })
    }

    unsafe fn seguir(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
        if [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) != 0) {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, p.x - self.lado / 2, p.y - self.lado / 2, self.lado, self.lado, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            self.hasta = Some(Instant::now() + Duration::from_millis(220));
        } else if self.hasta.take_if(|t| Instant::now() > *t).is_some() {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for Anillo {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn proc_marco(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe extern "system" fn proc_pastilla(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            // El boton de pausa esta entre el tiempo y «Detener».
            let x = (lp.0 & 0xFFFF) as i16 as f32 / (r.bottom as f32 / 38.0);
            if lp.0 != 0 && (76.0..108.0).contains(&x) {
                PAUSA.fetch_xor(true, Ordering::SeqCst);
                let _ = InvalidateRect(hwnd, None, false);
            } else {
                parar();
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            pintar(dc, r);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn pintar(dc: HDC, r: RECT) {
    let s = r.bottom as f32 / 38.0;
    let px = |v: f32| (v * s) as i32;
    let fondo = CreateSolidBrush(COLORREF(0x001C1C1C));
    FillRect(dc, &r, fondo);
    let _ = DeleteObject(fondo);
    let rojo = CreateSolidBrush(ROJO);
    let (va, vp) = (SelectObject(dc, rojo), SelectObject(dc, GetStockObject(NULL_PEN)));
    let _ = Ellipse(dc, px(16.0), px(14.0), px(27.0), px(25.0));
    // Boton rojo con «Detener».
    let boton = RECT { left: px(112.0), top: px(5.0), right: r.right - px(5.0), bottom: r.bottom - px(5.0) };
    let _ = RoundRect(dc, boton.left, boton.top, boton.right + 1, boton.bottom + 1, boton.bottom - boton.top, boton.bottom - boton.top);
    // Pausa (dos barras) o seguir (triangulo).
    SelectObject(dc, GetStockObject(WHITE_BRUSH));
    if PAUSA.load(Ordering::SeqCst) {
        let _ = Polygon(dc, &[POINT { x: px(88.0), y: px(12.0) }, POINT { x: px(88.0), y: px(26.0) }, POINT { x: px(99.0), y: px(19.0) }]);
    } else {
        let _ = Rectangle(dc, px(87.0), px(12.0), px(92.0), px(26.0));
        let _ = Rectangle(dc, px(95.0), px(12.0), px(100.0), px(26.0));
    }
    SelectObject(dc, vp);
    SelectObject(dc, va);
    let _ = DeleteObject(rojo);
    let f = CreateFontW(-px(13.0), 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe UI"));
    let vf = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0x00FFFFFF));
    let pone = |t: &str, mut r: RECT, fl: DRAW_TEXT_FORMAT| {
        let mut u: Vec<u16> = t.encode_utf16().collect();
        DrawTextW(dc, &mut u, &mut r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | fl);
    };
    pone(&TIEMPO.with(|t| t.borrow().clone()), RECT { left: px(34.0), top: 0, right: px(84.0), bottom: r.bottom }, DT_LEFT);
    pone(tr("Detener"), boton, DT_CENTER);
    SelectObject(dc, vf);
    let _ = DeleteObject(f);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn zona_dentro_del_monitor() {
        let m = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let z = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        assert_eq!(ajustar(z(-1920, 0, 0, 1080), m), m);
        assert_eq!(ajustar(z(-1000, 10, -499, 511), m), z(-1000, 10, -500, 510));
        // Muy chica o pegada al borde: crece sin salirse.
        assert_eq!(ajustar(z(-20, 1070, 50, 1090), m), z(-160, 920, 0, 1080));
    }

    #[test]
    fn sonido_en_su_momento() {
        // Tras un segundo en silencio llegan 10 ms: se rellena lo que falta.
        assert_eq!(calzar(48_000, 43_200, 0, 480), 4_320);
        // Paquetes seguidos: nada que corregir.
        assert_eq!(calzar(48_000, 43_200, 4_400, 480), 0);
        assert!(calzar(48_000, 48_000, 9_600, 480) < 0);
    }

    /// La pastilla, el recorte en modo video y una grabacion completa detenida con un clic:
    /// VANTEL_FOTOS=<carpeta> cargo test foto_de_grabar -- --ignored
    #[test]
    #[ignore]
    fn foto_de_grabar() {
        let Some(sale) = std::env::var_os("VANTEL_FOTOS").map(PathBuf::from) else { return };
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            TIEMPO.with(|t| *t.borrow_mut() = "12:34".into());
            crate::recorte::foto(&sale.join("pastilla.png"), 333, 57, |dc| pintar(dc, RECT { left: 0, top: 0, right: 333, bottom: 57 }));
            crate::recorte::foto_video(&sale.join("recorte.png"));

            let p = sale.join("clic.mp4");
            GRABANDO.store(true, Ordering::SeqCst);
            let t = std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(3));
                let h = FindWindowW(w!("VantelGrabando"), None).unwrap();
                let mut a = 0;
                let _ = GetWindowDisplayAffinity(h, &mut a);
                let _ = PostMessageW(h, WM_LBUTTONUP, WPARAM(0), LPARAM(0));
                a
            });
            let zona = RECT { left: 100, top: 100, right: 900, bottom: 600 };
            assert!(!grabar(zona, &p, true, true, None).unwrap(), "sin microfono");
            assert_eq!(t.join().unwrap(), WDA_EXCLUDEFROMCAPTURE.0);
            assert!(FindWindowW(w!("VantelGrabando"), None).is_err());
            GRABANDO.store(false, Ordering::SeqCst);
        }
    }

    /// Graba de verdad 4 segundos: `cargo test graba_de_verdad -- --ignored`.
    #[test]
    #[ignore]
    fn graba_de_verdad() {
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let dir = PathBuf::from(std::env::var("VANTEL_PRUEBA").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string()));
            let entera = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
            for (n, z) in [("entera.mp4", entera), ("zona.mp4", RECT { left: 101, top: 57, right: 902, bottom: 558 })] {
                let p = dir.join(n);
                grabar(z, &p, true, false, Some(Duration::from_secs(4))).unwrap();
                assert!(std::fs::metadata(&p).unwrap().len() > 10_000);
                let o = medios::Opciones { salida: medios::Salida::Png, calidad: 90, lado: 0, desde: 2.0, hasta: 0.0 };
                let _ = medios::convertir(&p, &p.with_extension("png"), &o, &|_| true);
                let _ = medios::convertir(&p, &p.with_extension("wav"), &medios::Opciones { salida: medios::Salida::Wav, desde: 0.0, ..o }, &|_| true);
            }
        }
    }
}

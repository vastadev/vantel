#![allow(non_snake_case)]
//! Volumen de salida y del microfono (Core Audio).

use windows::core::GUID;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Control de volumen del dispositivo predeterminado. El notch lo consulta varias veces por segundo
/// y crearlo cada vez era caro: se recuerda dos segundos (por si cambia el dispositivo).
fn control(flujo: EDataFlow) -> Option<IAudioEndpointVolume> {
    type Visto = Option<(std::time::Instant, IAudioEndpointVolume)>;
    thread_local!(static VISTOS: std::cell::RefCell<[Visto; 2]> = const { std::cell::RefCell::new([None, None]) });
    let i = (flujo == eCapture) as usize;
    if let Some(c) = VISTOS.with(|v| v.borrow()[i].as_ref().filter(|x| x.0.elapsed().as_secs() < 2).map(|x| x.1.clone())) {
        return Some(c);
    }
    let c = control_nuevo(flujo);
    VISTOS.with(|v| v.borrow_mut()[i] = c.clone().map(|c| (std::time::Instant::now(), c)));
    c
}

fn control_nuevo(flujo: EDataFlow) -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let d = e.GetDefaultAudioEndpoint(flujo, eConsole).ok()?;
        d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

/// Id de la salida de sonido predeterminada (para notar cuando cambia).
pub fn id_salida() -> Option<String> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let d = e.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let p = d.GetId().ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Espera (hasta `segundos`) a que la salida predeterminada deje de ser `antes` y le pone `volumen`.
/// Asi un audifono Bluetooth recien conectado no llega al 100 % (trae su propio volumen).
pub fn mantener_volumen(antes: Option<String>, volumen: f32, segundos: u32) {
    for _ in 0..segundos * 4 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let ahora = id_salida();
        if ahora.is_some() && ahora != antes {
            // Algunos audifonos reajustan su volumen al terminar de conectarse: se pone dos veces.
            std::thread::sleep(std::time::Duration::from_millis(400));
            fijar(false, volumen);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            fijar(false, volumen);
            return;
        }
    }
}

/// (volumen 0-100, silenciado). None si no hay dispositivo.
pub fn leer(microfono: bool) -> Option<(f32, bool)> {
    let c = control(if microfono { eCapture } else { eRender })?;
    unsafe {
        let v = c.GetMasterVolumeLevelScalar().ok()?;
        let m = c.GetMute().ok()?.as_bool();
        Some((v * 100.0, m))
    }
}

pub fn fijar(microfono: bool, valor: f32) {
    if let Some(c) = control(if microfono { eCapture } else { eRender }) {
        unsafe {
            let _ = c.SetMasterVolumeLevelScalar((valor / 100.0).clamp(0.0, 1.0), &GUID::zeroed());
            if valor > 0.0 {
                let _ = c.SetMute(false, &GUID::zeroed());
            }
        }
    }
}

pub fn alternar_silencio(microfono: bool) {
    if let Some(c) = control(if microfono { eCapture } else { eRender }) {
        unsafe {
            if let Ok(m) = c.GetMute() {
                let _ = c.SetMute(!m.as_bool(), &GUID::zeroed());
            }
        }
    }
}

use windows::core::{interface, Interface, IUnknown, IUnknown_Vtbl, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::System::Com::STGM_READ;

/// Interfaz no documentada (pero estable desde Windows 7) para cambiar el dispositivo predeterminado.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, a: PCWSTR, b: *mut *mut core::ffi::c_void) -> HRESULT;
    fn GetDeviceFormat(&self, a: PCWSTR, b: i32, c: *mut *mut core::ffi::c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, a: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, a: PCWSTR, b: *mut core::ffi::c_void, c: *mut core::ffi::c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, a: PCWSTR, b: i32, c: *mut i64, d: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, a: PCWSTR, b: *mut i64) -> HRESULT;
    fn GetShareMode(&self, a: PCWSTR, b: *mut core::ffi::c_void) -> HRESULT;
    fn SetShareMode(&self, a: PCWSTR, b: *mut core::ffi::c_void) -> HRESULT;
    fn GetPropertyValue(&self, a: PCWSTR, b: *const core::ffi::c_void, c: *mut core::ffi::c_void) -> HRESULT;
    fn SetPropertyValue(&self, a: PCWSTR, b: *const core::ffi::c_void, c: *mut core::ffi::c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, a: PCWSTR, b: i32) -> HRESULT;
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[derive(Clone)]
pub struct Dispositivo {
    pub id: String,
    pub nombre: String,
    pub predeterminado: bool,
}

/// Dispositivos activos de salida (o de entrada si `microfono`).
pub fn dispositivos(microfono: bool) -> Vec<Dispositivo> {
    let flujo = if microfono { eCapture } else { eRender };
    let mut v = Vec::new();
    unsafe {
        let Ok(e) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return v };
        let defecto = e.GetDefaultAudioEndpoint(flujo, eConsole).ok().and_then(|d| d.GetId().ok()).map(|p| p.to_string().unwrap_or_default()).unwrap_or_default();
        let Ok(col) = e.EnumAudioEndpoints(flujo, DEVICE_STATE_ACTIVE) else { return v };
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(d) = col.Item(i) else { continue };
            let id = d.GetId().ok().and_then(|p| p.to_string().ok()).unwrap_or_default();
            let nombre = d
                .OpenPropertyStore(STGM_READ)
                .ok()
                .and_then(|ps| ps.GetValue(&PKEY_Device_FriendlyName).ok())
                .map(|pv| pv.to_string())
                .unwrap_or_else(|| crate::i18n::tr("Dispositivo").into());
            v.push(Dispositivo { predeterminado: id == defecto, id, nombre });
        }
    }
    v
}

/// Usa este dispositivo como predeterminado para todo (sonidos, multimedia y comunicaciones).
pub fn elegir(id: &str) {
    // El volumen sigue igual al cambiar de salida (si no, cada una trae el suyo, a veces 100 %).
    if let (Some((vol, _)), Some(antes)) = (leer(false), id_salida()) {
        if antes != id {
            let antes = Some(antes);
            std::thread::spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                }
                mantener_volumen(antes, vol, 3);
            });
        }
    }
    unsafe {
        let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) else { return };
        let w: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        for rol in [eConsole, eMultimedia, eCommunications] {
            let _ = p.SetDefaultEndpoint(PCWSTR(w.as_ptr()), rol);
        }
    }
}

/// Medidor de nivel del sonido que esta saliendo (0 a 1).
pub struct Medidor(Option<IAudioMeterInformation>, u32);

impl Medidor {
    pub fn new() -> Self {
        Self(None, 0)
    }

    pub fn nivel(&mut self) -> f32 {
        // Vuelve a buscar el dispositivo cada ~5 s por si cambio el predeterminado.
        self.1 = self.1.wrapping_add(1);
        if self.0.is_none() || self.1 % 125 == 0 {
            self.0 = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .ok()
                    .and_then(|e| e.GetDefaultAudioEndpoint(eRender, eConsole).ok())
                    .and_then(|d| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok())
            };
        }
        self.0.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0)
    }
}

use windows::Win32::Media::Audio::{IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume};

#[derive(Clone)]
#[allow(dead_code)]
pub struct Sesion {
    pub pid: u32,
    pub nombre: String,
    pub volumen: f32,
    pub mudo: bool,
}

fn nombre_pid(pid: u32) -> String {
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return crate::i18n::fmt("Proceso {}", &[&pid]) };
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(p);
        if !ok {
            return crate::i18n::fmt("Proceso {}", &[&pid]);
        }
        let ruta = String::from_utf16_lossy(&buf[..n as usize]);
        let base = ruta.rsplit('\\').next().unwrap_or(&ruta).trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        let mut c = base.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

fn controles_sesion() -> Vec<(u32, ISimpleAudioVolume)> {
    let mut v = Vec::new();
    unsafe {
        let Some(d) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok().and_then(|e| e.GetDefaultAudioEndpoint(eRender, eConsole).ok()) else { return v };
        let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return v };
        let Ok(en) = m.GetSessionEnumerator() else { return v };
        for i in 0..en.GetCount().unwrap_or(0) {
            let Ok(c) = en.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
            if c2.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK {
                continue;
            }
            let pid = c2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            if let Ok(vol) = c.cast::<ISimpleAudioVolume>() {
                v.push((pid, vol));
            }
        }
    }
    v
}

/// Apps que tienen sonido en la salida actual, con su volumen propio.
pub fn sesiones() -> Vec<Sesion> {
    let mut v: Vec<Sesion> = Vec::new();
    for (pid, vol) in controles_sesion() {
        let (volumen, mudo) = unsafe { (vol.GetMasterVolume().unwrap_or(1.0) * 100.0, vol.GetMute().map(|b| b.as_bool()).unwrap_or(false)) };
        let nombre = nombre_pid(pid);
        if !v.iter().any(|s| s.nombre == nombre) {
            v.push(Sesion { pid, nombre, volumen, mudo });
        }
    }
    v
}

/// Cambia el volumen de todas las sesiones de la app con este nombre.
pub fn fijar_app(nombre: &str, valor: f32) {
    for (pid, vol) in controles_sesion() {
        if nombre_pid(pid) == nombre {
            unsafe {
                let _ = vol.SetMasterVolume((valor / 100.0).clamp(0.0, 1.0), &GUID::zeroed());
                if valor > 0.0 {
                    let _ = vol.SetMute(false, &GUID::zeroed());
                }
            }
        }
    }
}

pub fn silenciar_app(nombre: &str) {
    let mut estado: Option<bool> = None;
    for (pid, vol) in controles_sesion() {
        if nombre_pid(pid) == nombre {
            unsafe {
                let m = *estado.get_or_insert_with(|| !vol.GetMute().map(|b| b.as_bool()).unwrap_or(false));
                let _ = vol.SetMute(m, &GUID::zeroed());
            }
        }
    }
}


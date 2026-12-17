//! Lectura del estado del equipo: CPU, GPU (cualquier marca), RAM, disco del sistema,
//! planes de energia y bateria. Solo APIs de Windows, sin programas externos.

use windows::core::{w, GUID, HSTRING};
use windows::Win32::Foundation::{FILETIME, HLOCAL, LocalFree, ERROR_SUCCESS};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use std::collections::VecDeque;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::HKEY;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone)]
pub struct Plan {
    pub guid: GUID,
    pub nombre: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum TipoPlan {
    Ahorro,
    Equilibrado,
    Rendimiento,
}

#[derive(Clone, Default)]
pub struct Disco {
    pub letra: String,
    pub nombre: String,
    pub total_gb: f32,
    pub libre_gb: f32,
    pub tipo: u32,
}

pub const HISTORIAL: usize = 60;

#[derive(Default, Clone)]
pub struct Datos {
    pub hist_cpu: VecDeque<f32>,
    pub hist_gpu: VecDeque<f32>,
    pub hist_ram: VecDeque<f32>,
    pub cpu_nombre: String,
    pub nucleos: usize,
    pub gpu_nombre: String,
    pub vram_gb: f32,
    pub ram_total_gb: f32,
    pub discos: Vec<Disco>,
    pub bateria_min: Option<u32>,
    pub cpu_ghz: f32,
    pub cpu_base_mhz: u32,
    pub vram_usada_gb: f32,
    pub idioma_corto: String,
    pub idioma_largo: String,
    pub nucleos_fisicos: usize,
    pub l3_mb: f32,
    pub procesos: u32,
    pub subprocesos: u32,
    pub ram_cache_gb: f32,
    pub comprometida_gb: f32,
    pub comprometida_max_gb: f32,
    pub encendido_s: u64,
    pub gpu_fabricante: String,
    pub gpu_driver: String,
    pub vram_compartida_gb: f32,
    pub vram_compartida_usada_gb: f32,
    pub gpu_decodif: f32,
    pub gpu_codif: f32,
    pub gpu_copia: f32,
    pub ram_tipo: String,
    pub ram_mts: u32,
    pub ram_mts_config: u32,
    pub ram_modulos: Vec<String>,
    pub ram_ranuras: u32,
    pub cpu: f32,
    pub gpu: Option<f32>,
    pub ram_pct: f32,
    pub ram_usada_gb: f32,
    pub disco_letra: String,
    pub disco_pct: f32,
    pub bateria: Option<(u8, bool)>,
    pub planes: Vec<Plan>,
    pub plan_activo: Option<GUID>,
    /// Temperaturas en °C (None si el equipo no las informa).
    pub cpu_temp: Option<f32>,
    pub gpu_temp: Option<f32>,
}

pub struct Sistema {
    pub d: Datos,
    prev: Option<(u64, u64, u64)>,
    pdh: Option<Pdh>,
    ticks: u32,
    pub red: crate::red::Red,
    pub volumen: Option<(f32, bool)>,
    pub mic: Option<(f32, bool)>,
}

struct Pdh {
    q: isize,
    /// Consulta aparte para la tarjeta grafica: Windows la arma por cada proceso que la usa.
    q_gpu: isize,
    gpu: Option<isize>,
    vram: Option<isize>,
    rendimiento: Option<isize>,
    compartida: Option<isize>,
    decodif: Option<isize>,
    codif: Option<isize>,
    copia: Option<isize>,
    temp: Option<isize>,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Quien mira la tarjeta grafica: 2 = hay un panel abierto, 1 = solo el widget, 0 = nadie.
pub static INTERES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// Ultima medicion hecha en segundo plano: (datos, volumen, microfono).
pub type Muestra = std::sync::Arc<std::sync::Mutex<Option<(Datos, Option<(f32, bool)>, Option<(f32, bool)>)>>>;

/// Mide el equipo cada segundo en otro hilo. Leer la GPU, las temperaturas, el audio, los
/// planes de energia y los discos tomaba de 20 a 200 ms y trababa la barra y el dock.
pub fn medir_en_segundo_plano() -> Muestra {
    let m: Muestra = Default::default();
    let m2 = m.clone();
    crate::hilo("mediciones", move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let mut s = Sistema::new();
        loop {
            s.actualizar();
            if let Ok(mut g) = m2.lock() {
                *g = Some((s.d.clone(), s.volumen, s.mic));
            }
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
    });
    m
}

impl Sistema {
    /// Para el hilo principal: sus datos los trae cada segundo el hilo de fondo
    /// (`medir_en_segundo_plano`), asi que no repite la lectura del hardware al arrancar.
    pub fn liviano() -> Self {
        Self { d: Datos::default(), prev: None, pdh: None, ticks: 0, red: crate::red::Red::new(), volumen: None, mic: None }
    }

    pub fn new() -> Self {
        let mut s = Self { d: Datos::default(), prev: None, pdh: abrir_pdh(), ticks: 0, red: crate::red::Red::new(), volumen: None, mic: None };
        s.d.cpu_base_mhz = mhz_base();
        let (f, l3) = topologia();
        s.d.nucleos_fisicos = f;
        s.d.l3_mb = l3;
        s.d.disco_letra = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        s.d.cpu_nombre = nombre_cpu();
        s.d.nucleos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
        if let Some(g) = gpu_info() {
            s.d.gpu_nombre = g.0;
            s.d.vram_gb = g.1;
            s.d.vram_compartida_gb = g.2;
            s.d.gpu_fabricante = g.3;
            s.d.gpu_driver = g.4;
        }
        let r = ram_info();
        s.d.ram_tipo = r.0;
        s.d.ram_mts = r.1;
        s.d.ram_mts_config = r.2;
        s.d.ram_modulos = r.3;
        s.d.ram_ranuras = r.4;
        s.actualizar();
        s
    }

    pub fn actualizar(&mut self) {
        unsafe {
            let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
                let (i, k, u) = (ft(i), ft(k), ft(u));
                if let Some((pi, pk, pu)) = self.prev {
                    let total = (k - pk) + (u - pu);
                    if total > 0 {
                        self.d.cpu = (100.0 * (1.0 - (i - pi) as f32 / total as f32)).clamp(0.0, 100.0);
                    }
                }
                self.prev = Some((i, k, u));
            }

            let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() {
                self.d.ram_pct = m.dwMemoryLoad as f32;
                self.d.ram_usada_gb = (m.ullTotalPhys - m.ullAvailPhys) as f32 / 1_073_741_824.0;
                self.d.ram_total_gb = m.ullTotalPhys as f32 / 1_073_741_824.0;
            }

            if let Some(p) = &self.pdh {
                let cada = match INTERES.load(std::sync::atomic::Ordering::Relaxed) {
                    2 => 1,
                    1 => 3,
                    _ => 15,
                };
                if self.ticks % cada == 0 && PdhCollectQueryData(p.q_gpu) == 0 {
                    self.d.gpu = p.gpu.and_then(|c| sumar(c)).map(|v| (v as f32).clamp(0.0, 100.0));
                    if let Some(v) = p.vram.and_then(|c| sumar(c)) {
                        self.d.vram_usada_gb = (v / 1_073_741_824.0) as f32;
                    }
                    if let Some(v) = p.compartida.and_then(|c| sumar(c)) {
                        self.d.vram_compartida_usada_gb = (v / 1_073_741_824.0) as f32;
                    }
                    let pct = |c: Option<isize>| c.and_then(|c| sumar(c)).map(|v| (v as f32).clamp(0.0, 100.0)).unwrap_or(0.0);
                    self.d.gpu_decodif = pct(p.decodif);
                    self.d.gpu_codif = pct(p.codif);
                    self.d.gpu_copia = pct(p.copia);
                }
                if PdhCollectQueryData(p.q) == 0 {
                    self.d.cpu_temp = p.temp.and_then(maximo).and_then(crate::temperatura::cpu_desde_kelvin_decimas);
                    if let Some(v) = p.rendimiento.and_then(|c| sumar(c)) {
                        self.d.cpu_ghz = (v as f32 / 100.0) * self.d.cpu_base_mhz as f32 / 1000.0;
                    }
                }
            }
            self.red.actualizar();
            self.d.gpu_temp = crate::temperatura::gpu();
            let mut pi = windows::Win32::System::ProcessStatus::PERFORMANCE_INFORMATION::default();
            if windows::Win32::System::ProcessStatus::GetPerformanceInfo(&mut pi, std::mem::size_of_val(&pi) as u32).is_ok() {
                let gb = |p: usize| (p as f64 * pi.PageSize as f64 / 1_073_741_824.0) as f32;
                self.d.procesos = pi.ProcessCount;
                self.d.subprocesos = pi.ThreadCount;
                self.d.ram_cache_gb = gb(pi.SystemCache);
                self.d.comprometida_gb = gb(pi.CommitTotal);
                self.d.comprometida_max_gb = gb(pi.CommitLimit);
            }
            self.d.encendido_s = windows::Win32::System::SystemInformation::GetTickCount64() / 1000;
            self.volumen = crate::audio::leer(false);
            self.mic = crate::audio::leer(true);
            let (c, l) = idioma_actual();
            self.d.idioma_corto = c;
            self.d.idioma_largo = l;

            let mut ps = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut ps).is_ok() {
                self.d.bateria = if ps.BatteryFlag & 128 != 0 || ps.BatteryFlag == 255 || ps.BatteryLifePercent > 100 {
                    None
                } else {
                    Some((ps.BatteryLifePercent, ps.ACLineStatus == 1))
                };
                self.d.bateria_min = if ps.BatteryLifeTime == u32::MAX { None } else { Some(ps.BatteryLifeTime / 60) };
            }

            if self.ticks % 10 == 0 {
                let ruta = HSTRING::from(format!("{}\\", self.d.disco_letra));
                let (mut libre, mut total) = (0u64, 0u64);
                if GetDiskFreeSpaceExW(&ruta, None, Some(&mut total), Some(&mut libre)).is_ok() && total > 0 {
                    self.d.disco_pct = 100.0 * (1.0 - libre as f32 / total as f32);
                }
                self.d.planes = planes();
                self.d.discos = discos();
            }
            self.d.plan_activo = plan_activo();
        }
        self.ticks = self.ticks.wrapping_add(1);
        let gpu = self.d.gpu.unwrap_or(0.0);
        for (h, v) in [(&mut self.d.hist_cpu, self.d.cpu), (&mut self.d.hist_gpu, gpu), (&mut self.d.hist_ram, self.d.ram_pct)] {
            h.push_back(v);
            while h.len() > HISTORIAL {
                h.pop_front();
            }
        }
    }

    pub fn nombre_plan_activo(&self) -> String {
        let g = self.d.plan_activo;
        self.d.planes.iter().find(|p| Some(p.guid) == g).map(|p| p.nombre.clone()).unwrap_or_default()
    }

    /// Activa el siguiente plan de la lista (vuelve al primero al final).
    #[allow(dead_code)]
    pub fn siguiente_plan(&mut self, permitidos: &[String]) {
        let lista: Vec<&Plan> = self.d.planes.iter().filter(|p| permitidos.is_empty() || permitidos.contains(&p.nombre)).collect();
        if lista.is_empty() {
            return;
        }
        let i = lista.iter().position(|p| Some(p.guid) == self.d.plan_activo).map(|i| (i + 1) % lista.len()).unwrap_or(0);
        let g = lista[i].guid;
        unsafe {
            let _ = PowerSetActiveScheme(HKEY::default(), Some(&g));
        }
        self.d.plan_activo = Some(g);
    }
}

pub fn tipo_plan(nombre: &str) -> TipoPlan {
    let n = nombre.to_lowercase();
    if ["ahorro", "econom", "saver", "bater"].iter().any(|k| n.contains(k)) {
        TipoPlan::Ahorro
    } else if ["rendimiento", "performance", crate::i18n::tr("máximo"), "maximo", "ultimate", "alto"].iter().any(|k| n.contains(k)) {
        TipoPlan::Rendimiento
    } else {
        TipoPlan::Equilibrado
    }
}

fn plan_activo() -> Option<GUID> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(HKEY::default(), &mut p) != ERROR_SUCCESS || p.is_null() {
            return None;
        }
        let g = *p;
        let _ = LocalFree(HLOCAL(p as *mut _));
        Some(g)
    }
}

pub fn planes() -> Vec<Plan> {
    let mut v = Vec::new();
    unsafe {
        for i in 0..32 {
            let mut g = GUID::zeroed();
            let mut tam = std::mem::size_of::<GUID>() as u32;
            if PowerEnumerate(HKEY::default(), None, None, ACCESS_SCHEME, i, Some(&mut g as *mut GUID as *mut u8), &mut tam) != ERROR_SUCCESS {
                break;
            }
            let mut n = 0u32;
            let _ = PowerReadFriendlyName(HKEY::default(), Some(&g), None, None, None, &mut n);
            let mut buf = vec![0u16; (n as usize / 2).max(1)];
            let mut n2 = (buf.len() * 2) as u32;
            if PowerReadFriendlyName(HKEY::default(), Some(&g), None, None, Some(buf.as_mut_ptr() as *mut u8), &mut n2) == ERROR_SUCCESS {
                let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                v.push(Plan { guid: g, nombre: String::from_utf16_lossy(&buf[..fin]) });
            }
        }
    }
    v
}

fn abrir_pdh() -> Option<Pdh> {
    unsafe {
        let mut q = 0isize;
        if PdhOpenQueryW(None, 0, &mut q) != 0 {
            return None;
        }
        let mut q_gpu = 0isize;
        if PdhOpenQueryW(None, 0, &mut q_gpu) != 0 {
            return None;
        }
        let agregar_a = |q: isize, ruta: windows::core::PCWSTR| -> Option<isize> {
            let mut c = 0isize;
            (PdhAddEnglishCounterW(q, ruta, 0, &mut c) == 0).then_some(c)
        };
        let agregar = |ruta| agregar_a(q_gpu, ruta);
        let p = Pdh {
            q,
            q_gpu,
            gpu: agregar(w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage")),
            vram: agregar(w!("\\GPU Adapter Memory(*)\\Dedicated Usage")),
            rendimiento: agregar_a(q, w!("\\Processor Information(_Total)\\% Processor Performance")),
            compartida: agregar(w!("\\GPU Adapter Memory(*)\\Shared Usage")),
            decodif: agregar(w!("\\GPU Engine(*engtype_VideoDecode)\\Utilization Percentage")),
            codif: agregar(w!("\\GPU Engine(*engtype_VideoEncode)\\Utilization Percentage")),
            copia: agregar(w!("\\GPU Engine(*engtype_Copy)\\Utilization Percentage")),
            temp: agregar_a(q, w!("\\Thermal Zone Information(*)\\High Precision Temperature")),
        };
        let _ = PdhCollectQueryData(q);
        let _ = PdhCollectQueryData(q_gpu);
        Some(p)
    }
}

/// Valor mas alto entre todas las instancias de un contador.
fn maximo(c: isize) -> Option<f64> {
    unsafe {
        let (mut tam, mut n) = (0u32, 0u32);
        let _ = PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut tam, &mut n, None);
        if tam == 0 {
            return None;
        }
        let cuantos = tam as usize / std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1;
        let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![std::mem::zeroed(); cuantos];
        if PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut tam, &mut n, Some(buf.as_mut_ptr())) != 0 {
            return None;
        }
        buf.iter().take(n as usize).map(|it| it.FmtValue.Anonymous.doubleValue).filter(|v| *v > 0.0).reduce(f64::max)
    }
}

/// Suma los valores de todas las instancias de un contador.
fn sumar(c: isize) -> Option<f64> {
    unsafe {
        let (mut tam, mut n) = (0u32, 0u32);
        let _ = PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut tam, &mut n, None);
        if tam == 0 {
            return Some(0.0);
        }
        let cuantos = tam as usize / std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1;
        let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![std::mem::zeroed(); cuantos];
        if PdhGetFormattedCounterArrayW(c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut tam, &mut n, Some(buf.as_mut_ptr())) != 0 {
            return None;
        }
        Some(buf.iter().take(n as usize).map(|it| it.FmtValue.Anonymous.doubleValue).sum())
    }
}

fn mhz_base() -> u32 {
    unsafe {
        let mut v = 0u32;
        let mut tam = 4u32;
        let r = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
            w!("~MHz"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut tam),
        );
        if r == ERROR_SUCCESS {
            v
        } else {
            0
        }
    }
}

/// Idioma de entrada de la ventana activa: ("ES", "Español (Chile)").
pub fn idioma_actual() -> (String, String) {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SLOCALIZEDDISPLAYNAME};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let hkl = GetKeyboardLayout(tid);
        let lang = (hkl.0 as usize & 0xFFFF) as u32;
        let mut nombre = [0u16; 85];
        let n = LCIDToLocaleName(lang, Some(&mut nombre), 0);
        if n == 0 {
            return ("--".into(), crate::i18n::tr("Desconocido").into());
        }
        let codigo = String::from_utf16_lossy(&nombre[..(n as usize).saturating_sub(1)]);
        let corto = codigo.split('-').next().unwrap_or("").to_uppercase();
        let mut largo = [0u16; 128];
        let m = GetLocaleInfoEx(windows::core::PCWSTR(nombre.as_ptr()), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut largo));
        let largo = if m > 0 { String::from_utf16_lossy(&largo[..(m as usize).saturating_sub(1)]) } else { codigo.clone() };
        (corto, largo)
    }
}

/// Cambia la ventana activa a la siguiente distribucion de teclado instalada.
pub fn siguiente_idioma() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST};
    unsafe {
        let fg = GetForegroundWindow();
        let actual = GetKeyboardLayout(GetWindowThreadProcessId(fg, None));
        let n = GetKeyboardLayoutList(None);
        if n <= 1 {
            return;
        }
        let mut lista = vec![HKL::default(); n as usize];
        let n = GetKeyboardLayoutList(Some(&mut lista)) as usize;
        let i = lista.iter().position(|h| h.0 == actual.0).map(|i| (i + 1) % n).unwrap_or(0);
        let _ = PostMessageW(fg, WM_INPUTLANGCHANGEREQUEST, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(lista[i].0 as isize));
    }
}

fn nombre_cpu() -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let mut tam = (buf.len() * 2) as u32;
        let r = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
            w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut tam),
        );
        if r != ERROR_SUCCESS {
            return crate::i18n::tr("Procesador").into();
        }
        let fin = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..fin]).trim().to_string()
    }
}

/// (nombre, memoria dedicada GB, memoria compartida GB, fabricante, version del driver)
fn gpu_info() -> Option<(String, f32, f32, String, String)> {
    use windows::core::Interface;
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let fin = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
            let fabricante = match d.VendorId {
                0x10DE => "NVIDIA",
                0x1002 | 0x1022 => "AMD",
                0x8086 => "Intel",
                0x5143 => "Qualcomm",
                _ => "",
            };
            let driver = a
                .CheckInterfaceSupport(&windows::Win32::Graphics::Dxgi::IDXGIDevice::IID)
                .map(|v| {
                    let v = v as u64;
                    format!("{}.{}.{}.{}", v >> 48, (v >> 32) & 0xFFFF, (v >> 16) & 0xFFFF, v & 0xFFFF)
                })
                .unwrap_or_default();
            return Some((
                String::from_utf16_lossy(&d.Description[..fin]).trim().to_string(),
                d.DedicatedVideoMemory as f32 / 1_073_741_824.0,
                d.SharedSystemMemory as f32 / 1_073_741_824.0,
                fabricante.to_string(),
                driver,
            ));
        }
        None
    }
}

/// Datos de la RAM leidos de la tabla SMBIOS del equipo:
/// (tipo, velocidad maxima MT/s, velocidad configurada MT/s, modulos, ranuras totales)
fn ram_info() -> (String, u32, u32, Vec<String>, u32) {
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, FIRMWARE_TABLE_PROVIDER};
    let proveedor = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    let mut res = (String::new(), 0u32, 0u32, Vec::new(), 0u32);
    unsafe {
        let n = GetSystemFirmwareTable(proveedor, 0, None);
        if n == 0 {
            return res;
        }
        let mut buf = vec![0u8; n as usize];
        if GetSystemFirmwareTable(proveedor, 0, Some(&mut buf)) == 0 || buf.len() < 8 {
            return res;
        }
        let datos = &buf[8..];
        let mut i = 0usize;
        while i + 4 <= datos.len() {
            let tipo = datos[i];
            let largo = datos[i + 1] as usize;
            if largo < 4 || i + largo > datos.len() {
                break;
            }
            let est = &datos[i..i + largo];
            // Cadenas que siguen a la estructura, terminadas en doble cero.
            let mut j = i + largo;
            let mut cadenas: Vec<String> = Vec::new();
            let mut ini = j;
            while j + 1 < datos.len() {
                if datos[j] == 0 {
                    if j > ini {
                        cadenas.push(String::from_utf8_lossy(&datos[ini..j]).trim().to_string());
                    }
                    if datos[j + 1] == 0 {
                        j += 2;
                        break;
                    }
                    ini = j + 1;
                }
                j += 1;
            }
            let cadena = |idx: u8| if idx == 0 { String::new() } else { cadenas.get(idx as usize - 1).cloned().unwrap_or_default() };
            let u16_en = |o: usize| if o + 1 < est.len() { u16::from_le_bytes([est[o], est[o + 1]]) } else { 0 };
            match tipo {
                16 if largo > 0x0E => res.4 += u16_en(0x0D) as u32,
                17 if largo > 0x17 => {
                    let mut tam_mb = u16_en(0x0C) as u32;
                    if tam_mb == 0x7FFF && largo >= 0x20 {
                        tam_mb = u32::from_le_bytes([est[0x1C], est[0x1D], est[0x1E], est[0x1F]]);
                    } else if tam_mb & 0x8000 != 0 {
                        tam_mb = (tam_mb & 0x7FFF) / 1024;
                    }
                    if tam_mb > 0 && tam_mb != 0xFFFF {
                        let t = match est[0x12] {
                            0x12 => "DDR",
                            0x13 => "DDR2",
                            0x18 => "DDR3",
                            0x1A => "DDR4",
                            0x1D => "LPDDR3",
                            0x1E => "LPDDR4",
                            0x22 => "DDR5",
                            0x23 => "LPDDR5",
                            _ => "",
                        };
                        if res.0.is_empty() {
                            res.0 = t.to_string();
                        }
                        res.1 = res.1.max(u16_en(0x15) as u32);
                        if largo > 0x21 {
                            res.2 = res.2.max(u16_en(0x20) as u32);
                        }
                        let fab = cadena(est[0x17]);
                        let modelo = if largo > 0x1A { cadena(est[0x1A]) } else { String::new() };
                        let desc = [format!("{} GB", tam_mb / 1024), fab, modelo].into_iter().filter(|x| !x.is_empty() && x != "Unknown").collect::<Vec<_>>().join(" · ");
                        res.3.push(desc);
                    }
                }
                127 => break,
                _ => {}
            }
            i = j;
        }
    }
    res
}

pub fn discos() -> Vec<Disco> {
    let mut v = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letra = format!("{}:", (b'A' + i as u8) as char);
            let raiz = HSTRING::from(format!("{letra}\\"));
            let tipo = GetDriveTypeW(&raiz);
            if !(2..=4).contains(&tipo) {
                continue;
            }
            let (mut libre, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(&raiz, None, Some(&mut total), Some(&mut libre)).is_err() || total == 0 {
                continue;
            }
            let mut nombre = [0u16; 128];
            let _ = GetVolumeInformationW(&raiz, Some(&mut nombre), None, None, None, None);
            let fin = nombre.iter().position(|&c| c == 0).unwrap_or(0);
            v.push(Disco { letra, nombre: String::from_utf16_lossy(&nombre[..fin]), total_gb: total as f32 / 1_073_741_824.0, libre_gb: libre as f32 / 1_073_741_824.0, tipo });
        }
    }
    v
}

/// Activa un plan concreto.
pub fn activar_plan(g: &GUID) {
    unsafe {
        let _ = PowerSetActiveScheme(HKEY::default(), Some(g));
    }
}

/// Expulsa una unidad extraible de forma segura (igual que el menu "Expulsar" del Explorador).
pub fn expulsar(letra: &str) {
    let raiz = std::path::PathBuf::from(format!("{}\\", letra.trim_end_matches('\\')));
    crate::hilo("expulsar", move || unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        if !crate::explorador::verbo_de_windows(&raiz, "eject") {
            crate::config::log("No se pudo expulsar la unidad.");
        }
        // Windows termina de expulsar (y avisa si algo la esta usando) desde este mismo hilo.
        let t = std::time::Instant::now();
        let mut m = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        while t.elapsed().as_secs() < 15 {
            while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(&mut m, None, 0, 0, windows::Win32::UI::WindowsAndMessaging::PM_REMOVE).as_bool() {
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        windows::Win32::System::Ole::OleUninitialize();
    });
}

/// (nucleos fisicos, cache L3 en MB)
fn topologia() -> (usize, f32) {
    use windows::Win32::System::SystemInformation::*;
    unsafe {
        let mut tam = 0u32;
        let _ = GetLogicalProcessorInformation(None, &mut tam);
        let n = tam as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        if n == 0 {
            return (0, 0.0);
        }
        let mut v: Vec<SYSTEM_LOGICAL_PROCESSOR_INFORMATION> = vec![std::mem::zeroed(); n];
        if GetLogicalProcessorInformation(Some(v.as_mut_ptr()), &mut tam).is_err() {
            return (0, 0.0);
        }
        let mut nucleos = 0;
        let mut l3 = 0u64;
        for i in v.iter().take(tam as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>()) {
            if i.Relationship == RelationProcessorCore {
                nucleos += 1;
            } else if i.Relationship == RelationCache && i.Anonymous.Cache.Level == 3 {
                l3 += i.Anonymous.Cache.Size as u64;
            }
        }
        (nucleos, l3 as f32 / 1_048_576.0)
    }
}

//! Brillo de monitores externos por DDC/CI (la mayoria de los monitores lo admite).

use std::sync::{Arc, Mutex};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

/// Toma el candado aunque otro hilo haya fallado con el tomado (no cierra la barra).
fn bloquear<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Monitor {
    pub nombre: String,
    pub valor: u32,
    pub min: u32,
    pub max: u32,
    indice: usize,
}

fn fisicos() -> Vec<PHYSICAL_MONITOR> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let v = &mut *(data.0 as *mut Vec<HMONITOR>);
        v.push(hm);
        TRUE
    }
    let mut hms: Vec<HMONITOR> = Vec::new();
    let mut out = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut hms as *mut _ as isize));
        for hm in hms {
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hm, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut arr = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(hm, &mut arr).is_ok() {
                out.extend(arr);
            }
        }
    }
    out
}

fn liberar(v: &[PHYSICAL_MONITOR]) {
    unsafe {
        let _ = DestroyPhysicalMonitors(v);
    }
}

#[derive(Clone, Default)]
pub struct Brillo {
    pub monitores: Arc<Mutex<Vec<Monitor>>>,
    /// Ultimo valor pedido por monitor; un solo hilo lo aplica, asi no se satura el monitor.
    pendiente: Arc<Mutex<Option<(usize, u32)>>>,
    trabajando: Arc<Mutex<bool>>,
}

impl Brillo {
    /// Lee el brillo de todos los monitores (lento, va en otro hilo).
    pub fn actualizar(&self) {
        let m = self.monitores.clone();
        std::thread::spawn(move || {
            let f = fisicos();
            let mut v = Vec::new();
            for (i, p) in f.iter().enumerate() {
                let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
                if unsafe { GetMonitorBrightness({ let h = p.hPhysicalMonitor; h }, &mut min, &mut cur, &mut max) } != 0 && max > min {
                    let desc = p.szPhysicalMonitorDescription;
                    let fin = desc.iter().position(|&c| c == 0).unwrap_or(0);
                    let nombre = String::from_utf16_lossy(&desc[..fin]);
                    let _ = nombre;
                    v.push(Monitor { nombre: crate::i18n::fmt("Monitor {}", &[&(i + 1)]), valor: cur, min, max, indice: i });
                }
            }
            liberar(&f);
            *m.lock().unwrap_or_else(|e| e.into_inner()) = v;
        });
    }

    pub fn leer(&self) -> Vec<Monitor> {
        self.monitores.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Fija el brillo (0 a 100 %) del monitor `n`. Al arrastrar solo se envia el ultimo valor.
    pub fn fijar(&self, n: usize, porcentaje: f32) {
        let valor = {
            let mut m = self.monitores.lock().unwrap_or_else(|e| e.into_inner());
            let Some(mon) = m.get_mut(n) else { return };
            mon.valor = mon.min + ((mon.max - mon.min) as f32 * porcentaje / 100.0).round() as u32;
            (mon.indice, mon.valor)
        };
        *self.pendiente.lock().unwrap_or_else(|e| e.into_inner()) = Some(valor);
        let mut t = self.trabajando.lock().unwrap_or_else(|e| e.into_inner());
        if *t {
            return;
        }
        *t = true;
        let (p, tr) = (self.pendiente.clone(), self.trabajando.clone());
        std::thread::spawn(move || {
            let f = fisicos();
            loop {
                let siguiente = p.lock().unwrap_or_else(|e| e.into_inner()).take();
                match siguiente {
                    Some((i, v)) => {
                        if let Some(ph) = f.get(i) {
                            let h = ph.hPhysicalMonitor;
                            unsafe {
                                SetMonitorBrightness(h, v);
                            }
                        }
                    }
                    None => {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        // Se decide salir con `trabajando` tomado: asi `fijar` no puede dejar un valor
                        // pendiente justo entre la revision y el aviso de que el hilo termino.
                        let mut t = bloquear(&tr);
                        if bloquear(&p).is_none() {
                            *t = false;
                            break;
                        }
                    }
                }
            }
            liberar(&f);
        });
    }
}

impl Monitor {
    pub fn porcentaje(&self) -> f32 {
        100.0 * (self.valor.saturating_sub(self.min)) as f32 / (self.max - self.min).max(1) as f32
    }
}

/// Brillo de la pantalla del portatil (0 a 100), leido por WMI en un hilo propio cada 400 ms.
/// -1 = no hay (equipo de escritorio, o WMI no responde). Sirve para mostrar en el notch cuando
/// se cambia con las teclas del equipo.
static INTERNO: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static VIGILANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn interno() -> Option<u32> {
    let v = INTERNO.load(std::sync::atomic::Ordering::Relaxed);
    (v >= 0).then_some(v as u32)
}

/// Arranca la vigilancia (una vez). Si el equipo no tiene pantalla interna, el hilo termina solo.
pub fn vigilar_interno() {
    if VIGILANDO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        use windows::core::{BSTR, VARIANT};
        use windows::Win32::System::Com::*;
        use windows::Win32::System::Wmi::*;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(loc) = CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER) else { return };
        let Ok(svc) = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None) else { return };
        let _ = CoSetProxyBlanket(&svc, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE);
        let mut fallos = 0;
        loop {
            let leido = (|| {
                let e = svc.ExecQuery(&BSTR::from("WQL"), &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
                let mut obj = [None];
                let mut n = 0u32;
                let _ = e.Next(WBEM_INFINITE, &mut obj, &mut n);
                let o = obj[0].take()?;
                let mut v = VARIANT::default();
                o.Get(windows::core::w!("CurrentBrightness"), 0, &mut v, None, None).ok()?;
                windows::Win32::System::Variant::VariantToUInt32(&v).ok()
            })();
            match leido {
                Some(v) => {
                    fallos = 0;
                    INTERNO.store(v.min(100) as i32, std::sync::atomic::Ordering::Relaxed);
                }
                None => {
                    fallos += 1;
                    // Sin pantalla interna (o sin permiso): se deja de preguntar.
                    if fallos > 3 {
                        INTERNO.store(-1, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    });
}

/// Fija el brillo de la pantalla del portatil por WMI (0 a 100).
pub fn fijar_interno(v: u32) {
    INTERNO.store(v.min(100) as i32, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || unsafe {
        use windows::core::{BSTR, VARIANT};
        use windows::Win32::System::Com::*;
        use windows::Win32::System::Wmi::*;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(loc) = CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER) else { return };
        let Ok(svc) = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None) else { return };
        let _ = CoSetProxyBlanket(&svc, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE);
        let Ok(e) = svc.ExecQuery(&BSTR::from("WQL"), &BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods"), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None) else { return };
        let mut obj = [None];
        let mut n = 0u32;
        let _ = e.Next(WBEM_INFINITE, &mut obj, &mut n);
        let Some(o) = obj[0].take() else { return };
        // Ruta del objeto y la clase del metodo, para pasarle Timeout y Brightness.
        let mut ruta = VARIANT::default();
        if o.Get(windows::core::w!("__PATH"), 0, &mut ruta, None, None).is_err() {
            return;
        }
        let Ok(ruta) = BSTR::try_from(&ruta) else { return };
        let mut clase = None;
        if svc.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut clase), None).is_err() {
            return;
        }
        let Some(clase) = clase else { return };
        let mut entrada = None;
        if clase.GetMethod(windows::core::w!("WmiSetBrightness"), 0, &mut entrada, std::ptr::null_mut()).is_err() {
            return;
        }
        let Some(entrada) = entrada else { return };
        let Ok(args) = entrada.SpawnInstance(0) else { return };
        let _ = args.Put(windows::core::w!("Timeout"), 0, &VARIANT::from(0u32), 0);
        let _ = args.Put(windows::core::w!("Brightness"), 0, &VARIANT::from(v.min(100) as u8), 0);
        let _ = svc.ExecMethod(&ruta, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &args, None, None);
    });
}

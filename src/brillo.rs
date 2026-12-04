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

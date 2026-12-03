//! Encender y apagar Wi-Fi y Bluetooth (API de radios de Windows). Modo avion = ambos apagados.
//! Las llamadas son lentas, por eso corren en un hilo aparte.

use std::sync::{Arc, Mutex};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Estado {
    pub hay_wifi: bool,
    pub wifi: bool,
    pub hay_bt: bool,
    pub bt: bool,
}

impl Estado {
    pub fn modo_avion(&self) -> bool {
        (self.hay_wifi || self.hay_bt) && !self.wifi && !self.bt
    }
}

fn leer() -> Option<Estado> {
    let lista = Radio::GetRadiosAsync().ok()?.get().ok()?;
    let mut e = Estado::default();
    for i in 0..lista.Size().ok()? {
        let r = lista.GetAt(i).ok()?;
        let on = r.State().ok()? == RadioState::On;
        match r.Kind().ok()? {
            RadioKind::WiFi => {
                e.hay_wifi = true;
                e.wifi |= on;
            }
            RadioKind::Bluetooth => {
                e.hay_bt = true;
                e.bt |= on;
            }
            _ => {}
        }
    }
    Some(e)
}

fn fijar(tipo: Option<RadioKind>, encender: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.get());
    let Ok(lista) = Radio::GetRadiosAsync().and_then(|a| a.get()) else { return };
    let n = lista.Size().unwrap_or(0);
    for i in 0..n {
        let Ok(r) = lista.GetAt(i) else { continue };
        let k = r.Kind().unwrap_or(RadioKind::Other);
        let aplica = match tipo {
            Some(t) => k == t,
            None => k == RadioKind::WiFi || k == RadioKind::Bluetooth,
        };
        if aplica {
            let _ = r.SetStateAsync(if encender { RadioState::On } else { RadioState::Off }).and_then(|a| a.get());
        }
    }
}

#[derive(Clone, Default)]
pub struct Radios {
    pub estado: Arc<Mutex<Estado>>,
}

fn en_hilo(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        f();
    });
}

impl Radios {
    pub fn actualizar(&self) {
        let e = self.estado.clone();
        en_hilo(move || {
            if let Some(v) = leer() {
                *e.lock().unwrap_or_else(|e| e.into_inner()) = v;
            }
        });
    }

    pub fn leer(&self) -> Estado {
        *self.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn wifi(&self, encender: bool) {
        let e = self.estado.clone();
        en_hilo(move || {
            fijar(Some(RadioKind::WiFi), encender);
            if let Some(v) = leer() {
                *e.lock().unwrap_or_else(|e| e.into_inner()) = v;
            }
        });
    }

    pub fn bt(&self, encender: bool) {
        let e = self.estado.clone();
        en_hilo(move || {
            fijar(Some(RadioKind::Bluetooth), encender);
            if let Some(v) = leer() {
                *e.lock().unwrap_or_else(|e| e.into_inner()) = v;
            }
        });
    }

    pub fn modo_avion(&self, activar: bool) {
        let e = self.estado.clone();
        en_hilo(move || {
            fijar(None, !activar);
            if let Some(v) = leer() {
                *e.lock().unwrap_or_else(|e| e.into_inner()) = v;
            }
        });
    }
}

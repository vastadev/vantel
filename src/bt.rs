//! Dispositivos Bluetooth vinculados y su estado de conexion.

use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;

#[derive(Clone, Default)]
pub struct Dispositivo {
    pub nombre: String,
    pub conectado: bool,
    pub direccion: u64,
    /// Some(true) = conectando, Some(false) = desconectando.
    pub pendiente: Option<bool>,
}

fn listar() -> Vec<Dispositivo> {
    let mut v: Vec<Dispositivo> = Vec::new();
    let clasico = BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok();
    let le = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).ok();
    for (sel, es_le) in [(clasico, false), (le, true)] {
        let Some(sel) = sel else { continue };
        let Ok(col) = DeviceInformation::FindAllAsyncAqsFilter(&sel).and_then(|a| a.get()) else { continue };
        for i in 0..col.Size().unwrap_or(0) {
            let Ok(info) = col.GetAt(i) else { continue };
            let nombre = info.Name().map(|n| n.to_string()).unwrap_or_default();
            let Ok(id) = info.Id() else { continue };
            let (conectado, direccion) = if es_le {
                match BluetoothLEDevice::FromIdAsync(&id).and_then(|a| a.get()) {
                    Ok(d) => (d.ConnectionStatus().map(|s| s == BluetoothConnectionStatus::Connected).unwrap_or(false), d.BluetoothAddress().unwrap_or(0)),
                    Err(_) => (false, 0),
                }
            } else {
                match BluetoothDevice::FromIdAsync(&id).and_then(|a| a.get()) {
                    Ok(d) => (d.ConnectionStatus().map(|s| s == BluetoothConnectionStatus::Connected).unwrap_or(false), d.BluetoothAddress().unwrap_or(0)),
                    Err(_) => (false, 0),
                }
            };
            if nombre.is_empty() {
                continue;
            }
            match v.iter_mut().find(|d| d.nombre == nombre) {
                Some(d) => {
                    d.conectado |= conectado;
                    if d.direccion == 0 {
                        d.direccion = direccion;
                    }
                }
                None => v.push(Dispositivo { nombre, conectado, direccion, pendiente: None }),
            }
        }
    }
    v.sort_by(|a, b| b.conectado.cmp(&a.conectado).then(a.nombre.cmp(&b.nombre)));
    v
}

#[derive(Clone, Default)]
pub struct Bluetooth {
    pub lista: Arc<Mutex<Vec<Dispositivo>>>,
    /// Direcciones con una conexion o desconexion en curso y el estado buscado.
    en_curso: Arc<Mutex<Vec<(u64, bool)>>>,
}

/// Mezcla la lista nueva con las operaciones en curso (para mostrar "Conectando…").
fn con_pendientes(mut v: Vec<Dispositivo>, curso: &[(u64, bool)]) -> Vec<Dispositivo> {
    for d in v.iter_mut() {
        d.pendiente = curso.iter().find(|(a, _)| *a == d.direccion).map(|(_, b)| *b);
    }
    v
}

/// Servicios de audio y control remoto (parlantes, barras de sonido, audifonos).
const SERVICIOS: [u128; 4] = [
    0x0000110b_0000_1000_8000_00805f9b34fb, // Audio (A2DP)
    0x0000111e_0000_1000_8000_00805f9b34fb, // Manos libres
    0x0000110e_0000_1000_8000_00805f9b34fb, // Control remoto (AVRCP)
    0x00001108_0000_1000_8000_00805f9b34fb, // Auriculares
];

/// Conecta o desconecta un dispositivo activando o desactivando sus servicios (como hace Windows).
fn cambiar(direccion: u64, conectar: bool) {
    use windows::Win32::Devices::Bluetooth::*;
    use windows::Win32::Foundation::HANDLE;
    unsafe {
        let mut info = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
        info.Address.Anonymous.ullLong = direccion;
        let _ = BluetoothGetDeviceInfo(HANDLE::default(), &mut info);
        for s in SERVICIOS {
            let g = windows::core::GUID::from_u128(s);
            if conectar {
                let _ = BluetoothSetServiceState(HANDLE::default(), &info, &g, BLUETOOTH_SERVICE_DISABLE);
                let _ = BluetoothSetServiceState(HANDLE::default(), &info, &g, BLUETOOTH_SERVICE_ENABLE);
            } else {
                let _ = BluetoothSetServiceState(HANDLE::default(), &info, &g, BLUETOOTH_SERVICE_DISABLE);
            }
        }
    }
}

impl Bluetooth {
    /// Conecta o desconecta en segundo plano (tarda unos segundos).
    pub fn alternar(&self, n: usize) {
        let Some(d) = self.leer().get(n).cloned() else { return };
        if d.direccion == 0 || d.pendiente.is_some() {
            return;
        }
        let objetivo = !d.conectado;
        self.en_curso.lock().unwrap_or_else(|e| e.into_inner()).push((d.direccion, objetivo));
        if let Some(x) = self.lista.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|x| x.direccion == d.direccion) {
            x.pendiente = Some(objetivo);
        }
        let (l, c) = (self.lista.clone(), self.en_curso.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            // Volumen de antes de conectar: el audifono no debe llegar con el suyo (a menudo 100 %).
            let previo = if objetivo { crate::audio::leer(false).map(|(v, _)| (crate::audio::id_salida(), v)) } else { None };
            cambiar(d.direccion, objetivo);
            if let Some((antes, vol)) = previo.clone() {
                std::thread::spawn(move || {
                    unsafe {
                        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                    }
                    crate::audio::mantener_volumen(antes, vol, 25);
                });
            }
            // Revisa cada segundo hasta que Windows confirme el cambio (maximo 20 s).
            for _ in 0..20 {
                std::thread::sleep(Duration::from_secs(1));
                let v = listar();
                let listo = v.iter().find(|x| x.direccion == d.direccion).map(|x| x.conectado == objetivo).unwrap_or(true);
                let curso = c.lock().unwrap_or_else(|e| e.into_inner()).clone();
                *l.lock().unwrap_or_else(|e| e.into_inner()) = con_pendientes(v, &curso);
                if listo {
                    break;
                }
            }
            c.lock().unwrap_or_else(|e| e.into_inner()).retain(|(a, _)| *a != d.direccion);
            let curso = c.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let v = l.lock().unwrap_or_else(|e| e.into_inner()).clone();
            *l.lock().unwrap_or_else(|e| e.into_inner()) = con_pendientes(v, &curso);
        });
    }

    pub fn new() -> Self {
        let b = Bluetooth::default();
        let (l, c) = (b.lista.clone(), b.en_curso.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            loop {
                let v = listar();
                let curso = c.lock().unwrap_or_else(|e| e.into_inner()).clone();
                *l.lock().unwrap_or_else(|e| e.into_inner()) = con_pendientes(v, &curso);
                std::thread::sleep(Duration::from_secs(8));
            }
        });
        b
    }

    pub fn leer(&self) -> Vec<Dispositivo> {
        self.lista.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

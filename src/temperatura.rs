//! Temperaturas sin permisos de administrador.
//! GPU: datos de rendimiento del adaptador (D3DKMT), la misma fuente del Administrador de tareas;
//! sirve para NVIDIA, AMD e Intel con controladores WDDM 2.7 o superior.
//! CPU: zonas termicas de Windows (contador "Thermal Zone Information"). Depende de la placa:
//! algunas informan un valor fijo o ninguno; en ese caso se muestra "--".

use std::ffi::c_void;

use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[repr(C)]
struct InfoAdaptador {
    h: u32,
    luid_bajo: u32,
    luid_alto: i32,
    fuentes: u32,
    preciso: i32,
}

#[repr(C)]
struct Enumerar2 {
    n: u32,
    adaptadores: *mut InfoAdaptador,
}

#[repr(C)]
struct Consulta {
    h: u32,
    tipo: u32,
    datos: *mut c_void,
    tam: u32,
}

#[repr(C)]
#[derive(Default)]
struct Rendimiento {
    indice: u32,
    frec_mem: u64,
    frec_mem_max: u64,
    frec_mem_oc: u64,
    ancho_mem: u64,
    ancho_pcie: u64,
    ventilador_rpm: u32,
    potencia: u32,
    /// Decimas de grado Celsius.
    temperatura: u32,
    forzado: u8,
}

#[repr(C)]
struct Cerrar {
    h: u32,
}

const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

type FnEnumerar = unsafe extern "system" fn(*mut Enumerar2) -> i32;
type FnConsultar = unsafe extern "system" fn(*const Consulta) -> i32;
type FnCerrar = unsafe extern "system" fn(*const Cerrar) -> i32;

/// Temperatura de la tarjeta grafica en °C (la mas alta si hay varias).
pub fn gpu() -> Option<f32> {
    unsafe {
        let lib = LoadLibraryW(w!("gdi32.dll")).ok()?;
        let enumerar: FnEnumerar = std::mem::transmute(GetProcAddress(lib, s!("D3DKMTEnumAdapters2"))?);
        let consultar: FnConsultar = std::mem::transmute(GetProcAddress(lib, s!("D3DKMTQueryAdapterInfo"))?);
        let cerrar: FnCerrar = std::mem::transmute(GetProcAddress(lib, s!("D3DKMTCloseAdapter"))?);
        let mut e = Enumerar2 { n: 0, adaptadores: std::ptr::null_mut() };
        if enumerar(&mut e) != 0 || e.n == 0 {
            return None;
        }
        let mut lista: Vec<InfoAdaptador> = (0..e.n).map(|_| InfoAdaptador { h: 0, luid_bajo: 0, luid_alto: 0, fuentes: 0, preciso: 0 }).collect();
        e.adaptadores = lista.as_mut_ptr();
        if enumerar(&mut e) != 0 {
            return None;
        }
        let mut max: Option<f32> = None;
        for a in lista.iter().take(e.n as usize) {
            let mut r = Rendimiento::default();
            let q = Consulta { h: a.h, tipo: KMTQAITYPE_ADAPTERPERFDATA, datos: &mut r as *mut _ as *mut c_void, tam: std::mem::size_of::<Rendimiento>() as u32 };
            if consultar(&q) == 0 && r.temperatura > 0 {
                let t = r.temperatura as f32 / 10.0;
                if (1.0..130.0).contains(&t) {
                    max = Some(max.map_or(t, |m: f32| m.max(t)));
                }
            }
            let _ = cerrar(&Cerrar { h: a.h });
        }
        max
    }
}

/// Convierte la lectura de la zona termica (decimas de Kelvin) a °C, descartando valores sin sentido.
pub fn cpu_desde_kelvin_decimas(v: f64) -> Option<f32> {
    let c = (v / 10.0 - 273.15) as f32;
    (5.0..125.0).contains(&c).then_some(c)
}

/// "45 °C"
pub fn texto(t: Option<f32>) -> String {
    t.map(|t| format!("{} °C", t.round())).unwrap_or_else(|| "--".into())
}

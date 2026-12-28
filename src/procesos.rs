//! Visor de procesos: uso de CPU y memoria agrupado por programa, como el Administrador de tareas.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;

pub const FILAS: usize = 12;

/// Memoria de un proceso en bytes: (la que ocupa ahora solo el, toda la que ocupa ahora).
///
/// La primera es la columna «Memoria» del Administrador de tareas. La reservada (`PrivateUsage`) incluye
/// lo que Windows ya saco de la memoria: para Vantel marcaba el doble y no calzaba con nada.
pub unsafe fn memoria_de(h: windows::Win32::Foundation::HANDLE) -> (u64, u64) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    if GetProcessMemoryInfo(h, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).is_ok() {
        return (m.PrivateWorkingSetSize as u64, m.WorkingSetSize as u64);
    }
    // Windows anteriores a la 22H2 no la dan.
    let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    if GetProcessMemoryInfo(h, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb).is_ok() {
        return (m.PrivateUsage as u64, m.WorkingSetSize as u64);
    }
    (0, 0)
}

pub struct Proc {
    pub nombre: String,
    /// Ruta del ejecutable (para el icono); vacia si no se pudo leer.
    pub ruta: String,
    pub pids: Vec<u32>,
    /// Porcentaje del total de la CPU.
    pub cpu: f32,
    /// Memoria que usa solo este programa ahora (`memoria_de`).
    pub ram: u64,
}

#[derive(Default)]
pub struct Procesos {
    pub lista: Vec<Proc>,
    pub total: usize,
    pub orden_ram: bool,
    /// Programa con "Finalizar" pendiente de confirmar.
    pub confirmar: Option<String>,
    /// Tiempo de CPU anterior de cada proceso (100 ns).
    previo: HashMap<u32, u64>,
    rutas: HashMap<u32, String>,
    t_previo: Option<Instant>,
    iconos: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
}

fn tiempo(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

impl Procesos {
    pub fn actualizar(&mut self) {
        let ahora = Instant::now();
        let dt = self.t_previo.map(|t| ahora.duration_since(t).as_secs_f64()).unwrap_or(0.0);
        self.t_previo = Some(ahora);
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        let mut grupos: HashMap<String, Proc> = HashMap::new();
        let mut nuevo_previo = HashMap::new();
        let mut total = 0;
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut e).is_ok();
            while ok {
                let pid = e.th32ProcessID;
                if pid != 0 {
                    total += 1;
                    let largo = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                    let exe = String::from_utf16_lossy(&e.szExeFile[..largo]);
                    let (mut cpu, mut ram) = (0.0f32, 0u64);
                    if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                        if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u).is_ok() {
                            let t = tiempo(k) + tiempo(u);
                            if let (Some(p), true) = (self.previo.get(&pid), dt > 0.0) {
                                cpu = ((t.saturating_sub(*p)) as f64 / 1e7 / dt / ncpu * 100.0) as f32;
                            }
                            nuevo_previo.insert(pid, t);
                        }
                        ram = memoria_de(h).0;
                        if !self.rutas.contains_key(&pid) {
                            let mut buf = [0u16; 520];
                            let mut n = buf.len() as u32;
                            let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
                            self.rutas.insert(pid, if r.is_ok() { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() });
                        }
                        let _ = CloseHandle(h);
                    }
                    let clave = exe.to_lowercase();
                    let g = grupos.entry(clave).or_insert_with(|| Proc { nombre: nombre(&exe), ruta: String::new(), pids: Vec::new(), cpu: 0.0, ram: 0 });
                    g.pids.push(pid);
                    g.cpu += cpu;
                    g.ram += ram;
                    if g.ruta.is_empty() {
                        g.ruta = self.rutas.get(&pid).cloned().unwrap_or_default();
                    }
                }
                ok = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        self.rutas.retain(|pid, _| nuevo_previo.contains_key(pid));
        self.previo = nuevo_previo;
        self.total = total;
        let mut lista: Vec<Proc> = grupos.into_values().filter(|p| p.nombre != "System Idle Process").collect();
        self.ordenar_lista(&mut lista);
        self.lista = lista;
    }

    fn ordenar_lista(&self, l: &mut [Proc]) {
        if self.orden_ram {
            l.sort_by(|a, b| b.ram.cmp(&a.ram));
        } else {
            l.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.ram.cmp(&a.ram)));
        }
    }

    pub fn ordenar(&mut self, ram: bool) {
        self.orden_ram = ram;
        let mut l = std::mem::take(&mut self.lista);
        self.ordenar_lista(&mut l);
        self.lista = l;
    }

    /// Finaliza todos los procesos de un programa.
    pub fn finalizar(&mut self, nombre: &str) {
        if let Some(p) = self.lista.iter().find(|p| p.nombre == nombre) {
            for pid in &p.pids {
                unsafe {
                    if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, *pid) {
                        let _ = TerminateProcess(h, 1);
                        let _ = CloseHandle(h);
                    }
                }
            }
        }
        self.confirmar = None;
        self.lista.retain(|p| p.nombre != nombre);
    }

    /// Icono del ejecutable (guardado en memoria).
    pub fn icono(&self, dc: &ID2D1DeviceContext, ruta: &str) -> Option<ID2D1Bitmap1> {
        if ruta.is_empty() {
            return None;
        }
        let mut c = self.iconos.borrow_mut();
        if let Some(b) = c.get(ruta) {
            return b.clone();
        }
        if c.len() > 200 {
            c.clear();
        }
        let b = crate::portapapeles::icono_archivo(dc, ruta);
        c.insert(ruta.to_string(), b.clone());
        b
    }
}

/// "chrome.exe" -> "Chrome"
fn nombre(exe: &str) -> String {
    let base = exe.strip_suffix(".exe").or_else(|| exe.strip_suffix(".EXE")).unwrap_or(exe);
    let mut c = base.chars();
    match c.next() {
        Some(p) => p.to_uppercase().collect::<String>() + c.as_str(),
        None => base.to_string(),
    }
}

/// 1536 MB -> "1,5 GB"; 350 MB -> "350 MB".
pub fn memoria(b: u64) -> String {
    let mb = b as f32 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{} GB", crate::num(mb / 1024.0, 1))
    } else {
        format!("{} MB", crate::num(mb, 0))
    }
}

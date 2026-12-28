//! Administrador de tareas de Vantel (`vantel.exe --tareas`).
//!
//! - **Procesos**: cada proceso con PID, CPU, memoria privada, disco (lectura + escritura por
//!   segundo), hilos y prioridad. Se puede buscar, ordenar por cualquier columna, agrupar por
//!   programa o ver el arbol (quien abrio a quien). Clic derecho: finalizar, finalizar el arbol,
//!   prioridad, abrir la ubicacion, propiedades, copiar la ruta y buscar en la web.
//! - **Rendimiento**: CPU, memoria, disco y red del equipo con graficos del ultimo minuto,
//!   mas procesos, hilos y tiempo encendido.
//! - **Registro**: graba a CSV (en Documentos\Vantel\Registros) cada muestra del sistema y de
//!   los procesos que pasan un umbral, y anota en vivo los procesos que se abren y se cierran.
//!
//! El muestreo corre en otro hilo, una vez por segundo (o la velocidad elegida), y la ventana
//! solo dibuja la ultima muestra.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, CornerRadius, RichText, Sense, Stroke};
use windows::core::PWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;

use crate::ajustes::{mezcla, tarjeta, tenue, texto, verde};
use crate::explorador::datos::tamano;

const HISTORIA: usize = 60;

#[derive(Clone, Default)]
struct Proc {
    pid: u32,
    padre: u32,
    exe: String,
    ruta: String,
    cpu: f32,
    ram: u64,
    disco: f64,
    hilos: u32,
    prioridad: u32,
    /// Descripcion y editor del ejecutable (de su informacion de version).
    descripcion: String,
    editor: String,
    version: String,
    handles: u32,
    /// Memoria en uso (conjunto de trabajo).
    trabajo: u64,
    /// Hora en que arranco.
    inicio: String,
}

#[derive(Clone, Default)]
struct Muestra {
    procs: Vec<Proc>,
    cpu: f32,
    ram_usada: u64,
    ram_total: u64,
    disco: f64,
    red_bajada: f64,
    red_subida: f64,
    hilos: u32,
    encendido: u64,
    /// Eventos nuevos desde la muestra anterior: (hora, texto).
    eventos: Vec<(String, String)>,
    /// Uso de cada nucleo logico (0 a 100).
    nucleos: Vec<f32>,
    /// Lo que mide el mismo modulo que usa la barra (GPU, temperaturas, discos...).
    equipo: crate::sistema::Datos,
}

/// Lo que comparte el hilo de muestreo con la ventana.
struct Compartido {
    ultima: Mutex<Muestra>,
    /// CPU, memoria, disco, red y GPU.
    hist: Mutex<[VecDeque<f32>; 5]>,
    intervalo_ms: AtomicU64,
    registro: Mutex<Option<Registro>>,
}

struct Registro {
    archivo: std::io::BufWriter<std::fs::File>,
    ruta: PathBuf,
    umbral: f32,
    filas: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Pest {
    Procesos,
    Rendimiento,
    Registro,
}

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Nombre,
    Pid,
    Cpu,
    Ram,
    Disco,
    Hilos,
}

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Lista,
    Grupos,
    Arbol,
}

struct App {
    ayuda: bool,
    c: Arc<Compartido>,
    pest: Pest,
    filtro: String,
    col: Col,
    desc: bool,
    modo: Modo,
    sel: Option<u32>,
    confirmar: Option<(Vec<u32>, String)>,
    eventos: VecDeque<(String, String)>,
    umbral: f32,
    aviso: Option<String>,
    /// En pausa: la foto congelada (y la hora en que se tomo).
    pausa: Option<(Muestra, String)>,
    /// Graficos congelados durante la pausa.
    hist_pausa: Option<[VecDeque<f32>; 5]>,
    iconos: HashMap<String, Option<egui::TextureHandle>>,
    cola_iconos: Arc<Mutex<(VecDeque<String>, Vec<(String, u32, u32, Vec<u8>)>)>>,
}

pub fn ejecutar() {
    let c = Arc::new(Compartido { ultima: Mutex::new(Muestra::default()), hist: Mutex::new(Default::default()), intervalo_ms: AtomicU64::new(1000), registro: Mutex::new(None) });
    {
        let c = c.clone();
        std::thread::spawn(move || muestrear(c));
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::i18n::tr("Vantel Monitor"))
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-tareas-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([720.0, 460.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            crate::kit::sin_destello(&cc.egui_ctx);
            let cola_iconos: Arc<Mutex<(VecDeque<String>, Vec<(String, u32, u32, Vec<u8>)>)>> = Arc::default();
            {
                let q = cola_iconos.clone();
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || iconos_hilo(q, ctx));
            }
            Ok(Box::new(App { ayuda: false, c, pest: Pest::Procesos, filtro: String::new(), col: Col::Cpu, desc: true, modo: Modo::Grupos, sel: None, confirmar: None, eventos: VecDeque::new(), umbral: 1.0, aviso: None, pausa: None, hist_pausa: None, iconos: HashMap::new(), cola_iconos }))
        }),
    );
}

/// Carga en segundo plano los iconos de los ejecutables que la ventana pide.
fn iconos_hilo(q: Arc<Mutex<(VecDeque<String>, Vec<(String, u32, u32, Vec<u8>)>)>>, ctx: egui::Context) {
    unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    loop {
        let sig = q.lock().unwrap().0.pop_front();
        let Some(ruta) = sig else {
            std::thread::sleep(Duration::from_millis(120));
            continue;
        };
        // Los procesos de Vantel (cada app de la suite) llevan su icono de marca.
        let (w, h, px) = if let Some(px) = crate::asociaciones::rgba_de_exe(&ruta) {
            (96, 96, crate::asociaciones::rgba_premultiplicado(px, false))
        } else {
            let r = crate::explorador::iconos::icono_app(&ruta, 32);
            let (w, h, mut px) = r.unwrap_or((0, 0, Vec::new()));
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            (w, h, px)
        };
        q.lock().unwrap().1.push((ruta.to_lowercase(), w, h, px));
        ctx.request_repaint();
    }
}

// ---------------------------------------------------------------------------------------------
// Muestreo
// ---------------------------------------------------------------------------------------------

fn tiempo(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Hora local de un FILETIME (hora de inicio de un proceso).
fn hora_de(f: FILETIME) -> String {
    use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    use windows::Win32::System::Time::FileTimeToSystemTime;
    unsafe {
        let mut l = FILETIME::default();
        let mut st = SYSTEMTIME::default();
        if f.dwHighDateTime == 0 || FileTimeToLocalFileTime(&f, &mut l).is_err() || FileTimeToSystemTime(&l, &mut st).is_err() {
            return String::new();
        }
        format!("{:02}-{:02} {:02}:{:02}:{:02}", st.wDay, st.wMonth, st.wHour, st.wMinute, st.wSecond)
    }
}

/// (descripcion, editor, version) del ejecutable, de su recurso de version.
pub(crate) fn info_version(ruta: &str) -> (String, String, String) {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let r = windows::core::HSTRING::from(ruta);
    unsafe {
        let n = GetFileVersionInfoSizeW(&r, None);
        if n == 0 {
            return Default::default();
        }
        let mut buf = vec![0u8; n as usize];
        if GetFileVersionInfoW(&r, 0, n, buf.as_mut_ptr() as *mut _).is_err() {
            return Default::default();
        }
        let leer = |clave: &str| -> Option<String> {
            let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut l = 0u32;
            if !VerQueryValueW(buf.as_ptr() as *const _, &windows::core::HSTRING::from(clave), &mut p, &mut l).as_bool() || p.is_null() || l == 0 {
                return None;
            }
            let s = std::slice::from_raw_parts(p as *const u16, l as usize);
            let fin = s.iter().position(|c| *c == 0).unwrap_or(s.len());
            Some(String::from_utf16_lossy(&s[..fin]).trim().to_string()).filter(|x| !x.is_empty())
        };
        // Idioma y pagina de codigos del recurso; si no hay, los mas comunes.
        let mut idiomas: Vec<String> = Vec::new();
        let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut l = 0u32;
        if VerQueryValueW(buf.as_ptr() as *const _, &windows::core::HSTRING::from("\\VarFileInfo\\Translation"), &mut p, &mut l).as_bool() && l >= 4 && !p.is_null() {
            let t = std::slice::from_raw_parts(p as *const u16, (l / 2) as usize);
            for par in t.chunks_exact(2) {
                idiomas.push(format!("{:04x}{:04x}", par[0], par[1]));
            }
        }
        idiomas.extend(["040904b0".to_string(), "040904e4".to_string(), "000004b0".to_string()]);
        for i in idiomas {
            let d = leer(&format!("\\StringFileInfo\\{i}\\FileDescription"));
            let e = leer(&format!("\\StringFileInfo\\{i}\\CompanyName"));
            let v = leer(&format!("\\StringFileInfo\\{i}\\FileVersion"));
            if d.is_some() || e.is_some() {
                return (d.unwrap_or_default(), e.unwrap_or_default(), v.unwrap_or_default());
            }
        }
        Default::default()
    }
}

fn hora() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

fn fecha_archivo() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

fn red_total() -> (u64, u64) {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return (0, 0);
        }
        let filas = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let (mut e, mut s) = (0, 0);
        for f in filas {
            if f.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && f.OperStatus == IfOperStatusUp && f.Type != 24 {
                e += f.InOctets;
                s += f.OutOctets;
            }
        }
        FreeMibTable(t as *const _);
        (e, s)
    }
}

/// Uso de cada nucleo desde la vez anterior (NtQuerySystemInformation, la misma fuente que usa el
/// Administrador de tareas de Windows).
fn uso_nucleos(previo: &mut Vec<(u64, u64)>) -> Vec<f32> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Tiempos {
        inactivo: i64,
        nucleo: i64,
        usuario: i64,
        resto: [i64; 2],
        interrupciones: u32,
    }
    type Consulta = unsafe extern "system" fn(i32, *mut std::ffi::c_void, u32, *mut u32) -> i32;
    static F: std::sync::OnceLock<Option<Consulta>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| unsafe {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        let d = GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?;
        GetProcAddress(d, windows::core::s!("NtQuerySystemInformation")).map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, Consulta>(p))
    });
    let Some(f) = f else { return Vec::new() };
    let mut v = [Tiempos::default(); 256];
    let mut n = 0u32;
    // 8 = tiempos de cada procesador.
    if unsafe { f(8, v.as_mut_ptr() as *mut _, std::mem::size_of_val(&v) as u32, &mut n) } != 0 {
        return Vec::new();
    }
    // El tiempo de nucleo ya incluye el inactivo.
    let ahora: Vec<(u64, u64)> = v[..n as usize / std::mem::size_of::<Tiempos>()].iter().map(|t| (t.inactivo as u64, (t.nucleo + t.usuario) as u64)).collect();
    let uso = if previo.len() == ahora.len() {
        ahora.iter().zip(previo.iter()).map(|(a, p)| (100.0 - a.0.saturating_sub(p.0) as f32 * 100.0 / a.1.saturating_sub(p.1).max(1) as f32).clamp(0.0, 100.0)).collect()
    } else {
        vec![0.0; ahora.len()]
    };
    *previo = ahora;
    uso
}

fn muestrear(c: Arc<Compartido>) {
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let mut previo: HashMap<u32, (u64, u64)> = HashMap::new();
    let mut rutas: HashMap<u32, String> = HashMap::new();
    let mut info: HashMap<String, (String, String, String)> = HashMap::new();
    let mut vivos: HashMap<u32, String> = HashMap::new();
    let mut sis_prev: Option<(u64, u64)> = None;
    let mut red_prev: Option<(u64, u64)> = None;
    let mut t_prev = Instant::now();
    let mut primera = true;
    let equipo = crate::sistema::medir_en_segundo_plano();
    let mut nuc_prev: Vec<(u64, u64)> = Vec::new();
    loop {
        let dt = t_prev.elapsed().as_secs_f64().max(0.05);
        t_prev = Instant::now();
        let mut m = Muestra::default();
        let mut nuevo_prev = HashMap::new();
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut ok = Process32FirstW(snap, &mut e).is_ok();
                while ok {
                    let pid = e.th32ProcessID;
                    if pid != 0 {
                        let largo = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                        let mut p = Proc { pid, padre: e.th32ParentProcessID, exe: String::from_utf16_lossy(&e.szExeFile[..largo]), hilos: e.cntThreads, ..Default::default() };
                        m.hilos += e.cntThreads;
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                            let cpu_t = if GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() { tiempo(k) + tiempo(u) } else { 0 };
                            let mut io = IO_COUNTERS::default();
                            let io_t = if GetProcessIoCounters(h, &mut io).is_ok() { io.ReadTransferCount + io.WriteTransferCount } else { 0 };
                            if let Some((pc, pio)) = previo.get(&pid) {
                                p.cpu = (cpu_t.saturating_sub(*pc) as f64 / 1e7 / dt / ncpu * 100.0) as f32;
                                p.disco = io_t.saturating_sub(*pio) as f64 / dt;
                            }
                            nuevo_prev.insert(pid, (cpu_t, io_t));
                            let mut mc = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
                            if GetProcessMemoryInfo(h, &mut mc as *mut _ as *mut PROCESS_MEMORY_COUNTERS, mc.cb).is_ok() {
                                p.ram = mc.PrivateUsage as u64;
                            }
                            p.prioridad = GetPriorityClass(h);
                            p.trabajo = mc.WorkingSetSize as u64;
                            let mut nh = 0u32;
                            if GetProcessHandleCount(h, &mut nh).is_ok() {
                                p.handles = nh;
                            }
                            p.inicio = hora_de(a);
                            if !rutas.contains_key(&pid) {
                                let mut buf = [0u16; 520];
                                let mut n = buf.len() as u32;
                                let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
                                rutas.insert(pid, if r.is_ok() { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() });
                            }
                            let _ = CloseHandle(h);
                        }
                        p.ruta = rutas.get(&pid).cloned().unwrap_or_default();
                        if !p.ruta.is_empty() {
                            let i = info.entry(p.ruta.to_lowercase()).or_insert_with(|| info_version(&p.ruta));
                            p.descripcion = i.0.clone();
                            p.editor = i.1.clone();
                            p.version = i.2.clone();
                        }
                        m.disco += p.disco;
                        m.procs.push(p);
                    }
                    ok = Process32NextW(snap, &mut e).is_ok();
                }
                let _ = CloseHandle(snap);
            }
            // CPU del equipo: tiempos del sistema (inactivo frente a total).
            let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
                let (inac, total) = (tiempo(i), tiempo(k) + tiempo(u));
                if let Some((pi, pt)) = sis_prev {
                    let dt_total = total.saturating_sub(pt).max(1);
                    m.cpu = (100.0 - inac.saturating_sub(pi) as f64 * 100.0 / dt_total as f64).clamp(0.0, 100.0) as f32;
                }
                sis_prev = Some((inac, total));
            }
            let mut mem = windows::Win32::System::SystemInformation::MEMORYSTATUSEX { dwLength: std::mem::size_of::<windows::Win32::System::SystemInformation::MEMORYSTATUSEX>() as u32, ..Default::default() };
            if windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut mem).is_ok() {
                m.ram_total = mem.ullTotalPhys;
                m.ram_usada = mem.ullTotalPhys - mem.ullAvailPhys;
            }
            m.encendido = windows::Win32::System::SystemInformation::GetTickCount64() / 1000;
        }
        m.nucleos = uso_nucleos(&mut nuc_prev);
        if let Some((d, ..)) = equipo.lock().ok().and_then(|g| g.clone()) {
            m.equipo = d;
        }
        let (re, rs) = red_total();
        if let Some((pe, ps)) = red_prev {
            m.red_bajada = re.saturating_sub(pe) as f64 / dt;
            m.red_subida = rs.saturating_sub(ps) as f64 / dt;
        }
        red_prev = Some((re, rs));
        previo = nuevo_prev;
        rutas.retain(|pid, _| previo.contains_key(pid));
        // Procesos que se abrieron o cerraron.
        let ahora: HashMap<u32, String> = m.procs.iter().map(|p| (p.pid, p.exe.clone())).collect();
        if !primera {
            let h = hora();
            for (pid, n) in &ahora {
                if !vivos.contains_key(pid) {
                    m.eventos.push((h.clone(), crate::i18n::fmt("Se abrió {} (PID {})", &[n, pid])));
                }
            }
            for (pid, n) in &vivos {
                if !ahora.contains_key(pid) {
                    m.eventos.push((h.clone(), crate::i18n::fmt("Se cerró {} (PID {})", &[n, pid])));
                }
            }
        }
        vivos = ahora;
        primera = false;
        if let Ok(mut hs) = c.hist.lock() {
            let ram = if m.ram_total > 0 { m.ram_usada as f32 * 100.0 / m.ram_total as f32 } else { 0.0 };
            for (k, v) in [m.cpu, ram, m.disco as f32, (m.red_bajada + m.red_subida) as f32, m.equipo.gpu.unwrap_or(0.0)].into_iter().enumerate() {
                hs[k].push_back(v);
                while hs[k].len() > HISTORIA {
                    hs[k].pop_front();
                }
            }
        }
        if let Ok(mut r) = c.registro.lock() {
            if let Some(reg) = r.as_mut() {
                escribir_registro(reg, &m);
            }
        }
        // Los eventos se acumulan hasta que la ventana los lee.
        if let Ok(mut u) = c.ultima.lock() {
            let mut ev = std::mem::take(&mut u.eventos);
            ev.extend(m.eventos.drain(..));
            m.eventos = ev;
            *u = m;
        }
        std::thread::sleep(Duration::from_millis(c.intervalo_ms.load(Ordering::Relaxed)));
    }
}

fn csv(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

fn escribir_registro(r: &mut Registro, m: &Muestra) {
    let h = hora();
    let _ = writeln!(r.archivo, "{h},sistema,,,{:.1},{},{:.0},{:.0},{:.0}", m.cpu, m.ram_usada, m.disco, m.red_bajada, m.red_subida);
    for p in m.procs.iter().filter(|p| p.cpu >= r.umbral || p.disco > 1_048_576.0) {
        let _ = writeln!(r.archivo, "{h},proceso,{},{},{:.1},{},{:.0},,", p.pid, csv(&p.exe), p.cpu, p.ram, p.disco);
        r.filas += 1;
    }
    for (hh, e) in &m.eventos {
        let _ = writeln!(r.archivo, "{hh},evento,,{},,,,,", csv(e));
    }
    r.filas += 1;
    let _ = r.archivo.flush();
}

fn carpeta_registros() -> PathBuf {
    let docs = unsafe {
        use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
        SHGetKnownFolderPath(&FOLDERID_Documents, KNOWN_FOLDER_FLAG(0), None).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
            PathBuf::from(s)
        })
    };
    docs.unwrap_or_else(crate::explorador::datos::inicio).join("Vantel").join("Registros")
}

// ---------------------------------------------------------------------------------------------
// Acciones
// ---------------------------------------------------------------------------------------------

fn finalizar(pids: &[u32]) -> usize {
    let mut n = 0;
    for pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, *pid) {
                if TerminateProcess(h, 1).is_ok() {
                    n += 1;
                }
                let _ = CloseHandle(h);
            }
        }
    }
    n
}

fn poner_prioridad(pid: u32, clase: PROCESS_CREATION_FLAGS) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else { return false };
        let ok = SetPriorityClass(h, clase).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}

fn descendientes(procs: &[Proc], raiz: u32) -> Vec<u32> {
    let mut out = vec![raiz];
    let mut i = 0;
    while i < out.len() {
        let p = out[i];
        for q in procs {
            if q.padre == p && q.pid != p && !out.contains(&q.pid) {
                out.push(q.pid);
            }
        }
        i += 1;
    }
    out
}

fn nombre_prioridad(p: u32) -> &'static str {
    match p {
        0x100 => crate::i18n::tr("Tiempo real"),
        0x80 => crate::i18n::tr("Alta"),
        0x8000 => crate::i18n::tr("Superior a la normal"),
        0x4000 => crate::i18n::tr("Inferior a la normal"),
        0x40 => crate::i18n::tr("Baja"),
        0 => "",
        _ => crate::i18n::tr("Normal"),
    }
}

fn velocidad(b: f64) -> String {
    if b < 1.0 { "0".into() } else { format!("{}/s", tamano(b as u64)) }
}

// ---------------------------------------------------------------------------------------------
// Interfaz
// ---------------------------------------------------------------------------------------------

use crate::kit;

fn tarjeta_ui(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    crate::kit::marco().show(ui, |ui| {
        f(ui);
    });
}

const ALTO_GRAFICO: f32 = 112.0;

/// Nombre arriba, en tenue; el valor de ahora grande, con un punto del color de su grafico.
fn encabezado(ui: &mut egui::Ui, nombre: &str, valor: &str, detalle: &str, color: Color32) {
    use crate::diseno::tipo;
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 16.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 3.5, color);
        ui.label(RichText::new(nombre).strong().size(tipo::CHICO + 0.5).color(tenue()));
    });
    ui.add(egui::Label::new(RichText::new(valor).strong().size(tipo::TITULO + 2.0).color(texto())).truncate());
    ui.add(egui::Label::new(RichText::new(if detalle.trim().is_empty() { " " } else { detalle }).size(tipo::CHICO - 0.5).color(tenue())).truncate());
    ui.add_space(crate::diseno::espacio::S);
}

/// Tarjeta con el valor de ahora y el grafico del ultimo minuto.
#[allow(clippy::too_many_arguments)]
fn bloque(ui: &mut egui::Ui, nombre: &str, valor: &str, detalle: &str, h: &VecDeque<f32>, max: f32, tope: &str, color: Color32) {
    tarjeta_ui(ui, |ui| {
        ui.set_width(ui.available_width());
        encabezado(ui, nombre, valor, detalle, color);
        let r = grafico(ui, h, max, color, ALTO_GRAFICO);
        // Escala a la derecha (tope y mitad) y el tiempo abajo: se leen sin tapar la curva reciente.
        let p = ui.painter();
        let letra = egui::FontId::proportional(crate::diseno::tipo::NOTA - 1.0);
        let col = mezcla(tenue(), tarjeta(), 0.15);
        p.text(r.left_top() + egui::vec2(0.0, 3.0), egui::Align2::LEFT_TOP, tope, letra.clone(), col);
        p.text(r.left_bottom() + egui::vec2(0.0, 3.0), egui::Align2::LEFT_TOP, crate::i18n::tr("hace 60 s"), letra.clone(), col);
        p.text(r.right_bottom() + egui::vec2(0.0, 3.0), egui::Align2::RIGHT_TOP, crate::i18n::tr("ahora"), letra, col);
        ui.add_space(crate::diseno::espacio::M);
    });
}

/// Una barra por nucleo, con su pista y la punta redondeada.
fn barras(ui: &mut egui::Ui, v: &[f32], color: Color32, alto: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), alto), Sense::hover());
    let p = ui.painter_at(r);
    let paso = r.width() / v.len().max(1) as f32;
    let hueco = (paso * 0.28).clamp(2.0, 6.0);
    for (i, u) in v.iter().enumerate() {
        let x = r.left() + paso * i as f32;
        let caja = egui::Rect::from_min_max(egui::pos2(x + hueco / 2.0, r.top()), egui::pos2(x + paso - hueco / 2.0, r.bottom()));
        let rad = CornerRadius::same(((caja.width() / 2.0).min(5.0)) as u8);
        p.rect_filled(caja, rad, mezcla(tarjeta(), texto(), 0.045));
        let alto_lleno = (caja.height() * u / 100.0).max(caja.width().min(6.0));
        let lleno = egui::Rect::from_min_max(egui::pos2(caja.left(), caja.bottom() - alto_lleno), caja.max);
        // Mas intenso cuanto mas trabaja el nucleo.
        p.rect_filled(lleno, rad, color.gamma_multiply(0.55 + 0.45 * (u / 100.0).clamp(0.0, 1.0)));
    }
}

/// Tarjeta con una lista de datos.
fn datos(ui: &mut egui::Ui, titulo: &str, filas: &[(&str, String)]) {
    tarjeta_ui(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(RichText::new(titulo).strong().color(texto()));
        for (a, b) in filas {
            ui.horizontal(|ui| {
                ui.label(RichText::new(*a).color(tenue()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(b).color(texto())).truncate());
                });
            });
        }
    });
}

/// Curva suave que pasa por todos los puntos (Catmull-Rom), sin pasarse del alto del grafico.
fn suavizar(puntos: &[egui::Pos2], arriba: f32, abajo: f32) -> Vec<egui::Pos2> {
    if puntos.len() < 3 {
        return puntos.to_vec();
    }
    let mut out = Vec::with_capacity(puntos.len() * 6);
    for i in 0..puntos.len() - 1 {
        let p0 = puntos[i.saturating_sub(1)];
        let (p1, p2) = (puntos[i], puntos[i + 1]);
        let p3 = puntos[(i + 2).min(puntos.len() - 1)];
        for k in 0..6 {
            let t = k as f32 / 6.0;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
            out.push(egui::pos2(f(p0.x, p1.x, p2.x, p3.x), f(p0.y, p1.y, p2.y, p3.y).clamp(arriba, abajo)));
        }
    }
    out.push(*puntos.last().unwrap());
    out
}

/// Grafico de linea con relleno degradado (valores de 0 a `max`).
fn grafico(ui: &mut egui::Ui, datos: &VecDeque<f32>, max: f32, color: Color32, alto: f32) -> egui::Rect {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), alto), Sense::hover());
    let p = ui.painter_at(r.expand(4.0));
    // Guias horizontales punteadas y muy tenues: orientan sin competir con la curva.
    let guia = mezcla(tarjeta(), texto(), 0.08);
    for k in 0..=4 {
        let y = r.top() + r.height() * k as f32 / 4.0;
        if k == 4 {
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], Stroke::new(1.0, mezcla(tarjeta(), texto(), 0.14)));
        } else {
            p.extend(egui::Shape::dashed_line(&[egui::pos2(r.left(), y), egui::pos2(r.right(), y)], Stroke::new(1.0, guia), 2.0, 4.0));
        }
    }
    if datos.len() < 2 {
        return r;
    }
    let max = max.max(1e-3);
    let paso = r.width() / (HISTORIA - 1) as f32;
    let x0 = r.right() - paso * (datos.len() - 1) as f32;
    let crudos: Vec<egui::Pos2> = datos.iter().enumerate().map(|(i, v)| egui::pos2(x0 + paso * i as f32, r.bottom() - (v / max).clamp(0.0, 1.0) * (r.height() - 2.0))).collect();
    let puntos = suavizar(&crudos, r.top() + 1.0, r.bottom());
    // Relleno: del color del grafico arriba a transparente abajo.
    let mut malla = egui::Mesh::default();
    let (arriba, abajo) = (color.gamma_multiply(0.26), color.gamma_multiply(0.0));
    for (i, q) in puntos.iter().enumerate() {
        malla.colored_vertex(*q, arriba);
        malla.colored_vertex(egui::pos2(q.x, r.bottom()), abajo);
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            malla.add_triangle(b, b + 1, b + 2);
            malla.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    p.add(egui::Shape::mesh(malla));
    p.add(egui::Shape::line(puntos.clone(), Stroke::new(1.75, color)));
    // El valor de ahora: punto con aro del color de la tarjeta.
    let ultimo = *crudos.last().unwrap();
    p.circle_filled(ultimo, 4.5, tarjeta());
    p.circle_filled(ultimo, 3.0, color);
    r
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(500));
        let viva = {
            let mut u = self.c.ultima.lock().unwrap();
            let ev = std::mem::take(&mut u.eventos);
            for e in ev {
                self.eventos.push_front(e);
            }
            u.clone()
        };
        // En pausa se muestra la foto congelada (el muestreo sigue por detras).
        let m = match &self.pausa {
            Some((f, _)) => f.clone(),
            None => viva,
        };
        // Iconos listos.
        let listos: Vec<_> = std::mem::take(&mut self.cola_iconos.lock().unwrap().1);
        for (r, w, h, px) in listos {
            let t = (w > 0).then(|| ctx.load_texture(&r, egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR));
            self.iconos.insert(r, t);
        }
        self.eventos.truncate(500);
        kit::lienzo(ui);
        let ram = if m.ram_total > 0 { m.ram_usada as f32 * 100.0 / m.ram_total as f32 } else { 0.0 };
        let grabando = self.c.registro.lock().map(|r| r.is_some()).unwrap_or(false);
        kit::panel_lateral(ui, "--tareas", |ui| {
            let tr = crate::i18n::tr;
            for (p, i, n, cuenta) in [(Pest::Procesos, "tareas", tr("Procesos"), Some(m.procs.len())), (Pest::Rendimiento, "actividad", tr("Rendimiento"), None), (Pest::Registro, "documento", tr("Registro"), None)] {
                if kit::entrada(ui, i, n, cuenta, self.pest == p).clicked() {
                    self.pest = p;
                }
            }
            if grabando && ui.available_width() > 80.0 {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new(format!("● {}", tr("Grabando"))).size(12.5).color(kit::peligro()));
                });
            }
            // El estado del equipo, siempre a la vista sea cual sea la pagina. Un clic lleva al detalle.
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let mut medidas = vec![("CPU", format!("{:.0} %", m.cpu), m.cpu / 100.0, kit::tono(0)), (tr("Memoria"), format!("{ram:.0} %"), ram / 100.0, kit::tono(4))];
                if let Some(g) = m.equipo.gpu {
                    medidas.push(("GPU", format!("{g:.0} %"), g / 100.0, kit::acento()));
                }
                for (n, v, f, c) in medidas.into_iter().rev() {
                    if kit::medidor(ui, n, &v, f, c).clicked() {
                        self.pest = Pest::Rendimiento;
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
            let tr = crate::i18n::tr;
            let t = match self.pest {
                Pest::Procesos => tr("Procesos"),
                Pest::Rendimiento => tr("Rendimiento"),
                Pest::Registro => tr("Registro"),
            };
            kit::cabecera(ui, t, "", |ui| {
                if crate::ayuda::boton(ui) {
                    self.ayuda = !self.ayuda;
                }
                if self.pest != Pest::Registro {
                    let pausado = self.pausa.is_some();
                    let r = kit::boton_icono(ui, if pausado { "play" } else { "pausa" }, if pausado { tr("Reanudar") } else { tr("Congela la lista para revisarla con calma (el muestreo sigue por detrás)") }, pausado);
                    if r.clicked() {
                        self.pausa = if pausado { None } else { Some((m.clone(), hora())) };
                        self.hist_pausa = if pausado { None } else { self.c.hist.lock().ok().map(|h| h.clone()) };
                    }
                    if let Some((_, h)) = &self.pausa {
                        kit::ficha(ui, &crate::i18n::fmt("En pausa · foto de las {}", &[h]), kit::aviso());
                    }
                }
                if self.pest == Pest::Procesos {
                    kit::buscar(ui, &mut self.filtro, tr("Buscar proceso o PID…"), 210.0);
                }
            });
            match self.pest {
                Pest::Procesos => self.procesos(ui, &m),
                Pest::Rendimiento => self.rendimiento(ui, &m),
                Pest::Registro => self.registro(ui),
            }
        });
        if self.ayuda {
            let mut a = true;
            crate::ayuda::ventana(
                ui.ctx(),
                &mut a,
                &[
                    (crate::i18n::tr("Buscar"), crate::i18n::tr("Escribe parte del nombre, la descripción o el editor de un proceso.")),
                    (crate::i18n::tr("Pausar"), crate::i18n::tr("Congela la lista y los gráficos para revisarlos con calma. Reanudar vuelve a los datos al día.")),
                    (crate::i18n::tr("Por programa / Todos / Árbol"), crate::i18n::tr("Agrupa los procesos por programa, los muestra uno por uno, o según quién abrió a quién.")),
                    (crate::i18n::tr("Ordenar"), crate::i18n::tr("Clic en el título de una columna. Otro clic invierte el orden.")),
                    (crate::i18n::tr("Clic en un proceso"), crate::i18n::tr("Muestra abajo sus detalles: ruta, editor, versión, memoria, hilos y más.")),
                    (crate::i18n::tr("Clic derecho"), crate::i18n::tr("Finalizar, abrir la ubicación en Vantel Archivos, copiar la ruta o cambiar la prioridad.")),
                    (crate::i18n::tr("Finalizar tarea"), crate::i18n::tr("Cierra el proceso marcado (pide confirmación).")),
                    (crate::i18n::tr("Rendimiento"), crate::i18n::tr("Gráficos de CPU, memoria, disco y red.")),
                    (crate::i18n::tr("Registro"), crate::i18n::tr("Anota qué procesos se abren y cierran mientras está grabando.")),
                ],
            );
            self.ayuda = a;
        }
        // Confirmacion de finalizar.
        if let Some((pids, nombre)) = self.confirmar.clone() {
            let tr = crate::i18n::tr;
            egui::Window::new(tr("Finalizar")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                ui.label(crate::i18n::fmt("¿Finalizar {}? Lo que no esté guardado se pierde.", &[&nombre]));
                ui.horizontal(|ui| {
                    if kit::destructivo(ui, tr("Finalizar"), true) {
                        let n = finalizar(&pids);
                        self.aviso = Some(if n == pids.len() { crate::i18n::fmt("{} finalizado.", &[&nombre]) } else { crate::i18n::fmt("Se finalizaron {} de {}. Los demás necesitan permisos de administrador.", &[&n, &pids.len()]) });
                        self.confirmar = None;
                    }
                    if kit::secundario(ui, tr("Cancelar"), true) {
                        self.confirmar = None;
                    }
                });
            });
        }
    }
}

impl App {
    fn procesos(&mut self, ui: &mut egui::Ui, m: &Muestra) {
        let tr = crate::i18n::tr;
        ui.horizontal(|ui| {
            kit::segmentos_de(ui, &mut self.modo, &[(Modo::Grupos, tr("Por programa")), (Modo::Lista, tr("Todos")), (Modo::Arbol, tr("Árbol"))], 330.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let sel = self.sel.and_then(|s| m.procs.iter().find(|p| p.pid == s));
                if kit::secundario(ui, tr("Finalizar tarea"), sel.is_some()) {
                    if let Some(p) = sel {
                        self.confirmar = Some((self.pids_de(m, p), p.exe.clone()));
                    }
                }
                if let Some(a) = &self.aviso {
                    ui.label(RichText::new(a).color(tenue()));
                }
            });
        });
        ui.add_space(4.0);

        // Filas a mostrar: (nivel de sangria, proceso con valores sumados si es grupo, cantidad).
        let f = self.filtro.trim().to_lowercase();
        let coincide = |p: &Proc| f.is_empty() || p.exe.to_lowercase().contains(&f) || p.descripcion.to_lowercase().contains(&f) || p.editor.to_lowercase().contains(&f) || p.pid.to_string() == f;
        let mut filas: Vec<(usize, Proc, usize)> = match self.modo {
            Modo::Lista => m.procs.iter().filter(|p| coincide(p)).map(|p| (0, p.clone(), 1)).collect(),
            Modo::Grupos => {
                let mut g: HashMap<String, (Proc, usize)> = HashMap::new();
                for p in m.procs.iter().filter(|p| coincide(p)) {
                    let e = g.entry(p.exe.to_lowercase()).or_insert_with(|| (Proc { ram: 0, cpu: 0.0, disco: 0.0, hilos: 0, ..p.clone() }, 0));
                    e.0.cpu += p.cpu;
                    e.0.ram += p.ram;
                    e.0.disco += p.disco;
                    e.0.hilos += p.hilos;
                    e.1 += 1;
                }
                g.into_values().map(|(p, n)| (0, p, n)).collect()
            }
            Modo::Arbol => Vec::new(),
        };
        if self.modo != Modo::Arbol {
            let (col, desc) = (self.col, self.desc);
            filas.sort_by(|a, b| {
                let o = match col {
                    Col::Nombre => a.1.exe.to_lowercase().cmp(&b.1.exe.to_lowercase()),
                    Col::Pid => a.1.pid.cmp(&b.1.pid),
                    Col::Cpu => a.1.cpu.partial_cmp(&b.1.cpu).unwrap_or(std::cmp::Ordering::Equal),
                    Col::Ram => a.1.ram.cmp(&b.1.ram),
                    Col::Disco => a.1.disco.partial_cmp(&b.1.disco).unwrap_or(std::cmp::Ordering::Equal),
                    Col::Hilos => a.1.hilos.cmp(&b.1.hilos),
                };
                // Empates (muchos procesos en 0 %): siempre el mismo orden, por nombre y PID,
                // para que la lista no salte (los grupos salen de un HashMap sin orden fijo).
                let o = if desc { o.reverse() } else { o };
                o.then_with(|| a.1.exe.to_lowercase().cmp(&b.1.exe.to_lowercase())).then(a.1.pid.cmp(&b.1.pid))
            });
        } else {
            // Arbol: raices (padre inexistente) y sus hijos en profundidad.
            let pids: HashSet<u32> = m.procs.iter().map(|p| p.pid).collect();
            let mut hijos: HashMap<u32, Vec<&Proc>> = HashMap::new();
            let mut raices = Vec::new();
            for p in &m.procs {
                if p.padre != p.pid && pids.contains(&p.padre) {
                    hijos.entry(p.padre).or_default().push(p);
                } else {
                    raices.push(p);
                }
            }
            raices.sort_by_key(|p| p.exe.to_lowercase());
            fn rec<'a>(p: &'a Proc, n: usize, hijos: &HashMap<u32, Vec<&'a Proc>>, out: &mut Vec<(usize, Proc, usize)>, vistos: &mut HashSet<u32>) {
                if !vistos.insert(p.pid) || n > 40 {
                    return;
                }
                out.push((n, p.clone(), 1));
                if let Some(hs) = hijos.get(&p.pid) {
                    for h in hs {
                        rec(h, n + 1, hijos, out, vistos);
                    }
                }
            }
            let mut vistos = HashSet::new();
            for r in raices {
                rec(r, 0, &hijos, &mut filas, &mut vistos);
            }
            if !f.is_empty() {
                filas.retain(|x| coincide(&x.1));
            }
        }

        // Cabecera
        // En ventanas angostas la prioridad se deja para el detalle: el nombre necesita ese lugar.
        let ancho_total = ui.available_width() - 12.0;
        let anchos = [0.0, 66.0, 72.0, 96.0, 96.0, 60.0, if ancho_total > 820.0 { 120.0 } else { 0.0 }];
        let disponible = (ancho_total - anchos[1..].iter().sum::<f32>()).max(180.0);
        // Nombre (con icono) y descripcion se reparten el espacio libre.
        let ancho_nombre = if disponible > 280.0 { (disponible * 0.55).max(170.0) } else { disponible };
        let ancho_desc = disponible - ancho_nombre;
        let cab = [(Col::Nombre, tr("Nombre")), (Col::Pid, "PID"), (Col::Cpu, "CPU"), (Col::Ram, tr("Memoria")), (Col::Disco, tr("Disco")), (Col::Hilos, tr("Hilos"))];
        {
            // Los titulos usan las mismas medidas que las filas: cada uno queda sobre su columna.
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::hover());
            let (mut x, y) = (r.left() + 6.0, r.center().y);
            let letra = egui::FontId::proportional(12.5);
            for (k, (c, n)) in cab.iter().enumerate() {
                let w = if k == 0 { ancho_nombre } else { anchos[k] };
                let zona = egui::Rect::from_min_size(egui::pos2(x - 4.0, r.top()), egui::vec2(w, r.height()));
                let resp = ui.interact(zona, ui.id().with(("col", k)), Sense::click());
                let elegida = self.col == *c;
                let flecha = if elegida { if self.desc { " ↓" } else { " ↑" } } else { "" };
                let (pos, al) = if k == 0 { (egui::pos2(x + 24.0, y), egui::Align2::LEFT_CENTER) } else { (egui::pos2(x + w - 14.0, y), egui::Align2::RIGHT_CENTER) };
                ui.painter().text(pos, al, format!("{n}{flecha}"), letra.clone(), if elegida || resp.hovered() { texto() } else { tenue() });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *n));
                if resp.clicked() {
                    if elegida {
                        self.desc = !self.desc;
                    } else {
                        self.col = *c;
                        self.desc = *c != Col::Nombre && *c != Col::Pid;
                    }
                }
                x += w;
                if k == 0 {
                    if ancho_desc > 0.0 {
                        ui.painter().text(egui::pos2(x, y), egui::Align2::LEFT_CENTER, tr("Descripción"), letra.clone(), tenue());
                    }
                    x += ancho_desc;
                }
            }
            if anchos[6] > 0.0 {
                ui.painter().text(egui::pos2(x, y), egui::Align2::LEFT_CENTER, tr("Prioridad"), letra, tenue());
            }
        }
        ui.separator();
        let alto_fila = 30.0 + crate::aspecto::holgura();
        let todos = m.procs.clone();
        let elegido_p = self.sel.and_then(|s| m.procs.iter().find(|p| p.pid == s)).cloned();
        let alto_det = if elegido_p.is_some() { 190.0 } else { 0.0 };
        egui::ScrollArea::vertical().max_height((ui.available_height() - alto_det).max(80.0)).auto_shrink([false, false]).show_rows(ui, alto_fila, filas.len(), |ui, rango| {
            for (nivel, p, n) in &filas[rango] {
                let elegido = self.sel == Some(p.pid);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), alto_fila), Sense::click());
                let (_, tinta) = kit::resaltar(ui.painter(), r, elegido as u8 as f32, resp.hovered() as u8 as f32);
                let tinta = if elegido { tinta } else { texto() };
                let tinta2 = if elegido { mezcla(tinta, kit::hoja(), 0.25) } else { tenue() };
                // Mapa de calor suave en CPU y memoria, como el de Windows.
                // Sin carga no hay celda: solo se pinta lo que trabaja, de ambar a rojo.
                let calor = |v: f32| {
                    let v = (v / 100.0).clamp(0.0, 1.0);
                    (v > 0.02 && !elegido).then(|| mezcla(kit::hoja(), mezcla(kit::aviso(), kit::peligro(), (v * 1.4 - 0.4).max(0.0)), 0.08 + 0.40 * v))
                };
                let mut x = r.left() + 6.0;
                let y = r.center().y;
                let pinta = |ui: &egui::Ui, x: f32, w: f32, t: &str, fondo: Option<Color32>, der: bool| {
                    if let Some(f) = fondo {
                        ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x - 4.0, r.top() + 2.0), egui::vec2(w - 4.0, r.height() - 4.0)), kit::rchico(5), f);
                    }
                    let (pos, al) = if der { (egui::pos2(x + w - 14.0, y), egui::Align2::RIGHT_CENTER) } else { (egui::pos2(x, y), egui::Align2::LEFT_CENTER) };
                    ui.painter().text(pos, al, t, egui::FontId::proportional(13.0), tinta);
                };
                let sangria = *nivel as f32 * 16.0;
                let nombre = if *n > 1 { format!("{} ({n})", p.exe) } else { p.exe.clone() };
                // Icono del ejecutable (se pide una vez por ruta).
                let ir = egui::Rect::from_center_size(egui::pos2(x + sangria + 9.0, y), egui::vec2(18.0, 18.0));
                let clave = p.ruta.to_lowercase();
                let estado = self.iconos.get(&clave).map(|t| t.as_ref().map(|t| t.id()));
                match estado {
                    Some(Some(id)) => {
                        ui.painter().image(id, ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    otro => {
                        if otro.is_none() && !p.ruta.is_empty() {
                            self.iconos.insert(clave.clone(), None);
                            self.cola_iconos.lock().unwrap().0.push_back(p.ruta.clone());
                        }
                        ui.painter().rect_filled(ir.shrink(1.0), kit::rchico(4), mezcla(tarjeta(), verde(), 0.25));
                        let ini: String = p.exe.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        ui.painter().text(ir.center(), egui::Align2::CENTER_CENTER, ini, egui::FontId::proportional(11.0), tinta);
                    }
                }
                kit::recortado(ui.painter(), x + sangria + 24.0, y, ancho_nombre - sangria - 34.0, &nombre, 13.0, tinta);
                x += ancho_nombre;
                if ancho_desc > 0.0 {
                    kit::recortado(ui.painter(), x, y, ancho_desc - 12.0, &p.descripcion, 12.5, tinta2);
                }
                x += ancho_desc;
                pinta(ui, x, anchos[1], &if *n > 1 { String::new() } else { p.pid.to_string() }, None, true);
                x += anchos[1];
                pinta(ui, x, anchos[2], &format!("{} %", crate::i18n::decimal(p.cpu as f64, 1)), calor(p.cpu * 4.0), true);
                x += anchos[2];
                pinta(ui, x, anchos[3], &crate::procesos::memoria(p.ram), calor((p.ram as f32 / m.ram_total.max(1) as f32) * 400.0), true);
                x += anchos[3];
                pinta(ui, x, anchos[4], &velocidad(p.disco), None, true);
                x += anchos[4];
                pinta(ui, x, anchos[5], &p.hilos.to_string(), None, true);
                x += anchos[5];
                if anchos[6] > 0.0 {
                    pinta(ui, x, anchos[6], tr(nombre_prioridad(p.prioridad)), None, false);
                }
                if resp.clicked() || resp.secondary_clicked() {
                    self.sel = Some(p.pid);
                }
                let (pids, exe, ruta, pid) = (self.pids_de(m, p), p.exe.clone(), p.ruta.clone(), p.pid);
                resp.context_menu(|ui| {
                    if ui.button(tr("Finalizar tarea")).clicked() {
                        self.confirmar = Some((pids.clone(), exe.clone()));
                        ui.close();
                    }
                    if ui.button(tr("Finalizar el árbol de procesos")).clicked() {
                        let mut t = Vec::new();
                        for q in &pids {
                            t.extend(descendientes(&todos, *q));
                        }
                        self.confirmar = Some((t, exe.clone()));
                        ui.close();
                    }
                    ui.menu_button(tr("Prioridad"), |ui| {
                        for (n, c) in [(crate::i18n::tr("Alta"), HIGH_PRIORITY_CLASS), (crate::i18n::tr("Superior a la normal"), ABOVE_NORMAL_PRIORITY_CLASS), (crate::i18n::tr("Normal"), NORMAL_PRIORITY_CLASS), (crate::i18n::tr("Inferior a la normal"), BELOW_NORMAL_PRIORITY_CLASS), (crate::i18n::tr("Baja"), IDLE_PRIORITY_CLASS)] {
                            if ui.button(tr(n)).clicked() {
                                let ok = pids.iter().all(|p| poner_prioridad(*p, c));
                                self.aviso = Some(if ok { crate::i18n::fmt("Prioridad de {}: {}", &[&exe, &tr(n)]) } else { tr("No se pudo cambiar la prioridad (puede necesitar permisos de administrador).").into() });
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    let hay_ruta = !ruta.is_empty();
                    if ui.add_enabled(hay_ruta, egui::Button::new(tr("Abrir la ubicación"))).clicked() {
                        crate::abrir_ubicacion(&ruta);
                        ui.close();
                    }
                    if ui.add_enabled(hay_ruta, egui::Button::new(tr("Propiedades"))).clicked() {
                        if let Ok(e) = std::env::current_exe() {
                            let _ = std::process::Command::new(e).arg("--propiedades").arg(&ruta).spawn();
                        }
                        ui.close();
                    }
                    if ui.add_enabled(hay_ruta, egui::Button::new(tr("Copiar ruta"))).clicked() {
                        ui.ctx().copy_text(ruta.clone());
                        ui.close();
                    }
                    if ui.button(tr("Buscar en la web")).clicked() {
                        crate::abrir("explorer.exe", &format!("https://www.google.com/search?q={}", exe.replace(' ', "+")));
                        ui.close();
                    }
                    ui.separator();
                    ui.label(RichText::new(format!("PID {pid}")).color(tenue()));
                });
            }
        });
        // Detalles del proceso elegido.
        if let Some(p) = elegido_p {
            ui.add_space(6.0);
            tarjeta_ui(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(Some(t)) = self.iconos.get(&p.ruta.to_lowercase()) {
                        ui.add(egui::Image::new((t.id(), egui::vec2(32.0, 32.0))));
                    }
                    ui.vertical(|ui| {
                        let titulo = if p.descripcion.is_empty() { p.exe.clone() } else { format!("{}  ·  {}", p.descripcion, p.exe) };
                        ui.label(RichText::new(titulo).strong().size(15.0).color(texto()));
                        ui.label(RichText::new(if p.ruta.is_empty() { tr("Ruta no disponible (proceso del sistema o protegido)") } else { p.ruta.as_str() }).color(tenue()));
                    });
                });
                ui.add_space(4.0);
                let padre = m.procs.iter().find(|q| q.pid == p.padre).map(|q| format!("{} ({})", q.exe, q.pid)).unwrap_or_else(|| p.padre.to_string());
                let datos = [
                    (tr("Editor"), p.editor.clone()),
                    (tr("Versión"), p.version.clone()),
                    ("PID", p.pid.to_string()),
                    (tr("Abierto por"), padre),
                    (tr("Inicio"), p.inicio.clone()),
                    ("CPU", format!("{} %", crate::i18n::decimal(p.cpu as f64, 1))),
                    (tr("Memoria privada"), tamano(p.ram)),
                    (tr("Memoria en uso"), tamano(p.trabajo)),
                    (tr("Disco"), velocidad(p.disco)),
                    (tr("Hilos"), p.hilos.to_string()),
                    ("Handles", p.handles.to_string()),
                    (tr("Prioridad"), tr(nombre_prioridad(p.prioridad)).to_string()),
                ];
                egui::Grid::new("detalle_proc").num_columns(8).spacing([14.0, 3.0]).show(ui, |ui| {
                    for (k, (a, b)) in datos.iter().enumerate() {
                        ui.label(RichText::new(*a).color(tenue()));
                        ui.label(RichText::new(if b.is_empty() { "—" } else { b.as_str() }).color(texto()));
                        if k % 4 == 3 {
                            ui.end_row();
                        }
                    }
                });
            });
        }
    }

    /// PIDs que representa una fila (en "Por programa", todos los de ese ejecutable).
    fn pids_de(&self, m: &Muestra, p: &Proc) -> Vec<u32> {
        if self.modo == Modo::Grupos {
            m.procs.iter().filter(|q| q.exe.eq_ignore_ascii_case(&p.exe)).map(|q| q.pid).collect()
        } else {
            vec![p.pid]
        }
    }

    fn rendimiento(&mut self, ui: &mut egui::Ui, m: &Muestra) {
        let tr = crate::i18n::tr;
        let hist = match &self.hist_pausa {
            Some(h) => h.clone(),
            None => self.c.hist.lock().map(|h| h.clone()).unwrap_or_default(),
        };
        let max_disco = hist[2].iter().cloned().fold(1_048_576.0f32, f32::max);
        let max_red = hist[3].iter().cloned().fold(131_072.0f32, f32::max);
        let ram_pct = if m.ram_total > 0 { m.ram_usada as f32 * 100.0 / m.ram_total as f32 } else { 0.0 };
        let e = &m.equipo;
        let grados = |t: Option<f32>| t.map(|t| format!(" · {t:.0} °C")).unwrap_or_default();
        let (azul, lila, verde_, naranja, rosa) = (Color32::from_rgb(56, 189, 248), Color32::from_rgb(167, 139, 250), Color32::from_rgb(74, 222, 128), Color32::from_rgb(251, 146, 60), Color32::from_rgb(244, 114, 182));
        let (azul, lila, verde_, naranja, rosa) = if crate::tema::t().estados.is_some() {
            use crate::tema::{estado, Estado};
            let c = |e| crate::ajustes::c32(estado(e));
            (c(Estado::Info), c(Estado::Extra), c(Estado::Bien), c(Estado::Alerta), crate::kit::acento())
        } else {
            (azul, lila, verde_, naranja, rosa)
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(crate::diseno::espacio::M, crate::diseno::espacio::M);
            ui.columns(2, |c| {
                bloque(&mut c[0], "CPU", &format!("{:.0} %{}", m.cpu, grados(e.cpu_temp)), &e.cpu_nombre, &hist[0], 100.0, "100 %", azul);
                bloque(&mut c[1], tr("Memoria"), &format!("{} / {} ({ram_pct:.0} %)", tamano(m.ram_usada), tamano(m.ram_total)), &[e.ram_tipo.clone(), if e.ram_mts_config > 0 { format!("{} MT/s", e.ram_mts_config) } else { String::new() }].join(" "), &hist[1], 100.0, "100 %", lila);
            });
            ui.columns(2, |c| {
                let uso = e.gpu.map(|g| format!("{g:.0} %{}", grados(e.gpu_temp))).unwrap_or_else(|| "–".into());
                bloque(&mut c[0], "GPU", &uso, &e.gpu_nombre, &hist[4], 100.0, "100 %", rosa);
                bloque(&mut c[1], tr("Disco"), &velocidad(m.disco), tr("Lectura y escritura de todos los programas"), &hist[2], max_disco, &velocidad(max_disco as f64), verde_);
            });
            ui.columns(2, |c| {
                bloque(&mut c[0], tr("Red"), &format!("↓ {}   ↑ {}", velocidad(m.red_bajada), velocidad(m.red_subida)), tr("Bajada y subida juntas"), &hist[3], max_red, &velocidad(max_red as f64), naranja);
                tarjeta_ui(&mut c[1], |ui| {
                    ui.set_width(ui.available_width());
                    encabezado(ui, tr("Núcleos"), &crate::i18n::fmt("{} físicos · {} lógicos", &[&e.nucleos_fisicos, &m.nucleos.len().max(e.nucleos)]), tr("Uso de cada núcleo lógico"), azul);
                    barras(ui, &m.nucleos, azul, ALTO_GRAFICO);
                });
            });
            ui.columns(3, |c| {
                let gb = |v: f32| format!("{v:.1} GB");
                let s = m.encendido;
                datos(&mut c[0], tr("Equipo"), &[
                    (tr("Velocidad"), format!("{} GHz", crate::i18n::decimal(e.cpu_ghz as f64, 2))),
                    (tr("Velocidad base"), format!("{} GHz", crate::i18n::decimal(e.cpu_base_mhz as f64 / 1000.0, 2))),
                    (tr("Caché L3"), format!("{:.0} MB", e.l3_mb)),
                    (tr("Procesos"), m.procs.len().to_string()),
                    (tr("Hilos"), m.hilos.to_string()),
                    ("Handles", m.procs.iter().map(|p| p.handles as u64).sum::<u64>().to_string()),
                    (tr("Encendido hace"), format!("{}d {:02}:{:02}:{:02}", s / 86400, s / 3600 % 24, s / 60 % 60, s % 60)),
                ]);
                datos(&mut c[1], tr("Memoria"), &[
                    (tr("Disponible"), tamano(m.ram_total.saturating_sub(m.ram_usada))),
                    (tr("Comprometida"), format!("{} / {}", gb(e.comprometida_gb), gb(e.comprometida_max_gb))),
                    (tr("En caché"), gb(e.ram_cache_gb)),
                    (tr("Módulos"), format!("{} / {}", e.ram_modulos.len(), e.ram_ranuras)),
                    (tr("Memoria de video"), format!("{} / {}", gb(e.vram_usada_gb), gb(e.vram_gb))),
                    (tr("Video: decodificar"), format!("{:.0} %", e.gpu_decodif)),
                    (tr("Controlador"), e.gpu_driver.clone()),
                ]);
                tarjeta_ui(&mut c[2], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(tr("Discos")).strong().color(texto()));
                    for d in &e.discos {
                        let usado = (d.total_gb - d.libre_gb).max(0.0);
                        let f = usado / d.total_gb.max(0.1);
                        ui.add(egui::Label::new(RichText::new(format!("{} {}", d.letra, d.nombre)).color(texto())).truncate());
                        kit::avance(ui, Some(f), if f > 0.9 { kit::peligro() } else { verde_ });
                        ui.label(RichText::new(crate::i18n::fmt("{} libres de {}", &[&gb(d.libre_gb), &gb(d.total_gb)])).small().color(tenue()));
                    }
                });
            });
        });
    }

    fn registro(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let grabando = self.c.registro.lock().map(|r| r.as_ref().map(|x| (x.ruta.clone(), x.filas))).unwrap_or(None);
        tarjeta_ui(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tr("Graba a un archivo CSV (se abre en Excel) el uso del equipo y de los procesos que pasan el umbral, más cada proceso que se abre o se cierra.")).color(tenue()));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Umbral de CPU por proceso:"));
                ui.add_enabled(grabando.is_none(), egui::Slider::new(&mut self.umbral, 0.0..=20.0).suffix(" %"));
                ui.separator();
                ui.label(tr("Cada:"));
                let mut ms = self.c.intervalo_ms.load(Ordering::Relaxed);
                egui::ComboBox::from_id_salt("intervalo").selected_text(format!("{} s", ms as f32 / 1000.0)).show_ui(ui, |ui| {
                    for v in [500u64, 1000, 2000, 5000, 10000] {
                        ui.selectable_value(&mut ms, v, format!("{} s", v as f32 / 1000.0));
                    }
                });
                self.c.intervalo_ms.store(ms, Ordering::Relaxed);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                match &grabando {
                    None => {
                        if kit::destructivo(ui, &format!("● {}", tr("Empezar a grabar")), true) {
                            let dir = carpeta_registros();
                            let _ = std::fs::create_dir_all(&dir);
                            let ruta = dir.join(format!("tareas-{}.csv", fecha_archivo()));
                            match std::fs::File::create(&ruta) {
                                Ok(f) => {
                                    let mut w = std::io::BufWriter::new(f);
                                    // BOM para que Excel lea bien los acentos.
                                    let _ = w.write_all(b"\xEF\xBB\xBF");
                                    let _ = writeln!(w, "hora,tipo,pid,nombre,cpu_%,memoria_bytes,disco_bytes_s,red_bajada_bytes_s,red_subida_bytes_s");
                                    *self.c.registro.lock().unwrap() = Some(Registro { archivo: w, ruta, umbral: self.umbral, filas: 0 });
                                }
                                Err(e) => self.aviso = Some(crate::explorador::datos::error_claro(&e)),
                            }
                        }
                    }
                    Some((ruta, filas)) => {
                        if kit::secundario(ui, &format!("■ {}", tr("Detener")), true) {
                            *self.c.registro.lock().unwrap() = None;
                            self.aviso = Some(crate::i18n::fmt("Registro guardado en {}", &[&ruta.display()]));
                        }
                        ui.label(RichText::new(crate::i18n::fmt("{} filas en {}", &[filas, &ruta.display()])).color(tenue()));
                    }
                }
                if kit::secundario(ui, tr("Abrir la carpeta de registros"), true) {
                    let d = carpeta_registros();
                    let _ = std::fs::create_dir_all(&d);
                    if std::env::current_exe().is_ok() {
                        let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&d).spawn();
                    }
                }
            });
            if let Some(a) = &self.aviso {
                ui.label(RichText::new(a).color(tenue()));
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Procesos que se abren y se cierran")).strong().color(texto()));
            if ui.small_button(tr("Limpiar")).clicked() {
                self.eventos.clear();
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (h, e) in &self.eventos {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(h).monospace().color(tenue()));
                    ui.label(RichText::new(e).color(texto()));
                });
            }
            if self.eventos.is_empty() {
                ui.label(RichText::new(tr("Todavía no hubo cambios.")).color(tenue()));
            }
        });
    }
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn mide_cada_nucleo() {
        let mut p = Vec::new();
        super::uso_nucleos(&mut p);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let v = super::uso_nucleos(&mut p);
        assert_eq!(v.len(), std::thread::available_parallelism().unwrap().get());
        assert!(v.iter().all(|u| (0.0..=100.0).contains(u)) && v.iter().any(|u| *u > 0.0), "{v:?}");
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let c = Arc::new(Compartido { ultima: Mutex::new(Muestra::default()), hist: Mutex::new(Default::default()), intervalo_ms: AtomicU64::new(300), registro: Mutex::new(None) });
    let d = c.clone();
    std::thread::spawn(move || muestrear(d));
    std::thread::sleep(Duration::from_millis(2500));
    let mut a = App { ayuda: false, c, pest: Pest::Procesos, filtro: String::new(), col: Col::Ram, desc: true, modo: Modo::Grupos, sel: None, confirmar: None, eventos: VecDeque::new(), umbral: 1.0, aviso: None, pausa: None, hist_pausa: None, iconos: HashMap::new(), cola_iconos: Arc::default() };
    for (n, p) in [("procesos", Pest::Procesos), ("rendimiento", Pest::Rendimiento)] {
        a.pest = p;
        crate::kit_foto::foto(&format!("tareas-{n}-{tema}"), 980, 680, tema, |ui| eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest()));
    }
}

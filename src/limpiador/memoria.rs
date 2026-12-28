//! «Liberar memoria»: les pide a los programas que suelten lo que no estan usando en este momento.
//! El numero baja al tiro, pero lo que hacia falta se vuelve a cargar: por eso va en naranjo y nunca
//! se hace solo.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::ProcessStatus::{EmptyWorkingSet, EnumProcesses};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA};

/// (en uso, total) en bytes.
pub fn estado() -> (u64, u64) {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    (m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys)
}

/// Devuelve (programas a los que se les pidio, bytes que bajaron).
pub fn liberar() -> (usize, u64) {
    let antes = estado().0;
    let mut ids = vec![0u32; 8192];
    let (mut n, mut hechos) = (0u32, 0);
    unsafe {
        if EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut n).is_ok() {
            for id in &ids[..n as usize / 4] {
                // Los de Windows y los de otras personas no se abren: quedan como estan.
                if let Ok(h) = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, false, *id) {
                    hechos += EmptyWorkingSet(h).is_ok() as usize;
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    (hechos, antes.saturating_sub(estado().0))
}

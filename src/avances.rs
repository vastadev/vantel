//! Lo que estan haciendo las apps de Vantel (bajar, copiar, convertir, comprimir), para que el notch lo
//! muestre en vivo. Cada app corre en su propio proceso y le cuenta a la barra con un mensaje.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Firma del mensaje.
pub const FIRMA: usize = 0x5641;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Avance {
    /// Quien y que: la misma clave actualiza la misma linea.
    pub clave: String,
    /// La bandera de la app («--descargas»): de ahi salen su icono y a donde lleva el clic.
    pub app: String,
    pub titulo: String,
    pub detalle: String,
    /// 0 a 1; None si no se sabe.
    pub fraccion: Option<f32>,
    /// Ya termino: se quita, y si trae titulo se avisa.
    pub fin: bool,
    /// Lo que quedo hecho, para abrirlo desde el aviso.
    pub archivo: String,
}

/// Le cuenta a la barra. False si no esta abierta.
pub fn contar(a: &Avance) -> bool {
    let Ok(b) = serde_json::to_vec(a) else { return false };
    unsafe {
        let Ok(h) = FindWindowW(crate::CLASE, None) else { return false };
        let c = COPYDATASTRUCT { dwData: FIRMA, cbData: b.len() as u32, lpData: b.as_ptr() as *mut _ };
        // Si la barra esta ocupada no se espera: el proximo aviso la alcanza.
        SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 300, None).0 == 1
    }
}

type Vivos = Vec<(Instant, Avance)>;
static VIVOS: Mutex<Vivos> = Mutex::new(Vec::new());

/// En la barra: llego un mensaje. True si era de estos.
pub fn recibir(c: &COPYDATASTRUCT) -> bool {
    if c.dwData != FIRMA || c.lpData.is_null() || c.cbData > 64 * 1024 {
        return false;
    }
    let b = unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
    let Ok(a) = serde_json::from_slice::<Avance>(b) else { return false };
    if let Some(t) = anotar(&mut VIVOS.lock().unwrap_or_else(|e| e.into_inner()), a) {
        if t.archivo.is_empty() {
            crate::notificaciones::notificar_propio(&t.titulo, &t.detalle);
        } else {
            crate::notificaciones::notificar_archivo(&t.titulo, &t.detalle, &t.archivo);
        }
    }
    true
}

/// Algo que pasa en la misma barra (una grabacion): sin mensajes de por medio.
pub fn poner(a: Avance) {
    anotar(&mut VIVOS.lock().unwrap_or_else(|e| e.into_inner()), a);
}

/// Cuenta en un hilo aparte como va algo largo, hasta que `f` devuelva None. Lo que termina antes de un
/// momento no llega a mostrarse.
pub fn seguir(clave: &str, app: &str, titulo: String, f: impl Fn() -> Option<(Option<f32>, String)> + Send + 'static) {
    if cfg!(test) {
        return;
    }
    let a = Avance { clave: format!("{clave}-{}", std::process::id()), app: app.into(), titulo, ..Default::default() };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        while let Some((fraccion, detalle)) = f() {
            contar(&Avance { fraccion, detalle, ..a.clone() });
            std::thread::sleep(Duration::from_millis(500));
        }
        contar(&Avance { clave: a.clave, fin: true, ..Default::default() });
    });
}

/// Devuelve lo que hay que avisar, si algo termino.
fn anotar(v: &mut Vivos, a: Avance) -> Option<Avance> {
    v.retain(|x| x.1.clave != a.clave);
    if a.fin {
        return (!a.titulo.is_empty()).then_some(a);
    }
    v.push((Instant::now(), a));
    None
}

/// Lo que esta en curso. Lo que no da senales hace rato (se cerro la app) se olvida.
pub fn lista() -> Vec<Avance> {
    let mut v = VIVOS.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|x| x.0.elapsed() < Duration::from_secs(12));
    v.iter().map(|x| x.1.clone()).collect()
}

/// Cuanto lleva lo que hace esa app de Vantel (por la ruta de su exe), para dibujarlo sobre su icono.
pub fn de_exe(ruta: &str) -> Option<f32> {
    let v = lista();
    if v.is_empty() {
        return None;
    }
    let app = crate::asociaciones::app_de_exe(ruta)?.0;
    let f: Vec<f32> = v.iter().filter(|a| a.app == app).filter_map(|a| a.fraccion).collect();
    (!f.is_empty()).then(|| f.iter().sum::<f32>() / f.len() as f32)
}

/// Para no contar cada paso: como mucho dos veces por segundo.
#[derive(Default)]
pub struct Ritmo(Option<Instant>);
impl Ritmo {
    pub fn toca(&mut self) -> bool {
        let si = self.0.is_none_or(|t| t.elapsed() > Duration::from_millis(500));
        if si {
            self.0 = Some(Instant::now());
        }
        si
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_linea_por_cosa() {
        let mut v = Vec::new();
        let a = |c: &str, f: f32| Avance { clave: c.into(), titulo: format!("T{c}"), fraccion: Some(f), ..Default::default() };
        assert_eq!(anotar(&mut v, a("1", 0.1)), None);
        assert_eq!(anotar(&mut v, a("2", 0.1)), None);
        assert_eq!(anotar(&mut v, a("1", 0.5)), None);
        assert_eq!(v.iter().map(|x| (x.1.clave.as_str(), x.1.fraccion)).collect::<Vec<_>>(), [("2", Some(0.1)), ("1", Some(0.5))]);
        assert_eq!(anotar(&mut v, Avance { fin: true, ..a("1", 1.0) }).unwrap().titulo, "T1");
        assert_eq!(anotar(&mut v, Avance { fin: true, clave: "2".into(), ..Default::default() }), None);
        assert!(v.is_empty());
        let mut r = Ritmo::default();
        assert!(r.toca() && !r.toca());
    }
}

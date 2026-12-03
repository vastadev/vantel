//! Modo diagnostico: mide la fluidez para encontrar que hace ver pegado el dock.
//!
//! Se activa iniciando Vantel con `--diagnostico`. Cada 2 segundos escribe un resumen en
//! `%APPDATA%\Vantel\diagnostico.txt`: cuadros por segundo del dock, cuanto tarda cada cuadro
//! (calcular y dibujar, y esperar a la pantalla), las pausas largas entre cuadros y todo lo
//! que bloqueo el hilo principal mas de 8 ms (con que ventana y que mensaje).

use std::cell::RefCell;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ACTIVO: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Datos {
    desde: Option<Instant>,
    ultimo_cuadro: Option<Instant>,
    cuadros: u32,
    /// Tiempo entre cuadros seguidos (ms).
    intervalos: Vec<f32>,
    dibujo: Vec<f32>,
    espera: Vec<f32>,
    /// Mensajes lentos: (que, ms).
    lentos: Vec<(String, f32)>,
}

thread_local! {
    static DATOS: RefCell<Datos> = RefCell::new(Datos::default());
}

pub fn activo() -> bool {
    ACTIVO.load(Ordering::Relaxed)
}

fn ruta() -> std::path::PathBuf {
    crate::config::carpeta().join("diagnostico.txt")
}

/// Activa el modo si Vantel se inicio con `--diagnostico`.
pub fn iniciar() {
    if std::env::args().any(|a| a == "--diagnostico") {
        ACTIVO.store(true, Ordering::Relaxed);
        let _ = std::fs::write(ruta(), format!("Diagnostico de Vantel {}\n\n", env!("CARGO_PKG_VERSION")));
    }
}

/// Un cuadro del dock: cuanto tardo en calcularse y dibujarse, y cuanto espero a la pantalla.
pub fn cuadro(dibujo: Duration, espera: Duration) {
    if !activo() {
        return;
    }
    DATOS.with(|d| {
        let mut d = d.borrow_mut();
        let ahora = Instant::now();
        if let Some(u) = d.ultimo_cuadro {
            let ms = ahora.duration_since(u).as_secs_f32() * 1000.0;
            // Una pausa mayor a medio segundo es que el dock estaba quieto, no un tiron.
            if ms < 500.0 {
                d.intervalos.push(ms);
            }
        }
        d.ultimo_cuadro = Some(ahora);
        d.cuadros += 1;
        d.dibujo.push(dibujo.as_secs_f32() * 1000.0);
        d.espera.push(espera.as_secs_f32() * 1000.0);
    });
    revisar();
}

/// Un mensaje de ventana que tardo `t` en procesarse.
pub fn mensaje(hwnd: windows::Win32::Foundation::HWND, msg: u32, wp: usize, t: Duration) {
    if !activo() {
        return;
    }
    let ms = t.as_secs_f32() * 1000.0;
    // El cuadro del dock se mide aparte (incluye la espera a la pantalla, que es normal).
    if ms >= 8.0 && msg != 0x8001 {
        let clase = unsafe {
            let mut c = [0u16; 64];
            let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut c);
            String::from_utf16_lossy(&c[..n.max(0) as usize])
        };
        let que = format!("{} en {} (wParam {})", nombre_mensaje(msg), if clase.is_empty() { "hilo".to_string() } else { clase }, wp);
        DATOS.with(|d| d.borrow_mut().lentos.push((que, ms)));
    }
    revisar();
}

fn nombre_mensaje(m: u32) -> String {
    match m {
        0x0005 => "WM_SIZE".into(),
        0x000F => "WM_PAINT".into(),
        0x0113 => "WM_TIMER".into(),
        0x0200 => "WM_MOUSEMOVE".into(),
        0x0201 => "WM_LBUTTONDOWN".into(),
        0x0202 => "WM_LBUTTONUP".into(),
        0x0205 => "WM_RBUTTONUP".into(),
        0x020A => "WM_MOUSEWHEEL".into(),
        0x02A3 => "WM_MOUSELEAVE".into(),
        0x0102 => "WM_CHAR".into(),
        0x0100 => "WM_KEYDOWN".into(),
        0x8001 => "WM_APP+1 (cuadro del dock)".into(),
        0x8002 => "WM_APP+2 (espacio del dock)".into(),
        0x8015 => "WM_APP+21 (abrir Inicio)".into(),
        _ => format!("mensaje 0x{m:04X}"),
    }
}

fn prom(v: &[f32]) -> f32 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f32>() / v.len() as f32
    }
}

fn maximo(v: &[f32]) -> f32 {
    v.iter().copied().fold(0.0, f32::max)
}

fn p95(v: &[f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    s[((s.len() as f32 * 0.95) as usize).min(s.len() - 1)]
}

/// Cada 2 segundos escribe el resumen y empieza a medir de nuevo.
fn revisar() {
    let texto = DATOS.with(|d| {
        let mut d = d.borrow_mut();
        let desde = *d.desde.get_or_insert_with(Instant::now);
        let seg = desde.elapsed().as_secs_f32();
        if seg < 2.0 {
            return None;
        }
        let mut t = String::new();
        if d.cuadros > 0 || !d.lentos.is_empty() {
            let pausas = d.intervalos.iter().filter(|x| **x > 25.0).count();
            t.push_str(&format!(
                "[{:>7.1} s] dock: {} cuadros ({:.0} por segundo) | entre cuadros: promedio {:.1} ms, 95 % {:.1} ms, maximo {:.1} ms, pausas de mas de 25 ms: {} | calcular y dibujar: promedio {:.1} ms, maximo {:.1} ms | esperar pantalla: promedio {:.1} ms, maximo {:.1} ms\n",
                inicio_s(),
                d.cuadros,
                d.cuadros as f32 / seg,
                prom(&d.intervalos),
                p95(&d.intervalos),
                maximo(&d.intervalos),
                pausas,
                prom(&d.dibujo),
                maximo(&d.dibujo),
                prom(&d.espera),
                maximo(&d.espera),
            ));
            let mut lentos = std::mem::take(&mut d.lentos);
            lentos.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (que, ms) in lentos.iter().take(12) {
                t.push_str(&format!("    lento: {ms:.1} ms  {que}\n"));
            }
        }
        *d = Datos { desde: Some(Instant::now()), ..Default::default() };
        Some(t)
    });
    if let Some(t) = texto.filter(|t| !t.is_empty()) {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(ruta()) {
            let _ = f.write_all(t.as_bytes());
        }
    }
}

fn inicio_s() -> f32 {
    static INICIO: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    INICIO.get_or_init(Instant::now).elapsed().as_secs_f32()
}

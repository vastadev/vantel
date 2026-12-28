//! Lo que esta pasando ahora y el notch muestra: lo que bajan, copian o convierten las apps de Vantel, que
//! app usa la camara o el microfono, la letra de lo que suena y el espejo de la camara.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::i18n::{fmt, tr};

// --------------------------------------------------------------------------- camara y microfono

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnUso {
    pub camara: Vec<String>,
    pub microfono: Vec<String>,
}

static EN_USO: Mutex<EnUso> = Mutex::new(EnUso { camara: Vec::new(), microfono: Vec::new() });

pub fn en_uso() -> EnUso {
    EN_USO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Vuelve a mirar. True si algo cambio.
pub fn revisar_uso() -> bool {
    let n = EnUso { camara: usando("webcam"), microfono: usando("microphone") };
    let mut a = EN_USO.lock().unwrap_or_else(|e| e.into_inner());
    let cambio = *a != n;
    *a = n;
    cambio
}

/// Windows anota cuando cada app empezo y termino de usar la camara y el microfono: si no hay final, sigue.
fn usando(que: &str) -> Vec<String> {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::System::Registry::*;
    const BASE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore";
    let hijas = |ruta: &str| {
        let mut v = Vec::new();
        let mut k = HKEY::default();
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(ruta), 0, KEY_READ, &mut k).is_err() {
                return v;
            }
            let mut b = [0u16; 512];
            for i in 0..2000 {
                let mut n = b.len() as u32;
                if RegEnumKeyExW(k, i, PWSTR(b.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None).is_err() {
                    break;
                }
                v.push(String::from_utf16_lossy(&b[..n as usize]));
            }
            let _ = RegCloseKey(k);
        }
        v
    };
    let numero = |ruta: &str, n: &str| {
        let (mut v, mut t) = (0u64, 8u32);
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(ruta), &HSTRING::from(n), RRF_RT_REG_QWORD, None, Some(&mut v as *mut u64 as *mut _), Some(&mut t)) }.is_ok().then_some(v)
    };
    let raiz = format!("{BASE}\\{que}");
    let sueltas = format!("{raiz}\\NonPackaged");
    let mut v: Vec<String> = hijas(&raiz).into_iter().filter(|n| n != "NonPackaged").map(|n| (format!("{raiz}\\{n}"), n)).chain(hijas(&sueltas).into_iter().map(|n| (format!("{sueltas}\\{n}"), n))).filter(|(r, _)| numero(r, "LastUsedTimeStop") == Some(0) && numero(r, "LastUsedTimeStart").is_some_and(|t| t > 0)).map(|(_, n)| nombre_de_uso(&n)).collect();
    v.sort();
    v.dedup();
    v
}

/// «C:#Program Files#Zoom#bin#Zoom.exe» o «Microsoft.WindowsCamera_8wekyb3d8bbwe».
fn nombre_de_uso(clave: &str) -> String {
    if let Some((_, exe)) = clave.rsplit_once('#') {
        let n = exe.rsplit_once('.').map_or(exe, |x| x.0);
        return match n.to_lowercase().as_str() {
            "chrome" => "Chrome".into(),
            "msedge" => "Edge".into(),
            "ms-teams" => "Teams".into(),
            _ => {
                let mut c = n.chars();
                c.next().map(|p| p.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        };
    }
    let n = clave.split('_').next().unwrap_or(clave);
    n.rsplit('.').next().unwrap_or(n).to_string()
}

// ------------------------------------------------------------------------------------ lo que sigue

/// Una linea de «lo que esta pasando»: icono, titulo, detalle, avance y a donde lleva el clic.
pub struct Linea {
    pub icono: &'static str,
    pub titulo: String,
    pub detalle: String,
    pub fraccion: Option<f32>,
    pub zona: String,
}

pub fn lineas() -> Vec<Linea> {
    let mut v: Vec<Linea> = crate::avances::lista()
        .into_iter()
        .map(|a| Linea {
            icono: match a.app.as_str() {
                "--descargas" => "bajada",
                "--grabar" => "video",
                "--convertir" => "reiniciar",
                _ => "carpeta",
            },
            zona: format!("nt:vivo:{}", a.app),
            titulo: a.titulo,
            detalle: a.detalle,
            fraccion: a.fraccion,
        })
        .take(3)
        .collect();
    let u = en_uso();
    for (l, i, t) in [(&u.camara, "camara", tr("Cámara en uso")), (&u.microfono, "microfono", tr("Micrófono en uso"))] {
        if !l.is_empty() {
            v.push(Linea { icono: i, titulo: t.into(), detalle: l.join(", "), fraccion: None, zona: format!("nt:vivo:{i}") });
        }
    }
    v
}

/// Lo que se ve en el notch en reposo, junto a la hora.
pub fn resumen() -> Option<(String, Option<f32>)> {
    let l = crate::avances::lista();
    let a = l.iter().find(|a| a.app == "--grabar").or(l.first())?;
    let t = match (a.app.as_str(), a.fraccion) {
        ("--grabar", _) => format!("● {}", a.detalle),
        (_, Some(f)) => format!("{} %", (f.clamp(0.0, 1.0) * 100.0) as u32),
        _ => a.titulo.chars().take(18).collect(),
    };
    Some((t, a.fraccion))
}

/// Clic en una linea.
pub fn abrir(que: &str) {
    match que {
        "camara" => crate::abrir("ms-settings:privacy-webcam", ""),
        "microfono" => crate::abrir("ms-settings:privacy-microphone", ""),
        "--grabar" => crate::grabar::parar(),
        "--descargas" => {
            crate::asociaciones::lanzar("--descargas", &[]);
        }
        _ => {}
    }
}

// ----------------------------------------------------------------------------- antes de un evento

const SALAS: [&str; 7] = ["meet.google.com/", "zoom.us/", "teams.microsoft.com/", "teams.live.com/", "webex.com/", "whereby.com/", "meet.jit.si/"];

/// El enlace a la reunion, en el lugar o en la descripcion de un evento.
pub fn sala(t: &str) -> Option<String> {
    t.split(|c: char| c.is_whitespace() || "<>\"()".contains(c)).find(|u| u.starts_with("https://") && SALAS.iter().any(|s| u.contains(s))).map(str::to_string)
}

/// El evento que empieza justo dentro de `antes` minutos (o menos, si la barra se abrio tarde).
pub fn por_empezar<'a>(ev: &'a [crate::google::Evento], fecha: &str, ahora: u32, antes: u32) -> Option<(&'a crate::google::Evento, u32)> {
    ev.iter()
        .filter(|e| e.fecha == fecha)
        .filter_map(|e| {
            let h = e.hora.as_deref()?;
            let m = h.get(..2)?.parse::<u32>().ok()? * 60 + h.get(3..5)?.parse::<u32>().ok()?;
            (m >= ahora && m - ahora <= antes).then(|| (e, m - ahora))
        })
        .min_by_key(|x| x.1)
}

/// Se llama cada tanto: avisa una vez por evento.
pub fn revisar_eventos(a: &crate::App) {
    static AVISADOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let antes = a.cfg.notificaciones.antes_evento;
    if antes == 0 {
        return;
    }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    a.google.ver_mes(t.wYear as i32, t.wMonth as i32);
    let fecha = format!("{}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    let Some((e, faltan)) = a.google.estado.lock().ok().and_then(|g| por_empezar(&g.eventos, &fecha, t.wHour as u32 * 60 + t.wMinute as u32, antes).map(|(e, f)| (e.clone(), f))) else { return };
    let clave = format!("{}|{}|{}", e.id, e.fecha, e.hora.as_deref().unwrap_or(""));
    let mut v = AVISADOS.lock().unwrap_or_else(|e| e.into_inner());
    if v.contains(&clave) {
        return;
    }
    v.push(clave);
    let cuando = if faltan == 0 { tr("Empieza ahora").to_string() } else { fmt("Empieza en {} min", &[&faltan]) };
    match sala(&format!("{} {} {}", e.sala, e.lugar, e.descripcion)) {
        Some(u) => crate::notificaciones::notificar_enlace(&e.titulo, &format!("{cuando} · {}", tr("clic para entrar a la reunión")), &u),
        None => crate::notificaciones::notificar_propio(&e.titulo, &if e.lugar.is_empty() { cuando } else { format!("{cuando} · {}", e.lugar) }),
    }
}

// ------------------------------------------------------------------------------------------ letra

type Letra = Vec<(f64, String)>;
/// (cancion, su letra: None mientras se busca)
static LETRA: Mutex<(String, Option<Letra>)> = Mutex::new((String::new(), None));

/// La linea que toca ahora y la que sigue. Pide la letra la primera vez.
pub fn letra(m: &crate::media::Media) -> Option<(String, String)> {
    if m.titulo.is_empty() || m.artista.is_empty() {
        return None;
    }
    let clave = format!("{}|{}", m.titulo, m.artista);
    let mut l = LETRA.lock().unwrap_or_else(|e| e.into_inner());
    if l.0 != clave {
        *l = (clave.clone(), None);
        let c = crate::musica::biblioteca::Cancion { titulo: m.titulo.clone(), artista: m.artista.clone(), dura: m.duracion, origen: crate::musica::biblioteca::Origen::Internet, ..Default::default() };
        std::thread::spawn(move || {
            let r = crate::musica::internet::letra(&c).unwrap_or_default();
            let mut l = LETRA.lock().unwrap_or_else(|e| e.into_inner());
            if l.0 == clave {
                // Solo sirve la que trae tiempos.
                l.1 = Some(if r.iter().any(|x| x.0 > 0.0) { r } else { Vec::new() });
            }
        });
        return None;
    }
    en_el_segundo(l.1.as_ref()?, m.posicion_ahora() + 0.25)
}

fn en_el_segundo(l: &Letra, s: f64) -> Option<(String, String)> {
    let i = l.iter().rposition(|x| x.0 <= s);
    let t = |i: usize| l.get(i).map(|x| x.1.clone()).unwrap_or_default();
    (!l.is_empty()).then(|| i.map_or_else(|| (String::new(), t(0)), |i| (t(i), t(i + 1))))
}

// ----------------------------------------------------------------------------------------- espejo

/// Un cuadro de la camara: ancho, alto y BGRA.
pub type Cuadro = Arc<(u32, u32, Vec<u8>)>;
static ENCENDIDO: AtomicBool = AtomicBool::new(false);
/// Cual prendida es: la camara de una anterior se da cuenta de que ya no la quieren.
static VUELTA: AtomicU64 = AtomicU64::new(0);
static CUADRO: Mutex<Option<Cuadro>> = Mutex::new(None);
static FALLO: AtomicBool = AtomicBool::new(false);

pub fn espejo_encendido() -> bool {
    ENCENDIDO.load(Ordering::Relaxed)
}
pub fn espejo_fallo() -> bool {
    FALLO.load(Ordering::Relaxed)
}
pub fn espejo_cuadro() -> Option<Cuadro> {
    CUADRO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// La camara solo se prende cuando la persona lo pide, y se apaga al cerrar el notch o cambiar de pestaña.
pub fn espejo(si: bool) {
    if si == espejo_encendido() {
        return;
    }
    ENCENDIDO.store(si, Ordering::Relaxed);
    FALLO.store(false, Ordering::Relaxed);
    let v = VUELTA.fetch_add(1, Ordering::Relaxed) + 1;
    *CUADRO.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if !si {
        return;
    }
    std::thread::spawn(move || {
        let sigue = || VUELTA.load(Ordering::Relaxed) == v;
        let r = crate::convertir::medios::camara(|w, h, px| {
            if sigue() {
                *CUADRO.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new((w, h, px)));
            }
            sigue()
        });
        if r.is_none() && sigue() {
            FALLO.store(true, Ordering::Relaxed);
            ENCENDIDO.store(false, Ordering::Relaxed);
        }
    });
}

/// Se llama en cada vuelta del notch: lo que hay que mirar cada poco. True si hay que redibujar.
pub fn tic(espejo_a_la_vista: bool) -> bool {
    if !espejo_a_la_vista {
        espejo(false);
    }
    static ULTIMO: Mutex<Option<Instant>> = Mutex::new(None);
    let mut u = ULTIMO.lock().unwrap_or_else(|e| e.into_inner());
    if u.is_some_and(|t| t.elapsed() < Duration::from_millis(1200)) {
        return false;
    }
    *u = Some(Instant::now());
    revisar_uso()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nombres_de_quien_usa_la_camara() {
        assert_eq!(nombre_de_uso("C:#Program Files#Zoom#bin#zoom.exe"), "Zoom");
        assert_eq!(nombre_de_uso("C:#x#msedge.exe"), "Edge");
        assert_eq!(nombre_de_uso("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        // Se puede leer en este equipo sin romperse.
        let _ = (usando("webcam"), usando("microphone"));
    }

    #[test]
    fn avisa_antes_del_evento() {
        let e = |h: &str, l: &str| crate::google::Evento { id: h.into(), fecha: "2026-12-26".into(), hora: Some(h.into()), lugar: l.into(), ..Default::default() };
        let v = [e("09:00", ""), e("10:05", "https://zoom.us/j/1"), e("10:30", "")];
        let en = |ahora: u32| por_empezar(&v, "2026-12-26", ahora, 10).map(|x| (x.0.id.clone(), x.1));
        assert_eq!(en(600), Some(("10:05".into(), 5)));
        assert_eq!(en(560), None);
        assert_eq!(en(605), Some(("10:05".into(), 0)));
        assert_eq!(por_empezar(&v, "2026-12-27", 600, 10).is_none(), true);
        assert_eq!(sala("Sala 2 <https://meet.google.com/abc-d>").as_deref(), Some("https://meet.google.com/abc-d"));
        assert_eq!(sala("https://otro.cl/zoom"), None);
    }

    #[test]
    fn la_linea_que_toca() {
        let l = vec![(5.0, "uno".to_string()), (9.0, "dos".to_string())];
        assert_eq!(en_el_segundo(&l, 1.0), Some((String::new(), "uno".into())));
        assert_eq!(en_el_segundo(&l, 6.0), Some(("uno".into(), "dos".into())));
        assert_eq!(en_el_segundo(&l, 60.0), Some(("dos".into(), String::new())));
        assert_eq!(en_el_segundo(&Vec::new(), 6.0), None);
    }
}

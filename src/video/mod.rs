//! Vantel Video (`vantel.exe --video [archivo]`): reproductor liviano al estilo de IINA.
//!
//! El video llena la ventana y los controles flotan encima; se esconden solos. Los cuadros van de
//! Media Foundation a la pantalla sin salir de la tarjeta grafica (`medios`), por eso casi no usa
//! procesador. Ideas de IINA (GPL-3), escritas de nuevo: ni codigo Swift ni mpv.
//!
//! - Abre la carpeta como lista, recuerda donde quedo cada video y carga sus subtitulos.
//! - Clic: pausa. Doble clic o F: pantalla completa. Arrastrar: mover la ventana. Rueda: volumen.

pub mod capitulos;
pub mod subtitulos;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::{fmt, tr};
use crate::kit::duracion;
use crate::medios::{self, Aviso, Buzon, Orden, Reproductor, Sistema};
use crate::render::{self, rect, rgba, Gpu, Surface};
use capitulos::Capitulo;
use subtitulos::Pista;

const CLASE: PCWSTR = w!("Vantel_Video");
const WM_AVISO: u32 = WM_APP + 70;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_CLIC: usize = 1;
/// Dibuja cuando Windows corre su propio bucle (un menu, un aviso, elegir un archivo o mover la
/// ventana): mientras eso dura, `bucle` esta detenido y el video se veria congelado.
const TIMER_CUADRO: usize = 2;
const BARRA: f32 = 44.0;
const VELOCIDADES: [f64; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0];
const NORMAL: [f32; 3] = [0.0, 1.0, 1.0];
const OCULTAR: Duration = Duration::from_millis(2200);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zona {
    Cerrar,
    Max,
    Min,
    Encima,
    Panel,
    Mudo,
    Volumen,
    Anterior,
    Atras,
    Play,
    Adelante,
    Siguiente,
    Subs,
    Velocidad,
    Lista,
    Completa,
    Tiempo,
    Abrir,
    Elemento(usize),
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    volumen: f32,
    tam_subs: f32,
    /// Donde quedo cada video (los mas recientes al final).
    posiciones: Vec<(String, f64)>,
    /// Brillo (-0,5 a 0,5), contraste (0,5 a 1,5) y color (0 a 2).
    imagen: [f32; 3],
    /// Ajuste del ecualizador (el lugar en `ecualizador::AJUSTES`).
    sonido: usize,
}
impl Default for Guardado {
    fn default() -> Self {
        Guardado { volumen: 0.8, tam_subs: 1.0, posiciones: Vec::new(), imagen: NORMAL, sonido: 0 }
    }
}

struct Visor {
    hwnd: HWND,
    gpu: Gpu,
    d3d: ID3D11Device,
    surface: Option<Surface>,
    rep: Option<Reproductor>,
    avisos: Buzon<(u32, Aviso)>,
    /// Cual apertura es esta: los avisos de un video anterior no cuentan.
    vez: u32,
    ordenes: Buzon<Orden>,
    sistema: Option<Sistema>,
    textura: Option<(ID3D11Texture2D, ID2D1Bitmap1, u32, u32)>,
    /// Ya hay un cuadro de este video en la textura.
    hay_cuadro: bool,
    /// Este video ya se volvio a abrir sin sus pistas Dolby o DTS.
    sin_dolby: bool,
    dpi: f32,
    lista: Vec<PathBuf>,
    idx: usize,
    subs: Vec<Pista>,
    sub: Option<usize>,
    sub_dif: f64,
    parar_mkv: Arc<AtomicBool>,
    subs_mkv: Buzon<(u32, Vec<Pista>)>,
    g: Guardado,
    mudo: bool,
    vel: f64,
    llenar: bool,
    bucle: bool,
    encima: bool,
    completa: Option<(WINDOWPLACEMENT, i32)>,
    /// Controles: 0 escondidos, 1 a la vista.
    ver: f32,
    movido: Instant,
    /// En cada cuadro de animacion avanza esto.
    ultimo: Instant,
    zonas: Vec<(D2D_RECT_F, Zona)>,
    hover: Option<Zona>,
    raton: (f32, f32),
    tirando: Option<Zona>,
    /// Posicion que se esta eligiendo con el mouse apretado.
    apunta: Option<f64>,
    apretado: Option<(f32, f32)>,
    aviso: Option<(String, Instant)>,
    error: Option<String>,
    panel: bool,
    desliza: f32,
    medido: bool,
    sub_visto: String,
    clic: bool,
    pausado_por_clic: Option<Instant>,
    capitulos: Vec<Capitulo>,
    capitulos_leidos: Buzon<(u32, Vec<Capitulo>)>,
    /// Tramo que se repite: comienzo y, si ya se eligio, final.
    tramo: Option<(f64, Option<f64>)>,
    /// Pide el cuadro de un momento (su numero y el segundo) y los que ya llegaron.
    pedir_mini: Option<std::sync::mpsc::Sender<(i32, f64)>>,
    minis: std::collections::HashMap<i32, Option<ID2D1Bitmap1>>,
    minis_leidas: Buzon<(u32, i32, Option<(u32, u32, Vec<u8>)>)>,
    /// Ajuste de color, si no es el normal.
    efecto: Option<ID2D1Effect>,
}

thread_local! {
    static V: RefCell<Option<Visor>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Visor) -> R) -> Option<R> {
    V.with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f)))
}

/// Corre algo que tiene su propio bucle (menu, aviso, dialogo) sin congelar el video.
fn sin_congelar<R>(f: impl FnOnce() -> R) -> R {
    let h = con(|v| v.hwnd).unwrap_or_default();
    unsafe {
        SetTimer(h, TIMER_CUADRO, 15, None);
        let r = f();
        let _ = KillTimer(h, TIMER_CUADRO);
        r
    }
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("video.json")
}

fn es_video(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::asociaciones::VIDEO.contains(&e.as_str())
}

/// Los videos de la misma carpeta, en el orden en que se leen los nombres.
fn vecinos(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = p.parent().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.flatten().map(|e| e.path()).filter(|p| es_video(p)).collect()).unwrap_or_default();
    v.sort_by(|a, b| crate::explorador::datos::natural(&nombre(a), &nombre(b)));
    if !v.iter().any(|x| x == p) {
        v.insert(0, p.to_path_buf());
    }
    v
}

fn nombre(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

pub fn ejecutar() {
    let g: Guardado = std::fs::read(archivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let cfg = crate::config::cargar();
    crate::tema::fijar(&cfg.barra.estilo);
    let pedido = std::env::args().skip(1).map(|a| a.trim_matches('"').to_string()).find(|a| !a.starts_with("--"));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        crate::menus_segun_tema(true);
        let Ok(gpu) = Gpu::con_video() else { return };
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(9 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_ACCEPTFILES, CLASE, crate::i18n::w("Vantel Video"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 960, 600, None, None, hinst, None) else { return };
        let (oscuro, negro) = (1i32, 0x00141414u32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(34), &negro as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 });
        DragAcceptFiles(hwnd, true);
        crate::asociaciones::nombrar_ventana(hwnd);
        let dpi = crate::aspecto::dpi(hwnd);
        let Some(mut v) = nuevo(gpu, hwnd, dpi, g) else { return };
        let (o, h) = (v.ordenes.clone(), hwnd.0 as isize);
        v.sistema = Sistema::nuevo(hwnd, move |x| {
            o.lock().unwrap_or_else(|e| e.into_inner()).push(x);
            let _ = PostMessageW(HWND(h as *mut _), WM_AVISO, WPARAM(0), LPARAM(0));
        })
        .ok();
        V.with(|c| *c.borrow_mut() = Some(v));
        centrar(hwnd, 960.0 * dpi, 600.0 * dpi);
        if let Some(p) = pedido {
            abrir_pedido(&p);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        crate::apps::al_frente(hwnd);
        crate::aspecto::seguir_ventana(hwnd);
        bucle();
    }
    con(|v| recordar(v));
    V.with(|v| *v.borrow_mut() = None);
}

fn nuevo(gpu: Gpu, hwnd: HWND, dpi: f32, g: Guardado) -> Option<Visor> {
    poner_sonido(&g);
    let d3d: ID3D11Device = gpu.dxgi.cast().ok()?;
    // El motor de video usa el dispositivo desde sus propios hilos.
    if let Ok(mt) = d3d.cast::<ID3D11Multithread>() {
        unsafe {
            let _ = mt.SetMultithreadProtected(true);
        }
    }
    Some(Visor {
        hwnd,
        gpu,
        d3d,
        surface: None,
        rep: None,
        avisos: Default::default(),
        vez: 0,
        ordenes: Default::default(),
        sistema: None,
        textura: None,
        hay_cuadro: false,
        sin_dolby: false,
        dpi,
        lista: Vec::new(),
        idx: 0,
        subs: Vec::new(),
        sub: None,
        sub_dif: 0.0,
        parar_mkv: Default::default(),
        subs_mkv: Default::default(),
        g,
        mudo: false,
        vel: 1.0,
        llenar: false,
        bucle: false,
        encima: false,
        completa: None,
        ver: 1.0,
        movido: Instant::now(),
        ultimo: Instant::now(),
        zonas: Vec::new(),
        hover: None,
        raton: (-1.0, -1.0),
        tirando: None,
        apunta: None,
        apretado: None,
        aviso: None,
        error: None,
        panel: false,
        desliza: 0.0,
        medido: false,
        sub_visto: String::new(),
        clic: false,
        pausado_por_clic: None,
        capitulos: Vec::new(),
        capitulos_leidos: Default::default(),
        tramo: None,
        pedir_mini: None,
        minis: Default::default(),
        minis_leidas: Default::default(),
        efecto: None,
    })
}

/// Mientras hay algo que mover se dibuja al ritmo de la pantalla; si no, el hilo duerme.
fn bucle() {
    unsafe {
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if con(avanzar).unwrap_or(false) {
                let _ = DwmFlush();
            } else {
                // Cada tanto se mira igual, para esconder los controles y mover la linea de tiempo.
                MsgWaitForMultipleObjects(None, false, 200, QS_ALLINPUT);
            }
        }
    }
}

/// Un paso: cuadro nuevo, controles que aparecen o se van. Devuelve si hay que seguir dibujando.
fn avanzar(v: &mut Visor) -> bool {
    unsafe {
        if IsIconic(v.hwnd).as_bool() || !IsWindowVisible(v.hwnd).as_bool() {
            return false;
        }
    }
    let dt = v.ultimo.elapsed().as_secs_f32().min(0.1);
    v.ultimo = Instant::now();
    let suena = v.rep.as_ref().is_some_and(|r| !r.pausado());
    let cuadro = traer_cuadro(v);
    if let (Some((a, Some(b))), Some(r)) = (v.tramo, &v.rep) {
        if suena && v.tirando.is_none() && (r.pos() >= b || r.pos() < a - 1.0) {
            r.ir(a);
        }
    }
    let quieto = v.movido.elapsed() > OCULTAR && v.tirando.is_none() && !v.panel && !matches!(v.hover, Some(z) if z != Zona::Panel || v.movido.elapsed() < OCULTAR * 2);
    let meta = if quieto && suena && v.error.is_none() { 0.0 } else { 1.0 };
    let antes = v.ver;
    if v.ver != meta {
        v.ver = if meta > v.ver { (v.ver + dt * 8.0).min(1.0) } else { (v.ver - dt * 4.0).max(0.0) };
        if v.ver == 0.0 {
            esconder_cursor(v);
        }
    }
    let mut vencio = false;
    if v.aviso.as_ref().is_some_and(|a| a.1.elapsed() > Duration::from_millis((a.0.chars().count() as u64 * 60).max(1400))) {
        v.aviso = None;
        vencio = true;
    }
    let s = sub_actual(v);
    let cambio_sub = s != v.sub_visto;
    v.sub_visto = s;
    if cuadro || antes != v.ver || vencio || cambio_sub || (v.ver > 0.0 && suena) || v.surface.is_none() {
        pintar_con(v);
    }
    suena || v.ver != meta
}

fn esconder_cursor(v: &Visor) {
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() && WindowFromPoint(p) == v.hwnd {
            SetCursor(None);
        }
    }
}

fn sub_actual(v: &Visor) -> String {
    match (v.sub.and_then(|i| v.subs.get(i)), &v.rep) {
        (Some(p), Some(r)) => p.en(r.pos() - v.sub_dif),
        _ => String::new(),
    }
}

/// Copia el cuadro actual del video a la textura, si hay uno nuevo.
fn traer_cuadro(v: &mut Visor) -> bool {
    let Some(r) = &v.rep else { return false };
    unsafe {
        if r.m.OnVideoStreamTick().is_err() {
            return false;
        }
        let (mut w, mut h) = (0u32, 0u32);
        if r.m.GetNativeVideoSize(Some(&mut w), Some(&mut h)).is_err() || w == 0 || h == 0 {
            return false;
        }
        if v.textura.as_ref().map(|t| (t.2, t.3)) != Some((w, h)) {
            let d = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut t: Option<ID3D11Texture2D> = None;
            if v.d3d.CreateTexture2D(&d, None, Some(&mut t)).is_err() {
                return false;
            }
            let Some(t) = t else { return false };
            let Ok(dc) = v.gpu.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) else { return false };
            let p = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let Ok(b) = t.cast::<IDXGISurface>().and_then(|s| dc.CreateBitmapFromDxgiSurface(&s, Some(&p))) else { return false };
            v.textura = Some((t, b, w, h));
        }
        let Some((t, ..)) = &v.textura else { return false };
        let d = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        let ok = r.m.TransferVideoFrame(t, None, &d, None).is_ok();
        v.hay_cuadro |= ok;
        ok
    }
}

// ---------------------------------------------------------------------------------------------
// Abrir
// ---------------------------------------------------------------------------------------------

fn abrir_pedido(p: &str) {
    if crate::descargas::nombres::es_enlace(p) {
        abrir_lista(vec![PathBuf::from(p)], 0);
        return;
    }
    let ruta = PathBuf::from(p);
    let ruta = std::path::absolute(&ruta).unwrap_or(ruta);
    if ruta.is_dir() {
        let v: Vec<PathBuf> = vecinos(&ruta.join("x.mp4")).into_iter().filter(|p| p.exists()).collect();
        if !v.is_empty() {
            abrir_lista(v, 0);
        }
        return;
    }
    let l = vecinos(&ruta);
    let i = l.iter().position(|x| *x == ruta).unwrap_or(0);
    abrir_lista(l, i);
}

fn abrir_lista(l: Vec<PathBuf>, i: usize) {
    con(|v| {
        recordar(v);
        v.lista = l;
        v.desliza = 0.0;
        cargar(v, i);
    });
}

/// Guarda donde quedo este video, el volumen y el tamano de los subtitulos.
fn recordar(v: &mut Visor) {
    if let (Some(r), Some(p)) = (&v.rep, v.lista.get(v.idx)) {
        let (pos, dura) = (r.pos(), r.dura());
        let k = p.to_string_lossy().to_string();
        v.g.posiciones.retain(|x| x.0 != k);
        // Los primeros y los ultimos momentos no cuentan como «a medias».
        if dura > 120.0 && pos > 20.0 && pos < dura * 0.96 {
            v.g.posiciones.push((k, pos));
        }
        let n = v.g.posiciones.len();
        if n > 300 {
            v.g.posiciones.drain(..n - 300);
        }
    }
    if let Ok(b) = serde_json::to_vec(&v.g) {
        let _ = std::fs::create_dir_all(crate::config::carpeta());
        let _ = crate::config::escribir_entero(&archivo(), &b);
    }
}

fn cargar(v: &mut Visor, i: usize) {
    let Some(p) = v.lista.get(i).cloned() else { return };
    v.idx = i;
    v.vez += 1;
    v.error = None;
    v.hay_cuadro = false;
    v.sin_dolby = false;
    v.subs.clear();
    v.sub = None;
    v.sub_dif = 0.0;
    v.apunta = None;
    v.capitulos.clear();
    v.tramo = None;
    v.minis.clear();
    v.pedir_mini = None;
    v.movido = Instant::now();
    v.parar_mkv.store(true, Relaxed);
    v.parar_mkv = Default::default();
    v.rep = None;
    let (b, h, vez) = (v.avisos.clone(), v.hwnd.0 as isize, v.vez);
    let r = Reproductor::nuevo(Some(&v.d3d), move |a| {
        b.lock().unwrap_or_else(|e| e.into_inner()).push((vez, a));
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_AVISO, WPARAM(0), LPARAM(0));
        }
    });
    match r {
        Ok(r) => {
            r.volumen(if v.mudo { 0.0 } else { v.g.volumen });
            r.velocidad(v.vel);
            if r.abrir(&p.to_string_lossy()).is_err() {
                v.error = Some(tr("No se pudo abrir el video.").into());
            }
            v.rep = Some(r);
        }
        Err(e) => v.error = Some(e.message()),
    }
    for s in subtitulos::junto_a(&p) {
        v.subs.extend(subtitulos::leer(&s));
    }
    v.sub = (!v.subs.is_empty()).then_some(0);
    if p.is_file() {
        // Los capitulos y los cuadros chicos se leen aparte.
        let (b, m, h, q) = (v.capitulos_leidos.clone(), v.minis_leidas.clone(), v.hwnd.0 as isize, p.clone());
        let (tx, rx) = std::sync::mpsc::channel::<(i32, f64)>();
        v.pedir_mini = Some(tx);
        std::thread::spawn(move || {
            let avisa = || unsafe {
                let _ = PostMessageW(HWND(h as *mut _), WM_AVISO, WPARAM(0), LPARAM(0));
            };
            let c = capitulos::leer(&q);
            if !c.is_empty() {
                b.lock().unwrap_or_else(|e| e.into_inner()).push((vez, c));
                avisa();
            }
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let mut lector = None;
            while let Ok((mut i, mut n)) = rx.recv() {
                // Solo interesa donde esta el mouse ahora.
                while let Ok(x) = rx.try_recv() {
                    (i, n) = x;
                }
                let l = lector.get_or_insert_with(|| crate::convertir::medios::Miniaturas::abrir(&q, 240));
                let c = l.as_ref().and_then(|l| l.en(n));
                m.lock().unwrap_or_else(|e| e.into_inner()).push((vez, i, c));
                avisa();
            }
        });
        let (parar, b, h) = (v.parar_mkv.clone(), v.subs_mkv.clone(), v.hwnd.0 as isize);
        std::thread::spawn(move || {
            let l = subtitulos::de_mkv(&p, &parar);
            if !l.is_empty() && !parar.load(Relaxed) {
                b.lock().unwrap_or_else(|e| e.into_inner()).push((vez, l));
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_AVISO, WPARAM(0), LPARAM(0));
                }
            }
        });
    }
    unsafe {
        let t = v.lista.get(i).map(|p| nombre(p)).unwrap_or_default();
        let _ = SetWindowTextW(v.hwnd, &HSTRING::from(format!("{t} · {}", crate::i18n::tr("Vantel Video"))));
    }
}

/// Cada cuantos segundos hay un cuadro en la vista previa de la linea de tiempo.
fn paso_mini(dura: f64) -> f64 {
    (dura / 150.0).clamp(0.25, 10.0)
}

/// Va al capitulo de antes o al que sigue.
fn capitulo(d: i32) {
    con(|v| {
        let Some(r) = &v.rep else { return };
        let i = capitulos::en(&v.capitulos, r.pos()).unwrap_or(0) as i32;
        // Hacia atras, primero al comienzo del que se esta viendo.
        let i = if d < 0 && v.capitulos.get(i as usize).is_some_and(|c| r.pos() - c.ini > 3.0) { i } else { i + d };
        if let Some(c) = usize::try_from(i).ok().and_then(|i| v.capitulos.get(i)).cloned() {
            r.ir(c.ini);
            avisar(v, &c.nombre);
        }
    });
}

/// Marca el comienzo, despues el final, y la tercera vez deja de repetir.
fn marcar_tramo() {
    con(|v| {
        let Some(p) = v.rep.as_ref().map(|r| r.pos()) else { return };
        let (t, m) = match v.tramo {
            None => (Some((p, None)), fmt("Se repite desde {}. Pulsa B donde termina.", &[&duracion(p)])),
            Some((a, None)) if p > a + 0.3 => (Some((a, Some(p))), fmt("Se repite de {} a {}", &[&duracion(a), &duracion(p)])),
            _ => (None, tr("Ya no se repite").to_string()),
        };
        v.tramo = t;
        avisar(v, &m);
    });
}

/// La imagen con el brillo, el contraste y el color elegidos. None si va tal cual.
fn con_color(v: &mut Visor, dc: &ID2D1DeviceContext) -> Option<ID2D1Effect> {
    if v.g.imagen == NORMAL {
        v.efecto = None;
        return None;
    }
    unsafe {
        if v.efecto.is_none() {
            v.efecto = dc.CreateEffect(&CLSID_D2D1ColorMatrix).ok();
        }
        let e = v.efecto.clone()?;
        let [b, c, s] = v.g.imagen;
        // Color: se mezcla con su gris. Contraste: se aleja del medio.
        let g = [0.2126, 0.7152, 0.0722];
        let mut m = [0f32; 20];
        for sale in 0..3 {
            for entra in 0..3 {
                m[entra * 4 + sale] = c * (g[entra] * (1.0 - s) + if entra == sale { s } else { 0.0 });
            }
            m[16 + sale] = 0.5 * (1.0 - c) + b;
        }
        m[15] = 1.0;
        let bytes = std::slice::from_raw_parts(m.as_ptr() as *const u8, 80);
        e.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_UNKNOWN, bytes).ok()?;
        e.SetInput(0, &v.textura.as_ref()?.1, true);
        Some(e)
    }
}

/// Atiende lo que avisaron el motor, Windows y el lector de subtitulos.
fn atender() {
    con(|v| {
        for (_, c) in medios::vaciar(&v.capitulos_leidos).into_iter().filter(|c| c.0 == v.vez) {
            v.capitulos = c;
        }
        let dc = v.surface.as_ref().map(|s| s.dc.clone());
        for (_, n, px) in medios::vaciar(&v.minis_leidas).into_iter().filter(|c| c.0 == v.vez) {
            let b = px.and_then(|(w, h, px)| dc.as_ref().and_then(|dc| render::bitmap_bgra(dc, w, h, &px)));
            v.minis.insert(n, b);
        }
    });
    let Some((avisos, ordenes, subs, vez)) = con(|v| (medios::vaciar(&v.avisos), medios::vaciar(&v.ordenes), medios::vaciar(&v.subs_mkv), v.vez)) else { return };
    for (_, l) in subs.into_iter().filter(|s| s.0 == vez) {
        con(|v| {
            v.subs.extend(l);
            v.sub = v.sub.or(Some(0));
        });
    }
    for (_, a) in avisos.into_iter().filter(|a| a.0 == vez) {
        match a {
            Aviso::Listo => listo(),
            Aviso::Termino => {
                let sigue = con(|v| {
                    if v.bucle {
                        if let Some(r) = &v.rep {
                            r.ir(0.0);
                            r.seguir();
                        }
                        return false;
                    }
                    v.idx + 1 < v.lista.len()
                });
                if sigue == Some(true) {
                    saltar(1);
                }
            }
            // Un video con sonido Dolby o DTS no abre: se prueba una vez sin esas pistas.
            Aviso::Error if con(sin_dolby) == Some(true) => {}
            Aviso::Error => {
                con(|v| v.error = v.rep.as_ref().and_then(|r| r.error()).or(Some(tr("No se pudo abrir el video.").into())));
            }
            Aviso::Cambio => {}
        }
    }
    for o in ordenes {
        match o {
            Orden::Seguir | Orden::Pausar | Orden::Detener => {
                if con(|v| v.rep.as_ref().is_some_and(|r| r.pausado())) == Some(o == Orden::Seguir) {
                    pausar_o_seguir();
                }
            }
            Orden::Siguiente => saltar(1),
            Orden::Anterior => saltar(-1),
        }
    }
    con(|v| {
        let suena = v.rep.as_ref().is_some_and(|r| !r.pausado());
        if let (Some(s), Some(r)) = (&v.sistema, &v.rep) {
            s.estado(suena);
            s.tiempo(r.pos(), r.dura());
        }
        // Mientras se ve un video la pantalla no se apaga.
        unsafe {
            SetThreadExecutionState(if suena { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
        }
        pintar_con(v);
    });
}

fn listo() {
    let medida = con(|v| {
        let Some(r) = &v.rep else { return None };
        let p = v.lista.get(v.idx)?;
        let k = p.to_string_lossy();
        if let Some(x) = v.g.posiciones.iter().find(|x| x.0 == k) {
            r.ir(x.1);
            v.aviso = Some((fmt("Sigue desde {}", &[&duracion(x.1)]), Instant::now()));
        }
        if let Some(s) = &v.sistema {
            s.que_suena(true, &p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), "", "", None);
        }
        let (mut w, mut h) = (0u32, 0u32);
        unsafe {
            let _ = r.m.GetNativeVideoSize(Some(&mut w), Some(&mut h));
            let libre = v.completa.is_none() && !v.medido && !IsZoomed(v.hwnd).as_bool();
            v.medido = true;
            (libre && w > 0 && h > 0).then_some((v.hwnd, w as f32, h as f32, v.dpi))
        }
    })
    .flatten();
    // La ventana toma la forma del primer video que se abre.
    if let Some((hw, w, h, dpi)) = medida {
        let (mw, mh) = area_monitor(hw);
        let e = (mw * 0.75 / w).min(mh * 0.75 / h).min(dpi).max(520.0 * dpi / w);
        unsafe { centrar(hw, w * e, h * e) };
    }
}

fn area_monitor(h: HWND) -> (f32, f32) {
    let m = monitor(h).rcWork;
    ((m.right - m.left) as f32, (m.bottom - m.top) as f32)
}

fn monitor(h: HWND) -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    mi
}

unsafe fn centrar(h: HWND, an: f32, al: f32) {
    let m = monitor(h).rcWork;
    let (x, y) = (m.left + (m.right - m.left - an as i32) / 2, m.top + (m.bottom - m.top - al as i32) / 2);
    let _ = SetWindowPos(h, None, x, y, an as i32, al as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
}

fn elegir_archivo() {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    let h = con(|v| v.hwnd).unwrap_or_default();
    let filtro = HSTRING::from(crate::asociaciones::VIDEO.iter().chain(subtitulos::EXTENSIONES).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";"));
    let r = unsafe {
        (|| -> Option<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Videos y subtítulos"), pszSpec: PCWSTR(filtro.as_ptr()) }];
            let _ = d.SetFileTypes(&f);
            sin_congelar(|| d.Show(h)).ok()?;
            let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        })()
    };
    if let Some(r) = r {
        soltar(vec![r.into()]);
    }
}

/// Archivos soltados en la ventana: subtitulos para este video, o videos nuevos.
fn soltar(v: Vec<PathBuf>) {
    let (subs, resto): (Vec<_>, Vec<_>) = v.into_iter().partition(|p| subtitulos::es_subtitulo(p));
    for s in subs {
        con(|v| match subtitulos::leer(&s) {
            Some(p) => {
                v.subs.push(p);
                v.sub = Some(v.subs.len() - 1);
                avisar(v, tr("Subtítulos puestos"));
            }
            None => avisar(v, tr("No se pudieron leer esos subtítulos")),
        });
    }
    match resto.len() {
        0 => {}
        1 => abrir_pedido(&resto[0].to_string_lossy()),
        _ => abrir_lista(resto.into_iter().filter(|p| es_video(p)).collect(), 0),
    }
    repintar();
}

// ---------------------------------------------------------------------------------------------
// Ordenes
// ---------------------------------------------------------------------------------------------

/// Vuelve a abrir el video sin sus pistas Dolby o DTS. False si no trae, o si ya se intento.
fn sin_dolby(v: &mut Visor) -> bool {
    if std::mem::replace(&mut v.sin_dolby, true) {
        return false;
    }
    let Some(ruta) = v.lista.get(v.idx).cloned() else { return false };
    if !matches!(v.rep.as_ref().and_then(|r| r.abrir_sin_dolby(&ruta)), Some(Ok(()))) {
        return false;
    }
    avisar(v, tr("El sonido de este video es Dolby o DTS y Windows no trae cómo leerlo. Se ve sin sonido."));
    true
}

fn avisar(v: &mut Visor, t: &str) {
    v.aviso = Some((t.to_string(), Instant::now()));
}

fn repintar() {
    con(pintar_con);
}

fn pausar_o_seguir() {
    con(|v| {
        let Some(r) = &v.rep else { return };
        if r.pausado() {
            if r.dura() > 0.0 && r.pos() >= r.dura() - 0.2 {
                r.ir(0.0);
            }
            r.seguir();
        } else {
            r.pausar();
        }
        v.movido = Instant::now();
        pintar_con(v);
    });
}

fn mover(s: f64) {
    con(|v| {
        let Some(r) = &v.rep else { return };
        let t = (r.pos() + s).clamp(0.0, r.dura().max(0.0));
        r.ir(t);
        let m = format!("{} / {}", duracion(t), duracion(r.dura()));
        avisar(v, &m);
        pintar_con(v);
    });
}

fn volumen(v: &mut Visor, x: f32) {
    v.g.volumen = x.clamp(0.0, 1.0);
    v.mudo = false;
    if let Some(r) = &v.rep {
        r.volumen(v.g.volumen);
    }
    let m = fmt("Volumen {} %", &[&((v.g.volumen * 100.0).round() as i32)]);
    avisar(v, &m);
}

fn silenciar() {
    con(|v| {
        v.mudo = !v.mudo;
        if let Some(r) = &v.rep {
            r.volumen(if v.mudo { 0.0 } else { v.g.volumen });
        }
        avisar(v, if v.mudo { tr("Sin sonido") } else { tr("Con sonido") });
        pintar_con(v);
    });
}

fn poner_velocidad(x: f64) {
    con(|v| {
        v.vel = x;
        if let Some(r) = &v.rep {
            r.velocidad(x);
        }
        avisar(v, &format!("{}×", coma(x)));
        pintar_con(v);
    });
}

fn coma(x: f64) -> String {
    let s = format!("{x}");
    if matches!(crate::i18n::codigo(), "en" | "zh" | "ja") { s } else { s.replace('.', ",") }
}

fn paso_velocidad(mas: bool) {
    let a = con(|v| v.vel).unwrap_or(1.0);
    let n = if mas { VELOCIDADES.iter().find(|x| **x > a) } else { VELOCIDADES.iter().rev().find(|x| **x < a) };
    if let Some(n) = n {
        poner_velocidad(*n);
    }
}

fn saltar(d: i32) {
    con(|v| {
        // «Anterior» vuelve al inicio si ya avanzo un poco.
        if d < 0 && v.rep.as_ref().is_some_and(|r| r.pos() > 5.0) {
            if let Some(r) = &v.rep {
                r.ir(0.0);
            }
            return;
        }
        let n = v.idx as i32 + d;
        if n >= 0 && (n as usize) < v.lista.len() {
            recordar(v);
            cargar(v, n as usize);
        }
    });
}

fn cambiar_subs() {
    con(|v| {
        if v.subs.is_empty() {
            avisar(v, tr("Este video no tiene subtítulos. Arrastra un archivo .srt a la ventana."));
        } else {
            v.sub = match v.sub {
                None => Some(0),
                Some(i) if i + 1 < v.subs.len() => Some(i + 1),
                _ => None,
            };
            let t = v.sub.map(|i| fmt("Subtítulos: {}", &[&v.subs[i].nombre])).unwrap_or_else(|| tr("Sin subtítulos").into());
            avisar(v, &t);
        }
        pintar_con(v);
    });
}

fn adelantar_subs(d: f64) {
    con(|v| {
        v.sub_dif = ((v.sub_dif + d) * 10.0).round() / 10.0;
        let t = fmt("Subtítulos {} s", &[&format!("{:+.1}", v.sub_dif)]);
        avisar(v, &t);
        pintar_con(v);
    });
}

fn alternar_completa() {
    con(|v| unsafe {
        let h = v.hwnd;
        if let Some((wp, estilo)) = v.completa.take() {
            SetWindowLongW(h, GWL_STYLE, estilo);
            let _ = SetWindowPlacement(h, &wp);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        } else {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut wp);
            let estilo = GetWindowLongW(h, GWL_STYLE);
            v.completa = Some((wp, estilo));
            SetWindowLongW(h, GWL_STYLE, (estilo as u32 & !WS_OVERLAPPEDWINDOW.0 | WS_POPUP.0) as i32);
            let m = monitor(h).rcMonitor;
            let _ = SetWindowPos(h, HWND_TOP, m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED);
        }
    });
    repintar();
}

fn alternar_encima() {
    con(|v| unsafe {
        v.encima = !v.encima;
        let _ = SetWindowPos(v.hwnd, if v.encima { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        avisar(v, if v.encima { tr("Siempre encima") } else { tr("Ya no queda encima") });
    });
    repintar();
}

/// Guarda el cuadro actual como PNG en Imagenes\Vantel Video.
fn capturar() {
    con(|v| {
        let t = match leer_cuadro(v) {
            Some((w, h, px)) => {
                let dir = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Pictures").join("Vantel Video");
                let _ = std::fs::create_dir_all(&dir);
                let base = v.lista.get(v.idx).and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let pos = v.rep.as_ref().map(|r| duracion(r.pos()).replace(':', "-")).unwrap_or_default();
                let f = crate::explorador::comprimir::libre(&dir, &crate::descargas::nombres::limpiar(&format!("{base} {pos}")), "png");
                match crate::imagenes::guardar_png(&f, w, h, &px) {
                    Ok(()) => fmt("Guardada en {}", &[&dir.display()]),
                    Err(e) => fmt("No se pudo guardar: {}", &[&e]),
                }
            }
            None => tr("Todavía no hay imagen").into(),
        };
        avisar(v, &t);
        pintar_con(v);
    });
}

fn leer_cuadro(v: &Visor) -> Option<(u32, u32, Vec<u8>)> {
    let (t, _, w, h) = v.textura.as_ref().filter(|_| v.hay_cuadro)?;
    leer_textura(&v.d3d, t, *w, *h).map(opaca).map(|p| (*w, *h, p))
}

/// Sin transparencia: cada pixel queda solido.
fn opaca(mut px: Vec<u8>) -> Vec<u8> {
    px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    px
}

fn leer_textura(d3d: &ID3D11Device, t: &ID3D11Texture2D, w: u32, h: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        t.GetDesc(&mut d);
        d.Usage = D3D11_USAGE_STAGING;
        d.BindFlags = 0;
        d.MiscFlags = 0;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut c: Option<ID3D11Texture2D> = None;
        d3d.CreateTexture2D(&d, None, Some(&mut c)).ok()?;
        let (c, ctx) = (c?, d3d.GetImmediateContext().ok()?);
        ctx.CopyResource(&c, t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&c, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4));
        }
        ctx.Unmap(&c, 0);
        Some(out)
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

fn pintar_con(v: &mut Visor) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(v.hwnd, &mut rc);
    }
    let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
    if v.surface.is_none() {
        v.surface = Surface::new(&v.gpu, v.hwnd, w, h).ok();
    }
    let Some(s) = v.surface.as_mut() else { return };
    if s.resize(w, h).is_err() {
        v.surface = None;
        return;
    }
    let dc = s.dc.clone();
    unsafe {
        dc.BeginDraw();
        dibujar(v, &dc, w as f32, h as f32);
        let mal = dc.EndDraw(None, None).is_err();
        crate::lector::cuadro(v.hwnd, || {
            use crate::lector::Tipo;
            let z: Vec<_> = v.zonas.iter().map(|(r, z)| (*z, *r)).collect();
            crate::lector::de_zonas(&z, |z| {
                let tr = crate::i18n::tr;
                Some(match z {
                    Zona::Elemento(_) => (String::new(), Tipo::Opcion, false),
                    Zona::Volumen => (tr("Volumen").into(), Tipo::Deslizador, false),
                    Zona::Tiempo => (tr("Línea de tiempo").into(), Tipo::Deslizador, false),
                    Zona::Velocidad => (tr("Velocidad").into(), Tipo::Boton, false),
                    Zona::Encima => (tr("Siempre encima").into(), Tipo::Boton, false),
                    Zona::Panel => return None,
                    _ => (String::new(), Tipo::Boton, false),
                })
            })
        });
        if mal || v.surface.as_ref().is_some_and(|s| s.present().is_err()) {
            v.surface = None;
        }
    }
}

fn caja(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F) {
    if let Ok(b) = render::pincel(dc, &c) {
        unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b) };
    }
}

fn texto(v: &Visor, dc: &ID2D1DeviceContext, s: &str, tam: f32, negrita: bool, r: D2D_RECT_F, c: D2D1_COLOR_F, al: DWRITE_TEXT_ALIGNMENT) {
    if let Ok(f) = render::text_format(&v.gpu.dwrite, "Segoe UI Variable Text", tam * v.dpi, negrita) {
        unsafe {
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            render::draw_text(dc, &f, s, r, c, al);
            dc.PopAxisAlignedClip();
        }
    }
}

fn simbolo(v: &Visor, dc: &ID2D1DeviceContext, s: char, tam: f32, r: D2D_RECT_F, c: D2D1_COLOR_F) {
    if let Ok(f) = render::text_format(&v.gpu.dwrite, crate::iconos::simbolos(), tam * v.dpi, false) {
        unsafe {
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        render::draw_text(dc, &f, &s.to_string(), r, c, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

/// El acento del tema sobre lo oscuro del video: el de los temas claros puede ser muy hondo y se aclara.
fn acento(a: f32) -> D2D1_COLOR_F {
    let mut c = crate::tema::acento();
    let luz = |c: &D2D1_COLOR_F| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    for _ in 0..8 {
        if luz(&c) >= 0.42 {
            break;
        }
        c = rgba(c.r + (1.0 - c.r) * 0.16, c.g + (1.0 - c.g) * 0.16, c.b + (1.0 - c.b) * 0.16, 1.0);
    }
    D2D1_COLOR_F { a, ..c }
}

/// Fondo de los paneles: el tono oscuro del tema (o uno neutro en los claros).
fn panel(a: f32) -> D2D1_COLOR_F {
    let tm = crate::tema::t();
    let base = if tm.claro { rgba(0.085, 0.085, 0.095, 1.0) } else { crate::tema::lleno(tm.barra) };
    D2D1_COLOR_F { a, ..base }
}

fn dibujar(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32) {
    let d = v.dpi;
    v.zonas.clear();
    unsafe {
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        let color = if v.hay_cuadro { con_color(v, dc) } else { None };
        if let (true, Some((_, b, vw, vh))) = (v.hay_cuadro, &v.textura) {
            let (vw, vh) = (*vw as f32, *vh as f32);
            let e = if v.llenar { (w / vw).max(h / vh) } else { (w / vw).min(h / vh) };
            let (aw, ah) = (vw * e, vh * e);
            let (x, y) = (((w - aw) / 2.0).round(), ((h - ah) / 2.0).round());
            // Al achicar mucho se usa un filtro mejor para que no salgan dientes.
            let modo = if e < 0.6 { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC } else { D2D1_INTERPOLATION_MODE_LINEAR };
            match color {
                Some(c) => {
                    dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: e, M12: 0.0, M21: 0.0, M22: e, M31: x, M32: y });
                    if let Ok(c) = c.GetOutput() {
                        dc.DrawImage(&c, None, None, modo, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    }
                    dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2::identity());
                }
                None => dc.DrawBitmap(b, Some(&rect(x, y, x + aw, y + ah)), 1.0, modo, None, None),
            }
        }
    }
    let a = v.ver;
    let vacio = v.rep.is_none();
    if vacio || v.error.is_some() {
        dibujar_vacio(v, dc, w, h);
    }
    dibujar_subs(v, dc, w, h);
    if a > 0.0 {
        dibujar_arriba(v, dc, w, a);
        if !vacio {
            dibujar_control(v, dc, w, h, a);
        }
        if v.panel && !vacio {
            dibujar_lista(v, dc, w, h, a);
        }
    }
    if let Some((t, _)) = v.aviso.clone() {
        let an = (medir(v, &t, 14.0) + 28.0 * d).min(w - 32.0 * d);
        let r = rect(16.0 * d, (BARRA + 8.0) * d, 16.0 * d + an, (BARRA + 42.0) * d);
        caja(dc, r, crate::caracter::radio(10.0) * d, rgba(0.07, 0.07, 0.08, 0.85));
        texto(v, dc, &t, 14.0, true, rect(r.left + 14.0 * d, r.top, r.right - 14.0 * d, r.bottom), rgba(1.0, 1.0, 1.0, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
}

fn medir(v: &Visor, s: &str, tam: f32) -> f32 {
    render::text_format(&v.gpu.dwrite, "Segoe UI Variable Text", tam * v.dpi, true).map(|f| render::medir(&v.gpu.dwrite, &f, s)).unwrap_or(100.0)
}

fn dibujar_vacio(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32) {
    let d = v.dpi;
    let cy = h / 2.0 - 40.0 * d;
    let blanco = |a| rgba(1.0, 1.0, 1.0, a);
    let (ic, t, s) = match &v.error {
        Some(e) => ('\u{E783}', tr("No se pudo reproducir"), e.clone()),
        None => ('\u{E714}', tr("Abre o arrastra un video"), tr("También puedes soltar un archivo de subtítulos sobre un video abierto.").to_string()),
    };
    simbolo(v, dc, ic, 44.0, rect(0.0, cy - 70.0 * d, w, cy), blanco(0.35));
    texto(v, dc, t, 18.0, true, rect(20.0 * d, cy, w - 20.0 * d, cy + 34.0 * d), blanco(0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
    texto(v, dc, &s, 13.0, false, rect(20.0 * d, cy + 34.0 * d, w - 20.0 * d, cy + 60.0 * d), blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
    let an = medir(v, tr("Abrir archivo"), 14.0) + 40.0 * d;
    let r = rect((w - an) / 2.0, cy + 78.0 * d, (w + an) / 2.0, cy + 114.0 * d);
    let letra = crate::caracter::principal(dc, r, d, acento(1.0), crate::tema::t().acento2, v.hover == Some(Zona::Abrir));
    texto(v, dc, tr("Abrir archivo"), 14.0, true, r, letra, DWRITE_TEXT_ALIGNMENT_CENTER);
    v.zonas.push((r, Zona::Abrir));
}

fn dibujar_subs(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32) {
    let s = sub_actual(v);
    if s.is_empty() {
        return;
    }
    let d = v.dpi;
    let tam = (h * 0.048 * v.g.tam_subs).clamp(14.0 * d, 90.0 * d);
    unsafe {
        let Ok(f) = render::text_format(&v.gpu.dwrite, "Segoe UI Variable Display", tam, true) else { return };
        let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_FAR);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let t: Vec<u16> = s.encode_utf16().collect();
        // Con los controles a la vista, el texto sube para no quedar debajo.
        let pie = h * 0.045 * (1.0 - v.ver) + v.ver * 160.0 * d;
        let Ok(l) = v.gpu.dwrite.CreateTextLayout(&t, &f, w * 0.86, (h - pie).max(1.0)) else { return };
        // Contorno: el mismo texto en negro corrido en ocho direcciones.
        let g = (tam * 0.055).max(1.0);
        // `pincel` reusa uno solo y le cambia el color: cada pasada pide el suyo.
        if let Ok(n) = render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.75)) {
            for (x, y) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.3), (1.0, 1.0)] {
                dc.DrawTextLayout(D2D_POINT_2F { x: w * 0.07 + x * g, y: y * g }, &l, &n, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        }
        if let Ok(b) = render::pincel(dc, &rgba(1.0, 1.0, 1.0, 1.0)) {
            dc.DrawTextLayout(D2D_POINT_2F { x: w * 0.07, y: 0.0 }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }
}

fn boton(v: &mut Visor, dc: &ID2D1DeviceContext, z: Zona, s: char, r: D2D_RECT_F, tam: f32, a: f32, elegido: bool) {
    let d = v.dpi;
    let sobre = v.hover == Some(z);
    if sobre {
        caja(dc, r, crate::caracter::radio(8.0) * d, rgba(1.0, 1.0, 1.0, 0.14 * a));
    }
    let c = if elegido { acento(a) } else { rgba(1.0, 1.0, 1.0, a * if sobre { 1.0 } else { 0.85 }) };
    simbolo(v, dc, s, tam, r, c);
    v.zonas.push((r, z));
}

fn dibujar_arriba(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, a: f32) {
    let d = v.dpi;
    let alto = BARRA * d;
    // Sombra en degradado para que el titulo se lea sobre cualquier imagen.
    unsafe {
        let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: rgba(0.0, 0.0, 0.0, 0.65 * a) }, D2D1_GRADIENT_STOP { position: 1.0, color: rgba(0.0, 0.0, 0.0, 0.0) }];
        let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: alto * 1.7 } };
        if let Ok(g) = (*dc).cast::<ID2D1RenderTarget>().and_then(|rt| rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)) {
            if let Ok(b) = (*dc).cast::<ID2D1RenderTarget>().and_then(|rt| rt.CreateLinearGradientBrush(&p, None, &g)) {
                dc.FillRectangle(&rect(0.0, 0.0, w, alto * 1.7), &b);
            }
        }
    }
    let bw = 46.0 * d;
    let maxi = unsafe { !v.hwnd.is_invalid() && IsZoomed(v.hwnd).as_bool() };
    let mut x = w;
    for (z, s) in [(Zona::Cerrar, '\u{E8BB}'), (Zona::Max, if maxi { '\u{E923}' } else { '\u{E922}' }), (Zona::Min, '\u{E921}')] {
        let r = rect(x - bw, 0.0, x, alto);
        if v.hover == Some(z) {
            caja(dc, r, 0.0, if z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, a) } else { rgba(1.0, 1.0, 1.0, 0.16 * a) });
        }
        simbolo(v, dc, s, 10.0, r, rgba(1.0, 1.0, 1.0, a));
        v.zonas.push((r, z));
        x -= bw;
    }
    let en = v.encima;
    boton(v, dc, Zona::Encima, if en { '\u{E842}' } else { '\u{E718}' }, rect(x - 40.0 * d, 6.0 * d, x - 6.0 * d, alto - 6.0 * d), 13.0, a, en);
    if let Some(p) = v.lista.get(v.idx) {
        let t = nombre(p);
        texto(v, dc, &t, 13.0, true, rect(16.0 * d, 0.0, x - 52.0 * d, alto), rgba(1.0, 1.0, 1.0, 0.95 * a), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
}

/// Linea con lo avanzado en color y una perilla al pasar el mouse.
fn linea(v: &Visor, dc: &ID2D1DeviceContext, r: D2D_RECT_F, f: f32, viva: bool, a: f32) {
    let d = v.dpi;
    let (cy, g) = ((r.top + r.bottom) / 2.0, if viva { 3.0 } else { 2.0 } * d);
    let x = r.left + (r.right - r.left) * f.clamp(0.0, 1.0);
    caja(dc, rect(r.left, cy - g, r.right, cy + g), g, rgba(1.0, 1.0, 1.0, 0.22 * a));
    if x > r.left + 0.5 {
        caja(dc, rect(r.left, cy - g, x.max(r.left + g * 2.0), cy + g), g, acento(a));
    }
    if viva {
        caja(dc, rect(x - 6.5 * d, cy - 6.5 * d, x + 6.5 * d, cy + 6.5 * d), 6.5 * d, rgba(1.0, 1.0, 1.0, a));
    }
}

fn dibujar_control(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32, a: f32) {
    let d = v.dpi;
    let an = (w - 32.0 * d).min(640.0 * d);
    let (l, t) = ((w - an) / 2.0, h - (24.0 + 96.0) * d + (1.0 - a) * 12.0 * d);
    let r = rect(l, t, l + an, t + 96.0 * d);
    // Sombra suave y el tono oscuro del tema: el panel se despega de cualquier imagen.
    crate::caracter::sombra(dc, r, crate::caracter::radio(18.0) * d, d, a);
    caja(dc, r, crate::caracter::radio(18.0) * d, panel(0.88 * a));
    unsafe {
        if let Ok(b) = render::pincel(dc, &rgba(1.0, 1.0, 1.0, 0.1 * a)) {
            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: crate::caracter::radio(18.0) * d, radiusY: crate::caracter::radio(18.0) * d }, &b, 1.0, None);
        }
    }
    v.zonas.push((r, Zona::Panel));
    let (pos, dura, pausado) = v.rep.as_ref().map(|r| (r.pos(), r.dura(), r.pausado())).unwrap_or((0.0, 0.0, true));
    let pos = v.apunta.unwrap_or(pos);
    let cy = t + 34.0 * d;
    let cuadro = |cx: f32, lado: f32| rect(cx - lado * d / 2.0, cy - lado * d / 2.0, cx + lado * d / 2.0, cy + lado * d / 2.0);
    let cx = l + an / 2.0;
    boton(v, dc, Zona::Atras, '\u{ED3C}', cuadro(cx - 50.0 * d, 36.0), 18.0, a, false);
    boton(v, dc, Zona::Adelante, '\u{ED3D}', cuadro(cx + 50.0 * d, 36.0), 18.0, a, false);
    let angosto = an < 460.0 * d;
    if !angosto || v.lista.len() > 1 {
        let b = if v.lista.len() > 1 { a } else { a * 0.3 };
        boton(v, dc, Zona::Anterior, '\u{E892}', cuadro(cx - 94.0 * d, 34.0), 14.0, b, false);
        boton(v, dc, Zona::Siguiente, '\u{E893}', cuadro(cx + 94.0 * d, 34.0), 14.0, b, false);
    }
    // Reproducir: redondo y del color del tema, es la accion principal.
    let rp = cuadro(cx, if v.hover == Some(Zona::Play) { 46.0 } else { 44.0 });
    let halo = if v.hover == Some(Zona::Play) { 0.30 } else { 0.18 };
    caja(dc, rect(rp.left - 5.0 * d, rp.top - 5.0 * d, rp.right + 5.0 * d, rp.bottom + 5.0 * d), 28.0 * d, acento(halo * a));
    caja(dc, rp, 23.0 * d, acento(a));
    let s = crate::tema::sobre(acento(1.0));
    simbolo(v, dc, if pausado { '\u{F5B0}' } else { '\u{F8AE}' }, 17.0, rp, D2D1_COLOR_F { a, ..s });
    v.zonas.push((rp, Zona::Play));
    let mudo = v.mudo || v.g.volumen <= 0.0;
    boton(v, dc, Zona::Mudo, if mudo { '\u{E74F}' } else { '\u{E767}' }, cuadro(l + 30.0 * d, 34.0), 15.0, a, false);
    if !angosto {
        let rv = rect(l + 50.0 * d, cy - 12.0 * d, l + 124.0 * d, cy + 12.0 * d);
        let viva = v.hover == Some(Zona::Volumen) || v.tirando == Some(Zona::Volumen);
        linea(v, dc, rv, if v.mudo { 0.0 } else { v.g.volumen }, viva, a);
        v.zonas.push((rv, Zona::Volumen));
    }
    let completa = v.completa.is_some();
    let (hay, panel) = (v.sub.is_some(), v.panel);
    boton(v, dc, Zona::Completa, if completa { '\u{E73F}' } else { '\u{E740}' }, cuadro(l + an - 30.0 * d, 34.0), 14.0, a, false);
    if !angosto {
        boton(v, dc, Zona::Lista, '\u{E8FD}', cuadro(l + an - 66.0 * d, 34.0), 14.0, a, panel);
    }
    if an > 540.0 * d {
        boton(v, dc, Zona::Subs, '\u{E7F0}', cuadro(l + an - 102.0 * d, 34.0), 15.0, a, hay);
        let rv = cuadro(l + an - 140.0 * d, 34.0);
        let t = format!("{}×", coma(v.vel));
        if v.hover == Some(Zona::Velocidad) {
            caja(dc, rv, crate::caracter::radio(8.0) * d, rgba(1.0, 1.0, 1.0, 0.14 * a));
        }
        texto(v, dc, &t, 12.0, true, rv, if v.vel != 1.0 { acento(a) } else { rgba(1.0, 1.0, 1.0, 0.85 * a) }, DWRITE_TEXT_ALIGNMENT_CENTER);
        v.zonas.push((rv, Zona::Velocidad));
    }
    // Linea de tiempo.
    let (y0, y1) = (t + 64.0 * d, t + 86.0 * d);
    let gris = rgba(1.0, 1.0, 1.0, 0.75 * a);
    let cw = if dura >= 3600.0 { 58.0 } else { 46.0 } * d;
    texto(v, dc, &duracion(pos), 12.0, false, rect(l + 12.0 * d, y0, l + 12.0 * d + cw, y1), gris, DWRITE_TEXT_ALIGNMENT_CENTER);
    texto(v, dc, &duracion(dura), 12.0, false, rect(l + an - 12.0 * d - cw, y0, l + an - 12.0 * d, y1), gris, DWRITE_TEXT_ALIGNMENT_CENTER);
    let rt = rect(l + 18.0 * d + cw, y0, l + an - 18.0 * d - cw, y1);
    let viva = v.hover == Some(Zona::Tiempo) || v.tirando == Some(Zona::Tiempo);
    linea(v, dc, rt, if dura > 0.0 { (pos / dura) as f32 } else { 0.0 }, viva, a);
    v.zonas.push((rt, Zona::Tiempo));
    let cy = (rt.top + rt.bottom) / 2.0;
    let en = |s: f64| rt.left + (rt.right - rt.left) * (s / dura.max(0.001)).clamp(0.0, 1.0) as f32;
    // Un corte en la linea donde empieza cada capitulo, y el tramo que se repite.
    for c in v.capitulos.iter().filter(|c| c.ini > 0.5 && c.ini < dura) {
        let x = en(c.ini);
        caja(dc, rect(x - 1.0 * d, cy - 3.5 * d, x + 1.0 * d, cy + 3.5 * d), 0.0, rgba(0.05, 0.05, 0.06, a));
    }
    if let Some((i, f)) = v.tramo {
        let (x0, x1) = (en(i), en(f.unwrap_or(pos).max(i)));
        caja(dc, rect(x0, cy + 6.0 * d, x1.max(x0 + 2.0 * d), cy + 8.5 * d), 1.2 * d, rgba(1.0, 0.78, 0.2, a));
    }
    if viva && dura > 0.0 {
        let x = v.raton.0.clamp(rt.left, rt.right);
        let seg = dura * ((x - rt.left) / (rt.right - rt.left)) as f64;
        let mut s = duracion(seg);
        if let Some(c) = capitulos::en(&v.capitulos, seg).and_then(|i| v.capitulos.get(i)) {
            s = format!("{s}  ·  {}", c.nombre);
        }
        let an = (medir(v, &s, 12.0) + 16.0 * d).min(w - 16.0 * d);
        let x = x.clamp(an / 2.0 + 8.0 * d, (w - an / 2.0 - 8.0 * d).max(an / 2.0 + 8.0 * d));
        // La imagen de ese momento.
        let n = (seg / paso_mini(dura)).round() as i32;
        if let (false, Some(p)) = (v.minis.contains_key(&n), &v.pedir_mini) {
            let _ = p.send((n, n as f64 * paso_mini(dura)));
        }
        // Mientras llega, la mas cercana que ya este.
        let cerca = (0..4).flat_map(|k| [n - k, n + k]).find_map(|k| v.minis.get(&k).cloned().flatten());
        if let Some(b) = cerca {
            let z = unsafe { b.GetSize() };
            let (bw, bh) = (180.0 * d, 180.0 * d * z.height / z.width.max(1.0));
            let bx = v.raton.0.clamp(bw / 2.0 + 10.0 * d, (w - bw / 2.0 - 10.0 * d).max(bw / 2.0 + 10.0 * d));
            let r = rect(bx - bw / 2.0, t - 40.0 * d - bh, bx + bw / 2.0, t - 40.0 * d);
            caja(dc, rect(r.left - 3.0 * d, r.top - 3.0 * d, r.right + 3.0 * d, r.bottom + 3.0 * d), 5.0 * d, rgba(0.07, 0.075, 0.08, 0.94));
            unsafe { dc.DrawBitmap(&b, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
        }
        let g = rect(x - an / 2.0, t - 32.0 * d, x + an / 2.0, t - 6.0 * d);
        caja(dc, g, crate::caracter::radio(8.0) * d, rgba(0.07, 0.075, 0.08, 0.94));
        texto(v, dc, &s, 12.0, true, g, rgba(1.0, 1.0, 1.0, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

fn dibujar_lista(v: &mut Visor, dc: &ID2D1DeviceContext, w: f32, h: f32, a: f32) {
    let d = v.dpi;
    let an = (300.0 * d).min(w * 0.6);
    let r = rect(w - an - 16.0 * d, (BARRA + 8.0) * d, w - 16.0 * d, h - 136.0 * d);
    if r.bottom - r.top < 80.0 * d {
        return;
    }
    caja(dc, r, crate::caracter::radio(14.0) * d, panel(0.9 * a));
    v.zonas.push((r, Zona::Panel));
    let fila = 34.0 * d;
    let dentro = rect(r.left + 8.0 * d, r.top + 8.0 * d, r.right - 8.0 * d, r.bottom - 8.0 * d);
    let alto = dentro.bottom - dentro.top;
    v.desliza = v.desliza.clamp(0.0, (fila * v.lista.len() as f32 - alto).max(0.0));
    unsafe { dc.PushAxisAlignedClip(&dentro, D2D1_ANTIALIAS_MODE_ALIASED) };
    let desde = (v.desliza / fila) as usize;
    for i in desde..v.lista.len().min(desde + (alto / fila) as usize + 2) {
        let y = dentro.top + i as f32 * fila - v.desliza;
        let rf = rect(dentro.left, y, dentro.right, y + fila);
        let (sel, sobre) = (i == v.idx, v.hover == Some(Zona::Elemento(i)));
        let mut letra = rgba(1.0, 1.0, 1.0, 0.85 * a);
        if sel {
            letra = crate::caracter::marcar(dc, rf, d, rgba(1.0, 1.0, 1.0, 1.0), acento(1.0), a).1;
        } else if sobre {
            caja(dc, rf, crate::caracter::radio(8.0) * d, rgba(1.0, 1.0, 1.0, 0.07 * a));
        }
        let t = v.lista[i].file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        texto(v, dc, &t, 13.0, sel, rect(rf.left + 10.0 * d, rf.top, rf.right - 8.0 * d, rf.bottom), letra, DWRITE_TEXT_ALIGNMENT_LEADING);
        v.zonas.push((rect(rf.left, rf.top.max(dentro.top), rf.right, rf.bottom.min(dentro.bottom)), Zona::Elemento(i)));
    }
    unsafe { dc.PopAxisAlignedClip() };
}

// ---------------------------------------------------------------------------------------------
// Mouse, teclado y menu
// ---------------------------------------------------------------------------------------------

fn zona_en(v: &Visor, x: f32, y: f32) -> Option<Zona> {
    v.zonas.iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|z| z.1)
}

/// Arrastre sobre la linea de tiempo o el volumen.
fn tirar(v: &mut Visor, x: f32) {
    let Some(z) = v.tirando else { return };
    let Some((r, _)) = v.zonas.iter().find(|q| q.1 == z).copied() else { return };
    let f = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
    match z {
        Zona::Volumen => volumen(v, f),
        Zona::Tiempo => v.apunta = v.rep.as_ref().map(|r| r.dura() * f as f64),
        _ => {}
    }
}

fn clic(z: Zona) {
    match z {
        Zona::Cerrar => {
            if let Some(h) = con(|v| v.hwnd) {
                unsafe {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        Zona::Min => {
            if let Some(h) = con(|v| v.hwnd) {
                unsafe {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
            }
        }
        Zona::Max => {
            let (h, completa) = con(|v| (v.hwnd, v.completa.is_some())).unwrap_or_default();
            if completa {
                alternar_completa();
            } else {
                unsafe {
                    let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
            }
        }
        Zona::Encima => alternar_encima(),
        Zona::Mudo => silenciar(),
        Zona::Anterior => saltar(-1),
        Zona::Siguiente => saltar(1),
        Zona::Atras => mover(-10.0),
        Zona::Adelante => mover(30.0),
        Zona::Play => pausar_o_seguir(),
        Zona::Subs => cambiar_subs(),
        Zona::Velocidad => {
            let a = con(|v| v.vel).unwrap_or(1.0);
            poner_velocidad(if a >= 2.0 { 1.0 } else { *VELOCIDADES.iter().find(|x| **x > a).unwrap_or(&1.0) });
        }
        Zona::Lista => {
            con(|v| v.panel = !v.panel);
        }
        Zona::Completa => alternar_completa(),
        Zona::Abrir => elegir_archivo(),
        Zona::Elemento(i) => {
            con(|v| {
                recordar(v);
                cargar(v, i);
            });
        }
        Zona::Tiempo | Zona::Volumen | Zona::Panel => {}
    }
    repintar();
}

fn menu() {
    let Some((h, hay, subs, sub, pistas, vel, llenar, bucle, encima, ruta)) = con(|v| {
        (v.hwnd, v.rep.is_some(), v.subs.iter().map(|s| s.nombre.clone()).collect::<Vec<_>>(), v.sub, v.rep.as_ref().map(|r| r.pistas()).unwrap_or_default(), v.vel, v.llenar, v.bucle, v.encima, v.lista.get(v.idx).cloned())
    }) else {
        return;
    };
    unsafe {
        let (Ok(m), Ok(ms), Ok(ma), Ok(mv)) = (CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu(), CreatePopupMenu()) else { return };
        let item = |m: HMENU, id: usize, t: &str, activo: bool, marcado: bool| {
            let f = MF_STRING | if activo { MF_ENABLED } else { MF_GRAYED } | if marcado { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, f, id, &HSTRING::from(t.replace('&', "&&")));
        };
        let sep = |m: HMENU| {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        item(ms, 100, tr("Sin subtítulos"), hay, sub.is_none());
        for (i, s) in subs.iter().enumerate().take(50) {
            item(ms, 101 + i, s, true, sub == Some(i));
        }
        sep(ms);
        item(ms, 160, &format!("{}\tZ", tr("Atrasar 0,5 s")), sub.is_some(), false);
        item(ms, 161, &format!("{}\tX", tr("Adelantar 0,5 s")), sub.is_some(), false);
        item(ms, 162, tr("Letra más grande"), hay, false);
        item(ms, 163, tr("Letra más chica"), hay, false);
        for (n, (i, idioma, sel)) in pistas.iter().enumerate() {
            let t = if idioma.is_empty() { fmt("Pista {}", &[&(n + 1)]) } else { fmt("Pista {} ({})", &[&(n + 1), idioma]) };
            item(ma, 200 + *i as usize, &t, true, *sel);
        }
        for (i, x) in VELOCIDADES.iter().enumerate() {
            item(mv, 300 + i, &format!("{}×", coma(*x)), hay, (*x - vel).abs() < 0.01);
        }
        item(m, 1, &format!("{}\tCtrl+O", tr("Abrir archivo…")), true, false);
        item(m, 2, &format!("{}\tCtrl+V", tr("Abrir el enlace copiado")), true, false);
        sep(m);
        let _ = AppendMenuW(m, MF_POPUP, ms.0 as usize, &HSTRING::from(tr("Subtítulos")));
        if pistas.len() > 1 {
            let _ = AppendMenuW(m, MF_POPUP, ma.0 as usize, &HSTRING::from(tr("Sonido")));
        }
        let _ = AppendMenuW(m, MF_POPUP, mv.0 as usize, &HSTRING::from(tr("Velocidad")));
        let (caps, va, tramo, imagen, sonido) = con(|v| (v.capitulos.clone(), v.rep.as_ref().and_then(|r| capitulos::en(&v.capitulos, r.pos())), v.tramo, v.g.imagen, v.g.sonido)).unwrap_or_default();
        if let (false, Ok(mc)) = (caps.is_empty(), CreatePopupMenu()) {
            for (i, c) in caps.iter().enumerate().take(200) {
                item(mc, 400 + i, &format!("{}\t{}", c.nombre, duracion(c.ini)), true, va == Some(i));
            }
            let _ = AppendMenuW(m, MF_POPUP, mc.0 as usize, &HSTRING::from(tr("Capítulos")));
        }
        if let Ok(mi) = CreatePopupMenu() {
            for (i, t) in [tr("Más brillo"), tr("Menos brillo"), tr("Más contraste"), tr("Menos contraste"), tr("Más color"), tr("Menos color")].iter().enumerate() {
                item(mi, 700 + i, t, hay, false);
            }
            sep(mi);
            item(mi, 706, tr("Como viene"), hay, imagen == NORMAL);
            let _ = AppendMenuW(m, MF_POPUP, mi.0 as usize, &HSTRING::from(tr("Imagen")));
        }
        if let Ok(me) = CreatePopupMenu() {
            for (i, a) in crate::ecualizador::AJUSTES.iter().enumerate() {
                item(me, 720 + i, tr(a.0), true, sonido == i);
            }
            let _ = AppendMenuW(m, MF_POPUP, me.0 as usize, &HSTRING::from(tr("Ecualizador")));
        }
        item(m, 9, &format!("{}\tB", match tramo {
            None => tr("Repetir un tramo desde aquí"),
            Some((_, None)) => tr("Repetir hasta aquí"),
            _ => tr("Dejar de repetir el tramo"),
        }), hay, tramo.is_some());
        item(m, 3, &format!("{}\tA", tr("Llenar la ventana")), hay, llenar);
        item(m, 4, &format!("{}\tL", tr("Repetir este video")), hay, bucle);
        item(m, 5, &format!("{}\tT", tr("Siempre encima")), true, encima);
        sep(m);
        item(m, 6, &format!("{}\tS", tr("Guardar esta imagen")), hay, false);
        let paquete = crate::enviar::Paquete::archivos(ruta.iter().filter(|r| r.is_file()).cloned().collect());
        crate::enviar::submenu(m, &paquete, "video");
        item(m, 7, tr("Mostrar en la carpeta"), ruta.as_ref().is_some_and(|r| r.exists()), false);
        sep(m);
        item(m, 8, tr("Atajos del teclado"), true, false);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let id = BOOL(sin_congelar(|| crate::menu::seguir_con(m, pt.x, pt.y, h, &[], false)) as i32).0 as usize;
        let _ = DestroyMenu(m);
        if crate::enviar::elegido(id as i32, &paquete) == Some(false) {
            con(|v| avisar(v, tr("No se pudo enviar. Revisa que Vantel esté abierto.")));
        }
        match id {
            1 => elegir_archivo(),
            2 => pegar(),
            3 => {
                con(|v| v.llenar = !v.llenar);
            }
            4 => {
                con(|v| v.bucle = !v.bucle);
            }
            5 => alternar_encima(),
            6 => capturar(),
            7 => {
                if let Some(d) = ruta.as_ref().and_then(|r| r.parent()) {
                    let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(d).spawn();
                }
            }
            8 => atajos(h),
            9 => marcar_tramo(),
            400..=600 => {
                con(|v| {
                    if let (Some(c), Some(r)) = (v.capitulos.get(id - 400), &v.rep) {
                        r.ir(c.ini);
                    }
                });
            }
            700..=706 => {
                con(|v| {
                    let i = &mut v.g.imagen;
                    match id {
                        700 | 701 => i[0] = (i[0] + if id == 700 { 0.05 } else { -0.05 }).clamp(-0.5, 0.5),
                        702 | 703 => i[1] = (i[1] + if id == 702 { 0.1 } else { -0.1 }).clamp(0.5, 1.5),
                        704 | 705 => i[2] = (i[2] + if id == 704 { 0.15 } else { -0.15 }).clamp(0.0, 2.0),
                        _ => *i = NORMAL,
                    }
                    let [b, c, s] = *i;
                    let t = fmt("Brillo {} · Contraste {} % · Color {} %", &[&format!("{:+.0}", b * 100.0), &format!("{:.0}", c * 100.0), &format!("{:.0}", s * 100.0)]);
                    avisar(v, &t);
                });
            }
            720..=740 => {
                con(|v| {
                    v.g.sonido = id - 720;
                    poner_sonido(&v.g);
                });
            }
            100 => {
                con(|v| v.sub = None);
            }
            101..=150 => {
                con(|v| v.sub = Some(id - 101));
            }
            160 => adelantar_subs(0.5),
            161 => adelantar_subs(-0.5),
            162 | 163 => {
                con(|v| v.g.tam_subs = (v.g.tam_subs * if id == 162 { 1.2 } else { 1.0 / 1.2 }).clamp(0.5, 2.5));
            }
            200..=299 => {
                con(|v| v.rep.as_ref().map(|r| r.elegir_pista(id as u32 - 200)));
            }
            300..=320 => poner_velocidad(VELOCIDADES[id - 300]),
            _ => {}
        }
    }
    repintar();
}

fn poner_sonido(g: &Guardado) {
    let a = crate::ecualizador::AJUSTES.get(g.sonido).unwrap_or(&crate::ecualizador::AJUSTES[0]);
    crate::ecualizador::poner(g.sonido > 0, &a.1);
}

fn atajos(h: HWND) {
    let l = [
        ("Espacio", crate::i18n::tr("Reproducir o pausar")),
        ("← →", "5 segundos atrás o adelante (con Ctrl, 1 minuto)"),
        ("↑ ↓", crate::i18n::tr("Volumen")),
        ("F", crate::i18n::tr("Pantalla completa (Esc para salir)")),
        ("M", crate::i18n::tr("Silenciar")),
        ("[ ]", crate::i18n::tr("Velocidad (Retroceso: normal)")),
        (", .", crate::i18n::tr("Cuadro anterior o siguiente")),
        ("C", crate::i18n::tr("Cambiar o quitar subtítulos")),
        ("Z X", crate::i18n::tr("Atrasar o adelantar los subtítulos")),
        ("P N", crate::i18n::tr("Video anterior o siguiente")),
        ("S", crate::i18n::tr("Guardar la imagen")),
        ("A", crate::i18n::tr("Llenar la ventana")),
        ("L", crate::i18n::tr("Repetir")),
        ("T", crate::i18n::tr("Siempre encima")),
        ("B", crate::i18n::tr("Repetir un tramo: comienzo, final y dejar")),
        ("Re Pág, Av Pág", crate::i18n::tr("Capítulo anterior o siguiente")),
    ];
    let t = l.map(|(a, b)| format!("{}\t{}", tr(a), tr(b))).join("\n");
    unsafe {
        sin_congelar(|| MessageBoxW(h, &HSTRING::from(t), crate::i18n::w("Atajos del teclado"), MB_OK));
    }
}

fn pegar() {
    match crate::portapapeles::texto_actual().map(|t| t.trim().trim_matches('"').to_string()) {
        Some(t) if crate::descargas::nombres::es_enlace(&t) || Path::new(&t).exists() => abrir_pedido(&t),
        _ => {
            con(|v| avisar(v, tr("No hay un enlace copiado")));
        }
    }
    repintar();
}

fn tecla(k: VIRTUAL_KEY, ctrl: bool) {
    match k {
        VK_SPACE | VK_K => pausar_o_seguir(),
        VK_LEFT => mover(if ctrl { -60.0 } else { -5.0 }),
        VK_RIGHT => mover(if ctrl { 60.0 } else { 5.0 }),
        VK_UP | VK_DOWN => {
            con(|v| {
                let x = v.g.volumen + if k == VK_UP { 0.05 } else { -0.05 };
                volumen(v, x);
                pintar_con(v);
            });
        }
        VK_O if ctrl => elegir_archivo(),
        VK_V if ctrl => pegar(),
        VK_F | VK_F11 | VK_RETURN => alternar_completa(),
        VK_ESCAPE => {
            if con(|v| v.completa.is_some()) == Some(true) {
                alternar_completa();
            } else {
                con(|v| v.panel = false);
            }
        }
        VK_M => silenciar(),
        VK_OEM_4 => paso_velocidad(false),
        VK_OEM_6 => paso_velocidad(true),
        VK_BACK => poner_velocidad(1.0),
        VK_OEM_COMMA | VK_OEM_PERIOD => {
            con(|v| {
                if let Some(r) = &v.rep {
                    r.pausar();
                    unsafe {
                        // Hacia atras no todos los formatos saben: se retrocede un cuadro por tiempo.
                        if k == VK_OEM_PERIOD {
                            let _ = r.m.FrameStep(true);
                        } else {
                            r.ir(r.pos() - 1.0 / 24.0);
                        }
                    }
                }
            });
        }
        VK_C => cambiar_subs(),
        VK_Z => adelantar_subs(0.5),
        VK_X => adelantar_subs(-0.5),
        VK_P => saltar(-1),
        VK_N => saltar(1),
        VK_S => capturar(),
        VK_T => alternar_encima(),
        VK_B => marcar_tramo(),
        VK_PRIOR => capitulo(-1),
        VK_NEXT => capitulo(1),
        VK_A | VK_L => {
            con(|v| {
                if k == VK_A {
                    v.llenar = !v.llenar;
                    avisar(v, if v.llenar { tr("Llena la ventana") } else { tr("Se ve completo") });
                } else {
                    v.bucle = !v.bucle;
                    avisar(v, if v.bucle { tr("Se repite") } else { tr("Ya no se repite") });
                }
            });
        }
        _ => return,
    }
    repintar();
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(h, msg, wp, lp) {
        return r;
    }
    let punto = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            if IsZoomed(h).as_bool() && con(|v| v.completa.is_some()) != Some(true) {
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let dpi = GetDpiForWindow(h);
                let b = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                p.rgrc[0].left += b;
                p.rgrc[0].right -= b;
                p.rgrc[0].top += b;
                p.rgrc[0].bottom -= b;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let (x, y) = punto();
            let mut pt = POINT { x: x as i32, y: y as i32 };
            let _ = ScreenToClient(h, &mut pt);
            let (x, y) = (pt.x as f32, pt.y as f32);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let (d, completa) = con(|v| (v.dpi, v.completa.is_some())).unwrap_or((1.0, false));
            if !completa && !IsZoomed(h).as_bool() {
                let (w, al, b) = (rc.right as f32, rc.bottom as f32, 6.0 * d);
                let ht = match (x < b, x >= w - b, y < b, y >= al - b) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, ..) => HTLEFT,
                    (_, true, ..) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTNOWHERE,
                };
                if ht != HTNOWHERE {
                    return LRESULT(ht as isize);
                }
                if y < BARRA * d {
                    return LRESULT(match con(|v| zona_en(v, x, y)).flatten() {
                        Some(Zona::Max) => HTMAXBUTTON,
                        Some(_) => HTCLIENT,
                        None => HTCAPTION,
                    } as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            con(|v| {
                v.movido = Instant::now();
                v.hover = (wp.0 as u32 == HTMAXBUTTON).then_some(Zona::Max);
                pintar_con(v);
            });
            DefWindowProcW(h, msg, wp, lp)
        }
        // La franja de arriba es «titulo» para poder mover la ventana, pero el doble clic tambien va
        // a pantalla completa, como en el resto del video.
        WM_NCLBUTTONDBLCLK if wp.0 as u32 == HTCAPTION => {
            alternar_completa();
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => LRESULT(0),
        WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
            clic(Zona::Max);
            LRESULT(0)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            con(|v| {
                v.hover = None;
                v.raton = (-1.0, -1.0);
            });
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let mut mover_ventana = false;
            con(|v| {
                // Windows repite el aviso aunque el mouse no se mueva.
                if v.raton == (x, y) {
                    return;
                }
                v.raton = (x, y);
                v.movido = Instant::now();
                v.hover = zona_en(v, x, y);
                tirar(v, x);
                if let Some(p) = v.apretado {
                    if (x - p.0).abs() + (y - p.1).abs() > 9.0 * v.dpi && v.completa.is_none() {
                        v.apretado = None;
                        mover_ventana = true;
                    }
                }
                pintar_con(v);
            });
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            if mover_ventana {
                let _ = ReleaseCapture();
                let mut p = POINT { x: x as i32, y: y as i32 };
                let _ = ClientToScreen(h, &mut p);
                SendMessageW(h, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM((p.x as u16 as isize) | (p.y as u16 as isize) << 16));
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            match con(|v| (v.ver, matches!(v.hover, Some(z) if z != Zona::Panel))) {
                Some((a, _)) if a <= 0.0 => {
                    SetCursor(None);
                }
                Some((_, mano)) => {
                    SetCursor(LoadCursorW(None, if mano { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
                }
                None => {}
            }
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = punto();
            SetCapture(h);
            con(|v| {
                v.movido = Instant::now();
                let z = zona_en(v, x, y);
                v.hover = z;
                if matches!(z, Some(Zona::Tiempo | Zona::Volumen)) {
                    v.tirando = z;
                    tirar(v, x);
                } else if z.is_none() {
                    v.apretado = Some((x, y));
                }
                pintar_con(v);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto();
            let _ = ReleaseCapture();
            let (tiraba, apretado, z) = con(|v| {
                let t = v.tirando.take();
                if let (Some(Zona::Tiempo), Some(s), Some(r)) = (t, v.apunta.take(), &v.rep) {
                    r.ir(s);
                }
                (t.is_some(), v.apretado.take().is_some(), zona_en(v, x, y))
            })
            .unwrap_or((true, false, None));
            match z {
                _ if tiraba => repintar(),
                Some(z) if !apretado => clic(z),
                None if apretado => {
                    // Se espera por si es un doble clic (pantalla completa).
                    con(|v| v.clic = true);
                    SetTimer(h, TIMER_CLIC, GetDoubleClickTime().min(280), None);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CUADRO => {
            con(avanzar);
            LRESULT(0)
        }
        // Mover o cambiar el tamano tambien detiene el bucle principal.
        WM_ENTERSIZEMOVE => {
            SetTimer(h, TIMER_CUADRO, 15, None);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            let _ = KillTimer(h, TIMER_CUADRO);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CLIC => {
            let _ = KillTimer(h, TIMER_CLIC);
            if con(|v| std::mem::take(&mut v.clic)) == Some(true) {
                pausar_o_seguir();
                con(|v| v.pausado_por_clic = Some(Instant::now()));
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = punto();
            let _ = KillTimer(h, TIMER_CLIC);
            // Con un doble clic lento, el primero ya alcanzo a pausar: se deshace.
            let deshacer = con(|v| {
                v.clic = false;
                v.pausado_por_clic.take().is_some_and(|t| t.elapsed() < Duration::from_millis(500))
            });
            if deshacer == Some(true) {
                pausar_o_seguir();
            }
            match con(|v| zona_en(v, x, y)).flatten() {
                None | Some(Zona::Panel) => alternar_completa(),
                // Dos toques seguidos a un boton son dos toques.
                Some(z) => clic(z),
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let n = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            con(|v| {
                if v.panel && v.hover.is_some() {
                    v.desliza -= n * 70.0 * v.dpi;
                } else {
                    let x = v.g.volumen + n * 0.05;
                    volumen(v, x);
                }
                pintar_con(v);
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            tecla(VIRTUAL_KEY(wp.0 as u16), GetKeyState(VK_CONTROL.0 as i32) < 0);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let d = HDROP(wp.0 as *mut _);
            let n = DragQueryFileW(d, u32::MAX, None);
            let v: Vec<PathBuf> = (0..n)
                .map(|i| {
                    let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                    DragQueryFileW(d, i, Some(&mut b));
                    PathBuf::from(String::from_utf16_lossy(&b[..b.len() - 1]))
                })
                .collect();
            DragFinish(d);
            soltar(v);
            LRESULT(0)
        }
        WM_AVISO => {
            atender();
            LRESULT(0)
        }
        WM_SIZE => {
            repintar();
            LRESULT(0)
        }
        WM_PAINT => {
            repintar();
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_DPICHANGED => {
            con(|v| v.dpi = (wp.0 & 0xFFFF) as f32 / 96.0 * crate::aspecto::escala());
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        crate::aspecto::WM_ASPECTO => {
            crate::tema::fijar(&crate::config::cargar().barra.estilo);
            con(|v| v.dpi = crate::aspecto::dpi(h));
            repintar();
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let d = GetDpiForWindow(h) as i32;
            (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 360 * d / 96, y: 220 * d / 96 };
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Lo mismo, sin transparencia (para las pruebas).
#[cfg(test)]
pub(crate) fn pintar_aparte(gpu: &Gpu, w: u32, h: u32, f: impl FnOnce(&ID2D1DeviceContext)) -> windows::core::Result<Vec<u8>> {
    pintar_textura(gpu, w, h, f).map(opaca)
}

/// Dibuja en una textura que no se ve y devuelve sus pixeles, premultiplicados.
pub(crate) fn pintar_textura(gpu: &Gpu, w: u32, h: u32, f: impl FnOnce(&ID2D1DeviceContext)) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let d3d: ID3D11Device = gpu.dxgi.cast()?;
        let d = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
        let mut t = None;
        d3d.CreateTexture2D(&d, None, Some(&mut t))?;
        let t: ID3D11Texture2D = t.unwrap();
        let dc = gpu.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, colorContext: std::mem::ManuallyDrop::new(None) };
        let b = dc.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, Some(&p))?;
        dc.SetTarget(&b);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.BeginDraw();
        f(&dc);
        dc.EndDraw(None, None)?;
        render::olvidar(&dc);
        leer_textura(&d3d, &t, w, h).ok_or(E_FAIL.into())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Reproduce un video de los que trae Windows, sin ventana, y guarda como se ve con los controles.
    fn foto(ext: &str, n: &str, tema: &'static str) {
        let Some(ruta) = medios::muestra(ext) else { return eprintln!("saltada: no hay {ext} de muestra") };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        crate::i18n::fijar("es");
        crate::tema::fijar(tema);
        let Ok(gpu) = Gpu::con_video() else { return eprintln!("saltada: sin tarjeta gráfica") };
        let mut v = nuevo(gpu, HWND::default(), 1.0, Guardado::default()).unwrap();
        v.mudo = true;
        v.lista = vec![ruta.into(), "Capítulo 2.mp4".into(), "Capítulo 3.mp4".into()];
        cargar(&mut v, 0);
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(40));
            traer_cuadro(&mut v);
            if v.hay_cuadro && v.rep.as_ref().unwrap().pos() > 1.0 {
                break;
            }
        }
        assert!(v.hay_cuadro, "sin imagen: {:?}", v.rep.as_ref().unwrap().error());
        v.subs = vec![Pista { nombre: "es".into(), lineas: vec![subtitulos::Linea { ini: 0.0, fin: 999.0, texto: "Así se ven los subtítulos\nde un video".into() }] }];
        v.sub = Some(0);
        v.panel = true;
        v.hover = Some(Zona::Tiempo);
        v.raton = (500.0, 0.0);
        let (w, h) = (1000u32, 600u32);
        let gpu = v.gpu.clone();
        let dura = v.rep.as_ref().unwrap().dura();
        v.capitulos = vec![Capitulo { ini: 0.0, nombre: "Inicio".into() }, Capitulo { ini: dura * 0.4, nombre: "La llegada".into() }, Capitulo { ini: dura * 0.8, nombre: "Final".into() }];
        v.tramo = Some((dura * 0.45, Some(dura * 0.7)));
        // El cuadro chico llega de su hilo.
        let k = (dura / 2.0 / paso_mini(dura)).round() as i32;
        v.pedir_mini.as_ref().unwrap().send((k, dura / 2.0)).unwrap();
        let mut llego = None;
        for _ in 0..150 {
            std::thread::sleep(Duration::from_millis(40));
            llego = medios::vaciar(&v.minis_leidas).pop();
            if llego.is_some() {
                break;
            }
        }
        let (mw, mh, mpx) = llego.expect("no llego el cuadro chico").2.expect("sin cuadro chico");
        let claro = mpx.chunks_exact(4).map(|p| p[0].max(p[1]).max(p[2])).max();
        assert!(mw >= 200 && mpx.len() == (mw * mh * 4) as usize && claro > Some(30), "{mw}x{mh} {} {claro:?} de {dura} s", mpx.len());
        // Sin color, todo queda en grises; normal, no.
        let gris = |px: &[u8]| px.chunks_exact(4).filter(|p| p[0].abs_diff(p[1]) > 6 || p[1].abs_diff(p[2]) > 6).count();
        (v.ver, v.panel) = (0.0, false);
        let normal = gris(&pintar_aparte(&gpu, w, h, |dc| dibujar(&mut v, dc, w as f32, h as f32)).unwrap());
        v.g.imagen = [0.0, 1.0, 0.0];
        let sin = gris(&pintar_aparte(&gpu, w, h, |dc| dibujar(&mut v, dc, w as f32, h as f32)).unwrap());
        assert!(normal > 1000 && sin < normal / 50, "{normal} {sin}");
        v.efecto = None;
        v.g.imagen = NORMAL;
        (v.ver, v.panel) = (1.0, true);
        let px = pintar_aparte(&gpu, w, h, |dc| {
            v.minis.insert(k, render::bitmap_bgra(dc, mw, mh, &mpx));
            dibujar(&mut v, dc, w as f32, h as f32)
        })
        .unwrap();
        {
            assert!(px.chunks_exact(4).any(|p| p[0] > 40), "todo negro");
            let dir = std::env::var_os("VANTEL_FOTOS").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            crate::imagenes::guardar_png(&dir.join(format!("{n}.png")), w, h, &px).unwrap();
        }
    }

    #[test]
    fn foto_video_mp4() {
        foto("mp4", "video-mp4", "notched");
    }
    #[test]
    fn foto_video_temas() {
        for t in ["premium_claro", "graphite", "catppuccin_oscuro", "neon", "clasico"] {
            foto("mp4", &format!("video-{t}"), t);
        }
    }
    #[test]
    fn foto_video_mkv() {
        foto("mkv", "video-mkv", "notched");
    }
}

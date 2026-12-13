//! Vantel PDF: visor de PDF propio, rapido y liviano (motor PDFium, el mismo de Chrome).
//!
//! Corre en su propio proceso (`vantel.exe --pdf [archivo]`). La ventana se dibuja con el motor
//! de Vantel (Direct2D + DirectComposition) sobre Mica; las paginas las dibuja PDFium en un
//! hilo aparte (`motor`), asi abrir o recorrer un PDF enorme nunca traba la ventana.
//!
//! Lo que hace (al estilo Sumatra):
//! - Desplazamiento continuo y suave, zoom (Ctrl+rueda, Ctrl +/-, Ctrl+0), ajustar al ancho o a
//!   la pagina, girar la vista, ir a una pagina (Ctrl+G), primera y ultima (Inicio/Fin).
//! - Indice del documento (marcadores) en un panel lateral (Ctrl+B o F9).
//! - Buscar (Ctrl+F): resalta todas las coincidencias; Enter / Shift+Enter (o F3) para pasar.
//! - Modo oscuro para leer de noche (Ctrl+D) y pantalla completa (F11) para presentar.
//! - Recuerda en que pagina quedo cada archivo. Contrasenas. Arrastrar un PDF a la ventana.

pub mod motor;
pub mod pdfium;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::explorador::campo::Campo;
use crate::render::{self, rect, rgba, Gpu, Surface};
use motor::{Pedido, Respuesta, WM_PDF};
use pdfium::{ErrorAbrir, Tam};

const CLASE: PCWSTR = w!("Vantel_PDF");
const TIMER_ANIM: usize = 1;
const TIMER_CURSOR: usize = 2;
const WM_MOUSELEAVE: u32 = 0x02A3;

const BARRA: f32 = 48.0;
/// Fila de menus (Archivo, Editar...) debajo de la barra.
const MENUS: f32 = 34.0;
const ARRIBA: f32 = BARRA + MENUS;
const LATERAL: f32 = 270.0;
const SEPARACION: f32 = 14.0;
const MARGEN: f32 = 24.0;
const BOTON_VENTANA: f32 = 46.0;
const ZOOM_MIN: f32 = 0.1;
const ZOOM_MAX: f32 = 8.0;

const SIMBOLOS: &str = "Segoe Fluent Icons";
mod g {
    pub const MENU: char = '\u{E700}';
    pub const MENOS: char = '\u{E71F}';
    pub const MAS: char = '\u{E8A3}';
    pub const PAGINA: char = '\u{E9A6}';
    pub const ANCHO: char = '\u{E8AB}';
    pub const GIRAR: char = '\u{E7AD}';
    pub const LUNA: char = '\u{E708}';
    pub const BUSCAR: char = '\u{E721}';
    pub const ARRIBA: char = '\u{E70E}';
    pub const ABAJO: char = '\u{E70D}';
    pub const COMPLETA: char = '\u{E740}';
    pub const ABRIR: char = '\u{E8E5}';
    pub const CERRAR: char = '\u{E8BB}';
    pub const MIN: char = '\u{E921}';
    pub const MAX: char = '\u{E922}';
    pub const RESTAURAR: char = '\u{E923}';
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ajuste {
    Ancho,
    Pagina,
    Libre,
}

#[derive(Clone, PartialEq, Debug)]
enum Foco {
    Doc,
    Buscar,
    IrA,
    Clave,
}

#[derive(Clone, PartialEq, Debug)]
enum Zona {
    Menu,
    Abrir,
    Comandos,
    IrA,
    Menos,
    Mas,
    Porcentaje,
    Ancho,
    Pagina,
    Girar,
    Oscuro,
    Completa,
    Buscar,
    Anterior,
    Siguiente,
    Min,
    Max,
    Cerrar,
    Indice(usize),
    Doc,
    /// Menu de la fila de menus (0 Archivo, 1 Editar, 2 Ver, 3 Paginas).
    MenuBarra(u8),
}

enum Estado {
    Vacio,
    Cargando,
    Listo,
    Error(String),
}

struct Visor {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    cfg: crate::config::Config,
    tx: Sender<Pedido>,
    ruta: Option<PathBuf>,
    clave: String,
    titulo: String,
    estado: Estado,
    tams: Vec<Tam>,
    indice: Vec<(usize, String, i32)>,
    ajuste: Ajuste,
    zoom: f32,
    giro: i32,
    oscuro: bool,
    lateral: bool,
    completa: Option<(WINDOWPLACEMENT, i32)>,
    scroll: f32,
    scroll_obj: f32,
    scroll_x: f32,
    indice_scroll: f32,
    /// Pagina -> (ancho en pixeles con que se dibujo, mapa).
    cache: HashMap<i32, (i32, ID2D1Bitmap1)>,
    pedidas: HashSet<(i32, i32)>,
    gen: u64,
    foco: Foco,
    campo: Campo,
    cursor_vis: bool,
    texto_busq: String,
    busq_gen: u64,
    busq_lista: bool,
    resultados: Vec<(i32, Vec<[f32; 4]>)>,
    actual: Option<usize>,
    hover: Option<Zona>,
    globo: crate::globo::Estado,
    zonas: Vec<(Zona, D2D_RECT_F)>,
    /// Arrastre con el boton apretado sobre el documento (mano): (x, y, scroll, scroll_x).
    mano: Option<(f32, f32, f32, f32)>,
    aviso: Option<(String, Instant)>,
    /// Pagina a la que ir cuando termine de abrir (la recordada).
    ir_al_abrir: Option<i32>,
}

thread_local! {
    static V: RefCell<Option<Visor>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Visor) -> R) -> Option<R> {
    V.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

// ---------------------------------------------------------------------------------------------
// Pagina recordada por archivo
// ---------------------------------------------------------------------------------------------

fn archivo_posiciones() -> PathBuf {
    crate::config::carpeta().join("pdf_posiciones.json")
}

fn posiciones() -> Vec<(String, i32)> {
    std::fs::read_to_string(archivo_posiciones()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn recordar(ruta: &Path, pag: i32) {
    let clave = ruta.display().to_string().to_lowercase();
    let mut v = posiciones();
    v.retain(|(r, _)| *r != clave);
    v.insert(0, (clave, pag));
    v.truncate(300);
    if let Ok(s) = serde_json::to_string(&v) {
        let _ = std::fs::write(archivo_posiciones(), s);
    }
}

fn recordada(ruta: &Path) -> Option<i32> {
    let clave = ruta.display().to_string().to_lowercase();
    posiciones().into_iter().find(|(r, _)| *r == clave).map(|(_, p)| p)
}

// ---------------------------------------------------------------------------------------------
// Arranque
// ---------------------------------------------------------------------------------------------

pub fn ejecutar(ruta: Option<PathBuf>) {
    let cfg = crate::config::cargar();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    if !pdfium::disponible() {
        unsafe {
            MessageBoxW(None, crate::i18n::w("Falta el motor de PDF (pdfium.dll) junto a Vantel. Reinstala Vantel para recuperarlo."), w!("Vantel PDF"), MB_ICONWARNING | MB_OK);
        }
        return;
    }
    let Ok(gpu) = Gpu::new() else { return };
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(4 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_ACCEPTFILES,
            CLASE,
            w!("Vantel PDF"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1100,
            860,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd) as f32 / 96.0;
        // Tamano inicial segun el monitor: alto casi completo, ancho de lectura comodo.
        let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcWork;
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        let (ww, wh) = (((mh as f32) * 0.92).min(mw as f32 * 0.9) as i32, (mh as f32 * 0.92) as i32);
        let _ = SetWindowPos(hwnd, None, m.left + (mw - ww) / 2, m.top + (mh - wh) / 2, ww, wh, SWP_NOZORDER);
        let tm = crate::tema::por_id(&cfg.barra.estilo);
        let oscuro: i32 = (!tm.claro) as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let mica: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(38), &mica as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        DragAcceptFiles(hwnd, true);
        let tx = motor::iniciar(hwnd);
        V.with(|v| {
            *v.borrow_mut() = Some(Visor {
                hwnd,
                gpu,
                surface: None,
                dpi,
                cfg,
                tx,
                ruta: None,
                clave: String::new(),
                titulo: String::new(),
                estado: Estado::Vacio,
                tams: Vec::new(),
                indice: Vec::new(),
                ajuste: Ajuste::Ancho,
                zoom: 1.0,
                giro: 0,
                oscuro: crate::config::cargar().pdf.oscuro,
                lateral: false,
                completa: None,
                scroll: 0.0,
                scroll_obj: 0.0,
                scroll_x: 0.0,
                indice_scroll: 0.0,
                cache: HashMap::new(),
                pedidas: HashSet::new(),
                gen: 1,
                foco: Foco::Doc,
                campo: Campo::default(),
                cursor_vis: true,
                texto_busq: String::new(),
                busq_gen: 0,
                busq_lista: false,
                resultados: Vec::new(),
                actual: None,
                hover: None,
                zonas: Vec::new(),
                mano: None,
                aviso: None,
                globo: Default::default(),
                ir_al_abrir: None,
            })
        });
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        if let Some(r) = ruta {
            abrir(r, String::new());
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    guardar_posicion();
}

fn abrir(ruta: PathBuf, clave: String) {
    guardar_posicion();
    con(|v| {
        v.estado = Estado::Cargando;
        v.ir_al_abrir = if v.cfg.pdf.recordar { recordada(&ruta) } else { None };
        v.ruta = Some(ruta.clone());
        v.clave = clave.clone();
        v.tams.clear();
        v.indice.clear();
        v.cache.clear();
        v.pedidas.clear();
        v.resultados.clear();
        v.actual = None;
        v.scroll = 0.0;
        v.scroll_obj = 0.0;
        v.gen += 1;
        let _ = v.tx.send(Pedido::Abrir { ruta: ruta.clone(), clave });
        let titulo = format!("{} — Vantel PDF", ruta.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        unsafe {
            let _ = SetWindowTextW(v.hwnd, &HSTRING::from(titulo));
        }
    });
    pintar();
}

fn guardar_posicion() {
    if let Some((r, p)) = con(|v| v.ruta.clone().filter(|_| matches!(v.estado, Estado::Listo)).map(|r| (r, pagina_actual(v)))).flatten() {
        recordar(&r, p);
    }
}

fn elegir_archivo() {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    let h = con(|v| v.hwnd).unwrap_or_default();
    let carpeta = con(|v| v.ruta.as_ref().and_then(|r| r.parent().map(|p| p.to_path_buf()))).flatten();
    if let Some(r) = crate::explorador::elegir(h, false, carpeta, None) {
        if let Some(r) = r {
            crate::explorador::biblioteca::registrar(&r);
            abrir(r, String::new());
        }
        return;
    }
    let r = unsafe {
        (|| -> Option<String> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Documentos PDF"), pszSpec: w!("*.pdf") }];
            let _ = d.SetFileTypes(&f);
            d.Show(h).ok()?;
            let it = d.GetResult().ok()?;
            let p = it.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        })()
    };
    if let Some(r) = r {
        crate::explorador::biblioteca::registrar(Path::new(&r));
        abrir(PathBuf::from(r), String::new());
    }
}

// ---------------------------------------------------------------------------------------------
// Geometria
// ---------------------------------------------------------------------------------------------

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

/// Zona donde van las paginas.
fn area(v: &Visor) -> D2D_RECT_F {
    let (w, h) = tam(v.hwnd);
    if v.completa.is_some() {
        return rect(0.0, 0.0, w, h);
    }
    let x0 = if v.lateral { LATERAL * v.dpi } else { 0.0 };
    rect(x0, ARRIBA * v.dpi, w, h)
}

/// Tamano en puntos de una pagina segun el giro.
fn tam_girado(v: &Visor, i: usize) -> (f32, f32) {
    let t = v.tams[i];
    if v.giro % 2 == 1 {
        (t.h, t.w)
    } else {
        (t.w, t.h)
    }
}

/// Pixeles por punto con el zoom actual.
fn escala(v: &Visor) -> f32 {
    v.zoom * v.dpi * 96.0 / 72.0
}

/// Calcula el zoom de los modos de ajuste segun el tamano de la ventana.
fn reajustar(v: &mut Visor) {
    if v.tams.is_empty() || v.ajuste == Ajuste::Libre {
        return;
    }
    let a = area(v);
    let (aw, ah) = (a.right - a.left - 2.0 * MARGEN * v.dpi, a.bottom - a.top - 2.0 * SEPARACION * v.dpi);
    let base = v.dpi * 96.0 / 72.0;
    let maxw = (0..v.tams.len()).map(|i| tam_girado(v, i).0).fold(1.0_f32, f32::max);
    let p = pagina_actual(v).clamp(0, v.tams.len() as i32 - 1) as usize;
    let (pw, ph) = tam_girado(v, p);
    let z = match v.ajuste {
        Ajuste::Ancho => aw / (maxw * base),
        _ => (aw / (pw * base)).min(ah / (ph * base)),
    };
    v.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
}

/// Arriba de cada pagina (en pixeles, desde el inicio del documento) y alto total.
fn posiciones_paginas(v: &Visor) -> (Vec<f32>, f32) {
    let k = escala(v);
    let sep = SEPARACION * v.dpi;
    let mut y = sep;
    let mut tops = Vec::with_capacity(v.tams.len());
    for i in 0..v.tams.len() {
        tops.push(y);
        y += tam_girado(v, i).1 * k + sep;
    }
    (tops, y)
}

fn ancho_total(v: &Visor) -> f32 {
    let k = escala(v);
    (0..v.tams.len()).map(|i| tam_girado(v, i).0 * k).fold(0.0, f32::max) + 2.0 * MARGEN * v.dpi
}

fn pagina_actual(v: &Visor) -> i32 {
    if v.tams.is_empty() {
        return 0;
    }
    let (tops, _) = posiciones_paginas(v);
    let a = area(v);
    let y = v.scroll + (a.bottom - a.top) * 0.35;
    match tops.iter().rposition(|t| *t <= y) {
        Some(i) => i as i32,
        None => 0,
    }
}

fn limitar(v: &mut Visor) {
    let a = area(v);
    let (_, total) = posiciones_paginas(v);
    let max = (total - (a.bottom - a.top)).max(0.0);
    v.scroll_obj = v.scroll_obj.clamp(0.0, max);
    v.scroll = v.scroll.clamp(0.0, max);
    let maxx = (ancho_total(v) - (a.right - a.left)).max(0.0);
    v.scroll_x = v.scroll_x.clamp(0.0, maxx);
}

fn ir_a_pagina(v: &mut Visor, p: i32, suave: bool) {
    if v.tams.is_empty() {
        return;
    }
    let p = p.clamp(0, v.tams.len() as i32 - 1) as usize;
    let (tops, _) = posiciones_paginas(v);
    v.scroll_obj = tops[p] - SEPARACION * v.dpi;
    if !suave {
        v.scroll = v.scroll_obj;
    }
    limitar(v);
    animar(v.hwnd);
}

/// Cambia el zoom manteniendo a la vista el mismo punto del documento.
fn cambiar_zoom(v: &mut Visor, nuevo: f32, ajuste: Ajuste) {
    if v.tams.is_empty() {
        return;
    }
    let p = pagina_actual(v) as usize;
    let (tops, _) = posiciones_paginas(v);
    let alto = tam_girado(v, p).1 * escala(v);
    let fr = ((v.scroll - tops[p]) / alto.max(1.0)).clamp(-0.5, 1.5);
    v.ajuste = ajuste;
    v.zoom = nuevo.clamp(ZOOM_MIN, ZOOM_MAX);
    reajustar(v);
    let (tops, _) = posiciones_paginas(v);
    let alto = tam_girado(v, p).1 * escala(v);
    v.scroll = tops[p] + fr * alto;
    v.scroll_obj = v.scroll;
    v.gen += 1;
    v.pedidas.clear();
    limitar(v);
}

fn animar(h: HWND) {
    unsafe {
        SetTimer(h, TIMER_ANIM, 8, None);
    }
}

// ---------------------------------------------------------------------------------------------
// Respuestas del motor
// ---------------------------------------------------------------------------------------------

fn recibir() {
    let lista = motor::recibir();
    let mut reabrir: Option<PathBuf> = None;
    con(|v| {
        for r in lista {
            match r {
                Respuesta::Abierto { tams, indice, titulo } => {
                    v.estado = Estado::Listo;
                    v.tams = tams;
                    v.titulo = titulo;
                    v.lateral = v.lateral || (v.cfg.pdf.indice && !indice.is_empty() && v.completa.is_none() && tam(v.hwnd).0 > 900.0 * v.dpi);
                    v.indice = indice;
                    reajustar(v);
                    if let Some(p) = v.ir_al_abrir.take() {
                        ir_a_pagina(v, p, false);
                    }
                    if !v.texto_busq.is_empty() {
                        lanzar_busqueda(v);
                    }
                }
                Respuesta::NoAbierto(e) => {
                    v.estado = match e {
                        ErrorAbrir::Clave => {
                            let antes = !v.clave.is_empty();
                            v.foco = Foco::Clave;
                            v.campo = Campo::default();
                            Estado::Error(if antes { crate::i18n::tr("Contraseña incorrecta. Prueba de nuevo.").into() } else { crate::i18n::tr("Este PDF tiene contraseña.").into() })
                        }
                        ErrorAbrir::Danado => Estado::Error(crate::i18n::tr("No se pudo abrir: el archivo está dañado o no es un PDF.").into()),
                        ErrorAbrir::Archivo(m) => Estado::Error(crate::i18n::fmt("No se pudo leer el archivo: {}", &[&m])),
                        ErrorAbrir::SinMotor => Estado::Error(crate::i18n::tr("Falta el motor de PDF (pdfium.dll) junto a Vantel. Reinstala Vantel para recuperarlo.").into()),
                    };
                }
                Respuesta::Pagina { pag, w, h, gen, datos } => {
                    v.pedidas.remove(&(pag, w));
                    if gen + 4 < v.gen {
                        continue;
                    }
                    if let Some(dc) = v.surface.as_ref().map(|s| s.dc.clone()) {
                        if let Some(bm) = render::bitmap_bgra(&dc, w as u32, h as u32, &datos) {
                            v.cache.insert(pag, (w, bm));
                        }
                    }
                }
                Respuesta::Encontrado { gen, pag, rects } => {
                    if gen == v.busq_gen {
                        let primera = v.resultados.is_empty();
                        for r in rects {
                            v.resultados.push((pag, r));
                        }
                        // La primera coincidencia desde la pagina actual se muestra sola.
                        if primera || v.actual.is_none() {
                            let desde = pagina_actual(v);
                            if pag >= desde && v.actual.is_none() {
                                v.actual = Some(v.resultados.iter().position(|(p, _)| *p == pag).unwrap_or(0));
                                mostrar_resultado(v);
                            }
                        }
                    }
                }
                Respuesta::Hecho { res, copiar, reabrir: r } => {
                    if let Some(s) = copiar {
                        crate::explorador::ops::texto_poner(&s);
                    }
                    match res {
                        Ok(m) => avisar(v, m),
                        Err(e) => avisar(v, format!("⚠ {e}")),
                    }
                    reabrir = r;
                }
                Respuesta::BusquedaFin { gen } => {
                    if gen == v.busq_gen {
                        v.busq_lista = true;
                        if v.actual.is_none() && !v.resultados.is_empty() {
                            v.actual = Some(0);
                            mostrar_resultado(v);
                        }
                    }
                }
            }
        }
    });
    if let Some(r) = reabrir {
        abrir(r, String::new());
    }
    pintar();
}

fn lanzar_busqueda(v: &mut Visor) {
    v.busq_gen += 1;
    v.resultados.clear();
    v.actual = None;
    v.busq_lista = false;
    let _ = v.tx.send(Pedido::Buscar { texto: v.texto_busq.clone(), gen: v.busq_gen });
}

fn mostrar_resultado(v: &mut Visor) {
    let Some(i) = v.actual else { return };
    let Some((p, rs)) = v.resultados.get(i).cloned() else { return };
    let (tops, _) = posiciones_paginas(v);
    let Some(top) = tops.get(p as usize).copied() else { return };
    let (_, ph) = tam_girado(v, p as usize);
    let alto_pag = ph * escala(v);
    let y = rs.first().map(|r| girar_rect(v, *r)[1]).unwrap_or(0.0) * alto_pag;
    let a = area(v);
    let vista = a.bottom - a.top;
    let objetivo = top + y;
    if objetivo < v.scroll_obj + vista * 0.1 || objetivo > v.scroll_obj + vista * 0.85 {
        v.scroll_obj = objetivo - vista * 0.35;
    }
    limitar(v);
    animar(v.hwnd);
}

fn siguiente_resultado(adelante: bool) {
    con(|v| {
        let n = v.resultados.len();
        if n == 0 {
            return;
        }
        v.actual = Some(match v.actual {
            Some(i) if adelante => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        });
        mostrar_resultado(v);
    });
    pintar();
}

/// Rectangulo normalizado de la pagina sin girar -> en la pagina girada.
fn girar_rect(v: &Visor, r: [f32; 4]) -> [f32; 4] {
    let [l, t, rr, b] = r;
    let (l, t, rr, b) = (l.min(rr), t.min(b), l.max(rr), t.max(b));
    match v.giro {
        1 => [1.0 - b, l, 1.0 - t, rr],
        2 => [1.0 - rr, 1.0 - b, 1.0 - l, 1.0 - t],
        3 => [t, 1.0 - rr, b, 1.0 - l],
        _ => [l, t, rr, b],
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

struct Col {
    tinta: D2D1_COLOR_F,
    fondo: D2D1_COLOR_F,
    barra: D2D1_COLOR_F,
    acento: D2D1_COLOR_F,
    peligro: D2D1_COLOR_F,
}

fn colores(v: &Visor) -> Col {
    let tm = crate::tema::por_id(&v.cfg.barra.estilo);
    if tm.claro {
        Col { tinta: rgba(0.09, 0.10, 0.11, 1.0), fondo: rgba(0.90, 0.91, 0.92, 0.85), barra: rgba(0.985, 0.985, 0.99, 0.92), acento: tm.acento, peligro: rgba(0.78, 0.16, 0.12, 1.0) }
    } else {
        Col { tinta: rgba(0.95, 0.96, 0.97, 1.0), fondo: rgba(0.07, 0.075, 0.08, 0.80), barra: rgba(0.115, 0.125, 0.13, 0.94), acento: tm.acento, peligro: rgba(1.0, 0.45, 0.38, 1.0) }
    }
}

fn con_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

fn caja(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = render::pincel(dc, &col) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b);
        }
    }
}

fn pintar() {
    V.with(|m| {
        let Ok(mut g) = m.try_borrow_mut() else { return };
        let Some(v) = g.as_mut() else { return };
        dibujar(v);
    });
}

fn dibujar(v: &mut Visor) {
    let (wf, hf) = tam(v.hwnd);
    if v.surface.is_none() {
        v.surface = Surface::new(&v.gpu, v.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = v.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = v.dpi;
    let px = |x: f32| x * d;
    let c = colores(v);
    let t = |a: f32| con_a(c.tinta, a);
    // Desplazamiento suave.
    let mut sigue = false;
    let falta = v.scroll_obj - v.scroll;
    if falta.abs() > 0.5 {
        v.scroll += falta * 0.3;
        sigue = true;
    } else {
        v.scroll = v.scroll_obj;
    }
    let fuente = if v.cfg.barra.fuente.trim().is_empty() { "Segoe UI Variable Text".to_string() } else { v.cfg.barra.fuente.clone() };
    let f_txt = render::text_format(&v.gpu.dwrite, &fuente, px(13.0), false).ok();
    let f_peq = render::text_format(&v.gpu.dwrite, &fuente, px(12.0), false).ok();
    let f_tit = render::text_format(&v.gpu.dwrite, &fuente, px(13.0), true).ok();
    let f_grande = render::text_format(&v.gpu.dwrite, &fuente, px(16.0), false).ok();
    let f_sim = render::text_format(&v.gpu.dwrite, SIMBOLOS, px(14.0), false).ok();
    let f_sim_p = render::text_format(&v.gpu.dwrite, SIMBOLOS, px(10.0), false).ok();
    let sim = |dc: &ID2D1DeviceContext, f: &Option<IDWriteTextFormat>, ch: char, r: D2D_RECT_F, col: D2D1_COLOR_F| {
        if let Some(f) = f.as_ref() {
            render::draw_text(dc, f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    };
    let mut zonas: Vec<(Zona, D2D_RECT_F)> = Vec::new();
    let a = area(v);
    let mut faltan: Vec<(i32, i32, i32)> = Vec::new();
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        caja(&dc, a, 0.0, if v.completa.is_some() { rgba(0.0, 0.0, 0.0, 1.0) } else { c.fondo });

        // ---- Paginas visibles ----
        dc.PushAxisAlignedClip(&a, D2D1_ANTIALIAS_MODE_ALIASED);
        zonas.push((Zona::Doc, a));
        match &v.estado {
            Estado::Listo => {
                let k = escala(v);
                let (tops, _) = posiciones_paginas(v);
                let aw = a.right - a.left;
                let total_w = ancho_total(v);
                for i in 0..v.tams.len() {
                    let (pw, ph) = tam_girado(v, i);
                    let (w, h) = (pw * k, ph * k);
                    let y = a.top + tops[i] - v.scroll;
                    if y > a.bottom || y + h < a.top {
                        continue;
                    }
                    let x = if total_w <= aw { a.left + (aw - w) / 2.0 } else { a.left + MARGEN * d + (total_w - 2.0 * MARGEN * d - w) / 2.0 - v.scroll_x };
                    let r = rect(x.round(), y.round(), (x + w).round(), (y + h).round());
                    // Sombra suave y papel.
                    caja(&dc, rect(r.left - px(1.0), r.top - px(1.0), r.right + px(1.0), r.bottom + px(2.0)), px(2.0), rgba(0.0, 0.0, 0.0, 0.25));
                    caja(&dc, r, 0.0, if v.oscuro { rgba(0.09, 0.094, 0.106, 1.0) } else { rgba(1.0, 1.0, 1.0, 1.0) });
                    let wpx = (r.right - r.left) as i32;
                    let hpx = (r.bottom - r.top) as i32;
                    match v.cache.get(&(i as i32)) {
                        Some((cw, bm)) => {
                            dc.DrawBitmap(bm, Some(&r), 1.0, if *cw == wpx { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC }, None, None);
                            if *cw != wpx {
                                faltan.push((i as i32, wpx, hpx));
                            }
                        }
                        None => faltan.push((i as i32, wpx, hpx)),
                    }
                    // Coincidencias de la busqueda en esta pagina.
                    for (j, (p, rs)) in v.resultados.iter().enumerate() {
                        if *p != i as i32 {
                            continue;
                        }
                        let actual = v.actual == Some(j);
                        for q in rs {
                            let [l, tt, rr, b] = girar_rect(v, *q);
                            let hr = rect(r.left + l * w - px(1.0), r.top + tt * h - px(1.0), r.left + rr * w + px(1.0), r.top + b * h + px(1.0));
                            caja(&dc, hr, px(2.0), if actual { rgba(1.0, 0.55, 0.0, 0.45) } else { rgba(1.0, 0.85, 0.0, 0.35) });
                        }
                    }
                }
            }
            Estado::Cargando => {
                if let Some(f) = f_grande.as_ref() {
                    render::draw_text(&dc, f, crate::i18n::tr("Abriendo…"), a, t(0.55), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            Estado::Vacio => {
                if let Some(f) = f_grande.as_ref() {
                    render::draw_text(&dc, f, crate::i18n::tr("Arrastra un PDF aquí o ábrelo con Ctrl+O."), a, t(0.55), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            Estado::Error(m) => {
                let cy = (a.top + a.bottom) / 2.0;
                if let Some(f) = f_grande.as_ref() {
                    render::draw_text(&dc, f, m, rect(a.left, cy - px(60.0), a.right, cy - px(20.0)), if v.foco == Foco::Clave { t(0.8) } else { c.peligro }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                if v.foco == Foco::Clave {
                    let cx = (a.left + a.right) / 2.0;
                    let rc = rect(cx - px(160.0), cy - px(10.0), cx + px(160.0), cy + px(26.0));
                    caja(&dc, rc, px(6.0), t(0.10));
                    // La contrasena se ve con puntos.
                    let puntos: String = v.campo.texto.chars().map(|_| '•').collect();
                    let real = std::mem::replace(&mut v.campo.texto, puntos.clone());
                    let cursor = v.campo.cursor;
                    v.campo.cursor = cursor.min(puntos.chars().count());
                    campo(&dc, v, &f_txt, rc, c.tinta, c.acento);
                    v.campo.texto = real;
                    v.campo.cursor = cursor;
                    if let Some(f) = f_peq.as_ref() {
                        render::draw_text(&dc, f, crate::i18n::tr("Escribe la contraseña y pulsa Enter"), rect(a.left, rc.bottom + px(8.0), a.right, rc.bottom + px(30.0)), t(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }
        }
        // Barra de desplazamiento fina.
        if matches!(v.estado, Estado::Listo) {
            let (_, total) = posiciones_paginas(v);
            let alto = a.bottom - a.top;
            if total > alto {
                let h = (alto * alto / total).max(px(30.0));
                let y = a.top + (v.scroll / (total - alto)) * (alto - h);
                caja(&dc, rect(a.right - px(7.0), y, a.right - px(3.0), y + h), px(2.0), t(0.3));
            }
        }
        dc.PopAxisAlignedClip();

        // ---- Indice lateral ----
        if v.lateral && v.completa.is_none() {
            let rl = rect(0.0, px(ARRIBA), px(LATERAL), hf);
            caja(&dc, rl, 0.0, c.barra);
            caja(&dc, rect(rl.right - px(1.0), rl.top, rl.right, rl.bottom), 0.0, t(0.08));
            if let Some(f) = f_tit.as_ref() {
                render::draw_text(&dc, f, crate::i18n::tr("Índice"), rect(px(16.0), rl.top + px(8.0), rl.right, rl.top + px(34.0)), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let cuerpo = rect(0.0, rl.top + px(40.0), rl.right - px(1.0), hf);
            dc.PushAxisAlignedClip(&cuerpo, D2D1_ANTIALIAS_MODE_ALIASED);
            if v.indice.is_empty() {
                if let Some(f) = f_peq.as_ref() {
                    render::draw_text(&dc, f, crate::i18n::tr("Este documento no tiene índice."), rect(px(16.0), cuerpo.top, cuerpo.right - px(10.0), cuerpo.top + px(24.0)), t(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            let actual = pagina_actual(v);
            // El marcador vigente es el ultimo que apunta a la pagina actual o antes.
            let vigente = v.indice.iter().rposition(|(_, _, p)| *p >= 0 && *p <= actual);
            let fila = px(30.0);
            for (k, (nivel, titulo, pag)) in v.indice.iter().enumerate() {
                let y = cuerpo.top + k as f32 * fila - v.indice_scroll;
                if y + fila < cuerpo.top {
                    continue;
                }
                if y > cuerpo.bottom {
                    break;
                }
                let r = rect(px(8.0), y, cuerpo.right - px(8.0), y + fila - px(2.0));
                if vigente == Some(k) {
                    caja(&dc, r, px(5.0), con_a(c.acento, 0.22));
                } else if v.hover == Some(Zona::Indice(k)) {
                    caja(&dc, r, px(5.0), t(0.07));
                }
                let sangria = px(10.0) + *nivel as f32 * px(14.0);
                if let Some(f) = f_peq.as_ref() {
                    render::draw_text(&dc, f, titulo, rect(r.left + sangria, r.top, r.right - px(40.0), r.bottom), t(if *nivel == 0 { 0.92 } else { 0.75 }), DWRITE_TEXT_ALIGNMENT_LEADING);
                    if *pag >= 0 {
                        render::draw_text(&dc, f, &(pag + 1).to_string(), rect(r.right - px(40.0), r.top, r.right - px(6.0), r.bottom), t(0.4), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    }
                }
                zonas.push((Zona::Indice(k), r));
            }
            dc.PopAxisAlignedClip();
        }

        // ---- Fila de menus ----
        if v.completa.is_none() {
            let rm = rect(0.0, px(BARRA), wf, px(ARRIBA));
            caja(&dc, rm, 0.0, D2D1_COLOR_F { a: 1.0, ..c.barra });
            caja(&dc, rect(0.0, rm.bottom - px(1.0), wf, rm.bottom), 0.0, t(0.08));
            let mut x = px(8.0);
            for (k, n) in ["Archivo", "Editar", "Ver", "Páginas"].iter().enumerate() {
                let s = crate::i18n::tr(n);
                let w = f_txt.as_ref().map(|f| render::medir(&v.gpu.dwrite, f, s)).unwrap_or(50.0) + px(20.0);
                let r = rect(x, rm.top + px(4.0), x + w, rm.bottom - px(5.0));
                if v.hover == Some(Zona::MenuBarra(k as u8)) {
                    caja(&dc, r, px(6.0), t(0.08));
                }
                if let Some(f) = f_txt.as_ref() {
                    render::draw_text(&dc, f, s, r, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push((Zona::MenuBarra(k as u8), r));
                x = r.right + px(2.0);
            }
        }

        // ---- Barra de herramientas ----
        if v.completa.is_none() {
            let rb = rect(0.0, 0.0, wf, px(BARRA));
            caja(&dc, rb, 0.0, D2D1_COLOR_F { a: 1.0, ..c.barra });
            caja(&dc, rect(0.0, rb.bottom - px(1.0), wf, rb.bottom), 0.0, t(0.08));
            let hover = v.hover.clone();
            let boton = |dc: &ID2D1DeviceContext, zonas: &mut Vec<(Zona, D2D_RECT_F)>, z: Zona, ch: char, x: f32, activo: bool, on: bool| -> f32 {
                let r = rect(x, px(8.0), x + px(36.0), px(BARRA) - px(8.0));
                if on {
                    caja(dc, r, px(6.0), con_a(c.acento, 0.25));
                } else if activo && hover.as_ref() == Some(&z) {
                    caja(dc, r, px(6.0), t(0.08));
                }
                sim(dc, &f_sim, ch, r, t(if activo { 0.85 } else { 0.3 }));
                zonas.push((z, r));
                x + px(38.0)
            };
            let listo = matches!(v.estado, Estado::Listo);
            let mut x = px(8.0);
            x = boton(&dc, &mut zonas, Zona::Menu, g::MENU, x, true, v.lateral);
            x = boton(&dc, &mut zonas, Zona::Abrir, g::ABRIR, x, true, false);
            x = boton(&dc, &mut zonas, Zona::Comandos, '\u{E897}', x, true, false);
            // Nombre del documento (titulo si lo trae, si no el archivo).
            let nombre = if !v.titulo.is_empty() { v.titulo.clone() } else { v.ruta.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Vantel PDF".into()) };
            let centro_ancho = px(420.0);
            let cx0 = ((wf - centro_ancho) / 2.0).max(x + px(140.0));
            if let Some(f) = f_tit.as_ref() {
                render::draw_text(&dc, f, &nombre, rect(x + px(8.0), 0.0, cx0 - px(12.0), px(BARRA)), t(0.85), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            // Centro: pagina, zoom y vista.
            let mut x = cx0;
            let rp = rect(x, px(9.0), x + px(92.0), px(BARRA) - px(9.0));
            caja(&dc, rp, px(6.0), t(if v.foco == Foco::IrA { 0.12 } else { 0.06 }));
            if v.foco == Foco::IrA {
                campo(&dc, v, &f_txt, rect(rp.left + px(2.0), rp.top, rp.right - px(2.0), rp.bottom), c.tinta, c.acento);
            } else if let Some(f) = f_txt.as_ref() {
                let s = if listo { format!("{} / {}", pagina_actual(v) + 1, v.tams.len()) } else { "– / –".into() };
                render::draw_text(&dc, f, &s, rp, t(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            zonas.push((Zona::IrA, rp));
            x = rp.right + px(10.0);
            x = boton(&dc, &mut zonas, Zona::Menos, g::MENOS, x, listo, false);
            let rz = rect(x, px(9.0), x + px(58.0), px(BARRA) - px(9.0));
            if hover == Some(Zona::Porcentaje) {
                caja(&dc, rz, px(6.0), t(0.08));
            }
            if let Some(f) = f_txt.as_ref() {
                render::draw_text(&dc, f, &format!("{} %", (v.zoom * 100.0).round()), rz, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            zonas.push((Zona::Porcentaje, rz));
            x = rz.right + px(2.0);
            x = boton(&dc, &mut zonas, Zona::Mas, g::MAS, x, listo, false);
            x = boton(&dc, &mut zonas, Zona::Ancho, g::ANCHO, x + px(6.0), listo, v.ajuste == Ajuste::Ancho);
            x = boton(&dc, &mut zonas, Zona::Pagina, g::PAGINA, x, listo, v.ajuste == Ajuste::Pagina);
            let _ = boton(&dc, &mut zonas, Zona::Girar, g::GIRAR, x, listo, false);
            // Derecha: botones de ventana, busqueda, oscuro y pantalla completa.
            let bw = px(BOTON_VENTANA);
            let max = IsZoomed(v.hwnd).as_bool();
            for (k, (z, ch)) in [(Zona::Cerrar, g::CERRAR), (Zona::Max, if max { g::RESTAURAR } else { g::MAX }), (Zona::Min, g::MIN)].iter().enumerate() {
                let r = rect(wf - bw * (k as f32 + 1.0), 0.0, wf - bw * k as f32, px(BARRA) - px(8.0));
                if hover.as_ref() == Some(z) {
                    caja(&dc, r, 0.0, if *z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, 1.0) } else { t(0.08) });
                }
                sim(&dc, &f_sim_p, *ch, r, if *z == Zona::Cerrar && hover.as_ref() == Some(z) { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.85) });
                zonas.push((z.clone(), r));
            }
            let fin = wf - bw * 3.0 - px(10.0);
            let ancho_b = px(250.0).min((fin - x - px(140.0)).max(px(140.0)));
            let rs = rect(fin - ancho_b, px(9.0), fin, px(BARRA) - px(9.0));
            caja(&dc, rs, px(6.0), t(if v.foco == Foco::Buscar { 0.12 } else { 0.06 }));
            sim(&dc, &f_sim_p, g::BUSCAR, rect(rs.left + px(4.0), rs.top, rs.left + px(28.0), rs.bottom), t(0.55));
            // Contador y flechas de resultados.
            let hay = !v.texto_busq.is_empty();
            let ancho_res = if hay { px(110.0) } else { 0.0 };
            let rt = rect(rs.left + px(28.0), rs.top, rs.right - ancho_res - px(4.0), rs.bottom);
            if v.foco == Foco::Buscar {
                campo(&dc, v, &f_txt, rt, c.tinta, c.acento);
            } else if let Some(f) = f_txt.as_ref() {
                let (s, a_) = if hay { (v.texto_busq.clone(), 0.9) } else { (crate::i18n::tr("Buscar en el documento").to_string(), 0.45) };
                render::draw_text(&dc, f, &s, rt, t(a_), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            zonas.push((Zona::Buscar, rs));
            if hay {
                let n = v.resultados.len();
                let s = if n == 0 { if v.busq_lista { crate::i18n::tr("Sin resultados").to_string() } else { "…".into() } } else { format!("{} / {}{}", v.actual.map(|i| i + 1).unwrap_or(0), n, if v.busq_lista { "" } else { "+" }) };
                if let Some(f) = f_peq.as_ref() {
                    render::draw_text(&dc, f, &s, rect(rs.right - ancho_res - px(4.0), rs.top, rs.right - px(52.0), rs.bottom), if n == 0 && v.busq_lista { c.peligro } else { t(0.6) }, DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
                for (k, (z, ch)) in [(Zona::Anterior, g::ARRIBA), (Zona::Siguiente, g::ABAJO)].iter().enumerate() {
                    let r = rect(rs.right - px(50.0) + k as f32 * px(24.0), rs.top + px(3.0), rs.right - px(28.0) + k as f32 * px(24.0), rs.bottom - px(3.0));
                    if hover.as_ref() == Some(z) {
                        caja(&dc, r, px(4.0), t(0.10));
                    }
                    sim(&dc, &f_sim_p, *ch, r, t(0.75));
                    zonas.insert(0, (z.clone(), r));
                }
            }
            let mut xr = rs.left - px(4.0);
            for (z, ch, on) in [(Zona::Completa, g::COMPLETA, false), (Zona::Oscuro, g::LUNA, v.oscuro)] {
                xr -= px(38.0);
                let _ = boton(&dc, &mut zonas, z, ch, xr, listo, on);
            }
        }
        // Aviso pasajero (abajo al centro).
        if let Some((m, cuando)) = &v.aviso {
            if cuando.elapsed().as_secs() < 3 {
                if let Some(f) = f_txt.as_ref() {
                    let w = render::medir(&v.gpu.dwrite, f, m) + px(32.0);
                    let cx = (a.left + a.right) / 2.0;
                    let r = rect(cx - w / 2.0, a.bottom - px(64.0), cx + w / 2.0, a.bottom - px(28.0));
                    caja(&dc, r, px(18.0), rgba(0.0, 0.0, 0.0, 0.75));
                    render::draw_text(&dc, f, m, r, rgba(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                sigue = true;
            }
        }
        // Globo con el nombre del boton bajo el mouse.
        let gz = v.hover.clone().filter(|z| texto_globo(z).is_some());
        if v.globo.listo(v.hwnd, gz.as_ref().map(|z| format!("{z:?}"))) {
            if let (Some(z), Some(f)) = (gz, f_peq.as_ref()) {
                if let (Some(r), Some(s)) = (zonas.iter().find(|(x, _)| *x == z).map(|x| x.1), texto_globo(&z)) {
                    let claro = crate::tema::por_id(&v.cfg.barra.estilo).claro;
                    crate::globo::dibujar(&dc, &v.gpu.dwrite, f, crate::i18n::tr(s), r, wf, hf, d, claro);
                }
            }
        }
        let _ = dc.EndDraw(None, None);
    }
    if let Some(s) = v.surface.as_ref() {
        let _ = s.present();
    }
    v.zonas = zonas;
    // Pide al motor lo que falta: primero la pagina actual, despues las vecinas.
    if !faltan.is_empty() {
        let actual = pagina_actual(v);
        faltan.sort_by_key(|(p, _, _)| std::cmp::Reverse((p - actual).abs()));
        for (p, w, h) in faltan {
            if v.pedidas.insert((p, w)) {
                let _ = v.tx.send(Pedido::Dibujar { pag: p, w, h, giro: v.giro, oscuro: v.oscuro, gen: v.gen });
            }
        }
    }
    // Libera las paginas lejanas (memoria acotada aunque el PDF tenga miles).
    if v.cache.len() > 24 {
        let actual = pagina_actual(v);
        v.cache.retain(|p, _| (p - actual).abs() <= 8);
    }
    if sigue {
        animar(v.hwnd);
    }
}

fn campo(dc: &ID2D1DeviceContext, v: &Visor, f: &Option<IDWriteTextFormat>, r: D2D_RECT_F, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    let Some(f) = f.as_ref() else { return };
    let px = |x: f32| x * v.dpi;
    let x0 = r.left + px(6.0);
    let medir = |s: &str| render::medir(&v.gpu.dwrite, f, s);
    let ancho = r.right - r.left - px(12.0);
    let xc = medir(&v.campo.antes_cursor());
    let corr = (xc - ancho).max(0.0);
    unsafe {
        dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some((a, b)) = v.campo.seleccion() {
            let (xa, xb) = (medir(&v.campo.hasta(a)), medir(&v.campo.hasta(b)));
            caja(dc, rect(x0 + xa - corr, r.top + px(6.0), x0 + xb - corr, r.bottom - px(6.0)), 0.0, con_a(acento, 0.35));
        }
        render::draw_text(dc, f, &v.campo.texto, rect(x0 - corr, r.top, r.right + corr + px(400.0), r.bottom), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        if v.cursor_vis {
            if let Ok(br) = render::pincel(dc, &tinta) {
                let x = x0 + xc - corr;
                dc.DrawLine(D2D_POINT_2F { x, y: r.top + px(7.0) }, D2D_POINT_2F { x, y: r.bottom - px(7.0) }, &br, px(1.2), None);
            }
        }
        dc.PopAxisAlignedClip();
    }
}

// ---------------------------------------------------------------------------------------------
// Acciones
// ---------------------------------------------------------------------------------------------

fn avisar(v: &mut Visor, m: String) {
    v.aviso = Some((m, Instant::now()));
}

fn zoom_paso(mas: bool) {
    con(|v| {
        // Pasos como en Sumatra: 10 %, 25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400, 800.
        let pasos = [0.1, 0.25, 0.333, 0.5, 0.667, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
        let z = v.zoom;
        let n = if mas { pasos.iter().copied().find(|p| *p > z * 1.01).unwrap_or(ZOOM_MAX) } else { pasos.iter().rev().copied().find(|p| *p < z * 0.99).unwrap_or(ZOOM_MIN) };
        cambiar_zoom(v, n, Ajuste::Libre);
        avisar(v, format!("{} %", (v.zoom * 100.0).round()));
    });
    pintar();
}

fn poner_ajuste(a: Ajuste) {
    con(|v| {
        let z = v.zoom;
        cambiar_zoom(v, z, a);
    });
    pintar();
}

fn girar(paso: i32) {
    con(|v| {
        let p = pagina_actual(v);
        v.giro = (v.giro + paso).rem_euclid(4);
        v.cache.clear();
        v.pedidas.clear();
        v.gen += 1;
        reajustar(v);
        ir_a_pagina(v, p, false);
    });
    pintar();
}

fn alternar_oscuro() {
    con(|v| {
        v.oscuro = !v.oscuro;
        v.cache.clear();
        v.pedidas.clear();
        v.gen += 1;
    });
    pintar();
}

fn alternar_completa() {
    con(|v| unsafe {
        let h = v.hwnd;
        let p = pagina_actual(v);
        if let Some((wp, estilo)) = v.completa.take() {
            SetWindowLongW(h, GWL_STYLE, estilo);
            let _ = SetWindowPlacement(h, &wp);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
            v.ajuste = Ajuste::Ancho;
        } else {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(h, &mut wp);
            let estilo = GetWindowLongW(h, GWL_STYLE);
            v.completa = Some((wp, estilo));
            SetWindowLongW(h, GWL_STYLE, (estilo as u32 & !WS_OVERLAPPEDWINDOW.0 | WS_POPUP.0) as i32);
            let hm = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(hm, &mut mi);
            let m = mi.rcMonitor;
            let _ = SetWindowPos(h, HWND_TOP, m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_FRAMECHANGED);
            v.ajuste = Ajuste::Pagina;
        }
        reajustar(v);
        v.gen += 1;
        ir_a_pagina(v, p, false);
    });
    pintar();
}

/// Avanza o retrocede una pagina (en pantalla completa, de pagina en pagina exacta).
fn pagina_paso(paso: i32) {
    con(|v| {
        let p = pagina_actual(v) + paso;
        ir_a_pagina(v, p, true);
    });
    pintar();
}

fn desplazar(dy: f32) {
    con(|v| {
        v.scroll_obj += dy;
        limitar(v);
        animar(v.hwnd);
    });
}

fn editar(f: Foco) {
    con(|v| {
        v.campo = match f {
            Foco::Buscar => Campo::con(&v.texto_busq),
            Foco::IrA => Campo::con(&(pagina_actual(v) + 1).to_string()),
            _ => Campo::default(),
        };
        v.foco = f;
        v.cursor_vis = true;
    });
    pintar();
}

fn aceptar_campo(atras: bool) {
    let f = con(|v| v.foco.clone()).unwrap_or(Foco::Doc);
    match f {
        Foco::Buscar => {
            let nuevo = con(|v| {
                let t = v.campo.texto.clone();
                if t == v.texto_busq && !t.is_empty() {
                    false
                } else {
                    v.texto_busq = t;
                    lanzar_busqueda(v);
                    true
                }
            })
            .unwrap_or(false);
            if !nuevo {
                siguiente_resultado(!atras);
            }
            pintar();
        }
        Foco::IrA => {
            con(|v| {
                if let Ok(n) = v.campo.texto.trim().parse::<i32>() {
                    ir_a_pagina(v, n - 1, false);
                }
                v.foco = Foco::Doc;
            });
            pintar();
        }
        Foco::Clave => {
            let r = con(|v| (v.ruta.clone(), v.campo.texto.clone())).unwrap_or((None, String::new()));
            con(|v| v.foco = Foco::Doc);
            if let (Some(ruta), clave) = r {
                abrir(ruta, clave);
            }
        }
        Foco::Doc => {}
    }
}

/// Nombre (y atajo) de cada boton, para el globo de ayuda.
fn texto_globo(z: &Zona) -> Option<&'static str> {
    Some(match z {
        Zona::Menu => "Índice (Ctrl+B)",
        Zona::Abrir => "Abrir un PDF (Ctrl+O)",
        Zona::Comandos => "Comandos y atajos",
        Zona::IrA => "Ir a la página (Ctrl+G)",
        Zona::Menos => "Alejar (Ctrl+-)",
        Zona::Mas => "Acercar (Ctrl++)",
        Zona::Porcentaje => "Zoom (clic para escribirlo)",
        Zona::Ancho => "Ajustar al ancho (Ctrl+2)",
        Zona::Pagina => "Ajustar a la página (Ctrl+1)",
        Zona::Girar => "Girar la vista (Ctrl+Shift++)",
        Zona::Oscuro => "Modo oscuro (Ctrl+D)",
        Zona::Completa => "Pantalla completa (F11)",
        Zona::Buscar => "Buscar en el documento (Ctrl+F)",
        Zona::Anterior => "Resultado anterior (Shift+F3)",
        Zona::Siguiente => "Resultado siguiente (F3)",
        Zona::Min => "Minimizar",
        Zona::Max => "Maximizar",
        Zona::Cerrar => "Cerrar",
        _ => return None,
    })
}

fn zona_en(x: f32, y: f32) -> Option<Zona> {
    con(|v| {
        let dentro = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        v.zonas.iter().find(|(z, r)| *z != Zona::Doc && dentro(r)).or_else(|| v.zonas.iter().find(|(z, r)| *z == Zona::Doc && dentro(r))).map(|(z, _)| z.clone())
    })
    .flatten()
}

fn clic(z: Zona) {
    let foco = con(|v| v.foco.clone()).unwrap_or(Foco::Doc);
    if foco != Foco::Doc && foco != Foco::Clave && !matches!((&foco, &z), (Foco::Buscar, Zona::Buscar) | (Foco::IrA, Zona::IrA)) {
        con(|v| v.foco = Foco::Doc);
    }
    match z {
        Zona::MenuBarra(k) => {
            let r = con(|v| v.zonas.iter().find(|(zz, _)| *zz == Zona::MenuBarra(k)).map(|(_, r)| (*r, v.hwnd))).flatten();
            if let Some((r, h)) = r {
                let mut pt = POINT { x: r.left as i32, y: r.bottom as i32 };
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ClientToScreen(h, &mut pt);
                }
                menu_barra(h, k, pt);
            }
            return;
        }
        Zona::Menu => {
            con(|v| {
                v.lateral = !v.lateral;
                reajustar(v);
                v.gen += 1;
                limitar(v);
            });
        }
        Zona::Abrir => elegir_archivo(),
        Zona::Comandos => menu_en_cursor(),
        Zona::IrA => {
            if foco != Foco::IrA {
                editar(Foco::IrA);
            }
        }
        Zona::Menos => zoom_paso(false),
        Zona::Mas => zoom_paso(true),
        Zona::Porcentaje => {
            con(|v| cambiar_zoom(v, 1.0, Ajuste::Libre));
        }
        Zona::Ancho => poner_ajuste(Ajuste::Ancho),
        Zona::Pagina => poner_ajuste(Ajuste::Pagina),
        Zona::Girar => girar(1),
        Zona::Oscuro => alternar_oscuro(),
        Zona::Completa => alternar_completa(),
        Zona::Buscar => {
            if foco != Foco::Buscar {
                editar(Foco::Buscar);
            }
        }
        Zona::Anterior => siguiente_resultado(false),
        Zona::Siguiente => siguiente_resultado(true),
        Zona::Min => unsafe {
            if let Some(h) = con(|v| v.hwnd) {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
        },
        Zona::Max => unsafe {
            if let Some(h) = con(|v| v.hwnd) {
                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            }
        },
        Zona::Cerrar => unsafe {
            if let Some(h) = con(|v| v.hwnd) {
                let _ = DestroyWindow(h);
            }
        },
        Zona::Indice(k) => {
            con(|v| {
                if let Some(p) = v.indice.get(k).map(|x| x.2).filter(|p| *p >= 0) {
                    ir_a_pagina(v, p, true);
                }
            });
        }
        Zona::Doc => {}
    }
    pintar();
}

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn tecla_abajo(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            let completa = con(|v| v.completa.is_some()).unwrap_or(false);
            if IsZoomed(hwnd).as_bool() && !completa {
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let dpi = GetDpiForWindow(hwnd);
                let b = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                p.rgrc[0].left += b;
                p.rgrc[0].right -= b;
                p.rgrc[0].top += b;
                p.rgrc[0].bottom -= b;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let (w, h) = tam(hwnd);
            let (d, completa) = con(|v| (v.dpi, v.completa.is_some())).unwrap_or((1.0, false));
            if completa {
                return LRESULT(HTCLIENT as isize);
            }
            let (x, y) = (pt.x as f32, pt.y as f32);
            if !IsZoomed(hwnd).as_bool() {
                let b = 6.0 * d;
                let ht = match (x < b, x >= w - b, y < b, y >= h - b) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTNOWHERE,
                };
                if ht != HTNOWHERE {
                    return LRESULT(ht as isize);
                }
            }
            if y < BARRA * d {
                return match zona_en(x, y) {
                    Some(Zona::Max) => LRESULT(HTMAXBUTTON as isize),
                    Some(_) => LRESULT(HTCLIENT as isize),
                    None => LRESULT(HTCAPTION as isize),
                };
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            let nuevo = if wp.0 as u32 == HTMAXBUTTON { Some(Zona::Max) } else { None };
            if con(|v| std::mem::replace(&mut v.hover, nuevo.clone()) != nuevo).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => LRESULT(0),
        WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            LRESULT(0)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            if con(|v| v.hover.take().is_some()).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SIZE => {
            con(|v| {
                let antes = v.zoom;
                reajustar(v);
                if (v.zoom - antes).abs() > 0.001 {
                    v.gen += 1;
                }
                limitar(v);
            });
            pintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|v| {
                v.dpi = (wp.0 & 0xFFFF) as f32 / 96.0;
                v.gen += 1;
            });
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: 560, y: 400 };
            LRESULT(0)
        }
        WM_PDF => {
            recibir();
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hd = HDROP(wp.0 as *mut _);
            let n = DragQueryFileW(hd, u32::MAX, None);
            let mut ruta = None;
            for i in 0..n {
                let largo = DragQueryFileW(hd, i, None) as usize;
                let mut b = vec![0u16; largo + 1];
                let l = DragQueryFileW(hd, i, Some(&mut b)) as usize;
                let p = PathBuf::from(String::from_utf16_lossy(&b[..l]));
                if p.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
                    ruta = Some(p);
                    break;
                }
            }
            DragFinish(hd);
            match ruta {
                Some(r) => {
                    crate::explorador::biblioteca::registrar(&r);
                    abrir(r, String::new())
                }
                None => {
                    con(|v| avisar(v, crate::i18n::tr("Eso no es un PDF.").into()));
                    pintar();
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == crate::globo::TIMER => {
            crate::globo::timer(hwnd);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let _ = KillTimer(hwnd, TIMER_ANIM);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            if con(|v| {
                v.cursor_vis = !v.cursor_vis;
                v.foco != Foco::Doc
            })
            .unwrap_or(false)
            {
                pintar();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            // Mano: arrastrar el documento con el boton apretado.
            if let Some((x0, y0, s0, sx0)) = con(|v| v.mano).flatten() {
                con(|v| {
                    v.scroll = s0 - (y - y0);
                    v.scroll_obj = v.scroll;
                    v.scroll_x = sx0 - (x - x0);
                    limitar(v);
                });
                pintar();
                return LRESULT(0);
            }
            let z = match zona_en(x, y) {
                Some(Zona::Doc) => None,
                o => o,
            };
            if con(|v| std::mem::replace(&mut v.hover, z.clone()) != z).unwrap_or(false) {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = punto(lp);
            let _ = SetFocus(hwnd);
            match zona_en(x, y) {
                Some(Zona::Doc) => {
                    if con(|v| v.foco == Foco::Buscar || v.foco == Foco::IrA).unwrap_or(false) {
                        con(|v| v.foco = Foco::Doc);
                        pintar();
                    }
                    con(|v| v.mano = Some((x, y, v.scroll, v.scroll_x)));
                    let _ = SetCapture(hwnd);
                    SetCursor(LoadCursorW(None, IDC_SIZEALL).unwrap_or_default());
                }
                Some(z @ (Zona::Buscar | Zona::IrA)) => clic(z),
                _ => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            if con(|v| v.mano.take().is_some()).unwrap_or(false) {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            if let Some(z) = zona_en(x, y) {
                if !matches!(z, Zona::Doc | Zona::Buscar | Zona::IrA) {
                    clic(z);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // Menu con las acciones mas usadas.
            let (x, y) = punto(lp);
            let mut pt = POINT { x: x as i32, y: y as i32 };
            let _ = ClientToScreen(hwnd, &mut pt);
            menu(hwnd, pt);
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let ctrl = wp.0 & 0x0008 != 0;
            let shift = wp.0 & 0x0004 != 0;
            // La rueda sobre el indice mueve el indice.
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let sobre_indice = con(|v| v.lateral && v.completa.is_none() && (pt.x as f32) < LATERAL * v.dpi && (pt.y as f32) > ARRIBA * v.dpi).unwrap_or(false);
            if ctrl {
                zoom_paso(delta > 0.0);
            } else if sobre_indice {
                con(|v| {
                    let max = (v.indice.len() as f32 * 30.0 * v.dpi - (tam(v.hwnd).1 - (ARRIBA + 40.0) * v.dpi)).max(0.0);
                    v.indice_scroll = (v.indice_scroll - delta * 90.0 * v.dpi).clamp(0.0, max);
                });
                pintar();
            } else if msg == WM_MOUSEHWHEEL || shift {
                con(|v| {
                    v.scroll_x += if msg == WM_MOUSEHWHEEL { delta } else { -delta } * 80.0 * v.dpi;
                    limitar(v);
                });
                pintar();
            } else {
                let paso = con(|v| 110.0 * v.dpi).unwrap_or(110.0);
                desplazar(-delta * paso);
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            if con(|v| v.foco != Foco::Doc).unwrap_or(false) && (c >= 32 || c == 8 || c == 127) {
                con(|v| {
                    v.campo.caracter(c);
                    v.cursor_vis = true;
                });
                pintar();
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => DefWindowProcW(hwnd, msg, wp, lp),
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            let ctrl = tecla_abajo(VK_CONTROL);
            let shift = tecla_abajo(VK_SHIFT);
            let foco = con(|v| v.foco.clone()).unwrap_or(Foco::Doc);
            match vk {
                VK_F if ctrl => {
                    editar(Foco::Buscar);
                    return LRESULT(0);
                }
                VK_G if ctrl => {
                    editar(Foco::IrA);
                    return LRESULT(0);
                }
                VK_O if ctrl => {
                    elegir_archivo();
                    return LRESULT(0);
                }
                VK_S if ctrl => {
                    accion(30);
                    return LRESULT(0);
                }
                VK_P if ctrl => {
                    accion(33);
                    return LRESULT(0);
                }
                VK_W if ctrl => {
                    accion(35);
                    return LRESULT(0);
                }
                VK_F3 => {
                    siguiente_resultado(!shift);
                    return LRESULT(0);
                }
                VK_F11 => {
                    alternar_completa();
                    return LRESULT(0);
                }
                VK_F1 => {
                    menu_en_cursor();
                    return LRESULT(0);
                }
                _ => {}
            }
            if foco != Foco::Doc {
                match vk {
                    VK_ESCAPE if foco != Foco::Clave => {
                        con(|v| v.foco = Foco::Doc);
                        pintar();
                    }
                    VK_RETURN => aceptar_campo(shift),
                    _ => {
                        let (at, _) = con(|v| {
                            v.cursor_vis = true;
                            v.campo.tecla(vk, ctrl, shift, hwnd)
                        })
                        .unwrap_or((false, false));
                        if at {
                            pintar();
                        }
                    }
                }
                return LRESULT(0);
            }
            let (alto_vista, completa) = con(|v| {
                let a = area(v);
                (a.bottom - a.top, v.completa.is_some())
            })
            .unwrap_or((600.0, false));
            match vk {
                VK_DOWN => desplazar(60.0),
                VK_UP => desplazar(-60.0),
                VK_RIGHT if completa => pagina_paso(1),
                VK_LEFT if completa => pagina_paso(-1),
                VK_RIGHT => {
                    con(|v| {
                        v.scroll_x += 60.0;
                        limitar(v);
                    });
                    pintar();
                }
                VK_LEFT => {
                    con(|v| {
                        v.scroll_x -= 60.0;
                        limitar(v);
                    });
                    pintar();
                }
                VK_NEXT if completa => pagina_paso(1),
                VK_PRIOR if completa => pagina_paso(-1),
                VK_NEXT => desplazar(alto_vista * 0.9),
                VK_PRIOR => desplazar(-alto_vista * 0.9),
                VK_SPACE => desplazar(if shift { -alto_vista * 0.9 } else { alto_vista * 0.9 }),
                VK_HOME => {
                    con(|v| ir_a_pagina(v, 0, true));
                }
                VK_END => {
                    con(|v| {
                        let n = v.tams.len() as i32;
                        ir_a_pagina(v, n - 1, true);
                        v.scroll_obj = f32::MAX;
                        limitar(v);
                    });
                }
                VK_OEM_PLUS | VK_ADD if ctrl && shift => girar(1),
                VK_OEM_MINUS | VK_SUBTRACT if ctrl && shift => girar(-1),
                VK_OEM_PLUS | VK_ADD if ctrl => zoom_paso(true),
                VK_OEM_MINUS | VK_SUBTRACT if ctrl => zoom_paso(false),
                VK_0 | VK_NUMPAD0 if ctrl => {
                    con(|v| cambiar_zoom(v, 1.0, Ajuste::Libre));
                    pintar();
                }
                VK_1 if ctrl => poner_ajuste(Ajuste::Pagina),
                VK_2 if ctrl => poner_ajuste(Ajuste::Ancho),
                VK_B if ctrl => clic(Zona::Menu),
                VK_F9 => clic(Zona::Menu),
                VK_D if ctrl => alternar_oscuro(),
                VK_ESCAPE if completa => alternar_completa(),
                VK_W if ctrl => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            guardar_posicion();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Todos los comandos (el mismo menu del clic derecho) junto al puntero: boton «?» y F1.
fn menu_en_cursor() {
    let Some(h) = con(|v| v.hwnd) else { return };
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    menu(h, pt);
}

/// Menus de la fila de arriba.
fn menu_barra(hwnd: HWND, k: u8, pt: POINT) {
    let tr = crate::i18n::tr;
    let (oscuro, lateral, hay) = con(|v| (v.oscuro, v.lateral, matches!(v.estado, Estado::Listo))).unwrap_or((false, false, false));
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, activo: bool, marcado: bool| {
            let mut f = MF_STRING;
            if !activo {
                f |= MF_GRAYED;
            }
            if marcado {
                f |= MF_CHECKED;
            }
            let _ = AppendMenuW(m, f, id, &HSTRING::from(t));
        };
        let sep = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        match k {
            0 => {
                item(1, tr("Abrir…\tCtrl+O"), true, false);
                sep();
                item(30, tr("Guardar una copia…\tCtrl+S"), hay, false);
                item(31, tr("Exportar como texto (.txt)…"), hay, false);
                item(32, tr("Exportar página como imagen (.png)…"), hay, false);
                item(43, tr("Exportar página como PDF…"), hay, false);
                sep();
                item(33, tr("Imprimir…\tCtrl+P"), hay, false);
                sep();
                item(11, tr("Mostrar en la carpeta"), hay, false);
                item(34, tr("Propiedades del archivo"), hay, false);
                sep();
                item(35, tr("Cerrar\tCtrl+W"), true, false);
            }
            1 => {
                item(36, tr("Copiar texto de la página"), hay, false);
                item(12, tr("Copiar ruta del archivo"), hay, false);
                sep();
                item(3, tr("Buscar…\tCtrl+F"), hay, false);
                item(2, tr("Ir a la página…\tCtrl+G"), hay, false);
            }
            2 => {
                item(37, tr("Acercar\tCtrl++"), hay, false);
                item(38, tr("Alejar\tCtrl+-"), hay, false);
                item(6, tr("Tamaño real\tCtrl+0"), hay, false);
                item(4, tr("Ajustar al ancho\tCtrl+2"), hay, false);
                item(5, tr("Ajustar a la página\tCtrl+1"), hay, false);
                sep();
                item(7, tr("Girar la vista\tCtrl+Shift++"), hay, false);
                item(8, tr("Índice\tCtrl+B"), true, lateral);
                item(9, tr("Modo oscuro\tCtrl+D"), true, oscuro);
                item(10, tr("Pantalla completa\tF11"), true, false);
            }
            _ => {
                item(40, tr("Girar esta página y guardar"), hay, false);
                item(41, tr("Girar todas las páginas y guardar"), hay, false);
                item(42, tr("Eliminar esta página…"), hay, false);
                sep();
                item(43, tr("Extraer esta página a un PDF…"), hay, false);
                item(45, tr("Extraer desde esta página hasta el final…"), hay, false);
                item(44, tr("Unir con otro PDF…"), hay, false);
            }
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        accion(r.0);
    }
}

/// Elige donde guardar (con el Explorador de Vantel; si no, el dialogo de Windows).
fn elegir_destino(sufijo: &str, ext: &str) -> Option<PathBuf> {
    let (h, ruta) = con(|v| (v.hwnd, v.ruta.clone())).unwrap_or_default();
    let ruta = ruta?;
    let base = ruta.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "documento".into());
    let nombre = format!("{base}{sufijo}.{ext}");
    match crate::explorador::elegir(h, true, ruta.parent().map(|p| p.to_path_buf()), Some(nombre.clone())) {
        Some(r) => r,
        None => {
            // Sin el Explorador de Vantel: junto al original.
            ruta.parent().map(|p| p.join(nombre))
        }
    }
}

fn operar(op: motor::Op) {
    con(|v| {
        avisar(v, crate::i18n::tr("Trabajando…").into());
        let _ = v.tx.send(Pedido::Operar(op));
    });
    pintar();
}

fn imprimir() {
    use windows::Win32::UI::Controls::Dialogs::*;
    let Some((h, n, pag, nombre)) = con(|v| (v.hwnd, v.tams.len() as u16, pagina_actual(v), v.ruta.as_ref().and_then(|r| r.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default())) else { return };
    if n == 0 {
        return;
    }
    let mut rango = PRINTPAGERANGE { nFromPage: 1, nToPage: n as u32 };
    let mut pd = PRINTDLGEXW {
        lStructSize: std::mem::size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: h,
        Flags: PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE | PD_CURRENTPAGE,
        nPageRanges: 0,
        nMaxPageRanges: 1,
        lpPageRanges: &mut rango,
        nMinPage: 1,
        nMaxPage: n as u32,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    unsafe {
        if PrintDlgExW(&mut pd).is_err() || pd.dwResultAction != PD_RESULT_PRINT || pd.hDC.is_invalid() {
            return;
        }
    }
    let (desde, hasta) = if pd.Flags.0 & PD_CURRENTPAGE.0 != 0 {
        (pag, pag)
    } else if pd.Flags.0 & PD_PAGENUMS.0 != 0 && pd.nPageRanges > 0 {
        (rango.nFromPage as i32 - 1, rango.nToPage as i32 - 1)
    } else {
        (0, n as i32 - 1)
    };
    operar(motor::Op::Imprimir { hdc: pd.hDC.0 as isize, desde, hasta, copias: 1, nombre });
}

fn accion(id: i32) {
    let pag = con(|v| pagina_actual(v)).unwrap_or(0);
    match id {
        30 => {
            let Some(orig) = con(|v| v.ruta.clone()).flatten() else { return };
            if let Some(d) = elegir_destino(" (copia)", "pdf") {
                let r = std::fs::copy(&orig, &d);
                con(|v| avisar(v, if r.is_ok() { crate::i18n::tr("Copia guardada").into() } else { crate::i18n::tr("No se pudo guardar la copia").into() }));
                pintar();
            }
        }
        31 => {
            if let Some(d) = elegir_destino("", "txt") {
                operar(motor::Op::Texto(d));
            }
        }
        32 => {
            if let Some(d) = elegir_destino(&format!(" - página {}", pag + 1), "png") {
                operar(motor::Op::Imagen { pag, destino: d });
            }
        }
        33 => imprimir(),
        34 => {
            if let Some(r) = con(|v| v.ruta.clone()).flatten() {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe.with_file_name("vantel.exe")).arg("--propiedades").arg(r).spawn();
                }
            }
        }
        35 => unsafe {
            if let Some(h) = con(|v| v.hwnd) {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        },
        36 => operar(motor::Op::CopiarTexto(pag)),
        37 => zoom_paso(true),
        38 => zoom_paso(false),
        40 | 41 => {
            if let Some(d) = elegir_destino("", "pdf") {
                operar(motor::Op::Girar { pag: (id == 40).then_some(pag), destino: d });
            }
        }
        42 => {
            let h = con(|v| v.hwnd).unwrap_or_default();
            let si = unsafe { MessageBoxW(h, &HSTRING::from(crate::i18n::fmt("¿Eliminar la página {}? Luego eliges dónde guardar el PDF sin ella.", &[&(pag + 1).to_string()])), w!("Vantel PDF"), MB_OKCANCEL | MB_ICONQUESTION) == IDOK };
            if si {
                if let Some(d) = elegir_destino("", "pdf") {
                    operar(motor::Op::Eliminar { pag, destino: d });
                }
            }
        }
        43 => {
            if let Some(d) = elegir_destino(&format!(" - página {}", pag + 1), "pdf") {
                operar(motor::Op::Extraer { rango: (pag + 1).to_string(), destino: d });
            }
        }
        45 => {
            let n = con(|v| v.tams.len()).unwrap_or(1);
            if let Some(d) = elegir_destino(&format!(" - páginas {}-{}", pag + 1, n), "pdf") {
                operar(motor::Op::Extraer { rango: format!("{}-{}", pag + 1, n), destino: d });
            }
        }
        44 => {
            let (h, ruta) = con(|v| (v.hwnd, v.ruta.clone())).unwrap_or_default();
            let otro = match crate::explorador::elegir(h, false, ruta.as_ref().and_then(|r| r.parent().map(|p| p.to_path_buf())), None) {
                Some(r) => r,
                None => None,
            };
            if let Some(otro) = otro {
                if let Some(d) = elegir_destino(" (unido)", "pdf") {
                    operar(motor::Op::Unir { otro, destino: d });
                }
            }
        }
        _ => accion_vieja(id),
    }
}

/// Menu contextual del documento.
fn menu(hwnd: HWND, pt: POINT) {
    let tr = crate::i18n::tr;
    let (oscuro, lateral, hay) = con(|v| (v.oscuro, v.lateral, v.ruta.is_some())).unwrap_or((false, false, false));
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, marcado: bool| {
            let _ = AppendMenuW(m, if marcado { MF_STRING | MF_CHECKED } else { MF_STRING }, id, &HSTRING::from(t));
        };
        item(1, tr("Abrir…\tCtrl+O"), false);
        item(2, tr("Ir a la página…\tCtrl+G"), false);
        item(3, tr("Buscar…\tCtrl+F"), false);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(4, tr("Ajustar al ancho\tCtrl+2"), false);
        item(5, tr("Ajustar a la página\tCtrl+1"), false);
        item(6, tr("Tamaño real\tCtrl+0"), false);
        item(7, tr("Girar a la derecha\tCtrl+Shift++"), false);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(8, tr("Índice\tCtrl+B"), lateral);
        item(9, tr("Modo oscuro\tCtrl+D"), oscuro);
        item(10, tr("Pantalla completa\tF11"), false);
        if hay {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            item(11, tr("Mostrar en la carpeta"), false);
            item(12, tr("Copiar ruta"), false);
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        accion(r.0);
    }
}

fn accion_vieja(id: i32) {
    {
        match id {
            1 => elegir_archivo(),
            2 => editar(Foco::IrA),
            3 => editar(Foco::Buscar),
            4 => poner_ajuste(Ajuste::Ancho),
            5 => poner_ajuste(Ajuste::Pagina),
            6 => {
                con(|v| cambiar_zoom(v, 1.0, Ajuste::Libre));
                pintar();
            }
            7 => girar(1),
            8 => clic(Zona::Menu),
            9 => alternar_oscuro(),
            10 => alternar_completa(),
            11 => {
                if let Some(r) = con(|v| v.ruta.clone()).flatten() {
                    crate::abrir_ubicacion(&r.to_string_lossy());
                }
            }
            12 => {
                if let Some(r) = con(|v| v.ruta.clone()).flatten() {
                    crate::explorador::ops::texto_poner(&r.display().to_string());
                    con(|v| avisar(v, crate::i18n::tr("Ruta copiada").into()));
                    pintar();
                }
            }
            _ => {}
        }
    }
}

//! Ventana de Vantel Notas: pestanas, editor con numeros de linea, buscar y reemplazar,
//! barra de estado. Se dibuja con el motor de Vantel (Direct2D + DirectWrite) sobre Mica.
//!
//! Una sola ventana: si Notas ya esta abierto, `vantel.exe --notas archivo` le pasa el archivo
//! (WM_COPYDATA) y se abre como pestana nueva en esa ventana.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{ScreenToClient, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::archivo::{self, Codif, PestanaGuardada, Sesion};
use super::texto::{Mov, Pos, Texto};
use crate::explorador::campo::Campo;
use crate::render::{self, rect, rgba, Gpu, Surface};

const CLASE: PCWSTR = w!("Vantel_Notas");
const TIMER_CURSOR: usize = 1;
const TIMER_SESION: usize = 2;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Identificador del mensaje WM_COPYDATA con un archivo para abrir.
const COPIA_ABRIR: usize = 0x564E;

const PESTANAS: f32 = 42.0;
const BUSCADOR: f32 = 44.0;
const ESTADO: f32 = 28.0;
const BOTON_VENTANA: f32 = 46.0;
const FUENTE: &str = "Cascadia Mono";
const SIMBOLOS: &str = "Segoe Fluent Icons";

#[derive(Clone, PartialEq, Debug)]
enum Foco {
    Texto,
    Buscar,
    Reemplazar,
    IrA,
}

#[derive(Clone, PartialEq, Debug)]
enum Zona {
    Pestana(usize),
    CerrarPestana(usize),
    Nueva,
    Min,
    Max,
    Cerrar,
    Buscar,
    Reemplazar,
    Mayus,
    Anterior,
    Siguiente,
    UnoReemplazo,
    TodoReemplazo,
    CerrarBuscador,
    Texto,
    Codif,
    Fin,
}

struct Doc {
    texto: Texto,
    ruta: Option<PathBuf>,
    codif: Codif,
    crlf: bool,
    numero: usize,
    scroll: f32,
    scroll_x: f32,
}

impl Doc {
    fn nombre(&self) -> String {
        match &self.ruta {
            Some(r) => r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            None => crate::i18n::fmt("Sin título {}", &[&self.numero.to_string()]),
        }
    }
}

struct App {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    cfg: crate::config::Config,
    docs: Vec<Doc>,
    activa: usize,
    zoom: f32,
    foco: Foco,
    campo: Campo,
    /// Buscador abierto: Some(con reemplazo).
    buscador: Option<bool>,
    busq: String,
    reemp: String,
    mayus: bool,
    zonas: Vec<(Zona, D2D_RECT_F)>,
    hover: Option<Zona>,
    cursor_vis: bool,
    seleccionando: bool,
    /// Ultimo clic (momento, posicion) para doble y triple clic.
    ultimo_clic: Option<(Instant, Pos, u8)>,
    aviso: Option<(String, Instant)>,
}

thread_local! {
    static A: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    A.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl App {
    fn doc(&mut self) -> &mut Doc {
        &mut self.docs[self.activa]
    }
    fn d(&self) -> &Doc {
        &self.docs[self.activa]
    }
    fn px(&self, x: f32) -> f32 {
        x * self.dpi
    }
    fn tam_letra(&self) -> f32 {
        self.px(self.cfg.notas.tam.clamp(8.0, 40.0) * self.zoom)
    }
    fn alto_linea(&self) -> f32 {
        (self.tam_letra() * 1.5).round()
    }
    fn formato(&self) -> Option<IDWriteTextFormat> {
        render::text_format(&self.gpu.dwrite, self.fuente(), self.tam_letra(), false).ok()
    }
    fn fuente(&self) -> &str {
        if self.cfg.notas.fuente.trim().is_empty() {
            FUENTE
        } else {
            self.cfg.notas.fuente.trim()
        }
    }
    /// Lo que escribe Tab (y la unidad de sangria).
    fn unidad_tab(&self) -> String {
        if self.cfg.notas.espacios {
            " ".repeat(self.cfg.notas.tab.clamp(1, 16) as usize)
        } else {
            "\t".into()
        }
    }
    fn siguiente_numero(&self) -> usize {
        (1..).find(|n| !self.docs.iter().any(|d| d.ruta.is_none() && d.numero == *n)).unwrap_or(1)
    }
}

// ---------------------------------------------------------------------------------------------
// Arranque y una sola ventana
// ---------------------------------------------------------------------------------------------

pub fn ejecutar(ruta: Option<PathBuf>) {
    unsafe {
        // Si ya hay una ventana de Notas, le pasa el archivo y termina.
        if let Ok(otra) = FindWindowW(CLASE, None) {
            if !otra.is_invalid() {
                let s: Vec<u16> = ruta.as_ref().map(|r| r.display().to_string()).unwrap_or_default().encode_utf16().chain([0]).collect();
                let cds = COPYDATASTRUCT { dwData: COPIA_ABRIR, cbData: (s.len() * 2) as u32, lpData: s.as_ptr() as *mut _ };
                let _ = SendMessageW(otra, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize));
                if IsIconic(otra).as_bool() {
                    let _ = ShowWindow(otra, SW_RESTORE);
                }
                let _ = SetForegroundWindow(otra);
                return;
            }
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    let cfg = crate::config::cargar();
    let Ok(gpu) = Gpu::new() else { return };
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_ACCEPTFILES, CLASE, w!("Vantel Notas"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 980, 720, None, None, hinst, None) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd) as f32 / 96.0;
        let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcWork;
        let (mw, mh) = (m.right - m.left, m.bottom - m.top);
        let (ww, wh) = (((mw as f32) * 0.55) as i32, ((mh as f32) * 0.75) as i32);
        let _ = SetWindowPos(hwnd, None, m.left + (mw - ww) / 2, m.top + (mh - wh) / 2, ww, wh, SWP_NOZORDER);
        let tm = crate::tema::por_id(&cfg.barra.estilo);
        let oscuro: i32 = (!tm.claro) as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let mica: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(38), &mica as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        DragAcceptFiles(hwnd, true);

        // Sesion anterior: pestanas, texto sin guardar y posicion del cursor.
        let ses = archivo::cargar_sesion();
        let mut docs = Vec::new();
        for p in &ses.pestanas {
            let mut d = match (&p.texto, &p.ruta) {
                (Some(t), r) => Doc { texto: Texto::desde(t), ruta: r.as_ref().map(PathBuf::from), codif: p.codif, crlf: p.crlf, numero: p.numero, scroll: 0.0, scroll_x: 0.0 },
                (None, Some(r)) => match archivo::leer(std::path::Path::new(r)) {
                    Ok(l) => Doc { texto: Texto::desde(&l.texto), ruta: Some(PathBuf::from(r)), codif: l.codif, crlf: l.fin == "\r\n", numero: 0, scroll: 0.0, scroll_x: 0.0 },
                    Err(_) => continue,
                },
                _ => continue,
            };
            // Texto sin guardar recuperado: queda marcado como modificado.
            if p.texto.is_some() && (p.ruta.is_some() || !d.texto.a_string("\n").is_empty()) {
                d.texto.forzar_modificado();
            }
            let c = d.texto.limitar(Pos::new(p.linea, p.col));
            d.texto.ir(c, false);
            docs.push(d);
        }
        let activa = ses.activa.min(docs.len().saturating_sub(1));
        A.with(|a| {
            *a.borrow_mut() = Some(App {
                hwnd,
                gpu,
                surface: None,
                dpi,
                cfg,
                docs,
                activa,
                zoom: if ses.zoom > 0.3 { ses.zoom } else { 1.0 },
                foco: Foco::Texto,
                campo: Campo::default(),
                buscador: None,
                busq: String::new(),
                reemp: String::new(),
                mayus: false,
                zonas: Vec::new(),
                hover: None,
                cursor_vis: true,
                seleccionando: false,
                ultimo_clic: None,
                aviso: None,
            })
        });
        match ruta {
            Some(r) => abrir(r),
            None => {
                if con(|a| a.docs.is_empty()).unwrap_or(true) {
                    nueva();
                }
            }
        }
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        let _ = ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        // La sesion se guarda sola cada 20 s: un apagon no pierde lo escrito.
        SetTimer(hwnd, TIMER_SESION, 20_000, None);
        titulo();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn guardar_sesion() {
    let s = con(|a| Sesion {
        pestanas: a
            .docs
            .iter()
            .map(|d| {
                let sin_guardar = d.ruta.is_none() || d.texto.modificado();
                PestanaGuardada {
                    ruta: d.ruta.as_ref().map(|r| r.display().to_string()),
                    texto: if sin_guardar { Some(d.texto.a_string("\n")) } else { None },
                    codif: d.codif,
                    crlf: d.crlf,
                    linea: d.texto.cursor.l,
                    col: d.texto.cursor.c,
                    numero: d.numero,
                }
            })
            .collect(),
        activa: a.activa,
        zoom: a.zoom,
        ajuste: false,
    });
    if let Some(s) = s {
        archivo::guardar_sesion(&s);
    }
}

fn titulo() {
    con(|a| {
        let d = a.d();
        let t = format!("{}{} — Vantel Notas", if d.texto.modificado() { "• " } else { "" }, d.nombre());
        unsafe {
            let _ = SetWindowTextW(a.hwnd, &HSTRING::from(t));
        }
    });
}

fn nueva() {
    con(|a| {
        let n = a.siguiente_numero();
        a.docs.push(Doc { texto: Texto::default(), ruta: None, codif: Codif::Utf8, crlf: true, numero: n, scroll: 0.0, scroll_x: 0.0 });
        a.activa = a.docs.len() - 1;
        a.foco = Foco::Texto;
    });
    titulo();
    pintar();
}

/// Abre un archivo en una pestana (o va a la suya si ya esta abierto).
fn abrir(ruta: PathBuf) {
    let ya = con(|a| a.docs.iter().position(|d| d.ruta.as_ref().map(|r| r.as_path() == ruta.as_path()).unwrap_or(false))).flatten();
    if let Some(i) = ya {
        con(|a| a.activa = i);
    } else {
        match archivo::leer(&ruta) {
            Ok(l) => {
                con(|a| {
                    let d = Doc { texto: Texto::desde(&l.texto), ruta: Some(ruta.clone()), codif: l.codif, crlf: l.fin == "\r\n", numero: 0, scroll: 0.0, scroll_x: 0.0 };
                    // Si la unica pestana es una nota vacia sin nombre, se reemplaza.
                    if a.docs.len() == 1 && a.docs[0].ruta.is_none() && !a.docs[0].texto.modificado() && a.docs[0].texto.letras() == 0 {
                        a.docs[0] = d;
                        a.activa = 0;
                    } else {
                        a.docs.push(d);
                        a.activa = a.docs.len() - 1;
                    }
                });
            }
            Err(e) => {
                con(|a| avisar(a, crate::i18n::fmt("No se pudo abrir: {}", &[&e])));
            }
        }
    }
    titulo();
    pintar();
}

fn dialogo(guardar: bool, sugerido: Option<String>) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    use windows::core::Interface;
    let h = con(|a| a.hwnd).unwrap_or_default();
    unsafe {
        let d: IFileDialog = if guardar {
            let s: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            s.cast().ok()?
        } else {
            let o: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            o.cast().ok()?
        };
        let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Documentos de texto"), pszSpec: w!("*.txt") }, COMDLG_FILTERSPEC { pszName: crate::i18n::w("Todos los archivos"), pszSpec: w!("*.*") }];
        let _ = d.SetFileTypes(&f);
        if guardar {
            let _ = d.SetDefaultExtension(w!("txt"));
            if let Some(n) = sugerido {
                let _ = d.SetFileName(&HSTRING::from(n));
            }
        }
        d.Show(h).ok()?;
        let it = d.GetResult().ok()?;
        let p = it.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Guarda la pestana `i`. Devuelve false si el usuario cancelo o fallo.
fn guardar(i: usize, como: bool) -> bool {
    let (ruta, sugerido) = con(|a| (a.docs[i].ruta.clone(), a.docs[i].nombre())).unwrap_or((None, String::new()));
    let ruta = match ruta {
        Some(r) if !como => r,
        _ => {
            let sug = if sugerido.contains('.') { sugerido } else { format!("{sugerido}.txt") };
            match dialogo(true, Some(sug)) {
                Some(r) => r,
                None => return false,
            }
        }
    };
    let ok = con(|a| {
        let d = &mut a.docs[i];
        let txt = d.texto.a_string(if d.crlf { "\r\n" } else { "\n" });
        match archivo::guardar(&ruta, &txt, d.codif) {
            Ok(usada) => {
                if usada != d.codif {
                    a.aviso = Some((crate::i18n::tr("Había letras que no caben en ANSI: se guardó en UTF-8.").into(), Instant::now()));
                }
                let d = &mut a.docs[i];
                d.codif = usada;
                d.ruta = Some(ruta.clone());
                d.texto.marcar_guardado();
                true
            }
            Err(e) => {
                avisar(a, crate::i18n::fmt("No se pudo guardar: {}", &[&e]));
                false
            }
        }
    })
    .unwrap_or(false);
    titulo();
    pintar();
    ok
}

/// Cierra la pestana `i`, preguntando si tiene cambios. Devuelve false si se cancelo.
fn cerrar_pestana(i: usize) -> bool {
    let (mod_, nombre, hwnd, vacia) = con(|a| {
        let d = &a.docs[i];
        (d.texto.modificado(), d.nombre(), a.hwnd, d.ruta.is_none() && d.texto.letras() == 0)
    })
    .unwrap_or((false, String::new(), HWND::default(), true));
    if mod_ && !vacia {
        let r = unsafe { MessageBoxW(hwnd, &HSTRING::from(crate::i18n::fmt("¿Guardar los cambios de «{}»?", &[&nombre])), w!("Vantel Notas"), MB_YESNOCANCEL | MB_ICONQUESTION) };
        if r == IDCANCEL {
            return false;
        }
        if r == IDYES && !guardar(i, false) {
            return false;
        }
    }
    let quedan = con(|a| {
        a.docs.remove(i);
        if a.activa >= i && a.activa > 0 {
            a.activa -= 1;
        }
        a.docs.len()
    })
    .unwrap_or(0);
    if quedan == 0 {
        nueva();
    }
    titulo();
    pintar();
    true
}

// ---------------------------------------------------------------------------------------------
// Geometria y medidas
// ---------------------------------------------------------------------------------------------

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

/// Zona del texto (sin el margen de numeros).
fn area(a: &App) -> D2D_RECT_F {
    let (w, h) = tam(a.hwnd);
    let top = a.px(PESTANAS) + if a.buscador.is_some() { a.px(BUSCADOR) } else { 0.0 };
    rect(margen_numeros(a), top, w, h - a.px(ESTADO))
}

fn margen_numeros(a: &App) -> f32 {
    let digitos = a.d().texto.lineas.len().to_string().len().max(3) as f32;
    (digitos * a.tam_letra() * 0.6 + a.px(28.0)).round()
}

fn utf16_hasta(s: &str, c: usize) -> u32 {
    s.chars().take(c).map(|ch| ch.len_utf16() as u32).sum()
}

fn char_desde_utf16(s: &str, u: u32) -> usize {
    let mut acc = 0u32;
    for (i, ch) in s.chars().enumerate() {
        if acc >= u {
            return i;
        }
        acc += ch.len_utf16() as u32;
    }
    s.chars().count()
}

fn layout(a: &App, f: &IDWriteTextFormat, s: &str) -> Option<IDWriteTextLayout> {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let l = a.gpu.dwrite.CreateTextLayout(&w, f, 100_000.0, a.alto_linea()).ok()?;
        let _ = l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = l.SetIncrementalTabStop(a.tam_letra() * 0.6 * a.cfg.notas.tab.clamp(1, 16) as f32);
        Some(l)
    }
}

/// X (desde el borde izquierdo del texto) de la letra `c` de una linea.
fn x_de(a: &App, f: &IDWriteTextFormat, linea: &str, c: usize) -> f32 {
    if c == 0 {
        return 0.0;
    }
    let Some(l) = layout(a, f, linea) else { return 0.0 };
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut m = DWRITE_HIT_TEST_METRICS::default();
    unsafe {
        let _ = l.HitTestTextPosition(utf16_hasta(linea, c), BOOL(0), &mut x, &mut y, &mut m);
    }
    x
}

/// Posicion del texto bajo un punto de la ventana.
fn pos_en(a: &App, x: f32, y: f32) -> Pos {
    let ar = area(a);
    let d = a.d();
    let alto = a.alto_linea();
    let l = (((y - ar.top + d.scroll) / alto).floor().max(0.0) as usize).min(d.texto.lineas.len() - 1);
    let linea = &d.texto.lineas[l];
    let Some(f) = a.formato() else { return Pos::new(l, 0) };
    let Some(lay) = layout(a, &f, linea) else { return Pos::new(l, 0) };
    let mut trailing = BOOL(0);
    let mut dentro = BOOL(0);
    let mut m = DWRITE_HIT_TEST_METRICS::default();
    let px = x - ar.left - a.px(6.0) + d.scroll_x;
    unsafe {
        let _ = lay.HitTestPoint(px, alto / 2.0, &mut trailing, &mut dentro, &mut m);
    }
    let u = m.textPosition + if trailing.as_bool() { m.length } else { 0 };
    Pos::new(l, char_desde_utf16(linea, u))
}

fn lineas_visibles(a: &App) -> usize {
    let ar = area(a);
    (((ar.bottom - ar.top) / a.alto_linea()).floor() as usize).max(1)
}

fn limitar_scroll(a: &mut App) {
    let ar = area(a);
    let alto = a.alto_linea();
    let total = a.d().texto.lineas.len() as f32 * alto;
    // Se puede bajar hasta que la ultima linea quede arriba (como en los editores de codigo).
    let max = (total - alto * 3.0).max(0.0).min((total - (ar.bottom - ar.top) * 0.3).max(0.0)).max(0.0);
    let d = a.doc();
    d.scroll = d.scroll.clamp(0.0, max.max(0.0));
    d.scroll_x = d.scroll_x.max(0.0);
}

/// Mueve el desplazamiento para que el cursor se vea.
fn asegurar_cursor(a: &mut App) {
    let ar = area(a);
    let alto = a.alto_linea();
    let c = a.d().texto.cursor;
    let y = c.l as f32 * alto;
    let vista = ar.bottom - ar.top;
    {
        let d = a.doc();
        if y < d.scroll {
            d.scroll = y;
        } else if y + alto > d.scroll + vista {
            d.scroll = y + alto - vista;
        }
    }
    if let Some(f) = a.formato() {
        let x = x_de(a, &f, &a.d().texto.lineas[c.l].clone(), c.c);
        let ancho = ar.right - ar.left - a.px(24.0);
        let d = a.doc();
        if x < d.scroll_x {
            d.scroll_x = (x - ancho * 0.3).max(0.0);
        } else if x > d.scroll_x + ancho {
            d.scroll_x = x - ancho * 0.7;
        }
    }
    a.cursor_vis = true;
}

fn avisar(a: &mut App, m: String) {
    a.aviso = Some((m, Instant::now()));
}

// ---------------------------------------------------------------------------------------------
// Dibujo
// ---------------------------------------------------------------------------------------------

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
    A.with(|m| {
        let Ok(mut g) = m.try_borrow_mut() else { return };
        let Some(a) = g.as_mut() else { return };
        dibujar(a);
    });
}

fn dibujar(a: &mut App) {
    let (wf, hf) = tam(a.hwnd);
    if a.surface.is_none() {
        a.surface = Surface::new(&a.gpu, a.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = a.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let tm = crate::tema::por_id(&a.cfg.barra.estilo);
    let claro = tm.claro;
    let tinta = if claro { rgba(0.09, 0.10, 0.11, 1.0) } else { rgba(0.94, 0.95, 0.96, 1.0) };
    let barra = if claro { rgba(0.95, 0.955, 0.96, 0.80) } else { rgba(0.10, 0.11, 0.115, 0.80) };
    let papel = if claro { rgba(1.0, 1.0, 1.0, 0.92) } else { rgba(0.13, 0.14, 0.145, 0.94) };
    let acento = tm.acento;
    let t = |x: f32| con_a(tinta, x);
    let dpi = a.dpi;
    let px = |x: f32| x * dpi;
    let fuente_ui = if a.cfg.barra.fuente.trim().is_empty() { "Segoe UI Variable Text".to_string() } else { a.cfg.barra.fuente.clone() };
    let f_ui = render::text_format(&a.gpu.dwrite, &fuente_ui, px(12.5), false).ok();
    let f_sim = render::text_format(&a.gpu.dwrite, SIMBOLOS, px(10.0), false).ok();
    let f_txt = a.formato();
    let f_num = render::text_format(&a.gpu.dwrite, a.fuente(), a.tam_letra() * 0.85, false).ok();
    let sim = |dc: &ID2D1DeviceContext, ch: char, r: D2D_RECT_F, col: D2D1_COLOR_F| {
        if let Some(f) = f_sim.as_ref() {
            render::draw_text(dc, f, &ch.to_string(), r, col, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    };
    let mut zonas: Vec<(Zona, D2D_RECT_F)> = Vec::new();
    let hover = a.hover.clone();
    limitar_scroll(a);
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));

        // ---- Pestanas ----
        let alto_p = px(PESTANAS);
        caja(&dc, rect(0.0, 0.0, wf, alto_p), 0.0, barra);
        let bw = px(BOTON_VENTANA);
        let fin_pest = wf - bw * 3.0 - px(48.0);
        let n = a.docs.len().max(1) as f32;
        let ancho_p = ((fin_pest - px(8.0)) / n).clamp(px(90.0), px(220.0));
        let mut x = px(8.0);
        for (i, d) in a.docs.iter().enumerate() {
            if x + px(60.0) > fin_pest {
                break;
            }
            let r = rect(x, px(6.0), (x + ancho_p).min(fin_pest), alto_p);
            let activa = i == a.activa;
            if activa {
                caja(&dc, rect(r.left, r.top, r.right, r.bottom + px(8.0)), px(8.0), papel);
            } else if hover == Some(Zona::Pestana(i)) || hover == Some(Zona::CerrarPestana(i)) {
                caja(&dc, rect(r.left, r.top, r.right, r.bottom - px(4.0)), px(6.0), t(0.06));
            }
            let rc = rect(r.right - px(30.0), r.top + px(6.0), r.right - px(6.0), r.bottom - px(8.0));
            let modif = d.texto.modificado();
            if let Some(f) = f_ui.as_ref() {
                render::draw_text(&dc, f, &d.nombre(), rect(r.left + px(12.0), r.top, rc.left - px(2.0), r.bottom - px(2.0)), t(if activa { 0.95 } else { 0.65 }), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            // Un punto si tiene cambios sin guardar; al pasar el mouse, la X para cerrar.
            let sobre = hover == Some(Zona::Pestana(i)) || hover == Some(Zona::CerrarPestana(i));
            if sobre || (activa && !modif) {
                if hover == Some(Zona::CerrarPestana(i)) {
                    caja(&dc, rc, px(4.0), t(0.10));
                }
                sim(&dc, '\u{E8BB}', rc, t(0.7));
            } else if modif {
                let (cx, cy) = ((rc.left + rc.right) / 2.0, (rc.top + rc.bottom) / 2.0);
                caja(&dc, rect(cx - px(3.5), cy - px(3.5), cx + px(3.5), cy + px(3.5)), px(3.5), t(0.7));
            }
            zonas.push((Zona::CerrarPestana(i), rc));
            zonas.push((Zona::Pestana(i), r));
            x = r.right + px(2.0);
        }
        let rn = rect(x + px(4.0), px(10.0), x + px(36.0), alto_p - px(4.0));
        if hover == Some(Zona::Nueva) {
            caja(&dc, rn, px(6.0), t(0.08));
        }
        sim(&dc, '\u{E710}', rn, t(0.8));
        zonas.push((Zona::Nueva, rn));
        let max = IsZoomed(a.hwnd).as_bool();
        for (k, (z, ch)) in [(Zona::Cerrar, '\u{E8BB}'), (Zona::Max, if max { '\u{E923}' } else { '\u{E922}' }), (Zona::Min, '\u{E921}')].iter().enumerate() {
            let r = rect(wf - bw * (k as f32 + 1.0), 0.0, wf - bw * k as f32, alto_p - px(6.0));
            if hover.as_ref() == Some(z) {
                caja(&dc, r, 0.0, if *z == Zona::Cerrar { rgba(0.77, 0.17, 0.11, 1.0) } else { t(0.08) });
            }
            sim(&dc, *ch, r, if *z == Zona::Cerrar && hover.as_ref() == Some(z) { rgba(1.0, 1.0, 1.0, 1.0) } else { t(0.85) });
            zonas.push((z.clone(), r));
        }

        // ---- Papel ----
        let ar = area(a);
        let top_papel = alto_p;
        caja(&dc, rect(0.0, top_papel, wf, hf - px(ESTADO)), 0.0, papel);

        // ---- Buscador ----
        if let Some(con_reemp) = a.buscador {
            let y0 = top_papel;
            let rb = rect(0.0, y0, wf, y0 + px(BUSCADOR));
            caja(&dc, rect(0.0, rb.bottom - px(1.0), wf, rb.bottom), 0.0, t(0.08));
            let mut x = px(12.0);
            let ancho_c = px(240.0);
            for (z, f, texto, ph) in [(Zona::Buscar, Foco::Buscar, a.busq.clone(), "Buscar"), (Zona::Reemplazar, Foco::Reemplazar, a.reemp.clone(), "Reemplazar por")] {
                if z == Zona::Reemplazar && !con_reemp {
                    continue;
                }
                let r = rect(x, y0 + px(7.0), x + ancho_c, rb.bottom - px(7.0));
                caja(&dc, r, px(6.0), t(if a.foco == f { 0.12 } else { 0.06 }));
                if a.foco == f {
                    caja(&dc, rect(r.left + px(6.0), r.bottom - px(2.0), r.right - px(6.0), r.bottom), px(1.0), acento);
                    campo_ui(&dc, a, &f_ui, rect(r.left + px(4.0), r.top, r.right - px(4.0), r.bottom), tinta, acento);
                } else if let Some(fu) = f_ui.as_ref() {
                    let (s, al) = if texto.is_empty() { (crate::i18n::tr(ph).to_string(), 0.4) } else { (texto, 0.9) };
                    render::draw_text(&dc, fu, &s, rect(r.left + px(10.0), r.top, r.right - px(6.0), r.bottom), t(al), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                zonas.push((z, r));
                x = r.right + px(8.0);
            }
            let boton_t = |dc: &ID2D1DeviceContext, zonas: &mut Vec<(Zona, D2D_RECT_F)>, z: Zona, s: &str, x: f32, on: bool| -> f32 {
                let w = f_ui.as_ref().map(|f| render::medir(&a.gpu.dwrite, f, s)).unwrap_or(40.0) + px(20.0);
                let r = rect(x, y0 + px(8.0), x + w, rb.bottom - px(8.0));
                if on {
                    caja(dc, r, px(6.0), con_a(acento, 0.3));
                } else if hover.as_ref() == Some(&z) {
                    caja(dc, r, px(6.0), t(0.08));
                }
                if let Some(f) = f_ui.as_ref() {
                    render::draw_text(dc, f, s, r, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push((z, r));
                x + w + px(4.0)
            };
            let mut x = boton_t(&dc, &mut zonas, Zona::Mayus, "Aa", x, a.mayus);
            for (z, ch) in [(Zona::Anterior, '\u{E70E}'), (Zona::Siguiente, '\u{E70D}')] {
                let r = rect(x, y0 + px(8.0), x + px(32.0), rb.bottom - px(8.0));
                if hover.as_ref() == Some(&z) {
                    caja(&dc, r, px(6.0), t(0.08));
                }
                sim(&dc, ch, r, t(0.8));
                zonas.push((z, r));
                x = r.right + px(2.0);
            }
            if con_reemp {
                x = boton_t(&dc, &mut zonas, Zona::UnoReemplazo, crate::i18n::tr("Reemplazar"), x + px(6.0), false);
                let _ = boton_t(&dc, &mut zonas, Zona::TodoReemplazo, crate::i18n::tr("Reemplazar todo"), x, false);
            }
            let rc = rect(wf - px(44.0), y0 + px(8.0), wf - px(12.0), rb.bottom - px(8.0));
            if hover == Some(Zona::CerrarBuscador) {
                caja(&dc, rc, px(6.0), t(0.08));
            }
            sim(&dc, '\u{E8BB}', rc, t(0.7));
            zonas.push((Zona::CerrarBuscador, rc));
        }

        // ---- Texto ----
        let alto = a.alto_linea();
        let d = a.d();
        let primera = (d.scroll / alto).floor() as usize;
        let ultima = (primera + lineas_visibles(a) + 2).min(d.texto.lineas.len());
        let sel = d.texto.seleccion();
        let cursor = d.texto.cursor;
        let x_txt = ar.left + px(6.0) - d.scroll_x;
        dc.PushAxisAlignedClip(&rect(0.0, ar.top, wf, ar.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
        // Coincidencias de la busqueda visibles (resaltado suave).
        let mut coincidencias: Vec<(usize, usize, usize)> = Vec::new();
        if a.buscador.is_some() && !a.busq.is_empty() {
            let q = if a.mayus { a.busq.clone() } else { a.busq.to_lowercase() };
            for l in primera..ultima {
                let s = if a.mayus { d.texto.lineas[l].clone() } else { d.texto.lineas[l].to_lowercase() };
                if s.len() != d.texto.lineas[l].len() {
                    continue;
                }
                for (b, _) in s.match_indices(&q) {
                    let c0 = s[..b].chars().count();
                    coincidencias.push((l, c0, c0 + q.chars().count()));
                }
            }
        }
        if let (Some(f), Some(fnum)) = (f_txt.as_ref(), f_num.as_ref()) {
            let br_txt = render::pincel(&dc, &tinta).ok();
            for l in primera..ultima {
                let y = ar.top + l as f32 * alto - d.scroll;
                let linea = &d.texto.lineas[l];
                // Linea del cursor marcada apenas.
                if l == cursor.l && sel.is_none() && a.foco == Foco::Texto {
                    caja(&dc, rect(ar.left, y, ar.right, y + alto), 0.0, t(0.04));
                }
                // Numero de linea.
                render::draw_text(&dc, fnum, &(l + 1).to_string(), rect(0.0, y, ar.left - px(12.0), y + alto), t(if l == cursor.l { 0.75 } else { 0.32 }), DWRITE_TEXT_ALIGNMENT_TRAILING);
                let lay = layout(a, f, linea);
                let xpos = |c: usize| -> f32 {
                    let Some(lay) = lay.as_ref() else { return 0.0 };
                    if c == 0 {
                        return 0.0;
                    }
                    let (mut x, mut yy) = (0.0f32, 0.0f32);
                    let mut m = DWRITE_HIT_TEST_METRICS::default();
                    let _ = lay.HitTestTextPosition(utf16_hasta(linea, c), BOOL(0), &mut x, &mut yy, &mut m);
                    x
                };
                for (cl, c0, c1) in &coincidencias {
                    if *cl == l {
                        caja(&dc, rect(x_txt + xpos(*c0), y + px(2.0), x_txt + xpos(*c1), y + alto - px(2.0)), px(2.0), rgba(1.0, 0.8, 0.0, 0.30));
                    }
                }
                if let Some((s0, s1)) = sel {
                    if l >= s0.l && l <= s1.l {
                        let c0 = if l == s0.l { s0.c } else { 0 };
                        let largo = linea.chars().count();
                        let c1 = if l == s1.l { s1.c } else { largo };
                        let extra = if l < s1.l { a.tam_letra() * 0.5 } else { 0.0 };
                        caja(&dc, rect(x_txt + xpos(c0), y, x_txt + xpos(c1) + extra, y + alto), 0.0, con_a(acento, if a.foco == Foco::Texto { 0.35 } else { 0.2 }));
                    }
                }
                if let (Some(lay), Some(br)) = (lay.as_ref(), br_txt.as_ref()) {
                    dc.PushAxisAlignedClip(&rect(ar.left, y, ar.right, y + alto), D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawTextLayout(D2D_POINT_2F { x: x_txt, y }, lay, br, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    dc.PopAxisAlignedClip();
                }
                if l == cursor.l && a.foco == Foco::Texto && a.cursor_vis {
                    let x = (x_txt + xpos(cursor.c)).round();
                    if x >= ar.left {
                        caja(&dc, rect(x, y + px(3.0), x + px(1.5), y + alto - px(3.0)), 0.0, acento);
                    }
                }
            }
        }
        dc.PopAxisAlignedClip();
        caja(&dc, rect(ar.left - px(6.0), ar.top, ar.left - px(5.0), ar.bottom), 0.0, t(0.06));
        zonas.push((Zona::Texto, rect(0.0, ar.top, wf, ar.bottom)));
        // Barra de desplazamiento fina.
        let total = d.texto.lineas.len() as f32 * alto;
        let vista = ar.bottom - ar.top;
        if total > vista {
            let h = (vista * vista / (total + vista * 0.7)).max(px(28.0));
            let y = ar.top + (d.scroll / (total - alto * 3.0).max(1.0)).min(1.0) * (vista - h);
            caja(&dc, rect(wf - px(7.0), y, wf - px(3.0), y + h), px(2.0), t(0.25));
        }

        // ---- Barra de estado ----
        let re = rect(0.0, hf - px(ESTADO), wf, hf);
        caja(&dc, re, 0.0, barra);
        if let Some(f) = f_ui.as_ref() {
            let izq = if a.foco == Foco::IrA {
                String::new()
            } else {
                let mut s = crate::i18n::fmt("Lín {}, Col {}", &[&(cursor.l + 1).to_string(), &(cursor.c + 1).to_string()]);
                if let Some((s0, s1)) = sel {
                    let n = d.texto.texto_entre(s0, s1).chars().count();
                    s.push_str(&format!("   ·   {}", crate::i18n::fmt("{} seleccionados", &[&n.to_string()])));
                }
                s.push_str(&format!("   ·   {}", crate::i18n::fmt("{} caracteres", &[&d.texto.letras().to_string()])));
                s
            };
            if a.foco == Foco::IrA {
                let r = rect(px(10.0), re.top + px(3.0), px(230.0), re.bottom - px(3.0));
                caja(&dc, r, px(4.0), t(0.10));
                render::draw_text(&dc, f, crate::i18n::tr("Ir a la línea:"), rect(r.left + px(8.0), r.top, r.left + px(100.0), r.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
                campo_ui(&dc, a, &f_ui, rect(r.left + px(100.0), r.top, r.right - px(4.0), r.bottom), tinta, acento);
            } else {
                render::draw_text(&dc, f, &izq, rect(px(14.0), re.top, wf * 0.6, re.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            // Derecha: zoom, fin de linea y codificacion (clic para cambiarlos).
            let mut xr = wf - px(14.0);
            for (z, s) in [(Some(Zona::Codif), d.codif.nombre().to_string()), (Some(Zona::Fin), if d.crlf { "Windows (CRLF)".into() } else { "Unix (LF)".into() }), (None, format!("{} %", (a.zoom * 100.0).round()))] {
                let w = render::medir(&a.gpu.dwrite, f, &s) + px(16.0);
                let r = rect(xr - w, re.top + px(3.0), xr, re.bottom - px(3.0));
                if z.is_some() && hover == z {
                    caja(&dc, r, px(4.0), t(0.08));
                }
                render::draw_text(&dc, f, &s, r, t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                if let Some(z) = z {
                    zonas.push((z, r));
                }
                xr = r.left - px(6.0);
            }
        }
        // Aviso pasajero.
        if let Some((m, cuando)) = &a.aviso {
            if cuando.elapsed().as_secs() < 3 {
                if let Some(f) = f_ui.as_ref() {
                    let w = render::medir(&a.gpu.dwrite, f, m) + px(32.0);
                    let cx = wf / 2.0;
                    let r = rect(cx - w / 2.0, ar.bottom - px(56.0), cx + w / 2.0, ar.bottom - px(20.0));
                    caja(&dc, r, px(18.0), rgba(0.0, 0.0, 0.0, 0.78));
                    render::draw_text(&dc, f, m, r, rgba(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                SetTimer(a.hwnd, 9, 500, None);
            }
        }
        let _ = dc.EndDraw(None, None);
    }
    if let Some(s) = a.surface.as_ref() {
        let _ = s.present();
    }
    a.zonas = zonas;
}

fn campo_ui(dc: &ID2D1DeviceContext, a: &App, f: &Option<IDWriteTextFormat>, r: D2D_RECT_F, tinta: D2D1_COLOR_F, acento: D2D1_COLOR_F) {
    let Some(f) = f.as_ref() else { return };
    let px = |x: f32| x * a.dpi;
    let x0 = r.left + px(6.0);
    let medir = |s: &str| render::medir(&a.gpu.dwrite, f, s);
    let ancho = r.right - r.left - px(12.0);
    let xc = medir(&a.campo.antes_cursor());
    let corr = (xc - ancho).max(0.0);
    unsafe {
        dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if let Some((s0, s1)) = a.campo.seleccion() {
            let (xa, xb) = (medir(&a.campo.hasta(s0)), medir(&a.campo.hasta(s1)));
            caja(dc, rect(x0 + xa - corr, r.top + px(5.0), x0 + xb - corr, r.bottom - px(5.0)), 0.0, con_a(acento, 0.35));
        }
        render::draw_text(dc, f, &a.campo.texto, rect(x0 - corr, r.top, r.right + corr + px(400.0), r.bottom), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        if a.cursor_vis {
            let x = x0 + xc - corr;
            caja(dc, rect(x, r.top + px(6.0), x + px(1.2), r.bottom - px(6.0)), 0.0, tinta);
        }
        dc.PopAxisAlignedClip();
    }
}

// ---------------------------------------------------------------------------------------------
// Acciones
// ---------------------------------------------------------------------------------------------

/// Despues de cambiar el texto: cursor a la vista, titulo y redibujo.
fn tras_cambio() {
    con(asegurar_cursor);
    titulo();
    pintar();
}

fn abrir_buscador(reemplazo: bool) {
    con(|a| {
        // Lo seleccionado (si es de una linea) pasa a ser lo buscado.
        let s = a.d().texto.seleccionado();
        if !s.is_empty() && !s.contains('\n') {
            a.busq = s;
        }
        a.buscador = Some(reemplazo || a.buscador == Some(true) && reemplazo);
        a.campo = Campo::con(&a.busq);
        a.foco = Foco::Buscar;
        a.cursor_vis = true;
    });
    pintar();
}

fn guardar_campo(a: &mut App) {
    match a.foco {
        Foco::Buscar => a.busq = a.campo.texto.clone(),
        Foco::Reemplazar => a.reemp = a.campo.texto.clone(),
        _ => {}
    }
}

fn enfocar(a: &mut App, f: Foco) {
    guardar_campo(a);
    a.campo = match f {
        Foco::Buscar => Campo::con(&a.busq),
        Foco::Reemplazar => Campo::con(&a.reemp),
        Foco::IrA => Campo::con(&(a.d().texto.cursor.l + 1).to_string()),
        Foco::Texto => Campo::default(),
    };
    a.foco = f;
    a.cursor_vis = true;
}

/// Busca la siguiente (o anterior) coincidencia y la selecciona.
fn buscar_siguiente(adelante: bool) {
    con(|a| {
        guardar_campo(a);
        if a.busq.is_empty() {
            return;
        }
        let q = a.busq.clone();
        let mayus = a.mayus;
        let t = &a.d().texto;
        let desde = if adelante { t.seleccion().map(|(_, b)| b).unwrap_or(t.cursor) } else { t.seleccion().map(|(s, _)| s).unwrap_or(t.cursor) };
        match t.buscar(&q, desde, adelante, mayus) {
            Some((s0, s1)) => {
                let d = a.doc();
                d.texto.ir(s0, false);
                d.texto.ir(s1, true);
                asegurar_cursor(a);
            }
            None => avisar(a, crate::i18n::fmt("No se encontró «{}»", &[&q])),
        }
    });
    pintar();
}

fn reemplazar_uno() {
    con(|a| {
        guardar_campo(a);
        let (q, r, mayus) = (a.busq.clone(), a.reemp.clone(), a.mayus);
        let sel = a.d().texto.seleccionado();
        let coincide = if mayus { sel == q } else { sel.to_lowercase() == q.to_lowercase() };
        if coincide && !q.is_empty() {
            a.doc().texto.escribir(&r);
        }
    });
    buscar_siguiente(true);
    titulo();
}

fn reemplazar_todo() {
    con(|a| {
        guardar_campo(a);
        let (q, r, mayus) = (a.busq.clone(), a.reemp.clone(), a.mayus);
        let n = a.doc().texto.reemplazar_todo(&q, &r, mayus);
        avisar(a, crate::i18n::fmt("{} reemplazos", &[&n.to_string()]));
    });
    tras_cambio();
}

fn copiar(cortar: bool) {
    let s = con(|a| a.d().texto.seleccionado()).unwrap_or_default();
    // Sin seleccion, copiar/cortar toma la linea entera (como en los editores de codigo).
    if s.is_empty() {
        let linea = con(|a| {
            let l = a.d().texto.cursor.l;
            let t = a.d().texto.lineas[l].clone();
            if cortar {
                let d = a.doc();
                let n = d.texto.lineas.len();
                if l + 1 < n {
                    d.texto.reemplazar(Pos::new(l, 0), Pos::new(l + 1, 0), "", false);
                } else if l > 0 {
                    let fin = d.texto.largo(l);
                    let antes = d.texto.largo(l - 1);
                    d.texto.reemplazar(Pos::new(l - 1, antes), Pos::new(l, fin), "", false);
                } else {
                    let fin = d.texto.largo(0);
                    d.texto.reemplazar(Pos::new(0, 0), Pos::new(0, fin), "", false);
                }
            }
            t
        })
        .unwrap_or_default();
        crate::portapapeles::copiar_texto(&format!("{linea}\r\n"));
    } else {
        let fin = con(|a| if a.d().crlf { "\r\n" } else { "\n" }).unwrap_or("\r\n");
        crate::portapapeles::copiar_texto(&s.replace('\n', fin));
        if cortar {
            con(|a| a.doc().texto.borrar(true, false));
        }
    }
    tras_cambio();
}

fn pegar() {
    let h = con(|a| a.hwnd).unwrap_or_default();
    if let Some(s) = crate::explorador::ops::texto_leer(h) {
        con(|a| a.doc().texto.escribir(&s));
        tras_cambio();
    }
}

fn zoom(paso: f32) {
    con(|a| {
        a.zoom = if paso == 0.0 { 1.0 } else { (a.zoom + paso).clamp(0.5, 4.0) };
        let z = a.zoom;
        avisar(a, format!("{} %", (z * 100.0).round()));
    });
    pintar();
}

fn cambiar_codif(hwnd: HWND, pt: POINT) {
    let actual = con(|a| a.d().codif).unwrap_or_default();
    let lista = [Codif::Utf8, Codif::Utf8Bom, Codif::Utf16Le, Codif::Utf16Be, Codif::Ansi];
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, c) in lista.iter().enumerate() {
            let _ = AppendMenuW(m, if *c == actual { MF_STRING | MF_CHECKED } else { MF_STRING }, i + 1, &HSTRING::from(c.nombre()));
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        if r.0 >= 1 && (r.0 as usize) <= lista.len() {
            con(|a| {
                let c = lista[r.0 as usize - 1];
                if a.d().codif != c {
                    a.doc().codif = c;
                    // Cambiar la codificacion es un cambio que hay que guardar.
                    a.doc().texto.forzar_modificado();
                    avisar(a, crate::i18n::fmt("Se guardará en {}", &[&c.nombre()]));
                }
            });
        }
    }
    titulo();
    pintar();
}

fn menu(hwnd: HWND, pt: POINT) {
    let tr = crate::i18n::tr;
    let hay_sel = con(|a| a.d().texto.seleccion().is_some()).unwrap_or(false);
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, activo: bool| {
            let _ = AppendMenuW(m, if activo { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(t));
        };
        item(1, tr("Deshacer\tCtrl+Z"), true);
        item(2, tr("Rehacer\tCtrl+Y"), true);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(3, tr("Cortar\tCtrl+X"), true);
        item(4, tr("Copiar\tCtrl+C"), true);
        item(5, tr("Pegar\tCtrl+V"), true);
        item(6, tr("Eliminar\tSupr"), hay_sel);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(7, tr("Seleccionar todo\tCtrl+A"), true);
        item(8, tr("Buscar…\tCtrl+F"), true);
        item(9, tr("Reemplazar…\tCtrl+H"), true);
        item(10, tr("Ir a la línea…\tCtrl+G"), true);
        item(11, tr("Insertar fecha y hora\tF5"), true);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(m);
        accion_menu(r.0);
    }
}

fn accion_menu(id: i32) {
    match id {
        1 => {
            con(|a| a.doc().texto.deshacer());
            tras_cambio();
        }
        2 => {
            con(|a| a.doc().texto.rehacer());
            tras_cambio();
        }
        3 => copiar(true),
        4 => copiar(false),
        5 => pegar(),
        6 => {
            con(|a| a.doc().texto.borrar(false, false));
            tras_cambio();
        }
        7 => {
            con(|a| a.doc().texto.seleccionar_todo());
            pintar();
        }
        8 => abrir_buscador(false),
        9 => abrir_buscador(true),
        10 => {
            con(|a| enfocar(a, Foco::IrA));
            pintar();
        }
        11 => {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            let ahora = format!("{:02}:{:02} {:02}-{:02}-{}", t.wHour, t.wMinute, t.wDay, t.wMonth, t.wYear);
            con(|a| a.doc().texto.escribir(&ahora));
            tras_cambio();
        }
        _ => {}
    }
}

fn zona_en(x: f32, y: f32) -> Option<Zona> {
    con(|a| {
        let dentro = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        a.zonas.iter().find(|(z, r)| *z != Zona::Texto && dentro(r)).or_else(|| a.zonas.iter().find(|(z, r)| *z == Zona::Texto && dentro(r))).map(|(z, _)| z.clone())
    })
    .flatten()
}

fn clic(z: Zona, hwnd: HWND, x: f32, y: f32) {
    match z {
        Zona::Pestana(i) => {
            con(|a| {
                guardar_campo(a);
                a.activa = i;
                if a.foco == Foco::IrA {
                    a.foco = Foco::Texto;
                }
            });
            titulo();
        }
        Zona::CerrarPestana(i) => {
            cerrar_pestana(i);
        }
        Zona::Nueva => nueva(),
        Zona::Min => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        Zona::Max => unsafe {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
        },
        Zona::Cerrar => unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        Zona::Buscar => {
            con(|a| enfocar(a, Foco::Buscar));
        }
        Zona::Reemplazar => {
            con(|a| enfocar(a, Foco::Reemplazar));
        }
        Zona::Mayus => {
            con(|a| a.mayus = !a.mayus);
        }
        Zona::Anterior => buscar_siguiente(false),
        Zona::Siguiente => buscar_siguiente(true),
        Zona::UnoReemplazo => reemplazar_uno(),
        Zona::TodoReemplazo => reemplazar_todo(),
        Zona::CerrarBuscador => {
            con(|a| {
                guardar_campo(a);
                a.buscador = None;
                a.foco = Foco::Texto;
            });
        }
        Zona::Codif => {
            let mut pt = POINT { x: x as i32, y: y as i32 };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
            }
            cambiar_codif(hwnd, pt);
        }
        Zona::Fin => {
            con(|a| {
                let crlf = !a.d().crlf;
                a.doc().crlf = crlf;
                a.doc().texto.forzar_modificado();
            });
            titulo();
        }
        Zona::Texto => {}
    }
    pintar();
}

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn abajo(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            if IsZoomed(hwnd).as_bool() {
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
            let d = con(|a| a.dpi).unwrap_or(1.0);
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
            if y < PESTANAS * d {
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
            if con(|a| std::mem::replace(&mut a.hover, nuevo.clone()) != nuevo).unwrap_or(false) {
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
            if con(|a| a.hover.take().is_some()).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SIZE => {
            pintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|a| a.dpi = (wp.0 & 0xFFFF) as f32 / 96.0);
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: 480, y: 320 };
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = &*(lp.0 as *const COPYDATASTRUCT);
            if cds.dwData == COPIA_ABRIR && !cds.lpData.is_null() {
                let s = std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2);
                let s = String::from_utf16_lossy(s).trim_end_matches('\0').to_string();
                if s.is_empty() {
                    nueva();
                } else {
                    abrir(PathBuf::from(s));
                }
            }
            LRESULT(1)
        }
        WM_DROPFILES => {
            let hd = HDROP(wp.0 as *mut _);
            let n = DragQueryFileW(hd, u32::MAX, None);
            let mut rutas = Vec::new();
            for i in 0..n {
                let largo = DragQueryFileW(hd, i, None) as usize;
                let mut b = vec![0u16; largo + 1];
                let l = DragQueryFileW(hd, i, Some(&mut b)) as usize;
                rutas.push(PathBuf::from(String::from_utf16_lossy(&b[..l])));
            }
            DragFinish(hd);
            for r in rutas.into_iter().filter(|r| r.is_file()) {
                crate::explorador::biblioteca::registrar(&r);
                abrir(r);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_CURSOR => {
                    con(|a| a.cursor_vis = !a.cursor_vis);
                    pintar();
                }
                TIMER_SESION => guardar_sesion(),
                _ => {
                    let _ = KillTimer(hwnd, wp.0);
                    pintar();
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
            if (lp.0 & 0xFFFF) as u32 == HTCLIENT && zona_en(pt.x as f32, pt.y as f32) == Some(Zona::Texto) {
                SetCursor(LoadCursorW(None, IDC_IBEAM).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            if con(|a| a.seleccionando).unwrap_or(false) {
                con(|a| {
                    let p = pos_en(a, x, y);
                    a.doc().texto.ir(p, true);
                    asegurar_cursor(a);
                });
                pintar();
                return LRESULT(0);
            }
            let z = match zona_en(x, y) {
                Some(Zona::Texto) => None,
                o => o,
            };
            if con(|a| std::mem::replace(&mut a.hover, z.clone()) != z).unwrap_or(false) {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = punto(lp);
            let _ = SetFocus(hwnd);
            match zona_en(x, y) {
                Some(Zona::Texto) => {
                    let shift = abajo(VK_SHIFT);
                    con(|a| {
                        guardar_campo(a);
                        a.foco = Foco::Texto;
                        let p = pos_en(a, x, y);
                        // Cuenta clics seguidos en el mismo lugar: 2 palabra, 3 linea.
                        let veces = match a.ultimo_clic {
                            Some((t, q, n)) if q == p && t.elapsed().as_millis() < 500 => (n % 3) + 1,
                            _ => 1,
                        };
                        a.ultimo_clic = Some((Instant::now(), p, veces));
                        let d = a.doc();
                        match veces {
                            2 => {
                                let (s0, s1) = d.texto.palabra_en(p);
                                d.texto.ir(s0, false);
                                d.texto.ir(s1, true);
                            }
                            3 => {
                                let fin = if p.l + 1 < d.texto.lineas.len() { Pos::new(p.l + 1, 0) } else { Pos::new(p.l, d.texto.largo(p.l)) };
                                d.texto.ir(Pos::new(p.l, 0), false);
                                d.texto.ir(fin, true);
                            }
                            _ => {
                                d.texto.ir(p, shift);
                                a.seleccionando = true;
                            }
                        }
                        a.cursor_vis = true;
                    });
                    let _ = SetCapture(hwnd);
                    pintar();
                }
                Some(z @ (Zona::Buscar | Zona::Reemplazar)) => clic(z, hwnd, x, y),
                _ => {}
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            if con(|a| std::mem::replace(&mut a.seleccionando, false)).unwrap_or(false) {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            let _ = ReleaseCapture();
            if let Some(z) = zona_en(x, y) {
                if !matches!(z, Zona::Texto | Zona::Buscar | Zona::Reemplazar) {
                    clic(z, hwnd, x, y);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Clic del medio sobre una pestana la cierra.
            let (x, y) = punto(lp);
            if let Some(Zona::Pestana(i) | Zona::CerrarPestana(i)) = zona_en(x, y) {
                cerrar_pestana(i);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = punto(lp);
            if zona_en(x, y) == Some(Zona::Texto) {
                let mut pt = POINT { x: x as i32, y: y as i32 };
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
                menu(hwnd, pt);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let ctrl = wp.0 & 0x0008 != 0;
            let shift = wp.0 & 0x0004 != 0;
            if ctrl && msg == WM_MOUSEWHEEL {
                zoom(if delta > 0.0 { 0.1 } else { -0.1 });
            } else {
                con(|a| {
                    let alto = a.alto_linea();
                    let d = a.doc();
                    if msg == WM_MOUSEHWHEEL || shift {
                        d.scroll_x += (if msg == WM_MOUSEHWHEEL { delta } else { -delta }) * alto * 4.0;
                    } else {
                        d.scroll -= delta * alto * 3.0;
                    }
                });
                pintar();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let foco = con(|a| a.foco.clone()).unwrap_or(Foco::Texto);
            if foco != Foco::Texto {
                if c >= 32 || c == 8 || c == 127 {
                    con(|a| {
                        a.campo.caracter(c);
                        a.cursor_vis = true;
                        guardar_campo(a);
                    });
                    pintar();
                }
                return LRESULT(0);
            }
            // Control+letra llega como caracter < 32: lo manejan las teclas.
            if c >= 32 && c != 127 {
                if let Some(ch) = char::from_u32(c) {
                    con(|a| a.doc().texto.escribir(&ch.to_string()));
                    tras_cambio();
                }
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => DefWindowProcW(hwnd, msg, wp, lp),
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            let ctrl = abajo(VK_CONTROL);
            let shift = abajo(VK_SHIFT);
            // Atajos que valen en cualquier foco.
            match vk {
                VK_N if ctrl => {
                    nueva();
                    return LRESULT(0);
                }
                VK_O if ctrl => {
                    if let Some(r) = dialogo(false, None) {
                        crate::explorador::biblioteca::registrar(&r);
                        abrir(r);
                    }
                    return LRESULT(0);
                }
                VK_S if ctrl => {
                    let i = con(|a| a.activa).unwrap_or(0);
                    guardar(i, shift);
                    return LRESULT(0);
                }
                VK_W | VK_F4 if ctrl => {
                    let i = con(|a| a.activa).unwrap_or(0);
                    cerrar_pestana(i);
                    return LRESULT(0);
                }
                VK_TAB if ctrl => {
                    con(|a| {
                        guardar_campo(a);
                        let n = a.docs.len();
                        a.activa = if shift { (a.activa + n - 1) % n } else { (a.activa + 1) % n };
                    });
                    titulo();
                    pintar();
                    return LRESULT(0);
                }
                VK_F if ctrl => {
                    abrir_buscador(false);
                    return LRESULT(0);
                }
                VK_H if ctrl => {
                    abrir_buscador(true);
                    return LRESULT(0);
                }
                VK_G if ctrl => {
                    con(|a| enfocar(a, Foco::IrA));
                    pintar();
                    return LRESULT(0);
                }
                VK_F3 => {
                    buscar_siguiente(!shift);
                    return LRESULT(0);
                }
                VK_OEM_PLUS | VK_ADD if ctrl => {
                    zoom(0.1);
                    return LRESULT(0);
                }
                VK_OEM_MINUS | VK_SUBTRACT if ctrl => {
                    zoom(-0.1);
                    return LRESULT(0);
                }
                VK_0 | VK_NUMPAD0 if ctrl => {
                    zoom(0.0);
                    return LRESULT(0);
                }
                _ => {}
            }
            let foco = con(|a| a.foco.clone()).unwrap_or(Foco::Texto);
            if foco != Foco::Texto {
                match vk {
                    VK_ESCAPE => {
                        con(|a| {
                            guardar_campo(a);
                            if a.foco != Foco::IrA {
                                a.buscador = None;
                            }
                            a.foco = Foco::Texto;
                        });
                        pintar();
                    }
                    VK_TAB if foco != Foco::IrA => {
                        con(|a| {
                            if a.buscador == Some(true) {
                                let f = if a.foco == Foco::Buscar { Foco::Reemplazar } else { Foco::Buscar };
                                enfocar(a, f);
                            }
                        });
                        pintar();
                    }
                    VK_RETURN => match foco {
                        Foco::Buscar => buscar_siguiente(!shift),
                        Foco::Reemplazar if ctrl => reemplazar_todo(),
                        Foco::Reemplazar => reemplazar_uno(),
                        Foco::IrA => {
                            con(|a| {
                                if let Ok(n) = a.campo.texto.trim().parse::<usize>() {
                                    let d = a.doc();
                                    let p = d.texto.limitar(Pos::new(n.saturating_sub(1), 0));
                                    d.texto.ir(p, false);
                                }
                                a.foco = Foco::Texto;
                                asegurar_cursor(a);
                            });
                            pintar();
                        }
                        Foco::Texto => {}
                    },
                    _ => {
                        let cambio = con(|a| {
                            a.cursor_vis = true;
                            let r = a.campo.tecla(vk, ctrl, shift, hwnd).0;
                            guardar_campo(a);
                            r
                        })
                        .unwrap_or(false);
                        if cambio {
                            pintar();
                        }
                    }
                }
                return LRESULT(0);
            }
            let filas = con(|a| lineas_visibles(a) as i32).unwrap_or(20);
            let mover = |m: Mov| {
                con(|a| a.doc().texto.mover(m, shift, ctrl));
                tras_cambio();
            };
            match vk {
                VK_LEFT => mover(Mov::Izq),
                VK_RIGHT => mover(Mov::Der),
                VK_UP if ctrl => {
                    con(|a| {
                        let al = a.alto_linea();
                        a.doc().scroll -= al;
                    });
                    pintar();
                }
                VK_DOWN if ctrl => {
                    con(|a| {
                        let al = a.alto_linea();
                        a.doc().scroll += al;
                    });
                    pintar();
                }
                VK_UP => mover(Mov::Arriba),
                VK_DOWN => mover(Mov::Abajo),
                VK_HOME if ctrl => mover(Mov::DocInicio),
                VK_END if ctrl => mover(Mov::DocFin),
                VK_HOME => mover(Mov::Inicio),
                VK_END => mover(Mov::Fin),
                VK_PRIOR => {
                    con(|a| {
                        let al = a.alto_linea();
                        a.doc().scroll -= al * filas as f32;
                    });
                    mover(Mov::Lineas(-filas));
                }
                VK_NEXT => {
                    con(|a| {
                        let al = a.alto_linea();
                        a.doc().scroll += al * filas as f32;
                    });
                    mover(Mov::Lineas(filas));
                }
                VK_BACK => {
                    con(|a| a.doc().texto.borrar(true, ctrl));
                    tras_cambio();
                }
                VK_DELETE => {
                    con(|a| a.doc().texto.borrar(false, ctrl));
                    tras_cambio();
                }
                VK_RETURN => {
                    con(|a| a.doc().texto.nueva_linea());
                    tras_cambio();
                }
                VK_TAB => {
                    con(|a| {
                        let multi = a.d().texto.seleccion().map(|(s0, s1)| s1.l > s0.l).unwrap_or(false);
                        if shift || multi {
                            let u = if a.cfg.notas.espacios { a.unidad_tab() } else { " ".repeat(a.cfg.notas.tab.clamp(1, 16) as usize) };
                            a.doc().texto.sangrar(shift, &u);
                        } else {
                            let u = a.unidad_tab();
                            a.doc().texto.escribir(&u);
                        }
                    });
                    tras_cambio();
                }
                VK_A if ctrl => {
                    con(|a| a.doc().texto.seleccionar_todo());
                    pintar();
                }
                VK_Z if ctrl && shift => accion_menu(2),
                VK_Z if ctrl => accion_menu(1),
                VK_Y if ctrl => accion_menu(2),
                VK_C | VK_INSERT if ctrl => copiar(false),
                VK_X if ctrl => copiar(true),
                VK_V if ctrl => pegar(),
                VK_INSERT if shift => pegar(),
                VK_D if ctrl => {
                    // Duplica la linea (o lo seleccionado).
                    con(|a| {
                        let d = a.doc();
                        let sel = d.texto.seleccionado();
                        if sel.is_empty() {
                            let l = d.texto.cursor.l;
                            let t = d.texto.lineas[l].clone();
                            let c = d.texto.cursor.c;
                            let fin = d.texto.largo(l);
                            d.texto.reemplazar(Pos::new(l, fin), Pos::new(l, fin), &format!("\n{t}"), false);
                            d.texto.ir(Pos::new(l + 1, c), false);
                        } else if let Some((_, s1)) = d.texto.seleccion() {
                            d.texto.reemplazar(s1, s1, &sel, false);
                        }
                    });
                    tras_cambio();
                }
                VK_F5 => accion_menu(11),
                VK_ESCAPE => {
                    con(|a| {
                        if a.buscador.is_some() {
                            a.buscador = None;
                        } else {
                            let c = a.d().texto.cursor;
                            a.doc().texto.ir(c, false);
                        }
                    });
                    pintar();
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Como el Bloc de notas de Windows 11: no pregunta, guarda la sesion
            // (incluido el texto sin guardar) y todo vuelve al abrir.
            guardar_sesion();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_ENDSESSION => {
            guardar_sesion();
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

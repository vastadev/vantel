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
const MENU: f32 = 36.0;
const BUSCADOR: f32 = 44.0;
const ESTADO: f32 = 28.0;
const BOTON_VENTANA: f32 = 46.0;
const FUENTE: &str = "Cascadia Mono";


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
    Comandos,
    /// Menu desplegable de la barra (0 Archivo, 1 Editar, 2 Ver, 3 Formato, 4 Insertar).
    Menu(u8),
    /// Boton de formato rapido: id de accion de `accion_menu`.
    Formato(i32),
    Ajustes,
    /// Cambia entre vista con formato y texto/codigo.
    Visual,
    /// Celda del selector de tabla (filas, columnas), desde 1.
    Celda(usize, usize),
    /// Abre un menu visual (0 tabla, 1 estilo, 2 lista).
    Desplegar(u8),
    /// Opcion de un menu visual (menu, indice).
    Opcion(u8, usize),
}

struct Doc {
    texto: Texto,
    ruta: Option<PathBuf>,
    codif: Codif,
    crlf: bool,
    numero: usize,
    scroll: f32,
    scroll_x: f32,
    /// Resaltado elegido a mano: None = segun la extension.
    lengua: Option<super::color::Lenguaje>,
    /// Es una nota rapida de la barra (Some(None): nueva, todavia sin id). Se guarda sola.
    rapida: Option<Option<u64>>,
}

impl Doc {
    fn nombre(&self) -> String {
        if self.rapida.is_some() {
            let t = self.texto.lineas.iter().map(|l| l.trim().trim_start_matches(['#', ' '])).find(|l| !l.is_empty());
            return t.map(|l| crate::portapapeles::vista(l, 28)).unwrap_or_else(|| crate::i18n::tr("Nota rápida").into());
        }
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
    /// Globo con el nombre del boton bajo el mouse.
    globo: crate::globo::Estado,
    cursor_vis: bool,
    seleccionando: bool,
    /// Ultimo clic (momento, posicion) para doble y triple clic.
    ultimo_clic: Option<(Instant, Pos, u8)>,
    aviso: Option<(String, Instant)>,
    /// Vista con formato: el Markdown se ve como negrita, titulos... (sin las marcas).
    visual: bool,
    /// Lineas que son codigo (bloques ``` o detectado solo): (es la linea de marca, lenguaje).
    mapa_codigo: Vec<Option<(bool, super::color::Lenguaje)>>,
    /// Menu visual abierto bajo la barra: 0 tabla, 1 estilo, 2 lista.
    popup: Option<u8>,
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
                crate::apps::al_frente(otra);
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
            hIcon: LoadIconW(hinst, PCWSTR(3 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW | WS_EX_ACCEPTFILES, CLASE, crate::i18n::w("Vantel Notas"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 980, 720, None, None, hinst, None) else {
            return;
        };
        let dpi = crate::aspecto::dpi(hwnd);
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
            if let Some(id) = p.rapida {
                // Su texto es el de ahora, que pudo cambiar en la barra. Borrada alla, no vuelve.
                if ruta.is_none() {
                    docs.extend(crate::notas::rapidas().iter().find(|n| n.id == id).map(doc_rapido));
                }
                continue;
            }
            // Abierta para un archivo: no vuelven las notas ya guardadas de la vez anterior, solo
            // las que tienen texto sin guardar (para no perderlo).
            if ruta.is_some() && p.texto.is_none() {
                continue;
            }
            let mut d = match (&p.texto, &p.ruta) {
                (Some(t), r) => Doc { texto: Texto::desde(t), ruta: r.as_ref().map(PathBuf::from), codif: p.codif, crlf: p.crlf, numero: p.numero, scroll: 0.0, scroll_x: 0.0, lengua: None, rapida: None },
                (None, Some(r)) => match archivo::leer(std::path::Path::new(r)) {
                    Ok(l) => Doc { texto: Texto::desde(&texto_leido(&l.texto, std::path::Path::new(r))), ruta: Some(PathBuf::from(r)), codif: l.codif, crlf: l.fin == "\r\n", numero: 0, scroll: 0.0, scroll_x: 0.0, lengua: None, rapida: None },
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
                globo: Default::default(),
                visual: true,
                popup: None,
                mapa_codigo: Vec::new(),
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
        crate::apps::al_frente(hwnd);
        crate::aspecto::seguir_ventana(hwnd);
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
            .filter(|d| d.rapida != Some(None))
            .map(|d| {
                let sin_guardar = d.rapida.is_none() && (d.ruta.is_none() || d.texto.modificado());
                PestanaGuardada {
                    ruta: d.ruta.as_ref().map(|r| r.display().to_string()),
                    texto: if sin_guardar { Some(d.texto.a_string("\n")) } else { None },
                    codif: d.codif,
                    crlf: d.crlf,
                    linea: d.texto.cursor.l,
                    col: d.texto.cursor.c,
                    numero: d.numero,
                    rapida: d.rapida.flatten(),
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

fn doc_rapido(n: &crate::notas::Nota) -> Doc {
    Doc { texto: Texto::desde(&n.texto), ruta: None, codif: Codif::Utf8, crlf: true, numero: 0, scroll: 0.0, scroll_x: 0.0, lengua: Some(super::color::Lenguaje::Markdown), rapida: Some(Some(n.id)) }
}

/// Abre una nota rapida en su pestana (None: una nueva).
fn abrir_rapida(id: Option<u64>) {
    let d = match id {
        Some(id) => crate::notas::rapidas().iter().find(|n| n.id == id).map(doc_rapido),
        None => Some(Doc { rapida: Some(None), ..doc_rapido(&Default::default()) }),
    };
    con(|a| {
        if let Some(i) = id.and_then(|id| a.docs.iter().position(|d| d.rapida == Some(Some(id)))) {
            a.activa = i;
        } else if let Some(d) = d {
            a.docs.push(d);
            a.activa = a.docs.len() - 1;
        }
        a.foco = Foco::Texto;
    });
    titulo();
    pintar();
}

/// Las notas rapidas se guardan solas, y toman lo que se haya cambiado en la barra. `tambien`: las que
/// se estan editando.
fn sincronizar_rapidas() {
    let hay = con(|a| a.docs.iter().any(|d| d.rapida.is_some())).unwrap_or(false);
    if !hay {
        return;
    }
    let ahora = crate::notas::rapidas();
    let cambio = con(|a| {
        let mut cambio = false;
        for d in a.docs.iter_mut() {
            let Some(id) = d.rapida else { continue };
            if d.texto.modificado() {
                d.rapida = Some(crate::notas::guardar_rapida(id, &d.texto.a_string("\n")));
                d.texto.marcar_guardado();
                cambio = true;
            } else if let Some(n) = ahora.iter().find(|n| Some(n.id) == id && n.texto != d.texto.a_string("\n")) {
                let c = d.texto.cursor;
                d.texto = Texto::desde(&n.texto);
                let c = d.texto.limitar(c);
                d.texto.ir(c, false);
                cambio = true;
            }
        }
        cambio
    });
    if cambio == Some(true) {
        titulo();
        pintar();
    }
}

fn titulo() {
    con(|a| {
        let d = a.d();
        let t = format!("{}{} — {}", if d.texto.modificado() { "• " } else { "" }, d.nombre(), crate::i18n::tr("Vantel Notas"));
        unsafe {
            let _ = SetWindowTextW(a.hwnd, &HSTRING::from(t));
        }
    });
}

fn nueva() {
    con(|a| {
        let n = a.siguiente_numero();
        a.docs.push(Doc { texto: Texto::default(), ruta: None, codif: Codif::Utf8, crlf: true, numero: n, scroll: 0.0, scroll_x: 0.0, lengua: None, rapida: None });
        a.activa = a.docs.len() - 1;
        a.foco = Foco::Texto;
    });
    titulo();
    pintar();
}

/// El texto de un archivo como se muestra: en Markdown, las tablas con sus columnas alineadas para
/// que calcen con la cuadricula. El archivo no cambia hasta que se guarde.
fn texto_leido(t: &str, ruta: &std::path::Path) -> String {
    let md = ruta.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown"));
    if md && t.contains('|') { super::md::alinear_tablas(t) } else { t.to_string() }
}

/// Lo que mando otra app de Vantel, en una pestana nueva y sin guardar.
fn recibir(p: crate::enviar::Paquete) {
    let vacia = con(|a| a.docs.get(a.activa).is_some_and(|d| d.ruta.is_none() && d.texto.letras() == 0)).unwrap_or(false);
    if !vacia {
        nueva();
    }
    let t = match (p.titulo.is_empty(), p.texto.is_empty()) {
        (true, _) => p.texto,
        (_, true) => p.titulo,
        _ => format!("{}\n\n{}", p.titulo, p.texto),
    };
    con(|a| a.doc().texto.escribir(&t.replace("\r\n", "\n")));
    tras_cambio();
    titulo();
    pintar();
}

/// Lo elegido, o la nota entera si no hay nada elegido, para «Enviar a…».
fn para_enviar() -> crate::enviar::Paquete {
    con(|a| {
        let d = a.d();
        let s = d.texto.seleccionado();
        let nombre = d.ruta.as_ref().and_then(|r| r.file_stem()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if s.trim().is_empty() { crate::enviar::Paquete::texto(&nombre, &d.texto.lineas.join("\n")) } else { crate::enviar::Paquete::texto("", &s) }
    })
    .unwrap_or_default()
}

/// Atiende un menu: un destino de «Enviar a…» o una accion de siempre.
fn elegir_menu(id: i32, p: &crate::enviar::Paquete) {
    match crate::enviar::elegido(id, p) {
        Some(true) => {}
        Some(false) => {
            con(|a| avisar(a, crate::i18n::tr("No se pudo enviar. Revisa que Vantel esté abierto.").into()));
            pintar();
        }
        None => accion_menu(id),
    }
}

/// Abre un archivo en una pestana (o va a la suya si ya esta abierto).
fn abrir(ruta: PathBuf) {
    if let Some(s) = ruta.to_str().filter(|s| s.starts_with(crate::enviar::PREFIJO)) {
        return match crate::enviar::de_argumento(s) {
            Some(p) => recibir(p),
            None if con(|a| a.docs.is_empty()).unwrap_or(true) => nueva(),
            None => {}
        };
    }
    if let Some(id) = ruta.to_str().and_then(|s| s.strip_prefix(crate::notas::PREFIJO)) {
        // Desde el widget: esa nota, o la primera si no dice cual.
        let id = id.parse::<u64>().ok().filter(|i| *i > 0).or_else(|| crate::notas::rapidas().first().map(|n| n.id));
        return abrir_rapida(id);
    }
    let ya = con(|a| a.docs.iter().position(|d| d.ruta.as_ref().map(|r| r.as_path() == ruta.as_path()).unwrap_or(false))).flatten();
    if let Some(i) = ya {
        con(|a| a.activa = i);
    } else {
        match archivo::leer(&ruta) {
            Ok(l) => {
                con(|a| {
                    let d = Doc { texto: Texto::desde(&texto_leido(&l.texto, &ruta)), ruta: Some(ruta.clone()), codif: l.codif, crlf: l.fin == "\r\n", numero: 0, scroll: 0.0, scroll_x: 0.0, lengua: None, rapida: None };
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
                // Abierta solo para ese archivo: sin ninguna pestana no hay nada que dibujar.
                if con(|a| a.docs.is_empty()).unwrap_or(false) {
                    nueva();
                }
                con(|a| avisar(a, crate::i18n::fmt("No se pudo abrir: {}", &[&e])));
            }
        }
    }
    titulo();
    pintar();
}

fn dialogo_vantel(h: HWND, guardar: bool, sugerido: Option<String>) -> Option<Option<PathBuf>> {
    let carpeta = con(|a| a.d().ruta.as_ref().and_then(|r| r.parent().map(|p| p.to_path_buf()))).flatten();
    crate::explorador::elegir(h, guardar, carpeta, sugerido)
}

fn dialogo(guardar: bool, sugerido: Option<String>) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    use windows::core::Interface;
    let h = con(|a| a.hwnd).unwrap_or_default();
    if let Some(r) = dialogo_vantel(h, guardar, sugerido.clone()) {
        return r;
    }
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
    guardar_ext(i, como, None)
}

/// Como `guardar`, pero sugiriendo otra extension (p. ej. "md" para Markdown).
fn guardar_ext(i: usize, como: bool, ext: Option<&str>) -> bool {
    if !como && con(|a| a.docs[i].rapida.is_some()).unwrap_or(false) {
        sincronizar_rapidas();
        con(|a| avisar(a, crate::i18n::tr("Las notas rápidas se guardan solas.").into()));
        pintar();
        return true;
    }
    let (ruta, sugerido) = con(|a| (a.docs[i].ruta.clone(), a.docs[i].nombre())).unwrap_or((None, String::new()));
    let sugerido = match ext {
        Some(e) => format!("{}.{e}", std::path::Path::new(&sugerido).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(sugerido.clone())),
        None => sugerido,
    };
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
                // Guardada como archivo deja de ser nota rapida; la de la barra queda como estaba.
                d.rapida = None;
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
    sincronizar_rapidas();
    let (mod_, nombre, hwnd, vacia) = con(|a| {
        let d = &a.docs[i];
        (d.texto.modificado(), d.nombre(), a.hwnd, d.ruta.is_none() && d.texto.letras() == 0)
    })
    .unwrap_or((false, String::new(), HWND::default(), true));
    if mod_ && !vacia {
        let r = unsafe { MessageBoxW(hwnd, &HSTRING::from(crate::i18n::fmt("¿Guardar los cambios de «{}»?", &[&nombre])), crate::i18n::w("Vantel Notas"), MB_YESNOCANCEL | MB_ICONQUESTION) };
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
        // Era la ultima pestana: se cierra Notas (queda una vacia solo para no dibujar sin documento).
        nueva();
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return true;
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
    let top = a.px(PESTANAS) + a.px(MENU) + if a.buscador.is_some() { a.px(BUSCADOR) } else { 0.0 };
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

/// Lenguaje con que se colorea la pestana activa.
fn lengua(d: &Doc) -> super::color::Lenguaje {
    d.lengua.unwrap_or_else(|| super::color::por_extension(&d.ruta.as_ref().and_then(|r| r.extension()).map(|e| e.to_string_lossy().to_string()).unwrap_or_default()))
}

/// Si la linea `l` es codigo: (es la linea de marca ``` o el nombre del lenguaje, lenguaje).
fn codigo_en(a: &App, l: usize) -> Option<(bool, super::color::Lenguaje)> {
    a.mapa_codigo.get(l).copied().flatten()
}

const NOMBRES_LENGUAJE: &[&str] = &["html", "css", "js", "javascript", "ts", "typescript", "rust", "python", "py", "sql", "json", "bash", "sh", "shell", "powershell", "ps1", "c", "cpp", "c++", "c#", "csharp", "java", "go", "php", "xml", "yaml", "yml", "toml", "kotlin", "swift", "ruby"];

fn parece_html(s: &str) -> bool {
    let s = s.trim();
    s.starts_with('<') && s.contains('>')
}

/// La linea tiene cara de codigo (para colorear sin que haga falta escribir ```).
fn parece_codigo(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    const INICIOS: &[&str] = &["fn ", "pub fn ", "let ", "const ", "var ", "function ", "import ", "from ", "def ", "class ", "return ", "#include", "public ", "private ", "if (", "for (", "while (", "}", "{", "@media", "SELECT ", "select ", "use ", "impl ", "struct ", "async ", "await ", "export ", "$", "<?php", "package "];
    parece_html(s) || s.ends_with(';') || s.ends_with('{') || s.ends_with('}') || s.ends_with("*/") || s.starts_with("//") || INICIOS.iter().any(|p| s.starts_with(p)) || s.contains(" => ") || s.contains("();") || s.contains(" = function")
}

/// Marca que lineas son codigo: bloques ``` y grupos de lineas con cara de codigo.
fn calcular_mapa_codigo(lineas: &[String]) -> Vec<Option<(bool, super::color::Lenguaje)>> {
    use super::color::{por_nombre, Lenguaje};
    let n = lineas.len();
    let mut m: Vec<Option<(bool, Lenguaje)>> = vec![None; n];
    // 1) Bloques ```lenguaje.
    let mut abierto: Option<Lenguaje> = None;
    let mut en_bloque = vec![false; n];
    for (i, s) in lineas.iter().enumerate() {
        let s = s.trim_start();
        if s.starts_with("```") {
            let lg = abierto.unwrap_or_else(|| por_nombre(&s[3..]));
            m[i] = Some((true, lg));
            en_bloque[i] = true;
            abierto = if abierto.is_some() { None } else { Some(lg) };
        } else if let Some(lg) = abierto {
            m[i] = Some((false, lg));
            en_bloque[i] = true;
        }
    }
    // 2) Grupos de lineas seguidas (sin lineas vacias) fuera de bloques y tablas.
    let mut i = 0;
    while i < n {
        if en_bloque[i] || lineas[i].trim().is_empty() || super::md::es_tabla(&lineas[i]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < n && !en_bloque[j + 1] && !lineas[j + 1].trim().is_empty() && !super::md::es_tabla(&lineas[j + 1]) && !NOMBRES_LENGUAJE.contains(&lineas[j + 1].trim().to_lowercase().as_str()) {
            j += 1;
        }
        // Un nombre de lenguaje solo en su linea ("html") y codigo debajo: es su etiqueta.
        let etiqueta = NOMBRES_LENGUAJE.contains(&lineas[i].trim().to_lowercase().as_str()) && i < j;
        let desde = if etiqueta { i + 1 } else { i };
        let grupo = &lineas[desde..=j];
        let codigo = grupo.iter().filter(|s| parece_codigo(s)).count();
        let html = grupo.iter().filter(|s| parece_html(s)).count();
        if codigo > 0 && codigo * 2 >= grupo.len() {
            let lg = if etiqueta {
                por_nombre(lineas[i].trim())
            } else if html * 2 >= codigo {
                super::color::por_extension("html")
            } else {
                por_nombre("")
            };
            if etiqueta {
                m[i] = Some((true, lg));
            }
            for k in desde..=j {
                m[k] = Some((false, lg));
            }
        }
        i = j + 1;
    }
    // Una linea en blanco entre dos lineas de codigo del mismo lenguaje tambien es codigo
    // (asi un bloque de HTML con espacios queda con un solo fondo).
    for k in 1..n.saturating_sub(1) {
        if m[k].is_none() && lineas[k].trim().is_empty() {
            if let (Some((_, a)), Some((_, b))) = (m[k - 1], m[k + 1]) {
                if a == b {
                    m[k] = Some((false, a));
                }
            }
        }
    }
    m
}

/// La vista con formato esta activa en esta pestana (texto o Markdown).
fn vista_formato(a: &App) -> bool {
    a.visual && matches!(lengua(a.d()), super::color::Lenguaje::Plano | super::color::Lenguaje::Markdown)
}

/// La linea `l` se dibuja con formato (vista visual, texto o Markdown, y sin el cursor encima).
fn con_formato(a: &App, l: usize) -> bool {
    let d = a.d();
    a.visual && matches!(lengua(d), super::color::Lenguaje::Plano | super::color::Lenguaje::Markdown) && codigo_en(a, l).is_none()
}

/// La linea `l` lista para dibujar. En una tabla, cada celda se estira hasta el ancho de su columna: los
/// espacios del texto solo calzan con letra de ancho fijo, y la letra la elige la persona.
fn layout(a: &App, f: &IDWriteTextFormat, s: &str, l: usize) -> Option<IDWriteTextLayout> {
    let lay = layout_natural(a, f, s, l)?;
    if super::md::es_tabla(s) && !super::md::es_separador(s) && con_formato(a, l) && a.d().texto.lineas.get(l).is_some_and(|x| x == s) {
        use windows::core::Interface;
        if let Ok(l1) = lay.cast::<IDWriteTextLayout1>() {
            let anchos = columnas(a, f, l);
            let b = barras(s);
            let xs: Vec<f32> = b.iter().map(|k| x_en(&lay, utf16_hasta(s, *k))).collect();
            for k in 0..b.len().saturating_sub(1) {
                let falta = anchos.get(k).copied().unwrap_or(0.0) - (xs[k + 1] - xs[k]);
                if falta > 0.05 {
                    let u = utf16_hasta(s, b[k + 1] - 1);
                    let _ = unsafe { l1.SetCharacterSpacing(0.0, falta, 0.0, DWRITE_TEXT_RANGE { startPosition: u, length: utf16_hasta(s, b[k + 1]) - u }) };
                }
            }
        }
    }
    Some(lay)
}

/// Donde estan las barras de una fila de tabla (en letras).
fn barras(s: &str) -> Vec<usize> {
    s.chars().enumerate().filter(|c| c.1 == '|').map(|c| c.0).collect()
}

fn x_en(lay: &IDWriteTextLayout, u: u32) -> f32 {
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut m = DWRITE_HIT_TEST_METRICS::default();
    unsafe {
        let _ = lay.HitTestTextPosition(u, BOOL(0), &mut x, &mut y, &mut m);
    }
    x
}

/// Ancho de cada columna de la tabla donde esta la linea `l`: el de su celda mas ancha.
fn columnas(a: &App, f: &IDWriteTextFormat, l: usize) -> std::rc::Rc<Vec<f32>> {
    use std::hash::{Hash, Hasher};
    thread_local!(static HECHAS: RefCell<std::collections::HashMap<u64, std::rc::Rc<Vec<f32>>>> = RefCell::new(Default::default()));
    let lineas = &a.d().texto.lineas;
    let (mut l0, mut l1) = (l, l);
    while l0 > 0 && super::md::es_tabla(&lineas[l0 - 1]) {
        l0 -= 1;
    }
    while l1 + 1 < lineas.len() && super::md::es_tabla(&lineas[l1 + 1]) {
        l1 += 1;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lineas[l0..=l1].hash(&mut h);
    (a.tam_letra().to_bits(), a.fuente()).hash(&mut h);
    let clave = h.finish();
    if let Some(v) = HECHAS.with(|m| m.borrow().get(&clave).cloned()) {
        return v;
    }
    let mut v: Vec<f32> = Vec::new();
    for (i, s) in lineas[l0..=l1].iter().enumerate().filter(|x| !super::md::es_separador(x.1)) {
        let Some(lay) = layout_natural(a, f, s, l0 + i) else { continue };
        let xs: Vec<f32> = barras(s).iter().map(|k| x_en(&lay, utf16_hasta(s, *k))).collect();
        for (k, p) in xs.windows(2).enumerate() {
            if v.len() <= k {
                v.push(0.0);
            }
            v[k] = v[k].max(p[1] - p[0]);
        }
    }
    let v = std::rc::Rc::new(v);
    HECHAS.with(|m| {
        let mut m = m.borrow_mut();
        // Al escribir en una tabla queda una medida por letra: no se acumulan.
        if m.len() > 64 {
            m.clear();
        }
        m.insert(clave, v.clone());
    });
    v
}

fn layout_natural(a: &App, f: &IDWriteTextFormat, s: &str, l: usize) -> Option<IDWriteTextLayout> {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let lay = a.gpu.dwrite.CreateTextLayout(&w, f, 100_000.0, a.alto_linea()).ok()?;
        let _ = lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = lay.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = lay.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = lay.SetIncrementalTabStop(a.tam_letra() * 0.6 * a.cfg.notas.tab.clamp(1, 16) as f32);
        if con_formato(a, l) {
            use super::md::Md;
            let todo = DWRITE_TEXT_RANGE { startPosition: 0, length: w.len() as u32 };
            // Las tablas van en la letra elegida en los ajustes; `layout` alinea sus columnas.
            let tabla = super::md::es_tabla(s);
            if !tabla {
                let _ = lay.SetFontFamilyName(w!("Segoe UI Variable Text"), todo);
            }
            if tabla && a.d().texto.lineas.get(l + 1).is_some_and(|x| super::md::es_separador(x)) {
                let _ = lay.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, todo);
            }
            for (c0, c1, m) in super::md::tramos(s) {
                let u0 = utf16_hasta(s, c0);
                let r = DWRITE_TEXT_RANGE { startPosition: u0, length: utf16_hasta(s, c1).saturating_sub(u0) };
                match m {
                    Md::Oculto => {
                        let _ = lay.SetFontSize(0.01, r);
                    }
                    Md::Negrita => {
                        let _ = lay.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, r);
                    }
                    Md::Cursiva => {
                        let _ = lay.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, r);
                    }
                    Md::Tachado => {
                        let _ = lay.SetStrikethrough(true, r);
                    }
                    Md::Subrayado | Md::Enlace => {
                        let _ = lay.SetUnderline(true, r);
                    }
                    Md::Codigo => {
                        let _ = lay.SetFontFamilyName(&HSTRING::from(a.fuente()), r);
                    }
                    Md::Titulo(n) => {
                        let _ = lay.SetFontWeight(if n <= 2 { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_SEMI_BOLD }, r);
                        let _ = lay.SetFontSize(a.tam_letra() * [1.45, 1.25, 1.1, 1.0, 1.0, 1.0][(n as usize - 1).min(5)], r);
                    }
                    Md::Casilla(_) => {
                        // La marca "- [ ] " se reemplaza por una casilla dibujada. Ocupa siempre lo mismo:
                        // «[x]» es mas ancha que «[ ]» y las tareas quedaban corridas.
                        use windows::core::Interface;
                        if let Ok(l1) = lay.cast::<IDWriteTextLayout1>() {
                            let natural = x_en(&lay, u0 + r.length) - x_en(&lay, u0);
                            let _ = l1.SetCharacterSpacing(0.0, (a.tam_letra() * 1.45 - natural) / r.length.max(1) as f32, 0.0, r);
                        }
                    }
                    Md::Destacado | Md::Vineta | Md::Numero => {}
                }
            }
        }
        Some(lay)
    }
}

/// X (desde el borde izquierdo del texto) de la letra `c` de una linea.
fn x_de(a: &App, f: &IDWriteTextFormat, linea: &str, c: usize) -> f32 {
    if c == 0 {
        return 0.0;
    }
    let Some(l) = layout(a, f, linea, a.d().texto.cursor.l) else { return 0.0 };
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
    // La linea «| --- |» no se ve: es la mitad de abajo del encabezado.
    let l = if l > 0 && con_formato(a, l) && super::md::es_separador(&d.texto.lineas[l]) && super::md::es_tabla(&d.texto.lineas[l - 1]) { l - 1 } else { l };
    let linea = &d.texto.lineas[l];
    let Some(f) = a.formato() else { return Pos::new(l, 0) };
    let Some(lay) = layout(a, &f, linea, l) else { return Pos::new(l, 0) };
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
    a.mapa_codigo = if vista_formato(a) { calcular_mapa_codigo(&a.d().texto.lineas) } else { Vec::new() };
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
    let tinta = if claro { rgba(0.07, 0.08, 0.09, 1.0) } else { rgba(0.93, 0.94, 0.96, 1.0) };
    let barra = if claro { rgba(0.95, 0.955, 0.96, 0.80) } else { rgba(0.10, 0.11, 0.115, 0.80) };
    let papel = if claro { rgba(1.0, 1.0, 1.0, 0.92) } else { rgba(0.13, 0.14, 0.145, 0.94) };
    let (tinta, barra, papel) = if tm.refinado {
        (tm.texto, D2D1_COLOR_F { a: 0.9, ..tm.panel_abajo }, crate::tema::lleno(if claro { tm.tarjeta.unwrap_or(papel) } else { tm.panel_arriba }))
    } else {
        (tinta, barra, papel)
    };
    let acento = tm.acento;
    let t = |x: f32| con_a(tinta, x);
    let dpi = a.dpi;
    let px = |x: f32| x * dpi;
    let fuente_ui = crate::tema::letra(&a.cfg.barra.estilo, &a.cfg.barra.fuente);
    let f_ui = render::text_format(&a.gpu.dwrite, &fuente_ui, px(12.5), false).ok();
    let f_sim = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(10.0), false).ok();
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
        // Letras mas firmes (mas contraste) que el gris suave de siempre: se lee como un editor.
        if let Ok(p) = a.gpu.dwrite.CreateCustomRenderingParams(1.8, 1.6, 0.0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC) {
            dc.SetTextRenderingParams(&p);
        }
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));

        // ---- Pestanas ----
        let alto_p = px(PESTANAS);
        caja(&dc, rect(0.0, 0.0, wf, alto_p), 0.0, D2D1_COLOR_F { a: 1.0, ..barra });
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
                caja(&dc, rect(r.left, r.top, r.right, r.bottom + px(8.0)), px(crate::caracter::radio(8.0)), papel);
            } else if hover == Some(Zona::Pestana(i)) || hover == Some(Zona::CerrarPestana(i)) {
                caja(&dc, rect(r.left, r.top, r.right, r.bottom - px(4.0)), px(crate::caracter::radio(6.0)), t(0.06));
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
            caja(&dc, rn, px(crate::caracter::radio(6.0)), t(0.08));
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
        // Menus sobre el cromo y el texto en una hoja flotante con borde de un pelo: el papel es
        // lo unico que pide atencion.
        let rm = rect(0.0, alto_p, wf, alto_p + px(MENU));
        caja(&dc, rect(0.0, alto_p, wf, hf), 0.0, D2D1_COLOR_F { a: 1.0, ..barra });
        let hoja = rect(px(8.0), rm.bottom, wf - px(8.0), hf - px(ESTADO));
        if !claro {
            caja(&dc, rect(hoja.left, hoja.top + px(1.0), hoja.right, hoja.bottom + px(2.0)), px(crate::caracter::radio(12.0)), rgba(0.0, 0.0, 0.0, 0.25));
        }
        caja(&dc, hoja, px(crate::caracter::radio(12.0)), D2D1_COLOR_F { a: 1.0, ..papel });
        borde_fino(&dc, hoja, px(crate::caracter::radio(12.0)), t(if claro { 0.10 } else { 0.08 }), px(1.0));
        {
            let mut x = px(8.0);
            let boton = |dc: &ID2D1DeviceContext, zonas: &mut Vec<(Zona, D2D_RECT_F)>, z: Zona, w: f32, x: f32| -> D2D_RECT_F {
                let r = rect(x, rm.top + px(5.0), x + w, rm.bottom - px(5.0));
                if hover.as_ref() == Some(&z) {
                    caja(dc, r, px(crate::caracter::radio(6.0)), t(0.08));
                }
                zonas.push((z, r));
                r
            };
            for (k, nombre) in [crate::i18n::tr("Archivo"), crate::i18n::tr("Editar"), crate::i18n::tr("Ver"), crate::i18n::tr("Formato"), crate::i18n::tr("Insertar")].iter().enumerate() {
                let s = crate::i18n::tr(nombre);
                let w = f_ui.as_ref().map(|f| render::medir(&a.gpu.dwrite, f, s)).unwrap_or(50.0) + px(20.0);
                let r = boton(&dc, &mut zonas, Zona::Menu(k as u8), w, x);
                if let Some(f) = f_ui.as_ref() {
                    render::draw_text(&dc, f, s, r, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                x = r.right + px(2.0);
            }
            x += px(8.0);
            caja(&dc, rect(x, rm.top + px(10.0), x + px(1.0), rm.bottom - px(10.0)), 0.0, t(0.12));
            x += px(9.0);
            let f_neg = render::text_format(&a.gpu.dwrite, &fuente_ui, px(13.0), true).ok();
            let f_ico = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(14.0), false).ok();
            let f_chev = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(9.0), false).ok();
            // Lo que hay bajo el cursor: los botones se marcan solos (como en Pages o Notas de Apple).
            let (estilos, nivel) = {
                let tx = &a.d().texto;
                let lin = &tx.lineas[tx.cursor.l];
                (super::md::estilos_en(lin, tx.cursor.c), super::md::nivel(lin))
            };
            let activo = |m: super::md::Md| estilos.contains(&m);
            if a.visual {
                // Estilo de parrafo: muestra el actual y abre la lista con vista previa.
                let nombre_est = match nivel {
                    1 => crate::i18n::tr("Título"),
                    2 => crate::i18n::tr("Subtítulo"),
                    3 => crate::i18n::tr("Encabezado"),
                    0 => crate::i18n::tr("Cuerpo"),
                    _ => crate::i18n::tr("Sección"),
                };
                let w = px(118.0);
                let r = boton(&dc, &mut zonas, Zona::Desplegar(1), w, x);
                caja(&dc, r, px(crate::caracter::radio(6.0)), if a.popup == Some(1) { t(0.12) } else { t(0.05) });
                if let Some(f) = f_ui.as_ref() {
                    render::draw_text(&dc, f, nombre_est, rect(r.left + px(10.0), r.top, r.right - px(20.0), r.bottom), t(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if let Some(f) = f_chev.as_ref() {
                    render::draw_text(&dc, f, "\u{E70D}", rect(r.right - px(22.0), r.top, r.right - px(6.0), r.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                x = r.right + px(4.0);
            }
            // (zona, icono, texto, marcado, separador antes)
            let lista_on = estilos.iter().any(|m| matches!(m, super::md::Md::Vineta | super::md::Md::Numero | super::md::Md::Casilla(_)));
            let botones: Vec<(Zona, &str, bool, bool)> = vec![
                (Zona::Desplegar(2), "\u{E8FD}", lista_on, false),
                (Zona::Formato(30), "\u{E8DD}", activo(super::md::Md::Negrita), true),
                (Zona::Formato(31), "\u{E8DB}", activo(super::md::Md::Cursiva), false),
                (Zona::Formato(33), "\u{E8DC}", activo(super::md::Md::Subrayado), false),
                (Zona::Formato(32), "\u{EDE0}", activo(super::md::Md::Tachado), false),
                (Zona::Formato(34), "\u{E7E6}", activo(super::md::Md::Destacado), false),
                (Zona::Formato(35), "\u{E71B}", activo(super::md::Md::Enlace), true),
                (Zona::Desplegar(0), "\u{E80A}", false, false),
            ];
            for (z, ico, on, sep) in botones {
                if sep {
                    x += px(6.0);
                    caja(&dc, rect(x, rm.top + px(10.0), x + px(1.0), rm.bottom - px(10.0)), 0.0, t(0.12));
                    x += px(7.0);
                }
                let desplegable = matches!(z, Zona::Desplegar(_));
                let w = if desplegable { px(44.0) } else { px(32.0) };
                if x + w > wf - px(200.0) {
                    break;
                }
                let abierto = matches!(z, Zona::Desplegar(k) if a.popup == Some(k));
                let r = boton(&dc, &mut zonas, z, w, x);
                if on || abierto {
                    caja(&dc, r, px(crate::caracter::radio(6.0)), if on { con_a(acento, 0.22) } else { t(0.12) });
                }
                let col = if on { acento } else { t(0.85) };
                if let Some(f) = f_ico.as_ref() {
                    render::draw_text(&dc, f, ico, rect(r.left, r.top, if desplegable { r.right - px(12.0) } else { r.right }, r.bottom), col, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                if desplegable {
                    if let Some(f) = f_chev.as_ref() {
                        render::draw_text(&dc, f, "\u{E70D}", rect(r.right - px(16.0), r.top, r.right - px(2.0), r.bottom), t(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
                x = r.right + px(2.0);
            }
            let _ = &f_neg;
            // Vista: con formato o texto/codigo.
            let s_vis = if a.visual { crate::i18n::tr("Vista: formato") } else { crate::i18n::tr("Vista: texto") };
            let w_vis = f_ui.as_ref().map(|f| render::medir(&a.gpu.dwrite, f, s_vis)).unwrap_or(90.0) + px(40.0);
            let rv = boton(&dc, &mut zonas, Zona::Visual, w_vis, wf - px(48.0) - w_vis);
            caja(&dc, rv, px(crate::caracter::radio(6.0)), if a.visual { con_a(acento, 0.22) } else { t(0.06) });
            if let Some(f) = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(13.0), false).ok() {
                render::draw_text(&dc, &f, if a.visual { "\u{E8D2}" } else { "\u{E943}" }, rect(rv.left + px(4.0), rv.top, rv.left + px(28.0), rv.bottom), t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            if let Some(f) = f_ui.as_ref() {
                render::draw_text(&dc, f, s_vis, rect(rv.left + px(28.0), rv.top, rv.right - px(6.0), rv.bottom), t(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            // Ajustes de Notas, a la derecha.
            let r = boton(&dc, &mut zonas, Zona::Ajustes, px(32.0), wf - px(42.0));
            if let Some(f) = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(14.0), false).ok() {
                render::draw_text(&dc, &f, "\u{E713}", r, t(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
        let top_papel = rm.bottom;

        // ---- Buscador ----
        if let Some(con_reemp) = a.buscador {
            let y0 = top_papel;
            let rb = rect(0.0, y0, wf, y0 + px(BUSCADOR));
            caja(&dc, rect(0.0, rb.bottom - px(1.0), wf, rb.bottom), 0.0, t(0.08));
            let mut x = px(12.0);
            let ancho_c = px(240.0);
            for (z, f, texto, ph) in [(Zona::Buscar, Foco::Buscar, a.busq.clone(), crate::i18n::tr("Buscar")), (Zona::Reemplazar, Foco::Reemplazar, a.reemp.clone(), crate::i18n::tr("Reemplazar por"))] {
                if z == Zona::Reemplazar && !con_reemp {
                    continue;
                }
                let r = rect(x, y0 + px(7.0), x + ancho_c, rb.bottom - px(7.0));
                caja(&dc, r, px(crate::caracter::radio(6.0)), t(if a.foco == f { 0.12 } else { 0.06 }));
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
                    caja(dc, r, px(crate::caracter::radio(6.0)), con_a(acento, 0.3));
                } else if hover.as_ref() == Some(&z) {
                    caja(dc, r, px(crate::caracter::radio(6.0)), t(0.08));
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
                    caja(&dc, r, px(crate::caracter::radio(6.0)), t(0.08));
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
                caja(&dc, rc, px(crate::caracter::radio(6.0)), t(0.08));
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
            let br_txt = dc.CreateSolidColorBrush(&tinta, None).ok();
            // Colores de sintaxis segun la extension del archivo.
            let lg = lengua(d);
            let transparente = dc.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.0), None).ok();
            let br_acento = dc.CreateSolidColorBrush(&acento, None).ok();
            let clases = [
                super::color::Clase::Clave,
                super::color::Clase::Tipo,
                super::color::Clase::Texto,
                super::color::Clase::Numero,
                super::color::Clase::Comentario,
                super::color::Clase::Funcion,
                super::color::Clase::Simbolo,
                super::color::Clase::Titulo,
                super::color::Clase::Enlace,
            ];
            let pinceles: Vec<Option<ID2D1SolidColorBrush>> = clases.iter().map(|cl| dc.CreateSolidColorBrush(&crate::explorador::iconos::color(super::color::rgb(*cl, claro), 1.0), None).ok()).collect();
            let ancho_tab = a.tam_letra() * 0.6 * a.cfg.notas.tab.clamp(1, 16) as f32;
            for l in primera..ultima {
                let y = ar.top + l as f32 * alto - d.scroll;
                let linea = &d.texto.lineas[l];
                // Linea del cursor marcada apenas.
                if l == cursor.l && sel.is_none() && a.foco == Foco::Texto {
                    caja(&dc, rect(ar.left, y, ar.right, y + alto), 0.0, t(0.06));
                }
                // Numero de linea.
                let col_num = if l == cursor.l { acento } else { t(0.30) };
                render::draw_text(&dc, fnum, &(l + 1).to_string(), rect(0.0, y, ar.left - px(14.0), y + alto), col_num, DWRITE_TEXT_ALIGNMENT_TRAILING);
                // Guias de sangria (una raya fina por nivel).
                let sangria: f32 = linea.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { ancho_tab } else { a.tam_letra() * 0.6 }).sum();
                let mut gx = ancho_tab;
                while gx < sangria - 1.0 {
                    caja(&dc, rect((x_txt + gx).round(), y, (x_txt + gx).round() + px(1.0), y + alto), 0.0, t(0.07));
                    gx += ancho_tab;
                }
                let lay = layout(a, f, linea, l);
                let formato = con_formato(a, l);
                // El encabezado de una tabla ocupa tambien la linea «| --- |»: su texto va al centro de las dos.
                let dy = if formato && super::md::es_tabla(linea) && d.texto.lineas.get(l + 1).is_some_and(|x| super::md::es_separador(x)) { (alto / 2.0).round() } else { 0.0 };
                if let (true, Some(lay)) = (formato, lay.as_ref()) {
                    for (c0, c1, m) in super::md::tramos(linea) {
                        let u0 = utf16_hasta(linea, c0);
                        let r = DWRITE_TEXT_RANGE { startPosition: u0, length: utf16_hasta(linea, c1).saturating_sub(u0) };
                        let b = match m {
                            super::md::Md::Oculto => transparente.as_ref(),
                            super::md::Md::Vineta | super::md::Md::Casilla(_) => transparente.as_ref(),
                            super::md::Md::Numero => br_acento.as_ref(),
                            super::md::Md::Enlace => pinceles.get(8).and_then(|p| p.as_ref()),
                            _ => None,
                        };
                        if let Some(b) = b {
                            let _ = lay.SetDrawingEffect(b, r);
                        }
                        // `codigo` en linea: con colores de sintaxis por dentro.
                        if m == super::md::Md::Codigo {
                            let sub: String = linea.chars().skip(c0).take(c1 - c0).collect();
                            for (k0, k1, cl) in super::color::colorear(&sub, super::color::por_nombre("")) {
                                let k = clases.iter().position(|x| *x == cl).unwrap_or(0);
                                if let Some(Some(bb)) = pinceles.get(k) {
                                    let u0 = utf16_hasta(linea, c0 + k0);
                                    let _ = lay.SetDrawingEffect(bb, DWRITE_TEXT_RANGE { startPosition: u0, length: utf16_hasta(linea, c0 + k1).saturating_sub(u0) });
                                }
                            }
                        }
                    }
                } else if let Some(lay) = lay.as_ref() {
                    let bloque = if vista_formato(a) { codigo_en(a, l) } else { None };
                    let lg_l = match bloque {
                        Some((true, _)) => super::color::Lenguaje::Plano,
                        Some((false, x)) => x,
                        None => lg,
                    };
                    if bloque.is_some() {
                        // Fondo del bloque de codigo; la linea ``` va tenue.
                        caja(&dc, rect(ar.left - px(2.0), y, ar.right - px(12.0), y + alto), 0.0, t(0.045));
                        if let (Some((true, _)), Some(b)) = (bloque, pinceles.get(4).and_then(|p| p.as_ref())) {
                            let _ = lay.SetDrawingEffect(b, DWRITE_TEXT_RANGE { startPosition: 0, length: linea.encode_utf16().count() as u32 });
                        }
                    }
                    for (c0, c1, cl) in super::color::colorear(linea, lg_l) {
                        let k = clases.iter().position(|x| *x == cl).unwrap_or(0);
                        if let Some(Some(b)) = pinceles.get(k) {
                            let u0 = utf16_hasta(linea, c0);
                            let u1 = utf16_hasta(linea, c1);
                            if u1 > u0 {
                                let _ = lay.SetDrawingEffect(b, DWRITE_TEXT_RANGE { startPosition: u0, length: u1 - u0 });
                                if cl == super::color::Clase::Comentario {
                                    let _ = lay.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, DWRITE_TEXT_RANGE { startPosition: u0, length: u1 - u0 });
                                }
                                if cl == super::color::Clase::Titulo {
                                    let _ = lay.SetFontWeight(DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_RANGE { startPosition: u0, length: u1 - u0 });
                                }
                            }
                        }
                    }
                }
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
                if formato && super::md::es_tabla(linea) {
                    // Tabla: las barras y la linea "| --- |" no se ven; se dibuja la cuadricula.
                    if let Some(lay) = lay.as_ref() {
                        if let Some(b) = transparente.as_ref() {
                            let sep = super::md::es_separador(linea);
                            for (k, ch) in linea.chars().enumerate() {
                                if ch == '|' || sep {
                                    let u = utf16_hasta(linea, k);
                                    let _ = lay.SetDrawingEffect(b, DWRITE_TEXT_RANGE { startPosition: u, length: 1 });
                                }
                            }
                        }
                    }
                    // Las columnas salen del encabezado: asi filas viejas o vacias quedan en la grilla.
                    let lineas_t = &d.texto.lineas;
                    let mut l0 = l;
                    while l0 > 0 && super::md::es_tabla(&lineas_t[l0 - 1]) {
                        l0 -= 1;
                    }
                    let cab = &lineas_t[l0];
                    let lay_cab = if l0 == l { None } else { layout(a, f, cab, l0) };
                    let xs: Vec<f32> = cab
                        .chars()
                        .enumerate()
                        .filter(|(_, c)| *c == '|')
                        .map(|(k, _)| {
                            let px_de = |c: usize| -> f32 {
                                match lay_cab.as_ref() {
                                    None => xpos(c),
                                    Some(lc) => {
                                        let (mut x, mut yy) = (0.0f32, 0.0f32);
                                        let mut mm = DWRITE_HIT_TEST_METRICS::default();
                                        let _ = lc.HitTestTextPosition(utf16_hasta(cab, c), BOOL(0), &mut x, &mut yy, &mut mm);
                                        x
                                    }
                                }
                            };
                            x_txt + px_de(k) + (px_de(k + 1) - px_de(k)).min(a.tam_letra() * 0.6) / 2.0
                        })
                        .collect();
                    if let (Some(&x0), Some(&x1)) = (xs.first(), xs.last()) {
                        let prev_t = l > 0 && super::md::es_tabla(&lineas_t[l - 1]);
                        let sig_sep = lineas_t.get(l + 1).is_some_and(|x| super::md::es_separador(x));
                        let es_sep = super::md::es_separador(linea);
                        let borde = t(0.28);
                        // Encabezado: fondo suave que abarca tambien la linea separadora. Se pinta de una vez para no
                        // pasar por encima del texto; si el encabezado quedo arriba, lo pinta la separadora.
                        if sig_sep || (es_sep && l == primera) {
                            caja(&dc, rect(x0, y, x1, y + alto + if sig_sep { alto } else { 0.0 }), 0.0, t(0.06));
                        }
                        if !prev_t {
                            caja(&dc, rect(x0, y, x1, y + px(1.0)), 0.0, borde);
                        }
                        if !sig_sep {
                            caja(&dc, rect(x0, y + alto - px(1.0), x1, y + alto), 0.0, if es_sep { t(0.45) } else { borde });
                        }
                        for &xb in &xs {
                            let xb = xb.round();
                            caja(&dc, rect(xb, y, xb + px(1.0), y + alto), 0.0, borde);
                        }
                    }
                } else if formato {
                    for (c0, c1, m) in super::md::tramos(linea) {
                        match m {
                            super::md::Md::Vineta => {
                                let (cx, cy, r) = (x_txt + (xpos(c0) + xpos(c1)) / 2.0, y + alto / 2.0, px(3.0));
                                caja(&dc, rect(cx - r, cy - r, cx + r, cy + r), r, acento);
                            }
                            super::md::Md::Casilla(on) => {
                                let lado = (alto * 0.52).round();
                                let (cx, cy) = (x_txt + xpos(c0) + lado / 2.0 + px(1.0), y + alto / 2.0);
                                let r = rect(cx - lado / 2.0, cy - lado / 2.0, cx + lado / 2.0, cy + lado / 2.0);
                                if on {
                                    caja(&dc, r, px(4.0), acento);
                                    if let Some(fs) = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), lado * 0.7, false).ok() {
                                        render::draw_text(&dc, &fs, "\u{E73E}", r, rgba(0.05, 0.05, 0.05, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                                    }
                                } else {
                                    caja(&dc, r, px(4.0), t(0.45));
                                    caja(&dc, rect(r.left + px(1.5), r.top + px(1.5), r.right - px(1.5), r.bottom - px(1.5)), px(3.0), papel);
                                }
                            }
                            super::md::Md::Destacado => caja(&dc, rect(x_txt + xpos(c0), y + px(3.0), x_txt + xpos(c1), y + alto - px(3.0)), px(3.0), rgba(1.0, 0.82, 0.1, 0.35)),
                            super::md::Md::Codigo => caja(&dc, rect(x_txt + xpos(c0) - px(2.0), y + px(3.0), x_txt + xpos(c1) + px(2.0), y + alto - px(3.0)), px(4.0), t(0.08)),
                            _ => {}
                        }
                    }
                }
                for (cl, c0, c1) in &coincidencias {
                    if *cl == l {
                        caja(&dc, rect(x_txt + xpos(*c0), y + dy + px(2.0), x_txt + xpos(*c1), y + dy + alto - px(2.0)), px(2.0), rgba(1.0, 0.8, 0.0, 0.30));
                    }
                }
                if let Some((s0, s1)) = sel {
                    if l >= s0.l && l <= s1.l {
                        let c0 = if l == s0.l { s0.c } else { 0 };
                        let largo = linea.chars().count();
                        let c1 = if l == s1.l { s1.c } else { largo };
                        let extra = if l < s1.l { a.tam_letra() * 0.5 } else { 0.0 };
                        caja(&dc, rect(x_txt + xpos(c0), y + dy, x_txt + xpos(c1) + extra, y + dy + alto), 0.0, con_a(acento, if a.foco == Foco::Texto { 0.35 } else { 0.2 }));
                    }
                }
                if let (Some(lay), Some(br)) = (lay.as_ref(), br_txt.as_ref()) {
                    dc.PushAxisAlignedClip(&rect(ar.left, y + dy, ar.right, y + dy + alto), D2D1_ANTIALIAS_MODE_ALIASED);
                    dc.DrawTextLayout(D2D_POINT_2F { x: x_txt, y: y + dy }, lay, br, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    dc.PopAxisAlignedClip();
                }
                if l == cursor.l && a.foco == Foco::Texto && a.cursor_vis {
                    let x = (x_txt + xpos(cursor.c)).round();
                    if x >= ar.left {
                        caja(&dc, rect(x, y + dy + px(3.0), x + px(1.5), y + dy + alto - px(3.0)), 0.0, acento);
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

        // ---- Menus visuales bajo la barra (tabla, estilo, lista) ----
        let f_ico = render::text_format(&a.gpu.dwrite, crate::iconos::simbolos(), px(14.0), false).ok();
        if let Some(k) = a.popup {
            let rb = zonas.iter().find(|(z, _)| *z == Zona::Desplegar(k)).map(|(_, r)| *r).unwrap_or(rect(px(300.0), 0.0, px(340.0), px(PESTANAS + MENU)));
            let fondo_p = if claro { rgba(0.99, 0.99, 0.995, 1.0) } else { rgba(0.17, 0.18, 0.19, 1.0) };
            let marco = |dc: &ID2D1DeviceContext, p: D2D_RECT_F| {
                caja(dc, rect(p.left + px(2.0), p.top + px(4.0), p.right + px(2.0), p.bottom + px(6.0)), px(crate::caracter::radio(12.0)), rgba(0.0, 0.0, 0.0, 0.25));
                caja(dc, rect(p.left - px(1.0), p.top - px(1.0), p.right + px(1.0), p.bottom + px(1.0)), px(crate::caracter::radio(12.0)), t(0.14));
                caja(dc, p, px(11.0), fondo_p);
            };
            if k == 0 {
                const N: usize = 8;
                let celda = px(24.0);
                let paso = celda + px(4.0);
                let (w, h) = (px(16.0) * 2.0 + paso * N as f32 - px(4.0), px(52.0) + paso * N as f32 + px(10.0));
                let x0 = rb.left.min(wf - w - px(8.0));
                let panel = rect(x0, rb.bottom + px(6.0), x0 + w, rb.bottom + px(6.0) + h);
                marco(&dc, panel);
                let (hf_, hc_) = match hover {
                    Some(Zona::Celda(f, c)) => (f, c),
                    _ => (0, 0),
                };
                if let Some(f) = f_ui.as_ref() {
                    let s = if hf_ > 0 { crate::i18n::fmt("{} columnas × {} filas", &[&hc_.to_string(), &hf_.to_string()]) } else { crate::i18n::tr("Elige el tamaño de la tabla").to_string() };
                    render::draw_text(&dc, f, &s, rect(panel.left + px(16.0), panel.top + px(10.0), panel.right - px(16.0), panel.top + px(42.0)), t(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                for fi in 1..=N {
                    for ci in 1..=N {
                        let cx = panel.left + px(16.0) + (ci - 1) as f32 * paso;
                        let cy = panel.top + px(46.0) + (fi - 1) as f32 * paso;
                        let r = rect(cx, cy, cx + celda, cy + celda);
                        let on = fi <= hf_ && ci <= hc_;
                        caja(&dc, r, px(crate::caracter::radio(5.0)), if on { acento } else { t(0.30) });
                        caja(&dc, rect(r.left + px(1.5), r.top + px(1.5), r.right - px(1.5), r.bottom - px(1.5)), px(4.0), if on { con_a(acento, 0.6) } else { fondo_p });
                        zonas.push((Zona::Celda(fi, ci), rect(r.left - px(2.0), r.top - px(2.0), r.right + px(2.0), r.bottom + px(2.0))));
                    }
                }
            } else {
                // (texto, tamano de la vista previa, en negrita, nivel/opcion marcada)
                let lin_cur = { let tx = &a.d().texto; tx.lineas[tx.cursor.l].clone() };
                let opciones: Vec<(String, f32, bool, bool)> = if k == 1 {
                    let nv = super::md::nivel(&lin_cur);
                    vec![
                        (crate::i18n::tr("Título").into(), 26.0, true, nv == 1),
                        (crate::i18n::tr("Subtítulo").into(), 20.0, true, nv == 2),
                        (crate::i18n::tr("Encabezado").into(), 16.0, true, nv == 3),
                        (crate::i18n::tr("Cuerpo").into(), 13.5, false, nv == 0),
                    ]
                } else {
                    let tr_ = super::md::tramos(&lin_cur);
                    let tiene = |f: &dyn Fn(&super::md::Md) -> bool| tr_.iter().any(|(_, _, m)| f(m));
                    let v = tiene(&|m| *m == super::md::Md::Vineta);
                    let nu = tiene(&|m| *m == super::md::Md::Numero);
                    let ca = tiene(&|m| matches!(m, super::md::Md::Casilla(_)));
                    vec![
                        (format!("•   {}", crate::i18n::tr("Viñetas")), 14.0, false, v),
                        (format!("1.  {}", crate::i18n::tr("Lista numerada")), 14.0, false, nu),
                        (format!("☐   {}", crate::i18n::tr("Lista de tareas")), 14.0, false, ca),
                        (crate::i18n::tr("Sin lista").into(), 14.0, false, !(v || nu || ca)),
                    ]
                };
                let alto_op: Vec<f32> = opciones.iter().map(|o| px(o.1 * 1.6 + 14.0)).collect();
                let w = px(250.0);
                let h: f32 = alto_op.iter().sum::<f32>() + px(12.0);
                let x0 = rb.left.min(wf - w - px(8.0));
                let panel = rect(x0, rb.bottom + px(6.0), x0 + w, rb.bottom + px(6.0) + h);
                marco(&dc, panel);
                let mut yy = panel.top + px(6.0);
                for (i, ((s, tam, neg, on), ah)) in opciones.iter().zip(alto_op.iter()).enumerate() {
                    let r = rect(panel.left + px(6.0), yy, panel.right - px(6.0), yy + ah);
                    if hover == Some(Zona::Opcion(k, i)) {
                        caja(&dc, r, px(crate::caracter::radio(7.0)), t(0.08));
                    }
                    if *on {
                        caja(&dc, rect(r.left + px(4.0), r.top + ah * 0.3, r.left + px(7.0), r.bottom - ah * 0.3), px(1.5), acento);
                    }
                    if let Some(f) = render::text_format(&a.gpu.dwrite, &fuente_ui, px(*tam), *neg).ok() {
                        render::draw_text(&dc, &f, s, rect(r.left + px(18.0), r.top, r.right - px(30.0), r.bottom), t(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    if *on {
                        if let Some(f) = f_ico.as_ref() {
                            render::draw_text(&dc, f, "\u{E73E}", rect(r.right - px(30.0), r.top, r.right - px(6.0), r.bottom), acento, DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                    }
                    zonas.push((Zona::Opcion(k, i), r));
                    yy += ah;
                }
            }
        }

        // ---- Barra de estado ----
        let re = rect(0.0, hf - px(ESTADO), wf, hf);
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
            for (z, s) in [(Some(Zona::Comandos), crate::i18n::tr("Comandos (F1)").to_string()), (Some(Zona::Codif), d.codif.nombre().to_string()), (Some(Zona::Fin), if d.crlf { "Windows (CRLF)".into() } else { "Unix (LF)".into() }), (None, format!("{} %", (a.zoom * 100.0).round()))] {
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
                    caja(&dc, r, px(crate::caracter::radio(18.0)), rgba(0.0, 0.0, 0.0, 0.78));
                    render::draw_text(&dc, f, m, r, rgba(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                SetTimer(a.hwnd, 9, 500, None);
            }
        }
        // Globo con el nombre del boton bajo el mouse (tras un momento quieto).
        let gz = a.hover.clone().filter(|z| texto_globo(z).is_some());
        if a.globo.listo(a.hwnd, gz.as_ref().map(|z| format!("{z:?}"))) {
            if let (Some(z), Some(f)) = (gz, f_ui.as_ref()) {
                if let (Some(r), Some(s)) = (zonas.iter().find(|(x, _)| *x == z).map(|x| x.1), texto_globo(&z)) {
                    crate::globo::dibujar(&dc, &a.gpu.dwrite, f, crate::i18n::tr(s), r, wf, hf, dpi, claro);
                }
            }
        }
        let _ = dc.EndDraw(None, None);
    }
    crate::lector::cuadro(a.hwnd, || para_leer(a, &zonas));
    decir_linea(a);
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
    con(|a| {
        if vista_formato(a) {
            alinear_tabla(a);
        }
    });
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
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], true) as i32);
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
    let paquete = para_enviar();
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, activo: bool| {
            let _ = AppendMenuW(m, if activo { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(t));
        };
        item(20, tr("Nuevo\tCtrl+N"), true);
        item(21, tr("Abrir…\tCtrl+O"), true);
        item(22, tr("Guardar\tCtrl+S"), true);
        item(23, tr("Guardar como…\tCtrl+Shift+S"), true);
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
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
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        crate::enviar::submenu(m, &paquete, "notas");
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(24, tr("Acercar\tCtrl++"), true);
        item(25, tr("Alejar\tCtrl+-"), true);
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        elegir_menu(r.0, &paquete);
    }
}

/// Rehace la tabla donde esta el cursor con las columnas alineadas (rellena con espacios),
/// dejando el cursor en la misma celda y el mismo lugar dentro de ella.
fn alinear_tabla(a: &mut App) {
    let tx = &a.d().texto;
    let cl = tx.cursor.l;
    if !super::md::es_tabla(&tx.lineas[cl]) || tx.seleccion().is_some() {
        return;
    }
    let mut l0 = cl;
    while l0 > 0 && super::md::es_tabla(&tx.lineas[l0 - 1]) {
        l0 -= 1;
    }
    let mut l1 = cl;
    while l1 + 1 < tx.lineas.len() && super::md::es_tabla(&tx.lineas[l1 + 1]) {
        l1 += 1;
    }
    let celdas = |s: &str| -> Vec<String> {
        let s = s.trim();
        let s = s.strip_prefix('|').unwrap_or(s);
        let s = s.strip_suffix('|').unwrap_or(s);
        s.split('|').map(|c| c.trim().to_string()).collect()
    };
    let filas: Vec<Vec<String>> = (l0..=l1).map(|l| celdas(&tx.lineas[l])).collect();
    let ncol = filas.iter().map(|f| f.len()).max().unwrap_or(1);
    let mut ancho = vec![3usize; ncol];
    for (i, f) in filas.iter().enumerate() {
        if super::md::es_separador(&tx.lineas[l0 + i]) {
            continue;
        }
        for (k, c) in f.iter().enumerate() {
            ancho[k] = ancho[k].max(c.chars().count());
        }
    }
    // Celda y desplazamiento del cursor dentro de ella (sin contar espacios de relleno).
    let lin = &tx.lineas[cl];
    let antes: String = lin.chars().take(tx.cursor.c).collect();
    let celda_k = antes.matches('|').count().saturating_sub(1);
    let dentro = antes.rsplit('|').next().unwrap_or("");
    let off = dentro.trim_start().chars().count().min(filas[cl - l0].get(celda_k).map(|c| c.chars().count()).unwrap_or(0));
    let nuevas: Vec<String> = filas
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let sep = super::md::es_separador(&tx.lineas[l0 + i]);
            let partes: Vec<String> = (0..ncol)
                .map(|k| {
                    if sep {
                        format!(" {} ", "-".repeat(ancho[k]))
                    } else {
                        let c = f.get(k).cloned().unwrap_or_default();
                        let pad = ancho[k] - c.chars().count();
                        format!(" {c}{} ", " ".repeat(pad))
                    }
                })
                .collect();
            format!("|{}|", partes.join("|"))
        })
        .collect();
    let nuevo = nuevas.join("\n");
    let viejo = (l0..=l1).map(|l| tx.lineas[l].clone()).collect::<Vec<_>>().join("\n");
    if nuevo == viejo {
        return;
    }
    let col_cursor = 1 + (0..celda_k.min(ncol - 1)).map(|k| ancho[k] + 3).sum::<usize>() + 1 + off;
    let fin = Pos::new(l1, tx.largo(l1));
    let t = &mut a.doc().texto;
    t.reemplazar(Pos::new(l0, 0), fin, &nuevo, true);
    t.ir(Pos::new(cl, col_cursor), false);
}

/// Inserta una tabla Markdown de `filas` (la primera es el encabezado) por `cols`.
fn insertar_tabla(filas: usize, cols: usize) {
    let cols = cols.max(1);
    let ancho = 10;
    let fila = |celdas: Vec<String>| format!("|{}|", celdas.iter().map(|c| format!(" {c:<ancho$} ")).collect::<Vec<_>>().join("|"));
    let mut s = fila((1..=cols).map(|c| format!("{} {c}", crate::i18n::tr("Columna"))).collect());
    s.push('\n');
    s.push_str(&fila((0..cols).map(|_| "-".repeat(ancho)).collect()));
    for _ in 1..filas.max(2) {
        s.push('\n');
        s.push_str(&fila((0..cols).map(|_| String::new()).collect()));
    }
    s.push('\n');
    con(|a| {
        let t = &mut a.doc().texto;
        let antes = if t.cursor.c > 0 { "\n" } else { "" };
        t.escribir(&format!("{antes}{s}"));
    });
    tras_cambio();
}

/// Pone `izq` y `der` alrededor de lo seleccionado (o deja el cursor entre ambos).
fn envolver(izq: &str, der: &str) {
    con(|a| {
        let t = &mut a.doc().texto;
        if let Some((p0, p1)) = t.seleccion() {
            let s = t.texto_entre(p0, p1);
            t.reemplazar(p0, p1, &format!("{izq}{s}{der}"), false);
        } else {
            let c = t.cursor;
            t.reemplazar(c, c, &format!("{izq}{der}"), false);
            let (l, col) = match izq.rfind('\n') {
                Some(b) => (c.l + izq.matches('\n').count(), izq[b + 1..].chars().count()),
                None => (c.l, c.c + izq.chars().count()),
            };
            t.ir(Pos::new(l, col), false);
        }
    });
    tras_cambio();
}

/// Cambia el encabezado de las lineas seleccionadas: "# ", "## ", "- " o "" (parrafo).
fn prefijo_lineas(p: &str) {
    con(|a| {
        let t = &mut a.doc().texto;
        let (p0, p1) = t.seleccion().unwrap_or((t.cursor, t.cursor));
        let mut nuevas = Vec::new();
        for l in p0.l..=p1.l {
            let s = t.lineas[l].as_str();
            let sangria: String = s.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let resto = s[sangria.len()..].trim_start_matches('#');
            let resto = if resto.len() != s.len() - sangria.len() { resto.trim_start() } else { resto };
            let resto = ["- [ ] ", "- [x] ", "- [X] ", "- ", "* "].iter().find_map(|m| resto.strip_prefix(m)).unwrap_or(resto);
            let digitos = resto.chars().take_while(|c| c.is_ascii_digit()).count();
            let resto = if digitos > 0 && resto[digitos..].starts_with(". ") { &resto[digitos + 2..] } else { resto };
            let p = if p == "1. " { format!("{}. ", l - p0.l + 1) } else { p.to_string() };
            nuevas.push(format!("{sangria}{p}{resto}"));
        }
        let fin = Pos::new(p1.l, t.largo(p1.l));
        t.reemplazar(Pos::new(p0.l, 0), fin, &nuevas.join("\n"), false);
    });
    tras_cambio();
}

/// Imprime la pestana con la aplicacion predeterminada de Windows.
fn imprimir() {
    let Some((nombre, txt)) = con(|a| {
        let d = a.d();
        (d.nombre(), d.texto.a_string("\r\n"))
    }) else { return };
    let ruta = std::env::temp_dir().join(format!("Vantel-{}", if nombre.contains('.') { nombre } else { format!("{nombre}.txt") }));
    if std::fs::write(&ruta, txt).is_err() {
        return;
    }
    unsafe {
        let _ = windows::Win32::UI::Shell::ShellExecuteW(None, w!("print"), &HSTRING::from(ruta.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_HIDE);
    }
}

/// Menu desplegable de la barra de arriba.
fn menu_barra(hwnd: HWND, k: u8, pt: POINT) {
    let tr = crate::i18n::tr;
    let (hay_sel, lengua, visual) = con(|a| (a.d().texto.seleccion().is_some(), a.d().lengua, a.visual)).unwrap_or((false, None, true));
    let paquete = para_enviar();
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let item = |id: usize, t: &str, activo: bool| {
            let _ = AppendMenuW(m, if activo { MF_STRING } else { MF_STRING | MF_GRAYED }, id, &HSTRING::from(t));
        };
        let marca = |id: usize, t: &str, on: bool| {
            let _ = AppendMenuW(m, if on { MF_STRING | MF_CHECKED } else { MF_STRING }, id, &HSTRING::from(t));
        };
        let sep = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        match k {
            0 => {
                item(20, tr("Nuevo\tCtrl+N"), true);
                item(21, tr("Abrir…\tCtrl+O"), true);
                if let Ok(sub) = CreatePopupMenu() {
                    let _ = AppendMenuW(sub, MF_STRING, 71, &HSTRING::from(tr("Nueva nota rápida")));
                    let _ = AppendMenuW(sub, MF_STRING, 72, &HSTRING::from(tr("Copiar esta a las notas rápidas")));
                    let l = crate::notas::rapidas();
                    if !l.is_empty() {
                        let _ = AppendMenuW(sub, MF_SEPARATOR, 0, PCWSTR::null());
                    }
                    for (i, n) in l.iter().take(RAPIDAS).enumerate() {
                        let t = format!("{}{}\t{}", if n.fijada { "★ " } else { "" }, crate::portapapeles::vista(&n.titulo(), 40).replace('&', "&&"), n.editada.split(' ').next().unwrap_or(""));
                        let _ = AppendMenuW(sub, MF_STRING, ID_RAPIDA as usize + i, &HSTRING::from(t));
                    }
                    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Notas rápidas")));
                }
                sep();
                item(22, tr("Guardar\tCtrl+S"), true);
                item(23, tr("Guardar como…\tCtrl+Shift+S"), true);
                item(51, tr("Guardar como Markdown…"), true);
                sep();
                crate::enviar::submenu(m, &paquete, "notas");
                item(50, tr("Imprimir…\tCtrl+P"), true);
                sep();
                item(70, tr("Ajustes de Notas"), true);
            }
            1 => {
                item(1, tr("Deshacer\tCtrl+Z"), true);
                item(2, tr("Rehacer\tCtrl+Y"), true);
                sep();
                item(3, tr("Cortar\tCtrl+X"), true);
                item(4, tr("Copiar\tCtrl+C"), true);
                item(5, tr("Pegar\tCtrl+V"), true);
                item(6, tr("Eliminar\tSupr"), hay_sel);
                sep();
                item(7, tr("Seleccionar todo\tCtrl+A"), true);
                item(8, tr("Buscar…\tCtrl+F"), true);
                item(9, tr("Reemplazar…\tCtrl+H"), true);
                item(10, tr("Ir a la línea…\tCtrl+G"), true);
            }
            2 => {
                item(24, tr("Acercar\tCtrl++"), true);
                item(25, tr("Alejar\tCtrl+-"), true);
                item(26, tr("Restablecer zoom\tCtrl+0"), true);
                sep();
                marca(60, tr("Resaltado automático (según el archivo)"), lengua.is_none());
                marca(61, tr("Texto plano"), lengua == Some(super::color::Lenguaje::Plano));
                marca(62, tr("Markdown"), lengua == Some(super::color::Lenguaje::Markdown));
                sep();
                marca(63, tr("Vista con formato"), visual);
            }
            3 => {
                item(40, tr("Título\tCtrl+1"), true);
                item(41, tr("Subtítulo\tCtrl+2"), true);
                item(42, tr("Encabezado\tCtrl+3"), true);
                item(43, tr("Párrafo"), true);
                item(45, tr("Lista"), true);
                sep();
                item(30, tr("Negrita\tCtrl+B"), true);
                item(31, tr("Cursiva\tCtrl+I"), true);
                item(33, tr("Subrayado\tCtrl+U"), true);
                item(32, tr("Tachado"), true);
                item(34, tr("Destacar"), true);
                sep();
                item(36, tr("Código en línea"), true);
                item(37, tr("Bloque de código"), true);
            }
            _ => {
                item(35, tr("Enlace…\tCtrl+K"), true);
                item(44, tr("Tabla 3 × 3"), true);
                item(11, tr("Fecha y hora\tF5"), true);
            }
        }
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        elegir_menu(r.0, &paquete);
    }
}

/// Notas rapidas que caben en el menu, y el id de la primera.
const RAPIDAS: usize = 30;
const ID_RAPIDA: i32 = 9000;

fn accion_menu(id: i32) {
    match id {
        i if (ID_RAPIDA..ID_RAPIDA + RAPIDAS as i32).contains(&i) => {
            if let Some(n) = crate::notas::rapidas().get((i - ID_RAPIDA) as usize) {
                abrir_rapida(Some(n.id));
            }
        }
        71 => abrir_rapida(None),
        72 => {
            let t = con(|a| a.d().texto.a_string("\n")).unwrap_or_default();
            let ok = crate::notas::guardar_rapida(None, &t).is_some();
            con(|a| avisar(a, crate::i18n::tr(if ok { "Copiada: la ves en el widget Notas de la barra." } else { "La nota está vacía." }).into()));
            pintar();
        }
        20 => nueva(),
        21 => {
            if let Some(r) = dialogo(false, None) {
                crate::explorador::biblioteca::registrar(&r);
                abrir(r);
            }
        }
        22 | 23 => {
            let i = con(|a| a.activa).unwrap_or(0);
            guardar(i, id == 23);
        }
        24 => zoom(0.1),
        25 => zoom(-0.1),
        26 => {
            con(|a| a.zoom = 1.0);
            pintar();
        }
        30 => envolver("**", "**"),
        31 => envolver("*", "*"),
        32 => envolver("~~", "~~"),
        33 => envolver("<u>", "</u>"),
        34 => envolver("==", "=="),
        35 => {
            let hay = con(|a| a.d().texto.seleccion().is_some()).unwrap_or(false);
            if hay { envolver("[", "](https://)") } else { envolver("[texto](", ")") }
        }
        36 => envolver("`", "`"),
        37 => envolver("```\n", "\n```"),
        40 => prefijo_lineas("# "),
        41 => prefijo_lineas("## "),
        42 => prefijo_lineas("### "),
        43 => prefijo_lineas(""),
        45 => prefijo_lineas("- "),
        44 => insertar_tabla(3, 3),
        63 => {
            con(|a| a.visual = !a.visual);
            pintar();
        }
        50 => imprimir(),
        51 => {
            let i = con(|a| a.activa).unwrap_or(0);
            guardar_ext(i, true, Some("md"));
        }
        60 | 61 | 62 => {
            con(|a| {
                a.doc().lengua = match id {
                    61 => Some(super::color::Lenguaje::Plano),
                    62 => Some(super::color::Lenguaje::Markdown),
                    _ => None,
                }
            });
            pintar();
        }
        70 => {
            if let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("vantel.exe"))) {
                let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", "notas"]).spawn();
            }
        }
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

/// Las partes de la ventana para un lector de pantalla. El texto entero va como valor del documento.
fn para_leer(a: &App, zonas: &[(Zona, D2D_RECT_F)]) -> Vec<crate::lector::Pieza> {
    use crate::lector::{Pieza, Tipo};
    thread_local!(static TEXTO: std::cell::RefCell<((usize, usize, usize), std::sync::Arc<str>)> = std::cell::RefCell::new(((usize::MAX, 0, 0), "".into())));
    let mut v = Vec::new();
    for (z, r) in zonas {
        let n = texto_globo(z).map(|t| crate::i18n::tr(t).to_string()).unwrap_or_default();
        v.push(match z {
            Zona::Texto => {
                let Some(d) = a.docs.get(a.activa) else { continue };
                // Se arma de nuevo solo si cambio, y sin pasarse con un archivo enorme.
                let firma = (a.activa, d.texto.lineas.len(), d.texto.letras());
                let t = TEXTO.with(|t| {
                    let mut t = t.borrow_mut();
                    if t.0 != firma {
                        *t = (firma, d.texto.lineas.iter().take(20_000).map(|l| l.as_str()).collect::<Vec<_>>().join("\n").into());
                    }
                    t.1.clone()
                });
                Pieza { nombre: d.nombre(), foco: a.foco == Foco::Texto, valor: Some(t), ..Pieza::nueva(*r, Tipo::Documento) }
            }
            Zona::Pestana(i) => Pieza { nombre: a.docs.get(*i).map(|d| d.nombre()).unwrap_or_default(), marcada: Some(*i == a.activa), ..Pieza::nueva(*r, Tipo::Pestana) },
            Zona::Buscar => Pieza { nombre: if n.is_empty() { crate::i18n::tr("Buscar").into() } else { n }, foco: a.foco == Foco::Buscar, valor: Some(a.busq.as_str().into()), ..Pieza::nueva(*r, Tipo::Campo) },
            Zona::Reemplazar => Pieza { nombre: if n.is_empty() { crate::i18n::tr("Reemplazar").into() } else { n }, foco: a.foco == Foco::Reemplazar, valor: Some(a.reemp.as_str().into()), ..Pieza::nueva(*r, Tipo::Campo) },
            Zona::Celda(..) => continue,
            Zona::Opcion(..) => Pieza { nombre: n, ..Pieza::nueva(*r, Tipo::Opcion) },
            _ => Pieza { nombre: n, ..Pieza::nueva(*r, Tipo::Boton) },
        });
    }
    v
}

/// Al moverse con las flechas dice la linea nueva, o la letra si sigue en la misma. Lo que se escribe ya lo
/// dice el lector.
fn decir_linea(a: &App) {
    thread_local!(static ANTES: std::cell::Cell<(usize, usize, usize, usize)> = const { std::cell::Cell::new((usize::MAX, 0, 0, 0)) });
    if !crate::lector::activo() || a.foco != Foco::Texto {
        return;
    }
    let Some(t) = a.docs.get(a.activa).map(|d| &d.texto) else { return };
    let ahora = (a.activa, t.cursor.l, t.cursor.c, t.letras());
    let antes = ANTES.with(|c| c.replace(ahora));
    if antes.0 != ahora.0 || antes == ahora || antes.3 != ahora.3 {
        return;
    }
    let Some(l) = t.lineas.get(t.cursor.l) else { return };
    if let Some((x, y)) = t.seleccion() {
        return crate::lector::avisar(a.hwnd, &crate::i18n::fmt("Elegido: {}", &[&t.texto_entre(x, y).chars().take(300).collect::<String>()]));
    }
    if antes.1 != ahora.1 {
        crate::lector::avisar(a.hwnd, if l.trim().is_empty() { crate::i18n::tr("línea vacía") } else { l });
    } else {
        let c = l.chars().nth(t.cursor.c);
        crate::lector::avisar(a.hwnd, &c.map_or(crate::i18n::tr("fin de la línea").to_string(), |c| if c == ' ' { crate::i18n::tr("espacio").to_string() } else { c.to_string() }));
    }
}

/// Nombre (y atajo) de cada boton, para el globo de ayuda.
fn texto_globo(z: &Zona) -> Option<&'static str> {
    Some(match z {
        Zona::CerrarPestana(_) => crate::i18n::tr("Cerrar pestaña (Ctrl+W)"),
        Zona::Nueva => crate::i18n::tr("Nueva pestaña (Ctrl+N)"),
        Zona::Min => crate::i18n::tr("Minimizar"),
        Zona::Max => crate::i18n::tr("Maximizar"),
        Zona::Cerrar => crate::i18n::tr("Cerrar"),
        Zona::Mayus => crate::i18n::tr("Distinguir mayúsculas"),
        Zona::Anterior => "Anterior (Shift+F3)",
        Zona::Siguiente => "Siguiente (F3)",
        Zona::UnoReemplazo => crate::i18n::tr("Reemplazar esta"),
        Zona::TodoReemplazo => crate::i18n::tr("Reemplazar todas"),
        Zona::CerrarBuscador => crate::i18n::tr("Cerrar búsqueda (Esc)"),
        Zona::Codif => crate::i18n::tr("Codificación del archivo (clic para cambiarla)"),
        Zona::Fin => crate::i18n::tr("Fin de línea (clic para cambiarlo)"),
        Zona::Comandos => crate::i18n::tr("Todos los comandos (F1)"),
        Zona::Formato(30) => "Negrita (Ctrl+B)",
        Zona::Formato(31) => "Cursiva (Ctrl+I)",
        Zona::Formato(32) => crate::i18n::tr("Tachado"),
        Zona::Formato(33) => "Subrayado (Ctrl+U)",
        Zona::Formato(34) => crate::i18n::tr("Destacar"),
        Zona::Formato(35) => "Enlace (Ctrl+K)",
        Zona::Desplegar(0) => crate::i18n::tr("Insertar tabla"),
        Zona::Desplegar(1) => crate::i18n::tr("Estilo del texto"),
        Zona::Desplegar(2) => crate::i18n::tr("Listas"),
        Zona::Visual => crate::i18n::tr("Ver con formato o como texto"),
        Zona::Ajustes => crate::i18n::tr("Ajustes de Notas"),
        _ => return None,
    })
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
        Zona::Comandos => {
            let mut pt = POINT { x: x as i32, y: y as i32 };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
            }
            menu(hwnd, pt);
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
        Zona::Menu(k) => {
            let r = con(|a| a.zonas.iter().find(|(z, _)| *z == Zona::Menu(k)).map(|(_, r)| *r)).flatten();
            let mut pt = POINT { x: r.map(|r| r.left).unwrap_or(x) as i32, y: r.map(|r| r.bottom).unwrap_or(y) as i32 };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
            }
            menu_barra(hwnd, k, pt);
        }
        Zona::Desplegar(k) => {
            con(|a| a.popup = if a.popup == Some(k) { None } else { Some(k) });
        }
        Zona::Opcion(k, i) => {
            con(|a| a.popup = None);
            match (k, i) {
                (1, 0) => prefijo_lineas("# "),
                (1, 1) => prefijo_lineas("## "),
                (1, 2) => prefijo_lineas("### "),
                (1, _) => prefijo_lineas(""),
                (_, 0) => prefijo_lineas("- "),
                (_, 1) => prefijo_lineas("1. "),
                (_, 2) => prefijo_lineas("- [ ] "),
                _ => prefijo_lineas(""),
            }
        }
        Zona::Formato(id) => accion_menu(id),
        Zona::Visual => accion_menu(63),
        Zona::Celda(f, c) => {
            con(|a| a.popup = None);
            insertar_tabla(f, c);
        }
        Zona::Ajustes => accion_menu(70),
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
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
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
            if y < (PESTANAS + MENU) * d {
                return match zona_en(x, y) {
                    Some(Zona::Max) => LRESULT(HTMAXBUTTON as isize),
                    Some(_) => LRESULT(HTCLIENT as isize),
                    None if y < PESTANAS * d => LRESULT(HTCAPTION as isize),
                    None => LRESULT(HTCLIENT as isize),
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
            con(|a| a.dpi = (wp.0 & 0xFFFF) as f32 / 96.0 * crate::aspecto::escala());
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        crate::aspecto::WM_ASPECTO => {
            let cfg = crate::config::cargar();
            let claro = crate::tema::por_id(&cfg.barra.estilo).claro;
            crate::aspecto::marco(hwnd, claro);
            con(|a| {
                a.cfg = cfg;
                a.dpi = crate::aspecto::dpi(hwnd);
            });
            pintar();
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
                crate::globo::TIMER => {
                    crate::globo::timer(hwnd);
                    pintar();
                }
                TIMER_CURSOR => {
                    con(|a| a.cursor_vis = !a.cursor_vis);
                    pintar();
                }
                TIMER_SESION => {
                    sincronizar_rapidas();
                    guardar_sesion();
                }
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
            let z = zona_en(x, y);
            if con(|a| a.popup.is_some()).unwrap_or(false) && !matches!(z, Some(Zona::Celda(..)) | Some(Zona::Opcion(..)) | Some(Zona::Desplegar(_))) {
                con(|a| a.popup = None);
                pintar();
                return LRESULT(0);
            }
            match z {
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
                        // Clic en una casilla de tareas: se marca o desmarca.
                        if con_formato(a, p.l) && veces == 1 {
                            let lin = a.d().texto.lineas[p.l].clone();
                            if let Some((c0, c1, super::md::Md::Casilla(on))) = super::md::tramos(&lin).into_iter().find(|(_, _, m)| matches!(m, super::md::Md::Casilla(_))) {
                                if p.c >= c0 && p.c <= c1 {
                                    let k = c0 + 3;
                                    a.doc().texto.reemplazar(Pos::new(p.l, k), Pos::new(p.l, k + 1), if on { " " } else { "x" }, false);
                                    a.doc().texto.ir(Pos::new(p.l, lin.chars().count()), false);
                                    return;
                                }
                            }
                        }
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
                VK_P if ctrl => {
                    accion_menu(50);
                    return LRESULT(0);
                }
                VK_B | VK_I | VK_U | VK_K | VK_1 | VK_2 | VK_3 if ctrl && con(|a| a.foco == Foco::Texto).unwrap_or(false) => {
                    accion_menu(match vk { VK_B => 30, VK_I => 31, VK_U => 33, VK_K => 35, VK_1 => 40, VK_2 => 41, _ => 42 });
                    pintar();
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
                VK_F1 => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    menu(hwnd, pt);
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
                let der = matches!(m, Mov::Der);
                con(|a| {
                    a.doc().texto.mover(m, shift, ctrl);
                    // En la vista con formato el cursor salta las marcas escondidas (** ~~ #...).
                    if vista_formato(a) {
                        let c = a.d().texto.cursor;
                        if let Some((r0, r1)) = super::md::oculto_en(&a.d().texto.lineas[c.l], c.c) {
                            a.doc().texto.ir(Pos::new(c.l, if der { r1 } else { r0 }), shift);
                        }
                    }
                });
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
                VK_RETURN if con(|a| vista_formato(a) && super::md::es_tabla(&a.d().texto.lineas[a.d().texto.cursor.l])).unwrap_or(false) => {
                    // Enter en una tabla agrega una fila debajo.
                    con(|a| {
                        let c = a.d().texto.cursor;
                        let n = a.d().texto.lineas[c.l].matches('|').count().saturating_sub(1).max(1);
                        let fila = format!("|{}", "  |".repeat(n));
                        let fin = Pos::new(c.l, a.d().texto.largo(c.l));
                        a.doc().texto.reemplazar(fin, fin, &format!("\n{fila}"), false);
                        a.doc().texto.ir(Pos::new(c.l + 1, 2), false);
                    });
                    tras_cambio();
                }
                VK_RETURN => {
                    con(|a| a.doc().texto.nueva_linea());
                    tras_cambio();
                }
                VK_TAB if con(|a| vista_formato(a) && super::md::es_tabla(&a.d().texto.lineas[a.d().texto.cursor.l])).unwrap_or(false) => {
                    con(|a| {
                        let tx = &a.d().texto;
                        let c = tx.cursor;
                        let lin: Vec<char> = tx.lineas[c.l].chars().collect();
                        let sig = (c.c..lin.len()).find(|&k| lin[k] == '|').filter(|&k| k + 1 < lin.len()).map(|k| Pos::new(c.l, k + 2));
                        let destino = sig.or_else(|| {
                            let l = (c.l + 1..tx.lineas.len()).find(|&l| super::md::es_tabla(&tx.lineas[l]) && !super::md::es_separador(&tx.lineas[l]))?;
                            Some(Pos::new(l, 2))
                        });
                        if let Some(p) = destino {
                            a.doc().texto.ir(p, false);
                        }
                    });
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
        WM_ACTIVATE => {
            // Al irse a otra ventana lo escrito queda guardado; al volver, llega lo que cambio la barra.
            sincronizar_rapidas();
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            // Como el Bloc de notas de Windows 11: no pregunta, guarda la sesion
            // (incluido el texto sin guardar) y todo vuelve al abrir.
            sincronizar_rapidas();
            guardar_sesion();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_ENDSESSION => {
            sincronizar_rapidas();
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

/// Contorno redondeado de `grosor`, por dentro de `r`.
unsafe fn borde_fino(dc: &ID2D1DeviceContext, r: D2D_RECT_F, radio: f32, col: D2D1_COLOR_F, grosor: f32) {
    if let Ok(b) = render::pincel(dc, &col) {
        let m = grosor / 2.0;
        dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left + m, r.top + m, r.right - m, r.bottom - m), radiusX: radio, radiusY: radio }, &b, grosor, None);
    }
}

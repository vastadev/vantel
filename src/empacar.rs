//! Diálogos «Comprimir» (`vantel.exe --comprimir <lista>`) y «Extraer» con contraseña
//! (`--extraer <archivo>`), dibujados con Direct2D.
//!
//! Antes eran ventanas de egui: cada una cargaba el controlador OpenGL de la tarjeta gráfica y
//! partía en unos 100 MB. Con Direct2D usan lo mismo que Notas. El trabajo lo hace
//! `explorador::empaque` en otro hilo; aquí se elige, se ve el avance (con velocidad y tiempo
//! restante, como 7-Zip) y se puede cancelar.
//!
//! La lista es un archivo temporal: la primera línea es la carpeta de destino y las demás, lo que
//! se comprime (así no hay límite de largo en la línea de comandos).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::campo::{Campo, Destino};
use crate::explorador::comprimir;
use crate::explorador::datos;
use crate::explorador::empaque::{self, Formato, Nivel, Opciones};
use crate::i18n::{fmt, tr};
use crate::render::{self, rect, rgba, Gpu, Surface};

const CLASE: PCWSTR = w!("Vantel_Empacar");
const WM_HECHO: u32 = WM_APP + 72;
const TIMER: usize = 1;
const MB: u64 = 1 << 20;
/// Ancho del diálogo y margen interior (px lógicos).
const ANCHO: f32 = 560.0;
const M: f32 = 24.0;

enum Estado {
    Editando,
    Trabajando(Instant),
    /// Qué quedó hecho, dónde, y una línea con el resumen.
    Listo(PathBuf, String),
    Error(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Partes {
    No,
    Correo,
    Discord,
    Usb,
    Otro,
}

#[derive(Clone, Copy, PartialEq)]
enum Cual {
    Nombre,
    Clave,
    Clave2,
    Otro,
}

#[derive(Clone, Copy, PartialEq)]
enum Accion {
    Formato(Formato),
    Nivel(Nivel),
    ConClave(bool),
    Partes(Partes),
    EnGb(bool),
    Dic(u32),
    VerClave,
    Principal,
    Cancelar,
    Mostrar,
    Cerrar,
    Volver,
}

enum Modo {
    Comprimir { dir: PathBuf, rutas: Vec<PathBuf>, tam: u64, formato: Formato, nivel: Nivel, con_clave: bool, partes: Partes, en_gb: bool, dic: u32, con_rar: bool },
    Extraer { archivo: PathBuf, mala: bool },
}

struct Dlg {
    hwnd: HWND,
    gpu: Gpu,
    surface: Option<Surface>,
    dpi: f32,
    modo: Modo,
    nombre: Campo,
    clave: Campo,
    clave2: Campo,
    otro: Campo,
    foco: Option<Cual>,
    ver: bool,
    estado: Arc<Mutex<Estado>>,
    zonas: Vec<(D2D_RECT_F, Accion)>,
    campos: Vec<(D2D_RECT_F, Cual)>,
    hover: Option<Accion>,
    hover_campo: Option<Cual>,
    apretado: Option<Accion>,
    /// Alto que pidió el contenido la última vez (px de pantalla).
    alto: f32,
    /// Como quedo el cursor del campo en el ultimo dibujo: solo se repinta cuando parpadea.
    cursor: Option<bool>,
}

thread_local! {
    static D: RefCell<Option<Dlg>> = const { RefCell::new(None) };
}

fn con<R>(f: impl FnOnce(&mut Dlg) -> R) -> Option<R> {
    D.with(|d| d.try_borrow_mut().ok().and_then(|mut d| d.as_mut().map(f)))
}

fn tam_de(p: &Path) -> u64 {
    let mut total = 0;
    let mut pila = vec![p.to_path_buf()];
    let mut vistos = 0;
    while let Some(d) = pila.pop() {
        let Ok(m) = std::fs::symlink_metadata(&d) else { continue };
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                pila.extend(rd.flatten().map(|e| e.path()));
            }
        } else {
            total += m.len();
        }
        vistos += 1;
        // Tope para no tardar con carpetas enormes (es solo una referencia).
        if vistos > 200_000 {
            break;
        }
    }
    total
}

fn ayuda_formato(f: Formato) -> &'static str {
    match f {
        Formato::Zip => tr("Se abre en cualquier equipo sin instalar nada."),
        Formato::SieteZ => tr("El que más achica. Windows 11 lo abre; en otros equipos, 7-Zip."),
        Formato::TarZst => tr("Muy rápido y achica casi como 7z. Lo abren Vantel, Linux y Windows 11."),
        Formato::TarGz => tr("El más común en Linux y servidores."),
        Formato::Tar => tr("Solo junta los archivos, sin comprimir."),
        Formato::Rar => tr("Lo crea WinRAR, que tienes instalado."),
    }
}

// ---------------------------------------------------------------------------------------------
// Entrada
// ---------------------------------------------------------------------------------------------

pub fn comprimir() {
    let args: Vec<String> = std::env::args().collect();
    let Some(lista) = args.iter().position(|a| a == "--comprimir").and_then(|i| args.get(i + 1)) else { return };
    let texto = std::fs::read_to_string(lista).unwrap_or_default();
    let _ = std::fs::remove_file(lista);
    // Una lista escrita con marca de orden de bytes (BOM) también sirve.
    let texto = texto.trim_start_matches('\u{feff}');
    let mut lineas = texto.lines().filter(|l| !l.trim().is_empty());
    let Some(dir) = lineas.next().map(PathBuf::from) else { return };
    let rutas: Vec<PathBuf> = lineas.map(PathBuf::from).filter(|p| p.exists()).collect();
    if rutas.is_empty() {
        return;
    }
    let nombre = if let [r] = &rutas[..] { if r.is_dir() { r.file_name() } else { r.file_stem() } } else { dir.file_name() }.map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| tr("Archivo").into());
    let tam = rutas.iter().map(|r| tam_de(r)).sum();
    let modo = Modo::Comprimir { dir, rutas, tam, formato: Formato::Zip, nivel: Nivel::Normal, con_clave: false, partes: Partes::No, en_gb: false, dic: 0, con_rar: empaque::rar().is_some() };
    abrir(tr("Comprimir"), modo, &nombre, Some(Cual::Nombre));
}

pub fn extraer() {
    let args: Vec<String> = std::env::args().collect();
    let Some(archivo) = args.iter().position(|a| a == "--extraer").and_then(|i| args.get(i + 1)).map(|s| PathBuf::from(s.trim_matches('"'))).filter(|p| p.is_file()) else { return };
    abrir(tr("Extraer"), Modo::Extraer { archivo, mala: false }, "", Some(Cual::Clave));
}

fn abrir(titulo: &str, modo: Modo, nombre: &str, foco: Option<Cual>) {
    let cfg = crate::config::cargar();
    crate::tema::fijar(&cfg.barra.estilo);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let Ok(gpu) = Gpu::new() else { return };
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, PCWSTR(2 as *const u16)).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let estilo = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let Ok(hwnd) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW, CLASE, &HSTRING::from(titulo), estilo, CW_USEDEFAULT, CW_USEDEFAULT, 560, 300, None, None, hinst, None) else { return };
        let t = crate::tema::t();
        let rgb = |c: D2D1_COLOR_F| (c.r * 255.0) as u32 | ((c.g * 255.0) as u32) << 8 | ((c.b * 255.0) as u32) << 16;
        let (oscuro, cap, txt) = (!t.claro as i32, rgb(fondo()), rgb(t.texto));
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &oscuro as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(35), &cap as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(36), &txt as *const _ as *const _, 4);
        crate::asociaciones::nombrar_ventana(hwnd);
        let dpi = GetDpiForWindow(hwnd) as f32 / 96.0;
        let d = Dlg {
            hwnd,
            gpu,
            surface: None,
            dpi,
            modo,
            nombre: Campo::nuevo(Destino::Dialogo, nombre),
            clave: Campo::nuevo(Destino::Dialogo, ""),
            clave2: Campo::nuevo(Destino::Dialogo, ""),
            otro: Campo::nuevo(Destino::Dialogo, "100"),
            foco,
            ver: false,
            estado: Arc::new(Mutex::new(Estado::Editando)),
            zonas: Vec::new(),
            campos: Vec::new(),
            hover: None,
            hover_campo: None,
            apretado: None,
            alto: 0.0,
            cursor: None,
        };
        D.with(|c| *c.borrow_mut() = Some(d));
        // Primero se mide el contenido para abrir ya con el alto justo.
        pintar();
        let al = con(|d| d.alto).unwrap_or(300.0);
        let (an, al) = marco(hwnd, ANCHO * dpi, al);
        let (x, y) = posicion(hwnd, an, al);
        let _ = SetWindowPos(hwnd, None, x, y, an, al, SWP_NOZORDER);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(hwnd, TIMER, 120, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    D.with(|d| *d.borrow_mut() = None);
}

/// Tamaño de la ventana para un área interior de `w`×`h`.
fn marco(hwnd: HWND, w: f32, h: f32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
    unsafe {
        let estilo = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let _ = AdjustWindowRectExForDpi(&mut r, estilo, false, WINDOW_EX_STYLE(0), GetDpiForWindow(hwnd));
    }
    (r.right - r.left, r.bottom - r.top)
}

/// Centrado sobre quien lo pidió (`VANTEL_SOBRE`, «x,y»), o en la pantalla.
fn posicion(hwnd: HWND, an: i32, al: i32) -> (i32, i32) {
    let sobre = std::env::var(crate::kit::SOBRE).ok().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some(POINT { x: x.parse().ok()?, y: y.parse().ok()? })
    });
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = match sobre {
            Some(p) => MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let z = mi.rcWork;
        let (cx, cy) = sobre.map_or(((z.left + z.right) / 2, (z.top + z.bottom) / 2), |p| (p.x, p.y));
        ((cx - an / 2).clamp(z.left, (z.right - an).max(z.left)), (cy - al / 2).clamp(z.top, (z.bottom - al).max(z.top)))
    }
}

// ---------------------------------------------------------------------------------------------
// Colores del tema (los mismos que las ventanas de egui)
// ---------------------------------------------------------------------------------------------

fn mezcla(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
}
fn fondo() -> D2D1_COLOR_F {
    crate::tema::lleno(crate::tema::t().panel_abajo)
}
fn texto_c() -> D2D1_COLOR_F {
    crate::tema::lleno(crate::tema::t().texto)
}
fn tarjeta() -> D2D1_COLOR_F {
    let t = crate::tema::t();
    t.tarjeta.unwrap_or_else(|| mezcla(crate::tema::lleno(t.panel_arriba), texto_c(), 0.05))
}
fn tenue() -> D2D1_COLOR_F {
    mezcla(fondo(), texto_c(), crate::tema::t().tenue)
}
fn tinta(a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..texto_c() }
}
/// Relleno de la opción elegida: el acento, o una placa neutra en los temas que lo reservan.
fn elegido() -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let t = crate::tema::t();
    if !t.refinado {
        (t.acento, crate::tema::sobre_acento())
    } else if t.claro {
        (rgba(1.0, 1.0, 1.0, 1.0), texto_c())
    } else {
        (mezcla(tarjeta(), texto_c(), 0.24), texto_c())
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujo (modo inmediato: cada cuadro arma el contenido y anota dónde quedó cada cosa)
// ---------------------------------------------------------------------------------------------

struct Lienzo<'a> {
    dc: &'a ID2D1DeviceContext,
    dw: &'a IDWriteFactory,
    d: f32,
    x: f32,
    y: f32,
    w: f32,
    zonas: Vec<(D2D_RECT_F, Accion)>,
    campos: Vec<(D2D_RECT_F, Cual)>,
    hover: Option<Accion>,
    hover_campo: Option<Cual>,
    apretado: Option<Accion>,
}

impl Lienzo<'_> {
    fn px(&self, v: f32) -> f32 {
        v * self.d
    }

    fn formato(&self, tam: f32, negrita: bool) -> Option<IDWriteTextFormat> {
        render::text_format(self.dw, crate::tema::t().fuente, tam * self.d, negrita).ok()
    }

    fn medir(&self, s: &str, tam: f32, negrita: bool) -> f32 {
        self.formato(tam, negrita).map(|f| render::medir(self.dw, &f, s)).unwrap_or(0.0)
    }

    fn caja(&self, r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F) {
        if let Ok(b) = render::pincel(self.dc, &c) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio, radiusY: radio }, &b) };
        }
    }

    fn borde(&self, r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F, g: f32) {
        if let Ok(b) = render::pincel(self.dc, &c) {
            let m = g / 2.0;
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left + m, r.top + m, r.right - m, r.bottom - m), radiusX: radio, radiusY: radio }, &b, g, None) };
        }
    }

    fn texto_en(&self, s: &str, tam: f32, negrita: bool, r: D2D_RECT_F, c: D2D1_COLOR_F, al: DWRITE_TEXT_ALIGNMENT) {
        if let Some(f) = self.formato(tam, negrita) {
            render::draw_text(self.dc, &f, s, r, c, al);
        }
    }

    /// Texto que se parte en líneas; avanza lo que ocupa.
    fn parrafo(&mut self, s: &str, tam: f32, negrita: bool, c: D2D1_COLOR_F) {
        let Some(f) = self.formato(tam, negrita) else { return };
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let w16: Vec<u16> = s.encode_utf16().collect();
            if let Ok(l) = self.dw.CreateTextLayout(&w16, &f, self.w, 10_000.0) {
                let mut m = DWRITE_TEXT_METRICS::default();
                let _ = l.GetMetrics(&mut m);
                if let Ok(b) = render::pincel(self.dc, &c) {
                    self.dc.DrawTextLayout(D2D_POINT_2F { x: self.x, y: self.y }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                self.y += m.height;
            }
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
    }

    fn espacio(&mut self, v: f32) {
        self.y += self.px(v);
    }

    fn rotulo(&mut self, s: &str) {
        let r = rect(self.x, self.y, self.x + self.w, self.y + self.px(18.0));
        self.texto_en(s, crate::diseno::tipo::CHICO, true, r, tenue(), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.y += self.px(24.0);
    }

    fn ayuda(&mut self, s: &str) {
        self.espacio(6.0);
        self.parrafo(s, crate::diseno::tipo::CHICO - 0.5, false, tenue());
    }

    /// Botones unidos; la opción elegida flota sobre la pista.
    fn segmentos<T: PartialEq + Copy>(&mut self, valor: T, opciones: &[(T, &str)], hacer: impl Fn(T) -> Accion, activo: bool, ancho: Option<f32>) {
        let alto = self.px(crate::diseno::alto::CONTROL);
        let w = ancho.map_or(self.w, |a| self.px(a));
        let r = rect(self.x, self.y, self.x + w, self.y + alto);
        let rad = self.px(crate::diseno::radio::CONTROL as f32);
        self.caja(r, rad, mezcla(tarjeta(), texto_c(), 0.07));
        let paso = w / opciones.len().max(1) as f32;
        let (sel, sobre_sel) = elegido();
        for (i, (v, t)) in opciones.iter().enumerate() {
            let c = rect(r.left + paso * i as f32, r.top, r.left + paso * (i + 1) as f32, r.bottom);
            let es = *v == valor;
            let a = hacer(*v);
            if es {
                let p = rect(c.left + self.px(3.0), c.top + self.px(3.0), c.right - self.px(3.0), c.bottom - self.px(3.0));
                self.caja(rect(p.left, p.top + self.px(1.0), p.right, p.bottom + self.px(1.0)), rad - self.px(3.0), rgba(0.0, 0.0, 0.0, if crate::tema::t().claro { 0.07 } else { 0.16 }));
                self.caja(p, rad - self.px(3.0), sel);
            } else if activo && self.hover == Some(a) {
                self.caja(rect(c.left + self.px(3.0), c.top + self.px(3.0), c.right - self.px(3.0), c.bottom - self.px(3.0)), rad - self.px(3.0), tinta(0.05));
            }
            let col = if !activo { tinta(0.35) } else if es { sobre_sel } else if self.hover == Some(a) { texto_c() } else { mezcla(tenue(), texto_c(), 0.5) };
            let tam = if self.medir(t, 13.5, false) > paso - self.px(10.0) { 11.5 } else { 13.5 };
            self.texto_en(t, tam, es, c, col, DWRITE_TEXT_ALIGNMENT_CENTER);
            if activo {
                self.zonas.push((c, a));
            }
        }
        self.y += alto;
    }

    /// Campo de texto de una línea, con su cursor.
    fn campo(&mut self, c: &Campo, cual: Cual, foco: bool, pista: &str, oculto: bool, ancho: f32) {
        let alto = self.px(34.0);
        let r = rect(self.x, self.y, self.x + ancho, self.y + alto);
        let rad = self.px(crate::diseno::radio::CONTROL as f32);
        let claro = crate::tema::t().claro;
        self.caja(r, rad, if claro { mezcla(tarjeta(), texto_c(), 0.035) } else { mezcla(fondo(), texto_c(), 0.05) });
        if foco {
            self.borde(r, rad, crate::tema::acento(), self.px(1.5));
        } else {
            self.borde(r, rad, tinta(if self.hover_campo == Some(cual) { 0.22 } else { 0.12 }), 1.0);
        }
        let s: String = if oculto { "•".repeat(c.texto.chars().count()) } else { c.texto.clone() };
        let caja = rect(r.left + self.px(10.0), r.top, r.right - self.px(10.0), r.bottom);
        unsafe {
            self.dc.PushAxisAlignedClip(&caja, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if s.is_empty() {
                self.texto_en(pista, 14.0, false, caja, tinta(0.38), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            if let Some(f) = self.formato(14.0, false) {
                let w16: Vec<u16> = s.encode_utf16().collect();
                if let Ok(l) = self.dw.CreateTextLayout(&w16, &f, 100_000.0, alto) {
                    // El cursor en su lugar (en un campo oculto, cada punto es un carácter).
                    let pos = if oculto { c.texto[..c.cursor].chars().count() as u32 } else { c.cursor_utf16() };
                    let (mut cx, mut cy) = (0.0f32, 0.0f32);
                    let mut m = DWRITE_HIT_TEST_METRICS::default();
                    let _ = l.HitTestTextPosition(pos, false, &mut cx, &mut cy, &mut m);
                    let off = (cx - (caja.right - caja.left) + self.px(4.0)).max(0.0);
                    if let Ok(b) = render::pincel(self.dc, &texto_c()) {
                        self.dc.DrawTextLayout(D2D_POINT_2F { x: caja.left - off, y: r.top }, &l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                    if foco && c.cursor_visible() {
                        let h = if m.height > 0.0 { m.height } else { self.px(18.0) };
                        let top = r.top + (alto - h) / 2.0;
                        self.caja(rect(caja.left - off + cx, top, caja.left - off + cx + self.px(1.5), top + h), 0.0, crate::tema::acento());
                    }
                }
            }
            self.dc.PopAxisAlignedClip();
        }
        self.campos.push((r, cual));
    }

    /// Botón con texto, alineado a la derecha desde `der`. Devuelve dónde empieza.
    fn boton(&mut self, s: &str, a: Accion, primario: bool, activo: bool, der: f32, y: f32) -> f32 {
        let alto = self.px(crate::diseno::alto::CONTROL);
        let an = (self.medir(s, 14.0, primario) + self.px(32.0)).max(if primario { self.px(96.0) } else { 0.0 });
        let r = rect(der - an, y, der, y + alto);
        let rad = self.px(crate::diseno::radio::CONTROL as f32);
        let encima = activo && self.hover == Some(a);
        let hundido = encima && self.apretado == Some(a);
        let t = crate::tema::t();
        let (fondo_b, letra) = if !activo {
            (mezcla(tarjeta(), texto_c(), 0.07), tinta(0.4))
        } else if primario {
            (t.acento, crate::tema::sobre_acento())
        } else {
            (mezcla(tarjeta(), texto_c(), 0.07), texto_c())
        };
        let hacia = if t.claro && primario { rgba(0.0, 0.0, 0.0, 1.0) } else { texto_c() };
        let f = mezcla(fondo_b, hacia, if hundido { 0.16 } else if encima { 0.08 } else { 0.0 });
        self.caja(r, rad, D2D1_COLOR_F { a: 1.0, ..f });
        if !primario || !activo {
            self.borde(r, rad, tinta(if encima { 0.18 } else { 0.10 }), 1.0);
        }
        self.texto_en(s, 14.0, primario, r, letra, DWRITE_TEXT_ALIGNMENT_CENTER);
        if activo {
            self.zonas.push((r, a));
        }
        r.left
    }

    /// Barra de avance que se mueve aunque no se sepa cuánto falta.
    fn avance(&mut self, f: Option<f32>) {
        let r = rect(self.x, self.y, self.x + self.w, self.y + self.px(6.0));
        self.caja(r, self.px(3.0), tinta(0.10));
        let lleno = match f {
            Some(f) => rect(r.left, r.top, r.left + (r.right - r.left) * f.clamp(0.0, 1.0), r.bottom),
            None => {
                let k = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() % 1600) as f32 / 1600.0;
                let t = crate::diseno::movimiento::estandar(1.0 - (k * 2.0 - 1.0).abs());
                let an = (r.right - r.left) * 0.3;
                let x = r.left + (r.right - r.left - an) * t;
                rect(x, r.top, x + an, r.bottom)
            }
        };
        if lleno.right - lleno.left > 0.5 {
            self.caja(lleno, self.px(3.0), crate::tema::acento());
        }
        self.y += self.px(6.0);
    }
}

fn pintar() {
    con(|d| {
        let (w, h) = tam(d.hwnd);
        if d.surface.is_none() {
            d.surface = Surface::new(&d.gpu, d.hwnd, w as u32, h as u32).ok();
        }
        let Some(s) = d.surface.as_mut() else { return };
        if s.resize(w as u32, h as u32).is_err() {
            return;
        }
        let dc = s.dc.clone();
        let dw = d.gpu.dwrite.clone();
        let mut l = Lienzo { dc: &dc, dw: &dw, d: d.dpi, x: M * d.dpi, y: M * d.dpi, w: w - 2.0 * M * d.dpi, zonas: Vec::new(), campos: Vec::new(), hover: d.hover, hover_campo: d.hover_campo, apretado: d.apretado };
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&fondo()));
            contenido(d, &mut l, h);
            let _ = dc.EndDraw(None, None);
        }
        if let Some(s) = d.surface.as_ref() {
            let _ = s.present();
        }
        d.zonas = l.zonas;
        d.campos = l.campos;
    });
}

fn tam(h: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    ((r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32)
}

/// Dibuja todo; al final ajusta el alto de la ventana a lo que ocupó.
fn contenido(d: &mut Dlg, l: &mut Lienzo, h: f32) {
    let estado = d.estado.clone();
    let estado = estado.lock().unwrap_or_else(|e| e.into_inner());
    // ---- Título ----
    let (titulo, detalle) = match &d.modo {
        Modo::Comprimir { rutas, tam, .. } => (tr("Comprimir").to_string(), format!("{} · {}", if let [r] = &rutas[..] { datos::nombre_de(r) } else { fmt("{} elementos", &[&rutas.len()]) }, datos::tamano(*tam))),
        Modo::Extraer { archivo, .. } => (tr("Tiene contraseña").to_string(), datos::nombre_de(archivo)),
    };
    let r = rect(l.x, l.y, l.x + l.w, l.y + l.px(28.0));
    l.texto_en(&titulo, crate::diseno::tipo::TITULO + 2.0, true, r, texto_c(), DWRITE_TEXT_ALIGNMENT_LEADING);
    l.y += l.px(30.0);
    let r = rect(l.x, l.y, l.x + l.w, l.y + l.px(20.0));
    l.texto_en(&detalle, 13.5, false, r, tenue(), DWRITE_TEXT_ALIGNMENT_LEADING);
    l.y += l.px(20.0);
    l.espacio(18.0);

    match &*estado {
        Estado::Editando => {
            drop(estado);
            formulario(d, l);
        }
        Estado::Trabajando(desde) => {
            let titulo = if matches!(d.modo, Modo::Comprimir { .. }) { tr("Comprimiendo…") } else { tr("Extrayendo…") };
            let (hecho, total) = comprimir::progreso();
            let f = (total > 0).then(|| (hecho as f32 / total as f32).min(1.0));
            let s = desde.elapsed().as_secs_f64();
            // Velocidad y tiempo restante, como 7-Zip.
            let mut linea = f.map(|f| format!("{:.0} %", f * 100.0)).unwrap_or_default();
            if s > 1.0 && hecho > 0 {
                let vel = hecho as f64 / s;
                linea += &format!("  ·  {}/s", datos::tamano(vel as u64));
                if total > hecho && vel > 0.0 {
                    let falta = ((total - hecho) as f64 / vel).ceil() as u64;
                    let t = if falta >= 60 { format!("{} min {} s", falta / 60, falta % 60) } else { format!("{falta} s") };
                    linea += &format!("  ·  {}", fmt("quedan {}", &[&t]));
                }
            }
            let r = rect(l.x, l.y, l.x + l.w, l.y + l.px(22.0));
            l.texto_en(titulo, 15.0, true, r, texto_c(), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.texto_en(&linea, 13.0, false, r, tenue(), DWRITE_TEXT_ALIGNMENT_TRAILING);
            l.y += l.px(30.0);
            l.avance(f);
            l.espacio(24.0);
            let der = l.x + l.w;
            let y = l.y;
            l.boton(tr("Cancelar"), Accion::Cancelar, false, true, der, y);
            l.y += l.px(crate::diseno::alto::CONTROL);
        }
        Estado::Listo(p, t) => {
            let (p, t) = (p.clone(), t.clone());
            drop(estado);
            // Marca de listo: un círculo del color «bien» con su visto.
            let cy = l.y + l.px(16.0);
            let ok = crate::tema::estado(crate::tema::Estado::Bien);
            l.caja(rect(l.x, cy - l.px(16.0), l.x + l.px(32.0), cy + l.px(16.0)), l.px(16.0), D2D1_COLOR_F { a: 0.18, ..ok });
            l.texto_en("✓", 16.0, true, rect(l.x, cy - l.px(16.0), l.x + l.px(32.0), cy + l.px(16.0)), ok, DWRITE_TEXT_ALIGNMENT_CENTER);
            l.texto_en(&datos::nombre_de(&p), 15.0, true, rect(l.x + l.px(44.0), cy - l.px(16.0), l.x + l.w, cy + l.px(2.0)), texto_c(), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.texto_en(&t, 12.5, false, rect(l.x + l.px(44.0), cy + l.px(2.0), l.x + l.w, cy + l.px(18.0)), tenue(), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.y += l.px(44.0);
            l.espacio(16.0);
            let (der, y) = (l.x + l.w, l.y);
            let x = l.boton(tr("Mostrar en la carpeta"), Accion::Mostrar, true, true, der, y);
            l.boton(tr("Cerrar"), Accion::Cerrar, false, true, x - l.px(8.0), y);
            l.y += l.px(crate::diseno::alto::CONTROL);
        }
        Estado::Error(e) => {
            let e = e.clone();
            drop(estado);
            l.parrafo(&e, 14.0, false, crate::tema::estado(crate::tema::Estado::Peligro));
            l.espacio(20.0);
            let (der, y) = (l.x + l.w, l.y);
            l.boton(tr("Volver"), Accion::Volver, false, true, der, y);
            l.y += l.px(crate::diseno::alto::CONTROL);
        }
    }
    l.espacio(M);
    // Alto justo para el contenido: los botones siempre se ven.
    let alto = l.y;
    if (alto - h).abs() > 1.0 {
        d.alto = alto;
        if h > 2.0 && unsafe { IsWindowVisible(d.hwnd).as_bool() } {
            let (an, al) = marco(d.hwnd, ANCHO * d.dpi, alto);
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(d.hwnd, &mut wr);
                let _ = SetWindowPos(d.hwnd, None, wr.left, wr.top, an, al, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
            }
        }
    } else {
        d.alto = alto;
    }
}

fn formulario(d: &mut Dlg, l: &mut Lienzo) {
    match &d.modo {
        Modo::Extraer { mala, .. } => {
            let mala = *mala;
            let an = l.w - l.px(80.0);
            l.campo(&d.clave, Cual::Clave, d.foco == Some(Cual::Clave), tr("Contraseña"), !d.ver, an);
            let y = l.y;
            ver_clave(l, d.ver, l.x + an + l.px(10.0), y);
            l.y += l.px(34.0);
            if mala {
                l.espacio(8.0);
                l.parrafo(tr("Esa no es la contraseña."), 13.0, false, crate::tema::estado(crate::tema::Estado::Peligro));
            }
            l.espacio(22.0);
            let (der, y) = (l.x + l.w, l.y);
            let x = l.boton(tr("Extraer"), Accion::Principal, true, !d.clave.texto.is_empty(), der, y);
            l.boton(tr("Cancelar"), Accion::Cerrar, false, true, x - l.px(8.0), y);
            l.y += l.px(crate::diseno::alto::CONTROL);
        }
        Modo::Comprimir { formato, nivel, con_clave, partes, en_gb, dic, con_rar, tam, .. } => {
            let (formato, nivel, con_clave, partes, en_gb, dic, con_rar, tam) = (*formato, *nivel, *con_clave, *partes, *en_gb, *dic, *con_rar, *tam);
            // Nombre
            l.rotulo(tr("Nombre"));
            let ext = format!(".{}", formato.ext());
            let ancho_ext = l.medir(&ext, 14.0, false) + l.px(16.0);
            l.campo(&d.nombre, Cual::Nombre, d.foco == Some(Cual::Nombre), "", false, l.w - ancho_ext);
            let r = rect(l.x + l.w - ancho_ext + l.px(10.0), l.y, l.x + l.w, l.y + l.px(34.0));
            l.texto_en(&ext, 14.0, false, r, tenue(), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.y += l.px(34.0);
            l.espacio(18.0);
            // Formato
            l.rotulo(tr("Formato"));
            let mut f = vec![(Formato::Zip, "ZIP"), (Formato::SieteZ, "7z"), (Formato::TarZst, "tar.zst"), (Formato::TarGz, "tar.gz"), (Formato::Tar, "tar")];
            if con_rar {
                f.push((Formato::Rar, "RAR"));
            }
            l.segmentos(formato, &f, Accion::Formato, true, None);
            l.ayuda(ayuda_formato(formato));
            l.espacio(18.0);
            // Nivel
            l.rotulo(tr("Nivel"));
            l.segmentos(nivel, &[(Nivel::Ninguno, tr("Ninguno")), (Nivel::Rapido, tr("Rápido")), (Nivel::Normal, tr("Normal")), (Nivel::Maximo, tr("Máximo"))], Accion::Nivel, formato.admite_nivel(), None);
            l.espacio(18.0);
            // Contraseña
            l.rotulo(tr("Contraseña"));
            if !formato.admite_clave() {
                l.parrafo(tr("Este formato no admite contraseña. Para proteger, elige ZIP o 7z."), 12.5, false, tenue());
            } else {
                l.segmentos(con_clave, &[(false, tr("Ninguna")), (true, tr("Establecer"))], Accion::ConClave, true, None);
                if con_clave {
                    l.espacio(10.0);
                    let an = (l.w - l.px(80.0) - l.px(10.0)) / 2.0;
                    let (x0, y) = (l.x, l.y);
                    l.campo(&d.clave, Cual::Clave, d.foco == Some(Cual::Clave), tr("Contraseña"), !d.ver, an);
                    l.x = x0 + an + l.px(10.0);
                    l.campo(&d.clave2, Cual::Clave2, d.foco == Some(Cual::Clave2), tr("Repetir"), !d.ver, an);
                    l.x = x0;
                    ver_clave(l, d.ver, x0 + 2.0 * an + l.px(20.0), y);
                    l.y += l.px(34.0);
                    l.ayuda(if formato == Formato::SieteZ { tr("Cifra el contenido y los nombres. Si la olvidas, no hay forma de recuperarlo.") } else { tr("Cifra el contenido; los nombres se siguen viendo. Si la olvidas, no hay forma de recuperarlo.") });
                }
            }
            l.espacio(18.0);
            // Partes
            l.rotulo(tr("Dividir en partes"));
            l.segmentos(partes, &[(Partes::No, tr("No")), (Partes::Correo, tr("Correo 25 MB")), (Partes::Discord, "Discord 10 MB"), (Partes::Usb, "USB 4 GB"), (Partes::Otro, tr("Otro"))], Accion::Partes, true, None);
            if partes == Partes::Otro {
                l.espacio(10.0);
                let y = l.y;
                l.campo(&d.otro, Cual::Otro, d.foco == Some(Cual::Otro), "", false, l.px(110.0));
                let x0 = l.x;
                l.x += l.px(122.0);
                l.y = y;
                l.segmentos(en_gb, &[(false, "MB"), (true, "GB")], Accion::EnGb, true, Some(120.0));
                l.x = x0;
                l.y = y + l.px(34.0);
            }
            if partes == Partes::Usb {
                l.ayuda(tr("Las memorias USB en formato FAT32 no aceptan archivos de 4 GB o más."));
            }
            if let Some(t) = tam_parte(partes, &d.otro.texto, en_gb).filter(|t| *t >= MB) {
                let n = tam.div_ceil(t);
                l.ayuda(&if n <= 1 { tr("Cabe en una sola parte.").to_string() } else { fmt("Hasta {} partes, terminadas en .001, .002… Se abren con Vantel o 7-Zip.", &[&n]) });
            }
            // Diccionario de 7z
            if formato == Formato::SieteZ && nivel != Nivel::Ninguno {
                l.espacio(18.0);
                l.rotulo(tr("Tamaño del diccionario"));
                l.segmentos(dic, &[(0, tr("Según el nivel")), (16, "16 MB"), (64, "64 MB"), (256, "256 MB"), (1024, "1 GB")], Accion::Dic, true, None);
                l.ayuda(if dic >= 256 { tr("Achica más los datos repetidos, pero usa mucha memoria, también al extraer.") } else { tr("Más grande achica más y usa más memoria.") });
            }
            // Botones y lo que falta para poder crear.
            l.espacio(26.0);
            let problema = problema(d);
            let (der, y) = (l.x + l.w, l.y);
            let x = l.boton(tr("Crear"), Accion::Principal, true, problema.is_none(), der, y);
            let x = l.boton(tr("Cancelar"), Accion::Cerrar, false, true, x - l.px(8.0), y);
            if let Some(p) = problema {
                let r = rect(l.x, y, x - l.px(12.0), y + l.px(crate::diseno::alto::CONTROL));
                l.texto_en(p, 12.5, false, r, crate::tema::estado(crate::tema::Estado::Aviso), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            l.y += l.px(crate::diseno::alto::CONTROL);
        }
    }
}

/// Casilla «Ver» al lado de las contraseñas.
fn ver_clave(l: &mut Lienzo, ver: bool, x: f32, y: f32) {
    let r = rect(x, y, x + l.px(70.0), y + l.px(34.0));
    let caja = rect(r.left, r.top + l.px(8.0), r.left + l.px(18.0), r.top + l.px(26.0));
    if ver {
        l.caja(caja, l.px(5.0), crate::tema::acento());
        l.texto_en("✓", 12.0, true, caja, crate::tema::sobre_acento(), DWRITE_TEXT_ALIGNMENT_CENTER);
    } else {
        l.borde(caja, l.px(5.0), tinta(if l.hover == Some(Accion::VerClave) { 0.5 } else { 0.3 }), l.px(1.5));
    }
    l.texto_en(tr("Ver"), 13.5, false, rect(caja.right + l.px(8.0), r.top, r.right, r.bottom), texto_c(), DWRITE_TEXT_ALIGNMENT_LEADING);
    l.zonas.push((r, Accion::VerClave));
}

fn tam_parte(p: Partes, otro: &str, en_gb: bool) -> Option<u64> {
    Some(match p {
        Partes::No => return None,
        // Un poco menos que el límite: el correo agrega lo suyo.
        Partes::Correo => 24 * MB,
        Partes::Discord => 10 * MB - 100 * 1024,
        Partes::Usb => 4095 * MB,
        Partes::Otro => {
            let n: f64 = otro.trim().replace(',', ".").parse().ok().filter(|n: &f64| *n > 0.0 && n.is_finite())?;
            ((n * if en_gb { 1024.0 } else { 1.0 }) * MB as f64) as u64
        }
    })
}

fn problema(d: &Dlg) -> Option<&'static str> {
    let Modo::Comprimir { formato, con_clave, partes, en_gb, .. } = &d.modo else { return None };
    let n = d.nombre.texto.trim();
    if n.is_empty() {
        return Some(tr("Escribe un nombre."));
    }
    if n.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
        return Some(tr("El nombre no puede tener estos caracteres: \\ / : * ? \" < > |"));
    }
    if formato.admite_clave() && *con_clave {
        if d.clave.texto.is_empty() {
            return Some(tr("Escribe la contraseña."));
        }
        if d.clave.texto != d.clave2.texto {
            return Some(tr("Las contraseñas no coinciden."));
        }
    }
    if *partes != Partes::No && tam_parte(*partes, &d.otro.texto, *en_gb).is_none_or(|t| t < MB) {
        return Some(tr("Cada parte tiene que ser de 1 MB o más."));
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Trabajo
// ---------------------------------------------------------------------------------------------

fn avisar_hecho(h: isize) {
    unsafe {
        let _ = PostMessageW(HWND(h as *mut _), WM_HECHO, WPARAM(0), LPARAM(0));
    }
}

fn empezar(d: &mut Dlg) {
    let (estado, h) = (d.estado.clone(), d.hwnd.0 as isize);
    match &mut d.modo {
        Modo::Comprimir { dir, rutas, tam, formato, nivel, con_clave, partes, en_gb, dic, .. } => {
            let o = Opciones {
                formato: *formato,
                nivel: *nivel,
                clave: (*con_clave && formato.admite_clave()).then(|| d.clave.texto.clone()),
                partes: tam_parte(*partes, &d.otro.texto, *en_gb),
                diccionario: (*dic > 0 && *formato == Formato::SieteZ).then_some(*dic),
            };
            let destino = destino(dir, d.nombre.texto.trim(), *formato);
            let (rutas, antes) = (rutas.clone(), *tam);
            *estado.lock().unwrap() = Estado::Trabajando(Instant::now());
            std::thread::spawn(move || {
                let r = match empaque::crear(&destino, &rutas, &o) {
                    Ok((p, n)) => {
                        let (mut tam, mut partes) = (std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0), 1);
                        if let Some(b) = empaque::base_de_partes(&p) {
                            while let Ok(m) = std::fs::metadata(b.with_file_name(format!("{}.{:03}", datos::nombre_de(&b), partes + 1))) {
                                tam += m.len();
                                partes += 1;
                            }
                        }
                        let ahorro = if antes > 0 { (100.0 - tam as f64 * 100.0 / antes as f64).max(0.0).round() as i64 } else { 0 };
                        let mut t = fmt("{} archivos · {} ({} % menos)", &[&n, &datos::tamano(tam), &ahorro]);
                        if partes > 1 {
                            t += &format!(" · {}", fmt("{} partes. Para abrirlo, junta todas en una carpeta.", &[&partes]));
                        }
                        Estado::Listo(p, t)
                    }
                    Err(e) if empaque::es_cancelado(&e) => Estado::Error(tr("Compresión cancelada.").into()),
                    Err(e) => Estado::Error(fmt("No se pudo comprimir: {}", &[&e])),
                };
                *estado.lock().unwrap() = r;
                avisar_hecho(h);
            });
        }
        Modo::Extraer { archivo, mala } => {
            *mala = false;
            let (a, clave) = (archivo.clone(), d.clave.texto.clone());
            *estado.lock().unwrap() = Estado::Trabajando(Instant::now());
            std::thread::spawn(move || {
                let dir = a.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let destino = comprimir::libre(&dir, &comprimir::base_de(&a), "");
                let r = empaque::extraer(&a, &destino, Some(&clave));
                if r.is_err() {
                    // La carpeta es nueva y solo tiene lo que se alcanzó a extraer.
                    let _ = std::fs::remove_dir_all(&destino);
                }
                *estado.lock().unwrap() = match r {
                    Ok(()) => Estado::Listo(comprimir::aplanar(&destino, &dir), tr("Extraído").into()),
                    // Contraseña equivocada: se vuelve a pedir.
                    Err(empaque::Fallo::Clave) => Estado::Error(String::new()),
                    Err(empaque::Fallo::Otro(e)) if empaque::es_cancelado(&e) => Estado::Error(tr("Extracción cancelada.").into()),
                    Err(empaque::Fallo::Otro(e)) => Estado::Error(fmt("No se pudo extraer: {}", &[&e])),
                };
                avisar_hecho(h);
            });
        }
    }
}

fn destino(dir: &Path, nombre: &str, formato: Formato) -> PathBuf {
    let ext = formato.ext();
    let n = nombre.strip_suffix(&format!(".{ext}")).unwrap_or(nombre);
    // Tampoco se pisan las partes de otro comprimido con el mismo nombre.
    let mut p = comprimir::libre(dir, n, ext);
    let mut k = 2;
    while p.with_file_name(format!("{}.001", datos::nombre_de(&p))).exists() {
        p = comprimir::libre(dir, &format!("{n} ({k})"), ext);
        k += 1;
    }
    p
}

fn hacer(a: Accion) {
    let cerrar = |h: HWND| unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    };
    con(|d| {
        match a {
            Accion::Formato(f) => {
                if let Modo::Comprimir { formato, .. } = &mut d.modo {
                    *formato = f;
                }
            }
            Accion::Nivel(n) => {
                if let Modo::Comprimir { nivel, .. } = &mut d.modo {
                    *nivel = n;
                }
            }
            Accion::ConClave(c) => {
                if let Modo::Comprimir { con_clave, .. } = &mut d.modo {
                    *con_clave = c;
                    if c {
                        d.foco = Some(Cual::Clave);
                    }
                }
            }
            Accion::Partes(p) => {
                if let Modo::Comprimir { partes, .. } = &mut d.modo {
                    *partes = p;
                    if p == Partes::Otro {
                        d.foco = Some(Cual::Otro);
                    }
                }
            }
            Accion::EnGb(g) => {
                if let Modo::Comprimir { en_gb, .. } = &mut d.modo {
                    *en_gb = g;
                }
            }
            Accion::Dic(x) => {
                if let Modo::Comprimir { dic, .. } = &mut d.modo {
                    *dic = x;
                }
            }
            Accion::VerClave => d.ver = !d.ver,
            Accion::Principal => {
                let listo = match &d.modo {
                    Modo::Comprimir { .. } => problema(d).is_none(),
                    Modo::Extraer { .. } => !d.clave.texto.is_empty(),
                };
                if listo && matches!(*d.estado.lock().unwrap(), Estado::Editando) {
                    empezar(d);
                }
            }
            Accion::Cancelar => comprimir::cancelar(),
            Accion::Mostrar => {
                if let Estado::Listo(p, _) = &*d.estado.lock().unwrap() {
                    if let Some(dir) = p.parent() {
                        let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(dir).spawn();
                    }
                }
                cerrar(d.hwnd);
            }
            Accion::Cerrar => cerrar(d.hwnd),
            Accion::Volver => *d.estado.lock().unwrap() = Estado::Editando,
        }
    });
    repintar();
}

fn repintar() {
    if let Some(h) = con(|d| d.hwnd) {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// El campo que recibe el teclado.
fn campo_activo(d: &mut Dlg) -> Option<&mut Campo> {
    match d.foco? {
        Cual::Nombre => Some(&mut d.nombre),
        Cual::Clave => Some(&mut d.clave),
        Cual::Clave2 => Some(&mut d.clave2),
        Cual::Otro => Some(&mut d.otro),
    }
}

/// Los campos que se ven, en orden (para Tab).
fn campos_visibles(d: &Dlg) -> Vec<Cual> {
    d.campos.iter().map(|c| c.1).collect()
}

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn dentro(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            pintar();
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            repintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|d| d.dpi = (wp.0 & 0xFFFF) as f32 / 96.0);
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_HECHO => {
            // La contraseña equivocada vuelve al formulario con el aviso.
            con(|d| {
                let mut e = d.estado.lock().unwrap();
                if matches!(&*e, Estado::Error(t) if t.is_empty()) {
                    *e = Estado::Editando;
                    drop(e);
                    if let Modo::Extraer { mala, .. } = &mut d.modo {
                        *mala = true;
                    }
                    d.clave.texto.clear();
                    d.clave.cursor = 0;
                    d.foco = Some(Cual::Clave);
                }
            });
            repintar();
            LRESULT(0)
        }
        WM_TIMER => {
            // El avance se mueve mientras trabaja; si no, solo cambia algo cuando el cursor del campo
            // parpadea (cada 530 ms), y nada si la ventana no esta al frente o esta minimizada.
            let hace_falta = con(|d| {
                if matches!(*d.estado.lock().unwrap(), Estado::Trabajando(_)) {
                    return true;
                }
                let al_frente = unsafe { GetForegroundWindow() } == d.hwnd && !unsafe { IsIconic(d.hwnd) }.as_bool();
                let ahora = if al_frente && matches!(*d.estado.lock().unwrap(), Estado::Editando) { campo_activo(d).map(|c| c.cursor_visible()) } else { None };
                std::mem::replace(&mut d.cursor, ahora) != ahora
            })
            .unwrap_or(true);
            if hace_falta {
                repintar();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            con(|d| {
                d.hover = d.zonas.iter().rev().find(|(r, _)| dentro(r, x, y)).map(|z| z.1);
                d.hover_campo = d.campos.iter().find(|(r, _)| dentro(r, x, y)).map(|c| c.1);
                let mano = d.hover.is_some();
                let _ = SetCursor(LoadCursorW(None, if d.hover_campo.is_some() { IDC_IBEAM } else if mano { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
            });
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            repintar();
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => LRESULT(1),
        0x02A3 => {
            con(|d| {
                d.hover = None;
                d.hover_campo = None;
            });
            repintar();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = punto(lp);
            con(|d| {
                d.apretado = d.zonas.iter().rev().find(|(r, _)| dentro(r, x, y)).map(|z| z.1);
                if let Some(c) = d.campos.iter().find(|(r, _)| dentro(r, x, y)).map(|c| c.1) {
                    d.foco = Some(c);
                    // El cursor va al final: se sigue escribiendo donde estaba.
                    if let Some(f) = campo_activo(d) {
                        f.fin();
                    }
                }
            });
            repintar();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            let a = con(|d| {
                let a = d.apretado.take();
                a.filter(|a| d.zonas.iter().any(|(r, z)| z == a && dentro(r, x, y)))
            })
            .flatten();
            if let Some(a) = a {
                hacer(a);
            }
            repintar();
            LRESULT(0)
        }
        WM_CHAR => {
            let u = wp.0 as u16;
            // Las teclas de control se atienden en WM_KEYDOWN.
            if u >= 0x20 && u != 0x7F {
                con(|d| {
                    if let Some(f) = campo_activo(d) {
                        f.caracter(u);
                    }
                });
                repintar();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let k = VIRTUAL_KEY(wp.0 as u16);
            match k {
                VK_RETURN => hacer(Accion::Principal),
                VK_ESCAPE => {
                    let trabajando = con(|d| matches!(*d.estado.lock().unwrap(), Estado::Trabajando(_))).unwrap_or(false);
                    hacer(if trabajando { Accion::Cancelar } else { Accion::Cerrar });
                }
                VK_TAB => {
                    let atras = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    con(|d| {
                        let l = campos_visibles(d);
                        if !l.is_empty() {
                            let i = d.foco.and_then(|f| l.iter().position(|c| *c == f)).unwrap_or(0);
                            let n = l.len();
                            d.foco = Some(l[if atras { (i + n - 1) % n } else { (i + 1) % n }]);
                            if let Some(f) = campo_activo(d) {
                                f.fin();
                            }
                        }
                    });
                }
                _ => {
                    con(|d| {
                        let h = d.hwnd;
                        let Some(f) = campo_activo(d) else { return };
                        match k {
                            VK_BACK => f.atras(ctrl),
                            VK_DELETE => f.adelante(),
                            VK_LEFT => f.izq(ctrl),
                            VK_RIGHT => f.der(ctrl),
                            VK_HOME => f.inicio(),
                            VK_END => f.fin(),
                            _ if ctrl && k.0 == b'V' as u16 => {
                                if let Some(t) = crate::explorador::ops::texto_leer(h) {
                                    f.insertar(&t);
                                }
                            }
                            _ => {}
                        }
                    });
                }
            }
            repintar();
            LRESULT(0)
        }
        WM_CLOSE => {
            // Cerrar mientras trabaja cancela primero.
            if con(|d| matches!(*d.estado.lock().unwrap(), Estado::Trabajando(_))).unwrap_or(false) {
                comprimir::cancelar();
            }
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

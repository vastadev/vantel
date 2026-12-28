//! Buscador flotante (Alt+Espacio), al estilo Spotlight.
//!
//! Una pildora de busqueda al centro de la pantalla, con desenfoque. Sin texto muestra tus apps
//! mas usadas; al escribir busca al instante en apps, ajustes, archivos, cuentas y la web (el
//! mismo indice del menu Inicio). Flechas para elegir, Enter abre, Ctrl+Enter abre la carpeta,
//! Esc borra o cierra. Se cierra solo al cambiar a otra ventana.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::indice::{self, Clase, Entrada};
use crate::render::{self, rect, rgba, Surface};

const CLASE: PCWSTR = w!("Vantel_Buscador");
const TIMER_ANIM: usize = 1;
const TIMER_CURSOR: usize = 2;
const TIMER_INDICE: usize = 3;

/// Medidas en puntos (antes de la escala del monitor).
const ANCHO: f32 = 680.0;
const CAJA: f32 = 64.0;
const FILA: f32 = 50.0;
const MAX_FILAS: usize = 8;
const ICONO: f32 = 30.0;
const ABRIR_S: f32 = 0.16;

struct Buscador {
    hwnd: HWND,
    surface: Option<Surface>,
    dpi: f32,
    texto: String,
    /// Todo lo escrito esta elegido (Ctrl+A): la proxima letra lo reemplaza.
    todo: bool,
    cursor: bool,
    lista: Vec<Entrada>,
    /// Version del indice con que se armo `lista`.
    version: u64,
    sel: usize,
    /// Primera fila visible (para bajar con las flechas en listas largas).
    desde: usize,
    hover: Option<usize>,
    zonas: Vec<(usize, D2D_RECT_F)>,
    /// Boton «Abrir la ubicación» de cada fila que lo tiene.
    carpetas: Vec<(usize, D2D_RECT_F)>,
    sobre_carpeta: bool,
    abierto_en: Instant,
    /// Arriba de la ventana en pixeles (queda fija; crece hacia abajo).
    arriba: i32,
    izq: i32,
}

thread_local! {
    static B: RefCell<Option<Buscador>> = const { RefCell::new(None) };
    static ICONOS: RefCell<HashMap<String, Option<ID2D1Bitmap1>>> = RefCell::new(HashMap::new());
}

fn con<R>(f: impl FnOnce(&mut Buscador) -> R) -> Option<R> {
    B.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn abierto() -> bool {
    B.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(false))
}

/// Abre el buscador o, si ya estaba abierto, lo cierra.
pub fn alternar() {
    if abierto() {
        cerrar();
        return;
    }
    indice::iniciar();
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // Monitor del mouse: centrado y a un cuarto de la altura, como Spotlight.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcWork;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(hwnd) = CreateWindowExW(ex, CLASE, crate::i18n::w("Buscar en Vantel"), WS_POPUP, m.left, m.top, 10, 10, None, None, hinst, None) else { return };
        let d = (GetDpiForWindow(hwnd) as f32 / 96.0).max(1.0);
        let ancho = (ANCHO * d) as i32;
        let izq = m.left + ((m.right - m.left) - ancho) / 2;
        let arriba = m.top + ((m.bottom - m.top) as f32 * 0.24) as i32;
        let esquina = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &esquina as *const _ as *const _, std::mem::size_of_val(&esquina) as u32);
        B.with(|b| {
            *b.borrow_mut() = Some(Buscador {
                hwnd,
                surface: None,
                dpi: d,
                texto: String::new(),
                todo: false,
                cursor: true,
                lista: Vec::new(),
                version: 0,
                sel: 0,
                desde: 0,
                hover: None,
                zonas: Vec::new(),
                carpetas: Vec::new(),
                sobre_carpeta: false,
                abierto_en: Instant::now(),
                arriba,
                izq,
            })
        });
        actualizar_lista();
        render::desenfoque(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        SetTimer(hwnd, TIMER_ANIM, 10, None);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        SetTimer(hwnd, TIMER_INDICE, 600, None);
    }
    pintar();
}

pub fn cerrar() {
    let h = B.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.take().map(|x| x.hwnd)));
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// Apps mas usadas (desde el menu Inicio o desde aqui), para mostrar sin texto.
fn frecuentes() -> Vec<Entrada> {
    let usos = crate::menu_inicio::usos();
    let mut v: Vec<(u32, Entrada)> = indice::apps().into_iter().filter_map(|e| usos.get(&e.ruta.to_lowercase()).map(|n| (*n, e))).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nombre.cmp(&b.1.nombre)));
    let mut vistos = std::collections::HashSet::new();
    v.into_iter().map(|x| x.1).filter(|e| vistos.insert(indice::plegar(&e.nombre))).take(MAX_FILAS).collect()
}

fn actualizar_lista() {
    let texto = con(|b| b.texto.clone()).unwrap_or_default();
    let version = indice::version();
    let lista = if texto.trim().is_empty() { frecuentes() } else { indice::buscar(&texto, 40) };
    con(|b| {
        b.lista = lista;
        b.version = version;
        b.sel = 0;
        b.desde = 0;
        b.hover = None;
    });
    ajustar_tamano();
}

/// La ventana mide justo la caja mas las filas visibles.
fn ajustar_tamano() {
    con(|b| {
        let filas = b.lista.len().min(MAX_FILAS);
        let extra = if filas > 0 { 8.0 + filas as f32 * FILA + 8.0 } else { 0.0 };
        let alto = ((CAJA + extra + if b.texto.trim().is_empty() && filas > 0 { 26.0 } else { 0.0 }) * b.dpi) as i32;
        unsafe {
            let _ = SetWindowPos(b.hwnd, HWND_TOPMOST, b.izq, b.arriba, (ANCHO * b.dpi) as i32, alto, SWP_NOACTIVATE);
        }
    });
}

fn mover(paso: i32) {
    con(|b| {
        if b.lista.is_empty() {
            return;
        }
        let n = b.lista.len() as i32;
        b.sel = (b.sel as i32 + paso).rem_euclid(n) as usize;
        if b.sel < b.desde {
            b.desde = b.sel;
        } else if b.sel >= b.desde + MAX_FILAS {
            b.desde = b.sel + 1 - MAX_FILAS;
        }
    });
    pintar();
}

fn abrir(i: usize, ubicacion: bool) {
    let Some(e) = con(|b| b.lista.get(i).cloned()).flatten() else { return };
    if let Some(n) = e.ruta.strip_prefix("vantel:calc:") {
        crate::portapapeles::copiar_texto(n);
        cerrar();
        return;
    }
    if e.clase == Clase::Mas {
        cerrar();
        crate::buscar_mas::hacer(&e.ruta);
        return;
    }
    if crate::menu_inicio::es_suite(&e.ruta) {
        cerrar();
        crate::menu_inicio::abrir_suite(&e.ruta);
        return;
    }
    if !ubicacion && e.clase != Clase::Web {
        crate::menu_inicio::registrar_uso(&e.ruta);
    }
    let explorador = crate::con_app(|a| a.cfg.inicio.explorador.clone()).unwrap_or_default();
    cerrar();
    if ubicacion && matches!(e.clase, Clase::Archivo | Clase::Carpeta) {
        crate::abrir_ubicacion(&e.ruta);
    } else {
        crate::inicio::abrir(&e.ruta, &explorador);
    }
}

/// Si se puede mostrar donde esta en el disco.
fn tiene_ubicacion(e: &Entrada) -> bool {
    matches!(e.clase, Clase::Archivo | Clase::Carpeta) && e.ruta.contains(":\\")
}

/// Menu del clic derecho en un resultado.
fn menu(i: usize) {
    let Some((h, e)) = con(|b| b.lista.get(i).cloned().map(|e| (b.hwnd, e))).flatten() else { return };
    let tr = crate::i18n::tr;
    let paquete = crate::enviar::Paquete::archivos(vec![e.ruta.clone().into()]);
    let r = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, crate::i18n::w("Abrir"));
        if tiene_ubicacion(&e) {
            let _ = AppendMenuW(m, MF_STRING, 2, &windows::core::HSTRING::from(format!("{}\tCtrl+Enter", tr("Abrir la ubicación"))));
            let _ = AppendMenuW(m, MF_STRING, 3, crate::i18n::w("Copiar la ruta"));
            crate::enviar::submenu(m, &paquete, "");
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let r = crate::menu::seguir(m, p.x, p.y, h, &[]);
        let _ = DestroyMenu(m);
        r
    };
    match r {
        1 => abrir(i, false),
        2 => abrir(i, true),
        3 => {
            crate::portapapeles::copiar_texto(&e.ruta);
            cerrar();
        }
        r if crate::enviar::elegido(r as i32, &paquete).is_some() => cerrar(),
        _ => {}
    }
}

fn pintar() {
    crate::con_app(|app| {
        B.with(|m| {
            let Ok(mut g) = m.try_borrow_mut() else { return };
            let Some(b) = g.as_mut() else { return };
            dibujar(app, b);
        })
    });
}

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

fn etiqueta(c: Clase) -> &'static str {
    match c {
        Clase::App => crate::i18n::tr("App"),
        Clase::Ajuste => crate::i18n::tr("Ajuste de Windows"),
        Clase::Carpeta => crate::i18n::tr("Carpeta"),
        Clase::Archivo => crate::i18n::tr("Archivo"),
        Clase::Calculo => crate::i18n::tr("Enter copia el resultado"),
        Clase::Web => crate::i18n::tr("Web"),
        Clase::Mas => "",
    }
}

fn dibujar(app: &mut crate::App, b: &mut Buscador) {
    let (wf, hf) = tam(b.hwnd);
    if b.surface.is_none() {
        b.surface = Surface::new(&app.gpu, b.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = b.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = b.dpi;
    let px = |v: f32| v * d;
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let claro = tm.claro;
    let tinta = if claro { rgba(0.08, 0.09, 0.1, 1.0) } else { rgba(0.96, 0.97, 0.98, 1.0) };
    let tinta = if tm.refinado { tm.texto } else { tinta };
    let t = |a: f32| D2D1_COLOR_F { a, ..tinta };
    let p = (b.abierto_en.elapsed().as_secs_f32() / ABRIR_S).clamp(0.0, 1.0);
    let p = 1.0 - (1.0 - p).powi(3);
    let fuente = crate::tema::letra(&app.cfg.barra.estilo, &app.cfg.barra.fuente);
    let f_caja = render::text_format(&app.gpu.dwrite, &fuente, px(22.0), false).ok();
    let f_nombre = render::text_format(&app.gpu.dwrite, &fuente, px(14.5), false).ok();
    let f_detalle = render::text_format(&app.gpu.dwrite, &fuente, px(11.5), false).ok();
    let f_simbolo = render::text_format(&app.gpu.dwrite, crate::iconos::simbolos(), px(16.0), false).ok();
    let f_letra = render::text_format(&app.gpu.dwrite, &fuente, px(14.0), true).ok();

    // Iconos de las filas visibles: los trae la precarga del menu Inicio en segundo plano.
    let hasta = (b.desde + MAX_FILAS).min(b.lista.len());
    let mut faltan = Vec::new();
    ICONOS.with(|c| {
        let mut c = c.borrow_mut();
        for e in &b.lista[b.desde.min(hasta)..hasta] {
            let ruta = crate::buscar_mas::imagen(e).to_string();
            if matches!(e.clase, Clase::Calculo | Clase::Web) || ruta.is_empty() || ruta.starts_with("ms-settings:") || ruta.starts_with("vantel:") || c.contains_key(&ruta) {
                continue;
            }
            match crate::menu_inicio::precarga::tomar(&ruta) {
                Some(Some((w, h, px))) => {
                    c.insert(ruta, render::bitmap_bgra(&dc, w, h, &px));
                }
                Some(None) => {
                    c.insert(ruta, None);
                }
                None => faltan.push(ruta),
            }
        }
    });
    if !faltan.is_empty() {
        crate::menu_inicio::precarga::pedir(faltan, true);
        animar();
    }

    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        // Tinte sobre el desenfoque, con el color del tema.
        let fondo = if claro { rgba(0.97, 0.97, 0.98, 0.78 * p) } else { rgba(0.07, 0.08, 0.09, 0.80 * p) };
        let fondo = if tm.refinado { D2D1_COLOR_F { a: tm.panel_arriba.a * p, ..tm.panel_arriba } } else { fondo };
        if let Ok(br) = render::pincel(&dc, &fondo) {
            dc.FillRectangle(&rect(0.0, 0.0, wf, hf), &br);
        }
        // Lupa.
        if let Ok(br) = render::pincel(&dc, &t(0.55 * p)) {
            let (cx, cy) = (px(30.0), px(CAJA) / 2.0 - px(2.0));
            dc.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: px(8.5), radiusY: px(8.5) }, &br, px(2.2), None);
            dc.DrawLine(D2D_POINT_2F { x: cx + px(6.2), y: cy + px(6.2) }, D2D_POINT_2F { x: cx + px(12.0), y: cy + px(12.0) }, &br, px(2.4), None);
        }
        if let Some(f) = f_caja.as_ref() {
            let caja = rect(px(56.0), 0.0, wf - px(20.0), px(CAJA));
            if b.texto.is_empty() {
                render::draw_text(&dc, f, crate::i18n::tr("Buscar apps, archivos y ajustes"), caja, t(0.42 * p), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                if b.todo {
                    let ancho = render::medir(&app.gpu.dwrite, f, &b.texto).min(caja.right - caja.left);
                    if let Ok(br) = render::pincel(&dc, &D2D1_COLOR_F { a: 0.35 * p, ..tm.acento }) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(caja.left - px(3.0), px(CAJA / 2.0 - 15.0), caja.left + ancho + px(3.0), px(CAJA / 2.0 + 15.0)), radiusX: px(5.0), radiusY: px(5.0) }, &br);
                    }
                }
                let txt = format!("{}{}", b.texto, if b.cursor && !b.todo { "|" } else { "" });
                render::draw_text(&dc, f, &txt, caja, t(0.96 * p), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
        b.zonas.clear();
        b.carpetas.clear();
        if !b.lista.is_empty() {
            if let Ok(br) = render::pincel(&dc, &t(0.10 * p)) {
                dc.FillRectangle(&rect(0.0, px(CAJA), wf, px(CAJA) + px(1.0)), &br);
            }
            let mut y = px(CAJA) + px(8.0);
            if b.texto.trim().is_empty() {
                if let Some(f) = f_detalle.as_ref() {
                    render::draw_text(&dc, f, crate::i18n::tr("Más usadas"), rect(px(22.0), y, wf, y + px(22.0)), t(0.5 * p), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                y += px(26.0);
            }
            let iconos = ICONOS.with(|c| c.borrow().clone());
            for i in b.desde..hasta {
                let e = &b.lista[i];
                let fila = rect(px(8.0), y, wf - px(8.0), y + px(FILA));
                b.zonas.push((i, fila));
                if i == b.sel || b.hover == Some(i) {
                    let color = if i == b.sel { D2D1_COLOR_F { a: 0.9 * p, ..tm.acento } } else { t(0.07 * p) };
                    if let Ok(br) = render::pincel(&dc, &color) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fila, radiusX: px(12.0), radiusY: px(12.0) }, &br);
                    }
                }
                // En la fila elegida el texto va sobre el acento.
                let sobre = if i == b.sel { crate::tema::sobre(tm.acento) } else { tinta };
                let ts = |a: f32| D2D1_COLOR_F { a, ..sobre };
                let iq = rect(px(22.0), y + (px(FILA) - px(ICONO)) / 2.0, px(22.0) + px(ICONO), y + (px(FILA) + px(ICONO)) / 2.0);
                let suite_ok = crate::menu_inicio::es_suite(&e.ruta) && crate::menu_inicio::dibujar_icono_suite(&dc, &e.ruta, iq);
                match iconos.get(crate::buscar_mas::imagen(e)).cloned().flatten() {
                    _ if suite_ok => {}
                    Some(bm) => dc.DrawBitmap(&bm, Some(&iq), p, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                    None => {
                        if let Ok(br) = render::pincel(&dc, &ts(0.16 * p)) {
                            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: iq, radiusX: px(8.0), radiusY: px(8.0) }, &br);
                        }
                        // Los simbolos de Vantel, en el estilo que se haya elegido.
                        let glifo = match e.clase {
                            Clase::Mas => crate::buscar_mas::simbolo(&e.ruta),
                            Clase::Web => "red",
                            Clase::Ajuste => "ajustes",
                            _ => "",
                        };
                        if let (false, Ok(f)) = (glifo.is_empty(), render::icon_format(&app.gpu, &app.cfg.iconos.estilo, px(17.0))) {
                            render::draw_icono(&dc, &app.gpu.dwrite, &f, &crate::iconos::glifo(&app.cfg.iconos.estilo, glifo).to_string(), iq, ts(0.9 * p));
                        } else if let Some(f) = f_letra.as_ref() {
                            let ini = match e.clase {
                                Clase::Calculo => "=".to_string(),
                                _ => e.nombre.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(),
                            };
                            render::draw_text(&dc, f, &ini, iq, ts(0.9 * p), windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER);
                        }
                    }
                }
                let x = iq.right + px(14.0);
                // Archivos y carpetas: boton para ir a donde estan.
                let mut fin = fila.right - px(14.0);
                if tiene_ubicacion(e) && (i == b.sel || b.hover == Some(i)) {
                    let q = rect(fila.right - px(44.0), y + px(9.0), fila.right - px(12.0), y + px(41.0));
                    if b.sobre_carpeta && b.hover == Some(i) {
                        if let Ok(br) = render::pincel(&dc, &ts(0.18 * p)) {
                            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: px(8.0), radiusY: px(8.0) }, &br);
                        }
                    }
                    if let Some(f) = f_simbolo.as_ref() {
                        render::draw_text(&dc, f, "\u{ED25}", q, ts(0.9 * p), windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                    b.carpetas.push((i, q));
                    fin = q.left - px(8.0);
                }
                if let Some(f) = f_nombre.as_ref() {
                    render::draw_text(&dc, f, &e.nombre, rect(x, y + px(6.0), fin, y + px(28.0)), ts(0.96 * p), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if let Some(f) = f_detalle.as_ref() {
                    let det = if e.detalle.is_empty() || e.detalle == "App" { etiqueta(e.clase).to_string() } else { e.detalle.clone() };
                    render::draw_text(&dc, f, &det, rect(x, y + px(27.0), fin, y + px(45.0)), ts(0.6 * p), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                y += px(FILA);
            }
        }
        let _ = dc.EndDraw(None, None);
    }
    crate::lector::cuadro(b.hwnd, || {
        use crate::lector::{Pieza, Tipo};
        let mut v = vec![Pieza { nombre: crate::i18n::tr("Buscar").into(), valor: Some(b.texto.as_str().into()), foco: b.lista.is_empty(), ..Pieza::nueva(rect(0.0, 0.0, wf, px(CAJA)), Tipo::Campo) }];
        v.extend(b.zonas.iter().filter_map(|(i, r)| {
            let e = b.lista.get(*i)?;
            let det = if e.detalle.is_empty() || e.detalle == "App" { etiqueta(e.clase) } else { &e.detalle };
            Some(Pieza { nombre: format!("{}, {det}", e.nombre), foco: *i == b.sel, ..Pieza::nueva(*r, Tipo::Opcion) })
        }));
        v
    });
    if let Some(s) = b.surface.as_ref() {
        let _ = s.present();
    }
}

fn animar() {
    if let Some(h) = con(|b| b.hwnd) {
        unsafe {
            SetTimer(h, TIMER_ANIM, 10, None);
        }
    }
}

fn dentro(q: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= q.left && x < q.right && y >= q.top && y < q.bottom
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
    let punto = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                cerrar();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            cerrar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            pintar();
            let sigue = con(|b| b.abierto_en.elapsed().as_secs_f32() < ABRIR_S).unwrap_or(false);
            if !sigue {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            con(|b| b.cursor = !b.cursor);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_INDICE => {
            // Mientras esta abierto: si cambian las apps o los archivos se rehace la lista, sin
            // perder lo que estaba elegido.
            indice::refrescar_apps();
            let version = indice::version();
            let (_, _, indexando, _) = indice::estado();
            if con(|b| b.version != version || (indexando && b.lista.is_empty())).unwrap_or(false) {
                let antes = con(|b| (b.lista.get(b.sel).map(|e| e.ruta.clone()), b.desde)).unwrap_or_default();
                actualizar_lista();
                con(|b| {
                    if let Some(i) = antes.0.and_then(|r| b.lista.iter().position(|e| e.ruta == r)) {
                        b.sel = i;
                        b.desde = antes.1.min(i).max((i + 1).saturating_sub(MAX_FILAS));
                    }
                });
                pintar();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let cambio = con(|b| {
                b.cursor = true;
                // Con todo elegido, borrar o escribir parte de cero.
                if (c == 8 || c == 127 || c >= 32) && std::mem::take(&mut b.todo) {
                    b.texto.clear();
                    if c < 32 || c == 127 {
                        return true;
                    }
                }
                match c {
                    8 => b.texto.pop().is_some(),
                    127 => {
                        let t = b.texto.trim_end().to_string();
                        b.texto = t.rsplit_once(' ').map(|x| format!("{} ", x.0)).unwrap_or_default();
                        true
                    }
                    c if c >= 32 => char::from_u32(c).map(|ch| b.texto.push(ch)).is_some(),
                    _ => false,
                }
            })
            .unwrap_or(false);
            if cambio {
                actualizar_lista();
            }
            pintar();
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => {
                    let habia = con(|b| !b.texto.is_empty()).unwrap_or(false);
                    if habia {
                        con(|b| {
                            b.texto.clear();
                            b.todo = false;
                        });
                        actualizar_lista();
                        pintar();
                    } else {
                        cerrar();
                    }
                }
                VK_RETURN => {
                    if let Some(i) = con(|b| b.sel) {
                        abrir(i, ctrl);
                    }
                }
                VK_A if ctrl => {
                    con(|b| b.todo = !b.texto.is_empty());
                    pintar();
                }
                VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                    con(|b| b.todo = false);
                    pintar();
                }
                VK_DOWN => mover(1),
                VK_UP => mover(-1),
                VK_TAB => mover(if GetKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 }),
                // Alt+Espacio otra vez lo cierra.
                VK_SPACE if msg == WM_SYSKEYDOWN => cerrar(),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        // Que Alt+Espacio no abra el menu de sistema de esta ventana.
        WM_SYSCHAR => LRESULT(0),
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16;
            mover(if delta > 0 { -1 } else { 1 });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let cambio = con(|b| {
                let z = b.zonas.iter().find(|(_, q)| dentro(q, x, y)).map(|z| z.0);
                let c = b.carpetas.iter().any(|(_, q)| dentro(q, x, y));
                std::mem::replace(&mut b.sobre_carpeta, c) != c || std::mem::replace(&mut b.hover, z) != z
            })
            .unwrap_or(false);
            if cambio {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto();
            if let Some(i) = con(|b| b.zonas.iter().find(|(_, q)| dentro(q, x, y)).map(|z| z.0)).flatten() {
                let en_carpeta = con(|b| b.carpetas.iter().any(|(_, q)| dentro(q, x, y))).unwrap_or(false);
                abrir(i, en_carpeta || GetKeyState(VK_CONTROL.0 as i32) < 0);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = punto();
            if let Some(i) = con(|b| b.zonas.iter().find(|(_, q)| dentro(q, x, y)).map(|z| z.0)).flatten() {
                con(|b| b.sel = i);
                pintar();
                menu(i);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            pintar();
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod foto {
    use super::*;

    /// VANTEL_FOTOS=<carpeta> cargo test foto_del_buscador -- --ignored
    #[test]
    #[ignore]
    fn foto_del_buscador() {
        let Some(sale) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) else { return };
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        crate::app_de_prueba(crate::config::cargar());
        indice::iniciar_apps();
        crate::con_app(|a| {
            a.tareas.escribir(None, "Pagar la cuenta del agua");
            a.apps.forzar();
            a.cfg.portapapeles.textos.push(crate::config::TextoGuardado { abrevia: "dir".into(), texto: "Av. Siempre Viva 742".into() });
        });
        std::thread::sleep(std::time::Duration::from_millis(2500));
        for (n, t) in [("ordenes", "ventanas"), ("emoji", ":fuego"), ("texto", "dir"), ("notas", "cuenta")] {
            let h = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, -30000, -30000, 10, 10, None, None, None, None) }.unwrap();
            let mut b = Buscador { hwnd: h, surface: None, dpi: 1.5, texto: t.into(), todo: false, cursor: true, lista: indice::buscar(t, 40), version: 0, sel: 0, desde: 0, hover: None, zonas: Vec::new(), carpetas: Vec::new(), sobre_carpeta: false, abierto_en: Instant::now() - std::time::Duration::from_secs(5), arriba: 0, izq: 0 };
            let alto = (CAJA + 16.0 + b.lista.len().min(MAX_FILAS) as f32 * FILA) * 1.5;
            let _ = unsafe { SetWindowPos(h, None, 0, 0, (ANCHO * 1.5) as i32, alto as i32, SWP_NOMOVE | SWP_NOACTIVATE) };
            crate::con_app(|a| {
                for _ in 0..3 {
                    dibujar(a, &mut b);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            });
            let (w, a, px) = render::FOTO.with(|f| f.borrow_mut().take()).unwrap();
            crate::imagenes::guardar_png(&sale.join(format!("buscar-{n}.png")), w, a, &px).unwrap();
        }
    }
}

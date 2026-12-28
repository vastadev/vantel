//! Lanzador de apps a pantalla completa (estilo Launchpad).
//!
//! Cubre todo el monitor donde esta el mouse con el fondo desenfocado y oscurecido, y muestra
//! todas las apps instaladas en una cuadricula por paginas, ordenadas por nombre. Arriba hay un
//! buscador: basta con empezar a escribir para filtrar. Las paginas se pasan con la rueda, con
//! las flechas o con los puntos de abajo, y se deslizan con una animacion. Al abrir, todo aparece
//! con un fundido y se asienta desde un poco mas grande; al cerrar hace lo contrario.
//!
//! Se cierra con Esc, con un clic en un espacio vacio o al cambiar a otra ventana.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::{DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::indice::{self, Entrada};
use crate::render::{self, rect, rgba, Surface};

const CLASE: PCWSTR = w!("Vantel_Lanzador");
const TIMER_ANIM: usize = 1;
const TIMER_CURSOR: usize = 2;
const TIMER_APPS: usize = 3;

/// Tamano de cada celda de la cuadricula y del icono (en puntos, antes de la escala).
const CELDA_W: f32 = 148.0;
const CELDA_H: f32 = 140.0;
const ICONO: f32 = 68.0;
/// Franja del buscador arriba y de los puntos abajo.
const ARRIBA: f32 = 130.0;
const ABAJO: f32 = 90.0;

const ABRIR_S: f32 = 0.26;
const CERRAR_S: f32 = 0.17;
/// Iconos que se cargan por cuadro (cargar muchos de golpe trababa la animacion).
const ICONOS_POR_CUADRO: usize = 6;

struct Lanzador {
    hwnd: HWND,
    surface: Option<Surface>,
    dpi: f32,
    apps: Vec<Entrada>,
    /// Version del indice con que se armo `apps`.
    version: u64,
    /// Indices de `apps` que pasan el filtro del buscador.
    visibles: Vec<usize>,
    texto: String,
    cursor: bool,
    pagina: usize,
    /// Pagina que se ve (con decimales mientras se desliza).
    pagina_vista: f32,
    ultimo_cuadro: Instant,
    hover: Option<usize>,
    zonas: Vec<(usize, D2D_RECT_F)>,
    puntos: Vec<(usize, D2D_RECT_F)>,
    abierto_en: Instant,
    cerrando: Option<Instant>,
    /// Rueda acumulada (los touchpads mandan pasos pequenos).
    rueda: f32,
    /// Modo edicion (clic derecho): cada app muestra una X para ocultarla.
    editando: bool,
    /// Apps ocultas (por lo que abren), guardadas en la configuracion.
    ocultas: Vec<String>,
    /// Zonas de las X de cada app en modo edicion.
    insignias: Vec<(usize, D2D_RECT_F)>,
    /// Botones de arriba en modo edicion ("listo", "restaurar").
    botones: Vec<(&'static str, D2D_RECT_F)>,
}

thread_local! {
    static L: RefCell<Option<Lanzador>> = const { RefCell::new(None) };
    /// Iconos ya cargados (se conservan entre aperturas).
    static ICONOS: RefCell<HashMap<String, Option<ID2D1Bitmap1>>> = RefCell::new(HashMap::new());
}

fn con<R>(f: impl FnOnce(&mut Lanzador) -> R) -> Option<R> {
    L.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn abierto() -> bool {
    L.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(false))
}

/// Abre el lanzador o, si ya estaba abierto, lo cierra.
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
        // El monitor donde esta el mouse, entero (tapa tambien las barras).
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcMonitor;
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(hwnd) = CreateWindowExW(ex, CLASE, crate::i18n::w("Lanzador de Vantel"), WS_POPUP, m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, hinst, None) else { return };
        let d = (GetDpiForWindow(hwnd) as f32 / 96.0).max(1.0);
        let version = indice::version();
        let apps = ordenadas(indice::apps());
        let visibles = (0..apps.len()).collect();
        L.with(|l| {
            *l.borrow_mut() = Some(Lanzador {
                hwnd,
                surface: None,
                dpi: d,
                apps,
                version,
                visibles,
                texto: String::new(),
                cursor: true,
                pagina: 0,
                pagina_vista: 0.0,
                ultimo_cuadro: Instant::now(),
                hover: None,
                zonas: Vec::new(),
                puntos: Vec::new(),
                abierto_en: Instant::now(),
                cerrando: None,
                rueda: 0.0,
                editando: false,
                ocultas: crate::con_app(|a| a.cfg.inicio.ocultas_lanzador.clone()).unwrap_or_default(),
                insignias: Vec::new(),
                botones: Vec::new(),
            })
        });
        con(filtrar);
        render::desenfoque(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        SetTimer(hwnd, TIMER_ANIM, 10, None);
        SetTimer(hwnd, TIMER_CURSOR, 530, None);
        SetTimer(hwnd, TIMER_APPS, 700, None);
    }
    pintar();
}

/// Empieza la animacion de cierre (la ventana se destruye al terminar).
pub fn cerrar() {
    let h = con(|l| {
        if l.cerrando.is_none() {
            l.cerrando = Some(Instant::now());
        }
        l.hwnd
    });
    if let Some(h) = h {
        unsafe {
            SetTimer(h, TIMER_ANIM, 10, None);
        }
    }
}

fn destruir() {
    let h = L.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.take().map(|x| x.hwnd)));
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// Apps por nombre, sin repetidas (algunas aparecen dos veces con el mismo nombre).
fn ordenadas(mut v: Vec<Entrada>) -> Vec<Entrada> {
    v.sort_by_cached_key(|e| indice::plegar(&e.nombre));
    v.dedup_by(|a, b| indice::plegar(&a.nombre) == indice::plegar(&b.nombre));
    v
}

fn filtrar(l: &mut Lanzador) {
    filtrar_texto(l);
    let ocultas = l.ocultas.clone();
    let apps = &l.apps;
    l.visibles.retain(|i| !ocultas.iter().any(|o| *o == apps[*i].ruta));
}

/// Oculta una app del lanzador y lo guarda.
fn ocultar(i: usize) {
    let lista = con(|l| {
        if let Some(e) = l.apps.get(i) {
            if !l.ocultas.contains(&e.ruta) {
                l.ocultas.push(e.ruta.clone());
            }
        }
        let pagina = l.pagina;
        filtrar(l);
        // Se queda en la misma pagina si todavia existe.
        l.pagina = pagina;
        l.ocultas.clone()
    });
    if let Some(v) = lista {
        guardar_ocultas(v);
    }
    animar();
}

/// Vuelve a mostrar todas las apps ocultas.
fn restaurar() {
    con(|l| {
        l.ocultas.clear();
        filtrar(l);
    });
    guardar_ocultas(Vec::new());
    animar();
}

fn guardar_ocultas(v: Vec<String>) {
    crate::con_app(|a| {
        a.cfg.inicio.ocultas_lanzador = v;
        crate::guardar_cfg(a);
    });
}

fn filtrar_texto(l: &mut Lanzador) {
    let q = indice::plegar(l.texto.trim());
    l.visibles = if q.is_empty() {
        (0..l.apps.len()).collect()
    } else {
        // Primero las que empiezan con lo escrito, despues las que lo tienen en una palabra, y al final el resto.
        let mut v: Vec<(u8, usize)> = l
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let n = indice::plegar(&e.nombre);
                if n.starts_with(&q) {
                    Some((0, i))
                } else if n.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(&q)) {
                    Some((1, i))
                } else if n.contains(&q) {
                    Some((2, i))
                } else {
                    None
                }
            })
            .collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    };
    l.pagina = 0;
    l.hover = None;
}

/// Columnas y filas que caben en la ventana.
fn grilla(w: f32, h: f32, d: f32) -> (usize, usize) {
    let cols = ((w / d - 160.0) / CELDA_W).floor().clamp(3.0, 9.0) as usize;
    let filas = ((h / d - ARRIBA - ABAJO) / CELDA_H).floor().clamp(2.0, 6.0) as usize;
    (cols, filas)
}

fn paginas(l: &Lanzador, por_pagina: usize) -> usize {
    l.visibles.len().div_ceil(por_pagina.max(1)).max(1)
}

fn ir_pagina(paso: i32) {
    con(|l| {
        let (w, h) = tam(l.hwnd);
        let (c, f) = grilla(w, h, l.dpi);
        let n = paginas(l, c * f) as i32;
        l.pagina = (l.pagina as i32 + paso).clamp(0, n - 1) as usize;
        l.ultimo_cuadro = Instant::now();
    });
    animar();
}

fn animar() {
    if let Some(h) = con(|l| l.hwnd) {
        unsafe {
            SetTimer(h, TIMER_ANIM, 10, None);
        }
    }
}

fn tam(h: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

fn abrir_app(i: usize) {
    let e = con(|l| l.apps.get(i).cloned()).flatten();
    let explorador = crate::con_app(|a| a.cfg.inicio.explorador.clone()).unwrap_or_default();
    destruir();
    if let Some(e) = e {
        crate::inicio::abrir(&e.ruta, &explorador);
    }
}

fn suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Cuanto se ve (0 a 1) segun la animacion de apertura o de cierre.
fn presencia(l: &Lanzador) -> f32 {
    match l.cerrando {
        Some(t) => {
            let x = (t.elapsed().as_secs_f32() / CERRAR_S).clamp(0.0, 1.0);
            1.0 - x * x * x
        }
        None => suave(l.abierto_en.elapsed().as_secs_f32() / ABRIR_S),
    }
}

fn pintar() {
    crate::con_app(|app| {
        L.with(|m| {
            let Ok(mut g) = m.try_borrow_mut() else { return };
            let Some(l) = g.as_mut() else { return };
            dibujar(app, l);
        })
    });
}

fn dibujar(app: &mut crate::App, l: &mut Lanzador) {
    let (wf, hf) = tam(l.hwnd);
    if l.surface.is_none() {
        l.surface = Surface::new(&app.gpu, l.hwnd, wf as u32, hf as u32).ok();
    }
    let dc = {
        let Some(s) = l.surface.as_mut() else { return };
        if s.resize(wf as u32, hf as u32).is_err() {
            return;
        }
        s.dc.clone()
    };
    let d = l.dpi;
    let px = |v: f32| v * d;
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let tinta = if crate::tema::colores_propios(tm.id) {
        let (r, g, b) = crate::config::color(&app.cfg.barra.color_texto);
        rgba(r, g, b, 1.0)
    } else if tm.claro {
        // El velo de atras es oscuro con cualquier tema.
        rgba(1.0, 1.0, 1.0, 1.0)
    } else {
        tm.texto
    };
    let t = |a: f32| D2D1_COLOR_F { a, ..tinta };
    let p = presencia(l);

    // Pagina que se ve: se acerca a la elegida con un deslizamiento que frena al llegar.
    let dt = l.ultimo_cuadro.elapsed().as_secs_f32().clamp(0.0, 0.05);
    l.ultimo_cuadro = Instant::now();
    let objetivo = l.pagina as f32;
    let falta = objetivo - l.pagina_vista;
    l.pagina_vista = if falta.abs() < 0.002 { objetivo } else { l.pagina_vista + falta * (1.0 - (-14.0 * dt).exp()) };

    let (cols, filas) = grilla(wf, hf, d);
    let por_pagina = cols * filas;
    let n_paginas = paginas(l, por_pagina);
    let fuente = crate::tema::letra(&app.cfg.barra.estilo, &app.cfg.barra.fuente);
    let f_nombre = render::text_format(&app.gpu.dwrite, &fuente, px(12.5), false).ok();
    let f_buscar = render::text_format(&app.gpu.dwrite, &fuente, px(15.0), false).ok();
    let f_letra = render::text_format(&app.gpu.dwrite, &fuente, px(26.0), true).ok();

    // Iconos de la pagina visible y sus vecinas: los piden a Windows los hilos de la precarga del
    // menu Inicio (que ya tienen casi todas las apps desde que arranco Vantel); aqui solo se
    // convierten los pixeles listos en bitmaps, que es inmediato.
    let desde = (l.pagina.saturating_sub(1)) * por_pagina;
    let hasta = ((l.pagina + 2) * por_pagina).min(l.visibles.len());
    let mut faltan = Vec::new();
    ICONOS.with(|c| {
        let mut c = c.borrow_mut();
        for &i in &l.visibles[desde.min(hasta)..hasta] {
            let r = &l.apps[i].ruta;
            if c.contains_key(r) {
                continue;
            }
            match crate::menu_inicio::precarga::tomar(r) {
                Some(Some((w, h, px))) => {
                    c.insert(r.clone(), render::bitmap_bgra(&dc, w, h, &px));
                }
                Some(None) => {
                    c.insert(r.clone(), None);
                }
                None => faltan.push(r.clone()),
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
        // Velo oscuro sobre el desenfoque.
        if let Ok(b) = render::pincel(&dc, &rgba(0.02, 0.03, 0.04, 0.55 * p)) {
            dc.FillRectangle(&rect(0.0, 0.0, wf, hf), &b);
        }
        // Todo el contenido se asienta desde un poco mas grande.
        let e = 1.0 + 0.06 * (1.0 - p);
        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: e, M12: 0.0, M21: 0.0, M22: e, M31: (1.0 - e) * wf / 2.0, M32: (1.0 - e) * hf / 2.0 });

        // Buscador.
        let bw = px(340.0);
        let bq = rect((wf - bw) / 2.0, px(54.0), (wf + bw) / 2.0, px(92.0));
        if let Ok(b) = render::pincel(&dc, &t(0.12 * p)) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bq, radiusX: px(19.0), radiusY: px(19.0) }, &b);
        }
        // Lupa dibujada a mano (circulo y mango).
        if let Ok(b) = render::pincel(&dc, &t(0.6 * p)) {
            let (cx, cy) = (bq.left + px(24.0), (bq.top + bq.bottom) / 2.0 - px(1.5));
            dc.DrawEllipse(&D2D1_ELLIPSE { point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: cx, y: cy }, radiusX: px(6.0), radiusY: px(6.0) }, &b, px(1.8), None);
            dc.DrawLine(
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: cx + px(4.3), y: cy + px(4.3) },
                windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: cx + px(8.5), y: cy + px(8.5) },
                &b,
                px(1.8),
                None,
            );
        }
        if let Some(f) = f_buscar.as_ref() {
            let (txt, c) = if l.texto.is_empty() { (crate::i18n::tr("Buscar apps").to_string(), t(0.45 * p)) } else { (format!("{}{}", l.texto, if l.cursor { "|" } else { "" }), t(0.95 * p)) };
            render::draw_text(&dc, f, &txt, rect(bq.left + px(42.0), bq.top, bq.right - px(14.0), bq.bottom), c, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        // Debajo del buscador: como ocultar apps, o en modo edicion, que se puede hacer.
        if let Some(f) = f_nombre.as_ref() {
            let ayuda = if l.editando { crate::i18n::tr("Toca la X de una app para ocultarla") } else { crate::i18n::tr("Clic derecho para ocultar apps") };
            render::draw_text(&dc, f, ayuda, rect(0.0, bq.bottom + px(8.0), wf, bq.bottom + px(28.0)), t(0.4 * p), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        l.botones.clear();
        let (editando, n_ocultas) = (l.editando, l.ocultas.len());
        if editando || n_ocultas > 0 {
            let mut x = wf - px(28.0);
            let mut boton = |clave: &'static str, texto: &str, acento: bool, x: &mut f32| {
                let ancho = px(16.0) + texto.chars().count() as f32 * px(7.4);
                let q = rect(*x - ancho, px(56.0), *x, px(90.0));
                let fondo = if acento { D2D1_COLOR_F { a: 0.9 * p, ..tm.acento } } else { t(0.12 * p) };
                if let Ok(b) = render::pincel(&dc, &fondo) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: px(17.0), radiusY: px(17.0) }, &b);
                }
                if let Some(f) = f_nombre.as_ref() {
                    render::draw_text(&dc, f, texto, q, if acento { D2D1_COLOR_F { a: p, ..if tm.refinado { crate::tema::sobre(tm.acento) } else { rgba(0.02, 0.03, 0.05, p) } } } else { t(0.92 * p) }, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                l.botones.push((clave, q));
                *x -= ancho + px(10.0);
            };
            if editando {
                boton("listo", crate::i18n::tr("Listo"), true, &mut x);
            }
            if n_ocultas > 0 {
                let n = n_ocultas;
                let texto = if n == 1 { crate::i18n::tr("Mostrar 1 oculta").to_string() } else { crate::i18n::fmt("Mostrar {} ocultas", &[&n]) };
                boton("restaurar", &texto, false, &mut x);
            }
        }

        // Cuadricula: cada pagina ocupa un ancho de ventana y se desliza.
        let gw = cols as f32 * px(CELDA_W);
        let gh = filas as f32 * px(CELDA_H);
        let x0 = (wf - gw) / 2.0;
        let y0 = px(ARRIBA) + ((hf - px(ARRIBA) - px(ABAJO)) - gh).max(0.0) / 2.0;
        l.zonas.clear();
        l.insignias.clear();
        let iconos = ICONOS.with(|c| c.borrow().clone());
        for (k, &i) in l.visibles.iter().enumerate() {
            let pag = k / por_pagina;
            let dx = (pag as f32 - l.pagina_vista) * wf;
            if dx.abs() >= wf {
                continue;
            }
            let pos = k % por_pagina;
            let (cx, cy) = (x0 + dx + (pos % cols) as f32 * px(CELDA_W), y0 + (pos / cols) as f32 * px(CELDA_H));
            let celda = rect(cx, cy, cx + px(CELDA_W), cy + px(CELDA_H));
            if pag == l.pagina {
                l.zonas.push((i, celda));
            }
            let sobre = l.hover == Some(i);
            // Las paginas que se alejan se desvanecen un poco.
            let a = p * (1.0 - (dx.abs() / wf) * 0.6);
            if sobre {
                if let Ok(b) = render::pincel(&dc, &t(0.10 * a)) {
                    let q = rect(celda.left + px(14.0), celda.top + px(4.0), celda.right - px(14.0), celda.bottom - px(4.0));
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: px(16.0), radiusY: px(16.0) }, &b);
                }
            }
            let crece = if sobre { px(4.0) } else { 0.0 };
            let ix = cx + (px(CELDA_W) - px(ICONO)) / 2.0 - crece / 2.0;
            let iy = cy + px(16.0) - crece / 2.0;
            let iq = rect(ix, iy, ix + px(ICONO) + crece, iy + px(ICONO) + crece);
            let e = &l.apps[i];
            match iconos.get(&e.ruta).cloned().flatten() {
                Some(bm) => {
                    dc.DrawBitmap(&bm, Some(&iq), a, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                }
                None => {
                    // Mientras carga (o si no tiene icono): una baldosa con su inicial.
                    if let Ok(b) = render::pincel(&dc, &D2D1_COLOR_F { a: 0.35 * a, ..tm.acento }) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: iq, radiusX: px(16.0), radiusY: px(16.0) }, &b);
                    }
                    if let Some(f) = f_letra.as_ref() {
                        let ini: String = e.nombre.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        render::draw_text(&dc, f, &ini, iq, t(0.9 * a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            }
            if let Some(f) = f_nombre.as_ref() {
                let nombre = recortar(&e.nombre, 20);
                render::draw_text(&dc, f, &nombre, rect(cx + px(6.0), iy + px(ICONO) + px(8.0), cx + px(CELDA_W) - px(6.0), iy + px(ICONO) + px(30.0)), t(0.92 * a), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            if l.editando && pag == l.pagina {
                // Circulo con una X en la esquina del icono.
                let (bx, by, br) = (ix + px(4.0), iy + px(4.0), px(11.0));
                if let Ok(b) = render::pincel(&dc, &rgba(0.12, 0.12, 0.14, 0.95 * a)) {
                    dc.FillEllipse(&D2D1_ELLIPSE { point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: bx, y: by }, radiusX: br, radiusY: br }, &b);
                }
                if let Ok(b) = render::pincel(&dc, &rgba(1.0, 1.0, 1.0, 0.9 * a)) {
                    let k = px(4.0);
                    let pt = |x: f32, y: f32| windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x, y };
                    dc.DrawLine(pt(bx - k, by - k), pt(bx + k, by + k), &b, px(1.8), None);
                    dc.DrawLine(pt(bx - k, by + k), pt(bx + k, by - k), &b, px(1.8), None);
                }
                l.insignias.push((i, rect(bx - br - px(4.0), by - br - px(4.0), bx + br + px(4.0), by + br + px(4.0))));
            }
        }
        if l.visibles.is_empty() {
            if let Some(f) = f_buscar.as_ref() {
                let msg = if l.apps.is_empty() { crate::i18n::tr("Cargando apps...") } else { crate::i18n::tr("No hay apps con ese nombre") };
                render::draw_text(&dc, f, msg, rect(0.0, hf / 2.0 - px(20.0), wf, hf / 2.0 + px(20.0)), t(0.55 * p), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }

        // Puntos de las paginas.
        l.puntos.clear();
        if n_paginas > 1 {
            let paso = px(18.0);
            let xi = wf / 2.0 - (n_paginas as f32 - 1.0) * paso / 2.0;
            let y = hf - px(ABAJO) / 2.0;
            for k in 0..n_paginas {
                let x = xi + k as f32 * paso;
                // El punto de la pagina que se ve se ilumina segun lo cerca que este.
                let cerca = (1.0 - (k as f32 - l.pagina_vista).abs()).clamp(0.0, 1.0);
                if let Ok(b) = render::pincel(&dc, &t((0.28 + 0.62 * cerca) * p)) {
                    let r = px(3.5 + 0.8 * cerca);
                    dc.FillEllipse(&D2D1_ELLIPSE { point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x, y }, radiusX: r, radiusY: r }, &b);
                }
                l.puntos.push((k, rect(x - paso / 2.0, y - px(12.0), x + paso / 2.0, y + px(12.0))));
            }
        }
        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        let _ = dc.EndDraw(None, None);
    }
    crate::lector::cuadro(l.hwnd, || crate::lector::de_zonas(&l.zonas, |i| Some((String::new(), crate::lector::Tipo::Opcion, l.hover == Some(*i)))));
    if let Some(s) = l.surface.as_ref() {
        let _ = s.present();
    }
}

fn recortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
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
            // Sigue mientras abre, cierra o se desliza una pagina.
            let (sigue, fin) = con(|l| {
                let abriendo = l.abierto_en.elapsed().as_secs_f32() < ABRIR_S;
                let fin = l.cerrando.map(|t| t.elapsed().as_secs_f32() >= CERRAR_S).unwrap_or(false);
                (abriendo || l.cerrando.is_some() || (l.pagina as f32 - l.pagina_vista).abs() > 0.0, fin)
            })
            .unwrap_or((false, true));
            if fin {
                destruir();
            } else if !sigue {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            con(|l| l.cursor = !l.cursor);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_APPS => {
            // Mientras esta abierto: si se instala o desinstala algo, se muestra al momento.
            indice::refrescar_apps();
            let version = indice::version();
            let cambio = con(|l| {
                if l.version == version {
                    return false;
                }
                l.version = version;
                l.apps = ordenadas(indice::apps());
                // Se queda en la misma pagina si todavia existe.
                let pagina = l.pagina;
                filtrar(l);
                l.pagina = pagina;
                true
            })
            .unwrap_or(false);
            if cambio {
                animar();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let cambio = con(|l| {
                l.cursor = true;
                let cambio = match c {
                    8 => l.texto.pop().is_some(),
                    127 => {
                        let t = l.texto.trim_end().to_string();
                        l.texto = t.rsplit_once(' ').map(|x| format!("{} ", x.0)).unwrap_or_default();
                        true
                    }
                    c if c >= 32 => char::from_u32(c).map(|ch| l.texto.push(ch)).is_some(),
                    _ => false,
                };
                if cambio {
                    filtrar(l);
                }
                cambio
            })
            .unwrap_or(false);
            if cambio {
                animar();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => {
                    // Esc: primero sale del modo edicion, despues borra la busqueda, despues cierra.
                    let habia = con(|l| {
                        if l.editando {
                            l.editando = false;
                            return true;
                        }
                        let h = !l.texto.is_empty();
                        if h {
                            l.texto.clear();
                            filtrar(l);
                        }
                        h
                    })
                    .unwrap_or(false);
                    if habia {
                        animar();
                    } else {
                        cerrar();
                    }
                }
                VK_RETURN => {
                    if let Some(i) = con(|l| l.visibles.first().copied()).flatten() {
                        abrir_app(i);
                    }
                }
                VK_RIGHT | VK_NEXT => ir_pagina(1),
                VK_LEFT | VK_PRIOR => ir_pagina(-1),
                VK_HOME => ir_pagina(-1000),
                VK_END => ir_pagina(1000),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let delta = if msg == WM_MOUSEHWHEEL { -delta } else { delta };
            // Una pagina por cada paso completo de la rueda.
            let paso = con(|l| {
                l.rueda += delta;
                if l.rueda.abs() >= 1.0 {
                    let p = if l.rueda > 0.0 { -1 } else { 1 };
                    l.rueda = 0.0;
                    p
                } else {
                    0
                }
            })
            .unwrap_or(0);
            if paso != 0 {
                ir_pagina(paso);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto();
            let cambio = con(|l| {
                let z = l.zonas.iter().find(|(_, q)| dentro(q, x, y)).map(|z| z.0);
                std::mem::replace(&mut l.hover, z) != z
            })
            .unwrap_or(false);
            if cambio {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto();
            // Primero los botones de arriba y las X del modo edicion.
            let especial = con(|l| {
                if let Some((k, _)) = l.botones.iter().find(|(_, q)| dentro(q, x, y)) {
                    return Some(Err(*k));
                }
                l.insignias.iter().find(|(_, q)| dentro(q, x, y)).map(|(i, _)| Ok(*i))
            })
            .flatten();
            match especial {
                Some(Err("listo")) => {
                    con(|l| l.editando = false);
                    animar();
                    return LRESULT(0);
                }
                Some(Err(_)) => {
                    restaurar();
                    return LRESULT(0);
                }
                Some(Ok(i)) => {
                    ocultar(i);
                    return LRESULT(0);
                }
                None => {}
            }
            // En modo edicion, un clic en una app o en el vacio solo sale del modo (no abre ni cierra).
            if con(|l| l.editando).unwrap_or(false) {
                let sobre_app = con(|l| l.zonas.iter().any(|(_, q)| dentro(q, x, y))).unwrap_or(false);
                if !sobre_app {
                    con(|l| l.editando = false);
                    animar();
                }
                return LRESULT(0);
            }
            let que = con(|l| {
                if let Some((i, _)) = l.zonas.iter().find(|(_, q)| dentro(q, x, y)) {
                    return (Some(*i), None);
                }
                (None, l.puntos.iter().find(|(_, q)| dentro(q, x, y)).map(|p| p.0 as i32 - l.pagina as i32))
            });
            match que {
                Some((Some(i), _)) => abrir_app(i),
                Some((None, Some(paso))) => ir_pagina(paso),
                // Clic en un espacio vacio: se cierra.
                _ => cerrar(),
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            // Clic derecho: entra o sale del modo edicion.
            con(|l| l.editando = !l.editando);
            animar();
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

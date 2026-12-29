//! Piezas visuales comunes de las ventanas de Vantel (egui). Una sola estetica para todas:
//! - Los colores salen siempre del tema elegido, nunca escritos a mano.
//! - El acento se reserva para la accion principal y lo elegido; lo demas es neutro.
//! - Medidas, letra, movimiento y capas de estado del Design System (`diseno.rs`).
//! - Cada control tiene sus estados: reposo, encima, presionado, foco del teclado y desactivado.
//! - La barra de titulo de Windows toma el color de la ventana.

use eframe::egui;
use egui::{Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

pub(crate) use crate::ajustes::{borde, c32, fondo, interruptor, mezcla, tarjeta, tenue, texto, verde as acento};
use crate::caracter::{actual as caracter, Principal, Seleccion};
use crate::diseno::{alto, capa, espacio, foco, movimiento, radio, tipo};
use crate::tema::{estado, Estado};

pub const ALTO: f32 = alto::CONTROL;

/// Radio de los controles segun el tema.
pub fn radio_control() -> u8 {
    caracter().control
}
/// Esquinas de controles, filas y campos.
pub fn rc() -> CornerRadius {
    CornerRadius::same(caracter().control)
}
/// Esquinas de tarjetas.
pub fn rt() -> CornerRadius {
    CornerRadius::same(caracter().tarjeta)
}
/// Esquinas de lo que va adentro de otra cosa con margen `m`.
fn rc_dentro(m: u8) -> CornerRadius {
    CornerRadius::same(radio::interno(caracter().control, m))
}
/// Esquinas de cosas chicas (fichas, casillas): siguen la curva del tema sin pasar de `max`.
pub fn rchico(max: u8) -> CornerRadius {
    CornerRadius::same((caracter().control * 3 / 4).min(max))
}
/// Borde de un pelo sobre `base`, con la fuerza del tema.
pub fn pelo(base: Color32) -> Stroke {
    let f = caracter().borde;
    Stroke::new(if f > 0.0 { crate::tema::t().grosor.clamp(1.0, 2.0) } else { 0.0 }, mezcla(base, texto(), (capa::BORDE * f).min(0.95)))
}

/// Avance de una animacion de estado con la duracion del sistema (cero si Windows pide no animar).
fn anim(ui: &Ui, id: egui::Id, on: bool, dur: f32) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, movimiento::dur(dur))
}

/// Anillo de foco del teclado alrededor de `r`.
fn anillo(p: &egui::Painter, r: Rect, rad: u8) {
    let e = foco::SEPARACION;
    p.rect_stroke(r.expand(e), CornerRadius::same(rad.saturating_add(e as u8)), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Outside);
}

pub fn sobre_acento() -> Color32 {
    c32(crate::tema::sobre_acento())
}
/// Letra que se lee encima de un relleno opaco `c`.
pub fn sobre(c: Color32) -> Color32 {
    let f = |v: u8| v as f32 / 255.0;
    c32(crate::tema::sobre(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: f(c.r()), g: f(c.g()), b: f(c.b()), a: 1.0 }))
}
pub fn peligro() -> Color32 {
    c32(estado(Estado::Peligro))
}
pub fn aviso() -> Color32 {
    c32(estado(Estado::Aviso))
}
/// El acento para letras e iconos: siempre legible (ver `caracter::tinta_acento`).
pub fn tinta_acento() -> Color32 {
    c32(crate::caracter::tinta_acento())
}

/// Los ocho tonos para distinguir cosas (cuentas, etiquetas, tipos de archivo, portadas). Salen de los
/// colores de estado del tema: siempre el mismo orden, pero en la gama de cada uno.
/// 0 azul, 1 rosa, 2 verde, 3 ambar, 4 violeta, 5 turquesa, 6 rojo, 7 gris.
pub fn tono(i: usize) -> Color32 {
    let e = |x| c32(estado(x));
    match i % 8 {
        0 => e(Estado::Info),
        1 => mezcla(e(Estado::Peligro), e(Estado::Extra), 0.45),
        2 => e(Estado::Bien),
        3 => e(Estado::Aviso),
        4 => e(Estado::Extra),
        5 => mezcla(e(Estado::Info), e(Estado::Bien), 0.5),
        6 => e(Estado::Peligro),
        _ => tenue(),
    }
}
/// Relleno de los controles en reposo.
pub fn control() -> Color32 {
    mezcla(tarjeta(), texto(), 0.07)
}
/// Relleno de la opcion elegida entre varias: el acento, o gris en los temas que lo reservan.
fn elegido() -> Color32 {
    let t = crate::tema::t();
    if !t.refinado {
        acento()
    } else if t.claro {
        Color32::WHITE
    } else {
        mezcla(tarjeta(), texto(), 0.24)
    }
}
fn sobre_elegido() -> Color32 {
    if crate::tema::t().refinado { texto() } else { sobre_acento() }
}
/// Fondo de los paneles laterales, apenas distinto del de la ventana.
pub fn lateral() -> Color32 {
    fondo()
}
/// La hoja del contenido: un paso mas cerca que el marco. Las tarjetas van encima.
pub fn hoja() -> Color32 {
    let t = crate::tema::t();
    if t.claro { mezcla(fondo(), tarjeta(), 0.6) } else { mezcla(fondo(), tarjeta(), 0.38) }
}

/// Dibuja el fondo de una fila elegida (`e` de 0 a 1) o con el mouse encima (`h`), como lo hace el tema,
/// y devuelve los colores que se leen encima: (icono, texto). Todas las listas y menus pasan por aqui.
pub fn resaltar(p: &egui::Painter, r: Rect, e: f32, h: f32) -> (Color32, Color32) {
    let k = caracter();
    let (ac, tx) = (acento(), texto());
    let rad = if k.seleccion == Seleccion::Pildora { CornerRadius::same((r.height() / 2.0).min(k.control as f32) as u8) } else { rc() };
    if h > 0.0 && e < 1.0 {
        p.rect_filled(r, rad, tx.gamma_multiply(capa::ENCIMA * h * (1.0 - e)));
    }
    let quieto = (mezcla(tenue(), tx, 0.3 * h), mezcla(tenue(), tx, 0.5 + 0.5 * h));
    if e <= 0.0 {
        return quieto;
    }
    let marca = |alto: f32, x: f32| p.rect_filled(Rect::from_center_size(egui::pos2(r.left() + x, r.center().y), Vec2::new(3.0, alto * movimiento::salida(e))), CornerRadius::same(if k.control == 0 { 0 } else { 2 }), ac);
    let elegido = match k.seleccion {
        Seleccion::Marca => {
            p.rect_filled(r, rad, tx.gamma_multiply(capa::ELEGIDO * e));
            marca(16.0f32.min(r.height() * 0.6), 1.5);
            (tinta_acento(), tx)
        }
        Seleccion::Pildora => {
            p.rect_filled(r, rad, ac.gamma_multiply(0.20 * e));
            (tinta_acento(), tx)
        }
        Seleccion::Plana => {
            p.rect_filled(r, rad, ac.gamma_multiply(0.17 * e));
            (tinta_acento(), tx)
        }
        Seleccion::Solida => {
            p.rect_filled(r, rad, ac.gamma_multiply(e));
            (sobre_acento(), sobre_acento())
        }
        Seleccion::Contorno => {
            p.rect_filled(r, rad, ac.gamma_multiply(0.09 * e));
            p.rect_stroke(r, rad, Stroke::new(1.0, ac.gamma_multiply(0.75 * e)), egui::StrokeKind::Inside);
            (tinta_acento(), tx)
        }
        Seleccion::Filo => {
            marca(r.height() - 4.0, 1.5);
            (tinta_acento(), tinta_acento())
        }
        Seleccion::Velo => {
            degradado(p, r, rad, ac.gamma_multiply(0.34 * e), ac.gamma_multiply(0.03 * e));
            (tinta_acento(), tx)
        }
    };
    (mezcla(quieto.0, elegido.0, e), mezcla(quieto.1, elegido.1, e))
}

/// Rectangulo redondeado con un degradado de izquierda a derecha.
pub fn degradado(p: &egui::Painter, r: Rect, rad: CornerRadius, a: Color32, b: Color32) {
    // Se tesela la forma y se tiñe cada vertice segun su x: respeta las esquinas y es una sola malla.
    let mut m = egui::Mesh::default();
    let rr = (rad.nw as f32).min(r.height() / 2.0).min(r.width() / 2.0);
    let mut borde = Vec::with_capacity(28);
    for (c, desde) in [(egui::pos2(r.right() - rr, r.top() + rr), -90.0f32), (egui::pos2(r.right() - rr, r.bottom() - rr), 0.0), (egui::pos2(r.left() + rr, r.bottom() - rr), 90.0), (egui::pos2(r.left() + rr, r.top() + rr), 180.0)] {
        for k in 0..=6 {
            let g = (desde + 15.0 * k as f32).to_radians();
            borde.push(c + Vec2::new(g.cos(), g.sin()) * rr);
        }
    }
    let tono = |x: f32| {
        let t = ((x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
    };
    m.colored_vertex(r.center(), tono(r.center().x));
    for q in &borde {
        m.colored_vertex(*q, tono(q.x));
    }
    let n = borde.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(m));
}

// ---------------------------------------------------------------------------------------------
// Armazon de las ventanas: marco, menu lateral con la marca de la app y contenido en una hoja
// ---------------------------------------------------------------------------------------------

/// Pinta el marco de la ventana. Va primero, antes de los paneles.
pub fn lienzo(ui: &Ui) {
    let r = ui.ctx().content_rect();
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::ZERO, fondo());
    let k = caracter().ambiente * if crate::aspecto::con_halos() { 1.0 } else { 0.0 };
    if k > 0.0 {
        // Una luz del acento que nace arriba a la izquierda, detras del menu, y se apaga enseguida.
        let (ancho, alto) = ((r.width() * 0.55).min(620.0), (r.height() * 0.6).min(420.0));
        let mut m = egui::Mesh::default();
        for (d, f) in [(Vec2::ZERO, k * 1.6), (Vec2::new(ancho, 0.0), 0.0), (Vec2::new(ancho * 0.6, alto * 0.6), 0.0), (Vec2::new(0.0, alto), 0.0)] {
            m.colored_vertex(r.min + d, mezcla(fondo(), acento(), f));
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(egui::Shape::mesh(m));
    }
}

const LATERAL: f32 = 208.0;
/// En ventanas angostas el menu queda solo con los iconos.
const LATERAL_CHICO: f32 = 60.0;

/// El menu lateral de una app: su icono y su nombre arriba, y lo que ponga `f`.
pub fn panel_lateral<R>(ui: &mut Ui, bandera: &'static str, f: impl FnOnce(&mut Ui) -> R) -> R {
    let chico = ui.ctx().content_rect().width() < 700.0;
    let marco = egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 12, bottom: 10 });
    egui::Panel::left("lateral").exact_size(if chico { LATERAL_CHICO } else { LATERAL }).resizable(false).show_separator_line(false).frame(marco).show(ui, |ui| {
        marca_app(ui, bandera);
        ui.add_space(espacio::S);
        ui.spacing_mut().item_spacing.y = 2.0;
        f(ui)
    }).inner
}

/// Icono y nombre de la app, sin «Vantel» (ya lo dice la barra de titulo).
pub fn marca_app(ui: &mut Ui, bandera: &'static str) {
    let Some(a) = crate::asociaciones::APPS.iter().find(|a| a.0 == bandera) else { return };
    let id = egui::Id::unique(("marca", bandera));
    let t: egui::TextureHandle = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| {
        let t = ui.ctx().load_texture(bandera, egui::ColorImage::from_rgba_unmultiplied([96, 96], a.4), egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    let chico = r.width() < 80.0;
    let q = Rect::from_center_size(egui::pos2(if chico { r.center().x } else { r.left() + 20.0 }, r.center().y), Vec2::splat(26.0));
    ui.painter().image(t.id(), q, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    if !chico {
        let n = crate::asociaciones::nombre_app(a.1).unwrap_or_default();
        let n = n.strip_prefix("Vantel ").unwrap_or(n);
        ui.painter().with_clip_rect(r).text(egui::pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, n, FontId::proportional(tipo::SUBTITULO), texto());
    }
}

/// La hoja del contenido, al lado del menu lateral.
pub fn centro() -> egui::Frame {
    egui::Frame::new()
        .fill(hoja())
        .stroke(pelo(hoja()))
        .corner_radius(CornerRadius::same(caracter().hoja))
        .inner_margin(Margin::symmetric(espacio::XL as i8 - 4, espacio::L as i8))
        .outer_margin(Margin { left: 0, right: 8, top: 8, bottom: 8 })
}

/// Ventanas sin menu (dialogos como Convertir o Propiedades): la hoja ocupa todo.
pub fn dialogo() -> egui::Frame {
    egui::Frame::new().fill(hoja()).inner_margin(Margin::symmetric(espacio::XL as i8, espacio::L as i8 + 4))
}

/// Titulo de una vista con sus acciones a la derecha. Igual en todas las apps.
pub fn cabecera<R>(ui: &mut Ui, t: &str, detalle: &str, acciones: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .allocate_ui_with_layout(Vec2::new(ui.available_width(), if detalle.is_empty() { ALTO + 4.0 } else { ALTO + 14.0 }), Layout::right_to_left(Align::Center), |ui| {
            let r = acciones(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if detalle.is_empty() {
                        ui.add_space(3.0);
                    }
                    ui.add(egui::Label::new(RichText::new(crate::tema::titulo(t)).size(tipo::TITULO + 1.0).strong().color(texto())).truncate().selectable(false));
                    if !detalle.is_empty() {
                        ui.add(egui::Label::new(RichText::new(detalle).size(tipo::CHICO).color(tenue())).truncate().selectable(false));
                    }
                });
            });
            r
        })
        .inner;
    ui.add_space(espacio::XS);
    r
}

/// Casilla de una lista (para marcar varios).
pub fn casilla(p: &egui::Painter, c: egui::Pos2, si: bool) {
    let r = Rect::from_center_size(c, Vec2::splat(16.0));
    let rad = rchico(5);
    if si {
        p.rect_filled(r, rad, acento());
        p.add(egui::Shape::line([(-3.8, 0.2), (-1.2, 2.9), (4.0, -2.9)].map(|(x, y)| c + Vec2::new(x, y)).to_vec(), Stroke::new(1.8, sobre_acento())));
    } else {
        p.rect_stroke(r, rad, Stroke::new(1.4, tenue()), egui::StrokeKind::Inside);
    }
}

/// Casilla con su texto (puede ir vacio), igual en todos los temas.
pub fn marca(ui: &mut Ui, si: &mut bool, t: impl Into<egui::WidgetText>) -> egui::Response {
    let t: egui::WidgetText = t.into();
    let nombre = t.text().to_string();
    let g = (!nombre.is_empty()).then(|| t.into_galley(ui, None, (ui.available_width() - 26.0).max(60.0), egui::TextStyle::Body));
    let medida = g.as_ref().map(|g| g.size()).unwrap_or_default();
    let ancho = if g.is_some() { 24.0 + medida.x } else { 18.0 };
    let (r, mut resp) = ui.allocate_exact_size(Vec2::new(ancho, medida.y.max(24.0)), Sense::click());
    if resp.clicked() {
        *si = !*si;
        resp.mark_changed();
    }
    let p = ui.painter();
    let c = egui::pos2(r.left() + 9.0, r.center().y);
    if resp.hovered() {
        p.circle_filled(c, 12.0, texto().gamma_multiply(capa::ENCIMA));
    }
    casilla(p, c, *si);
    if let Some(g) = g {
        p.galley(egui::pos2(r.left() + 24.0, r.center().y - medida.y / 2.0), g, if ui.is_enabled() { texto() } else { tenue() });
    }
    if resp.has_focus() {
        anillo(p, r.expand(2.0), 5);
    }
    let v = *si;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, v, &nombre));
    resp
}

/// Una linea de texto desde `x`, centrada en `y`. Lo que no cabe en `ancho` termina en «…».
pub fn recortado(p: &egui::Painter, x: f32, y: f32, ancho: f32, t: &str, tam: f32, color: Color32) {
    let mut j = egui::text::LayoutJob::simple_singleline(t.into(), FontId::proportional(tam), color);
    j.wrap = egui::text::TextWrapping::truncate_at_width(ancho.max(10.0));
    let g = p.layout_job(j);
    p.galley(egui::pos2(x, y - g.size().y / 2.0), g, color);
}

/// Etiqueta corta con el color de lo que significa. Lleva texto: no depende solo del color.
pub fn ficha(ui: &mut Ui, t: &str, color: Color32) {
    egui::Frame::new().fill(mezcla(tarjeta(), color, 0.14)).corner_radius(rchico(9)).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.add(egui::Label::new(RichText::new(t).size(tipo::NOTA).strong().color(color)).selectable(false));
    });
}

/// Medidor en miniatura para el menu lateral: nombre, valor y una barra.
pub fn medidor(ui: &mut Ui, t: &str, valor: &str, f: f32, color: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    if h > 0.0 {
        p.rect_filled(r, rc(), texto().gamma_multiply(capa::ENCIMA * h));
    }
    let z = r.shrink2(Vec2::new(10.0, 6.0));
    if r.width() > 80.0 {
        p.text(z.left_top(), Align2::LEFT_TOP, t, FontId::proportional(tipo::CHICO), tenue());
        p.text(z.right_top(), Align2::RIGHT_TOP, valor, FontId::proportional(tipo::CHICO), texto());
    } else {
        p.text(z.center_top(), Align2::CENTER_TOP, valor, FontId::proportional(tipo::NOTA), texto());
    }
    let via = Rect::from_min_max(egui::pos2(z.left(), z.bottom() - 4.0), z.max);
    p.rect_filled(via, rchico(2), texto().gamma_multiply(0.10));
    let v = ui.ctx().animate_value_with_time(resp.id.with("valor"), f.clamp(0.0, 1.0), movimiento::dur(movimiento::AMPLIO));
    p.rect_filled(Rect::from_min_size(via.min, Vec2::new(via.width() * v, via.height())), rchico(2), color);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{t} {valor}")));
    resp
}

/// Variable con el punto de la pantalla sobre el que se centra un dialogo («x,y»).
pub const SOBRE: &str = "VANTEL_SOBRE";

/// Centra las ventanas de este hilo sobre quien las pidio. El alto de los dialogos se ajusta solo en
/// los primeros cuadros, asi que se repite durante el primer segundo y medio; despues no se tocan.
pub fn centrar() {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, TRUE};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowRect, GetWindowTextLengthW, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};
    static PUNTO: std::sync::OnceLock<Option<(i32, i32, std::time::Instant)>> = std::sync::OnceLock::new();
    let Some((x, y, t)) = *PUNTO.get_or_init(|| {
        let v = std::env::var(SOBRE).ok()?;
        let (x, y) = v.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?, std::time::Instant::now()))
    }) else {
        return;
    };
    if t.elapsed().as_millis() > 1500 {
        return;
    }
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let p = *(l.0 as *const POINT);
        let mut r = RECT::default();
        if GetWindowTextLengthW(h) == 0 || GetWindowRect(h, &mut r).is_err() {
            return TRUE;
        }
        let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
        let (w, a, z) = (r.right - r.left, r.bottom - r.top, m.rcWork);
        let x = (p.x - w / 2).min(z.right - w).max(z.left);
        let y = (p.y - a / 2).min(z.bottom - a).max(z.top);
        if (x, y) != (r.left, r.top) {
            let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        TRUE
    }
    let p = POINT { x, y };
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(cada), LPARAM(&p as *const _ as isize));
    }
}

/// Que la ventana aparezca ya dibujada. eframe la muestra justo antes de entregar el primer cuadro y
/// Windows alcanza a pintarla en blanco; ademas los dialogos ajustan su alto en el segundo. Queda
/// tapada (existe, pero no se ve) hasta que pasaron esos cuadros.
pub fn sin_destello(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextLengthW};
    /// Cuadros que se dibujan tapados: el primero y el del alto ya ajustado.
    const CUADROS: u32 = 2;
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        if GetWindowTextLengthW(h) > 0 {
            let tapar = BOOL(l.0 as i32);
            let _ = DwmSetWindowAttribute(h, DWMWA_CLOAK, &tapar as *const _ as *const _, 4);
            VENTANA.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        }
        TRUE
    }
    fn poner(hilo: u32, tapar: bool) {
        unsafe {
            let _ = EnumThreadWindows(hilo, Some(cada), LPARAM(tapar as isize));
        }
    }
    let hilo = unsafe { GetCurrentThreadId() };
    static LISTA: AtomicBool = AtomicBool::new(false);
    static VAN: AtomicU32 = AtomicU32::new(0);
    poner(hilo, true);
    // Pase lo que pase con los cuadros, la ventana no se queda escondida.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        if !LISTA.swap(true, Relaxed) {
            poner(hilo, false);
            crate::apps::al_frente(HWND(VENTANA.load(Relaxed) as *mut _));
        }
    });
    ctx.on_begin_pass("destello", std::sync::Arc::new(move |ui: &mut egui::Ui| {
        if LISTA.load(Relaxed) {
            return;
        }
        if VAN.fetch_add(1, Relaxed) >= CUADROS {
            LISTA.store(true, Relaxed);
            poner(hilo, false);
            // Tapada, Windows no le da el teclado al mostrarla y quedaba atras.
            crate::apps::al_frente(HWND(VENTANA.load(Relaxed) as *mut _));
        } else {
            ui.ctx().request_repaint();
        }
    }));
}

/// Abre una ventana de la suite con el tema elegido. Lee la configuracion (idioma y tema).
pub fn abrir<A: eframe::App + 'static>(titulo: &str, icono: &'static [u8], tam: [f32; 2], minimo: [f32; 2], crear: impl FnOnce(&egui::Context) -> A + 'static) {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(titulo)
            .with_icon(egui::IconData { rgba: icono.to_vec(), width: 96, height: 96 })
            .with_inner_size(tam)
            .with_min_inner_size(minimo)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            centrar();
            sin_destello(&cc.egui_ctx);
            Ok(Box::new(crear(&cc.egui_ctx)))
        }),
    );
}

/// Una sola copia de cada app: si ya hay una abierta le deja lo pedido y devuelve false.
pub fn unica(nombre: &str, pedidos: &[String]) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
    unsafe {
        let m = CreateMutexW(None, true, &HSTRING::from(format!("Local\\Vantel_{nombre}")));
        if GetLastError() != ERROR_ALREADY_EXISTS {
            // Queda tomado mientras viva el proceso.
            std::mem::forget(m);
            return true;
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = std::fs::create_dir_all(buzon(nombre));
        let _ = std::fs::write(buzon(nombre).join(format!("{}.txt", std::process::id())), pedidos.join("\n"));
    }
    false
}

fn buzon(nombre: &str) -> std::path::PathBuf {
    crate::config::carpeta().join(format!("{nombre}-nuevas"))
}

/// Lo que dejo otra copia, sin esperar. `Some` aunque no pida nada: alguien abrio la app.
pub fn pedidos_nuevos(nombre: &str) -> Option<Vec<String>> {
    let mut v = None;
    for e in std::fs::read_dir(buzon(nombre)).ok()?.flatten() {
        let t = std::fs::read_to_string(e.path()).unwrap_or_default();
        let _ = std::fs::remove_file(e.path());
        v.get_or_insert_with(Vec::new).extend(t.lines().filter(|l| !l.is_empty()).map(str::to_string));
    }
    v
}

/// La ventana de esta app, para los hilos que no la dibujan.
static VENTANA: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Espera lo que dejen las otras copias y trae la ventana al frente.
pub fn vigilar(nombre: &'static str, ctx: &egui::Context, donde: crate::medios::Buzon<String>) {
    let c = ctx.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let Ok(rd) = std::fs::read_dir(buzon(nombre)) else { continue };
        for e in rd.flatten() {
            let t = std::fs::read_to_string(e.path()).unwrap_or_default();
            let _ = std::fs::remove_file(e.path());
            donde.lock().unwrap_or_else(|e| e.into_inner()).extend(t.lines().filter(|l| !l.is_empty()).map(str::to_string));
            c.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            c.send_viewport_cmd(egui::ViewportCommand::Focus);
            c.request_repaint();
            let h = VENTANA.load(std::sync::atomic::Ordering::Relaxed);
            if h != 0 {
                // Primero se restaura (lo hace el hilo de la ventana), despues pasa adelante.
                std::thread::sleep(std::time::Duration::from_millis(60));
                crate::apps::al_frente(windows::Win32::Foundation::HWND(h as *mut _));
            }
        }
    });
}

/// La ventana de esta app (desde el hilo que la dibuja).
pub fn mi_ventana() -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextLengthW, IsWindowVisible};
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 {
            *(l.0 as *mut HWND) = h;
            return false.into();
        }
        true.into()
    }
    let mut h = HWND::default();
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(cada), LPARAM(&mut h as *mut _ as isize));
    }
    (!h.is_invalid()).then_some(h)
}

/// Pinta la barra de titulo de las ventanas de este hilo con el color de la ventana.
pub fn pintar_titulo() {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::EnumThreadWindows;
    unsafe extern "system" fn cada(h: HWND, _: LPARAM) -> BOOL {
        let rgb = |c: Color32| c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16;
        // 20 = modo oscuro, 34 = borde, 35 = fondo del titulo, 36 = texto del titulo.
        for (que, v) in [(20, !crate::tema::t().claro as u32), (34, rgb(borde())), (35, rgb(fondo())), (36, rgb(texto()))] {
            let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(que), &v as *const u32 as *const _, 4);
        }
        TRUE
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(cada), LPARAM(0));
    }
}

// ---------------------------------------------------------------------------------------------
// Texto e iconos
// ---------------------------------------------------------------------------------------------

fn fuente_icono(tam: f32) -> FontId {
    FontId::new(tam, FontFamily::Name(crate::iconos::elegido().into()))
}

/// Los simbolos de los botones de las apps, en el estilo elegido.
fn fuente_simbolo(tam: f32) -> FontId {
    FontId::new(tam, FontFamily::Name(format!("apps_{}", crate::iconos::elegido()).into()))
}

/// Un simbolo de `iconos::APPS`, centrado.
pub fn pintar_simbolo(p: &egui::Painter, c: egui::Pos2, ch: char, tam: f32, color: Color32) {
    centrado(p, c, ch, fuente_simbolo(tam), color);
}

/// Pinta un simbolo con su dibujo justo al centro. Las fuentes de iconos traen aire de mas a un
/// lado, asi que centrar la letra deja el dibujo corrido.
fn centrado(p: &egui::Painter, c: egui::Pos2, t: impl ToString, fuente: FontId, col: Color32) {
    let g = p.layout_no_wrap(t.to_string(), fuente, col);
    p.galley(c - g.mesh_bounds.center().to_vec2(), g, col);
}

fn glifo(clave: &str) -> char {
    crate::iconos::glifo(crate::iconos::elegido(), clave)
}

pub fn icono(clave: &str, tam: f32, color: Color32) -> RichText {
    RichText::new(glifo(clave)).font(fuente_icono(tam)).color(color)
}

pub fn pintar_icono(p: &egui::Painter, c: egui::Pos2, clave: &str, tam: f32, color: Color32) {
    centrado(p, c, glifo(clave), fuente_icono(tam), color);
}

pub fn titulo(ui: &mut Ui, t: &str, detalle: &str) {
    ui.add(egui::Label::new(RichText::new(t).size(tipo::TITULO + 2.0).strong().color(texto())).truncate());
    if !detalle.is_empty() {
        ui.add_space(-espacio::XS);
        ui.add(egui::Label::new(RichText::new(detalle).size(tipo::CUERPO - 0.5).color(tenue())).truncate());
    }
}

/// Nombre de un grupo de controles.
pub fn rotulo(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(tipo::CHICO).strong().color(tenue()));
}

pub fn chico(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).size(tipo::CHICO - 0.5).color(tenue()));
}

pub fn truncado(ui: &mut Ui, t: RichText) -> egui::Response {
    ui.add(egui::Label::new(t).truncate().selectable(false))
}

// ---------------------------------------------------------------------------------------------
// Contenedores
// ---------------------------------------------------------------------------------------------

pub fn marco() -> egui::Frame {
    // Un borde de un pelo define la tarjeta sobre fondos parecidos sin agregar ruido.
    let t = crate::tema::t();
    let b = pelo(tarjeta());
    let f = egui::Frame::new().fill(tarjeta()).stroke(Stroke::new(b.width, mezcla(tarjeta(), b.color, if caracter().borde > 1.0 { 1.0 } else { 0.7 }))).corner_radius(rt());
    // Neo brutalista: sombra dura corrida, sin desenfoque.
    let f = if t.sombra_dura { f.shadow(egui::Shadow { offset: [3, 3], blur: 0, spread: 0, color: texto() }) } else { f };
    f.inner_margin(Margin::symmetric(espacio::L as i8, espacio::M as i8 + 2))
}

pub fn caja<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    marco()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            f(ui)
        })
        .inner
}

/// Lo que se ve cuando no hay nada: un icono, que pasa y que hacer.
pub fn vacio(ui: &mut Ui, clave: &str, t: &str, detalle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(espacio::XL));
        // El icono va en una placa suave: se lee como ilustracion, no como un boton.
        let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(caracter().hoja + 6), mezcla(hoja(), texto(), 0.06));
        ui.painter().rect_stroke(r, CornerRadius::same(caracter().hoja + 6), pelo(hoja()), egui::StrokeKind::Inside);
        pintar_icono(ui.painter(), r.center(), clave, 32.0, mezcla(fondo(), texto(), 0.55));
        ui.add_space(espacio::M);
        ui.label(RichText::new(t).size(tipo::SUBTITULO + 1.0).strong().color(texto()));
        if !detalle.is_empty() {
            ui.add_space(-espacio::XS);
            ui.add(egui::Label::new(RichText::new(detalle).color(tenue())).wrap());
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Botones
// ---------------------------------------------------------------------------------------------

/// Jerarquia de un boton con texto.
#[derive(Clone, Copy, PartialEq)]
enum Variante {
    /// La accion principal: relleno de acento. Una por vista.
    Primario,
    /// Acciones de apoyo: relleno neutro con borde de un pelo.
    Secundario,
    /// Borrar, quitar, cerrar sin vuelta atras.
    Destructivo,
}

/// Boton con texto dibujado a mano: mismo alto, radio, estados y movimiento en todas las ventanas.
fn boton(ui: &mut Ui, t: &str, activo: bool, v: Variante) -> bool {
    let r = boton_de(ui, t, activo, v, None, None::<fn(&egui::Painter, egui::Pos2, Color32)>);
    activo && r.clicked()
}

/// La accion principal a lo ancho de un menu lateral, con un dibujo antes del texto.
pub fn primario_ancho(ui: &mut Ui, t: &str, ancho: f32, icono: impl Fn(&egui::Painter, egui::Pos2, Color32)) -> egui::Response {
    boton_de(ui, t, true, Variante::Primario, Some(ancho), Some(icono))
}

fn boton_de(ui: &mut Ui, t: &str, activo: bool, v: Variante, fijo: Option<f32>, icono: Option<impl Fn(&egui::Painter, egui::Pos2, Color32)>) -> egui::Response {
    let fuente = FontId::proportional(tipo::CUERPO);
    let (fondo_base, letra) = match v {
        Variante::Primario => (acento(), sobre_acento()),
        Variante::Secundario => (control(), texto()),
        Variante::Destructivo => {
            if crate::tema::t().refinado {
                (peligro(), c32(crate::tema::sobre(estado(Estado::Peligro))))
            } else {
                (mezcla(peligro(), Color32::BLACK, 0.25), Color32::WHITE)
            }
        }
    };
    let g = ui.painter().layout_no_wrap(t.to_string(), fuente.clone(), letra);
    let minimo = if v == Variante::Primario { 96.0 } else { 0.0 };
    let ancho = fijo.unwrap_or((g.size().x + espacio::L * 2.0).max(minimo));
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ancho, ALTO), if activo { Sense::click() } else { Sense::hover() });
    let encima = anim(ui, resp.id.with("encima"), activo && resp.hovered(), movimiento::RAPIDO);
    let hundido = anim(ui, resp.id.with("hundido"), activo && resp.is_pointer_button_down_on(), movimiento::RAPIDO * 0.5);
    let p = ui.painter();
    // Encima aclara (u oscurece en claro) el relleno; presionado lo hunde un poco mas.
    let hacia = if crate::tema::t().claro && v != Variante::Secundario { Color32::BLACK } else { texto() };
    let mut relleno = mezcla(fondo_base, hacia, capa::ENCIMA * 1.4 * encima + capa::PRESIONADO * hundido);
    let mut tinta = letra;
    if !activo {
        // Desactivado: neutro para todas las jerarquias, asi nunca parece una accion disponible.
        relleno = control();
        tinta = mezcla(tarjeta(), texto(), capa::APAGADO);
    }
    let mut caja = r.shrink(hundido * 0.5);
    let rad = rc();
    let estilo = if activo && v == Variante::Primario { caracter().principal } else { Principal::Solido };
    let bruto = crate::tema::t().sombra_dura && activo;
    if bruto {
        // La sombra dura queda quieta y el boton se hunde sobre ella.
        p.rect_filled(r.translate(Vec2::splat(2.0)), rad, texto());
        caja = r.translate(Vec2::splat(2.0 * hundido));
    }
    match estilo {
        Principal::Degradado => degradado(p, caja, rad, relleno, mezcla(relleno, c32(crate::tema::t().acento2), 0.75)),
        Principal::Contorno => {
            p.rect_filled(caja, rad, acento().gamma_multiply(0.12 + 0.12 * encima + 0.10 * hundido));
            p.rect_stroke(caja, rad, Stroke::new(1.4, acento()), egui::StrokeKind::Inside);
            tinta = tinta_acento();
        }
        _ => {
            p.rect_filled(caja, rad, relleno);
        }
    }
    if crate::tema::t().clasico {
        let (luz, sombra) = if hundido > 0.5 { (Color32::from_gray(90), Color32::WHITE) } else { (Color32::WHITE, Color32::from_gray(90)) };
        for (a, b, col) in [(caja.left_top(), caja.right_top(), luz), (caja.left_top(), caja.left_bottom(), luz), (caja.left_bottom(), caja.right_bottom(), sombra), (caja.right_top(), caja.right_bottom(), sombra)] {
            p.line_segment([a, b], Stroke::new(1.0, col));
        }
    } else if bruto {
        p.rect_stroke(caja, rad, Stroke::new(1.6, texto()), egui::StrokeKind::Inside);
    } else if v == Variante::Secundario || !activo {
        let b = pelo(tarjeta());
        p.rect_stroke(caja, rad, Stroke::new(b.width.max(1.0), mezcla(b.color, texto(), 0.08 * encima)), egui::StrokeKind::Inside);
    }
    match icono {
        Some(f) => {
            let x = caja.center().x - (g.size().x + 24.0) / 2.0;
            f(p, egui::pos2(x + 8.0, caja.center().y), tinta);
            p.text(egui::pos2(x + 24.0, caja.center().y), Align2::LEFT_CENTER, t, fuente, tinta);
        }
        None => {
            p.text(caja.center(), Align2::CENTER_CENTER, t, fuente, tinta);
        }
    }
    if resp.has_focus() {
        anillo(p, r, radio_control());
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, activo, t));
    if activo { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// La accion principal de la ventana. Solo una a la vez.
pub fn primario(ui: &mut Ui, t: &str, activo: bool) -> bool {
    boton(ui, t, activo, Variante::Primario)
}

pub fn secundario(ui: &mut Ui, t: &str, activo: bool) -> bool {
    boton(ui, t, activo, Variante::Secundario)
}

/// Borra o cierra algo: relleno rojo.
pub fn destructivo(ui: &mut Ui, t: &str, activo: bool) -> bool {
    boton(ui, t, activo, Variante::Destructivo)
}

/// Boton de solo icono, sin fondo hasta pasar el mouse.
pub fn boton_icono(ui: &mut Ui, clave: &str, ayuda: &str, elegido: bool) -> egui::Response {
    boton_icono_de(ui, clave, ayuda, elegido, ALTO, 17.0)
}

pub fn boton_icono_de(ui: &mut Ui, clave: &str, ayuda: &str, elegido: bool, lado: f32, tam: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(lado), Sense::click());
    let t = anim(ui, resp.id, resp.hovered() && ui.is_enabled(), movimiento::RAPIDO);
    let h = anim(ui, resp.id.with("hundido"), resp.is_pointer_button_down_on(), movimiento::RAPIDO * 0.5);
    let p = ui.painter();
    let rad = rc_dentro(1);
    // Lo elegido lleva una placa tenue fija; el mouse suma su capa encima.
    let capa_total = if elegido { capa::ELEGIDO } else { 0.0 } + capa::ENCIMA * 1.6 * t + capa::PRESIONADO * h;
    if capa_total > 0.0 {
        p.rect_filled(r.shrink(h * 0.5), rad, texto().gamma_multiply(capa_total));
    }
    let col = if !ui.is_enabled() { tenue().gamma_multiply(capa::APAGADO + 0.1) } else if elegido { tinta_acento() } else { mezcla(tenue(), texto(), 0.35 + 0.65 * t) };
    centrado(p, r.center(), glifo(clave), fuente_icono(tam), col);
    if resp.has_focus() {
        anillo(p, r, radio_control());
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ayuda));
    if ayuda.is_empty() { resp } else { resp.on_hover_text(ayuda) }
}

/// Como `boton_icono`, con un simbolo de Windows.
pub fn boton_simbolo(ui: &mut Ui, t: &str, ayuda: &str, elegido: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(ALTO), Sense::click());
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    ui.painter().rect_filled(r, rc_dentro(1), texto().gamma_multiply(capa::ENCIMA * 1.6 * h + if elegido { capa::ELEGIDO } else { 0.0 }));
    centrado(ui.painter(), r.center(), t, fuente_simbolo(15.0), if elegido { tinta_acento() } else { mezcla(tenue(), texto(), 0.4 + 0.6 * h) });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, ayuda));
    resp.on_hover_text(ayuda)
}

/// «?» en la cabecera de una app.
pub fn boton_ayuda(ui: &mut Ui, ayuda: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(ALTO), Sense::click());
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    let p = ui.painter();
    p.rect_filled(r, rc(), texto().gamma_multiply(capa::ENCIMA * 1.6 * h));
    p.text(r.center(), Align2::CENTER_CENTER, "?", FontId::proportional(15.0), mezcla(tenue(), texto(), 0.35 + 0.65 * h));
    if resp.has_focus() {
        anillo(p, r, radio_control());
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ayuda));
    resp.on_hover_text(ayuda)
}

/// Boton redondo con fondo de acento (reproducir, pausar).
pub fn boton_redondo(ui: &mut Ui, clave: &str, ayuda: &str, lado: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(lado), Sense::click());
    let t = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    let h = anim(ui, resp.id.with("hundido"), resp.is_pointer_button_down_on(), movimiento::RAPIDO * 0.5);
    // Sombra corta del color del acento: el boton de reproducir es el protagonista del reproductor.
    if !crate::tema::t().claro {
        ui.painter().circle_filled(r.center() + Vec2::new(0.0, 2.0), lado / 2.0 + 1.0, acento().gamma_multiply(0.12 + 0.10 * t));
    }
    ui.painter().circle_filled(r.center(), lado / 2.0 - 1.0 + t - 1.5 * h, mezcla(acento(), texto(), 0.12 * t));
    if resp.has_focus() {
        ui.painter().circle_stroke(r.center(), lado / 2.0 + foco::SEPARACION + 1.0, Stroke::new(foco::GROSOR, texto()));
    }
    // Un triangulo pesa mas del lado ancho: se ve centrado un poco a la derecha.
    let c = r.center() + Vec2::new(if clave == "play" { lado * 0.03 } else { 0.0 }, 0.0);
    centrado(ui.painter(), c, crate::iconos::glifo(crate::iconos::relleno(), clave), FontId::new(lado * 0.46, FontFamily::Name(crate::iconos::relleno().into())), sobre_acento());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ayuda));
    resp.on_hover_text(ayuda)
}

/// Botones unidos para elegir una opcion entre pocas. Todas miden lo mismo.
pub fn segmentos<T: PartialEq + Copy>(ui: &mut Ui, valor: &mut T, opciones: &[(T, &str)]) -> bool {
    segmentos_de(ui, valor, opciones, ui.available_width())
}

pub fn segmentos_de<T: PartialEq + Copy>(ui: &mut Ui, valor: &mut T, opciones: &[(T, &str)], ancho: f32) -> bool {
    let n = opciones.len().max(1) as f32;
    let (r, _) = ui.allocate_exact_size(Vec2::new(ancho, ALTO), Sense::hover());
    let id = ui.id().with(("seg", r.min.x as i32, r.min.y as i32, opciones.len()));
    let p = ui.painter().clone();
    p.rect_filled(r, rc(), control());
    let paso = r.width() / n;
    let actual = opciones.iter().position(|o| o.0 == *valor);
    if let Some(i) = actual {
        // Lo elegido se desliza hasta su lugar.
        let x = ui.ctx().animate_value_with_time(id, i as f32, movimiento::dur(movimiento::NORMAL));
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * x, r.top()), Vec2::new(paso, r.height())).shrink(3.0);
        // La pastilla elegida flota apenas sobre la pista: sombra de un pixel en vez de un borde.
        p.rect_filled(caja.translate(Vec2::new(0.0, 1.0)), rc_dentro(3), Color32::from_black_alpha(if crate::tema::t().claro { 18 } else { 40 }));
        match caracter().seleccion {
            Seleccion::Solida => {
                p.rect_filled(caja, rc_dentro(3), acento());
            }
            Seleccion::Pildora | Seleccion::Plana => {
                p.rect_filled(caja, rc_dentro(3), mezcla(control(), acento(), 0.30));
            }
            Seleccion::Contorno => {
                p.rect_filled(caja, rc_dentro(3), mezcla(control(), acento(), 0.12));
                p.rect_stroke(caja, rc_dentro(3), Stroke::new(1.0, acento()), egui::StrokeKind::Inside);
            }
            Seleccion::Velo => degradado(&p, caja, rc_dentro(3), mezcla(control(), acento(), 0.45), mezcla(control(), acento(), 0.12)),
            Seleccion::Filo => {
                p.rect_filled(caja, rc_dentro(3), elegido());
                p.rect_filled(Rect::from_min_max(egui::pos2(caja.left() + 8.0, caja.bottom() - 2.0), egui::pos2(caja.right() - 8.0, caja.bottom())), CornerRadius::ZERO, acento());
            }
            Seleccion::Marca => {
                p.rect_filled(caja, rc_dentro(3), elegido());
            }
        }
    }
    let mut cambio = false;
    for (i, (v, t)) in opciones.iter().enumerate() {
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * i as f32, r.top()), Vec2::new(paso, r.height()));
        let resp = ui.interact(caja, id.with(i), Sense::click());
        let sel = actual == Some(i);
        let col = if sel { if caracter().seleccion == Seleccion::Solida { sobre_acento() } else if caracter().seleccion == Seleccion::Marca { sobre_elegido() } else { texto() } } else if resp.hovered() { texto() } else { mezcla(tenue(), texto(), 0.5) };
        let g = p.layout_no_wrap(t.to_string(), FontId::proportional(tipo::CUERPO - 0.5), col);
        let escala = if g.size().x > paso - espacio::S { tipo::NOTA } else { tipo::CUERPO - 0.5 };
        p.with_clip_rect(caja.shrink(2.0)).text(caja.center(), Align2::CENTER_CENTER, *t, FontId::proportional(escala), col);
        if resp.has_focus() {
            p.rect_stroke(caja.shrink(2.0), rc_dentro(2), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Inside);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, sel, *t));
        if resp.clicked() && !sel {
            *valor = *v;
            cambio = true;
        }
    }
    cambio
}

/// Entrada del menu lateral.
pub fn entrada(ui: &mut Ui, clave: &str, t: &str, cuenta: Option<usize>, elegido: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), alto::FILA - 2.0 + crate::aspecto::holgura()), Sense::click());
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    let e = anim(ui, resp.id.with("elegido"), elegido, movimiento::NORMAL);
    let p = ui.painter();
    let (ci, ct) = resaltar(p, r, e, h);
    if r.width() < 80.0 {
        // Menu angosto: solo el icono; el nombre sale al pasar el mouse.
        centrado(p, r.center(), glifo(clave), fuente_icono(18.0), ci);
        if resp.has_focus() {
            p.rect_stroke(r, rc(), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Inside);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, t));
        return resp.on_hover_text(t);
    }
    centrado(p, egui::pos2(r.left() + 20.0, r.center().y), glifo(clave), fuente_icono(17.0), ci);
    let der = if cuenta.is_some() { 38.0 } else { 8.0 };
    let zona = Rect::from_min_max(egui::pos2(r.left() + 38.0, r.top()), egui::pos2(r.right() - der, r.bottom()));
    p.with_clip_rect(zona).text(egui::pos2(zona.left(), r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(tipo::CUERPO - 0.5), ct);
    if resp.has_focus() {
        p.rect_stroke(r, rc(), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Inside);
    }
    if let Some(n) = cuenta.filter(|n| *n > 0) {
        // Contador en una capsula discreta, alineada a la derecha.
        let g = p.layout_no_wrap(n.to_string(), FontId::proportional(tipo::NOTA), ct);
        let caja = Rect::from_center_size(egui::pos2(r.right() - espacio::S - (g.size().x + 12.0) / 2.0, r.center().y), Vec2::new(g.size().x + 12.0, 18.0));
        p.rect_filled(caja, rchico(9), ct.gamma_multiply(if elegido { 0.16 } else { 0.10 }));
        p.galley(caja.center() - g.size() / 2.0, g, ct);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, t));
    resp
}

/// Fila de una opcion: nombre y ayuda a la izquierda, control a la derecha.
pub fn opcion(ui: &mut Ui, t: &str, ayuda: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(ALTO);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_max_width((ui.available_width() * 0.58).max(160.0));
            ui.label(RichText::new(t).color(texto()));
            if !ayuda.is_empty() {
                ui.add(egui::Label::new(RichText::new(ayuda).size(12.0).color(tenue())).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), f);
    });
}

/// Caja de buscar con lupa dibujada por el texto de ayuda.
pub fn buscar(ui: &mut Ui, valor: &mut String, ayuda: &str, ancho: f32) -> egui::Response {
    // La lupa va dibujada dentro del campo; el texto empieza despues de ella.
    let resp = ui.add(egui::TextEdit::singleline(valor).hint_text(ayuda).desired_width(ancho).margin(Margin { left: 32, right: 10, top: 7, bottom: 7 }));
    let r = resp.rect;
    let col = if resp.has_focus() { acento() } else { tenue() };
    let c = egui::pos2(r.left() + 16.0, r.center().y - 1.0);
    ui.painter().circle_stroke(c, 5.0, Stroke::new(1.6, col));
    ui.painter().line_segment([c + Vec2::splat(3.8), c + Vec2::splat(7.2)], Stroke::new(1.8, col));
    resp
}

// ---------------------------------------------------------------------------------------------
// Avance
// ---------------------------------------------------------------------------------------------

/// Barra de avance fina. Sin valor, un tramo que va y viene.
pub fn avance(ui: &mut Ui, f: Option<f32>, color: Color32) {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), espacio::XS + 2.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(3), mezcla(tarjeta(), texto(), 0.10));
    let lleno = match f {
        // El avance se desliza hasta el valor nuevo en vez de saltar.
        Some(f) => {
            let v = ui.ctx().animate_value_with_time(resp.id.with("avance"), f.clamp(0.0, 1.0), movimiento::dur(movimiento::AMPLIO));
            Rect::from_min_size(r.min, Vec2::new(r.width() * v, r.height()))
        }
        None if crate::accesible::sin_animacion() => Rect::from_min_size(egui::pos2(r.left() + r.width() * 0.375, r.top()), Vec2::new(r.width() * 0.25, r.height())),
        None => {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            let t = movimiento::estandar(((ui.input(|i| i.time) * 0.7).fract() as f32 * 2.0 - 1.0).abs());
            Rect::from_min_size(egui::pos2(r.left() + r.width() * 0.7 * t, r.top()), Vec2::new(r.width() * 0.3, r.height()))
        }
    };
    if lleno.width() > 0.5 {
        p.rect_filled(lleno, CornerRadius::same(3), color);
    }
}

/// Linea de tiempo o volumen: se arrastra o se toca. Devuelve el valor nuevo (0 a 1) y si ya se solto.
pub fn linea(ui: &mut Ui, valor: f32, ancho: f32, ayuda: impl Fn(f32) -> String) -> Option<(f32, bool)> {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ancho, 20.0), Sense::click_and_drag());
    let pos = |p: egui::Pos2| ((p.x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0);
    let id = resp.id.with("arrastre");
    let apunta = resp.interact_pointer_pos().map(pos);
    let soltado = resp.drag_stopped() || resp.clicked();
    if let Some(v) = apunta {
        ui.data_mut(|d| d.insert_temp(id, v));
    }
    let en_curso: Option<f32> = ui.data(|d| d.get_temp(id));
    let v = if resp.dragged() { apunta.unwrap_or(valor) } else { valor }.clamp(0.0, 1.0);
    let t = anim(ui, resp.id, resp.hovered() || resp.dragged(), movimiento::RAPIDO);
    let alto = 4.0 + 2.0 * t;
    let via = Rect::from_center_size(r.center(), Vec2::new(r.width(), alto));
    let p = ui.painter();
    p.rect_filled(via, CornerRadius::same(3), texto().gamma_multiply(0.14));
    p.rect_filled(Rect::from_min_max(via.min, egui::pos2(r.left() + r.width() * v, via.bottom())), CornerRadius::same(3), acento());
    if t > 0.0 {
        // Perilla con sombra corta, para que se lea sobre cualquier fondo.
        let c = egui::pos2(r.left() + r.width() * v, r.center().y);
        p.circle_filled(c + Vec2::new(0.0, 1.0), 7.0 * t, Color32::from_black_alpha(50));
        p.circle_filled(c, 6.5 * t, if crate::tema::t().claro { Color32::WHITE } else { texto() });
    }
    if resp.has_focus() {
        anillo(p, via, 3);
    }
    if let Some(h) = resp.hover_pos() {
        let s = ayuda(pos(h));
        if !s.is_empty() {
            resp.clone().on_hover_text_at_pointer(s);
        }
    }
    if soltado {
        return en_curso.or(apunta).map(|v| (v, true));
    }
    apunta.filter(|_| resp.dragged()).map(|v| (v, false))
}

// ---------------------------------------------------------------------------------------------
// Formatos
// ---------------------------------------------------------------------------------------------

/// «3:07» o «1:02:45».
pub fn duracion(s: f64) -> String {
    if !s.is_finite() || s < 0.0 {
        return "–:––".into();
    }
    let s = s as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn duraciones() {
        assert_eq!(super::duracion(187.9), "3:07");
        assert_eq!(super::duracion(3765.0), "1:02:45");
        assert_eq!(super::duracion(f64::NAN), "–:––");
    }
}

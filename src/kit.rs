//! Piezas visuales comunes de las ventanas de Vantel (egui). Una sola estetica para todas:
//! - Los colores salen siempre del tema elegido, nunca escritos a mano.
//! - El acento se reserva para la accion principal y lo elegido; lo demas es neutro.
//! - Tarjetas planas sin borde, letra en cuatro tamanos y separaciones de 4, 8, 12, 16 y 24.
//! - La barra de titulo de Windows toma el color de la ventana.

use eframe::egui;
use egui::{Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

pub(crate) use crate::ajustes::{borde, c32, fondo, interruptor, mezcla, tarjeta, tenue, texto, verde as acento};
use crate::tema::{estado, Estado};

pub const RADIO: u8 = 10;
pub const ALTO: f32 = 32.0;

pub fn sobre_acento() -> Color32 {
    c32(crate::tema::sobre_acento())
}
pub fn peligro() -> Color32 {
    c32(estado(Estado::Peligro))
}
pub fn aviso() -> Color32 {
    c32(estado(Estado::Aviso))
}
/// Relleno de los controles en reposo.
pub fn control() -> Color32 {
    mezcla(tarjeta(), texto(), 0.07)
}
/// Fondo de los paneles laterales, apenas distinto del de la ventana.
pub fn lateral() -> Color32 {
    mezcla(fondo(), texto(), 0.03)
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
    FontId::new(tam, FontFamily::Name("phosphor".into()))
}

/// Pinta un simbolo con su dibujo justo al centro. Las fuentes de iconos traen aire de mas a un
/// lado, asi que centrar la letra deja el dibujo corrido.
fn centrado(p: &egui::Painter, c: egui::Pos2, t: impl ToString, fuente: FontId, col: Color32) {
    let g = p.layout_no_wrap(t.to_string(), fuente, col);
    p.galley(c - g.mesh_bounds.center().to_vec2(), g, col);
}

fn glifo(clave: &str) -> char {
    crate::iconos::glifo("phosphor", clave)
}

pub fn icono(clave: &str, tam: f32, color: Color32) -> RichText {
    RichText::new(glifo(clave)).font(fuente_icono(tam)).color(color)
}

pub fn pintar_icono(p: &egui::Painter, c: egui::Pos2, clave: &str, tam: f32, color: Color32) {
    centrado(p, c, glifo(clave), fuente_icono(tam), color);
}

pub fn titulo(ui: &mut Ui, t: &str, detalle: &str) {
    ui.add(egui::Label::new(RichText::new(t).size(22.0).strong().color(texto())).truncate());
    if !detalle.is_empty() {
        ui.add(egui::Label::new(RichText::new(detalle).color(tenue())).truncate());
    }
}

/// Nombre de un grupo de controles.
pub fn rotulo(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(12.5).color(tenue()));
}

pub fn chico(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).size(12.0).color(tenue()));
}

pub fn truncado(ui: &mut Ui, t: RichText) -> egui::Response {
    ui.add(egui::Label::new(t).truncate().selectable(false))
}

// ---------------------------------------------------------------------------------------------
// Contenedores
// ---------------------------------------------------------------------------------------------

pub fn marco() -> egui::Frame {
    egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(RADIO + 2)).inner_margin(Margin::symmetric(16, 14))
}

pub fn caja<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    marco()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            f(ui)
        })
        .inner
}

/// Panel del centro, con el margen de siempre.
pub fn centro() -> egui::Frame {
    egui::Frame::new().fill(fondo()).inner_margin(Margin::symmetric(20, 16))
}

pub fn marco_lateral() -> egui::Frame {
    egui::Frame::new().fill(lateral()).inner_margin(Margin::symmetric(10, 14))
}

/// Lo que se ve cuando no hay nada: un icono, que pasa y que hacer.
pub fn vacio(ui: &mut Ui, clave: &str, t: &str, detalle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.3).max(24.0));
        ui.label(icono(clave, 40.0, mezcla(fondo(), texto(), 0.35)));
        ui.add_space(4.0);
        ui.label(RichText::new(t).size(16.0).strong().color(texto()));
        if !detalle.is_empty() {
            ui.label(RichText::new(detalle).color(tenue()));
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Botones
// ---------------------------------------------------------------------------------------------

/// La accion principal de la ventana. Solo una a la vez.
pub fn primario(ui: &mut Ui, t: &str, activo: bool) -> bool {
    let b = egui::Button::new(RichText::new(t).strong().color(sobre_acento())).fill(acento()).stroke(Stroke::NONE).corner_radius(RADIO).min_size(Vec2::new(96.0, ALTO));
    ui.add_enabled(activo, b).clicked()
}

pub fn secundario(ui: &mut Ui, t: &str, activo: bool) -> bool {
    let b = egui::Button::new(RichText::new(t).color(texto())).corner_radius(RADIO).min_size(Vec2::new(0.0, ALTO));
    ui.add_enabled(activo, b).clicked()
}

/// Borra o cierra algo: relleno rojo.
pub fn destructivo(ui: &mut Ui, t: &str, activo: bool) -> bool {
    let b = egui::Button::new(RichText::new(t).strong().color(Color32::WHITE)).fill(mezcla(peligro(), Color32::BLACK, 0.25)).stroke(Stroke::NONE).corner_radius(RADIO).min_size(Vec2::new(0.0, ALTO));
    ui.add_enabled(activo, b).clicked()
}

/// Boton de solo icono, sin fondo hasta pasar el mouse.
pub fn boton_icono(ui: &mut Ui, clave: &str, ayuda: &str, elegido: bool) -> egui::Response {
    boton_icono_de(ui, clave, ayuda, elegido, ALTO, 17.0)
}

pub fn boton_icono_de(ui: &mut Ui, clave: &str, ayuda: &str, elegido: bool, lado: f32, tam: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(lado), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && ui.is_enabled(), 0.1);
    let p = ui.painter();
    if t > 0.0 {
        p.rect_filled(r, CornerRadius::same(RADIO - 2), texto().gamma_multiply(0.10 * t));
    }
    let col = if !ui.is_enabled() { tenue().gamma_multiply(0.5) } else if elegido { acento() } else { mezcla(tenue(), texto(), 0.4 + 0.6 * t) };
    centrado(p, r.center(), glifo(clave), fuente_icono(tam), col);
    if resp.has_focus() {
        p.rect_stroke(r, CornerRadius::same(RADIO - 2), Stroke::new(1.5, acento()), egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ayuda));
    if ayuda.is_empty() { resp } else { resp.on_hover_text(ayuda) }
}

/// Como `boton_icono`, con un simbolo de Windows.
pub fn boton_simbolo(ui: &mut Ui, t: &str, ayuda: &str, elegido: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(ALTO), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
    ui.painter().rect_filled(r, CornerRadius::same(RADIO - 2), texto().gamma_multiply(0.10 * h));
    centrado(ui.painter(), r.center(), t, FontId::new(15.0, FontFamily::Name("simbolos".into())), if elegido { acento() } else { mezcla(tenue(), texto(), 0.4 + 0.6 * h) });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, ayuda));
    resp.on_hover_text(ayuda)
}

/// Boton redondo con fondo de acento (reproducir, pausar).
pub fn boton_redondo(ui: &mut Ui, clave: &str, ayuda: &str, lado: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(lado), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
    ui.painter().circle_filled(r.center(), lado / 2.0 - 1.0 + t, mezcla(acento(), texto(), 0.15 * t));
    // Un triangulo pesa mas del lado ancho: se ve centrado un poco a la derecha.
    let c = r.center() + Vec2::new(if clave == "play" { lado * 0.03 } else { 0.0 }, 0.0);
    centrado(ui.painter(), c, crate::iconos::glifo("phosphor_fill", clave), FontId::new(lado * 0.46, FontFamily::Name("phosphor_fill".into())), sobre_acento());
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
    p.rect_filled(r, CornerRadius::same(RADIO), control());
    let paso = r.width() / n;
    let actual = opciones.iter().position(|o| o.0 == *valor);
    if let Some(i) = actual {
        // Lo elegido se desliza hasta su lugar.
        let x = ui.ctx().animate_value_with_time(id, i as f32, 0.12);
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * x, r.top()), Vec2::new(paso, r.height())).shrink(3.0);
        p.rect_filled(caja, CornerRadius::same(RADIO - 3), acento());
    }
    let mut cambio = false;
    for (i, (v, t)) in opciones.iter().enumerate() {
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * i as f32, r.top()), Vec2::new(paso, r.height()));
        let resp = ui.interact(caja, id.with(i), Sense::click());
        let sel = actual == Some(i);
        let col = if sel { sobre_acento() } else if resp.hovered() { texto() } else { mezcla(tenue(), texto(), 0.5) };
        let g = p.layout_no_wrap(t.to_string(), FontId::proportional(13.5), col);
        let escala = if g.size().x > paso - 8.0 { 11.5 } else { 13.5 };
        p.with_clip_rect(caja.shrink(2.0)).text(caja.center(), Align2::CENTER_CENTER, *t, FontId::proportional(escala), col);
        if resp.has_focus() {
            p.rect_stroke(caja.shrink(2.0), CornerRadius::same(RADIO - 2), Stroke::new(1.5, texto()), egui::StrokeKind::Inside);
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
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let p = ui.painter();
    if elegido || resp.hovered() {
        p.rect_filled(r, CornerRadius::same(RADIO - 2), texto().gamma_multiply(if elegido { 0.10 } else { 0.05 }));
    }
    centrado(p, egui::pos2(r.left() + 20.0, r.center().y), glifo(clave), fuente_icono(17.0), if elegido { acento() } else { tenue() });
    let der = if cuenta.is_some() { 38.0 } else { 8.0 };
    let zona = Rect::from_min_max(egui::pos2(r.left() + 38.0, r.top()), egui::pos2(r.right() - der, r.bottom()));
    p.with_clip_rect(zona).text(egui::pos2(zona.left(), r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), if elegido { texto() } else { mezcla(tenue(), texto(), 0.5) });
    if let Some(n) = cuenta.filter(|n| *n > 0) {
        p.text(egui::pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, n, FontId::proportional(12.0), tenue());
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
    ui.add(egui::TextEdit::singleline(valor).hint_text(ayuda).desired_width(ancho).margin(Margin::symmetric(10, 7)))
}

// ---------------------------------------------------------------------------------------------
// Avance
// ---------------------------------------------------------------------------------------------

/// Barra de avance fina. Sin valor, un tramo que va y viene.
pub fn avance(ui: &mut Ui, f: Option<f32>, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(2), mezcla(tarjeta(), texto(), 0.12));
    let lleno = match f {
        Some(f) => Rect::from_min_size(r.min, Vec2::new(r.width() * f.clamp(0.0, 1.0), r.height())),
        None => {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            let t = (ui.input(|i| i.time) * 1.4).sin() as f32 * 0.5 + 0.5;
            Rect::from_min_size(egui::pos2(r.left() + r.width() * 0.75 * t, r.top()), Vec2::new(r.width() * 0.25, r.height()))
        }
    };
    p.rect_filled(lleno, CornerRadius::same(2), color);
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
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.dragged(), 0.1);
    let alto = 4.0 + 2.0 * t;
    let via = Rect::from_center_size(r.center(), Vec2::new(r.width(), alto));
    let p = ui.painter();
    p.rect_filled(via, CornerRadius::same(3), texto().gamma_multiply(0.16));
    p.rect_filled(Rect::from_min_max(via.min, egui::pos2(r.left() + r.width() * v, via.bottom())), CornerRadius::same(3), acento());
    if t > 0.0 {
        p.circle_filled(egui::pos2(r.left() + r.width() * v, r.center().y), 6.5 * t, texto());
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

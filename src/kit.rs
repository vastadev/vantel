//! Piezas visuales comunes de las ventanas de Vantel (egui). Una sola estetica para todas:
//! - Los colores salen siempre del tema elegido, nunca escritos a mano.
//! - El acento se reserva para la accion principal y lo elegido; lo demas es neutro.
//! - Medidas, letra, movimiento y capas de estado del Design System (`diseno.rs`).
//! - Cada control tiene sus estados: reposo, encima, presionado, foco del teclado y desactivado.
//! - La barra de titulo de Windows toma el color de la ventana.

use eframe::egui;
use egui::{Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

pub(crate) use crate::ajustes::{borde, c32, fondo, interruptor, mezcla, tarjeta, tenue, texto, verde as acento};
use crate::diseno::{alto, capa, espacio, foco, movimiento, radio, tipo};
use crate::tema::{estado, Estado};

pub const RADIO: u8 = radio::CONTROL;
pub const ALTO: f32 = alto::CONTROL;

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
    egui::Frame::new()
        .fill(tarjeta())
        .stroke(Stroke::new(1.0, mezcla(tarjeta(), texto(), capa::BORDE * 0.6)))
        .corner_radius(CornerRadius::same(radio::TARJETA))
        .inner_margin(Margin::symmetric(espacio::L as i8, espacio::M as i8 + 2))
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
    egui::Frame::new().fill(fondo()).inner_margin(Margin::symmetric(espacio::XL as i8, espacio::L as i8 + 4))
}

pub fn marco_lateral() -> egui::Frame {
    egui::Frame::new().fill(lateral()).inner_margin(Margin::symmetric(espacio::S as i8 + 2, espacio::L as i8))
}

/// Lo que se ve cuando no hay nada: un icono, que pasa y que hacer.
pub fn vacio(ui: &mut Ui, clave: &str, t: &str, detalle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(espacio::XL));
        // El icono va en una placa suave: se lee como ilustracion, no como un boton.
        let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(22), mezcla(fondo(), texto(), 0.06));
        ui.painter().rect_stroke(r, CornerRadius::same(22), Stroke::new(1.0, mezcla(fondo(), texto(), capa::BORDE)), egui::StrokeKind::Inside);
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
    let ancho = (g.size().x + espacio::L * 2.0).max(minimo);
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
    let caja = r.shrink(hundido * 0.5);
    let rad = CornerRadius::same(RADIO);
    p.rect_filled(caja, rad, relleno);
    if v == Variante::Secundario || !activo {
        p.rect_stroke(caja, rad, Stroke::new(1.0, mezcla(tarjeta(), texto(), capa::BORDE + 0.06 * encima)), egui::StrokeKind::Inside);
    }
    p.text(caja.center(), Align2::CENTER_CENTER, t, fuente, tinta);
    if resp.has_focus() {
        anillo(p, r, RADIO);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, activo, t));
    if activo {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    activo && resp.clicked()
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
    let rad = CornerRadius::same(radio::interno(RADIO, 1));
    // Lo elegido lleva una placa tenue fija; el mouse suma su capa encima.
    let capa_total = if elegido { capa::ELEGIDO } else { 0.0 } + capa::ENCIMA * 1.6 * t + capa::PRESIONADO * h;
    if capa_total > 0.0 {
        p.rect_filled(r.shrink(h * 0.5), rad, texto().gamma_multiply(capa_total));
    }
    let col = if !ui.is_enabled() { tenue().gamma_multiply(capa::APAGADO + 0.1) } else if elegido { acento() } else { mezcla(tenue(), texto(), 0.35 + 0.65 * t) };
    centrado(p, r.center(), glifo(clave), fuente_icono(tam), col);
    if resp.has_focus() {
        anillo(p, r, RADIO);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ayuda));
    if ayuda.is_empty() { resp } else { resp.on_hover_text(ayuda) }
}

/// Como `boton_icono`, con un simbolo de Windows.
pub fn boton_simbolo(ui: &mut Ui, t: &str, ayuda: &str, elegido: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(ALTO), Sense::click());
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    ui.painter().rect_filled(r, CornerRadius::same(radio::interno(RADIO, 1)), texto().gamma_multiply(capa::ENCIMA * 1.6 * h + if elegido { capa::ELEGIDO } else { 0.0 }));
    centrado(ui.painter(), r.center(), t, FontId::new(15.0, FontFamily::Name("simbolos".into())), if elegido { acento() } else { mezcla(tenue(), texto(), 0.4 + 0.6 * h) });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, ayuda));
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
        let x = ui.ctx().animate_value_with_time(id, i as f32, movimiento::dur(movimiento::NORMAL));
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * x, r.top()), Vec2::new(paso, r.height())).shrink(3.0);
        // La pastilla elegida flota apenas sobre la pista: sombra de un pixel en vez de un borde.
        p.rect_filled(caja.translate(Vec2::new(0.0, 1.0)), CornerRadius::same(radio::interno(RADIO, 3)), Color32::from_black_alpha(if crate::tema::t().claro { 18 } else { 40 }));
        p.rect_filled(caja, CornerRadius::same(radio::interno(RADIO, 3)), elegido());
    }
    let mut cambio = false;
    for (i, (v, t)) in opciones.iter().enumerate() {
        let caja = Rect::from_min_size(egui::pos2(r.left() + paso * i as f32, r.top()), Vec2::new(paso, r.height()));
        let resp = ui.interact(caja, id.with(i), Sense::click());
        let sel = actual == Some(i);
        let col = if sel { sobre_elegido() } else if resp.hovered() { texto() } else { mezcla(tenue(), texto(), 0.5) };
        let g = p.layout_no_wrap(t.to_string(), FontId::proportional(tipo::CUERPO - 0.5), col);
        let escala = if g.size().x > paso - espacio::S { tipo::NOTA } else { tipo::CUERPO - 0.5 };
        p.with_clip_rect(caja.shrink(2.0)).text(caja.center(), Align2::CENTER_CENTER, *t, FontId::proportional(escala), col);
        if resp.has_focus() {
            p.rect_stroke(caja.shrink(2.0), CornerRadius::same(radio::interno(RADIO, 2)), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Inside);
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
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), alto::FILA - 2.0), Sense::click());
    let h = anim(ui, resp.id, resp.hovered(), movimiento::RAPIDO);
    let e = anim(ui, resp.id.with("elegido"), elegido, movimiento::NORMAL);
    let p = ui.painter();
    let fuerza = capa::ELEGIDO * e + capa::ENCIMA * h * (1.0 - e);
    if fuerza > 0.0 {
        p.rect_filled(r, CornerRadius::same(RADIO), texto().gamma_multiply(fuerza));
    }
    // Marca de lo elegido: una pastilla de acento que crece desde el centro del borde izquierdo.
    if e > 0.0 {
        let alto_marca = 16.0 * movimiento::salida(e);
        p.rect_filled(Rect::from_center_size(egui::pos2(r.left() + 1.5, r.center().y), Vec2::new(3.0, alto_marca)), CornerRadius::same(2), acento());
    }
    centrado(p, egui::pos2(r.left() + 20.0, r.center().y), glifo(clave), fuente_icono(17.0), if elegido { acento() } else { mezcla(tenue(), texto(), 0.3 * h) });
    let der = if cuenta.is_some() { 38.0 } else { 8.0 };
    let zona = Rect::from_min_max(egui::pos2(r.left() + 38.0, r.top()), egui::pos2(r.right() - der, r.bottom()));
    p.with_clip_rect(zona).text(egui::pos2(zona.left(), r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(tipo::CUERPO - 0.5), if elegido { texto() } else { mezcla(tenue(), texto(), 0.5 + 0.5 * h) });
    if resp.has_focus() {
        p.rect_stroke(r, CornerRadius::same(RADIO), Stroke::new(foco::GROSOR, acento()), egui::StrokeKind::Inside);
    }
    if let Some(n) = cuenta.filter(|n| *n > 0) {
        // Contador en una capsula discreta, alineada a la derecha.
        let g = p.layout_no_wrap(n.to_string(), FontId::proportional(tipo::NOTA), if elegido { texto() } else { tenue() });
        let caja = Rect::from_center_size(egui::pos2(r.right() - espacio::S - (g.size().x + 12.0) / 2.0, r.center().y), Vec2::new(g.size().x + 12.0, 18.0));
        p.rect_filled(caja, CornerRadius::same(9), texto().gamma_multiply(if elegido { 0.12 } else { 0.07 }));
        p.galley(caja.center() - g.size() / 2.0, g, tenue());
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

//! Los dibujos que la fuente de iconos de Vantel no trae (sobre, clip, responder…), hechos con trazos
//! del mismo grosor, y los botones de `kit` que los usan. Las demas claves siguen saliendo de la fuente.

use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::kit;

/// Trazos en un cuadro de 24 x 24.
fn trazos(clave: &str) -> &'static [&'static [(f32, f32)]] {
    match clave {
        "bandeja" => &[&[(4.0, 13.5), (6.0, 5.0), (18.0, 5.0), (20.0, 13.5), (20.0, 19.0), (4.0, 19.0), (4.0, 13.5), (8.5, 13.5), (10.0, 16.0), (14.0, 16.0), (15.5, 13.5), (20.0, 13.5)]],
        "sobre" => &[&[(3.5, 5.5), (20.5, 5.5), (20.5, 18.5), (3.5, 18.5), (3.5, 5.5), (12.0, 13.0), (20.5, 5.5)]],
        "enviar" => &[&[(20.5, 3.5), (3.5, 9.5), (10.5, 13.5), (14.5, 20.5), (20.5, 3.5), (10.5, 13.5)]],
        "archivar" => &[&[(3.5, 5.0), (20.5, 5.0), (20.5, 9.0), (3.5, 9.0), (3.5, 5.0)], &[(5.0, 9.0), (5.0, 19.0), (19.0, 19.0), (19.0, 9.0)], &[(10.0, 13.0), (14.0, 13.0)]],
        "chat" => &[&[(4.0, 5.0), (20.0, 5.0), (20.0, 17.0), (11.0, 17.0), (7.0, 20.5), (7.0, 17.0), (4.0, 17.0), (4.0, 5.0)]],
        "clip" => &[&[(18.5, 11.0), (11.5, 18.2), (9.5, 19.3), (7.0, 19.0), (5.2, 17.2), (5.0, 14.8), (6.0, 12.9), (14.0, 4.9), (15.8, 4.2), (17.6, 5.0), (18.4, 6.8), (17.6, 8.6), (10.5, 15.7), (9.4, 15.8), (8.7, 14.8), (9.2, 13.9), (14.6, 8.4)]],
        "responder" => &[&[(9.0, 5.0), (4.0, 10.0), (9.0, 15.0)], &[(4.0, 10.0), (14.5, 10.0), (18.5, 11.8), (20.0, 15.5), (20.0, 19.0)]],
        "responder_todos" => &[&[(7.5, 5.0), (2.5, 10.0), (7.5, 15.0)], &[(12.5, 5.0), (7.5, 10.0), (12.5, 15.0)], &[(7.5, 10.0), (16.0, 10.0), (20.0, 11.8), (21.5, 15.5), (21.5, 19.0)]],
        "reenviar" => &[&[(15.0, 5.0), (20.0, 10.0), (15.0, 15.0)], &[(20.0, 10.0), (9.5, 10.0), (5.5, 11.8), (4.0, 15.5), (4.0, 19.0)]],
        "fijar" => &[&[(8.5, 4.0), (15.5, 4.0)], &[(10.0, 4.0), (10.0, 10.0), (7.0, 13.5), (17.0, 13.5), (14.0, 10.0), (14.0, 4.0)], &[(12.0, 13.5), (12.0, 20.5)]],
        "alerta" => &[&[(12.0, 4.0), (21.0, 19.5), (3.0, 19.5), (12.0, 4.0)], &[(12.0, 10.0), (12.0, 14.0)], &[(12.0, 16.6), (12.0, 17.0)]],
        "etiqueta" => &[&[(4.0, 4.5), (12.0, 4.5), (20.0, 12.5), (12.5, 20.0), (4.0, 11.8), (4.0, 4.5)], &[(8.0, 8.2), (8.3, 8.5)]],
        "persona" => &[&[(12.0, 4.0), (14.8, 5.2), (16.0, 8.0), (14.8, 10.8), (12.0, 12.0), (9.2, 10.8), (8.0, 8.0), (9.2, 5.2), (12.0, 4.0)], &[(4.5, 20.0), (6.0, 16.6), (9.0, 15.0), (15.0, 15.0), (18.0, 16.6), (19.5, 20.0)]],
        "lapiz" => &[&[(4.0, 20.0), (5.0, 15.5), (16.5, 4.0), (20.0, 7.5), (8.5, 19.0), (4.0, 20.0)], &[(14.0, 6.5), (17.5, 10.0)]],
        "lupa" => &[&[(10.5, 4.0), (15.0, 5.8), (17.0, 10.5), (15.0, 15.2), (10.5, 17.0), (6.0, 15.2), (4.0, 10.5), (6.0, 5.8), (10.5, 4.0)], &[(15.3, 15.3), (20.0, 20.0)]],
        "embudo" => &[&[(4.0, 7.0), (20.0, 7.0)], &[(7.0, 12.0), (17.0, 12.0)], &[(10.0, 17.0), (14.0, 17.0)]],
        "panel" => &[&[(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)], &[(9.5, 5.0), (9.5, 19.0)]],
        "vista_dividida" => &[&[(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)], &[(11.0, 5.0), (11.0, 19.0)], &[(6.5, 9.0), (8.5, 9.0)], &[(6.5, 12.0), (8.5, 12.0)]],
        "vista_lista" => &[&[(4.0, 6.0), (20.0, 6.0)], &[(4.0, 12.0), (20.0, 12.0)], &[(4.0, 18.0), (20.0, 18.0)]],
        "vista_lectura" => &[&[(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)], &[(7.5, 9.5), (16.5, 9.5)], &[(7.5, 13.5), (13.0, 13.5)]],
        "impresora" => &[&[(7.0, 9.0), (7.0, 4.0), (17.0, 4.0), (17.0, 9.0)], &[(7.0, 16.0), (4.0, 16.0), (4.0, 9.0), (20.0, 9.0), (20.0, 16.0), (17.0, 16.0)], &[(7.0, 13.5), (17.0, 13.5), (17.0, 20.0), (7.0, 20.0), (7.0, 13.5)]],
        "pendiente" => &[&[(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0), (4.0, 5.0)], &[(8.0, 12.0), (11.0, 15.0), (16.0, 9.0)]],
        "quitar" => &[&[(6.0, 6.0), (18.0, 18.0)], &[(18.0, 6.0), (6.0, 18.0)]],
        "menos" => &[&[(6.0, 12.0), (18.0, 12.0)]],
        "sumar" => &[&[(12.0, 5.0), (12.0, 19.0)], &[(5.0, 12.0), (19.0, 12.0)]],
        "negrita" => &[&[(8.0, 5.0), (13.5, 5.0), (15.5, 6.3), (15.8, 8.5), (14.8, 10.6), (13.0, 11.5), (8.0, 11.5), (8.0, 5.0), (8.0, 19.0), (14.2, 19.0), (16.6, 17.3), (17.0, 15.0), (15.8, 12.6), (13.0, 11.5)]],
        "cursiva" => &[&[(10.0, 5.0), (17.0, 5.0)], &[(7.0, 19.0), (14.0, 19.0)], &[(13.5, 5.0), (10.5, 19.0)]],
        "subrayado" => &[&[(7.0, 4.5), (7.0, 11.0), (8.5, 14.3), (12.0, 15.5), (15.5, 14.3), (17.0, 11.0), (17.0, 4.5)], &[(6.0, 19.5), (18.0, 19.5)]],
        "tachado" => &[&[(16.5, 7.0), (14.5, 5.0), (10.0, 5.0), (7.5, 7.0), (8.0, 9.8), (12.0, 12.0)], &[(4.5, 12.0), (19.5, 12.0)], &[(12.0, 12.0), (16.0, 14.2), (16.5, 17.0), (14.0, 19.0), (9.5, 19.0), (7.5, 17.0)]],
        "letra" => &[&[(3.5, 19.0), (8.5, 6.0), (13.5, 19.0)], &[(5.3, 14.5), (11.7, 14.5)], &[(15.0, 19.0), (17.8, 12.0), (20.6, 19.0)], &[(16.0, 16.8), (19.6, 16.8)]],
        "color" => &[&[(7.0, 15.0), (12.0, 4.5), (17.0, 15.0)], &[(8.8, 11.5), (15.2, 11.5)], &[(5.0, 19.5), (19.0, 19.5)], &[(5.0, 18.7), (19.0, 18.7)]],
        "lista" => &[&[(9.0, 6.5), (20.0, 6.5)], &[(9.0, 12.0), (20.0, 12.0)], &[(9.0, 17.5), (20.0, 17.5)], &[(4.6, 6.5), (5.2, 6.5)], &[(4.6, 12.0), (5.2, 12.0)], &[(4.6, 17.5), (5.2, 17.5)]],
        "lista_num" => &[&[(10.0, 6.5), (20.0, 6.5)], &[(10.0, 12.0), (20.0, 12.0)], &[(10.0, 17.5), (20.0, 17.5)], &[(4.2, 5.5), (5.6, 4.5), (5.6, 9.0)], &[(4.0, 14.5), (6.6, 14.5), (4.0, 19.0), (6.8, 19.0)]],
        "izquierda" => &[&[(4.0, 6.0), (20.0, 6.0)], &[(4.0, 10.0), (14.0, 10.0)], &[(4.0, 14.0), (20.0, 14.0)], &[(4.0, 18.0), (12.0, 18.0)]],
        "centro" => &[&[(4.0, 6.0), (20.0, 6.0)], &[(7.0, 10.0), (17.0, 10.0)], &[(4.0, 14.0), (20.0, 14.0)], &[(8.0, 18.0), (16.0, 18.0)]],
        "derecha" => &[&[(4.0, 6.0), (20.0, 6.0)], &[(10.0, 10.0), (20.0, 10.0)], &[(4.0, 14.0), (20.0, 14.0)], &[(12.0, 18.0), (20.0, 18.0)]],
        "enlace" => &[&[(10.0, 14.0), (14.5, 9.5)], &[(11.0, 7.5), (14.0, 4.8), (17.2, 4.8), (19.2, 6.8), (19.2, 10.0), (16.5, 13.0)], &[(13.0, 16.5), (10.0, 19.2), (6.8, 19.2), (4.8, 17.2), (4.8, 14.0), (7.5, 11.0)]],
        "goma" => &[&[(8.5, 19.5), (4.0, 15.0), (13.5, 5.0), (20.0, 11.5), (12.0, 19.5), (8.5, 19.5), (20.0, 19.5)], &[(9.0, 9.8), (15.3, 16.2)]],
        _ => &[],
    }
}

/// Cada carpeta con su color, como en la referencia; mas oscuro en los temas claros para que se vea.
pub fn tinte(clave: &str) -> Color32 {
    // En la gama del tema: la bandeja siempre azul y la estrella siempre ambar, pero los de cada tema.
    kit::tono(match clave {
        "bandeja" | "sobre" => 0,
        "estrella" | "alerta" => 3,
        "alarma" | "reloj" | "enviar" => 5,
        "calendario" | "archivar" => 4,
        "basura" => 6,
        "nota" | "fijar" => 1,
        "pendiente" => 2,
        _ => return kit::mezcla(kit::tenue(), kit::texto(), 0.2),
    })
}

/// Los ocho tonos de cuentas, etiquetas e iniciales.
pub fn tono8(i: u8) -> Color32 {
    // El orden guardado en las etiquetas: azul, rosa, verde, ambar, violeta, turquesa, rojo y gris.
    kit::tono(i as usize)
}

/// Las iniciales de alguien en un circulo de color. El tono sale de su direccion: siempre el mismo.
pub fn avatar(p: &egui::Painter, c: Pos2, radio: f32, nombre: &str, dir: &str) {
    let t = dir.to_lowercase().bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    avatar_color(p, c, radio, nombre, dir, tono8((t % 8) as u8));
}
pub fn avatar_color(p: &egui::Painter, c: Pos2, radio: f32, nombre: &str, dir: &str, tono: Color32) {
    let n = if nombre.trim().is_empty() { dir } else { nombre };
    let mut i = n.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next());
    let ini: String = [i.next(), i.next().filter(|_| n != dir)].into_iter().flatten().flat_map(char::to_uppercase).collect();
    // Un velo del tono y las iniciales en ese tono: distingue a cada uno sin manchas fuertes en la lista.
    p.circle_filled(c, radio, kit::mezcla(kit::tarjeta(), tono, 0.24));
    p.text(c, Align2::CENTER_CENTER, if ini.is_empty() { "?" } else { &ini }, FontId::proportional(radio * 0.82), kit::mezcla(tono, kit::texto(), 0.45));
}

/// Una ficha chica con su color: etiquetas y adjuntos.
pub fn ficha(p: &egui::Painter, izq: Pos2, t: &str, color: Color32, max: f32) -> f32 {
    let letra = kit::mezcla(color, kit::texto(), 0.55);
    let g = p.layout_no_wrap(t.to_string(), FontId::proportional(11.5), letra);
    let w = (g.size().x + 14.0).min(max);
    let r = Rect::from_min_size(Pos2::new(izq.x, izq.y - 9.0), Vec2::new(w, 18.0));
    p.rect_filled(r, kit::rchico(6), kit::mezcla(kit::hoja(), color, 0.2));
    p.with_clip_rect(r.shrink2(Vec2::new(5.0, 0.0)).intersect(p.clip_rect())).galley(Pos2::new(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, letra);
    w
}

pub fn pintar(p: &egui::Painter, c: Pos2, clave: &str, tam: f32, color: Color32) {
    if clave == "puntos" {
        for x in [-0.32, 0.0, 0.32] {
            p.circle_filled(c + Vec2::new(x * tam, 0.0), tam * 0.085, color);
        }
        return;
    }
    // Los que estan en todos los estilos siguen al elegido; el resto se traza con su grosor.
    let ch = match clave {
        "sobre" => '\u{E715}',
        "lupa" => '\u{E721}',
        "lapiz" => '\u{E70F}',
        "fijar" => '\u{E718}',
        "etiqueta" => '\u{E8EC}',
        "vista_lista" => '\u{E8FD}',
        "vista_dividida" => '\u{E89F}',
        "archivar" => '\u{E7B8}',
        _ => '\0',
    };
    if ch != '\0' {
        return kit::pintar_simbolo(p, c, ch, tam, color);
    }
    let t = trazos(clave);
    if t.is_empty() {
        return kit::pintar_icono(p, c, clave, tam, color);
    }
    let s = Stroke::new((tam / 13.0).max(1.1) * crate::iconos::grosor(), color);
    for l in t {
        p.add(Shape::line(l.iter().map(|(x, y)| c + Vec2::new(x - 12.0, y - 12.0) * (tam / 24.0)).collect(), s));
    }
}

pub fn ver(ui: &mut Ui, clave: &str, tam: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(tam + 2.0), Sense::hover());
    pintar(ui.painter(), r.center(), clave, tam, color);
}

/// Como `kit::boton_icono`, con estos dibujos.
pub fn boton(ui: &mut Ui, clave: &str, ayuda: &str, elegido: bool) -> Response {
    boton_de(ui, clave, ayuda, elegido.then(kit::acento), kit::ALTO, 18.0)
}
/// Encendido se pinta de ese color (la estrella, amarilla).
pub fn boton_color(ui: &mut Ui, clave: &str, ayuda: &str, color: Option<Color32>) -> Response {
    boton_de(ui, clave, ayuda, color, kit::ALTO, 18.0)
}
pub fn boton_chico(ui: &mut Ui, clave: &str, ayuda: &str) -> Response {
    boton_de(ui, clave, ayuda, None, 26.0, 14.0)
}
fn boton_de(ui: &mut Ui, clave: &str, ayuda: &str, color: Option<Color32>, lado: f32, tam: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(lado), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() && ui.is_enabled(), 0.1);
    if t > 0.0 {
        ui.painter().rect_filled(r, kit::rc(), kit::texto().gamma_multiply(0.10 * t));
    }
    let col = if !ui.is_enabled() { kit::tenue().gamma_multiply(0.5) } else { color.unwrap_or_else(|| kit::mezcla(kit::tenue(), kit::texto(), 0.4 + 0.6 * t)) };
    pintar(ui.painter(), r.center(), clave, tam, col);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, kit::rc(), Stroke::new(1.5, kit::acento()), egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, color.is_some(), ayuda));
    resp.on_hover_text(ayuda)
}

/// Un boton con dibujo y texto.
pub fn boton_texto(ui: &mut Ui, clave: &str, t: &str) -> Response {
    let g = ui.painter().layout_no_wrap(t.to_string(), FontId::proportional(13.5), kit::texto());
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 46.0, 32.0), Sense::click());
    let p = ui.painter();
    p.rect(r, kit::rc(), kit::mezcla(kit::tarjeta(), kit::texto(), if resp.hovered() { 0.10 } else { 0.03 }), if resp.has_focus() { Stroke::new(1.5, kit::acento()) } else { kit::pelo(kit::tarjeta()) }, egui::StrokeKind::Inside);
    pintar(p, Pos2::new(r.left() + 18.0, r.center().y), clave, 16.0, kit::tenue());
    p.galley(Pos2::new(r.left() + 33.0, r.center().y - g.size().y / 2.0), g, kit::texto());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
    resp
}

/// Un enlace chico, con el color que tienen los enlaces en Vantel.
pub fn liga(ui: &mut Ui, t: &str) -> bool {
    ui.link(egui::RichText::new(t).size(12.0).color(kit::tinta_acento())).clicked()
}

/// Las del riel de la izquierda.
pub fn pestana(ui: &mut Ui, clave: &str, ayuda: &str, elegida: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
    let (col, _) = kit::resaltar(ui.painter(), r, elegida as u8 as f32, resp.hovered() as u8 as f32);
    pintar(ui.painter(), r.center(), clave, 20.0, col);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, kit::rc(), Stroke::new(1.5, kit::acento()), egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegida, ayuda));
    resp.on_hover_text(ayuda)
}

/// Como `kit::entrada`, con estos dibujos y una sangria para las carpetas de una cuenta.
pub fn entrada(ui: &mut Ui, clave: &str, t: &str, cuenta: Option<usize>, elegido: bool, sangria: f32) -> Response {
    entrada_color(ui, clave, t, cuenta, elegido, sangria, Some(tinte(clave)))
}
pub fn entrada_color(ui: &mut Ui, clave: &str, t: &str, cuenta: Option<usize>, elegido: bool, sangria: f32, tono: Option<Color32>) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), if sangria > 0.0 { 29.0 } else { 34.0 }), Sense::click());
    let p = ui.painter();
    let (ci, ct) = kit::resaltar(p, r, elegido as u8 as f32, resp.hovered() as u8 as f32);
    // Sobre un bloque lleno el color propio no se leeria.
    let lleno = elegido && crate::caracter::actual().seleccion == crate::caracter::Seleccion::Solida;
    let tono = tono.filter(|_| !lleno).unwrap_or(ci);
    let x = r.left() + sangria;
    pintar(p, egui::pos2(x + 20.0, r.center().y), clave, 17.0, tono);
    let der = if cuenta.is_some_and(|n| n > 0) { 38.0 } else { 8.0 };
    let zona = Rect::from_min_max(egui::pos2(x + 38.0, r.top()), egui::pos2(r.right() - der, r.bottom()));
    p.with_clip_rect(zona).text(egui::pos2(zona.left(), r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), ct);
    if let Some(n) = cuenta.filter(|n| *n > 0) {
        let g = p.layout_no_wrap(if n > 999 { "999+".into() } else { n.to_string() }, FontId::proportional(11.5), ct);
        let z = Rect::from_min_max(Pos2::new(r.right() - 18.0 - g.size().x, r.center().y - 9.0), Pos2::new(r.right() - 6.0, r.center().y + 9.0));
        p.rect_filled(z, kit::rchico(7), ct.gamma_multiply(if elegido { 0.18 } else { 0.10 }));
        p.galley(z.center() - g.size() / 2.0, g, ct);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r, kit::rc(), Stroke::new(1.5, kit::acento()), egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, elegido, t));
    resp
}

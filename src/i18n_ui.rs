//! Selector de idioma con bandera para Configurar (1.0.0). Las banderas se dibujan con formas
//! simples (el emoji de bandera no se ve en Windows).

use crate::i18n::{self, IDIOMAS};
use eframe::egui;
use egui::{Color32, CornerRadius, Shape, Stroke, Vec2};

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Dibuja la bandera del idioma `cod` en un rectangulo de 24x16.
pub fn bandera(ui: &mut egui::Ui, cod: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 16.0), egui::Sense::hover());
    let p = ui.painter();
    let z = CornerRadius::ZERO;
    let (x0, y0, w, h) = (r.min.x, r.min.y, r.width(), r.height());
    let franja_h = |p: &egui::Painter, cols: [Color32; 3]| {
        for (i, c) in cols.iter().enumerate() {
            let a = egui::Rect::from_min_size(egui::pos2(x0, y0 + h * i as f32 / 3.0), Vec2::new(w, h / 3.0 + 0.5));
            p.rect_filled(a, z, *c);
        }
    };
    match cod {
        "es" => {
            p.rect_filled(r, z, rgb(170, 21, 27));
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, y0 + h * 0.25), Vec2::new(w, h * 0.5)), z, rgb(241, 191, 0));
        }
        "en" => {
            for i in 0..7 {
                let c = if i % 2 == 0 { rgb(178, 34, 52) } else { Color32::WHITE };
                p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, y0 + h * i as f32 / 7.0), Vec2::new(w, h / 7.0 + 0.5)), z, c);
            }
            p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, y0), Vec2::new(w * 0.42, h * 4.0 / 7.0)), z, rgb(60, 59, 110));
        }
        "pt" => {
            p.rect_filled(r, z, rgb(0, 155, 58));
            let c = r.center();
            p.add(Shape::convex_polygon(
                vec![egui::pos2(c.x, y0 + 1.5), egui::pos2(x0 + w - 2.0, c.y), egui::pos2(c.x, y0 + h - 1.5), egui::pos2(x0 + 2.0, c.y)],
                rgb(254, 223, 0),
                Stroke::NONE,
            ));
            p.circle_filled(c, h * 0.2, rgb(0, 39, 118));
        }
        "zh" => {
            p.rect_filled(r, z, rgb(222, 41, 16));
            p.circle_filled(egui::pos2(x0 + w * 0.2, y0 + h * 0.27), h * 0.17, rgb(255, 222, 0));
        }
        "ru" => franja_h(p, [Color32::WHITE, rgb(0, 57, 166), rgb(213, 43, 30)]),
        "de" => franja_h(p, [Color32::BLACK, rgb(221, 0, 0), rgb(255, 206, 0)]),
        "fr" => {
            for (i, c) in [rgb(0, 85, 164), Color32::WHITE, rgb(239, 65, 53)].iter().enumerate() {
                p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0 + w * i as f32 / 3.0, y0), Vec2::new(w / 3.0 + 0.5, h)), z, *c);
            }
        }
        _ => {
            p.rect_filled(r, z, Color32::WHITE);
            p.circle_filled(r.center(), h * 0.3, rgb(188, 0, 45));
        }
    }
    p.rect_stroke(r, z, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Outside);
}

/// Lista desplegable de idiomas. Devuelve true si el usuario eligio otro.
/// `valor` guarda el codigo ("" = el de Windows, se muestra el detectado).
pub fn selector(ui: &mut egui::Ui, valor: &mut String) -> bool {
    let mut cambio = false;
    let actual = if valor.is_empty() { i18n::detectar_windows().to_string() } else { valor.clone() };
    egui::ComboBox::from_id_salt("idioma_interfaz")
        .selected_text(i18n::nombre_nativo(&actual))
        .width(190.0)
        .show_ui(ui, |ui| {
            for (cod, nombre, _) in IDIOMAS.iter() {
                ui.horizontal(|ui| {
                    bandera(ui, cod);
                    if ui.selectable_label(actual == *cod, *nombre).clicked() && actual != *cod {
                        *valor = cod.to_string();
                        cambio = true;
                    }
                });
            }
        });
    cambio
}

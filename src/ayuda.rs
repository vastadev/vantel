//! Boton «Comandos y ayuda» de las ventanas egui (Tareas, Desinstalador, Uso del disco).

use eframe::egui;
use egui::RichText;

/// Boton «?» de la barra: devuelve true si se presiono (o F1).
pub fn boton(ui: &mut egui::Ui) -> bool {
    let f1 = ui.input(|i| i.key_pressed(egui::Key::F1));
    ui.button(RichText::new("?  ".to_string() + crate::i18n::tr("Comandos")).strong()).on_hover_text(crate::i18n::tr("Comandos, atajos y ayuda (F1)")).clicked() || f1
}

/// Ventana con los comandos: (nombre, atajo o como se usa).
pub fn ventana(ctx: &egui::Context, abierta: &mut bool, filas: &[(&'static str, &'static str)]) {
    egui::Window::new(crate::i18n::tr("Comandos y ayuda")).open(abierta).collapsible(false).resizable(false).default_width(460.0).anchor(egui::Align2::RIGHT_TOP, [-16.0, 56.0]).show(ctx, |ui| {
        egui::Grid::new("comandos_ayuda").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            for (a, b) in filas {
                ui.label(RichText::new(crate::i18n::tr(a)).strong());
                ui.add(egui::Label::new(crate::i18n::tr(b)).wrap());
                ui.end_row();
            }
        });
    });
}

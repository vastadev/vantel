//! La libreta de contactos: los que aparecen en los correos y los que agrega la persona. Es de este
//! equipo: nunca cambia la libreta del proveedor.

use eframe::egui;
use egui::{Align, CornerRadius, Layout, RichText, Sense, Ui, Vec2};

use super::extras::{leer_contactos, repetidos};
use super::modelo::*;
use super::{iconos, App};
use crate::i18n::{fmt, tr};
use crate::kit;

#[derive(Default)]
pub struct Libreta {
    v: Vec<Contacto>,
    version: Option<u64>,
    busca: String,
    /// Solo los que guardo la persona, y no todos los que escribieron alguna vez.
    propios: bool,
    abierto: Option<Contacto>,
    historial: Vec<(i64, String, i64, bool)>,
    repetidos: Option<Vec<Vec<Contacto>>>,
}

impl App {
    fn abrir_contacto(&mut self, c: Contacto) {
        self.contactos.historial = if c.correo.is_empty() { Vec::new() } else { self.motor.al().historial(&c.correo) };
        self.contactos.abierto = Some(c);
        self.contactos.repetidos = None;
    }

    pub(super) fn ver_contactos(&mut self, ui: &mut Ui) {
        if self.contactos.version != self.version {
            self.contactos.version = self.version;
            self.contactos.v = self.motor.al().contactos();
        }
        egui::CentralPanel::default().frame(kit::centro().inner_margin(egui::Margin::ZERO)).show(ui, |ui| {
            let marco = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 12));
            egui::Panel::left("contactos").default_size(360.0).size_range(260.0..=520.0).resizable(true).frame(marco).show(ui, |ui| self.lista_contactos(ui));
            egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 14))).show(ui, |ui| self.detalle_contactos(ui));
        });
    }

    fn detalle_contactos(&mut self, ui: &mut Ui) {
        {
            if self.contactos.repetidos.is_some() {
                self.ver_repetidos(ui);
            } else if self.contactos.abierto.is_some() {
                self.ficha_contacto(ui);
            } else {
                ui.add_space(ui.available_height() * 0.36);
                ui.vertical_centered(|ui| {
                    iconos::ver(ui, "persona", 40.0, kit::mezcla(kit::fondo(), kit::texto(), 0.3));
                    ui.label(RichText::new(tr("Elige un contacto")).size(15.0).color(kit::tenue()));
                    kit::chico(ui, tr("Se guardan solo en este equipo. La libreta de tu proveedor no cambia."));
                });
            }
        }
    }

    fn lista_contactos(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(kit::ALTO);
            ui.label(RichText::new(tr("Contactos")).size(18.0).strong().color(kit::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let b = iconos::boton(ui, "puntos", tr("Más acciones"), false);
                egui::Popup::menu(&b).show(|ui| {
                    if ui.button(tr("Importar (vCard o CSV)…")).clicked() {
                        self.importar_contactos();
                        ui.close();
                    }
                    if ui.button(tr("Buscar repetidos")).clicked() {
                        self.contactos.repetidos = Some(repetidos(&self.contactos.v));
                        ui.close();
                    }
                    crate::kit::marca(ui, &mut self.contactos.propios, tr("Solo los que guardé yo"));
                });
                if iconos::boton(ui, "sumar", tr("Contacto nuevo"), false).clicked() {
                    self.abrir_contacto(Contacto::default());
                }
            });
        });
        kit::buscar(ui, &mut self.contactos.busca, tr("Buscar contacto"), ui.available_width() - 20.0);
        ui.add_space(6.0);
        let q = self.contactos.busca.trim().to_lowercase();
        let v: Vec<Contacto> = self.contactos.v.iter().filter(|c| (!self.contactos.propios || c.propio || c.favorito) && (q.is_empty() || [&c.nombre, &c.correo, &c.empresa].iter().any(|t| t.to_lowercase().contains(&q)))).cloned().collect();
        if v.is_empty() {
            return kit::chico(ui, tr("Sin resultados"));
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut abrir = None;
        egui::ScrollArea::vertical().id_salt("lista_contactos").auto_shrink([false, false]).show_rows(ui, 48.0, v.len(), |ui, r| {
            for c in &v[r] {
                let (z, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::click());
                let sel = self.contactos.abierto.as_ref().is_some_and(|a| a.id == c.id);
                let p = ui.painter().with_clip_rect(z.intersect(ui.clip_rect()));
                let (_, tinta) = kit::resaltar(&p, z, sel as u8 as f32, resp.hovered() as u8 as f32);
                let (tinta, tinta2) = if sel { (tinta, kit::mezcla(tinta, kit::hoja(), 0.25)) } else { (kit::texto(), kit::tenue()) };
                iconos::avatar(&p, egui::pos2(z.left() + 26.0, z.center().y), 15.0, &c.nombre, &c.correo);
                let uno = if c.nombre.is_empty() { &c.correo } else { &c.nombre };
                p.text(egui::pos2(z.left() + 52.0, z.top() + 16.0), egui::Align2::LEFT_CENTER, uno, egui::FontId::proportional(14.0), tinta);
                p.text(egui::pos2(z.left() + 52.0, z.top() + 33.0), egui::Align2::LEFT_CENTER, &c.correo, egui::FontId::proportional(12.0), tinta2);
                if c.favorito {
                    iconos::pintar(&p, egui::pos2(z.right() - 16.0, z.center().y), "estrella", 14.0, iconos::tinte("estrella"));
                }
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sel, uno));
                if resp.clicked() {
                    abrir = Some(c.clone());
                }
            }
        });
        if let Some(c) = abrir {
            self.abrir_contacto(c);
        }
    }

    fn ficha_contacto(&mut self, ui: &mut Ui) {
        let Some(mut c) = self.contactos.abierto.take() else { return };
        let mut seguir = true;
        let mut escribir = false;
        ui.horizontal(|ui| {
            let (z, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
            iconos::avatar(ui.painter(), z.center(), 25.0, &c.nombre, &c.correo);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new(if c.id == 0 { tr("Contacto nuevo") } else if c.nombre.is_empty() { &c.correo } else { &c.nombre }).size(20.0).strong().color(kit::texto()));
                if c.ultimo > 0 {
                    kit::chico(ui, fmt("Último correo: {}", &[&cuando(c.ultimo)]));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if c.id != 0 {
                    if iconos::boton(ui, "basura", tr("Quitar de la lista"), false).clicked() {
                        self.motor.al().quitar_contacto(c.id);
                        seguir = false;
                    }
                    if kit::secundario(ui, tr("Escribirle"), true) {
                        escribir = true;
                    }
                }
                if iconos::boton_color(ui, "estrella", tr("Favorito"), c.favorito.then(|| iconos::tinte("estrella"))).clicked() {
                    c.favorito = !c.favorito;
                    if c.id != 0 {
                        let _ = self.motor.al().guardar_contacto(&c);
                        self.motor.cambio();
                    }
                }
            });
        });
        ui.add_space(10.0);
        egui::ScrollArea::vertical().id_salt(("ficha", c.id)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(560.0);
            for (n, v) in [(tr("Nombre"), &mut c.nombre), (tr("Correo"), &mut c.correo), (tr("Empresa"), &mut c.empresa), (tr("Teléfono"), &mut c.telefono)] {
                kit::rotulo(ui, n);
                ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
            }
            kit::rotulo(ui, tr("Notas"));
            ui.add(egui::TextEdit::multiline(&mut c.notas).desired_width(f32::INFINITY).desired_rows(3).margin(egui::Margin::symmetric(10, 7)));
            ui.add_space(6.0);
            if kit::primario(ui, tr("Guardar"), !c.correo.trim().is_empty()) {
                let r = self.motor.al().guardar_contacto(&c);
                match r {
                    Ok(id) => {
                        c.id = id;
                        self.avisar(tr("Contacto guardado."), false);
                    }
                    Err(e) => self.avisar(e, true),
                }
                self.motor.cambio();
            }
            if !self.contactos.historial.is_empty() {
                ui.add_space(14.0);
                ui.label(RichText::new(tr("Historial")).size(16.0).strong().color(kit::texto()));
                let mut abrir = None;
                for (id, asunto, fecha, mio) in &self.contactos.historial {
                    let (z, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
                    let p = ui.painter().with_clip_rect(z.intersect(ui.clip_rect()));
                    if r.hovered() {
                        p.rect_filled(z, CornerRadius::same(7), kit::texto().gamma_multiply(0.05));
                    }
                    iconos::pintar(&p, egui::pos2(z.left() + 12.0, z.center().y), if *mio { "enviar" } else { "bandeja" }, 14.0, kit::tenue());
                    let g = p.text(egui::pos2(z.right() - 8.0, z.center().y), egui::Align2::RIGHT_CENTER, cuando(*fecha), egui::FontId::proportional(11.5), kit::tenue());
                    p.with_clip_rect(egui::Rect::from_min_max(z.min, egui::pos2(g.left() - 8.0, z.bottom())).intersect(p.clip_rect())).text(egui::pos2(z.left() + 28.0, z.center().y), egui::Align2::LEFT_CENTER, if asunto.is_empty() { tr("(sin asunto)") } else { asunto }, egui::FontId::proportional(13.0), kit::texto());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, asunto));
                    if r.clicked() {
                        abrir = Some(*id);
                    }
                }
                if let Some(id) = abrir {
                    self.ir(super::Vista::Correo(super::Filtro::Tipo(Tipo::Entrada)));
                    self.abrir_mensaje(id);
                }
            }
        });
        if escribir {
            self.escribir(Borrador { para: if c.nombre.is_empty() { c.correo.clone() } else { format!("{} <{}>", c.nombre.replace([',', ';', '<', '>', '"'], " "), c.correo) }, ..Default::default() });
        }
        if seguir {
            self.contactos.abierto = Some(c);
        } else {
            self.motor.cambio();
        }
    }

    fn ver_repetidos(&mut self, ui: &mut Ui) {
        let Some(mut g) = self.contactos.repetidos.take() else { return };
        let mut cerrar = false;
        ui.horizontal(|ui| {
            kit::titulo(ui, tr("Contactos repetidos"), "");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| cerrar = kit::secundario(ui, tr("Listo"), true));
        });
        kit::chico(ui, if g.is_empty() { tr("No hay contactos repetidos.") } else { tr("Parecen la misma persona. Al unirlos queda el primero, con los datos de los demás en sus notas.") });
        let mut unir = None;
        egui::ScrollArea::vertical().id_salt("repetidos").auto_shrink([false, false]).show(ui, |ui| {
            for (i, v) in g.iter().enumerate() {
                kit::caja(ui, |ui| {
                    for c in v {
                        ui.label(RichText::new(format!("{} · {}", if c.nombre.is_empty() { "—" } else { &c.nombre }, c.correo)).color(kit::texto()));
                    }
                    if kit::secundario(ui, tr("Unir"), true) {
                        unir = Some(i);
                    }
                });
            }
        });
        if let Some(v) = unir.map(|i| g.remove(i)) {
            let r = self.motor.al().unir_contactos(&v);
            if let Err(e) = r {
                self.avisar(e, true);
            }
            self.motor.cambio();
        }
        if !cerrar {
            self.contactos.repetidos = Some(g);
        }
    }

    fn importar_contactos(&mut self) {
        let mut n = 0;
        let archivos = super::lector::elegir_archivos();
        if archivos.is_empty() {
            return;
        }
        for a in archivos {
            let Ok(b) = std::fs::read(&a) else { continue };
            for c in leer_contactos(&String::from_utf8_lossy(&b)) {
                n += self.motor.al().guardar_contacto(&c).is_ok() as usize;
            }
        }
        self.avisar(if n > 0 { fmt("Se importaron {} contactos.", &[&n]) } else { tr("Ese archivo no trae contactos con correo.").into() }, n == 0);
        self.motor.cambio();
    }
}

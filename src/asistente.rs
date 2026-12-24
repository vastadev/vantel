//! La primera vez que se abre Vantel: cinco pasos cortos para dejarlo a gusto. Todo se puede saltar y
//! se repite desde Ajustes > Inicio. Lo que explica cada app con detalle es el recorrido (`recorrido`).
//!
//! Cada cambio se guarda y se ve al momento, sobre la barra y el dock de verdad.

use eframe::egui;
use egui::{vec2, Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke, TextureHandle};
use std::collections::HashMap;

use crate::config::Config;
use crate::i18n::{fmt, tr};
use crate::kit;
use crate::modulos::{self, Clase, Estado, Modulo};

/// Los temas del primer vistazo; el resto queda en Ajustes.
const TEMAS: [&str; 8] = ["premium_oscuro", "midnight", "nord_oscuro", "catppuccin_oscuro", "dracula_oscuro", "solarized_oscuro", "fluent_oscuro", "graphite"];
const PASOS: [&str; 5] = ["Bienvenida", "Apariencia", "Aplicaciones", "Escritorio", "Listo"];

struct App {
    paso: usize,
    cfg: Config,
    iconos: HashMap<&'static str, TextureHandle>,
    /// En las pruebas no se guarda ni se toca Windows.
    de_verdad: bool,
}

pub fn abrir() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--asistente").spawn();
    }
}

pub fn ejecutar() {
    if !kit::unica("asistente", &[]) {
        return;
    }
    kit::abrir(tr("Te damos la bienvenida a Vantel"), crate::asociaciones::RGBA_VANTEL, [920.0, 660.0], [820.0, 600.0], |ctx| {
        kit::vigilar("asistente", ctx, Default::default());
        App::nueva(ctx, true)
    });
    // Recien al cerrar: marcar y desmarcar no crea ni borra nada mientras se elige.
    modulos::sincronizar(&crate::config::cargar());
}

impl App {
    fn nueva(ctx: &egui::Context, de_verdad: bool) -> Self {
        let carga = |n: &'static str, px: &[u8]| (n, ctx.load_texture(n, egui::ColorImage::from_rgba_unmultiplied([96, 96], px), egui::TextureOptions::LINEAR));
        let iconos = crate::asociaciones::APPS.iter().map(|a| carga(a.0, a.4)).chain([carga("vantel", crate::asociaciones::RGBA_VANTEL)]).collect();
        Self { paso: 0, cfg: crate::config::cargar(), iconos, de_verdad }
    }

    /// Cambia la configuracion sobre lo ultimo que haya en el disco: la barra tambien la escribe.
    fn cambiar(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut Config)) {
        if self.de_verdad {
            self.cfg = crate::config::cargar();
        }
        f(&mut self.cfg);
        crate::tema::fijar_seguir(self.cfg.barra.seguir_windows);
        crate::modulos::fijar(&self.cfg.modulos);
        if self.de_verdad {
            crate::config::guardar(&self.cfg);
        }
        crate::ajustes::estilo_con(ctx, &self.cfg.barra.estilo);
    }

    fn icono(&self, ui: &mut egui::Ui, m: &Modulo, lado: f32) {
        let (r, _) = ui.allocate_exact_size(vec2(lado, lado), Sense::hover());
        match m.clase {
            Clase::App(b, _) => {
                if let Some(t) = self.iconos.get(b) {
                    ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
            }
            Clase::Funcion => {
                ui.painter().rect_filled(r, crate::kit::rc(), kit::mezcla(kit::tarjeta(), kit::texto(), 0.08));
                kit::pintar_icono(ui.painter(), r.center(), m.icono, lado * 0.5, kit::texto());
            }
        }
    }

    /// Tarjeta que se marca entera, con el mouse o con el teclado.
    fn opcion(&self, ui: &mut egui::Ui, m: &Modulo, ancho: f32) -> bool {
        let si = modulos::estado(&self.cfg, m) == Estado::Activo;
        let nombre = tr(m.nombre);
        let r = egui::Frame::new()
            .fill(if si { kit::mezcla(kit::tarjeta(), kit::acento(), 0.08) } else { kit::tarjeta() })
            .stroke(Stroke::new(1.0, if si { kit::mezcla(kit::tarjeta(), kit::acento(), 0.55) } else { kit::borde() }))
            .corner_radius(crate::kit::rt())
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ancho - 24.0);
                ui.set_height(48.0);
                ui.horizontal(|ui| {
                    self.icono(ui, m, 36.0);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.set_width(ancho - 24.0 - 36.0 - 48.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(RichText::new(nombre).strong().color(kit::texto())).truncate().selectable(false));
                        ui.add(egui::Label::new(RichText::new(tr(m.desc)).size(11.5).color(kit::tenue())).wrap().selectable(false));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (c, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                        let p = ui.painter();
                        if si {
                            p.circle_filled(c.center(), 10.0, kit::acento());
                            let o = c.center();
                            p.line(vec![o + vec2(-4.0, 0.2), o + vec2(-1.1, 3.1), o + vec2(4.2, -3.0)], Stroke::new(1.9, kit::sobre_acento()));
                        } else {
                            p.circle_stroke(c.center(), 9.5, Stroke::new(1.5, kit::tenue()));
                        }
                    });
                });
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.has_focus() {
            ui.painter().rect_stroke(r.rect.expand(2.0), crate::kit::rt(), Stroke::new(2.0, kit::acento()), egui::StrokeKind::Outside);
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, si, nombre));
        r.clicked()
    }

    fn rejilla(&mut self, ui: &mut egui::Ui, v: &[&'static Modulo]) {
        let mut toca = None;
        let sep = 10.0;
        let w = ((ui.available_width() - sep) / 2.0).floor();
        for f in v.chunks(2) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = sep;
                for m in f {
                    if self.opcion(ui, m, w) {
                        toca = Some(*m);
                    }
                }
            });
        }
        if let Some(m) = toca {
            let ctx = ui.ctx().clone();
            self.cambiar(&ctx, |c| {
                let nuevo = match (modulos::estado(c, m), m.clase) {
                    (Estado::Activo, Clase::Funcion) => Estado::Desactivado,
                    (Estado::Activo, _) => Estado::NoInstalado,
                    _ => Estado::Activo,
                };
                modulos::cambiar(c, m, nuevo);
            });
        }
    }

    fn titulo(ui: &mut egui::Ui, t: &str, detalle: &str) {
        ui.label(RichText::new(t).size(crate::diseno::tipo::PORTADA).strong().color(kit::texto()));
        ui.add(egui::Label::new(RichText::new(detalle).size(14.5).color(kit::tenue())).wrap());
        ui.add_space(10.0);
    }

    fn bienvenida(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.10).max(8.0));
            if let Some(t) = self.iconos.get("vantel") {
                ui.add(egui::Image::new((t.id(), vec2(84.0, 84.0))));
            }
            ui.add_space(10.0);
            ui.label(RichText::new(tr("Tu escritorio, en un solo lugar")).size(30.0).strong().color(kit::texto()));
            ui.add(egui::Label::new(RichText::new(tr("Una barra, un dock y las apps que tú elijas, con el mismo diseño. Déjalo a tu gusto en un minuto.")).size(15.0).color(kit::tenue())).wrap());
            ui.add_space(22.0);
            let w = ui.available_width().min(560.0);
            for (ic, t, d) in [
                ("candado", tr("Todo queda en tu PC"), tr("Sin cuentas, sin telemetría y sin publicidad.")),
                ("rayo", tr("Liviano"), tr("Cada app corre solo mientras la usas.")),
                ("deslizadores", tr("Nada es definitivo"), tr("Lo que elijas aquí se cambia después en Ajustes.")),
            ] {
                ui.allocate_ui(vec2(w, 52.0), |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::same(11), kit::mezcla(kit::fondo(), kit::acento(), 0.14));
                        kit::pintar_icono(ui.painter(), r.center(), ic, 20.0, kit::tinta_acento());
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(RichText::new(t).strong().color(kit::texto()));
                            ui.label(RichText::new(d).size(12.5).color(kit::tenue()));
                        });
                    });
                });
            }
        });
    }

    fn apariencia(&mut self, ui: &mut egui::Ui) {
        Self::titulo(ui, tr("Elige cómo se ve"), tr("El tema vale para la barra, el dock y todas las apps. Hay más, y puedes crear el tuyo, en Ajustes."));
        let ctx = ui.ctx().clone();
        let actual = crate::tema::por_id(&self.cfg.barra.estilo);
        let mut modo = if self.cfg.barra.seguir_windows { 2 } else { !actual.claro as u8 };
        let antes = modo;
        kit::segmentos_de(ui, &mut modo, &[(0, tr("Claro")), (1, tr("Oscuro")), (2, tr("Automático"))], 360.0);
        if modo != antes {
            self.cambiar(&ctx, |c| {
                c.barra.seguir_windows = modo == 2;
                // Un tema de una sola version no puede cambiar: se parte del de Vantel.
                let t = crate::temas_propios::buscar(&c.barra.estilo).filter(|t| t.par.is_some());
                let t = t.or_else(|| crate::temas_propios::buscar("premium_oscuro"));
                if let Some(t) = t {
                    let quiero_claro = if modo == 2 { t.claro } else { modo == 0 };
                    c.barra.estilo = if t.claro == quiero_claro { t.id } else { t.par.unwrap_or(t.id) }.into();
                }
            });
        }
        ui.add_space(10.0);
        let claro = crate::tema::por_id(&self.cfg.barra.estilo).claro;
        let mut elegido = None;
        crate::ajustes::rejilla_temas(ui, &TEMAS, |id| {
            let t = crate::temas_propios::buscar(id)?;
            let t = if t.claro != claro { t.par.and_then(crate::temas_propios::buscar).unwrap_or(t) } else { t };
            Some((t, actual.id == t.id))
        }, |t| elegido = Some(t));
        if let Some(t) = elegido {
            self.cambiar(&ctx, |c| {
                c.barra.usar_estilo(t.id);
                if t.par.is_none() {
                    c.barra.seguir_windows = false;
                }
            });
        }
    }

    fn apps(&mut self, ui: &mut egui::Ui) {
        Self::titulo(ui, tr("Elige tus apps"), tr("Instala solo las que vas a usar. Las demás te esperan en Ajustes > Aplicaciones."));
        let ctx = ui.ctx().clone();
        let v: Vec<&'static Modulo> = modulos::LISTA.iter().filter(|m| m.clase != Clase::Funcion).collect();
        let funciones = |c: &Config| -> Vec<&'static str> { modulos::LISTA.iter().filter(|m| m.clase == Clase::Funcion && modulos::estado(c, m) == Estado::Activo).map(|m| m.id).collect() };
        let mut poner: Option<fn(&Modulo) -> bool> = None;
        ui.horizontal(|ui| {
            if kit::secundario(ui, tr("Recomendadas"), true) {
                poner = Some(|m| m.recomendado);
            }
            if kit::secundario(ui, tr("Todas"), true) {
                poner = Some(|_| true);
            }
            if kit::secundario(ui, tr("Ninguna"), true) {
                poner = Some(|_| false);
            }
            let n = v.iter().filter(|m| modulos::estado(&self.cfg, m) == Estado::Activo).count();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| kit::chico(ui, fmt("{} de {} apps instaladas", &[&n, &v.len()])));
        });
        if let Some(f) = poner {
            self.cambiar(&ctx, |c| {
                let ids: Vec<&str> = funciones(c).into_iter().chain(v.iter().filter(|m| f(m)).map(|m| m.id)).collect();
                modulos::elegir(c, &ids);
            });
        }
        ui.add_space(6.0);
        self.rejilla(ui, &v);
    }

    fn escritorio(&mut self, ui: &mut egui::Ui) {
        Self::titulo(ui, tr("Arma tu escritorio"), tr("Cada parte se activa por separado. Pruébalas: el cambio se ve al momento detrás de esta ventana."));
        let v: Vec<&'static Modulo> = modulos::LISTA.iter().filter(|m| m.clase == Clase::Funcion).collect();
        self.rejilla(ui, &v);
    }

    fn listo(&mut self, ui: &mut egui::Ui) {
        Self::titulo(ui, tr("Todo listo"), tr("Estos son los atajos que más vas a usar."));
        let activo = |id: &str| modulos::buscar(id).is_some_and(|m| modulos::estado(&self.cfg, m) == Estado::Activo);
        let buscador = crate::atajos::buscador(&self.cfg.inicio.atajo_buscador).1;
        let filas = [
            (activo("buscador"), buscador, tr("Buscar apps y archivos, o hacer una cuenta")),
            (activo("inicio"), "Windows", tr("Menú Inicio de Vantel")),
            (activo("recorte"), "Windows + Shift + S", tr("Capturar o grabar la pantalla")),
            (true, crate::atajos::texto_combinacion(&self.cfg.inicio.atajo_lista), tr("Ver todos los atajos")),
        ];
        kit::caja(ui, |ui| {
            for (_, teclas, que) in filas.into_iter().filter(|f| f.0 && f.1 != "Ninguna") {
                ui.horizontal(|ui| {
                    ui.set_min_height(36.0);
                    ui.label(RichText::new(que).color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for t in teclas.split(" + ").collect::<Vec<_>>().into_iter().rev() {
                            egui::Frame::new().fill(kit::control()).stroke(Stroke::new(1.0, kit::borde())).corner_radius(CornerRadius::same(7)).inner_margin(Margin::symmetric(9, 4)).show(ui, |ui| {
                                ui.label(RichText::new(t).size(12.5).color(kit::texto()));
                            });
                        }
                    });
                });
            }
        });
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(tr("Para volver a los ajustes, haz clic derecho en la barra.")).color(kit::tenue())).wrap());
        ui.add_space(8.0);
        if kit::secundario(ui, tr("Ver el recorrido por Vantel"), true) && self.de_verdad {
            crate::recorrido::abrir();
        }
    }

    fn pintar(&mut self, ui: &mut egui::Ui) {
        let ultimo = self.paso + 1 == PASOS.len();
        let mut ir = None;
        let mut cerrar = ui.input(|i| i.key_pressed(egui::Key::Escape));
        kit::lienzo(ui);
        egui::Panel::top("pasos").exact_size(52.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(Margin::symmetric(32, 0))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, n) in PASOS.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(if i == self.paso { 34.0 } else { 18.0 }, 20.0), Sense::click());
                    let col = if i <= self.paso { kit::acento() } else { kit::mezcla(kit::fondo(), kit::texto(), 0.18) };
                    ui.painter().rect_filled(egui::Rect::from_center_size(r.center(), vec2(r.width(), 5.0)), CornerRadius::same(3), col);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == self.paso, tr(n)));
                    if resp.on_hover_text(tr(n)).clicked() {
                        ir = Some(i);
                    }
                }
                ui.add_space(6.0);
                kit::chico(ui, tr(PASOS[self.paso]));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !ultimo && ui.add(egui::Button::new(RichText::new(tr("Saltar")).color(kit::tenue())).frame(false)).clicked() {
                        cerrar = true;
                    }
                });
            });
        });
        egui::Panel::bottom("pie").exact_size(68.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(Margin::symmetric(32, 0))).show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let t = if ultimo { tr("Empezar a usar Vantel") } else if self.paso == 0 { tr("Empezar") } else { tr("Siguiente") };
                if kit::primario(ui, t, true) {
                    if ultimo {
                        cerrar = true;
                    } else {
                        ir = Some(self.paso + 1);
                    }
                }
                if self.paso > 0 && kit::secundario(ui, tr("Anterior"), true) {
                    ir = Some(self.paso - 1);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(Margin { left: 32, right: 32, top: 4, bottom: 0 })).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(self.paso).auto_shrink([false, false]).show(ui, |ui| match self.paso {
                0 => self.bienvenida(ui),
                1 => self.apariencia(ui),
                2 => self.apps(ui),
                3 => self.escritorio(ui),
                _ => self.listo(ui),
            });
        });
        if let Some(i) = ir {
            self.paso = i;
        }
        if cerrar {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.pintar(ui);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn foto(tema: &str) {
        for paso in 0..PASOS.len() {
            let mut app = None;
            crate::kit_foto::foto(&format!("asistente-{paso}-{tema}"), 920, 660, tema, |ui| {
                let a = app.get_or_insert_with(|| {
                    let mut a = App::nueva(ui.ctx(), false);
                    a.cfg = crate::config::fabrica().clone();
                    a.cfg.barra.estilo = tema.into();
                    a.paso = paso;
                    a
                });
                a.pintar(ui);
            });
        }
    }

    #[test]
    fn foto_asistente_oscuro() {
        foto("premium_oscuro");
    }

    #[test]
    fn foto_asistente_claro() {
        foto("premium_claro");
    }

    #[test]
    fn los_temas_del_asistente_existen() {
        assert!(TEMAS.iter().all(|t| crate::temas_propios::buscar(t).is_some()));
    }
}

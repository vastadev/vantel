//! El panel de almacenamiento: cuanto ocupa Mail, los limites y la limpieza.

use std::collections::BTreeMap;

use eframe::egui;
use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Vec2};

use super::cuentas::nombre_espacio;
use super::modelo::*;
use super::motor::{self, Orden};
use super::retencion::*;
use super::{iconos, App, Pregunta};
use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};
use crate::kit;

/// De que son los limites que se estan editando.
#[derive(Clone, Copy, PartialEq)]
enum De {
    General(Categoria),
    Propia(i64, Option<i64>, Categoria),
}

#[derive(Default)]
pub struct Panel {
    editando: Option<(De, Politica)>,
    /// La ventana de limpieza esta abierta.
    limpieza: bool,
    irrecuperables: bool,
    razones: bool,
    ver: u8,
}

fn color(n: Nivel) -> Color32 {
    match n {
        Nivel::Lleno => kit::peligro(),
        Nivel::Noventa | Nivel::Ochenta => kit::aviso(),
        Nivel::Normal => kit::acento(),
    }
}

fn alerta(n: Nivel) -> &'static str {
    match n {
        Nivel::Lleno => tr("Llegó al límite"),
        Nivel::Noventa => tr("Sobre el 90 %"),
        Nivel::Ochenta => tr("Sobre el 80 %"),
        Nivel::Normal => "",
    }
}

/// «320 MB de 500 MB · 64 %».
fn detalle(usado: u64, max: Option<u64>) -> String {
    match max {
        Some(m) => format!("{} · {} %", fmt("{} de {}", &[&tamano(usado), &tamano(m)]), (usado as f64 / m.max(1) as f64 * 100.0).round()),
        None => tamano(usado),
    }
}

fn cruz(ui: &mut egui::Ui, ayuda: &str) -> bool {
    ui.add(egui::Button::new(RichText::new("✕").color(kit::tenue())).frame(false).min_size(Vec2::splat(24.0))).on_hover_text(ayuda).clicked()
}

/// Un tamaño que se puede dejar sin limite.
fn limite(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug + Copy, v: &mut Option<u64>, inicial: u64) -> bool {
    let antes = *v;
    if let Some(b) = v {
        let gb = *b >= GB;
        let mut n = *b as f64 / if gb { GB } else { MB } as f64;
        let mut en_gb = gb;
        if cruz(ui, tr("Quitar el límite")) {
            *v = None;
            return true;
        }
        egui::ComboBox::from_id_salt(("u", ui.scope_id().with(id))).width(56.0).selected_text(if gb { "GB" } else { "MB" }).show_ui(ui, |ui| {
            ui.selectable_value(&mut en_gb, false, "MB");
            ui.selectable_value(&mut en_gb, true, "GB");
        });
        let r = ui.add(egui::DragValue::new(&mut n).range(if gb { 0.1..=100_000.0 } else { 1.0..=100_000.0 }).speed(if gb { 0.1 } else { 5.0 }).max_decimals(1));
        if en_gb != gb {
            // Cambia la unidad, no el tamaño pedido: 500 MB pasa a 500 GB solo si se escribe.
            *v = Some(if en_gb { (*b).max(GB) } else { (*b).min(GB - MB) });
        } else if r.changed() {
            *v = Some(((n * if gb { GB } else { MB } as f64) as u64).max(MB));
        }
    } else if kit::secundario(ui, tr("Sin límite"), true) {
        *v = Some(inicial.max(50 * MB));
    }
    antes != *v
}

const PLAZOS: [u32; 7] = [7, 15, 30, 60, 90, 180, 365];

fn plazo(d: Option<u32>) -> String {
    match d {
        None => tr("Indefinido").into(),
        Some(1) => tr("1 día").into(),
        Some(d) => fmt("{} días", &[&d]),
    }
}

/// 7, 15, 30… indefinido, o los dias que se quieran.
fn dias(ui: &mut egui::Ui, id: &str, v: &mut Option<u32>) {
    if let Some(d) = v {
        ui.add(egui::DragValue::new(d).range(1..=36_500)).on_hover_text(tr("Días (arrastra o escribe)"));
    }
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(plazo(*v)).show_ui(ui, |ui| {
        for d in PLAZOS {
            ui.selectable_value(v, Some(d), plazo(Some(d)));
        }
        ui.selectable_value(v, None, plazo(None));
    });
}

fn barra(ui: &mut egui::Ui, usado: u64, max: Option<u64>, col: Color32) {
    if let Some(m) = max {
        kit::avance(ui, Some((usado as f64 / m.max(1) as f64) as f32), col);
    }
}

impl App {
    /// Lo que cuenta para un limite: todo lo que comparte su cubo.
    fn usado(&self, u: &[Uso], de: De) -> (u64, u32) {
        let en = |x: &&Uso| match de {
            De::General(c) => self.reglas.cubo(x.cuenta, x.carpeta, x.categoria) == Cubo::General(c),
            De::Propia(cu, f, c) => x.cuenta == cu && x.categoria == c && f.is_none_or(|f| x.carpeta == f),
        };
        u.iter().filter(en).fold((0, 0), |a, x| (a.0 + x.bytes, a.1 + x.items))
    }

    pub(super) fn almacenamiento(&mut self, ui: &mut egui::Ui) {
        let (p, ocupado, pendiente) = {
            let e = self.motor.estado();
            (e.panel.clone(), e.pidiendo.contains(&('l', 0)), e.pendiente)
        };
        ui.horizontal(|ui| {
            kit::titulo(ui, tr("Almacenamiento"), "");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::primario(ui, tr("Limpiar…"), !ocupado) {
                    self.abrir_limpieza();
                }
                if ocupado {
                    ui.add(egui::Spinner::new());
                }
            });
        });
        kit::chico(ui, tr("Solo las copias de este equipo. Limpiar nunca borra nada en el servidor."));
        ui.add_space(8.0);
        let Some(p) = p else {
            ui.add(egui::Spinner::new());
            return;
        };
        egui::ScrollArea::vertical().id_salt("almacen").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 10.0);
            self.resumen(ui, &p);
            if pendiente > 0 {
                kit::caja(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(fmt("Hay {} que ya cumplieron tus límites.", &[&tamano(pendiente)])).color(kit::texto()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if kit::secundario(ui, tr("Revisar"), true) {
                                self.abrir_limpieza();
                            }
                        });
                    });
                });
            }
            self.modo(ui, &p);
            self.por_carpeta(ui, &p);
            self.por_cuenta(ui, &p);
        });
    }

    fn resumen(&mut self, ui: &mut egui::Ui, p: &motor::Panel) {
        let total = suma(&p.usos, |_| true);
        let mut cat: BTreeMap<Categoria, u64> = BTreeMap::new();
        for u in &p.usos {
            *cat.entry(u.categoria).or_default() += u.bytes;
        }
        let max = self.reglas.global;
        let n = nivel(total, max);
        kit::caja(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tamano(total)).size(26.0).strong().color(kit::texto()));
                ui.label(RichText::new(match max {
                    Some(m) => fmt("de {} · {} %", &[&tamano(m), &(total as f64 / m.max(1) as f64 * 100.0).round()]),
                    None => tr("sin límite total").into(),
                }).color(kit::tenue()));
                if n != Nivel::Normal {
                    ui.label(RichText::new(alerta(n)).strong().color(color(n)));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(fmt("{} libres en el disco", &[&tamano(p.libre)])).color(kit::tenue())).on_hover_text(fmt("Con índices y espacio reservado, la carpeta de Mail mide {}.", &[&tamano(p.en_disco)]));
                });
            });
            // Cada carpeta con su tramo, contra el limite (o contra lo usado, si no hay).
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
            let pt = ui.painter().with_clip_rect(r);
            pt.rect_filled(r, CornerRadius::same(6), kit::mezcla(kit::tarjeta(), kit::texto(), 0.12));
            let base = max.unwrap_or(total).max(total).max(1) as f32;
            let mut x = r.left();
            for (i, (c, b)) in cat.iter().filter(|c| *c.1 > 0).enumerate() {
                let w = r.width() * *b as f32 / base;
                let t = Rect::from_min_size(egui::pos2(x, r.top()), Vec2::new((w - 1.5).max(1.0), r.height()));
                pt.rect_filled(t, CornerRadius::same(if w > 6.0 { 3 } else { 0 }), tono(i));
                ui.interact(t, ui.scope_id().with(("tramo", i)), Sense::hover()).on_hover_text(format!("{}: {}", c.nombre(), tamano(*b)));
                x += w;
            }
            ui.horizontal_wrapped(|ui| {
                for (i, (c, b)) in cat.iter().filter(|c| *c.1 > 0).enumerate() {
                    let (q, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                    ui.painter().rect_filled(q, CornerRadius::same(2), tono(i));
                    ui.label(RichText::new(format!("{} {}", c.nombre(), tamano(*b))).size(12.0).color(kit::tenue()));
                    ui.add_space(6.0);
                }
            });
            ui.add_space(4.0);
            let mut r = self.reglas.clone();
            let mut cambio = false;
            kit::opcion(ui, tr("Límite total"), tr("Para todo Mail. Es opcional."), |ui| cambio |= limite(ui, "global", &mut r.global, p.recomendacion.as_ref().map_or(2 * GB, |r| r.total)));
            if r.global.is_some() && self.cuentas.len() > 1 {
                kit::opcion(ui, tr("Máximo por cuenta"), tr("Para que una sola cuenta no ocupe todo el espacio."), |ui| {
                    let mut t = r.tope_cuenta.unwrap_or(100);
                    if ui.add(egui::DragValue::new(&mut t).range(5..=100).suffix(" %")).changed() {
                        r.tope_cuenta = (t < 100).then_some(t);
                        cambio = true;
                    }
                });
            }
            if cambio {
                self.poner_a_mano(r);
            }
        });
    }

    /// Guarda reglas que cambio la persona. En automatico eso significa tomar el control.
    fn poner_a_mano(&mut self, mut r: Reglas) {
        if r.modo == Modo::Automatico {
            r.modo = Modo::Personalizado;
        }
        self.motor.guardar_reglas(&r);
        self.reglas = r;
    }

    fn modo(&mut self, ui: &mut egui::Ui, p: &motor::Panel) {
        let mut r = self.reglas.clone();
        kit::caja(ui, |ui| {
            if kit::segmentos(ui, &mut r.modo, &[(Modo::Automatico, tr("Automático")), (Modo::Recomendado, tr("Recomendado")), (Modo::Personalizado, tr("Personalizado"))]) {
                if let (Modo::Automatico, Some(x)) = (r.modo, &p.recomendacion) {
                    x.aplicar(&mut r);
                    r.general.values_mut().for_each(|p| p.limpieza = Limpieza::Automatica);
                }
                self.motor.guardar_reglas(&r);
                self.reglas = r.clone();
            }
            kit::chico(ui, match r.modo {
                Modo::Automatico => tr("Mail ajusta los límites a tu disco y a tu uso, y limpia solo lo que sobra."),
                Modo::Recomendado => tr("Mail propone y tú decides. Nada cambia hasta que aceptes."),
                Modo::Personalizado => tr("Tú pones cada límite, por carpeta y por cuenta."),
            });
            let Some(x) = p.recomendacion.as_ref().filter(|_| r.modo != Modo::Personalizado) else { return };
            ui.add_space(6.0);
            ui.label(RichText::new(tr("Configuración recomendada por Vantel AI")).size(15.0).strong().color(kit::texto()));
            kit::chico(ui, tr("Se calcula en este equipo con tu disco y tu uso. No se envía nada."));
            egui::Grid::new("reco").num_columns(6).spacing([18.0, 5.0]).show(ui, |ui| {
                for (i, (c, pol)) in x.general.iter().enumerate() {
                    ui.label(RichText::new(c.nombre()).color(kit::texto()));
                    ui.label(RichText::new(plazo(pol.dias)).color(kit::tenue()));
                    ui.label(RichText::new(pol.max_bytes.map(tamano).unwrap_or_default()).color(kit::tenue()));
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(fmt("Límite total recomendado: {}", &[&tamano(x.total)])).strong().color(kit::texto()));
                if ui.link(if self.panel.razones { tr("Ocultar el porqué") } else { tr("¿Por qué?") }).clicked() {
                    self.panel.razones = !self.panel.razones;
                }
            });
            if self.panel.razones {
                x.razones.iter().for_each(|t| kit::chico(ui, format!("• {t}")));
            }
            if r.modo == Modo::Recomendado {
                let puesta = r.global == Some(x.total) && x.general.iter().all(|(c, p)| r.general.get(c).is_some_and(|q| q.max_bytes == p.max_bytes && q.dias == p.dias));
                ui.horizontal(|ui| {
                    if puesta {
                        ui.label(RichText::new(format!("✓ {}", tr("En uso"))).color(kit::tinta_acento()));
                    } else if kit::primario(ui, tr("Aceptar"), true) {
                        x.aplicar(&mut r);
                        self.motor.guardar_reglas(&r);
                        self.reglas = r.clone();
                    }
                    if kit::secundario(ui, tr("Modificar"), true) {
                        if !puesta {
                            x.aplicar(&mut r);
                        }
                        r.modo = Modo::Personalizado;
                        self.motor.guardar_reglas(&r);
                        self.reglas = r.clone();
                    }
                });
            }
        });
    }

    fn por_carpeta(&mut self, ui: &mut egui::Ui, p: &motor::Panel) {
        ui.add_space(10.0);
        ui.label(RichText::new(tr("Por carpeta")).size(16.0).strong().color(kit::texto()));
        kit::caja(ui, |ui| {
            for c in Categoria::CON_LIMITE {
                self.fila_limite(ui, p, De::General(c), c.icono(), c.nombre(), true);
            }
            let b = suma(&p.usos, |u| u.categoria == Categoria::Borradores);
            ui.horizontal(|ui| {
                ui.set_min_height(kit::ALTO);
                iconos::ver(ui, "nota", 17.0, kit::tenue());
                ui.label(RichText::new(tr("Borradores")).color(kit::texto()));
                ui.label(RichText::new(format!("{} · {}", tamano(b), tr("no se limpian nunca"))).size(12.0).color(kit::tenue()));
            });
        });
    }

    fn fila_limite(&mut self, ui: &mut egui::Ui, p: &motor::Panel, de: De, icono: &str, nombre: &str, vaciar: bool) {
        let pol = self.politica(de);
        let (usado, items) = self.usado(&p.usos, de);
        let n = nivel(usado, pol.max_bytes).max(nivel(items as u64, pol.max_items.map(u64::from)));
        ui.horizontal(|ui| {
            ui.set_min_height(kit::ALTO + 8.0);
            iconos::ver(ui, icono, 17.0, kit::tenue());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::boton_icono(ui, "deslizadores", tr("Cambiar límites"), false).clicked() {
                    self.panel.editando = Some((de, pol.clone()));
                }
                if let (true, De::General(c)) = (vaciar && usado > 0, de) {
                    if kit::boton_icono(ui, "basura", tr("Vaciar la copia local…"), false).clicked() {
                        self.pregunta = Some(Pregunta::Vaciar(c));
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(nombre).color(kit::texto()));
                        if n != Nivel::Normal {
                            ui.label(RichText::new(alerta(n)).size(12.0).strong().color(color(n)));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut t = detalle(usado, pol.max_bytes);
                            if let Some(d) = pol.dias {
                                t += &format!(" · {}", plazo(Some(d)));
                            }
                            ui.label(RichText::new(t).size(12.0).color(kit::tenue())).on_hover_text(fmt("{} elementos", &[&items]));
                        });
                    });
                    barra(ui, usado, pol.max_bytes, color(n));
                });
            });
        });
    }

    fn por_cuenta(&mut self, ui: &mut egui::Ui, p: &motor::Panel) {
        if self.cuentas.is_empty() {
            return;
        }
        ui.add_space(10.0);
        let con_espacios = self.espacios.len() > 1;
        ui.label(RichText::new(tr("Por cuenta")).size(16.0).strong().color(kit::texto()));
        if con_espacios {
            kit::segmentos_de(ui, &mut self.panel.ver, &[(0, tr("Cuentas")), (1, tr("Espacios de trabajo"))], 320.0);
        }
        let mut r = self.reglas.clone();
        let mut cambio = false;
        if con_espacios && self.panel.ver == 1 {
            kit::caja(ui, |ui| {
                for e in &self.espacios {
                    let usado = suma(&p.usos, |u| u.espacio == e.id);
                    let mut v = r.espacios.get(&e.id).copied();
                    let n = nivel(usado, v);
                    kit::opcion(ui, &nombre_espacio(e), &format!("{}  {}", detalle(usado, v), alerta(n)), |ui| {
                        if limite(ui, ("esp", e.id), &mut v, GB) {
                            match v {
                                Some(b) => r.espacios.insert(e.id, b),
                                None => r.espacios.remove(&e.id),
                            };
                            cambio = true;
                        }
                    });
                    barra(ui, usado, v, color(n));
                }
            });
        } else {
            for c in self.cuentas.clone() {
                let usado = suma(&p.usos, |u| u.cuenta == c.id);
                let mut v = r.cuentas.get(&c.id).copied();
                let real = r.limite_cuenta(c.id, self.cuentas.len());
                let n = nivel(usado, real);
                kit::caja(ui, |ui| {
                    kit::opcion(ui, &c.direccion, &format!("{}  {}", detalle(usado, real), alerta(n)), |ui| {
                        if limite(ui, ("cta", c.id), &mut v, GB) {
                            match v {
                                Some(b) => r.cuentas.insert(c.id, b),
                                None => r.cuentas.remove(&c.id),
                            };
                            cambio = true;
                        }
                    });
                    barra(ui, usado, real, color(n));
                    egui::CollapsingHeader::new(RichText::new(tr("Límites propios de esta cuenta")).size(12.5).color(kit::tenue())).id_salt(("propios", c.id)).show(ui, |ui| self.propios(ui, p, &c));
                });
            }
        }
        if cambio {
            self.poner_a_mano(r);
        }
    }

    /// Las carpetas de una cuenta: cada una con su propio limite si se quiere.
    fn propios(&mut self, ui: &mut egui::Ui, p: &motor::Panel, c: &Cuenta) {
        let mut filas: Vec<(De, &'static str, String)> = Vec::new();
        for x in self.carpetas.iter().filter(|x| x.cuenta == c.id && x.tipo != Tipo::Borradores) {
            let k = x.tipo.categoria();
            filas.push((De::Propia(c.id, Some(x.id), k), x.tipo.icono(), if x.tipo == Tipo::Entrada { tr("Bandeja de entrada").into() } else { x.nombre.clone() }));
        }
        for k in [Categoria::Adjuntos, Categoria::Descargas, Categoria::Cache] {
            filas.push((De::Propia(c.id, None, k), k.icono(), k.nombre().into()));
        }
        let mut quitar = None;
        for (de, ic, n) in filas {
            if self.propia(de).is_some() {
                ui.horizontal(|ui| {
                    if cruz(ui, tr("Volver al límite general")) {
                        quitar = Some(de);
                    }
                    ui.vertical(|ui| self.fila_limite(ui, p, de, ic, &n, false));
                });
            } else {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    iconos::ver(ui, ic, 15.0, kit::tenue());
                    kit::truncado(ui, RichText::new(&n).color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link(tr("Límite propio")).clicked() {
                            self.panel.editando = Some((de, self.politica(de)));
                        }
                        ui.label(RichText::new(tamano(self.usado(&p.usos, de).0)).size(12.0).color(kit::tenue()));
                    });
                });
            }
        }
        if let Some(i) = quitar.and_then(|d| self.propia(d)) {
            let mut r = self.reglas.clone();
            r.propias.remove(i);
            self.poner_a_mano(r);
        }
    }

    fn propia(&self, de: De) -> Option<usize> {
        let De::Propia(cu, f, c) = de else { return None };
        self.reglas.propias.iter().position(|p| p.cuenta == cu && p.carpeta == f && p.categoria == c)
    }
    fn politica(&self, de: De) -> Politica {
        match de {
            De::General(c) => self.reglas.politica_de(Cubo::General(c)),
            De::Propia(cu, f, c) => self.reglas.politica(cu, f.unwrap_or(0), c),
        }
    }

    pub(super) fn dialogo_politica(&mut self, ctx: &egui::Context) {
        let Some((de, mut p)) = self.panel.editando.take() else { return };
        let (cat, nombre) = match de {
            De::General(c) => (c, c.nombre().to_string()),
            De::Propia(cu, f, c) => (c, format!("{} · {}", f.and_then(|f| self.carpetas.iter().find(|x| x.id == f)).map_or(c.nombre().to_string(), |x| if x.tipo == Tipo::Entrada { c.nombre().into() } else { x.nombre.clone() }), self.cuenta(cu).map(|c| c.direccion.clone()).unwrap_or_default())),
        };
        let (mut listo, mut fin) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("politica")).show(ctx, |ui| {
            ui.set_width(500.0);
            ui.label(RichText::new(nombre).size(18.0).strong().color(kit::texto()));
            ui.add_space(6.0);
            kit::opcion(ui, tr("Tamaño máximo"), tr("Al llegar, sale primero lo menos usado."), |ui| {
                limite(ui, "max", &mut p.max_bytes, 500 * MB);
            });
            kit::opcion(ui, tr("Cantidad máxima"), if cat.de_mensajes() { tr("Mensajes en este equipo.") } else { tr("Archivos en este equipo.") }, |ui| {
                let mut si = p.max_items.is_some();
                crate::ajustes::interruptor(ui, &mut si);
                p.max_items = si.then(|| p.max_items.unwrap_or(5000));
                if let Some(n) = &mut p.max_items {
                    ui.add(egui::DragValue::new(n).range(1..=10_000_000).speed(10.0));
                }
            });
            kit::opcion(ui, tr("Conservar el contenido"), if cat.de_mensajes() { tr("Después queda el mensaje en la lista y su texto se vuelve a pedir al abrirlo.") } else { tr("Después se borra la copia local. Se puede volver a descargar.") }, |ui| dias(ui, "dias", &mut p.dias));
            if cat.de_mensajes() {
                kit::opcion(ui, tr("Conservar el historial local"), tr("Después el mensaje deja de aparecer en este equipo. En el servidor sigue igual."), |ui| dias(ui, "historial", &mut p.historial));
            }
            if !matches!(cat, Categoria::Cache | Categoria::Temporales) {
                kit::opcion(ui, tr("Tamaño máximo por adjunto"), tr("Los más grandes no se descargan a Mail; siempre puedes usar «Guardar como…»."), |ui| {
                    limite(ui, "adj", &mut p.max_adjunto, 25 * MB);
                });
            }
            if cat.de_mensajes() {
                kit::rotulo(ui, tr("Descargar sin que lo abras"));
                kit::segmentos(ui, &mut p.bajar, &[(Bajar::Nada, tr("Nada")), (Bajar::Texto, tr("El texto")), (Bajar::Todo, tr("Texto y adjuntos"))]);
            }
            kit::rotulo(ui, tr("Limpieza"));
            kit::segmentos(ui, &mut p.limpieza, &[(Limpieza::Nunca, tr("Solo a mano")), (Limpieza::Preguntar, tr("Preguntar antes")), (Limpieza::Automatica, tr("Automática"))]);
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                listo = kit::primario(ui, tr("Guardar"), true);
                fin = kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        if listo {
            let mut r = self.reglas.clone();
            match de {
                De::General(c) => {
                    r.general.insert(c, p);
                }
                De::Propia(cuenta, carpeta, categoria) => match self.propia(de) {
                    Some(i) => r.propias[i].politica = p,
                    None => r.propias.push(Propia { cuenta, carpeta, categoria, politica: p }),
                },
            }
            self.poner_a_mano(r);
        } else if !fin && !m.should_close() {
            self.panel.editando = Some((de, p));
        }
    }

    #[cfg(test)]
    pub(super) fn editar_limite(&mut self, c: Categoria) {
        self.panel.editando = Some((De::General(c), self.politica(De::General(c))));
    }

    pub(super) fn abrir_limpieza(&mut self) {
        self.panel.limpieza = true;
        self.panel.irrecuperables = false;
        self.motor.estado().previa = None;
        self.motor.pedir(0, Orden::Previa { irrecuperables: false });
    }

    pub(super) fn dialogo_limpieza(&mut self, ctx: &egui::Context) {
        if !self.panel.limpieza {
            return;
        }
        let previa = self.motor.estado().previa.clone();
        let (mut si, mut fin) = (false, false);
        let antes = self.panel.irrecuperables;
        let m = egui::Modal::new(egui::Id::unique("limpieza")).show(ctx, |ui| {
            ui.set_width(430.0);
            let Some(p) = &previa else {
                ui.add(egui::Spinner::new());
                return;
            };
            ui.label(RichText::new(if p.bytes > 0 { fmt("Se liberarán {}", &[&tamano(p.bytes)]) } else { tr("No hay nada que limpiar").into() }).size(20.0).strong().color(kit::texto()));
            ui.label(RichText::new(if p.bytes > 0 { tr("Son copias de este equipo que pasan tus límites. En el servidor no se borra nada.") } else { tr("Todo está dentro de tus límites. Si quieres más espacio, baja un límite o vacía una carpeta.") }).color(kit::tenue()));
            ui.add_space(4.0);
            for (c, (n, b)) in &p.por_categoria {
                ui.horizontal(|ui| {
                    iconos::ver(ui, c.icono(), 16.0, kit::tenue());
                    ui.label(RichText::new(c.nombre()).color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{} · {}", fmt("{} elementos", &[n]), tamano(*b))).color(kit::tenue())));
                });
            }
            if p.protegidos > 0 {
                kit::chico(ui, fmt("{} elementos se quedan: están fijados, son importantes, borradores o están en uso.", &[&p.protegidos]));
            }
            if p.irrecuperables > 0 || self.panel.irrecuperables {
                crate::kit::marca(ui, &mut self.panel.irrecuperables, RichText::new(fmt("Incluir {} que no se pueden volver a descargar", &[&p.irrecuperables])).color(kit::aviso()));
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if p.bytes > 0 {
                    si = kit::primario(ui, tr("Limpiar"), true);
                }
                fin = kit::secundario(ui, if p.bytes > 0 { tr("Cancelar") } else { tr("Cerrar") }, true);
            });
        });
        if antes != self.panel.irrecuperables {
            self.motor.estado().previa = None;
            self.motor.pedir(0, Orden::Previa { irrecuperables: self.panel.irrecuperables });
        }
        if si {
            self.motor.pedir(0, Orden::Limpiar { irrecuperables: self.panel.irrecuperables });
        }
        if si || fin || m.should_close() {
            self.panel.limpieza = false;
        }
    }
}

/// Tonos del acento: distinguen los tramos sin inventar colores fuera del tema.
fn tono(i: usize) -> Color32 {
    let f = [0.0, 0.35, 0.6, 0.18, 0.48, 0.72, 0.28, 0.55, 0.1, 0.42, 0.66][i % 11];
    kit::mezcla(kit::acento(), if i.is_multiple_of(2) { kit::texto() } else { kit::fondo() }, f)
}

//! La lista de correos: buscador, filtros, filas, seleccion multiple y las acciones sobre ella.

use std::time::Instant;

use eframe::egui;
use egui::{Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Ui, Vec2};

use super::almacen::{Filtro, Marca};
use super::modelo::*;
use super::motor::Orden;
use super::{iconos, App, Deshacer, Pedir, Pregunta, Vista, PAGINA};
use crate::i18n::{fmt, tr};
use crate::kit;

const ALTO: f32 = 78.0;

/// Para que se esta eligiendo un momento.
#[derive(Clone, PartialEq)]
pub enum Para {
    Posponer(Vec<i64>),
    Recordar(i64),
    /// Enviar el correo que se esta escribiendo.
    Enviar,
}

/// Una fecha y hora que se elige a mano.
#[derive(Clone, Copy)]
pub struct Momento {
    pub f: (i32, u32, u32, u32, u32),
}

/// Las opciones de siempre para dejar algo para despues.
pub fn momentos(t: i64) -> Vec<(&'static str, i64)> {
    let f = local(t);
    let dia = |n: i64, h: u32| {
        // Al mediodia se puede sumar dias sin que el cambio de hora corra la fecha.
        let m = de_local(f.0, f.1, f.2, 12, 0).unwrap_or(t) + n * DIA;
        let g = local(m);
        de_local(g.0, g.1, g.2, h, 0).unwrap_or(m)
    };
    let s = dia_semana(t) as i64;
    let mut v = Vec::new();
    if f.3 < 17 {
        v.push((tr("Más tarde, hoy"), (t + 3 * 3600) / 1800 * 1800));
    }
    if f.3 < 19 {
        v.push((tr("Esta noche"), dia(0, 20)));
    }
    v.push((tr("Mañana"), dia(1, 9)));
    if (1..=4).contains(&s) {
        v.push((tr("Este fin de semana"), dia(6 - s, 10)));
    }
    v.push((tr("El próximo lunes"), dia(if s == 0 { 1 } else { 8 - s }, 9)));
    v.push((tr("En un mes"), dia(30, 9)));
    v
}

impl App {
    pub(super) fn titulo_vista(&self) -> String {
        match &self.vista {
            Vista::Correo(Filtro::Tipo(t)) => t.nombre().into(),
            Vista::Correo(Filtro::Carpeta(c)) => self.carpetas.iter().find(|x| x.id == *c).map(|x| if x.tipo == Tipo::Entrada { tr("Bandeja de entrada").into() } else { x.nombre.clone() }).unwrap_or_default(),
            Vista::Correo(Filtro::SinLeer) => tr("Sin leer").into(),
            Vista::Correo(Filtro::Fijados) => tr("Fijados").into(),
            Vista::Correo(Filtro::Importantes) => tr("Importantes").into(),
            Vista::Correo(Filtro::Pendientes) => tr("Pendientes").into(),
            Vista::Correo(Filtro::Pospuestos) => tr("Pospuestos").into(),
            Vista::Correo(Filtro::Etiqueta(n)) => n.clone(),
            Vista::Borradores => tr("Borradores").into(),
            Vista::Programados => tr("Programados").into(),
            _ => String::new(),
        }
    }

    pub(super) fn cabecera(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(kit::ALTO);
            let sinc = !self.motor.estado().sincronizando.is_empty();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let d = self.ajustes.disposicion;
                let b = iconos::boton(ui, match d { Disposicion::Dividida => "vista_dividida", Disposicion::Lista => "vista_lista", Disposicion::Lectura => "vista_lectura" }, tr("Vista"), false);
                egui::Popup::menu(&b).show(|ui| {
                    for (x, i, n) in [(Disposicion::Dividida, "vista_dividida", tr("Lista y lectura")), (Disposicion::Lista, "vista_lista", tr("Solo la lista")), (Disposicion::Lectura, "vista_lectura", tr("Lectura completa"))] {
                        ui.horizontal(|ui| {
                            iconos::ver(ui, i, 16.0, kit::tenue());
                            if ui.selectable_label(d == x, n).clicked() {
                                self.ajustes.disposicion = x;
                                self.guardar_ajustes();
                                ui.close();
                            }
                        });
                    }
                    ui.separator();
                    if crate::kit::marca(ui, &mut self.ajustes.hilos, tr("Agrupar en conversaciones")).changed() {
                        self.guardar_ajustes();
                        self.releer();
                    }
                });
                if sinc {
                    ui.add_sized(Vec2::splat(kit::ALTO), egui::Spinner::new().size(16.0));
                } else if kit::boton_icono(ui, "reiniciar", tr("Revisar ahora (F5)"), false).clicked() {
                    self.motor.revisar();
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| kit::truncado(ui, RichText::new(self.titulo_vista()).size(18.0).strong().color(kit::texto())));
            });
        });
        // Que se vea que avanza, y que no hay que esperar para usar lo demas.
        let a = self.motor.estado().avance.values().next().cloned();
        if let Some((n, i, de)) = a {
            kit::truncado(ui, RichText::new(fmt("Trayendo «{}» ({} de {}). Ya puedes leer y enviar.", &[&n, &i, &de])).size(11.5).color(kit::tenue()));
        }
    }

    fn buscador(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = ui.available_width() - 74.0;
            let r = ui.add(egui::TextEdit::singleline(&mut self.busca).id(egui::Id::unique("buscar_correo")).hint_text(tr("Buscar correo")).desired_width(w).margin(egui::Margin::symmetric(10, 7)));
            if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.busca.clear();
                self.releer();
            }
            if r.changed() {
                self.max = PAGINA;
                self.releer();
            }
            let hay = self.rapidos != Default::default();
            let b = iconos::boton(ui, "embudo", tr("Filtros"), hay);
            egui::Popup::menu(&b).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                ui.set_min_width(230.0);
                let mut q = self.rapidos;
                crate::kit::marca(ui, &mut q.sin_leer, tr("Solo sin leer"));
                crate::kit::marca(ui, &mut q.importantes, tr("Solo importantes"));
                crate::kit::marca(ui, &mut q.adjuntos, tr("Solo con adjuntos"));
                if q != self.rapidos {
                    self.rapidos = q;
                    self.releer();
                }
                ui.separator();
                kit::chico(ui, tr("Agregar a la búsqueda"));
                for (t, o) in [(tr("De…"), "de:"), (tr("Para…"), "para:"), (tr("Asunto…"), "asunto:"), (tr("Nombre de un adjunto…"), "archivo:"), (tr("Cuenta…"), "cuenta:"), (tr("Última semana"), "menos_de:7d "), (tr("Último mes"), "menos_de:1m "), (tr("Más de 5 MB"), "mayor:5M "), (tr("En todas las carpetas"), "en:todo ")] {
                    if ui.button(t).clicked() {
                        if !self.busca.is_empty() && !self.busca.ends_with(' ') {
                            self.busca.push(' ');
                        }
                        self.busca.push_str(o);
                        self.releer();
                        ui.memory_mut(|m| m.request_focus(egui::Id::unique("buscar_correo")));
                        ui.close();
                    }
                }
                ui.separator();
                kit::chico(ui, tr("También: \"frase exacta\", -palabra, desde:2026-01-31, hasta:2026-02-28, es:noleido, tiene:adjunto, etiqueta:…, uno OR otro"));
            });
        });
        ui.add_space(4.0);
    }

    /// Lo elegido con casillas o, si no hay nada, lo que esta abierto.
    pub(super) fn en_mano(&self) -> Vec<Resumen> {
        if self.elegidos.is_empty() { self.abierta.iter().cloned().collect() } else { self.lista.iter().filter(|m| self.elegidos.contains(&m.id)).cloned().collect() }
    }
    /// Todos los mensajes que hay detras de unas filas. `aqui`: solo los de la misma carpeta.
    pub(super) fn detras(&self, v: &[Resumen], aqui: bool) -> Vec<i64> {
        if !self.ajustes.hilos {
            return v.iter().map(|m| m.id).collect();
        }
        let al = self.motor.al();
        v.iter().flat_map(|m| al.del_hilo(m.hilo, aqui.then_some(m.carpeta))).collect()
    }
    pub(super) fn marcar(&mut self, v: &[Resumen], que: Marca, si: bool) {
        // «Importante», «fijar» y «pendiente» van en el ultimo mensaje; quitarlos, en todos.
        let ids = if que == Marca::Leido || !si { self.detras(v, false) } else { v.iter().map(|m| m.id).collect() };
        self.motor.marcar(&ids, que, si);
        if que == Marca::Leido && !si {
            self.cerrar_lectura();
        }
        self.releer();
    }
    pub(super) fn llevar(&mut self, v: &[Resumen], t: Tipo) {
        let en_papelera = v.iter().all(|m| self.tipo_de(m.carpeta) == Tipo::Papelera);
        if t == Tipo::Papelera && en_papelera {
            self.pregunta = Some(Pregunta::EliminarDelServidor(self.detras(v, true), v.first().map(|m| m.asunto.clone()).unwrap_or_default()));
            return;
        }
        let ids = self.detras(v, true);
        let antes = self.motor.mover_a(&ids, t);
        self.tras_mover(v, antes, t.nombre());
    }
    pub(super) fn llevar_a(&mut self, v: &[Resumen], carpeta: i64, nombre: &str) {
        let Some(cuenta) = self.carpetas.iter().find(|c| c.id == carpeta).map(|c| c.cuenta) else { return };
        let v: Vec<Resumen> = v.iter().filter(|m| m.cuenta == cuenta).cloned().collect();
        let antes = self.motor.mover(&self.detras(&v, true).into_iter().map(|m| (m, carpeta)).collect::<Vec<_>>());
        self.tras_mover(&v, antes, nombre);
    }
    fn tras_mover(&mut self, v: &[Resumen], antes: Vec<(i64, i64)>, a: &str) {
        if antes.is_empty() {
            return;
        }
        let k = v.len();
        let t = if k == 1 { fmt("Se movió a {}", &[&a]) } else { fmt("{} se movieron a {}", &[&k, &a]) };
        self.deshacer = Some((Instant::now(), 8, t, Deshacer::Mover(antes)));
        self.siguiente(v);
    }
    /// Lo que estaba abierto se fue de la lista: se abre el de mas abajo.
    pub(super) fn siguiente(&mut self, idos: &[Resumen]) {
        self.elegidos.clear();
        self.releer();
        let Some(a) = self.abierta.as_ref().filter(|a| idos.iter().any(|m| m.hilo == a.hilo)) else { return };
        let i = self.lista.iter().position(|m| m.hilo == a.hilo);
        self.cerrar_lectura();
        if self.ajustes.disposicion != Disposicion::Dividida {
            return;
        }
        let prox = i.and_then(|i| self.lista[i..].iter().chain(self.lista[..i].iter().rev()).find(|m| !idos.iter().any(|x| x.hilo == m.hilo)).cloned());
        if let Some(m) = prox {
            self.abrir(&m);
        }
    }
    pub(super) fn paso(&mut self, d: i64, _: &egui::Context) {
        let i = self.abierta.as_ref().and_then(|a| self.lista.iter().position(|m| m.hilo == a.hilo && (self.ajustes.hilos || m.id == a.id)));
        let n = i.map_or(0, |i| (i as i64 + d).clamp(0, self.lista.len() as i64 - 1) as usize);
        if let Some(m) = self.lista.get(n).filter(|_| Some(n) != i).cloned() {
            self.ancla = Some(n);
            self.abrir(&m);
        }
    }

    /// Las acciones de una o varias filas, en un menu.
    pub(super) fn menu_de(&mut self, ui: &mut Ui, v: &[Resumen]) {
        ui.set_min_width(220.0);
        let todos = |f: &dyn Fn(&Resumen) -> bool| v.iter().all(f);
        let mut hecho = false;
        for (t, que, si) in [
            if todos(&|m| m.leido) { (tr("Marcar como no leído"), Marca::Leido, false) } else { (tr("Marcar como leído"), Marca::Leido, true) },
            if todos(&|m| m.importante) { (tr("Quitar importante"), Marca::Importante, false) } else { (tr("Marcar como importante"), Marca::Importante, true) },
            if todos(&|m| m.pendiente) { (tr("Ya no está pendiente"), Marca::Pendiente, false) } else { (tr("Marcar como pendiente"), Marca::Pendiente, true) },
            if todos(&|m| m.fijado) { (tr("Dejar de fijar"), Marca::Fijado, false) } else { (tr("Fijar en este equipo"), Marca::Fijado, true) },
        ] {
            if ui.button(t).clicked() {
                self.marcar(v, que, si);
                hecho = true;
            }
        }
        ui.separator();
        if todos(&|m| m.pospuesto > 0) {
            if ui.button(tr("Volver ahora")).clicked() {
                self.motor.posponer(&self.detras(v, true), 0);
                self.releer();
                hecho = true;
            }
        } else {
            ui.menu_button(tr("Posponer"), |ui| {
                if let Some(t) = self.elegir_momento(ui, Para::Posponer(self.detras(v, true))) {
                    self.posponer(v, t);
                    ui.close();
                }
            });
        }
        if let [m] = v {
            ui.menu_button(tr("Recordármelo"), |ui| {
                if let Some(t) = self.elegir_momento(ui, Para::Recordar(m.id)) {
                    self.motor.recordar(m.id, t);
                    self.avisar(fmt("Te lo recordaremos el {}", &[&cuando_largo(t)]), false);
                    ui.close();
                }
            });
        }
        ui.menu_button(tr("Etiquetas"), |ui| hecho |= self.menu_etiquetas(ui, v));
        ui.menu_button(tr("Mover a"), |ui| hecho |= self.menu_mover(ui, v));
        if let [m] = v {
            let r = crate::enviar::menu(ui, "mail", || super::para_enviar(&self.motor.al(), m));
            if r == Some(false) {
                self.avisar(tr("No se pudo enviar. Revisa que Vantel esté abierto."), true);
            }
        }
        ui.separator();
        let tipo = v.first().map_or(Tipo::Otra, |m| self.tipo_de(m.carpeta));
        for (si, t, d) in [(tipo != Tipo::Archivados, tr("Archivar"), Tipo::Archivados), (tipo != Tipo::Entrada, if tipo == Tipo::Papelera { tr("Restaurar a la bandeja") } else { tr("Mover a la bandeja de entrada") }, Tipo::Entrada), (tipo != Tipo::Spam, tr("Marcar como spam"), Tipo::Spam)] {
            if si && ui.button(t).clicked() {
                self.llevar(v, d);
                hecho = true;
            }
        }
        if ui.button(if tipo == Tipo::Papelera { tr("Eliminar del servidor…") } else { tr("Mover a la papelera") }).clicked() {
            self.llevar(v, Tipo::Papelera);
            hecho = true;
        }
        if hecho {
            ui.close();
        }
    }
    pub(super) fn menu_etiquetas(&mut self, ui: &mut Ui, v: &[Resumen]) -> bool {
        let mut hecho = false;
        let mut nombres: Vec<(String, u8, Vec<i64>)> = Vec::new();
        for e in &self.etiquetas {
            match nombres.iter_mut().find(|n| n.0 == e.nombre) {
                Some(n) => n.2.push(e.id),
                None => nombres.push((e.nombre.clone(), e.color, vec![e.id])),
            }
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for (n, c, ids) in nombres {
                let puesta = v.iter().all(|m| m.etiquetas.iter().any(|e| ids.contains(e)));
                ui.horizontal(|ui| {
                    iconos::ver(ui, "etiqueta", 14.0, iconos::tono8(c));
                    if ui.selectable_label(puesta, &n).clicked() {
                        let ids: Vec<i64> = if puesta { self.detras(v, false) } else { v.iter().map(|m| m.id).collect() };
                        self.motor.etiquetar(&ids, &n, !puesta);
                        self.releer();
                        hecho = true;
                    }
                });
            }
        });
        if ui.button(tr("Etiqueta nueva…")).clicked() {
            self.pedir = Some((Pedir::Etiqueta(v.iter().map(|m| m.id).collect()), String::new()));
            hecho = true;
        }
        hecho
    }
    pub(super) fn menu_mover(&mut self, ui: &mut Ui, v: &[Resumen]) -> bool {
        let mut cuentas: Vec<i64> = v.iter().map(|m| m.cuenta).collect();
        cuentas.sort();
        cuentas.dedup();
        // Cada cuenta tiene sus carpetas: un grupo mezclado no tiene un destino comun.
        let [cuenta] = cuentas[..] else {
            kit::chico(ui, tr("Elige mensajes de una sola cuenta."));
            return false;
        };
        let mut a = None;
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for c in self.carpetas.iter().filter(|c| c.cuenta == cuenta && c.tipo != Tipo::Borradores && !v.iter().all(|m| m.carpeta == c.id)) {
                let n = if c.tipo == Tipo::Otra { c.nombre.clone() } else { c.tipo.nombre().to_string() };
                if ui.button(&n).clicked() {
                    a = Some((c.id, n));
                }
            }
        });
        if let Some((c, n)) = &a {
            self.llevar_a(v, *c, n);
        }
        a.is_some()
    }

    /// Las horas de siempre y «Elegir fecha…», que abre su ventana.
    pub(super) fn elegir_momento(&mut self, ui: &mut Ui, para: Para) -> Option<i64> {
        let mut r = None;
        for (n, t) in momentos(ahora()) {
            if ui.add(egui::Button::new(n).right_text(RichText::new(cuando_largo(t)).size(11.5).color(kit::tenue())).min_size(Vec2::new(260.0, 0.0))).clicked() {
                r = Some(t);
            }
        }
        ui.separator();
        if ui.button(tr("Elegir fecha y hora…")).clicked() {
            let f = local(ahora() + DIA);
            self.momento = Some((para, Momento { f: (f.0, f.1, f.2, 9, 0) }));
            ui.close();
        }
        r
    }
    pub(super) fn posponer(&mut self, v: &[Resumen], t: i64) {
        self.motor.posponer(&self.detras(v, true), t);
        self.avisar(fmt("Vuelve el {}", &[&cuando_largo(t)]), false);
        self.siguiente(v);
    }
    pub(super) fn dialogo_momento(&mut self, ctx: &egui::Context) {
        let Some((para, mut m)) = self.momento.take() else { return };
        let (mut listo, mut fin) = (None, false);
        let d = egui::Modal::new(egui::Id::unique("momento")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new(tr("Elegir fecha y hora")).size(17.0).strong().color(kit::texto()));
            ui.horizontal(|ui| {
                let n = |v| egui::DragValue::new(v).speed(0.1);
                ui.add(n(&mut m.f.2).range(1..=31)).on_hover_text(tr("Día"));
                egui::ComboBox::from_id_salt("mes").width(110.0).selected_text(crate::i18n::mes_largo(m.f.1 as usize - 1)).show_ui(ui, |ui| {
                    for k in 1..=12u32 {
                        ui.selectable_value(&mut m.f.1, k, crate::i18n::mes_largo(k as usize - 1));
                    }
                });
                let hoy = local(ahora()).0;
                ui.add(egui::DragValue::new(&mut m.f.0).range(hoy..=hoy + 5).speed(0.05)).on_hover_text(tr("Año"));
                ui.add_space(8.0);
                ui.add(n(&mut m.f.3).range(0..=23)).on_hover_text(tr("Hora"));
                ui.label(":");
                ui.add(egui::DragValue::new(&mut m.f.4).range(0..=59).speed(0.3).custom_formatter(|v, _| format!("{v:02}"))).on_hover_text(tr("Minutos"));
            });
            let t = de_local(m.f.0, m.f.1, m.f.2, m.f.3, m.f.4);
            let bueno = t.filter(|t| *t > ahora());
            ui.label(RichText::new(match (t, bueno) {
                (_, Some(t)) => cuando_largo(t),
                (Some(_), None) => tr("Esa hora ya pasó.").into(),
                _ => tr("Esa fecha no existe.").into(),
            }).color(if bueno.is_some() { kit::tenue() } else { kit::aviso() }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::primario(ui, tr("Aceptar"), bueno.is_some()) {
                    listo = bueno;
                }
                fin = kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        match (listo, para) {
            (Some(t), Para::Posponer(ids)) => {
                let v: Vec<Resumen> = self.lista.iter().filter(|m| ids.contains(&m.id)).cloned().collect();
                self.motor.posponer(&ids, t);
                self.avisar(fmt("Vuelve el {}", &[&cuando_largo(t)]), false);
                self.siguiente(&v);
            }
            (Some(t), Para::Recordar(id)) => {
                self.motor.recordar(id, t);
                self.avisar(fmt("Te lo recordaremos el {}", &[&cuando_largo(t)]), false);
            }
            (Some(t), Para::Enviar) => self.enviar_redactor(Some(t)),
            (None, para) if !fin && !d.should_close() => self.momento = Some((para, m)),
            _ => {}
        }
    }

    fn barra_seleccion(&mut self, ui: &mut Ui) {
        let v = self.en_mano();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let mut todos = self.elegidos.len() == self.lista.len();
            if crate::kit::marca(ui, &mut todos, "").on_hover_text(tr("Elegir todos")).changed() {
                self.elegidos = if todos { self.lista.iter().map(|m| m.id).collect() } else { Default::default() };
            }
            ui.label(RichText::new(fmt("{} elegidos", &[&self.elegidos.len()])).strong().color(kit::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if iconos::boton(ui, "quitar", tr("Dejar de elegir"), false).clicked() {
                    self.elegidos.clear();
                }
                let b = iconos::boton(ui, "puntos", tr("Más acciones"), false);
                egui::Popup::menu(&b).show(|ui| self.menu_de(ui, &v));
                if iconos::boton(ui, "basura", tr("Mover a la papelera"), false).clicked() {
                    self.llevar(&v, Tipo::Papelera);
                }
                if iconos::boton(ui, "archivar", tr("Archivar"), false).clicked() {
                    self.llevar(&v, Tipo::Archivados);
                }
                if iconos::boton(ui, "sobre", tr("Marcar como leído o no leído"), false).clicked() {
                    let si = !v.iter().all(|m| m.leido);
                    self.marcar(&v, Marca::Leido, si);
                }
            });
        });
        ui.add_space(4.0);
    }

    pub(super) fn ver_lista(&mut self, ui: &mut Ui) {
        self.cabecera(ui);
        if self.elegidos.is_empty() { self.buscador(ui) } else { self.barra_seleccion(ui) }
        let buscando = !self.busca.trim().is_empty();
        if !buscando && self.vista == Vista::Correo(Filtro::Tipo(Tipo::Enviados)) {
            self.ver_saliendo(ui);
        }
        if self.lista.is_empty() {
            let sinc = !self.motor.estado().sincronizando.is_empty();
            if buscando || self.rapidos != Default::default() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    iconos::ver(ui, "lupa", 34.0, kit::tenue());
                    ui.label(RichText::new(tr("Sin resultados")).size(16.0).strong().color(kit::texto()));
                    kit::chico(ui, tr("Se buscó en lo guardado en este equipo."));
                    self.boton_servidor(ui);
                });
            } else {
                ui.add_space(80.0);
                ui.vertical_centered(|ui| {
                    iconos::ver(ui, if sinc { "bandeja" } else { "pendiente" }, 34.0, kit::tenue());
                    ui.label(RichText::new(if sinc { tr("Trayendo tu correo…") } else { tr("Nada por aquí") }).size(16.0).strong().color(kit::texto()));
                });
            }
            if !matches!(self.vista, Vista::Correo(Filtro::Carpeta(_))) || buscando {
                return;
            }
        }
        let mas = match self.vista {
            Vista::Correo(Filtro::Carpeta(c)) if !buscando => Some(c),
            _ => None,
        };
        let lista = std::mem::take(&mut self.lista);
        let extra = (mas.is_some() || lista.len() >= self.max || buscando) as usize;
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut abrir = None;
        let mut area = egui::ScrollArea::vertical().id_salt(("lista", format!("{:?}", self.vista))).auto_shrink([false, false]);
        // Con el teclado, lo abierto se mantiene a la vista.
        if let Some(k) = self.ancla.take_if(|_| ui.ctx().memory(|m| m.focused().is_none()) && ui.input(|i| i.events.is_empty())) {
            let paso = ALTO + 2.0;
            let (id, alto) = (ui.make_persistent_id("alto_lista"), ui.available_height());
            let y: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
            let y = y.min(k as f32 * paso).max((k + 1) as f32 * paso - alto);
            area = area.vertical_scroll_offset(y.max(0.0));
        }
        let s = area.show_rows(ui, ALTO, lista.len() + extra, |ui, r| {
            for i in r {
                if let Some(m) = lista.get(i) {
                    if self.fila(ui, m, i, &lista) {
                        abrir = Some(m.clone());
                    }
                } else if lista.len() >= self.max {
                    if kit::secundario(ui, tr("Mostrar más"), true) {
                        self.max += PAGINA;
                        self.releer();
                    }
                } else if buscando {
                    self.boton_servidor(ui);
                } else if let Some(c) = mas {
                    self.boton_anteriores(ui, c);
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(ui.make_persistent_id("alto_lista"), s.state.clamped_offset().y));
        if self.lista.is_empty() {
            self.lista = lista;
        }
        if let Some(m) = abrir {
            self.abrir(&m);
        }
    }

    fn boton_servidor(&mut self, ui: &mut Ui) {
        if self.motor.estado().pidiendo.contains(&('s', 0)) {
            ui.add(egui::Spinner::new());
        } else if kit::secundario(ui, tr("Buscar también en el servidor"), true) {
            let v = self.cuentas_a_la_vista();
            for c in self.cuentas.iter().filter(|c| v.as_ref().is_none_or(|v| v.contains(&c.id))) {
                self.motor.pedir(c.id, Orden::Buscar(self.busca.clone()));
            }
        }
    }
    fn boton_anteriores(&self, ui: &mut Ui, carpeta: i64) {
        if self.motor.estado().pidiendo.contains(&('c', carpeta)) {
            ui.add(egui::Spinner::new());
        } else if let Some(c) = self.carpetas.iter().find(|c| c.id == carpeta) {
            if kit::secundario(ui, tr("Cargar anteriores del servidor"), true) {
                self.motor.pedir(c.cuenta, Orden::Anteriores(carpeta));
            }
        }
    }

    /// Una fila, con la forma de la referencia: iniciales, quien, asunto, etiquetas o vista previa y cuenta.
    fn fila(&mut self, ui: &mut Ui, m: &Resumen, i: usize, lista: &[Resumen]) -> bool {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ALTO), Sense::click());
        let abierta = self.abierta.as_ref().is_some_and(|a| if self.ajustes.hilos { a.hilo == m.hilo } else { a.id == m.id });
        let elegida = self.elegidos.contains(&m.id);
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let encima = resp.hovered() || resp.contains_pointer();
        // El correo abierto se marca como en todo Vantel; los elegidos (pueden ser muchos), con un velo.
        let mut tinta = kit::texto();
        if elegida {
            p.rect_filled(r, kit::rc(), kit::acento().gamma_multiply(0.14));
        } else if abierta || encima {
            let c = kit::resaltar(&p, r, abierta as u8 as f32, encima as u8 as f32);
            if abierta {
                tinta = c.1;
            }
        }
        let lleno = abierta && !elegida;
        let suave = if lleno { kit::mezcla(tinta, kit::hoja(), 0.25) } else { kit::tenue() };
        let der = r.right() - 10.0;
        if !m.leido {
            p.circle_filled(egui::pos2(r.left() + 8.0, r.top() + 17.0), 3.6, kit::acento());
        }
        // Las iniciales se vuelven casilla al pasar el mouse.
        let c = egui::pos2(r.left() + 33.0, r.top() + 28.0);
        let casilla = ui.interact(Rect::from_center_size(c, Vec2::splat(36.0)), resp.id.with("casilla"), Sense::click());
        if elegida || casilla.hovered() || (!self.elegidos.is_empty() && encima) {
            let q = Rect::from_center_size(c, Vec2::splat(19.0));
            p.rect(q, kit::rchico(5), if elegida { kit::acento() } else { Color32::TRANSPARENT }, egui::Stroke::new(1.5, if elegida { kit::acento() } else { kit::tenue() }), egui::StrokeKind::Inside);
            if elegida {
                p.add(egui::Shape::line([(-4.5, 0.0), (-1.5, 3.5), (5.0, -3.5)].map(|(x, y)| c + Vec2::new(x, y)).to_vec(), egui::Stroke::new(2.0, kit::sobre_acento())));
            }
        } else {
            let (n, d) = if m.mio { (m.para.split([',', '<']).next().unwrap_or(""), m.para.as_str()) } else { (m.de.as_str(), m.de_dir.as_str()) };
            iconos::avatar(&p, c, 16.0, n, d);
        }
        let x = r.left() + 60.0;
        let col = if m.leido && !lleno { kit::mezcla(kit::tenue(), kit::texto(), 0.6) } else { tinta };
        let hora = if m.pospuesto > 0 { fmt("vuelve {}", &[&cuando(m.pospuesto)]) } else { cuando(m.fecha) };
        let f = p.text(egui::pos2(der, r.top() + 17.0), Align2::RIGHT_CENTER, hora, FontId::proportional(11.5), if m.pospuesto > 0 { iconos::tinte("alarma") } else { suave });
        let mut ix = f.left() - 11.0;
        for (si, i) in [(m.fijado, "fijar"), (m.importante, "estrella"), (m.pendiente, "pendiente"), (m.adjuntos > 0, "clip"), (m.respondido, "responder")] {
            if si {
                iconos::pintar(&p, egui::pos2(ix, r.top() + 17.0), i, 13.0, if matches!(i, "clip" | "responder") { suave } else { iconos::tinte(i) });
                ix -= 17.0;
            }
        }
        let hasta = |x2: f32| p.with_clip_rect(Rect::from_min_max(r.min, egui::pos2(x2, r.bottom())).intersect(p.clip_rect()));
        let quien = if m.mio && !m.para.is_empty() { fmt("Para: {}", &[&super::mime::direcciones(&m.para).into_iter().map(|d| if d.0.is_empty() { d.1 } else { d.0 }).collect::<Vec<_>>().join(", ")]) } else { m.de.clone() };
        let g = p.layout_job(linea(&quien, 14.0, col, !m.leido));
        let w = g.size().x;
        hasta(ix).galley(egui::pos2(x, r.top() + 17.0 - g.size().y / 2.0), g, col);
        if m.cuantos > 1 {
            hasta(ix).text(egui::pos2(x + w + 6.0, r.top() + 17.5), Align2::LEFT_CENTER, m.cuantos, FontId::proportional(11.5), suave);
        }
        let asunto = if m.asunto.is_empty() { tr("(sin asunto)") } else { &m.asunto };
        let g = p.layout_job(linea(asunto, 13.2, col, !m.leido));
        hasta(der).galley(egui::pos2(x, r.top() + 38.0 - g.size().y / 2.0), g, col);
        // La ultima linea: etiquetas, vista previa y, si hay varias, de que cuenta es.
        let mut fin = der;
        if self.cuentas.len() > 1 {
            if let Some(c) = self.cuenta(m.cuenta) {
                let n = c.direccion.split('@').nth(1).filter(|_| self.cuentas.iter().filter(|o| o.direccion.split('@').nth(1) == c.direccion.split('@').nth(1)).count() == 1).unwrap_or(&c.direccion);
                let g = p.text(egui::pos2(der, r.top() + 60.0), Align2::RIGHT_CENTER, n, FontId::proportional(11.0), suave);
                p.circle_filled(egui::pos2(g.left() - 8.0, r.top() + 60.0), 3.0, iconos::tono8(c.pref.color));
                fin = g.left() - 16.0;
            }
        }
        let mut y = x;
        for e in m.etiquetas.iter().filter_map(|i| self.etiquetas.iter().find(|e| e.id == *i)).take(3) {
            if y + 40.0 < fin {
                y += iconos::ficha(&p, egui::pos2(y, r.top() + 60.0), &e.nombre, iconos::tono8(e.color), (fin - y).min(120.0)) + 5.0;
            }
        }
        hasta(fin).text(egui::pos2(y, r.top() + 60.0), Align2::LEFT_CENTER, &m.vista, FontId::proportional(12.0), suave);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, abierta || elegida, format!("{}{quien}, {asunto}, {}", if m.leido { "" } else { tr("Sin leer. ") }, cuando_largo(m.fecha))));
        casilla.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, elegida, asunto));
        let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        if casilla.clicked() || (resp.clicked() && ctrl) {
            if !self.elegidos.remove(&m.id) {
                self.elegidos.insert(m.id);
            }
            self.ancla_seleccion(ui, i);
            return false;
        }
        if resp.clicked() && shift {
            let a = ui.data(|d| d.get_temp::<usize>(egui::Id::unique("ancla"))).unwrap_or(i).min(lista.len().saturating_sub(1));
            self.elegidos.extend(lista[a.min(i)..=a.max(i)].iter().map(|m| m.id));
            return false;
        }
        resp.context_menu(|ui| {
            let v: Vec<Resumen> = if elegida { lista.iter().filter(|x| self.elegidos.contains(&x.id)).cloned().collect() } else { vec![m.clone()] };
            self.menu_de(ui, &v);
        });
        if resp.clicked() {
            self.ancla_seleccion(ui, i);
        }
        resp.clicked()
    }
    fn ancla_seleccion(&self, ui: &Ui, i: usize) {
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("ancla"), i));
    }
}

/// Una linea con peso de verdad: la letra de Vantel es variable y admite seminegrita.
pub fn linea(t: &str, tam: f32, color: Color32, fuerte: bool) -> egui::text::LayoutJob {
    let mut f = egui::TextFormat { font_id: FontId::proportional(tam), color, ..Default::default() };
    if fuerte {
        f.coords = egui::epaint::text::VariationCoords::new([(b"wght", 650.0)]);
    }
    let mut j = egui::text::LayoutJob::single_section(t.chars().take(300).collect(), f);
    j.wrap.max_width = f32::INFINITY;
    j
}

/// Como `linea`, pero puede ocupar varias.
pub fn linea_larga(t: &str, tam: f32) -> egui::text::LayoutJob {
    let mut j = linea(t, tam, kit::texto(), true);
    j.wrap = Default::default();
    j
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn momentos_siempre_en_el_futuro() {
        // Cada hora de dos semanas: nunca en el pasado y siempre en el dia que dice.
        for h in 0..14 * 24 {
            let t = de_local(2026, 12, 14, 0, 30).unwrap() + h * 3600;
            for (n, m) in momentos(t) {
                assert!(m > t, "{n} {}", cuando_largo(t));
            }
            let lunes = momentos(t).into_iter().find(|m| m.0 == tr("El próximo lunes")).unwrap().1;
            assert_eq!((dia_semana(lunes), local(lunes).3), (1, 9));
        }
    }
}

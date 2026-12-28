//! Escribir un correo: destinatarios con sugerencias, texto con formato, firma, plantillas, adjuntos,
//! envio programado y borradores que se guardan solos. Lo citado no se edita: va tal como llego.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align, Key, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2};

use super::editor::Editor;
use super::fotos::Fotos;
use super::html::{self, Doc};
use super::lector::{elegir_archivos, tipo_visible};
use super::lista::Para;
use super::modelo::*;
use super::motor::Orden;
use super::pintar_html::{Memoria, Pintor};
use super::rico::{escapar, Rico};
use super::salida::{a_mensaje, de_mensaje};
use super::{iconos, mime, smtp, App, Deshacer, Pregunta, Vista};
use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};
use crate::kit;

pub struct Redactor {
    pub b: Borrador,
    guardado: Borrador,
    cuando: Instant,
    /// Cuando se toco por ultima vez: al dejar de escribir un rato, sube al servidor.
    quieto: Instant,
    copias: bool,
    editor: Editor,
    /// Lo que se esta escribiendo en Para, Copia y Oculta.
    nuevos: [String; 3],
    elegida: usize,
    cita: Option<Arc<Doc>>,
    espera: Arc<Mutex<Option<Doc>>>,
    memoria: Memoria,
    fotos: Option<Fotos>,
    ver_cita: bool,
    confirmar: Option<(String, Option<i64>)>,
}

/// «mailto:ana@x.cl?subject=Hola&body=…». Los adjuntos que pida una pagina no se aceptan.
pub fn de_mailto(u: &str) -> Option<Borrador> {
    let r = u.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map(|_| &u[7..])?;
    let (para, q) = r.split_once('?').unwrap_or((r, ""));
    let d = |t: &str| super::oauth::decodificar_cid(t);
    let mut b = Borrador { para: d(para), ..Default::default() };
    for (k, v) in q.split('&').filter_map(|x| x.split_once('=')) {
        match k.to_lowercase().as_str() {
            "to" => b.para = format!("{}, {}", b.para, d(v)).trim_matches([',', ' ']).into(),
            "cc" => b.cc = d(v),
            "bcc" => b.cco = d(v),
            "subject" => b.asunto = mime::una_linea(&d(v)),
            "body" => b.cuerpo = Rico::de_texto(&d(v)),
            _ => {}
        }
    }
    Some(b)
}

/// Los datos de una plantilla: {{nombre}}, {{empresa}}, {{fecha}} y {{correo}}.
pub fn rellenar(r: &mut Rico, para: &str, contactos: &[Contacto]) {
    let (n, d) = mime::direcciones(para).into_iter().next().unwrap_or_default();
    let c = contactos.iter().find(|c| c.correo.eq_ignore_ascii_case(&d));
    let nombre = c.map(|c| c.nombre.clone()).filter(|n| !n.is_empty()).unwrap_or(n);
    // El nombre de pila, que es como se saluda.
    let nombre = nombre.split_whitespace().next().unwrap_or_default().to_string();
    let empresa = c.map(|c| c.empresa.clone()).unwrap_or_default();
    let f = local(ahora());
    for (k, v) in [("{{nombre}}", nombre), ("{{empresa}}", empresa), ("{{fecha}}", crate::i18n::dia_mes(f.2, f.1 as usize - 1)), ("{{correo}}", d)] {
        r.reemplazar(k, &v);
    }
}

fn re(asunto: &str, prefijo: &str, ya: &[&str]) -> String {
    let a = asunto.trim().to_lowercase();
    if ya.iter().any(|p| a.starts_with(p)) { asunto.trim().into() } else { format!("{prefijo} {}", asunto.trim()) }
}

impl App {
    pub(super) fn escribir(&mut self, mut b: Borrador) {
        self.cerrar_redactor();
        // Leyendo un .eml sin ninguna cuenta no hay desde donde responder: se ofrece conectar una.
        if self.cuentas.is_empty() {
            self.cerrar_lectura();
            self.ir(Vista::Opciones(super::opciones::Pagina::Cuentas));
            return self.alta.abrir();
        }
        if !matches!(self.vista, Vista::Correo(_) | Vista::Borradores | Vista::Programados) {
            self.ir(Vista::Correo(super::Filtro::Tipo(Tipo::Entrada)));
        }
        if b.cuenta == 0 {
            let v = self.cuentas_a_la_vista();
            b.cuenta = self.cuentas.iter().find(|c| v.as_ref().is_none_or(|v| v.contains(&c.id))).or(self.cuentas.first()).map_or(0, |c| c.id);
        }
        if b.id == 0 && b.firma == 0 {
            b.firma = self.cuenta(b.cuenta).map_or(0, |c| if b.responde_a.is_empty() && b.cita.is_empty() { c.pref.firma_nuevo } else { c.pref.firma_respuesta });
        }
        let mut editor = Editor::default();
        if !b.para.is_empty() {
            editor.al_inicio();
        }
        let r = Redactor { copias: !b.cc.is_empty() || !b.cco.is_empty(), guardado: b.clone(), cuando: Instant::now(), quieto: Instant::now(), editor, nuevos: Default::default(), elegida: 0, cita: None, espera: Arc::default(), memoria: Memoria { citas: true, ..Default::default() }, fotos: None, ver_cita: false, confirmar: None, b };
        if !r.b.cita.is_empty() {
            let (h, sitio) = (r.b.cita.clone(), r.espera.clone());
            let _ = std::thread::Builder::new().stack_size(32 << 20).spawn(move || *sitio.lock().unwrap_or_else(|e| e.into_inner()) = Some(html::leer(&h)));
        }
        self.redactor = Some(r);
    }

    /// Lo citado: quien y cuando, y debajo el original con su aspecto.
    fn cita(&self, m: &Mensaje, reenvio: bool) -> String {
        let cuerpo = match &m.html {
            Some(h) => {
                // Igual que al leer: un correo muy anidado necesita mas pila que la de la ventana.
                let h = h.clone();
                std::thread::Builder::new().stack_size(32 << 20).spawn(move || html::limpiar(&h)).ok().and_then(|t| t.join().ok()).unwrap_or_default()
            }
            None => super::lector::texto_a_html(m.texto.as_deref().unwrap_or("")),
        };
        let quien = if m.de_nombre.is_empty() { escapar(&m.de_dir) } else { format!("{} &lt;{}&gt;", escapar(&m.de_nombre), escapar(&m.de_dir)) };
        if reenvio {
            let fila = |k: &str, v: String| if v.is_empty() { String::new() } else { format!("<div><b>{}:</b> {v}</div>", escapar(k)) };
            return format!("<div style=\"font-size:13px\"><div>---------- {} ----------</div>{}{}{}{}{}</div><br>{cuerpo}", escapar(tr("Mensaje reenviado")), fila(tr("De"), quien), fila(tr("Fecha"), escapar(&cuando_largo(m.fecha))), fila(tr("Asunto"), escapar(&m.asunto)), fila(tr("Para"), escapar(&m.para)), fila(tr("Copia"), escapar(&m.cc)));
        }
        format!("<div style=\"font-size:13px;color:#666666\">{}</div><blockquote style=\"margin:8px 0 0 0;padding-left:12px;border-left:2px solid #cccccc\">{cuerpo}</blockquote>", fmt("El {}, {} escribió:", &[&escapar(&cuando_largo(m.fecha)), &quien]))
    }

    pub(super) fn responder(&mut self, m: &Mensaje, todos: bool) {
        let yo: Vec<String> = self.cuentas.iter().map(|c| c.direccion.to_lowercase()).collect();
        let para = if m.mio { m.para.clone() } else if !m.responder_a.is_empty() { m.responder_a.clone() } else if m.de_nombre.is_empty() { m.de_dir.clone() } else { format!("{} <{}>", m.de_nombre.replace([',', ';', '<', '>', '"'], " "), m.de_dir) };
        let ya: Vec<String> = mime::direcciones(&para).into_iter().map(|d| d.1.to_lowercase()).collect();
        let mut cc: Vec<String> = Vec::new();
        if todos {
            let mut vistos = ya;
            for (n, d) in mime::direcciones(&format!("{}, {}", if m.mio { "" } else { &m.para }, m.cc)) {
                let k = d.to_lowercase();
                if !yo.contains(&k) && !vistos.contains(&k) {
                    vistos.push(k);
                    cc.push(if n.is_empty() { d } else { format!("{n} <{d}>") });
                }
            }
        }
        let cita = self.cita(m, false);
        self.escribir(Borrador { cuenta: m.cuenta, para, cc: cc.join(", "), asunto: re(&m.asunto, "Re:", &["re:", "rv:", "aw:", "sv:"]), cita, cita_de: m.id, responde_a: m.msgid.clone(), refs: m.refs.clone(), ..Default::default() });
    }
    pub(super) fn reenviar(&mut self, m: &Mensaje) {
        let cita = self.cita(m, true);
        let usadas = html::incrustadas(&cita);
        let adjuntos = m.adjuntos.iter().filter(|a| a.cid.is_empty() || !usadas.contains(&a.cid)).map(a_mensaje).collect();
        self.escribir(Borrador { cuenta: m.cuenta, asunto: re(&m.asunto, "Fwd:", &["fwd:", "fw:", "rv:", "wg:", "tr:"]), cita, cita_de: m.id, adjuntos, ..Default::default() });
    }
    pub(super) fn poner_plantilla(&mut self, p: &Plantilla) {
        let contactos = self.motor.al().contactos();
        let Some(r) = self.redactor.as_mut() else { return };
        let mut x = p.cuerpo.clone();
        rellenar(&mut x, &r.b.para, &contactos);
        r.editor.insertar(&mut r.b.cuerpo, &x);
        if r.b.asunto.trim().is_empty() && !p.asunto.is_empty() {
            let mut a = Rico::de_texto(&p.asunto);
            rellenar(&mut a, &r.b.para, &contactos);
            r.b.asunto = a.texto;
        }
    }

    pub(super) fn guardar_redactor(&mut self) -> bool {
        let Some(r) = self.redactor.as_mut().filter(|r| !r.b.igual(&r.guardado) || (r.b.id == 0 && !r.b.vacio())) else { return true };
        if r.b.vacio() && r.b.id == 0 {
            return true;
        }
        let hecho = self.motor.al().guardar_borrador(&r.b);
        match hecho {
            Ok(id) => {
                r.b.id = id;
                if let Some(b) = self.motor.al().borrador(id) {
                    (r.b.msgid, r.b.fecha) = (b.msgid, b.fecha);
                }
                r.guardado = r.b.clone();
                r.cuando = Instant::now();
                self.version = None;
                true
            }
            Err(e) => {
                self.avisar(e, true);
                false
            }
        }
    }
    /// Guarda y deja el redactor. Los destinatarios a medio escribir tambien se guardan.
    pub(super) fn cerrar_redactor(&mut self) {
        self.juntar_nuevos();
        self.guardar_redactor();
        if let Some(r) = self.redactor.take().filter(|r| r.b.id != 0) {
            self.motor.pedir(r.b.cuenta, Orden::SubirBorrador(r.b.id));
        }
    }
    fn juntar_nuevos(&mut self) {
        let Some(r) = self.redactor.as_mut() else { return };
        for (i, t) in r.nuevos.iter_mut().enumerate() {
            let campo = [&mut r.b.para, &mut r.b.cc, &mut r.b.cco][i].clone();
            if !t.trim().is_empty() {
                let j = format!("{campo}, {}", std::mem::take(t).trim()).trim_matches([',', ' ']).to_string();
                *[&mut r.b.para, &mut r.b.cc, &mut r.b.cco][i] = j;
            }
        }
    }
    pub(super) fn descartar(&mut self, id: i64) {
        let b = self.motor.al().borrador(id);
        let r = self.motor.al().borrar_borrador(id);
        if let Err(e) = r {
            self.avisar(e, true);
        }
        if let Some(b) = b.filter(|b| !b.remoto.is_empty()) {
            self.motor.pedir(b.cuenta, Orden::OlvidarBorrador(b.remoto));
        }
        if self.redactor.as_ref().is_some_and(|r| r.b.id == id) {
            self.redactor = None;
        }
        self.releer();
    }

    /// Manda el correo a la salida. Sin hora sale en unos segundos, con tiempo para arrepentirse.
    pub(super) fn enviar_redactor(&mut self, cuando: Option<i64>) {
        self.juntar_nuevos();
        let Some(r) = self.redactor.as_ref() else { return };
        if let Err(e) = mime::destinatarios(&r.b) {
            return self.avisar(e, true);
        }
        if !self.guardar_redactor() {
            return;
        }
        let Some(r) = self.redactor.take() else { return };
        let t = cuando.unwrap_or(ahora() + self.ajustes.deshacer as i64);
        self.motor.pedir_envio(r.b.cuenta, r.b.id, t);
        match cuando {
            Some(t) => self.avisar(fmt("Programado para el {}. Este equipo tiene que estar encendido, con tu sesión iniciada y con internet.", &[&cuando_largo(t)]), false),
            None if self.ajustes.deshacer > 0 => self.deshacer = Some((Instant::now(), self.ajustes.deshacer.min(30) as u64, tr("Enviando…").into(), Deshacer::Envio(r.b.id))),
            None => self.avisar(tr("Enviando…"), false),
        }
        self.releer();
    }
    /// Lo que conviene confirmar antes de enviar.
    fn revisar_envio(&mut self, cuando: Option<i64>) {
        self.juntar_nuevos();
        let Some(r) = self.redactor.as_mut() else { return };
        let t = r.b.cuerpo.texto.to_lowercase();
        // En el idioma que sea: «adjunto», «adjunta», «attached»…
        let promete = ["adjunt", "attach", "anexo", "en anexo", "anbei", "ci-joint", "вложен", "附件", "添付"].iter().any(|p| t.contains(p));
        let falta = if r.b.asunto.trim().is_empty() { Some(tr("El correo no tiene asunto.")) } else if promete && r.b.adjuntos.is_empty() { Some(tr("Hablas de un adjunto, pero no hay ninguno.")) } else { None };
        match falta {
            Some(t) if r.confirmar.is_none() => r.confirmar = Some((t.into(), cuando)),
            _ => self.enviar_redactor(cuando),
        }
    }

    pub(super) fn redactar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut accion = ' ';
        let mut programar = None;
        self.barra_redactor(ui, &mut accion, &mut programar);
        let Some(mut r) = self.redactor.take() else { return };
        if !r.b.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&r.b.error).color(kit::peligro())).wrap());
        }
        if let Some((t, cuando)) = r.confirmar.clone() {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t).color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if kit::secundario(ui, tr("Enviar igual"), true) {
                            accion = 'e';
                            programar = cuando;
                        }
                        if kit::secundario(ui, tr("Seguir escribiendo"), true) {
                            r.confirmar = None;
                        }
                    });
                });
            });
        }
        let cuentas = self.cuentas.clone();
        if cuentas.len() > 1 || r.b.cuenta == 0 {
            fila(ui, tr("De"), |ui| {
                let antes = r.b.cuenta;
                egui::ComboBox::from_id_salt("de").selected_text(cuentas.iter().find(|c| c.id == r.b.cuenta).map_or(tr("Elige una cuenta"), |c| &c.direccion)).width(260.0).show_ui(ui, |ui| {
                    for c in &cuentas {
                        ui.selectable_value(&mut r.b.cuenta, c.id, &c.direccion);
                    }
                });
                // La firma es de cada cuenta.
                if antes != r.b.cuenta {
                    r.b.firma = cuentas.iter().find(|c| c.id == r.b.cuenta).map_or(0, |c| if r.b.responde_a.is_empty() { c.pref.firma_nuevo } else { c.pref.firma_respuesta });
                }
            });
        }
        self.destinatarios(ui, &mut r, 0, tr("Para"));
        if r.copias {
            self.destinatarios(ui, &mut r, 1, tr("Copia"));
            self.destinatarios(ui, &mut r, 2, tr("Oculta"));
        }
        fila(ui, tr("Asunto"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut r.b.asunto).id(egui::Id::unique("asunto")).frame(egui::Frame::NONE).desired_width(f32::INFINITY).margin(Margin::symmetric(4, 6)));
        });
        for f in ui.input(|i| i.raw.dropped_files.clone()) {
            r.b.adjuntos.extend(Some(f.path()).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()));
        }
        ui.add_space(2.0);
        r.editor.barra(ui, &mut r.b.cuerpo);
        ui.separator();
        egui::ScrollArea::vertical().id_salt("redactar").auto_shrink([false, false]).show(ui, |ui| {
            self.archivos(ui, &mut r);
            let filas = if r.b.cita.is_empty() { 14 } else { 7 };
            r.editor.ver(ui, &mut r.b.cuerpo, "cuerpo", tr("Escribe tu mensaje"), filas);
            self.firma(ui, &mut r);
            self.citado(ui, &mut r);
            ui.add_space(30.0);
        });
        if !ui.input(|i| i.raw.hovered_files.is_empty()) {
            let z = ui.max_rect();
            ui.painter().rect(z, egui::CornerRadius::same(12), kit::acento().gamma_multiply(0.12), Stroke::new(2.0, kit::acento()), egui::StrokeKind::Inside);
            ui.painter().text(z.center(), egui::Align2::CENTER_CENTER, tr("Suelta los archivos para adjuntarlos"), egui::FontId::proportional(17.0), kit::texto());
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter)) {
            accion = 'e';
        }
        let cambio = !r.b.igual(&r.guardado);
        if cambio {
            r.quieto = Instant::now();
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        let (toca, sube) = (cambio && r.cuando.elapsed() > Duration::from_secs(2), r.b.id != 0 && !cambio && r.quieto.elapsed() > Duration::from_secs(20) && r.b.fecha > r.b.subido);
        if sube {
            r.b.subido = ahora();
            self.motor.pedir(r.b.cuenta, Orden::SubirBorrador(r.b.id));
        }
        self.redactor = Some(r);
        match accion {
            'e' => {
                if let Some(r) = self.redactor.as_mut() {
                    r.b.error.clear();
                }
                self.revisar_envio(programar);
            }
            'a' => {
                let v = elegir_archivos();
                if let Some(r) = self.redactor.as_mut() {
                    r.b.adjuntos.extend(v);
                }
            }
            'd' => {
                self.guardar_redactor();
                match self.redactor.as_ref().map(|r| r.b.id) {
                    Some(0) => self.redactor = None,
                    Some(id) => self.pregunta = Some(Pregunta::DescartarBorrador(id)),
                    None => {}
                }
            }
            'c' => self.cerrar_redactor(),
            _ if toca => {
                self.guardar_redactor();
            }
            _ => {}
        }
    }

    fn barra_redactor(&mut self, ui: &mut Ui, accion: &mut char, programar: &mut Option<i64>) {
        let Some(r) = self.redactor.as_ref() else { return };
        let (listo, nuevo, cuenta, seguir, firma) = (!r.b.para.trim().is_empty() || !r.nuevos[0].trim().is_empty() || !r.b.cco.trim().is_empty(), r.b.responde_a.is_empty(), r.b.cuenta, r.b.seguir, r.b.firma);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if iconos::boton(ui, "quitar", tr("Cerrar (se guarda en borradores)"), false).clicked() {
                *accion = 'c';
            }
            ui.label(RichText::new(if nuevo { tr("Mensaje nuevo") } else { tr("Responder") }).size(17.0).strong().color(kit::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = ui.add_enabled(listo && cuenta != 0, egui::Button::new(kit::icono("chevron_abajo", 13.0, kit::sobre_acento())).fill(kit::acento()).corner_radius(kit::rc()).min_size(Vec2::new(28.0, kit::ALTO))).on_hover_text(tr("Enviar más tarde"));
                egui::Popup::menu(&b).show(|ui| {
                    if let Some(t) = self.elegir_momento(ui, Para::Enviar) {
                        *accion = 'e';
                        *programar = Some(t);
                        ui.close();
                    }
                    ui.add_space(2.0);
                    ui.set_max_width(290.0);
                    kit::chico(ui, tr("Saldrá aunque cierres Mail, si el equipo está encendido, con tu sesión iniciada y con internet. Si estaba apagado, sale al volver."));
                });
                if kit::primario(ui, tr("Enviar"), listo && cuenta != 0) {
                    *accion = 'e';
                }
                ui.add_space(4.0);
                if iconos::boton(ui, "clip", tr("Adjuntar archivos"), false).clicked() {
                    *accion = 'a';
                }
                let b = iconos::boton(ui, "nota", tr("Plantillas"), false);
                let plantillas = self.opciones.plantillas(&self.motor).to_vec();
                egui::Popup::menu(&b).show(|ui| {
                    ui.set_min_width(200.0);
                    if plantillas.is_empty() {
                        kit::chico(ui, tr("Crea plantillas en los ajustes de Mail."));
                    }
                    for p in &plantillas {
                        if ui.button(&p.nombre).clicked() {
                            self.poner_plantilla(p);
                            ui.close();
                        }
                    }
                });
                let b = iconos::boton(ui, "lapiz", tr("Firma"), firma != 0);
                let firmas: Vec<Firma> = self.opciones.firmas(&self.motor).iter().filter(|f| f.cuenta == 0 || f.cuenta == cuenta).cloned().collect();
                egui::Popup::menu(&b).show(|ui| {
                    ui.set_min_width(180.0);
                    let mut x = firma;
                    ui.selectable_value(&mut x, 0, tr("Sin firma"));
                    for f in &firmas {
                        ui.selectable_value(&mut x, f.id, &f.nombre);
                    }
                    if x != firma {
                        if let Some(r) = self.redactor.as_mut() {
                            r.b.firma = x;
                        }
                        ui.close();
                    }
                });
                let b = kit::boton_icono(ui, "alarma", tr("Avisarme si no responden"), seguir > 0);
                egui::Popup::menu(&b).show(|ui| {
                    for (d, n) in [(0u32, tr("No avisar")), (1, tr("En 1 día")), (3, tr("En 3 días")), (7, tr("En una semana")), (14, tr("En dos semanas"))] {
                        if ui.selectable_label(seguir == d, n).clicked() {
                            if let Some(r) = self.redactor.as_mut() {
                                r.b.seguir = d;
                            }
                            ui.close();
                        }
                    }
                    ui.separator();
                    kit::chico(ui, tr("Se revisa en este equipo. Quien lo recibe no se entera."));
                });
                if iconos::boton(ui, "basura", tr("Descartar"), false).clicked() {
                    *accion = 'd';
                }
            });
        });
        ui.add_space(4.0);
    }

    fn destinatarios(&mut self, ui: &mut Ui, r: &mut Redactor, i: usize, nombre: &str) {
        let copias = r.copias;
        let mut ver_copias = false;
        fila(ui, nombre, |ui| {
            let campo = match i {
                0 => &mut r.b.para,
                1 => &mut r.b.cc,
                _ => &mut r.b.cco,
            };
            let mut v = mime::direcciones(campo);
            let mut quitar = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                ui.set_max_width(ui.available_width() - if i == 0 && !copias { 90.0 } else { 0.0 });
                for (k, (n, d)) in v.iter().enumerate() {
                    let bueno = smtp::direccion_valida(d);
                    let t = format!("{}  ✕", if n.is_empty() { d } else { n });
                    let b = egui::Button::new(RichText::new(t).size(12.5).color(if bueno { kit::texto() } else { kit::peligro() })).corner_radius(12).min_size(Vec2::new(0.0, 24.0));
                    let b = ui.add(b).on_hover_text(if bueno { d.clone() } else { fmt("«{}» no es una dirección de correo.", &[d]) });
                    if b.clicked() {
                        quitar = Some(k);
                    }
                }
                let t = &mut r.nuevos[i];
                let c = ui.add(egui::TextEdit::singleline(t).id(egui::Id::unique(("para", i))).frame(egui::Frame::NONE).desired_width({ let w = ui.available_size_before_wrap().x - 12.0; if w > 160.0 { w } else { ui.available_width() - 12.0 } }).margin(Margin::symmetric(4, 5)));
                let v_sug = if c.has_focus() || c.lost_focus() { self.motor.al().sugerir(t) } else { Vec::new() };
                let (abajo, arriba, enter) = ui.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Enter) || i.key_pressed(Key::Tab)));
                if c.changed() {
                    r.elegida = 0;
                }
                if c.has_focus() && !v_sug.is_empty() {
                    r.elegida = (r.elegida as i64 + abajo as i64 - arriba as i64).clamp(0, v_sug.len() as i64 - 1) as usize;
                }
                let mut toma: Option<Contacto> = v_sug.get(r.elegida).filter(|_| c.lost_focus() && enter).cloned();
                if !v_sug.is_empty() && (c.has_focus() || c.lost_focus()) {
                    egui::Popup::from_response(&c).open(true).gap(4.0).close_behavior(egui::PopupCloseBehavior::IgnoreClicks).show(|ui| {
                        ui.set_min_width(300.0);
                        for (k, s) in v_sug.iter().enumerate() {
                            let (z, b) = ui.allocate_exact_size(Vec2::new(300.0, 38.0), Sense::click());
                            if b.hovered() || k == r.elegida {
                                ui.painter().rect_filled(z, egui::CornerRadius::same(8), kit::texto().gamma_multiply(0.09));
                            }
                            let p = ui.painter().with_clip_rect(z);
                            iconos::avatar(&p, egui::pos2(z.left() + 20.0, z.center().y), 13.0, &s.nombre, &s.correo);
                            let uno = if s.nombre.is_empty() { &s.correo } else { &s.nombre };
                            p.text(egui::pos2(z.left() + 42.0, z.top() + 12.0), egui::Align2::LEFT_CENTER, uno, egui::FontId::proportional(13.0), kit::texto());
                            p.text(egui::pos2(z.left() + 42.0, z.top() + 27.0), egui::Align2::LEFT_CENTER, &s.correo, egui::FontId::proportional(11.5), kit::tenue());
                            if b.is_pointer_button_down_on() || b.clicked() {
                                toma = Some(s.clone());
                            }
                        }
                    });
                }
                // Una coma, un punto y coma o salir del campo terminan la direccion.
                let termina = t.ends_with([',', ';', '\n']) || (c.lost_focus() && !t.trim().is_empty()) || (t.ends_with(' ') && smtp::direccion_valida(t.trim()));
                if let Some(x) = toma {
                    v.push((x.nombre.replace([',', ';', '<', '>', '"'], " "), x.correo));
                    t.clear();
                    c.request_focus();
                } else if termina {
                    v.extend(mime::direcciones(t));
                    t.clear();
                    if enter && !ui.input(|i| i.key_pressed(Key::Tab)) {
                        c.request_focus();
                    }
                } else if c.has_focus() && t.is_empty() && ui.input(|i| i.key_pressed(Key::Backspace)) {
                    v.pop();
                }
            });
            if let Some(k) = quitar {
                v.remove(k);
            }
            let junto = v.into_iter().map(|(n, d)| if n.trim().is_empty() { d } else { format!("{} <{d}>", n.trim()) }).collect::<Vec<_>>().join(", ");
            if junto != *campo {
                *campo = junto;
            }
            if i == 0 && !copias {
                ver_copias = iconos::liga(ui, tr("Copia"));
            }
        });
        r.copias |= ver_copias;
    }

    fn archivos(&mut self, ui: &mut Ui, r: &mut Redactor) {
        if r.b.adjuntos.is_empty() {
            return;
        }
        let mut quitar = None;
        let mut total = 0;
        ui.horizontal_wrapped(|ui| {
            for (i, a) in r.b.adjuntos.iter().enumerate() {
                let (n, t) = match de_mensaje(a) {
                    Some((_, n, t)) => (n.to_string(), Some(t)),
                    None => (std::path::Path::new(a).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), std::fs::metadata(a).ok().map(|m| m.len())),
                };
                total += t.unwrap_or(0);
                let (_, col) = tipo_visible(&n);
                let texto = format!("{n}  ·  {}  ✕", t.map_or(tr("ya no está").to_string(), tamano));
                let b = egui::Button::new(RichText::new(texto).size(12.5).color(if t.is_some() { kit::texto() } else { kit::peligro() })).stroke(Stroke::new(1.0, kit::mezcla(kit::borde(), col, 0.5))).corner_radius(10).min_size(Vec2::new(0.0, 28.0));
                if ui.add(b).on_hover_text(tr("Quitar")).clicked() {
                    quitar = Some(i);
                }
            }
        });
        // El tope tipico de Gmail, Outlook y Yahoo, contando lo que crece al viajar.
        if total > 18 << 20 {
            ui.label(RichText::new(fmt("Suman {}. Muchos proveedores rechazan correos de más de 20 MB.", &[&tamano(total)])).size(12.0).color(kit::aviso()));
        }
        if let Some(i) = quitar {
            r.b.adjuntos.remove(i);
        }
    }

    fn firma(&mut self, ui: &mut Ui, r: &mut Redactor) {
        let Some(f) = self.opciones.firmas(&self.motor).iter().find(|f| f.id == r.b.firma).cloned() else { return };
        ui.add_space(4.0);
        super::opciones::ver_firma(ui, &f, &mut self.opciones);
    }

    fn citado(&mut self, ui: &mut Ui, r: &mut Redactor) {
        if r.b.cita.is_empty() {
            return;
        }
        if r.cita.is_none() {
            r.cita = r.espera.lock().unwrap_or_else(|e| e.into_inner()).take().map(Arc::new);
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new("•••").size(12.0).color(kit::tenue())).corner_radius(8).min_size(Vec2::new(38.0, 18.0))).on_hover_text(if r.ver_cita { tr("Ocultar el texto citado") } else { tr("Mostrar el texto citado") }).clicked() {
                r.ver_cita = !r.ver_cita;
            }
            kit::chico(ui, tr("El mensaje original va debajo, tal como llegó."));
            if iconos::liga(ui, tr("No incluirlo")) {
                r.b.cita.clear();
                r.b.cita_de = 0;
            }
        });
        let Some(d) = r.cita.clone().filter(|_| r.ver_cita && !r.b.cita.is_empty()) else { return };
        let fotos = r.fotos.get_or_insert_with(|| Fotos::nuevas(ui.ctx(), false));
        if let Some(m) = self.hilo.iter().find(|a| a.m.id == r.b.cita_de) {
            for a in m.m.adjuntos.iter().filter(|a| !a.cid.is_empty()) {
                if !fotos.falta(&a.cid) {
                    continue;
                }
                if let Some(b) = a.archivo.as_ref().and_then(|n| self.motor.al().ruta(n)).and_then(|r| std::fs::read(r).ok()) {
                    fotos.poner(&a.cid, b);
                }
            }
        }
        egui::Frame::new().fill(if d.con_colores { egui::Color32::WHITE } else { egui::Color32::TRANSPARENT }).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut p = Pintor { m: &mut r.memoria, fotos, papel: d.con_colores, tocado: None, todo: false };
            p.documento(ui, &d);
        });
    }

    // ------------------------------------------------------------------- borradores y programados

    pub(super) fn lista_borradores(&mut self, ui: &mut Ui) {
        self.cabecera(ui);
        let salida = self.vista == Vista::Programados;
        let v: Vec<Borrador> = self.borradores.iter().filter(|b| (b.estado != Salida::Borrador) == salida && !b.saliendo() && self.cuentas_a_la_vista().is_none_or(|v| v.contains(&b.cuenta) || b.cuenta == 0)).cloned().collect();
        // Los que se empezaron en otro programa o en la pagina del proveedor.
        let remotos = if salida { Vec::new() } else { self.motor.al().lista(&self.consulta(&super::Filtro::Tipo(Tipo::Borradores))) };
        if salida {
            kit::chico(ui, tr("Salen a su hora si el equipo está encendido, con tu sesión iniciada y con internet."));
            ui.add_space(4.0);
        }
        if v.is_empty() && remotos.is_empty() {
            return kit::vacio(ui, if salida { "calendario" } else { "nota" }, if salida { tr("Nada programado") } else { tr("No hay borradores") }, if salida { "" } else { tr("Lo que escribas se guarda solo.") });
        }
        let mut abrir = None;
        egui::ScrollArea::vertical().id_salt(("borradores", salida)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for b in &v {
                let actual = self.redactor.as_ref().is_some_and(|r| r.b.id == b.id);
                let quien = if b.para.is_empty() { tr("Sin destinatario").into() } else { mime::direcciones(&b.para).into_iter().map(|d| if d.0.is_empty() { d.1 } else { d.0 }).collect::<Vec<_>>().join(", ") };
                let hora = match b.estado {
                    Salida::Borrador => cuando(b.fecha),
                    Salida::EnCola => cuando_largo(b.enviar_en),
                    Salida::Enviando => tr("Enviando…").into(),
                    Salida::Incierto => tr("En duda").into(),
                };
                let r = ficha(ui, &quien, if b.asunto.is_empty() { tr("(sin asunto)") } else { &b.asunto }, &if b.error.is_empty() { mime::vista(&b.cuerpo.texto) } else { b.error.clone() }, &hora, actual, !b.error.is_empty());
                if r.clicked() && !salida {
                    abrir = Some(b.clone());
                }
                r.context_menu(|ui| {
                    if !salida && ui.button(tr("Descartar…")).clicked() {
                        self.pregunta = Some(Pregunta::DescartarBorrador(b.id));
                        ui.close();
                    }
                });
                if salida {
                    ui.horizontal_wrapped(|ui| {
                        if b.estado == Salida::Incierto {
                            if kit::secundario(ui, tr("Sí llegó"), true) {
                                self.motor.dar_por_enviado(b);
                                self.releer();
                            }
                            if kit::secundario(ui, tr("Enviar de nuevo…"), true) {
                                self.pregunta = Some(Pregunta::ReenviarDudoso(b.id));
                            }
                        }
                        if b.estado == Salida::EnCola && kit::secundario(ui, tr("Enviar ahora"), true) {
                            self.motor.al().adelantar(b.id);
                            self.releer();
                        }
                        if matches!(b.estado, Salida::EnCola | Salida::Incierto) && kit::secundario(ui, tr("Volver a borradores"), true) {
                            if self.motor.al().cancelar_envio(b.id) {
                                abrir = self.motor.al().borrador(b.id);
                            }
                            self.motor.pedir(0, Orden::Tareas);
                            self.motor.cambio();
                        }
                    });
                    ui.add_space(6.0);
                }
            }
            for m in &remotos {
                let r = ficha(ui, if m.para.is_empty() { tr("Sin destinatario") } else { &m.para }, if m.asunto.is_empty() { tr("(sin asunto)") } else { &m.asunto }, &fmt("En el servidor · {}", &[&m.vista]), &cuando(m.fecha), false, false);
                if r.on_hover_text(tr("Se empezó en otro programa. Ábrelo para seguir aquí.")).clicked() {
                    abrir = self.adoptar(m);
                }
            }
        });
        if let Some(b) = abrir {
            self.escribir(b);
        }
    }
    /// Lo que esta saliendo ahora, arriba de los enviados.
    pub(super) fn ver_saliendo(&mut self, ui: &mut Ui) {
        let mut volver = None;
        let vistas = self.cuentas_a_la_vista();
        for b in self.borradores.iter().filter(|b| b.saliendo() && vistas.as_ref().is_none_or(|v| v.contains(&b.cuenta))) {
            let para = mime::direcciones(&b.para).into_iter().map(|d| if d.0.is_empty() { d.1 } else { d.0 }).collect::<Vec<_>>().join(", ");
            ficha(ui, &fmt("Para: {}", &[&para]), if b.asunto.is_empty() { tr("(sin asunto)") } else { &b.asunto }, &mime::vista(&b.cuerpo.texto), tr("Enviando…"), false, false);
            if b.estado == Salida::EnCola && b.enviar_en > ahora() {
                if kit::secundario(ui, &format!("{} ({})", tr("Deshacer"), kit::duracion((b.enviar_en - ahora()) as f64)), true) {
                    volver = Some(b.id);
                }
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            ui.add_space(6.0);
        }
        if let Some(id) = volver {
            self.deshacer = Some((Instant::now(), 1, String::new(), Deshacer::Envio(id)));
            self.deshacer_ultimo();
        }
    }
    /// Sigue aqui un borrador empezado en otra parte.
    fn adoptar(&mut self, r: &Resumen) -> Option<Borrador> {
        let m = self.motor.al().mensaje(r.id)?;
        let Some(t) = m.texto.clone() else {
            self.motor.pedir(m.cuenta, Orden::Texto(m.id));
            self.avisar(tr("Se está trayendo el borrador. Ábrelo de nuevo en un momento."), false);
            return None;
        };
        let refs: Vec<&str> = m.refs.split_whitespace().collect();
        let adjuntos = m.adjuntos.iter().filter(|a| a.cid.is_empty()).map(a_mensaje).collect();
        Some(Borrador { cuenta: m.cuenta, para: m.para, cc: m.cc, cco: m.cco, asunto: m.asunto, cuerpo: Rico::de_texto(&t), adjuntos, responde_a: refs.last().map(|r| r.to_string()).unwrap_or_default(), refs: refs.join(" "), msgid: m.msgid, remoto: m.remoto, ..Default::default() })
    }
}

fn fila(ui: &mut Ui, n: &str, f: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.add_sized([56.0, 20.0], egui::Label::new(RichText::new(n).size(12.5).color(kit::tenue())).selectable(false));
        f(ui);
    });
    let y = ui.cursor().top() - 4.0;
    ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, kit::borde()));
}

fn ficha(ui: &mut Ui, quien: &str, asunto: &str, vista: &str, hora: &str, actual: bool, mal: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 68.0), Sense::click());
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if actual || resp.hovered() {
        p.rect_filled(r, kit::rc(), kit::texto().gamma_multiply(if actual { 0.10 } else { 0.045 }));
    }
    let x = r.left() + 12.0;
    let h = p.text(egui::pos2(r.right() - 10.0, r.top() + 15.0), egui::Align2::RIGHT_CENTER, hora, egui::FontId::proportional(11.5), kit::tenue());
    let q = p.with_clip_rect(egui::Rect::from_min_max(r.min, egui::pos2(h.left() - 8.0, r.bottom())).intersect(p.clip_rect()));
    q.text(egui::pos2(x, r.top() + 15.0), egui::Align2::LEFT_CENTER, quien, egui::FontId::proportional(14.0), kit::texto());
    p.text(egui::pos2(x, r.top() + 34.0), egui::Align2::LEFT_CENTER, asunto, egui::FontId::proportional(13.0), kit::mezcla(kit::tenue(), kit::texto(), 0.7));
    p.text(egui::pos2(x, r.top() + 52.0), egui::Align2::LEFT_CENTER, vista, egui::FontId::proportional(12.0), if mal { kit::peligro() } else { kit::tenue() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, actual, format!("{quien}, {asunto}")));
    resp
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn plantillas_y_mailto() {
        let mut r = Rico::de_texto("Hola {{nombre}}, de {{empresa}}: {{correo}}. Adiós {{nombre}}");
        r.aplicar(5..15, |e| e.negrita = true);
        rellenar(&mut r, "x <ana@x.cl>", &[Contacto { nombre: "Ana Soto".into(), correo: "ANA@x.cl".into(), empresa: "Andes".into(), ..Default::default() }]);
        assert_eq!(r.texto, "Hola Ana, de Andes: ana@x.cl. Adiós Ana");
        assert!(r.todos(5..8, |e| e.negrita) && !r.todos(5..9, |e| e.negrita));
        let b = de_mailto("MAILTO:ana%40x.cl?subject=Hola%20%C3%B1&cc=b@x.cl&attach=c:/secreto.txt&body=a%0Ab").unwrap();
        assert_eq!((b.para.as_str(), b.asunto.as_str(), b.cc.as_str(), b.cuerpo.texto.as_str()), ("ana@x.cl", "Hola ñ", "b@x.cl", "a\nb"));
        assert!(b.adjuntos.is_empty() && de_mailto("https://x.cl").is_none());
        assert_eq!((re("Re: x", "Re:", &["re:"]), re("x", "Re:", &["re:"])), ("Re: x".into(), "Re: x".into()));
    }
}

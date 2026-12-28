//! La lectura: la conversacion completa, cada mensaje en su tarjeta, con su diseño original dibujado
//! por Mail y las imagenes de internet bloqueadas hasta que la persona diga.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use egui::{Align, CornerRadius, Layout, Margin, RichText, Sense, Stroke, Ui, Vec2};

use super::almacen::Marca;
use super::fotos::Fotos;
use super::html::{self, Doc};
use super::lista::Para;
use super::modelo::*;
use super::motor::{Como, Orden};
use super::pintar_html::{Memoria, Pintor};
use super::{iconos, impresion, mime, App, Pregunta};
use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};
use crate::kit;

/// Lo mas que se dibuja de un mensaje sin diseño: mas que esto ya no es para leer.
const A_LA_VISTA: usize = 200_000;

type Leido = Arc<Mutex<Option<(Doc, Vec<String>)>>>;

pub struct Abierto {
    pub m: Mensaje,
    desplegado: bool,
    detalles: bool,
    pub doc: Option<Arc<Doc>>,
    espera: Option<Leido>,
    /// De que texto salio el documento: si cambia, se vuelve a leer.
    fuente: usize,
    /// Content-ID de las imagenes que el propio correo muestra.
    cids: Vec<String>,
    pedidas: bool,
    memoria: Memoria,
    pub(super) fotos: Fotos,
    papel: Option<bool>,
    /// La invitacion que trae, ya leida (None adentro: el .ics no se entiende).
    pub(super) invitacion: Option<Option<super::invitacion::Invitacion>>,
    /// Los archivos de un .eml suelto.
    pub(super) sueltos: Vec<(String, Vec<u8>)>,
}

impl Abierto {
    pub fn nuevo(m: Mensaje, ctx: &egui::Context, desplegado: bool, imagenes: bool) -> Abierto {
        Abierto { m, desplegado, detalles: false, doc: None, espera: None, fuente: 0, cids: Vec::new(), pedidas: false, memoria: Memoria::default(), fotos: Fotos::nuevas(ctx, imagenes), papel: None, invitacion: None, sueltos: Vec::new() }
    }
    /// Lee el contenido en un hilo aparte: hay boletines que tardan, y la ventana no se traba.
    fn preparar(&mut self, ctx: &egui::Context, suelto: Option<(String, Option<String>)>) {
        let (t, h) = match (&self.m.texto, suelto) {
            (None, None) => return,
            (None, Some((t, h))) => (t, h),
            (Some(t), s) => (t.clone(), self.m.html.clone().or(s.and_then(|s| s.1))),
        };
        let largo = t.len() + h.as_ref().map_or(0, |h| h.len() + 1) + 1;
        if self.fuente == largo {
            return;
        }
        self.fuente = largo;
        self.pedidas = false;
        let sitio: Leido = Arc::default();
        self.espera = Some(sitio.clone());
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().stack_size(32 << 20).spawn(move || {
            let h = h.unwrap_or_else(|| texto_a_html(&t));
            let r = (html::leer(&h), html::incrustadas(&h));
            *sitio.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            ctx.request_repaint();
        });
    }
    fn recoger(&mut self) {
        let listo = self.espera.as_ref().and_then(|e| e.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some((d, c)) = listo {
            self.espera = None;
            self.doc = Some(Arc::new(d));
            self.cids = c;
            let (z, citas) = (self.memoria.zoom, self.memoria.citas);
            self.memoria = Memoria { zoom: z, citas, ..Default::default() };
        }
    }
    #[cfg(test)]
    pub fn esperar(&mut self) {
        for _ in 0..500 {
            self.recoger();
            if self.doc.is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("el documento no llego");
    }
    #[cfg(test)]
    pub fn abierto(&self) -> bool {
        self.desplegado && self.espera.is_some()
    }
    /// Los adjuntos que se muestran como archivos (no las imagenes que ya se ven en el texto).
    fn archivos(&self) -> Vec<&Adjunto> {
        self.m.adjuntos.iter().filter(|a| a.cid.is_empty() || !self.cids.contains(&a.cid)).collect()
    }
}

/// Un correo sin diseño, con sus enlaces y sus citas.
pub fn texto_a_html(t: &str) -> String {
    let mut fin = t.len().min(A_LA_VISTA);
    while !t.is_char_boundary(fin) {
        fin -= 1;
    }
    let mut h = String::with_capacity(fin * 2);
    let mut nivel = 0;
    for l in t[..fin].lines() {
        let mut r = l;
        let mut n = 0;
        while let Some(x) = r.strip_prefix('>') {
            n += 1;
            r = x.strip_prefix(' ').unwrap_or(x);
        }
        let n = n.min(12);
        while nivel < n {
            h += "<blockquote>";
            nivel += 1;
        }
        while nivel > n {
            h += "</blockquote>";
            nivel -= 1;
        }
        if r.trim().is_empty() {
            h += "<div>&nbsp;</div>";
            continue;
        }
        h += "<div>";
        for p in r.split_inclusive([' ', '<', '>', '(', ')', '"', '\t']) {
            let limpio = p.trim_end_matches([' ', '<', '>', '(', ')', '"', '.', ',', ';', '\t']);
            if (limpio.starts_with("https://") || limpio.starts_with("http://")) && limpio.len() > 10 {
                let corto: String = limpio.chars().take(90).collect();
                h += &format!("<a href=\"{}\">{}{}</a>{}", super::rico::escapar(limpio), super::rico::escapar(&corto), if corto.len() < limpio.len() { "…" } else { "" }, super::rico::escapar(&p[limpio.len()..]));
            } else {
                h += &super::rico::escapar(p).replace("  ", "&nbsp; ");
            }
        }
        h += "</div>";
    }
    h += &"</blockquote>".repeat(nivel);
    if fin < t.len() {
        h += &format!("<p><i>{}</i></p>", tr("El mensaje sigue, pero es demasiado largo para mostrarlo entero."));
    }
    h
}

/// ¿Un enlace cuyo texto es la direccion de otro sitio? Es el truco mas comun para robar contraseñas.
fn engana(doc: &Doc, u: &str) -> Option<String> {
    fn buscar(c: &html::Caja, u: &str, s: &mut String) {
        for n in &c.hijos {
            match n {
                html::Nodo::Parrafo(p) => p.trozos.iter().for_each(|t| {
                    if let html::Trozo::Texto(t, l) = t {
                        if l.enlace.as_deref() == Some(u) {
                            s.push_str(t);
                        }
                    }
                }),
                html::Nodo::Caja(c) => buscar(c, u, s),
                html::Nodo::Tabla(t) => t.filas.iter().flatten().for_each(|c| buscar(&c.caja, u, s)),
                _ => {}
            }
        }
    }
    let mut s = String::new();
    buscar(&doc.raiz, u, &mut s);
    let dice = s.trim().to_lowercase();
    let sitio = |t: &str| -> Option<String> {
        let t = t.split_once("://").map_or(t, |x| x.1);
        let h = t.split(['/', '?', '#', ' ']).next()?.rsplit('@').next()?.split(':').next()?.trim_start_matches("www.").to_string();
        let parece = h.contains('.') && !h.ends_with('.') && h.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-')) && h.rsplit('.').next().is_some_and(|x| x.len() > 1 && x.chars().all(char::is_alphabetic));
        parece.then_some(h)
    };
    // Solo si lo que se lee es una direccion, y no una frase.
    let (a, b) = (sitio(&dice).filter(|_| !dice.contains(' ') && !dice.contains('@'))?, sitio(&u.to_lowercase())?);
    (a != b && !a.ends_with(&format!(".{b}")) && !b.ends_with(&format!(".{a}"))).then_some(dice)
}

impl App {
    /// Abre una fila: la conversacion completa, o solo ese mensaje.
    pub(super) fn abrir(&mut self, r: &Resumen) {
        self.cerrar_redactor();
        self.hilo.clear();
        self.abierta = Some(r.clone());
        self.releer();
        let ids = if self.ajustes.hilos { self.motor.al().del_hilo(r.hilo, None) } else { vec![r.id] };
        self.motor.a_la_vista(ids.iter().copied().collect());
        self.motor.al().tocar(r.id);
        if !r.leido {
            self.motor.marcar(&ids, Marca::Leido, true);
        }
    }
    pub(super) fn abrir_mensaje(&mut self, id: i64) {
        let Some(m) = self.motor.al().mensaje(id) else { return };
        self.abrir(&Resumen { id, cuenta: m.cuenta, carpeta: m.carpeta, hilo: m.hilo, de: m.de_nombre, de_dir: m.de_dir, para: m.para, asunto: m.asunto, fecha: m.fecha, leido: m.leido, importante: m.importante, fijado: m.fijado, pendiente: m.pendiente, mio: m.mio, etiquetas: m.etiquetas, cuantos: 1, ..Default::default() });
    }

    /// Trae de la base los mensajes abiertos, conservando lo ya dibujado.
    pub(super) fn releer_hilo(&mut self, ctx: &egui::Context) {
        let Some(r) = self.abierta.clone().filter(|r| r.id > 0) else { return };
        let al = self.motor.al();
        let ids = if self.ajustes.hilos { al.hilo(r.id) } else { vec![r.id] };
        let v: Vec<Mensaje> = ids.iter().filter_map(|i| al.mensaje(*i)).collect();
        drop(al);
        if v.is_empty() {
            // Se borro desde otro lado.
            return self.cerrar_lectura();
        }
        let primera = self.hilo.is_empty();
        let mut viejos = std::mem::take(&mut self.hilo);
        let n = v.len();
        for (i, m) in v.into_iter().enumerate() {
            let a = match viejos.iter().position(|a| a.m.id == m.id) {
                Some(k) => {
                    let mut a = viejos.remove(k);
                    a.m = m;
                    a
                }
                None => {
                    let imagenes = self.ajustes.imagenes || self.motor.al().confiable(&m.de_dir);
                    let abierto = i + 1 == n || m.id == r.id || (primera && !m.leido);
                    Abierto::nuevo(m, ctx, abierto, imagenes)
                }
            };
            self.hilo.push(a);
        }
        if let (Some(r), Some(u)) = (self.abierta.as_mut(), self.hilo.iter().find(|a| a.m.id == r.id)) {
            (r.leido, r.importante, r.fijado, r.pendiente, r.carpeta) = (u.m.leido, u.m.importante, u.m.fijado, u.m.pendiente, u.m.carpeta);
            r.etiquetas.clone_from(&u.m.etiquetas);
        }
    }

    fn barra_lectura(&mut self, ui: &mut Ui, volver: bool, r: &Resumen) {
        let v = [r.clone()];
        let tipo = self.tipo_de(r.carpeta);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if iconos::boton(ui, "quitar", if volver { tr("Volver a la lista (Esc)") } else { tr("Cerrar (Esc)") }, false).clicked() {
                self.cerrar_lectura();
            }
            if kit::boton_icono(ui, "chevron_arriba", tr("Anterior"), false).clicked() {
                self.paso(-1, ui.ctx());
            }
            if kit::boton_icono(ui, "chevron_abajo", tr("Siguiente"), false).clicked() {
                self.paso(1, ui.ctx());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = iconos::boton(ui, "puntos", tr("Más acciones"), false);
                egui::Popup::menu(&b).show(|ui| {
                    if ui.button(tr("Imprimir…")).clicked() {
                        self.imprimir(ui.ctx());
                        ui.close();
                    }
                    ui.separator();
                    self.menu_de(ui, &v);
                });
                let b = iconos::boton(ui, "carpeta", tr("Mover a"), false);
                egui::Popup::menu(&b).show(|ui| {
                    if self.menu_mover(ui, &v) {
                        ui.close();
                    }
                });
                let b = iconos::boton(ui, "etiqueta", tr("Etiquetas"), false);
                egui::Popup::menu(&b).show(|ui| {
                    if self.menu_etiquetas(ui, &v) {
                        ui.close();
                    }
                });
                if iconos::boton(ui, "basura", if tipo == Tipo::Papelera { tr("Eliminar del servidor…") } else { tr("Mover a la papelera (Supr)") }, false).clicked() {
                    self.llevar(&v, Tipo::Papelera);
                }
                if tipo != Tipo::Spam {
                    if iconos::boton(ui, "alerta", tr("Marcar como spam"), false).clicked() {
                        self.llevar(&v, Tipo::Spam);
                    }
                }
                if matches!(tipo, Tipo::Papelera | Tipo::Spam | Tipo::Archivados) {
                    if iconos::boton(ui, "bandeja", tr("Mover a la bandeja de entrada"), false).clicked() {
                        self.llevar(&v, Tipo::Entrada);
                    }
                } else if iconos::boton(ui, "archivar", tr("Archivar (E)"), false).clicked() {
                    self.llevar(&v, Tipo::Archivados);
                }
                let b = kit::boton_icono(ui, "alarma", tr("Posponer"), r.pospuesto > 0);
                egui::Popup::menu(&b).show(|ui| {
                    if let Some(t) = self.elegir_momento(ui, Para::Posponer(self.detras(&v, true))) {
                        self.posponer(&v, t);
                        ui.close();
                    }
                });
                if iconos::boton(ui, "sobre", tr("Marcar como no leído (U)"), false).clicked() {
                    self.marcar(&v, Marca::Leido, false);
                }
                if iconos::boton(ui, "pendiente", tr("Pendiente (P)"), r.pendiente).clicked() {
                    self.marcar(&v, Marca::Pendiente, !r.pendiente);
                }
                if iconos::boton_color(ui, "estrella", tr("Importante (S)"), r.importante.then(|| iconos::tinte("estrella"))).clicked() {
                    self.marcar(&v, Marca::Importante, !r.importante);
                }
            });
        });
    }

    pub(super) fn leer(&mut self, ui: &mut Ui, volver: bool) {
        let Some(r) = self.abierta.clone() else {
            ui.add_space(ui.available_height() * 0.36);
            ui.vertical_centered(|ui| {
                iconos::ver(ui, "sobre", 40.0, kit::mezcla(kit::fondo(), kit::texto(), 0.3));
                ui.label(RichText::new(tr("Elige un mensaje")).size(15.0).color(kit::tenue()));
            });
            return;
        };
        self.barra_lectura(ui, volver, &r);
        if self.abierta.is_none() {
            return;
        }
        ui.add_space(4.0);
        let hecho = std::mem::take(&mut self.hilo);
        let mut hilo = hecho;
        let id = self.abierta.as_ref().map(|a| a.id);
        egui::ScrollArea::vertical().id_salt(("leer", r.hilo)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 12.0).min(1100.0));
            ui.add(egui::Label::new(super::lista::linea_larga(if r.asunto.is_empty() { tr("(sin asunto)") } else { &r.asunto }, 20.0)).wrap());
            let etq: Vec<&Etiqueta> = r.etiquetas.iter().filter_map(|i| self.etiquetas.iter().find(|e| e.id == *i)).collect();
            if !etq.is_empty() || r.pospuesto > 0 {
                let (z, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
                let mut x = z.left();
                for e in etq {
                    x += iconos::ficha(ui.painter(), egui::pos2(x, z.center().y), &e.nombre, iconos::tono8(e.color), 160.0) + 6.0;
                }
                if r.pospuesto > 0 {
                    iconos::ficha(ui.painter(), egui::pos2(x, z.center().y), &fmt("vuelve {}", &[&cuando_largo(r.pospuesto)]), iconos::tinte("alarma"), 260.0);
                }
            }
            ui.add_space(6.0);
            let n = hilo.len();
            for (i, a) in hilo.iter_mut().enumerate() {
                self.tarjeta(ui, a, i + 1 == n);
                ui.add_space(8.0);
            }
            self.respuestas_rapidas(ui, hilo.last());
        });
        // Si mientras tanto no se abrio otra cosa, vuelve a su lugar.
        if self.hilo.is_empty() && id.is_some() && self.abierta.as_ref().map(|a| a.id) == id {
            self.hilo = hilo;
        }
    }

    fn respuestas_rapidas(&mut self, ui: &mut Ui, ultimo: Option<&Abierto>) {
        let Some(a) = ultimo else { return };
        let rapidas: Vec<Plantilla> = self.opciones.plantillas(&self.motor).iter().filter(|p| p.rapida).cloned().collect();
        ui.horizontal_wrapped(|ui| {
            if iconos::boton_texto(ui, "responder", tr("Responder")).clicked() {
                self.responder(&a.m, false);
            }
            if mime::direcciones(&format!("{}, {}", a.m.para, a.m.cc)).len() > 1 && iconos::boton_texto(ui, "responder_todos", tr("Responder a todos")).clicked() {
                self.responder(&a.m, true);
            }
            if iconos::boton_texto(ui, "reenviar", tr("Reenviar")).clicked() {
                self.reenviar(&a.m);
            }
            for p in rapidas.iter().take(6) {
                if ui.add(egui::Button::new(RichText::new(&p.nombre).color(kit::tinta_acento())).corner_radius(16).min_size(Vec2::new(0.0, 30.0))).on_hover_text(p.cuerpo.a_texto()).clicked() {
                    self.responder(&a.m, false);
                    self.poner_plantilla(p);
                }
            }
        });
        ui.add_space(20.0);
    }

    fn tarjeta(&mut self, ui: &mut Ui, a: &mut Abierto, ultimo: bool) {
        a.recoger();
        let marco = kit::marco().inner_margin(Margin::ZERO);
        marco.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            egui::Frame::new().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| self.quien(ui, a, ultimo));
            if !a.desplegado {
                return;
            }
            let (pide, suelto) = {
                let e = self.motor.estado();
                (e.pidiendo.contains(&('m', a.m.id)), e.sueltos.get(&a.m.id).cloned())
            };
            let en_servidor = !a.m.remoto.starts_with("local-");
            let falta = a.m.texto.is_none() && suelto.is_none() || (a.m.html.is_none() && a.m.cuerpo.html.is_some() && suelto.is_none());
            if falta && !a.pedidas && en_servidor && !pide {
                // Se pide solo una vez: si falla, queda el boton.
                a.pedidas = true;
                self.motor.pedir(a.m.cuenta, Orden::Texto(a.m.id));
            }
            let no_cabe = suelto.is_some();
            a.preparar(ui.ctx(), suelto);
            self.incrustadas(a);
            if a.detalles {
                egui::Frame::new().inner_margin(Margin::symmetric(14, 2)).show(ui, |ui| self.detalles(ui, a, no_cabe));
            }
            let Some(doc) = a.doc.clone() else {
                egui::Frame::new().inner_margin(Margin::symmetric(14, 14)).show(ui, |ui| {
                    if pide || a.espera.is_some() {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new());
                            ui.label(RichText::new(tr("Trayendo el mensaje…")).color(kit::tenue()));
                        });
                    } else {
                        ui.label(RichText::new(tr("El contenido no está en este equipo.")).color(kit::tenue()));
                        if en_servidor && kit::secundario(ui, tr("Volver a descargarlo"), true) {
                            self.motor.pedir(a.m.cuenta, Orden::Texto(a.m.id));
                        }
                    }
                });
                return;
            };
            self.franja(ui, a, &doc);
            self.invitacion(ui, a);
            let papel = a.papel.unwrap_or(doc.con_colores);
            let f = egui::Frame::new().fill(if papel { egui::Color32::WHITE } else { egui::Color32::TRANSPARENT }).corner_radius(kit::rc()).inner_margin(if papel { Margin::symmetric(12, 12) } else { Margin::symmetric(14, 4) }).outer_margin(if papel { Margin::symmetric(8, 4) } else { Margin::ZERO });
            let mut tocado = None;
            f.show(ui, |ui| {
                ui.set_width(ui.available_width());
                if doc.raiz.hijos.is_empty() {
                    kit::chico(ui, tr("Este mensaje no trae texto."));
                }
                let mut p = Pintor { m: &mut a.memoria, fotos: &mut a.fotos, papel, tocado: None, todo: false };
                p.documento(ui, &doc);
                tocado = p.tocado;
            });
            if let Some(u) = tocado {
                self.abrir_enlace(&doc, u);
            }
            self.sueltos(ui, a);
            let v = a.archivos();
            if !v.is_empty() {
                egui::Frame::new().inner_margin(Margin { left: 14, right: 14, top: 6, bottom: 12 }).show(ui, |ui| self.adjuntos(ui, &a.m, &v));
            } else {
                ui.add_space(8.0);
            }
        });
    }

    fn abrir_enlace(&mut self, doc: &Doc, u: String) {
        if let Some(r) = super::redactor::de_mailto(&u) {
            return self.escribir(r);
        }
        match engana(doc, &u) {
            Some(dice) => self.pregunta = Some(Pregunta::Enlace(dice, u)),
            None => crate::abrir(&u, ""),
        }
    }

    /// Las imagenes que vienen dentro del correo se muestran solas: no avisan a nadie.
    fn incrustadas(&self, a: &mut Abierto) {
        if a.cids.is_empty() {
            return;
        }
        for x in a.m.adjuntos.iter().filter(|x| a.cids.contains(&x.cid)) {
            if !a.fotos.falta(&x.cid) {
                continue;
            }
            match x.archivo.as_ref().and_then(|n| self.motor.al().ruta(n)).and_then(|r| std::fs::read(r).ok()) {
                Some(b) => a.fotos.poner(&x.cid, b),
                None if x.motivo.is_empty() && !self.motor.estado().pidiendo.contains(&('a', x.id)) => self.motor.pedir(a.m.cuenta, Orden::Adjunto(x.id, Como::Guardar)),
                None => {}
            }
        }
    }

    /// Las imagenes bloqueadas, el tamaño y los colores.
    fn franja(&mut self, ui: &mut Ui, a: &mut Abierto, doc: &Doc) {
        egui::Frame::new().inner_margin(Margin::symmetric(10, 0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if !doc.remotas.is_empty() && !a.fotos.permitir {
                    ui.label(RichText::new(if doc.remotas.len() == 1 { tr("1 imagen de internet bloqueada").into() } else { fmt("{} imágenes de internet bloqueadas", &[&doc.remotas.len()]) }).size(12.0).color(kit::tenue())).on_hover_text(tr("Al pedirlas, quien envió el correo puede saber que lo abriste."));
                    if iconos::liga(ui, tr("Mostrar")) {
                        a.fotos.permitir = true;
                    }
                    if !a.m.de_dir.is_empty() && iconos::liga(ui, tr("Siempre de este remitente")) {
                        self.motor.al().confiar(&a.m.de_dir, true);
                        a.fotos.permitir = true;
                    }
                }
                if !doc.espias.is_empty() {
                    ui.label(RichText::new(if doc.espias.len() == 1 { tr("1 rastreador bloqueado").into() } else { fmt("{} rastreadores bloqueados", &[&doc.espias.len()]) }).size(12.0).color(kit::tenue())).on_hover_text(format!("{}\n{}", tr("Imágenes invisibles que avisan cuando abres el correo. Vantel no las carga nunca, ni al mostrar las demás."), doc.espias.join("\n")));
                }
                if !a.m.mio {
                    if let Some(b) = super::recibido::de_cabecera(&a.m.cuerpo.baja).or_else(|| super::recibido::en_el_texto(doc)) {
                        if iconos::liga(ui, tr("Cancelar suscripción")) {
                            self.pregunta = Some(super::recibido::pregunta(&a.m, b));
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if doc.con_colores {
                        let p = a.papel.unwrap_or(true);
                        if kit::boton_icono_de(ui, if p { "luna" } else { "sol" }, if p { tr("Adaptar a los colores de Vantel") } else { tr("Ver con sus colores originales") }, false, 26.0, 14.0).clicked() {
                            a.papel = Some(!p);
                        }
                    }
                    let z = if a.memoria.zoom == 0.0 { 1.0 } else { a.memoria.zoom };
                    if iconos::boton_chico(ui, "sumar", tr("Más grande")).clicked() {
                        Pintor::cambiar_zoom(&mut a.memoria, z + 0.1);
                    }
                    if ui.add(egui::Label::new(RichText::new(format!("{:.0} %", z * 100.0)).size(11.5).color(kit::tenue())).sense(Sense::click())).on_hover_text(tr("Tamaño normal")).clicked() {
                        Pintor::cambiar_zoom(&mut a.memoria, 1.0);
                    }
                    if iconos::boton_chico(ui, "menos", tr("Más chico")).clicked() {
                        Pintor::cambiar_zoom(&mut a.memoria, z - 0.1);
                    }
                });
            });
        });
    }

    fn quien(&mut self, ui: &mut Ui, a: &mut Abierto, ultimo: bool) {
        let m = a.m.clone();
        let alto = 38.0;
        let (z, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), alto), Sense::click());
        let mut izq = ui.new_child(egui::UiBuilder::new().max_rect(z).layout(Layout::right_to_left(Align::Center)));
        izq.spacing_mut().item_spacing.x = 1.0;
        let ui2 = &mut izq;
        if a.desplegado {
            let b = iconos::boton(ui2, "puntos", tr("Más acciones"), false);
            egui::Popup::menu(&b).show(|ui| {
                if ui.button(tr("Reenviar")).clicked() {
                    self.reenviar(&m);
                    ui.close();
                }
                if ui.button(tr("Guardar el remitente en Contactos")).clicked() {
                    let r = self.motor.al().guardar_contacto(&Contacto { nombre: m.de_nombre.clone(), correo: m.de_dir.clone(), ..Default::default() });
                    self.avisar(r.map_or_else(|e| e, |_| tr("Contacto guardado.").into()), false);
                    ui.close();
                }
                if ui.button(tr("Buscar sus correos")).clicked() {
                    self.busca = format!("de:{}", m.de_dir);
                    self.releer();
                    ui.close();
                }
                if self.motor.al().confiable(&m.de_dir) && ui.button(tr("Volver a bloquear sus imágenes")).clicked() {
                    self.motor.al().confiar(&m.de_dir, false);
                    a.fotos.permitir = false;
                    ui.close();
                }
                if !m.remoto.starts_with("local-") && ui.button(tr("Eliminar solo este del servidor…")).clicked() {
                    self.pregunta = Some(Pregunta::EliminarDelServidor(vec![m.id], m.asunto.clone()));
                    ui.close();
                }
            });
            if iconos::boton(ui2, "responder_todos", tr("Responder a todos (Ctrl+Mayús+R)"), false).clicked() {
                self.responder(&m, true);
            }
            if iconos::boton(ui2, "responder", tr("Responder (Ctrl+R)"), false).clicked() {
                self.responder(&m, false);
            }
        }
        ui2.add_space(6.0);
        ui2.label(RichText::new(cuando_largo(m.fecha)).size(12.0).color(kit::tenue()));
        let hasta = ui2.min_rect().left() - 8.0;
        let p = ui.painter().with_clip_rect(egui::Rect::from_min_max(z.min, egui::pos2(hasta, z.bottom())).intersect(ui.clip_rect()));
        iconos::avatar(&p, egui::pos2(z.left() + 18.0, z.center().y), 17.0, &m.de_nombre, &m.de_dir);
        let x = z.left() + 46.0;
        // La direccion va siempre: el nombre lo elige quien escribe y puede ser el de otro.
        let nombre = if m.de_nombre.is_empty() { &m.de_dir } else { &m.de_nombre };
        let g = p.layout_job(super::lista::linea(nombre, 14.0, kit::texto(), true));
        p.galley(egui::pos2(x, z.top() + 10.0 - g.size().y / 2.0), g, kit::texto());
        let para: Vec<String> = mime::direcciones(&m.para).into_iter().chain(mime::direcciones(&m.cc)).map(|d| if d.0.is_empty() { d.1 } else { d.0 }).collect();
        let abajo = if a.desplegado { format!("{} · {}", m.de_dir, fmt("para {}", &[&para.join(", ")])) } else { m.texto.as_deref().map(mime::vista).unwrap_or_default() };
        p.text(egui::pos2(x, z.top() + 28.0), egui::Align2::LEFT_CENTER, abajo, egui::FontId::proportional(12.0), kit::tenue());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, a.desplegado, format!("{nombre} <{}>", m.de_dir)));
        let resp = resp.on_hover_text(if a.desplegado { tr("Ver los detalles") } else { tr("Abrir este mensaje") });
        if resp.clicked() {
            if !a.desplegado {
                a.desplegado = true;
            } else if ultimo || a.detalles {
                a.detalles = !a.detalles;
            } else {
                a.desplegado = false;
            }
        }
    }

    fn detalles(&self, ui: &mut Ui, a: &Abierto, no_cabe: bool) {
        let m = &a.m;
        let en_servidor = !m.remoto.starts_with("local-");
        egui::Grid::new(("detalles", m.id)).num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
            for (k, v) in [(tr("De"), if m.de_nombre.is_empty() { m.de_dir.clone() } else { format!("{} <{}>", m.de_nombre, m.de_dir) }), (tr("Para"), m.para.clone()), (tr("Copia"), m.cc.clone()), (tr("Copia oculta"), m.cco.clone()), (tr("Responder a"), m.responder_a.clone()), (tr("Fecha"), cuando_largo(m.fecha)), (tr("Tamaño"), if m.tam > 0 { tamano(m.tam) } else { String::new() }), (tr("Recordatorio"), if m.recordar > 0 { cuando_largo(m.recordar) } else { String::new() }), (tr("Cuenta"), self.cuenta(m.cuenta).map(|c| c.direccion.clone()).unwrap_or_default())] {
                if !v.is_empty() {
                    ui.label(RichText::new(k).size(12.0).color(kit::tenue()));
                    ui.add(egui::Label::new(RichText::new(v).size(12.0).color(kit::texto())).wrap());
                    ui.end_row();
                }
            }
        });
        kit::chico(ui, match (en_servidor, m.texto.is_some()) {
            (true, true) => tr("Copia en este equipo · original en el servidor"),
            (true, false) => tr("Solo en el servidor"),
            (false, _) => tr("Solo en este equipo: ya no está en el servidor"),
        });
        if no_cabe {
            ui.label(RichText::new(tr("No cabe en tus límites: se muestra, pero no queda guardado.")).size(12.0).color(kit::aviso()));
        }
        ui.add_space(6.0);
    }

    fn adjuntos(&self, ui: &mut Ui, m: &Mensaje, v: &[&Adjunto]) {
        ui.horizontal(|ui| {
            iconos::ver(ui, "clip", 14.0, kit::tenue());
            ui.label(RichText::new(if v.len() == 1 { tr("1 adjunto").into() } else { fmt("{} adjuntos", &[&v.len()]) }).size(12.5).color(kit::tenue()));
            if v.len() > 1 && iconos::liga(ui, tr("Guardar todos…")) {
                if let Some(d) = elegir_carpeta() {
                    self.motor.pedir(m.cuenta, Orden::Adjuntos(m.id, d));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for a in v {
                let pide = self.motor.estado().pidiendo.contains(&('a', a.id));
                let malo = mime::peligroso(&a.nombre);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(236.0, 46.0), Sense::click());
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                p.rect(r, kit::rc(), if resp.hovered() { kit::mezcla(kit::tarjeta(), kit::texto(), 0.08) } else { kit::tarjeta() }, Stroke::new(1.0, if malo { kit::aviso() } else { kit::borde() }), egui::StrokeKind::Inside);
                let (ext, col) = tipo_visible(&a.nombre);
                let q = egui::Rect::from_min_size(r.min + Vec2::new(8.0, 8.0), Vec2::splat(30.0));
                p.rect_filled(q, CornerRadius::same(6), kit::mezcla(kit::tarjeta(), col, 0.28));
                p.text(q.center(), egui::Align2::CENTER_CENTER, ext, egui::FontId::proportional(9.5), kit::mezcla(col, kit::texto(), 0.5));
                let t = p.with_clip_rect(egui::Rect::from_min_max(r.min, r.max - Vec2::new(34.0, 0.0)).intersect(p.clip_rect()));
                t.text(egui::pos2(r.left() + 46.0, r.top() + 16.0), egui::Align2::LEFT_CENTER, &a.nombre, egui::FontId::proportional(12.5), kit::texto());
                let abajo = if malo { tr("Puede ejecutar programas").to_string() } else if !a.motivo.is_empty() && a.archivo.is_none() { tr("No se descargó").into() } else { format!("{}{}", if a.tam > 0 { tamano(a.tam) } else { "?".into() }, if a.archivo.is_some() { format!(" · {}", tr("en este equipo")) } else { String::new() }) };
                t.text(egui::pos2(r.left() + 46.0, r.top() + 32.0), egui::Align2::LEFT_CENTER, abajo, egui::FontId::proportional(11.0), if malo { kit::aviso() } else { kit::tenue() });
                let mut h = ui.new_child(egui::UiBuilder::new().id_salt(a.id).max_rect(r.shrink(6.0)).layout(Layout::right_to_left(Align::Center)));
                let pedir = |c| self.motor.pedir(m.cuenta, Orden::Adjunto(a.id, c));
                if pide {
                    h.add(egui::Spinner::new().size(16.0));
                } else {
                    let b = iconos::boton_chico(&mut h, "puntos", tr("Más acciones"));
                    egui::Popup::menu(&b).show(|ui| {
                        if !malo && ui.button(tr("Abrir una copia")).clicked() {
                            pedir(Como::Abrir);
                            ui.close();
                        }
                        if ui.button(tr("Guardar como…")).clicked() {
                            if let Some(d) = guardar_como(&a.nombre) {
                                pedir(Como::Exportar(d));
                            }
                            ui.close();
                        }
                        // La copia aun no existe: se ofrece lo que sirve para un archivo con ese nombre. A otro
                        // correo no, para eso esta Reenviar.
                        if !malo {
                            ui.menu_button(tr("Enviar a…"), |ui| {
                                for (d, n) in crate::enviar::para_nombre(&a.nombre) {
                                    if ui.button(n).clicked() {
                                        pedir(Como::Enviar(d));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if !a.descarga && ui.button(tr("Guardar en Descargas de Mail")).clicked() {
                            pedir(Como::Descargas);
                            ui.close();
                        }
                    });
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &a.nombre));
                let resp = resp.on_hover_text(if a.motivo.is_empty() { a.nombre.clone() } else { format!("{}\n{}", a.nombre, a.motivo) });
                if resp.clicked() && !pide {
                    if malo {
                        if let Some(d) = guardar_como(&a.nombre) {
                            pedir(Como::Exportar(d));
                        }
                    } else {
                        pedir(Como::Abrir);
                    }
                }
            }
        });
    }

    pub(super) fn responder_abierto(&mut self, todos: bool) {
        if let Some(m) = self.hilo.last().map(|a| a.m.clone()) {
            self.responder(&m, todos);
        }
    }

    fn imprimir(&mut self, ctx: &egui::Context) {
        let Some(a) = self.hilo.iter().rev().find(|a| a.desplegado && a.doc.is_some()).or(self.hilo.last()) else { return };
        let Some(doc) = a.doc.clone() else { return };
        let dentro: Vec<(String, Vec<u8>)> = a.m.adjuntos.iter().filter(|x| a.cids.contains(&x.cid)).filter_map(|x| Some((x.cid.clone(), std::fs::read(self.motor.al().ruta(x.archivo.as_ref()?)?).ok()?))).collect();
        let hoja = impresion::Hoja { asunto: a.m.asunto.clone(), lineas: vec![format!("{}: {} <{}>", tr("De"), a.m.de_nombre, a.m.de_dir), format!("{}: {}", tr("Para"), a.m.para), format!("{}: {}", tr("Fecha"), cuando_largo(a.m.fecha))], doc, dentro, imagenes: a.fotos.permitir };
        let motor = self.motor.clone();
        let fuentes = ctx.fonts(|f| f.definitions().clone());
        if let Some(i) = impresion::elegir() {
            std::thread::spawn(move || match i.imprimir(&hoja, fuentes) {
                Ok(n) => motor.aviso(fmt("Enviado a la impresora ({} páginas)", &[&n]), false),
                Err(e) => motor.aviso(e, true),
            });
        }
        self.avisos.retain(|a| a.0 <= Instant::now());
    }
}

/// Las letras y el color del tipo de archivo.
pub fn tipo_visible(n: &str) -> (String, egui::Color32) {
    let e = n.rsplit_once('.').map(|x| x.1.to_uppercase()).filter(|e| e.len() <= 4).unwrap_or_else(|| "···".into());
    let k = match e.as_str() {
        "PDF" => 6,
        "DOC" | "DOCX" | "ODT" | "TXT" | "RTF" => 0,
        "XLS" | "XLSX" | "CSV" | "ODS" => 2,
        "PPT" | "PPTX" | "ODP" => 3,
        "PNG" | "JPG" | "JPEG" | "GIF" | "WEBP" | "HEIC" => 4,
        "ZIP" | "RAR" | "7Z" => 1,
        _ => 7,
    };
    (e, iconos::tono8(k))
}

pub fn guardar_como(nombre: &str) -> Option<std::path::PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetFileName(&HSTRING::from(super::almacen::nombre_seguro(nombre)));
        d.Show(kit::mi_ventana().unwrap_or_default()).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}

/// Archivos (o una carpeta) elegidos con la ventana de Windows.
fn elegir(carpeta: bool) -> Vec<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    let mut v = Vec::new();
    let _ = (|| unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | if carpeta { FOS_PICKFOLDERS } else { FOS_ALLOWMULTISELECT })?;
        d.Show(kit::mi_ventana().unwrap_or_default())?;
        let l = d.GetResults()?;
        for i in 0..l.GetCount()? {
            let p = l.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            v.extend(p.to_string().ok());
            CoTaskMemFree(Some(p.0 as _));
        }
        windows::core::Result::Ok(())
    })();
    v
}
pub fn elegir_archivos() -> Vec<String> {
    elegir(false)
}
fn elegir_carpeta() -> Option<std::path::PathBuf> {
    elegir(true).pop().map(Into::into)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn enlaces_tramposos() {
        let d = html::leer("<a href='https://malo.ru/x'>www.banco.cl</a> <a href='https://login.banco.cl/a'>banco.cl</a> <a href='https://t.co/1'>Ver oferta</a> <a href='https://clic.x.cl/z'>ana@y.cl</a>");
        assert_eq!(engana(&d, "https://malo.ru/x").as_deref(), Some("www.banco.cl"));
        for bueno in ["https://login.banco.cl/a", "https://t.co/1", "https://clic.x.cl/z"] {
            assert_eq!(engana(&d, bueno), None, "{bueno}");
        }
    }

    #[test]
    fn texto_sin_diseno() {
        let h = texto_a_html("Hola <b>\nmira https://x.cl/a?b=1&c=2.\n\n> cita\n>> otra\nfin");
        assert!(h.contains("Hola &lt;b&gt;") && h.contains("<a href=\"https://x.cl/a?b=1&amp;c=2\">") && h.contains("</a>."), "{h}");
        assert_eq!((h.matches("<blockquote>").count(), h.matches("</blockquote>").count()), (2, 2));
    }
}

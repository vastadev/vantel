//! Los ajustes de Mail: cuentas, lectura, avisos, firmas, plantillas, reglas y almacenamiento.

use std::collections::HashMap;

use eframe::egui;
use egui::{Align, Layout, RichText, Ui, Vec2};

use super::editor::Editor;
use super::filtros::{Accion, Campo, Condicion, Regla};
use super::modelo::*;
use super::motor::{Motor, Orden};
use super::{iconos, App, Vista};
use crate::ajustes::interruptor;
use crate::i18n::{fmt, tr};
use crate::kit;

/// Segundos para arrepentirse de un envio.
pub const ESPERAS: [u32; 6] = [0, 10, 20, 30, 60, 300];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pagina {
    Cuentas,
    General,
    Avisos,
    Firmas,
    Plantillas,
    Reglas,
    Almacen,
}

#[derive(Default)]
pub struct Opciones {
    firmas: Option<Vec<Firma>>,
    plantillas: Option<Vec<Plantilla>>,
    filtros: Option<Vec<Regla>>,
    firma: Option<Firma>,
    plantilla: Option<Plantilla>,
    regla: Option<Regla>,
    editor: Editor,
    logos: HashMap<(i64, usize), Option<egui::TextureHandle>>,
}

impl Opciones {
    pub fn firmas(&mut self, m: &Motor) -> &[Firma] {
        self.firmas.get_or_insert_with(|| m.al().firmas())
    }
    pub fn plantillas(&mut self, m: &Motor) -> &[Plantilla] {
        self.plantillas.get_or_insert_with(|| m.al().plantillas())
    }
    fn filtros(&mut self, m: &Motor) -> &[Regla] {
        self.filtros.get_or_insert_with(|| m.al().filtros())
    }
    fn logo(&mut self, ctx: &egui::Context, f: &Firma) -> Option<egui::TextureHandle> {
        self.logos
            .entry((f.id, f.imagen.len()))
            .or_insert_with(|| {
                let m = crate::imagenes::mini_de_bytes(&f.imagen, 640)?;
                Some(ctx.load_texture("firma", egui::ColorImage::from_rgba_premultiplied([m.w, m.h], &m.px), egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

/// Como se vera la firma debajo del correo.
pub fn ver_firma(ui: &mut Ui, f: &Firma, o: &mut Opciones) {
    if !f.cuerpo.vacio() {
        let mut p = super::html::Doc::default();
        // Firmas cortas: se leen en el momento.
        if f.cuerpo.texto.len() < 4000 {
            p = super::html::leer(&f.cuerpo.a_html());
        }
        let mut m = super::pintar_html::Memoria { citas: true, ..Default::default() };
        let mut fotos = super::fotos::Fotos::nuevas(ui.ctx(), false);
        super::pintar_html::Pintor { m: &mut m, fotos: &mut fotos, papel: false, tocado: None, todo: true }.documento(ui, &p);
    }
    if !f.imagen.is_empty() {
        if let Some(t) = o.logo(ui.ctx(), f) {
            let s = t.size_vec2();
            let k = (320.0 / s.x).min(1.0);
            ui.add(egui::Image::new((t.id(), s * k)));
        }
    }
}

impl App {
    pub(super) fn ver_opciones(&mut self, ui: &mut Ui, p: Pagina) {
        let mut ir = None;
        egui::Panel::left("opciones").exact_size(224.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 14))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(tr("Ajustes de Mail")).size(16.0).strong().color(kit::texto()));
            ui.add_space(6.0);
            for (x, i, n) in [(Pagina::Cuentas, "sobre", tr("Cuentas")), (Pagina::General, "deslizadores", tr("Lectura y envío")), (Pagina::Avisos, "campana", tr("Avisos")), (Pagina::Firmas, "lapiz", tr("Firmas")), (Pagina::Plantillas, "nota", tr("Plantillas")), (Pagina::Reglas, "embudo", tr("Reglas")), (Pagina::Almacen, "base_datos", tr("Almacenamiento"))] {
                if iconos::entrada_color(ui, i, n, None, p == x, 0.0, None).clicked() {
                    ir = Some(x);
                }
            }
        });
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| match p {
            Pagina::Cuentas => self.ver_cuentas(ui),
            Pagina::Almacen => self.almacenamiento(ui),
            _ => {
                egui::ScrollArea::vertical().id_salt(("opciones", p as u8)).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width((ui.available_width() - 12.0).min(860.0));
                    match p {
                        Pagina::General => self.generales(ui),
                        Pagina::Avisos => self.avisos_de_windows(ui),
                        Pagina::Firmas => self.ver_firmas(ui),
                        Pagina::Plantillas => self.ver_plantillas(ui),
                        _ => self.ver_reglas(ui),
                    }
                });
            }
        });
        if let Some(x) = ir {
            self.opciones.firma = None;
            self.opciones.plantilla = None;
            self.opciones.regla = None;
            self.ir(Vista::Opciones(x));
        }
    }

    fn generales(&mut self, ui: &mut Ui) {
        kit::titulo(ui, tr("Lectura y envío"), "");
        let mut a = self.ajustes.clone();
        kit::caja(ui, |ui| {
            kit::opcion(ui, tr("Agrupar en conversaciones"), tr("Las respuestas se leen juntas, de la más antigua a la más nueva."), |ui| { interruptor(ui, &mut a.hilos); });
            kit::opcion(ui, tr("Vista"), "", |ui| {
                kit::segmentos_de(ui, &mut a.disposicion, &[(Disposicion::Dividida, tr("Dividida")), (Disposicion::Lista, tr("Lista")), (Disposicion::Lectura, tr("Lectura"))], 300.0);
            });
            kit::opcion(ui, tr("Mostrar siempre las imágenes de internet"), tr("Apagado es más privado: al pedirlas, quien envió el correo puede saber que lo abriste y desde dónde."), |ui| { interruptor(ui, &mut a.imagenes); });
        });
        kit::caja(ui, |ui| {
            kit::opcion(ui, tr("Tiempo para deshacer un envío"), tr("El correo espera este tiempo antes de salir. Mientras tanto lo puedes deshacer."), |ui| {
                let n = |s: u32| if s == 0 { tr("Instantáneo").to_string() } else if s < 60 { format!("{s} s") } else { fmt("{} min", &[&(s / 60)]) };
                egui::ComboBox::from_id_salt("deshacer").width(130.0).selected_text(n(a.deshacer)).show_ui(ui, |ui| {
                    for s in ESPERAS {
                        ui.selectable_value(&mut a.deshacer, s, n(s));
                    }
                });
            });
            kit::opcion(ui, tr("Revisar con Mail cerrado"), tr("Una tarea de Windows abre Mail sin ventana cada cierto tiempo, revisa, avisa y termina. Entre medio no usa memoria."), |ui| {
                egui::ComboBox::from_id_salt("fondo").selected_text(if a.fondo == 0 { tr("No").to_string() } else { fmt("Cada {} min", &[&a.fondo]) }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut a.fondo, 0, tr("No"));
                    for m in [10, 15, 30, 60] {
                        ui.selectable_value(&mut a.fondo, m, fmt("Cada {} min", &[&m]));
                    }
                });
            });
        });
        let v = self.motor.al().confiables();
        if !v.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Remitentes con imágenes permitidas")).size(15.0).strong().color(kit::texto()));
            ui.horizontal_wrapped(|ui| {
                for d in v {
                    if ui.button(format!("{d}  ✕")).on_hover_text(tr("Volver a bloquear sus imágenes")).clicked() {
                        self.motor.al().confiar(&d, false);
                    }
                }
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Atajos del teclado")).size(15.0).strong().color(kit::texto()));
        kit::caja(ui, |ui| {
            egui::Grid::new("atajos").num_columns(4).spacing([18.0, 6.0]).show(ui, |ui| {
                for (i, (k, t)) in [("Ctrl+N", tr("Redactar")), ("Ctrl+R", tr("Responder")), (tr("Ctrl+Mayús+R"), tr("Responder a todos")), ("Ctrl+Enter", tr("Enviar")), ("Ctrl+F", tr("Buscar")), ("F5", tr("Revisar ahora")), ("↑  ↓", tr("Cambiar de mensaje")), ("E", tr("Archivar")), (tr("Supr"), tr("Mover a la papelera")), ("U", tr("Marcar como leído o no leído")), ("S", tr("Importante")), ("P", tr("Pendiente")), ("Ctrl+A", tr("Elegir todos")), ("Ctrl+Z", tr("Deshacer"))].into_iter().enumerate() {
                    ui.label(RichText::new(k).strong().color(kit::texto()));
                    ui.label(RichText::new(t).color(kit::tenue()));
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
        self.poner_ajustes(a);
    }
    fn poner_ajustes(&mut self, a: Ajustes) {
        if a != self.ajustes {
            let releer = a.hilos != self.ajustes.hilos;
            self.ajustes = a;
            self.guardar_ajustes();
            if releer {
                self.releer();
            }
        }
    }

    fn avisos_de_windows(&mut self, ui: &mut Ui) {
        kit::titulo(ui, tr("Avisos"), "");
        let mut a = self.ajustes.clone();
        let v = &mut a.avisos;
        kit::caja(ui, |ui| {
            kit::opcion(ui, tr("Avisar cuando llega un correo"), tr("Con Mail cerrado también, si activas «Revisar con Mail cerrado»."), |ui| { interruptor(ui, &mut v.activos); });
            ui.add_enabled_ui(v.activos, |ui| {
                kit::opcion(ui, tr("Mostrar quién escribe y el asunto"), tr("Apagado, el aviso solo dice que hay correo nuevo."), |ui| { interruptor(ui, &mut v.previa); });
                kit::opcion(ui, tr("Solo los importantes"), "", |ui| { interruptor(ui, &mut v.solo_importantes); });
                kit::opcion(ui, tr("Solo de mis contactos favoritos"), "", |ui| { interruptor(ui, &mut v.solo_favoritos); });
                kit::opcion(ui, tr("Horario silencioso"), tr("En esas horas no aparece ningún aviso."), |ui| {
                    interruptor(ui, &mut v.silencio);
                    if v.silencio {
                        ui.add(egui::DragValue::new(&mut v.hasta).range(0..=23).suffix(":00").speed(0.1));
                        ui.label(tr("a"));
                        ui.add(egui::DragValue::new(&mut v.desde).range(0..=23).suffix(":00").speed(0.1));
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Por cuenta y carpeta")).size(15.0).strong().color(kit::texto()));
        for c in self.cuentas.clone() {
            kit::caja(ui, |ui| {
                let mut si = c.pref.avisar;
                kit::opcion(ui, &c.direccion, "", |ui| { interruptor(ui, &mut si); });
                if si != c.pref.avisar {
                    self.guardar_pref(&c, |p| p.avisar = si);
                }
                if si {
                    egui::CollapsingHeader::new(RichText::new(tr("Carpetas")).size(12.5).color(kit::tenue())).id_salt(("avisos", c.id)).show(ui, |ui| {
                        for x in self.carpetas.iter().filter(|x| x.cuenta == c.id && matches!(x.tipo, Tipo::Entrada | Tipo::Otra | Tipo::Archivados)) {
                            let base = x.tipo == Tipo::Entrada;
                            let mut si = v.carpetas.get(&x.id).copied().unwrap_or(base);
                            if crate::kit::marca(ui, &mut si, if base { tr("Bandeja de entrada") } else { &x.nombre }).changed() {
                                if si == base { v.carpetas.remove(&x.id) } else { v.carpetas.insert(x.id, si) };
                            }
                        }
                    });
                }
            });
        }
        self.poner_ajustes(a);
    }
    pub(super) fn guardar_pref(&mut self, c: &Cuenta, f: impl FnOnce(&mut Preferencias)) {
        let mut c = c.clone();
        f(&mut c.pref);
        let r = self.motor.al().guardar_cuenta(&c, None);
        if let Err(e) = r {
            self.avisar(e, true);
        }
        self.motor.cambio();
    }

    // ------------------------------------------------------------------------------------ firmas

    fn ver_firmas(&mut self, ui: &mut Ui) {
        if let Some(mut f) = self.opciones.firma.take() {
            let mut fin = false;
            kit::titulo(ui, if f.id == 0 { tr("Firma nueva") } else { tr("Editar la firma") }, "");
            kit::rotulo(ui, tr("Nombre"));
            kit::buscar(ui, &mut f.nombre, tr("Por ejemplo: Trabajo"), 300.0);
            kit::rotulo(ui, tr("Cuenta"));
            egui::ComboBox::from_id_salt("firma_cuenta").width(300.0).selected_text(self.cuenta(f.cuenta).map_or(tr("Todas las cuentas"), |c| &c.direccion)).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.cuenta, 0, tr("Todas las cuentas"));
                for c in &self.cuentas {
                    ui.selectable_value(&mut f.cuenta, c.id, &c.direccion);
                }
            });
            kit::caja(ui, |ui| {
                let e = &mut self.opciones.editor;
                e.barra(ui, &mut f.cuerpo);
                e.ver(ui, &mut f.cuerpo, "firma", tr("Tu nombre, cargo, teléfono…"), 5);
            });
            ui.horizontal(|ui| {
                if kit::secundario(ui, if f.imagen.is_empty() { tr("Agregar un logo…") } else { tr("Cambiar el logo…") }, true) {
                    if let Some(a) = super::lector::elegir_archivos().into_iter().next() {
                        let b = std::fs::read(&a).unwrap_or_default();
                        let es = b.starts_with(&[0x89, b'P']) || b.starts_with(b"GIF") || b.starts_with(&[0xff, 0xd8]);
                        if !es {
                            self.avisar(tr("El logo tiene que ser PNG, JPG o GIF."), true);
                        } else if b.len() > 500 << 10 {
                            self.avisar(tr("Esa imagen pesa más de 500 KB: iría en cada correo. Elige una más liviana."), true);
                        } else {
                            f.imagen = b;
                        }
                    }
                }
                if !f.imagen.is_empty() && kit::secundario(ui, tr("Quitar el logo"), true) {
                    f.imagen.clear();
                }
            });
            if !f.imagen.is_empty() {
                kit::rotulo(ui, tr("El logo abre (opcional)"));
                kit::buscar(ui, &mut f.enlace, "https://…", 300.0);
                let x = Firma { cuerpo: Default::default(), ..f.clone() };
                ver_firma(ui, &x, &mut self.opciones);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if kit::primario(ui, tr("Guardar"), !f.nombre.trim().is_empty() && (!f.cuerpo.vacio() || !f.imagen.is_empty())) {
                    f.enlace = super::rico::completar_enlace(&f.enlace).unwrap_or_default();
                    let nueva = f.id == 0;
                    let r = self.motor.al().guardar_firma(&f);
                    match r {
                        Ok(id) => {
                            // La primera firma de una cuenta se usa sola: para eso se creo.
                            for c in self.cuentas.clone().iter().filter(|c| nueva && (f.cuenta == 0 || f.cuenta == c.id) && c.pref.firma_nuevo == 0) {
                                self.guardar_pref(c, |p| (p.firma_nuevo, p.firma_respuesta) = (id, id));
                            }
                        }
                        Err(e) => self.avisar(e, true),
                    }
                    self.opciones.firmas = None;
                    fin = true;
                }
                fin |= kit::secundario(ui, tr("Cancelar"), true);
            });
            if !fin {
                self.opciones.firma = Some(f);
            }
            return;
        }
        self.encabezado(ui, tr("Firmas"), tr("Firma nueva"), |s| {
            s.opciones.firma = Some(Firma::default());
            s.opciones.editor = Editor::default();
        });
        let firmas = self.opciones.firmas(&self.motor).to_vec();
        if firmas.is_empty() {
            kit::chico(ui, tr("Una firma puede tener texto con formato, enlaces y un logo. Puedes tener varias por cuenta."));
        }
        for f in &firmas {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&f.nombre).strong().color(kit::texto()));
                    kit::chico(ui, self.cuenta(f.cuenta).map_or(tr("Todas las cuentas").to_string(), |c| c.direccion.clone()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if iconos::boton(ui, "basura", tr("Borrar"), false).clicked() {
                            self.motor.al().quitar("firmas", f.id);
                            self.opciones.firmas = None;
                        }
                        if iconos::boton(ui, "lapiz", tr("Editar"), false).clicked() {
                            self.opciones.firma = Some(f.clone());
                            self.opciones.editor = Editor::default();
                        }
                    });
                });
                ver_firma(ui, f, &mut self.opciones);
            });
        }
        if firmas.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Cuál usar")).size(15.0).strong().color(kit::texto()));
        for c in self.cuentas.clone() {
            kit::caja(ui, |ui| {
                ui.label(RichText::new(&c.direccion).color(kit::texto()));
                let (mut a, mut b) = (c.pref.firma_nuevo, c.pref.firma_respuesta);
                for (n, v) in [(tr("En correos nuevos"), &mut a), (tr("Al responder y reenviar"), &mut b)] {
                    kit::opcion(ui, n, "", |ui| {
                        egui::ComboBox::from_id_salt((n, c.id)).selected_text(firmas.iter().find(|f| f.id == *v).map_or(tr("Sin firma"), |f| &f.nombre)).show_ui(ui, |ui| {
                            ui.selectable_value(v, 0, tr("Sin firma"));
                            for f in firmas.iter().filter(|f| f.cuenta == 0 || f.cuenta == c.id) {
                                ui.selectable_value(v, f.id, &f.nombre);
                            }
                        });
                    });
                }
                if (a, b) != (c.pref.firma_nuevo, c.pref.firma_respuesta) {
                    self.guardar_pref(&c, |p| (p.firma_nuevo, p.firma_respuesta) = (a, b));
                }
            });
        }
    }
    fn encabezado(&mut self, ui: &mut Ui, t: &str, boton: &str, f: impl FnOnce(&mut Self)) {
        let mut si = false;
        ui.horizontal(|ui| {
            kit::titulo(ui, t, "");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| si = kit::primario(ui, boton, true));
        });
        ui.add_space(4.0);
        if si {
            f(self);
        }
    }

    // -------------------------------------------------------------------------------- plantillas

    fn ver_plantillas(&mut self, ui: &mut Ui) {
        if let Some(mut p) = self.opciones.plantilla.take() {
            let mut fin = false;
            kit::titulo(ui, if p.id == 0 { tr("Plantilla nueva") } else { tr("Editar la plantilla") }, "");
            kit::rotulo(ui, tr("Nombre"));
            kit::buscar(ui, &mut p.nombre, tr("Por ejemplo: Cotización"), 300.0);
            kit::rotulo(ui, tr("Asunto (opcional)"));
            kit::buscar(ui, &mut p.asunto, "", 480.0);
            ui.horizontal(|ui| {
                kit::chico(ui, tr("Datos que se completan solos:"));
                for d in ["{{nombre}}", "{{empresa}}", "{{fecha}}", "{{correo}}"] {
                    if ui.small_button(d).clicked() {
                        self.opciones.editor.insertar(&mut p.cuerpo, &super::rico::Rico::de_texto(d));
                    }
                }
            });
            kit::caja(ui, |ui| {
                let e = &mut self.opciones.editor;
                e.barra(ui, &mut p.cuerpo);
                e.ver(ui, &mut p.cuerpo, "plantilla", tr("Hola {{nombre}}:"), 9);
            });
            crate::kit::marca(ui, &mut p.rapida, tr("Respuesta rápida: aparece como botón debajo de cada correo"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if kit::primario(ui, tr("Guardar"), !p.nombre.trim().is_empty() && !p.cuerpo.vacio()) {
                    let r = self.motor.al().guardar_plantilla(&p);
                    if let Err(e) = r {
                        self.avisar(e, true);
                    }
                    self.opciones.plantillas = None;
                    fin = true;
                }
                fin |= kit::secundario(ui, tr("Cancelar"), true);
            });
            if !fin {
                self.opciones.plantilla = Some(p);
            }
            return;
        }
        self.encabezado(ui, tr("Plantillas"), tr("Plantilla nueva"), |s| {
            s.opciones.plantilla = Some(Plantilla::default());
            s.opciones.editor = Editor::default();
        });
        let v = self.opciones.plantillas(&self.motor).to_vec();
        if v.is_empty() {
            kit::chico(ui, tr("Guarda textos que escribes seguido y ponlos con dos clics al redactar."));
        }
        for p in v {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&p.nombre).strong().color(kit::texto()));
                    if p.rapida {
                        ui.label(RichText::new(tr("Respuesta rápida")).size(11.5).color(kit::tinta_acento()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if iconos::boton(ui, "basura", tr("Borrar"), false).clicked() {
                            self.motor.al().quitar("plantillas", p.id);
                            self.opciones.plantillas = None;
                        }
                        if iconos::boton(ui, "lapiz", tr("Editar"), false).clicked() {
                            self.opciones.plantilla = Some(p.clone());
                            self.opciones.editor = Editor::default();
                        }
                    });
                });
                kit::truncado(ui, RichText::new(super::mime::vista(&p.cuerpo.texto)).size(12.0).color(kit::tenue()));
            });
        }
    }

    // ------------------------------------------------------------------------------------ reglas

    fn ver_reglas(&mut self, ui: &mut Ui) {
        if let Some(r) = self.opciones.regla.take() {
            return self.editar_regla(ui, r);
        }
        self.encabezado(ui, tr("Reglas"), tr("Regla nueva"), |s| s.opciones.regla = Some(Regla { activa: true, condiciones: vec![Condicion::default()], ..Default::default() }));
        kit::chico(ui, tr("Son de este equipo: se aplican en orden cuando Mail recibe un correo. Las que tengas en la página de tu proveedor funcionan aparte y Mail no las cambia."));
        let v = self.opciones.filtros(&self.motor).to_vec();
        for r in &v {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut si = r.activa;
                    interruptor(ui, &mut si);
                    if si != r.activa {
                        let _ = self.motor.al().guardar_filtro(&Regla { activa: si, ..r.clone() });
                        self.opciones.filtros = None;
                    }
                    ui.label(RichText::new(&r.nombre).strong().color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if iconos::boton(ui, "basura", tr("Borrar"), false).clicked() {
                            self.motor.al().quitar("filtros", r.id);
                            self.opciones.filtros = None;
                        }
                        if iconos::boton(ui, "lapiz", tr("Editar"), false).clicked() {
                            self.opciones.regla = Some(r.clone());
                        }
                    });
                });
                kit::chico(ui, resumen(r));
            });
        }
        if !v.is_empty() && kit::secundario(ui, tr("Aplicar ahora a la bandeja de entrada"), !self.motor.estado().pidiendo.contains(&('r', 0))) {
            for c in &self.cuentas {
                self.motor.pedir(c.id, Orden::Reglas);
            }
        }
    }

    fn editar_regla(&mut self, ui: &mut Ui, mut r: Regla) {
        kit::titulo(ui, if r.id == 0 { tr("Regla nueva") } else { tr("Editar la regla") }, "");
        kit::rotulo(ui, tr("Nombre"));
        kit::buscar(ui, &mut r.nombre, tr("Por ejemplo: Boletas"), 300.0);
        kit::rotulo(ui, tr("Cuenta"));
        egui::ComboBox::from_id_salt("regla_cuenta").width(300.0).selected_text(self.cuenta(r.cuenta).map_or(tr("Todas las cuentas"), |c| &c.direccion)).show_ui(ui, |ui| {
            ui.selectable_value(&mut r.cuenta, 0, tr("Todas las cuentas"));
            for c in &self.cuentas {
                ui.selectable_value(&mut r.cuenta, c.id, &c.direccion);
            }
        });
        kit::caja(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Si se cumple")).strong().color(kit::texto()));
                kit::segmentos_de(ui, &mut r.alguna, &[(false, tr("todo")), (true, tr("algo de esto"))], 220.0);
            });
            let mut quitar = None;
            let varias = r.condiciones.len() > 1;
            for (i, c) in r.condiciones.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let antes = c.campo;
                    egui::ComboBox::from_id_salt(("campo", i)).width(170.0).selected_text(c.campo.nombre()).show_ui(ui, |ui| {
                        for x in Campo::TODOS {
                            ui.selectable_value(&mut c.campo, x, x.nombre());
                        }
                    });
                    if antes != c.campo && !c.campo.modos().contains(&c.modo) {
                        c.modo = c.campo.modos()[0];
                    }
                    egui::ComboBox::from_id_salt(("modo", i)).width(120.0).selected_text(c.modo.nombre()).show_ui(ui, |ui| {
                        for m in c.campo.modos() {
                            ui.selectable_value(&mut c.modo, *m, m.nombre());
                        }
                    });
                    if !matches!(c.campo, Campo::Adjuntos | Campo::Importante) {
                        kit::buscar(ui, &mut c.valor, "", 220.0);
                    }
                    if varias && iconos::boton_chico(ui, "quitar", tr("Quitar")).clicked() {
                        quitar = Some(i);
                    }
                });
            }
            if let Some(i) = quitar {
                r.condiciones.remove(i);
            }
            if ui.link(tr("Agregar condición")).clicked() {
                r.condiciones.push(Condicion::default());
            }
        });
        kit::caja(ui, |ui| {
            ui.label(RichText::new(tr("Entonces")).strong().color(kit::texto()));
            let mut quitar = None;
            let mut nombres: Vec<String> = self.carpetas.iter().filter(|c| c.tipo == Tipo::Otra && (r.cuenta == 0 || r.cuenta == c.cuenta)).map(|c| c.nombre.clone()).collect();
            nombres.sort();
            nombres.dedup();
            for (i, a) in r.acciones.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(a.nombre()).color(kit::texto()));
                    match a {
                        Accion::Mover(n) => {
                            egui::ComboBox::from_id_salt(("mover", i)).width(200.0).selected_text(if n.is_empty() { tr("Elige una carpeta").to_string() } else { n.clone() }).show_ui(ui, |ui| {
                                for x in &nombres {
                                    ui.selectable_value(n, x.clone(), x);
                                }
                            });
                        }
                        Accion::Etiqueta(n) => {
                            kit::buscar(ui, n, tr("Nombre de la etiqueta"), 200.0);
                        }
                        _ => {}
                    }
                    if iconos::boton_chico(ui, "quitar", tr("Quitar")).clicked() {
                        quitar = Some(i);
                    }
                });
            }
            if let Some(i) = quitar {
                r.acciones.remove(i);
            }
            ui.menu_button(tr("Agregar acción"), |ui| {
                for a in Accion::todas() {
                    if !r.acciones.iter().any(|x| x.nombre() == a.nombre()) && ui.button(a.nombre()).clicked() {
                        r.acciones.push(a);
                        ui.close();
                    }
                }
            });
            ui.add_space(4.0);
            crate::kit::marca(ui, &mut r.ultima, tr("Si se cumple, no mirar las reglas de más abajo"));
        });
        let mut fin = false;
        ui.horizontal(|ui| {
            if kit::primario(ui, tr("Guardar"), r.completa()) {
                let h = self.motor.al().guardar_filtro(&r);
                if let Err(e) = h {
                    self.avisar(e, true);
                }
                self.opciones.filtros = None;
                fin = true;
            }
            fin |= kit::secundario(ui, tr("Cancelar"), true);
        });
        ui.allocate_space(Vec2::new(0.0, 20.0));
        if !fin {
            self.opciones.regla = Some(r);
        }
    }
}

/// «Si Remitente contiene «tienda» → Archivar, Marcar como leído».
fn resumen(r: &Regla) -> String {
    let c: Vec<String> = r.condiciones.iter().map(|c| format!("{} {}{}", c.campo.nombre(), c.modo.nombre(), if c.valor.is_empty() { String::new() } else { format!(" «{}»", c.valor) })).collect();
    let a: Vec<String> = r.acciones.iter().map(|a| match a { Accion::Mover(n) | Accion::Etiqueta(n) => format!("{} «{n}»", a.nombre()), a => a.nombre().into() }).collect();
    format!("{} → {}", c.join(if r.alguna { " / " } else { " + " }), a.join(", "))
}

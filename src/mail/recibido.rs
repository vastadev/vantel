//! Lo que un correo ofrece ademas de leerse: contestar una invitacion, darse de baja de una lista y
//! abrir un .eml suelto.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui::{Margin, RichText, Ui, Vec2};

use super::html::{Caja, Doc, Nodo, Trozo};
use super::invitacion::{self, Invitacion, Respuesta};
use super::lector::Abierto;
use super::modelo::*;
use super::motor::{Como, Orden};
use super::{iconos, mime, App, Pregunta};
use crate::i18n::{fmt, tr};
use crate::kit;

// --------------------------------------------------------------------------------------- bajas

#[derive(Clone, Debug, PartialEq)]
pub enum Baja {
    /// Se avisa al sitio con un solo pedido, sin abrir nada (RFC 8058).
    UnClic(String),
    /// Se manda un correo.
    Correo(String),
    /// Hay que seguir en una pagina.
    Pagina(String),
}

/// Que dice la cabecera del correo: «<https://…>, <mailto:…>».
pub fn de_cabecera(t: &str) -> Option<Baja> {
    let (uno, t) = t.strip_prefix("1 ").map_or((false, t), |t| (true, t));
    let v: Vec<&str> = t.split('<').skip(1).filter_map(|x| x.split('>').next()).map(str::trim).collect();
    let con = |p: &str| v.iter().find(|u| u.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p))).map(|u| u.to_string());
    match (con("https://"), con("mailto:")) {
        (Some(u), _) if uno => Some(Baja::UnClic(u)),
        (_, Some(m)) => Some(Baja::Correo(m)),
        (Some(u), _) => Some(Baja::Pagina(u)),
        _ => None,
    }
}

/// Si la cabecera no lo dice, el enlace que el correo trae al final.
pub fn en_el_texto(d: &Doc) -> Option<Baja> {
    const DICE: [&str; 16] = ["unsubscribe", "cancelar suscripci", "cancelar la suscripci", "cancelar tu suscripci", "anular suscripci", "anular la suscripci", "darse de baja", "darme de baja", "date de baja", "dar de baja", "desuscribir", "descadastr", "cancelar inscri", "se désabonner", "désinscri", "abmelden"];
    fn buscar(c: &Caja, r: &mut Option<String>) {
        for n in &c.hijos {
            match n {
                Nodo::Parrafo(p) => {
                    for t in &p.trozos {
                        if let Trozo::Texto(t, l) = t {
                            if let Some(e) = l.enlace.as_ref().filter(|_| DICE.iter().any(|d| t.to_lowercase().contains(d))) {
                                *r = Some(e.to_string());
                            }
                        }
                    }
                }
                Nodo::Caja(c) => buscar(c, r),
                Nodo::Tabla(t) => t.filas.iter().flatten().for_each(|x| buscar(&x.caja, r)),
                _ => {}
            }
        }
    }
    let mut r = None;
    buscar(&d.raiz, &mut r);
    r.and_then(|u| if u.to_lowercase().starts_with("mailto:") { Some(Baja::Correo(u)) } else { u.starts_with("http").then_some(Baja::Pagina(u)) })
}

impl App {
    /// Lo que se hace despues de decir que si.
    pub(super) fn darse_de_baja(&mut self, b: &Baja) {
        match b {
            Baja::Pagina(u) => crate::abrir(u, ""),
            Baja::Correo(u) => {
                if let Some(mut b) = super::redactor::de_mailto(u) {
                    if b.asunto.is_empty() {
                        b.asunto = "unsubscribe".into();
                    }
                    if b.cuerpo.vacio() {
                        b.cuerpo = super::rico::Rico::de_texto("unsubscribe");
                    }
                    self.escribir(b);
                }
            }
            Baja::UnClic(u) => {
                let (u, sitio) = (u.clone(), self.bajas.clone());
                std::thread::spawn(move || {
                    let r = ureq::post(&u).set("User-Agent", "Vantel Mail").timeout(std::time::Duration::from_secs(20)).send_form(&[("List-Unsubscribe", "One-Click")]);
                    sitio.lock().unwrap_or_else(|e| e.into_inner()).push(match r {
                        Ok(_) => (tr("Listo: pediste salir de esa lista. Puede tardar unos días en dejar de llegar.").to_string(), false),
                        Err(_) => (tr("El sitio no aceptó la baja. Prueba con el enlace que viene al final del correo.").to_string(), true),
                    });
                });
            }
        }
    }

    // --------------------------------------------------------------------------- invitaciones

    /// La tarjeta de la invitacion, sobre el texto del correo.
    pub(super) fn invitacion(&mut self, ui: &mut Ui, a: &mut Abierto) {
        // La de un .eml suelto ya viene leida.
        if a.invitacion.is_none() {
            let Some(x) = a.m.adjuntos.iter().find(|x| invitacion::es_ics(&x.nombre, &x.tipo) && x.tam < 400_000).cloned() else { return };
            match x.archivo.as_ref().and_then(|n| self.motor.al().ruta(n)).and_then(|r| std::fs::read(r).ok()) {
                Some(b) => a.invitacion = Some(invitacion::leer(&String::from_utf8_lossy(&b))),
                None if x.motivo.is_empty() && !self.motor.estado().pidiendo.contains(&('a', x.id)) => self.motor.pedir(a.m.cuenta, Orden::Adjunto(x.id, Como::Guardar)),
                None => {}
            }
        }
        let Some(Some(i)) = a.invitacion.clone() else { return };
        let mut que = None;
        egui::Frame::new().inner_margin(Margin::symmetric(14, 4)).show(ui, |ui| {
            kit::marco().fill(kit::mezcla(kit::tarjeta(), kit::acento(), 0.10)).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    // La hojita del calendario.
                    let (r, _) = ui.allocate_exact_size(Vec2::new(46.0, 50.0), egui::Sense::hover());
                    let f = local(i.ini);
                    let mes: String = crate::i18n::dia_mes(f.2, f.1 as usize - 1).chars().filter(|c| c.is_alphabetic()).collect::<String>().replace("de", "").chars().take(3).collect();
                    ui.painter().rect_filled(r, kit::rchico(8), kit::tarjeta());
                    ui.painter().text(r.center_top() + Vec2::new(0.0, 11.0), egui::Align2::CENTER_CENTER, mes.to_uppercase(), egui::FontId::proportional(10.0), kit::tinta_acento());
                    ui.painter().text(r.center() + Vec2::new(0.0, 7.0), egui::Align2::CENTER_CENTER, f.2, egui::FontId::proportional(21.0), kit::texto());
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        kit::truncado(ui, RichText::new(if i.titulo.is_empty() { tr("(sin título)") } else { &i.titulo }).size(15.5).strong().color(kit::texto()));
                        ui.label(RichText::new(cuando_es(&i)).color(kit::texto()));
                        if !i.lugar.is_empty() && i.lugar != i.enlace {
                            kit::truncado(ui, RichText::new(&i.lugar).size(12.5).color(kit::tenue()));
                        }
                        let quien = if i.organiza.0.is_empty() { &i.organiza.1 } else { &i.organiza.0 };
                        if !quien.is_empty() {
                            ui.label(RichText::new(fmt("Organiza {}", &[quien])).size(12.5).color(kit::tenue()));
                        }
                    });
                });
                ui.add_space(8.0);
                match i.metodo.as_str() {
                    "CANCEL" => {
                        ui.label(RichText::new(tr("Este evento se canceló.")).strong().color(kit::peligro()));
                    }
                    "REPLY" => {
                        if let Some((n, c, p)) = i.invitados.first() {
                            let n = if n.is_empty() { c } else { n };
                            ui.label(RichText::new(match p.as_str() {
                                "ACCEPTED" => fmt("{} va a ir.", &[n]),
                                "DECLINED" => fmt("{} no puede ir.", &[n]),
                                _ => fmt("{} quizás vaya.", &[n]),
                            }).strong().color(kit::texto()));
                        }
                    }
                    _ => {
                        ui.horizontal_wrapped(|ui| {
                            // Solo se contesta a quien pide respuesta.
                            if i.metodo == "REQUEST" && i.organiza.1.contains('@') {
                                for (r, t) in [(Respuesta::Si, tr("Voy a ir")), (Respuesta::TalVez, tr("Quizás")), (Respuesta::No, tr("No puedo"))] {
                                    if if r == Respuesta::Si { kit::primario(ui, t, true) } else { kit::secundario(ui, t, true) } {
                                        que = Some(r);
                                    }
                                }
                                ui.add_space(8.0);
                            }
                            if kit::secundario(ui, tr("Agregar a mi calendario"), true) {
                                let mut p = crate::enviar::Paquete::texto(&i.titulo, [&i.lugar, &i.enlace, &i.detalle].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join("\n").trim());
                                (p.desde, p.hasta) = (i.ini, if i.todo_el_dia { 0 } else { i.fin });
                                let ok = crate::enviar::enviar(crate::enviar::Destino::Calendario, &p);
                                self.avisar(if ok { tr("Revísalo y guárdalo en el calendario de la barra.") } else { tr("No se pudo enviar. Revisa que Vantel esté abierto.") }.to_string(), !ok);
                            }
                            if !i.enlace.is_empty() && kit::secundario(ui, tr("Entrar a la reunión"), true) {
                                crate::abrir(&i.enlace, "");
                            }
                        });
                    }
                }
            });
        });
        if let Some(r) = que {
            self.contestar_invitacion(&a.m, &i, r);
        }
    }

    /// Deja lista la respuesta: la persona la mira (y agrega algo si quiere) y la manda.
    fn contestar_invitacion(&mut self, m: &Mensaje, i: &Invitacion, r: Respuesta) {
        let Some(c) = self.cuenta(m.cuenta).cloned() else { return };
        // Con que direccion me invitaron: puede ser un alias de la cuenta.
        let mias: Vec<String> = mime::direcciones(&m.para).into_iter().chain(mime::direcciones(&m.cc)).map(|d| d.1.to_lowercase()).collect();
        let yo = i.invitados.iter().map(|x| x.1.clone()).find(|x| x.eq_ignore_ascii_case(&c.direccion)).or_else(|| i.invitados.iter().map(|x| x.1.clone()).find(|x| mias.contains(&x.to_lowercase()))).unwrap_or(c.direccion.clone());
        let d = std::env::temp_dir().join("Vantel-invitaciones");
        let f = d.join(format!("respuesta-{}-{}.ics", m.id, ahora()));
        if std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&f, invitacion::contestar(i, &yo, &c.nombre, r))).is_err() {
            return self.avisar(tr("No se pudo preparar la respuesta."), true);
        }
        let (a, t) = match r {
            Respuesta::Si => (tr("Acepta: {}"), tr("Voy a ir.")),
            Respuesta::TalVez => (tr("Quizás: {}"), tr("Quizás vaya.")),
            Respuesta::No => (tr("Rechaza: {}"), tr("No puedo ir.")),
        };
        self.escribir(Borrador { cuenta: m.cuenta, para: i.organiza.1.clone(), asunto: crate::i18n::fmt(a, &[&i.titulo]), cuerpo: super::rico::Rico::de_texto(t), adjuntos: vec![f.display().to_string()], responde_a: m.msgid.clone(), refs: m.refs.clone(), ..Default::default() });
    }

    // ----------------------------------------------------------------------------------- .eml

    /// Un correo guardado en un archivo: se lee aqui y no entra a ninguna cuenta.
    pub(super) fn abrir_eml(&mut self, ctx: &egui::Context, p: &Path) {
        let Some(e) = std::fs::read(p).ok().and_then(|b| leer_eml(&b)) else {
            return self.avisar(tr("No se pudo leer ese correo."), true);
        };
        self.cerrar_redactor();
        self.ir(super::Vista::Correo(super::Filtro::Tipo(Tipo::Entrada)));
        let m = e.mensaje;
        // Un numero negativo no es de ningun mensaje guardado: `releer_hilo` lo deja como esta.
        self.abierta = Some(Resumen { id: m.id, de: m.de_nombre.clone(), de_dir: m.de_dir.clone(), para: m.para.clone(), asunto: m.asunto.clone(), fecha: m.fecha, leido: true, cuantos: 1, ..Default::default() });
        let mut a = Abierto::nuevo(m, ctx, true, false);
        a.invitacion = Some(e.archivos.iter().find(|x| invitacion::es_ics(&x.0, "")).and_then(|x| invitacion::leer(&String::from_utf8_lossy(&x.1))));
        for (c, b) in e.dentro {
            a.fotos.poner(&c, b);
        }
        a.sueltos = e.archivos;
        self.hilo = vec![a];
    }

    /// Los archivos que trae un .eml: se guardan donde la persona diga.
    pub(super) fn sueltos(&mut self, ui: &mut Ui, a: &Abierto) {
        if a.sueltos.is_empty() {
            return;
        }
        egui::Frame::new().inner_margin(Margin { left: 14, right: 14, top: 6, bottom: 12 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                iconos::ver(ui, "clip", 14.0, kit::tenue());
                ui.label(RichText::new(a.sueltos.iter().map(|x| format!("{} ({})", x.0, crate::explorador::datos::tamano(x.1.len() as u64))).collect::<Vec<_>>().join(" · ")).size(12.5).color(kit::tenue()));
            });
            if kit::secundario(ui, tr("Guardar los adjuntos…"), true) {
                if let Some(d) = crate::ajustes::elegir_carpeta().map(PathBuf::from) {
                    let mal = a.sueltos.iter().filter(|(n, b)| !guardar_suelto(&d, n, b)).count();
                    self.avisar(if mal == 0 { fmt("Guardados en {}", &[&d.display()]) } else { tr("No se pudieron guardar todos.").into() }, mal > 0);
                }
            }
        });
    }
}

/// Sin pisar nada y con la marca de «viene de internet».
fn guardar_suelto(d: &Path, n: &str, b: &[u8]) -> bool {
    let n = crate::descargas::nombres::limpiar(n);
    let (base, ext) = n.rsplit_once('.').map_or((n.as_str(), String::new()), |(b, e)| (b, format!(".{e}")));
    let r = (1..1000).map(|k| d.join(if k == 1 { n.clone() } else { format!("{base} ({k}){ext}") })).find(|p| !p.exists()).unwrap_or_default();
    let ok = std::fs::write(&r, b).is_ok();
    let mut z = r.into_os_string();
    z.push(":Zone.Identifier");
    let _ = std::fs::write(PathBuf::from(z), "[ZoneTransfer]\r\nZoneId=3\r\n");
    ok
}

fn cuando_es(i: &Invitacion) -> String {
    let (a, b) = (local(i.ini), local(i.fin));
    let dia = |f: (i32, u32, u32, u32, u32)| crate::i18n::dia_mes(f.2, f.1 as usize - 1);
    let hora = |f: (i32, u32, u32, u32, u32)| format!("{}:{:02}", f.3, f.4);
    let mut t = if i.todo_el_dia {
        let u = local(i.fin - 60);
        if (u.1, u.2) == (a.1, a.2) { format!("{} · {}", dia(a), tr("todo el día")) } else { format!("{} – {}", dia(a), dia(u)) }
    } else if (a.0, a.1, a.2) == (b.0, b.1, b.2) {
        if i.fin > i.ini { format!("{}, {} – {}", dia(a), hora(a), hora(b)) } else { format!("{}, {}", dia(a), hora(a)) }
    } else {
        format!("{}, {} – {}, {}", dia(a), hora(a), dia(b), hora(b))
    };
    if i.se_repite {
        t.push_str(&format!(" · {}", tr("se repite")));
    }
    t
}

pub struct Eml {
    pub mensaje: Mensaje,
    /// (nombre, contenido)
    pub archivos: Vec<(String, Vec<u8>)>,
    /// Las imagenes que el propio correo muestra: (Content-ID, contenido).
    pub dentro: Vec<(String, Vec<u8>)>,
}

pub fn leer_eml(b: &[u8]) -> Option<Eml> {
    use mail_parser::MessageParser;
    let p = MessageParser::new().parse(b)?;
    let c = mime::cabeceras(&b[..b.windows(4).position(|w| w == b"\r\n\r\n").map_or(b.len(), |i| i + 4)]);
    if c.de_dir.is_empty() && c.asunto.is_empty() && c.para.is_empty() {
        return None;
    }
    let html = p.body_html(0).filter(|_| p.html_body().len() > 0).map(|h| h.into_owned());
    let texto = p.body_text(0).map(|t| t.into_owned()).or_else(|| html.as_deref().map(mime::html_a_texto)).unwrap_or_default();
    let (mut archivos, mut dentro) = (Vec::new(), Vec::new());
    // Una imagen que va en medio del texto cuenta como parte de el, no como adjunto.
    let sueltas = p.html_body().filter(|x| !x.is_text() && !x.is_multipart());
    let mut vistas = std::collections::HashSet::new();
    for (i, a) in p.attachments().chain(sueltas).filter(|a| vistas.insert(a.offset_body())).enumerate().take(200) {
        let cid = a.content_id().unwrap_or("").trim_matches(['<', '>', ' ']).to_string();
        let nombre = a.attachment_name().map(mime::una_linea).filter(|n| !n.is_empty()).unwrap_or_else(|| {
            let ics = a.content_type().is_some_and(|t| t.subtype() == Some("calendar"));
            format!("{} {}{}", tr("Adjunto"), i + 1, if ics { ".ics" } else { "" })
        });
        if !cid.is_empty() && html.as_ref().is_some_and(|h| h.contains(&cid)) {
            dentro.push((cid, a.decoded().into_owned()));
        } else {
            archivos.push((nombre, a.decoded().into_owned()));
        }
    }
    let mensaje = Mensaje { id: -ahora(), remoto: "local-eml".into(), msgid: c.msgid, refs: c.refs, de_nombre: c.de_nombre, de_dir: c.de_dir, responder_a: c.responder_a, para: c.para, cc: c.cc, asunto: c.asunto, fecha: c.fecha, leido: true, tam: b.len() as u64, texto: Some(mime::recortar(texto)), html, cuerpo: Cuerpos { baja: c.cuerpo.baja, ..Default::default() }, ..Default::default() };
    Some(Eml { mensaje, archivos, dentro })
}

/// El texto de la pregunta antes de darse de baja.
pub fn explicar(b: &Baja, de: &str) -> (String, &'static str) {
    match b {
        Baja::UnClic(u) => (fmt("Vantel le avisa a {} que saque tu dirección de la lista de «{}». No abre ninguna página.", &[&u.split('/').nth(2).unwrap_or(""), &de]), tr("Cancelar suscripción")),
        Baja::Correo(_) => (fmt("«{}» pide un correo para sacarte de su lista. Queda escrito para que lo mandes.", &[&de]), tr("Escribirlo")),
        Baja::Pagina(u) => (fmt("«{}» te pide terminar en su página:\n{}", &[&de, &super::pintar_html::corto(u)]), tr("Abrir la página")),
    }
}

pub(super) fn pregunta(m: &Mensaje, b: Baja) -> Pregunta {
    Pregunta::Baja(b, if m.de_nombre.is_empty() { m.de_dir.clone() } else { m.de_nombre.clone() })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn como_darse_de_baja() {
        assert_eq!(de_cabecera("1 <mailto:x@l.cl?subject=salir>, <https://l.cl/b?i=1>"), Some(Baja::UnClic("https://l.cl/b?i=1".into())));
        assert_eq!(de_cabecera("<https://l.cl/b>, <mailto:x@l.cl>"), Some(Baja::Correo("mailto:x@l.cl".into())));
        assert_eq!(de_cabecera("<https://l.cl/b>"), Some(Baja::Pagina("https://l.cl/b".into())));
        // Sin cifrar o raro: no se ofrece.
        assert_eq!(de_cabecera("1 <http://l.cl/b>"), None);
        assert_eq!(de_cabecera(""), None);
        let d = super::super::html::leer(r#"<p><a href="https://l.cl/oferta">Ver oferta</a></p><p>Si no quieres más, <a href="https://l.cl/fuera">puedes darte de baja</a> o <a href="https://l.cl/fuera2">Cancelar suscripción</a></p>"#);
        assert_eq!(en_el_texto(&d), Some(Baja::Pagina("https://l.cl/fuera2".into())));
        assert_eq!(en_el_texto(&super::super::html::leer("<a href='https://l.cl'>hola</a>")), None);
        assert_eq!(mime::baja(" <https://a.cl> ", "List-Unsubscribe=One-Click"), "1 <https://a.cl>");
    }

    #[test]
    fn abre_un_eml() {
        let t = "From: Ana Soto <ana@x.cl>\r\nTo: beto@x.cl\r\nSubject: =?utf-8?q?Reuni=C3=B3n?=\r\nDate: Thu, 24 Dec 2026 10:00:00 -0300\r\nMessage-ID: <1@x>\r\nList-Unsubscribe: <https://x.cl/b>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=B\r\n\r\n--B\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hola <img src=\"cid:foto1\"></p>\r\n--B\r\nContent-Type: image/png\r\nContent-ID: <foto1>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--B\r\nContent-Type: application/pdf; name=\"acta.pdf\"\r\nContent-Disposition: attachment; filename=\"acta.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERg==\r\n--B--\r\n";
        let e = leer_eml(t.as_bytes()).unwrap();
        assert_eq!((e.mensaje.asunto.as_str(), e.mensaje.de_dir.as_str(), e.mensaje.cuerpo.baja.as_str()), ("Reunión", "ana@x.cl", "<https://x.cl/b>"));
        assert!(e.mensaje.html.unwrap().contains("Hola") && e.mensaje.texto.unwrap().contains("Hola") && e.mensaje.id < 0);
        assert_eq!(e.archivos, [("acta.pdf".to_string(), b"%PDF".to_vec())]);
        assert_eq!(e.dentro, [("foto1".to_string(), vec![0, 1, 2])]);
        assert!(leer_eml(b"esto no es un correo").is_none());
    }
}

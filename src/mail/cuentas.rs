//! Conectar, revisar y quitar cuentas, y los espacios de trabajo.

use eframe::egui;
use egui::{Align, Layout, RichText, Sense, Vec2};

use super::modelo::*;
use super::motor::Orden;
use super::proveedores::{self, Acceso};
use super::{iconos, oauth, App, Pregunta};
use crate::ajustes::interruptor;
use crate::i18n::{fmt, tr};
use crate::kit;

#[derive(Default)]
pub struct Alta {
    abierta: bool,
    c: Cuenta,
    clave: String,
    avanzado: bool,
    /// La persona cambio los servidores: ya no se adivinan.
    a_mano: bool,
    /// Direccion para la que ya se averiguaron los servidores.
    averiguada: String,
    aviso: String,
    error: String,
    espacio_nuevo: String,
}

impl Alta {
    pub fn abrir(&mut self) {
        *self = Alta { abierta: true, c: Cuenta { espacio: 1, ..Default::default() }, ..Default::default() };
    }
    /// Una cuenta que ya existe (por ejemplo, porque cambio su contraseña).
    fn editar(&mut self, c: &Cuenta) {
        *self = Alta { abierta: true, c: c.clone(), a_mano: true, averiguada: c.direccion.clone(), ..Default::default() };
    }
}

fn campo(ui: &mut egui::Ui, n: &str, v: &mut String, ayuda: &str, secreto: bool) -> egui::Response {
    kit::rotulo(ui, n);
    ui.add(egui::TextEdit::singleline(v).hint_text(ayuda).password(secreto).desired_width(ui.available_width() - 22.0).margin(egui::Margin::symmetric(10, 7)))
}

fn servidor(ui: &mut egui::Ui, n: &str, s: &mut Servidor) -> bool {
    let antes = s.clone();
    kit::rotulo(ui, n);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut s.host).desired_width(200.0).margin(egui::Margin::symmetric(10, 7)));
        ui.add(egui::DragValue::new(&mut s.puerto).range(1..=65535)).on_hover_text(tr("Puerto"));
        egui::ComboBox::from_id_salt(n).width(96.0).selected_text(match s.cifrado {
            Cifrado::Tls => "TLS",
            Cifrado::StartTls => "STARTTLS",
            Cifrado::Ninguno => tr("Ninguno"),
        }).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.cifrado, Cifrado::Tls, "TLS");
            ui.selectable_value(&mut s.cifrado, Cifrado::StartTls, "STARTTLS");
            ui.selectable_value(&mut s.cifrado, Cifrado::Ninguno, tr("Ninguno (solo este equipo)"));
        });
    });
    *s != antes
}

impl App {
    pub(super) fn ver_cuentas(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            kit::titulo(ui, tr("Cuentas"), "");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::primario(ui, tr("Conectar una cuenta"), true) {
                    self.alta.abrir();
                }
            });
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("cuentas").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 12.0).min(860.0));
            for c in self.cuentas.clone() {
                kit::caja(ui, |ui| self.ficha_cuenta(ui, &c));
            }
            ui.add_space(14.0);
            ui.label(RichText::new(tr("Espacios de trabajo")).size(16.0).strong().color(kit::texto()));
            kit::chico(ui, tr("Separa, por ejemplo, lo personal del trabajo. Cada espacio puede tener su propio límite en Almacenamiento."));
            kit::caja(ui, |ui| {
                for e in self.espacios.clone() {
                    ui.horizontal(|ui| {
                        ui.set_min_height(kit::ALTO);
                        ui.label(RichText::new(nombre_espacio(&e)).color(kit::texto()));
                        let n = self.cuentas.iter().filter(|c| c.espacio == e.id).count();
                        ui.label(RichText::new(if n == 1 { tr("1 cuenta").into() } else { fmt("{} cuentas", &[&n]) }).size(12.0).color(kit::tenue()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if e.id != 1 && kit::boton_icono(ui, "basura", tr("Quitar (sus cuentas pasan al principal)"), false).clicked() {
                                let _ = self.motor.al().borrar_espacio(e.id);
                                let mut r = self.reglas.clone();
                                r.espacios.remove(&e.id);
                                self.motor.guardar_reglas(&r);
                                self.ambito = super::Ambito::Todas;
                                self.motor.cambio();
                            }
                        });
                    });
                }
                ui.horizontal(|ui| {
                    kit::buscar(ui, &mut self.alta.espacio_nuevo, tr("Nombre del espacio nuevo"), 220.0);
                    if kit::secundario(ui, tr("Crear"), !self.alta.espacio_nuevo.trim().is_empty()) {
                        let n = std::mem::take(&mut self.alta.espacio_nuevo);
                        let _ = self.motor.al().guardar_espacio(&Espacio { id: 0, nombre: n.trim().into() });
                        self.motor.cambio();
                    }
                });
            });
        });
    }

    fn ficha_cuenta(&mut self, ui: &mut egui::Ui, c: &Cuenta) {
        let sinc = self.motor.estado().sincronizando.contains(&c.id);
        let cola = self.motor.al().operaciones(c.id);
        ui.horizontal(|ui| {
            let (z, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            iconos::avatar_color(ui.painter(), z.center(), 17.0, &c.nombre, &c.direccion, iconos::tono8(c.pref.color));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if iconos::boton(ui, "basura", tr("Quitar de este equipo…"), false).clicked() {
                    self.pregunta = Some(Pregunta::QuitarCuenta(c.id, c.direccion.clone()));
                }
                if iconos::boton(ui, "ajustes", tr("Cambiar la contraseña o los servidores"), false).clicked() {
                    self.alta.editar(c);
                }
                if sinc {
                    ui.add_sized(Vec2::splat(kit::ALTO), egui::Spinner::new().size(16.0));
                } else if kit::boton_icono(ui, "reiniciar", tr("Revisar ahora"), false).clicked() {
                    self.motor.pedir(c.id, Orden::Sincronizar { completa: true });
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    kit::truncado(ui, RichText::new(&c.direccion).strong().color(kit::texto()));
                    let p = proveedores::de_conexion(&c.con).map_or(if c.con.protocolo == Protocolo::Jmap { "JMAP" } else { "IMAP" }, |p| p.nombre);
                    let (mut t, col) = if !c.error.is_empty() { (c.error.clone(), kit::peligro()) } else if c.sincronizada > 0 { (format!("{p} · {}", fmt("al día desde {}", &[&cuando(c.sincronizada)])), kit::tenue()) } else { (p.into(), kit::tenue()) };
                    if cola > 0 {
                        t += &format!(" · {}", if cola == 1 { tr("1 cambio por enviar").into() } else { fmt("{} cambios por enviar", &[&cola]) });
                    }
                    kit::truncado(ui, RichText::new(&t).size(12.0).color(col)).on_hover_text(t);
                });
            });
        });
        egui::CollapsingHeader::new(RichText::new(tr("Opciones de la cuenta")).size(12.5).color(kit::tenue())).id_salt(("opciones", c.id)).show(ui, |ui| {
            let mut p = c.pref.clone();
            kit::opcion(ui, tr("Color"), tr("Para reconocerla en la bandeja unificada."), |ui| {
                for k in (0..8u8).rev() {
                    let (z, r) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    ui.painter().circle_filled(z.center(), if p.color == k { 10.0 } else { 7.0 }, iconos::tono8(k));
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, p.color == k, format!("{} {}", tr("Color"), k + 1)));
                    if r.clicked() {
                        p.color = k;
                    }
                }
            });
            kit::opcion(ui, tr("Incluir en la bandeja unificada"), "", |ui| { interruptor(ui, &mut p.unificada); });
            kit::opcion(ui, tr("Revisar cada"), "", |ui| {
                egui::ComboBox::from_id_salt(("cada", c.id)).selected_text(fmt("{} min", &[&p.cada])).show_ui(ui, |ui| {
                    for m in [1, 5, 15, 30, 60] {
                        ui.selectable_value(&mut p.cada, m, fmt("{} min", &[&m]));
                    }
                });
            });
            if c.con.protocolo == Protocolo::Imap {
                kit::opcion(ui, tr("Recibir al instante"), tr("Mantiene una conexión en espera mientras Mail está abierto. Se apaga solo si el proveedor no lo permite."), |ui| { interruptor(ui, &mut p.instantaneo); });
            }
            kit::opcion(ui, tr("Guardar los borradores también en el servidor"), tr("Para seguirlos en el teléfono o en la página de tu proveedor."), |ui| { interruptor(ui, &mut p.subir_borradores); });
            if self.espacios.len() > 1 {
                kit::opcion(ui, tr("Espacio de trabajo"), "", |ui| {
                    let mut e = c.espacio;
                    egui::ComboBox::from_id_salt(("esp", c.id)).width(140.0).selected_text(self.espacios.iter().find(|x| x.id == e).map(nombre_espacio).unwrap_or_default()).show_ui(ui, |ui| {
                        for x in &self.espacios {
                            ui.selectable_value(&mut e, x.id, nombre_espacio(x));
                        }
                    });
                    if e != c.espacio {
                        let _ = self.motor.al().guardar_cuenta(&Cuenta { espacio: e, ..c.clone() }, None);
                        self.motor.cambio();
                    }
                });
            }
            if p != c.pref {
                self.guardar_pref(c, |x| *x = p);
            }
        });
    }

    pub(super) fn dialogo_alta(&mut self, ctx: &egui::Context) {
        if !self.alta.abierta {
            return;
        }
        let (ocupado, averiguando, hallada) = {
            let mut e = self.motor.estado();
            match e.alta.take() {
                Some(Ok(_)) => {
                    self.alta.abierta = false;
                    return;
                }
                Some(Err(x)) => self.alta.error = x,
                None => {}
            }
            (e.pidiendo.contains(&('n', 0)), e.pidiendo.contains(&('d', 0)), e.hallada.take())
        };
        let a = &mut self.alta;
        if let Some((d, r)) = hallada.filter(|h| h.0 == a.c.direccion.trim() && !a.a_mano) {
            a.averiguada = d;
            match r {
                Some(c) => {
                    a.aviso = fmt("Servidor encontrado: {}", &[&c.imap.host]);
                    a.c.con = c;
                }
                None => {
                    a.aviso = tr("No se encontraron los servidores de ese dominio. Escríbelos abajo: los tiene quien administra tu correo.").into();
                    a.avanzado = true;
                }
            }
        }
        let (mut conectar, mut cerrar, mut averiguar) = (false, false, false);
        let m = egui::Modal::new(egui::Id::unique("alta")).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            let nueva = a.c.id == 0;
            ui.label(RichText::new(if nueva { tr("Conectar una cuenta") } else { tr("Volver a conectar") }).size(18.0).strong().color(kit::texto()));
            ui.add_enabled_ui(!ocupado, |ui| {
                campo(ui, tr("Tu nombre"), &mut a.c.nombre, tr("Como quieres que te vean"), false);
                ui.add_enabled_ui(nueva, |ui| {
                    let r = campo(ui, tr("Correo"), &mut a.c.direccion, "ana@ejemplo.cl", false);
                    if r.changed() && !a.a_mano {
                        a.c.con = proveedores::al_tiro(&a.c.direccion);
                        a.aviso.clear();
                        a.averiguada.clear();
                    }
                    // Al salir del campo, un dominio propio se averigua solo.
                    averiguar = r.lost_focus() && !a.a_mano && a.c.direccion.contains('@') && !proveedores::es_conocido(&a.c.direccion) && a.averiguada != a.c.direccion.trim();
                });
                if averiguando {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0));
                        kit::chico(ui, tr("Buscando los servidores… (solo se consulta el dominio)"));
                    });
                } else if !a.aviso.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&a.aviso).size(12.0).color(kit::tenue())).wrap());
                }
                let prov = proveedores::de_conexion(&a.c.con);
                if a.c.con.oauth {
                    let e = a.c.con.emisor;
                    if oauth::cliente(&a.c.con).is_some() {
                        kit::chico(ui, fmt("Se abre la página de {} para iniciar sesión. Vantel no ve tu contraseña.", &[&e.nombre()]));
                    } else {
                        ui.add(egui::Label::new(RichText::new(fmt("Esta versión de Vantel todavía no tiene el identificador de {}. Si registraste una aplicación propia, escribe aquí sus datos:", &[&e.nombre()])).size(12.0).color(kit::aviso())).wrap());
                    }
                    if !e.incluido() {
                        campo(ui, tr("Id de cliente"), &mut a.c.con.cliente_id, if e == Emisor::Google { "….apps.googleusercontent.com" } else { "00000000-0000-0000-0000-000000000000" }, false);
                        if e == Emisor::Google {
                            campo(ui, tr("Secreto de cliente"), &mut a.c.con.cliente_secreto, "", true);
                        }
                    }
                } else {
                    campo(ui, if a.c.con.protocolo == Protocolo::Jmap { tr("Contraseña o token de API") } else { tr("Contraseña") }, &mut a.clave, "", true);
                    if let Some((p, Acceso::ClaveDeAplicacion(u))) = prov.map(|p| (p, p.acceso)) {
                        kit::chico(ui, fmt("{} pide una contraseña de aplicación: se crea en la seguridad de tu cuenta, con la verificación en dos pasos activada.", &[&p.nombre]));
                        if ui.link(tr("Crear una")).clicked() {
                            crate::abrir(u, "");
                        }
                    }
                }
                if ui.link(if a.avanzado { tr("Ocultar las opciones avanzadas") } else { tr("Opciones avanzadas") }).clicked() {
                    a.avanzado = !a.avanzado;
                }
                if a.avanzado {
                    a.a_mano |= kit::segmentos(ui, &mut a.c.con.protocolo, &[(Protocolo::Imap, "IMAP + SMTP"), (Protocolo::Jmap, "JMAP")]);
                    if a.c.con.protocolo == Protocolo::Jmap {
                        a.c.con.oauth = false;
                        a.a_mano |= campo(ui, tr("Servidor JMAP"), &mut a.c.con.jmap, "https://api.fastmail.com/jmap/session", false).changed();
                        kit::chico(ui, tr("En Fastmail se usa un token de API. Con otros servidores, el usuario y la contraseña."));
                    } else {
                        a.a_mano |= servidor(ui, tr("Entrada (IMAP)"), &mut a.c.con.imap);
                        a.a_mano |= servidor(ui, tr("Salida (SMTP)"), &mut a.c.con.smtp);
                        if a.c.con.imap.host.ends_with("gmail.com") || a.c.con.imap.host.ends_with("office365.com") || a.c.con.oauth {
                            a.a_mano |= crate::kit::marca(ui, &mut a.c.con.oauth, fmt("Iniciar sesión en la página de {}", &[&if a.c.con.imap.host.ends_with("gmail.com") { "Google" } else { "Microsoft" }])).changed();
                            a.c.con.emisor = if a.c.con.imap.host.ends_with("gmail.com") { Emisor::Google } else { Emisor::Microsoft };
                        }
                    }
                    a.a_mano |= campo(ui, tr("Usuario"), &mut a.c.con.usuario, "", false).changed();
                }
            });
            if !a.error.is_empty() {
                ui.add(egui::Label::new(RichText::new(&a.error).color(kit::peligro())).wrap());
            }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let servidores = if a.c.con.protocolo == Protocolo::Jmap { !a.c.con.jmap.trim().is_empty() } else { !a.c.con.imap.host.trim().is_empty() && !a.c.con.smtp.host.trim().is_empty() };
                let listo = a.c.direccion.contains('@') && servidores && if a.c.con.oauth { oauth::cliente(&a.c.con).is_some() } else { !a.clave.is_empty() };
                conectar = kit::primario(ui, tr("Conectar"), listo && !ocupado && !averiguando);
                cerrar = kit::secundario(ui, tr("Cancelar"), !ocupado);
                if ocupado {
                    ui.add(egui::Spinner::new());
                    ui.label(RichText::new(if a.c.con.oauth { tr("Sigue en el navegador…") } else { tr("Probando la conexión…") }).color(kit::tenue()));
                }
            });
        });
        if conectar {
            a.error.clear();
            a.c.direccion = a.c.direccion.trim().into();
            for h in [&mut a.c.con.imap.host, &mut a.c.con.smtp.host, &mut a.c.con.jmap] {
                *h = h.trim().into();
            }
            // Google muestra la contraseña de aplicacion en grupos de cuatro: los espacios no son parte.
            let clave = if a.c.con.imap.host.ends_with("gmail.com") { a.clave.replace(char::is_whitespace, "") } else { a.clave.clone() };
            self.motor.conectar(a.c.clone(), Secreto { clave, ..Default::default() });
        } else if cerrar || (m.should_close() && !ocupado) {
            self.alta = Alta::default();
        } else if averiguar && !averiguando {
            self.motor.averiguar(a.c.direccion.trim().to_string());
        }
    }
}

pub fn nombre_espacio(e: &Espacio) -> String {
    if e.nombre.is_empty() { tr("Principal").into() } else { e.nombre.clone() }
}

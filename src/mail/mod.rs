//! Vantel Mail (`vantel.exe --mail`): correo de todos los proveedores, nativo y en Rust.
//!
//! Corre en su propio proceso, como las demas apps. El trabajo lo hace `motor` en hilos; la ventana
//! solo muestra lo que hay en la base local y deja ordenes. Con la ventana cerrada no queda nada
//! corriendo: lo programado lo despierta el Programador de tareas de Windows (`--mail-fondo`).
//!
//! Lo local y lo del proveedor van siempre separados: limpiar quita copias de este equipo; para
//! borrar algo del servidor hay que pedirlo, y Mail lo dice antes de hacerlo.
//!
//! La arquitectura completa esta en `docs/vantel-mail.md`.

mod almacen;
pub mod avisos;
mod busqueda;
mod contactos;
mod cuentas;
mod editor;
mod extras;
mod filtros;
mod fotos;
mod html;
mod invitacion;
mod iconos;
mod imap;
mod impresion;
mod jmap;
mod lector;
mod lista;
mod mime;
mod modelo;
mod motor;
pub(crate) mod oauth;
mod opciones;
mod panel;
mod pintar_html;
mod proveedores;
#[cfg(test)]
mod pruebas;
mod recibido;
mod recomendacion;
mod red;
mod redactor;
mod retencion;
mod rico;
mod salida;
mod smtp;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align, Align2, FontId, Key, Layout, Modifiers, RichText, Sense, Ui, Vec2};

use crate::i18n::{fmt, tr};
use crate::kit;
use almacen::{Consulta, Filtro, Rapidos};
use modelo::*;
use motor::{Motor, Orden};
use retencion::Reglas;

const PAGINA: usize = 200;

/// ¿Un problema de usuario o contraseña? Insistir no lo arregla y puede bloquear la cuenta.
pub(crate) fn es_de_acceso(e: &str) -> bool {
    [
        tr("El servidor no aceptó el usuario o la contraseña. Gmail, Yahoo e iCloud piden una contraseña de aplicación, no la de siempre."),
        tr("El servidor no aceptó el usuario o la contraseña."),
        tr("La sesión venció. Vuelve a conectar la cuenta."),
        tr("El servidor no permite entrar con contraseña."),
        tr("Falta la contraseña de esta cuenta. Vuelve a conectarla."),
    ]
    .iter()
    .any(|x| e.contains(x))
}

#[derive(Clone, PartialEq, Debug)]
enum Vista {
    Correo(Filtro),
    Borradores,
    Programados,
    Contactos,
    Opciones(opciones::Pagina),
}

/// De que cuentas se esta mirando.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ambito {
    Todas,
    Espacio(i64),
    Cuenta(i64),
}

/// Algo que no se hace sin preguntar.
#[derive(Clone, PartialEq)]
enum Pregunta {
    EliminarDelServidor(Vec<i64>, String),
    QuitarCuenta(i64, String),
    DescartarBorrador(i64),
    Vaciar(Categoria),
    BorrarCarpeta(i64, String),
    /// Un enlace que dice una cosa y abre otra.
    Enlace(String, String),
    ReenviarDudoso(i64),
    /// Salir de una lista de correo (y de quien es).
    Baja(recibido::Baja, String),
}

/// Un dato que se escribe en una ventana chica.
#[derive(Clone)]
enum Pedir {
    CarpetaNueva(i64),
    RenombrarCarpeta(i64),
    Etiqueta(Vec<i64>),
}

enum Deshacer {
    Mover(Vec<(i64, i64)>),
    Envio(i64),
}

struct App {
    motor: Arc<Motor>,
    vista: Vista,
    ambito: Ambito,
    busca: String,
    rapidos: Rapidos,
    max: usize,
    /// Lo leido de la base la ultima vez que cambio.
    version: Option<u64>,
    leida: Instant,
    cuentas: Vec<Cuenta>,
    espacios: Vec<Espacio>,
    carpetas: Vec<Carpeta>,
    etiquetas: Vec<Etiqueta>,
    borradores: Vec<Borrador>,
    reglas: Reglas,
    ajustes: Ajustes,
    lista: Vec<Resumen>,
    elegidos: HashSet<i64>,
    ancla: Option<usize>,
    /// La conversacion abierta, del mensaje mas viejo al mas nuevo.
    abierta: Option<Resumen>,
    hilo: Vec<lector::Abierto>,
    plegadas: HashSet<i64>,
    busca_carpeta: String,
    redactor: Option<redactor::Redactor>,
    pregunta: Option<Pregunta>,
    pedir: Option<(Pedir, String)>,
    momento: Option<(lista::Para, lista::Momento)>,
    avisos: Vec<(Instant, String, bool)>,
    deshacer: Option<(Instant, u64, String, Deshacer)>,
    panel: panel::Panel,
    alta: cuentas::Alta,
    contactos: contactos::Libreta,
    opciones: opciones::Opciones,
    entrantes: crate::medios::Buzon<String>,
    /// Como salieron las bajas pedidas: (aviso, si fallo).
    bajas: crate::medios::Buzon<(String, bool)>,
}

fn abrir_motor() -> Result<Arc<Motor>, String> {
    let raiz = crate::config::carpeta();
    almacen::heredar(&raiz)?;
    Motor::abrir(&raiz.join("mail"))
}

pub fn ejecutar() {
    // De aqui salen el idioma y el nombre de su ventana.
    let _ = crate::config::cargar();
    let pedidos: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with("--")).collect();
    if !kit::unica("mail", &pedidos) {
        return;
    }
    let motor = match abrir_motor() {
        Ok(m) => m,
        Err(e) => {
            use windows::core::HSTRING;
            use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
            crate::config::log(&format!("Mail: {e}"));
            unsafe { MessageBoxW(None, &HSTRING::from(fmt("No se pudieron abrir los datos de Mail: {}", &[&e])), crate::i18n::w("Vantel Mail"), MB_ICONERROR) };
            return;
        }
    };
    avisos::registrar();
    motor.iniciar();
    let m = motor.clone();
    kit::abrir(tr("Vantel Mail"), include_bytes!("../../assets/logo/apps/rgba/vantel-mail-96.rgba"), [1320.0, 820.0], [760.0, 480.0], move |ctx| {
        let c = ctx.clone();
        m.al_cambiar(move || c.request_repaint());
        let app = App::nueva(m);
        app.entrantes.lock().unwrap_or_else(|e| e.into_inner()).extend(pedidos);
        kit::vigilar("mail", ctx, app.entrantes.clone());
        app
    });
    motor.terminar();
}

/// Lo que abre la tarea programada: sin ventana, hace lo que toca y termina.
pub fn ejecutar_fondo() {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenMutexW, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, SYNCHRONIZATION_SYNCHRONIZE};
    let _ = crate::config::cargar();
    unsafe {
        // Con la ventana abierta ya hay quien lo haga.
        if let Ok(h) = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\Vantel_mail")) {
            let _ = CloseHandle(h);
            return;
        }
        let nombre: PCWSTR = w!("Local\\Vantel_mail_fondo");
        let _m = CreateMutexW(None, true, nombre);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    match abrir_motor() {
        Ok(m) => {
            avisos::registrar();
            m.de_fondo();
            avisos::programar_tareas(&m.al());
        }
        Err(e) => crate::config::log(&format!("Mail, segundo plano: {e}")),
    }
}

impl App {
    fn nueva(motor: Arc<Motor>) -> App {
        let ajustes = motor.al().ajustes();
        App {
            motor,
            vista: Vista::Correo(Filtro::Tipo(Tipo::Entrada)),
            ambito: Ambito::Todas,
            busca: String::new(),
            rapidos: Rapidos::default(),
            max: PAGINA,
            version: None,
            leida: Instant::now(),
            cuentas: Vec::new(),
            espacios: Vec::new(),
            carpetas: Vec::new(),
            etiquetas: Vec::new(),
            borradores: Vec::new(),
            reglas: Reglas::default(),
            ajustes,
            lista: Vec::new(),
            elegidos: HashSet::new(),
            ancla: None,
            abierta: None,
            hilo: Vec::new(),
            plegadas: HashSet::new(),
            busca_carpeta: String::new(),
            redactor: None,
            pregunta: None,
            pedir: None,
            momento: None,
            avisos: Vec::new(),
            deshacer: None,
            panel: Default::default(),
            alta: Default::default(),
            contactos: Default::default(),
            opciones: Default::default(),
            entrantes: Arc::default(),
            bajas: Arc::default(),
        }
    }

    /// Las cuentas que entran en la vista. None: todas.
    fn cuentas_a_la_vista(&self) -> Option<Vec<i64>> {
        match self.ambito {
            Ambito::Cuenta(c) => Some(vec![c]),
            Ambito::Espacio(e) => Some(self.cuentas.iter().filter(|c| c.espacio == e).map(|c| c.id).collect()),
            Ambito::Todas if self.cuentas.iter().all(|c| c.pref.unificada) => None,
            Ambito::Todas => Some(self.cuentas.iter().filter(|c| c.pref.unificada).map(|c| c.id).collect()),
        }
    }
    fn consulta(&self, f: &Filtro) -> Consulta {
        Consulta { filtro: f.clone(), cuentas: if matches!(f, Filtro::Carpeta(_)) { None } else { self.cuentas_a_la_vista() }, rapidos: self.rapidos, busca: self.busca.clone(), hilos: self.ajustes.hilos, max: self.max }
    }

    /// Vuelve a leer la base si algo cambio, y recoge lo que dejo el motor.
    fn refrescar(&mut self, ctx: &egui::Context) {
        let (v, avisos) = {
            let mut e = self.motor.estado();
            (e.version, std::mem::take(&mut e.avisos))
        };
        self.avisos.extend(avisos.into_iter().map(|(t, mal)| (Instant::now(), t, mal)));
        self.avisos.retain(|a| a.0.elapsed() < Duration::from_secs(if a.2 { 12 } else { 5 }));
        if self.deshacer.as_ref().is_some_and(|d| d.0.elapsed().as_secs() >= d.1) {
            self.deshacer = None;
        }
        if self.version == Some(v) {
            return;
        }
        // Al traer miles de correos la base cambia sin parar: se vuelve a leer unas veces por segundo.
        if self.version.is_some() && self.leida.elapsed() < Duration::from_millis(350) {
            return ctx.request_repaint_after(Duration::from_millis(360));
        }
        self.leida = Instant::now();
        self.version = Some(v);
        let al = self.motor.al();
        self.cuentas = al.cuentas();
        self.espacios = al.espacios();
        self.carpetas = al.carpetas();
        self.etiquetas = al.etiquetas();
        self.borradores = al.borradores();
        self.reglas = al.reglas();
        drop(al);
        if let Vista::Correo(f) = &self.vista {
            let q = self.consulta(f);
            self.lista = self.motor.al().lista(&q);
            let hay: HashSet<i64> = self.lista.iter().map(|m| m.id).collect();
            self.elegidos.retain(|i| hay.contains(i));
        }
        self.releer_hilo(ctx);
        let vistos = self.hilo.iter().map(|m| m.m.id).collect();
        self.motor.a_la_vista(vistos);
    }
    fn releer(&mut self) {
        self.version = None;
    }

    fn ir(&mut self, v: Vista) {
        self.cerrar_redactor();
        if v != self.vista {
            self.busca.clear();
            self.rapidos = Rapidos::default();
        }
        if v == Vista::Opciones(opciones::Pagina::Almacen) {
            self.motor.pedir(0, Orden::Medir);
        }
        self.vista = v;
        self.max = PAGINA;
        self.cerrar_lectura();
        self.lista.clear();
        self.elegidos.clear();
        self.releer();
    }
    fn cerrar_lectura(&mut self) {
        self.abierta = None;
        self.hilo.clear();
    }

    fn cuenta(&self, id: i64) -> Option<&Cuenta> {
        self.cuentas.iter().find(|c| c.id == id)
    }
    fn tipo_de(&self, carpeta: i64) -> Tipo {
        self.carpetas.iter().find(|c| c.id == carpeta).map_or(Tipo::Otra, |c| c.tipo)
    }
    fn avisar(&mut self, t: impl Into<String>, mal: bool) {
        self.avisos.push((Instant::now(), t.into(), mal));
    }
    fn guardar_ajustes(&mut self) {
        let r = self.motor.al().guardar_ajustes(&self.ajustes);
        if let Err(e) = r {
            self.avisar(e, true);
        }
        self.motor.pedir(0, Orden::Tareas);
    }

    // ------------------------------------------------------------------------------------- riel

    /// La columna angosta: correo, contactos y ajustes.
    fn riel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut ir = None;
        let correo = matches!(self.vista, Vista::Correo(_) | Vista::Borradores | Vista::Programados);
        for (si, v, i, t) in [(correo, Vista::Correo(Filtro::Tipo(Tipo::Entrada)), "sobre", tr("Correo")), (self.vista == Vista::Contactos, Vista::Contactos, "persona", tr("Contactos"))] {
            if iconos::pestana(ui, i, t, si).clicked() {
                ir = Some(v);
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
            if iconos::pestana(ui, "ajustes", tr("Ajustes de Mail"), matches!(self.vista, Vista::Opciones(_))).clicked() {
                ir = Some(Vista::Opciones(opciones::Pagina::Cuentas));
            }
            if correo && iconos::pestana(ui, "panel", if self.ajustes.lateral { tr("Ocultar las carpetas") } else { tr("Mostrar las carpetas") }, false).clicked() {
                self.ajustes.lateral = !self.ajustes.lateral;
                self.guardar_ajustes();
            }
        });
        if let Some(v) = ir {
            self.ir(v);
        }
    }

    // ----------------------------------------------------------------------------------- lateral

    fn elegir_ambito(&mut self, ui: &mut Ui) {
        if self.cuentas.len() < 2 {
            return;
        }
        let antes = self.ambito;
        let t = match self.ambito {
            Ambito::Todas => tr("Todas las cuentas").to_string(),
            Ambito::Cuenta(c) => self.cuenta(c).map(|c| c.direccion.clone()).unwrap_or_default(),
            Ambito::Espacio(e) => self.espacios.iter().find(|x| x.id == e).map(cuentas::nombre_espacio).unwrap_or_default(),
        };
        egui::ComboBox::from_id_salt("ambito").selected_text(t).width(ui.available_width() - 8.0).truncate().show_ui(ui, |ui| {
            ui.selectable_value(&mut self.ambito, Ambito::Todas, tr("Todas las cuentas"));
            if self.espacios.len() > 1 {
                for e in &self.espacios {
                    ui.selectable_value(&mut self.ambito, Ambito::Espacio(e.id), cuentas::nombre_espacio(e));
                }
                ui.separator();
            }
            for c in &self.cuentas {
                ui.selectable_value(&mut self.ambito, Ambito::Cuenta(c.id), &c.direccion);
            }
        });
        if antes != self.ambito {
            self.elegidos.clear();
            self.releer();
        }
    }

    fn lateral(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let ancho = ui.available_width();
        let r = kit::primario_ancho(ui, tr("Redactar"), ancho, |p, c, col| iconos::pintar(p, c, "lapiz", 17.0, col));
        if r.on_hover_text("Ctrl+N").clicked() {
            self.escribir(Borrador::default());
        }
        ui.add_space(8.0);
        self.elegir_ambito(ui);
        if self.carpetas.len() > 12 {
            ui.add_space(6.0);
            kit::buscar(ui, &mut self.busca_carpeta, tr("Buscar carpeta o etiqueta"), ui.available_width() - 20.0);
        }
        ui.add_space(8.0);
        let busca = self.busca_carpeta.trim().to_lowercase();
        let calza = |n: &str| busca.is_empty() || n.to_lowercase().contains(&busca);
        let vistas = self.cuentas_a_la_vista();
        let dentro = |c: i64| vistas.as_ref().is_none_or(|v| v.contains(&c));
        let sin_leer = |t: Tipo| self.carpetas.iter().filter(|c| c.tipo == t && dentro(c.cuenta)).map(|c| c.no_leidos as usize).sum::<usize>();
        let (en_borrador, en_salida) = (self.borradores.iter().filter(|b| b.estado == Salida::Borrador).count(), self.borradores.iter().filter(|b| b.estado != Salida::Borrador && !b.saliendo()).count());
        let mut ir = None;
        let mut pedir = None;
        let mut pregunta = None;
        egui::ScrollArea::vertical().id_salt("lateral").auto_shrink([false, false]).show(ui, |ui| {
            let f = |t| Vista::Correo(Filtro::Tipo(t));
            for (v, i, n, k) in [
                (f(Tipo::Entrada), "bandeja", tr("Bandeja de entrada"), sin_leer(Tipo::Entrada)),
                (Vista::Correo(Filtro::SinLeer), "sobre", tr("Sin leer"), 0),
                (Vista::Correo(Filtro::Importantes), "estrella", tr("Importantes"), 0),
                (Vista::Correo(Filtro::Fijados), "fijar", tr("Fijados"), 0),
                (Vista::Correo(Filtro::Pendientes), "pendiente", tr("Pendientes"), 0),
                (Vista::Correo(Filtro::Pospuestos), "alarma", tr("Pospuestos"), 0),
                (f(Tipo::Enviados), "enviar", tr("Enviados"), 0),
                (Vista::Programados, "calendario", tr("Programados"), en_salida),
                (Vista::Borradores, "nota", tr("Borradores"), en_borrador),
                (f(Tipo::Archivados), "archivar", tr("Archivados"), 0),
                (f(Tipo::Spam), "alerta", tr("Spam"), sin_leer(Tipo::Spam)),
                (f(Tipo::Papelera), "basura", tr("Papelera"), 0),
            ] {
                if calza(n) && iconos::entrada(ui, i, n, Some(k), self.vista == v, 0.0).clicked() {
                    ir = Some(v);
                }
            }
            let mut etq: Vec<&Etiqueta> = self.etiquetas.iter().filter(|e| dentro(e.cuenta) && calza(&e.nombre)).collect();
            etq.dedup_by(|a, b| a.nombre == b.nombre);
            if !etq.is_empty() {
                titulo(ui, tr("Etiquetas"));
                for e in etq {
                    let v = Vista::Correo(Filtro::Etiqueta(e.nombre.clone()));
                    let r = iconos::entrada_color(ui, "etiqueta", &e.nombre, None, self.vista == v, 0.0, Some(iconos::tono8(e.color)));
                    if r.clicked() {
                        ir = Some(v);
                    }
                    r.context_menu(|ui| {
                        ui.horizontal(|ui| {
                            for k in 0..8u8 {
                                let (z, c) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                                ui.painter().circle_filled(z.center(), if e.color == k { 9.0 } else { 7.0 }, iconos::tono8(k));
                                if c.clicked() {
                                    self.motor.al().pintar_etiqueta(&e.nombre, k);
                                    self.motor.cambio();
                                    ui.close();
                                }
                            }
                        });
                        if ui.button(tr("Dejar de usarla en este equipo")).clicked() {
                            self.motor.al().olvidar_etiqueta(&e.nombre);
                            self.motor.cambio();
                            ui.close();
                        }
                    });
                }
            }
            let mut plegar = None;
            for c in self.cuentas.iter().filter(|c| dentro(c.id) || self.ambito == Ambito::Todas) {
                ui.add_space(10.0);
                let abierta = !self.plegadas.contains(&c.id);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
                let p = ui.painter().with_clip_rect(r);
                iconos::avatar_color(&p, egui::pos2(r.left() + 16.0, r.center().y), 11.0, &c.nombre, &c.direccion, iconos::tono8(c.pref.color));
                let titulo = if c.nombre.is_empty() { c.direccion.split('@').next().unwrap_or("") } else { &c.nombre };
                p.text(egui::pos2(r.left() + 36.0, r.top() + 12.0), Align2::LEFT_CENTER, titulo, FontId::proportional(13.0), kit::texto());
                p.text(egui::pos2(r.left() + 36.0, r.top() + 27.0), Align2::LEFT_CENTER, &c.direccion, FontId::proportional(11.5), kit::tenue());
                if !c.error.is_empty() {
                    p.circle_filled(egui::pos2(r.left() + 25.0, r.center().y + 8.0), 4.5, kit::peligro());
                }
                let resp = if c.error.is_empty() { resp } else { resp.on_hover_text(&c.error) };
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, abierta, &c.direccion));
                if resp.clicked() {
                    plegar = Some(c.id);
                }
                resp.context_menu(|ui| {
                    if ui.button(tr("Revisar ahora")).clicked() {
                        self.motor.pedir(c.id, Orden::Sincronizar { completa: true });
                        ui.close();
                    }
                    if ui.button(tr("Carpeta nueva…")).clicked() {
                        pedir = Some((Pedir::CarpetaNueva(c.id), String::new()));
                        ui.close();
                    }
                    if ui.button(tr("Ajustes de la cuenta")).clicked() {
                        ir = Some(Vista::Opciones(opciones::Pagina::Cuentas));
                        ui.close();
                    }
                });
                for x in self.carpetas.iter().filter(|x| x.cuenta == c.id && (abierta || !busca.is_empty())) {
                    let v = Vista::Correo(Filtro::Carpeta(x.id));
                    // INBOX se llama asi en todos los servidores: se muestra como la conoce la persona.
                    let n = if x.tipo == Tipo::Entrada { tr("Bandeja de entrada") } else { &x.nombre };
                    if !calza(n) {
                        continue;
                    }
                    let nivel = if x.tipo == Tipo::Otra { n.matches('/').count() } else { 0 };
                    let corto = if x.tipo == Tipo::Otra { n.rsplit('/').next().unwrap_or(n) } else { n };
                    let r = iconos::entrada(ui, x.tipo.icono(), corto, Some(x.no_leidos as usize), self.vista == v, 10.0 + 12.0 * nivel.min(5) as f32);
                    let r = r.on_hover_text(format!("{n} · {}", fmt("{} en este equipo", &[&x.total])));
                    if r.clicked() {
                        ir = Some(v);
                    }
                    if x.tipo == Tipo::Otra {
                        r.context_menu(|ui| {
                            if ui.button(tr("Cambiar el nombre…")).clicked() {
                                pedir = Some((Pedir::RenombrarCarpeta(x.id), corto.to_string()));
                                ui.close();
                            }
                            if ui.button(tr("Subcarpeta nueva…")).clicked() {
                                pedir = Some((Pedir::CarpetaNueva(c.id), format!("{}/", x.nombre)));
                                ui.close();
                            }
                            if ui.button(tr("Borrar la carpeta…")).clicked() {
                                pregunta = Some(Pregunta::BorrarCarpeta(x.id, x.nombre.clone()));
                                ui.close();
                            }
                        });
                    }
                }
            }
            if let Some(c) = plegar.filter(|c| !self.plegadas.remove(c)) {
                self.plegadas.insert(c);
            }
        });
        self.pedir = pedir.or(self.pedir.take());
        self.pregunta = pregunta.or(self.pregunta.take());
        if let Some(v) = ir {
            self.ir(v);
        }
    }

    // ------------------------------------------------------------------------------------ ventana

    fn preguntar(&mut self, ctx: &egui::Context) {
        let Some(q) = self.pregunta.clone() else { return };
        let (t, d, si) = match &q {
            Pregunta::EliminarDelServidor(v, a) => (tr("¿Eliminar del servidor?"), if v.len() == 1 { fmt("«{}» se borra para siempre de tu cuenta, en todos tus dispositivos. No se puede deshacer.", &[a]) } else { fmt("{} mensajes se borran para siempre de tu cuenta, en todos tus dispositivos. No se puede deshacer.", &[&v.len()]) }, tr("Eliminar")),
            Pregunta::QuitarCuenta(_, n) => (tr("¿Quitar la cuenta?"), fmt("Se borran de este equipo las copias y la contraseña de «{}». En el servidor no cambia nada. Los borradores quedan.", &[n]), tr("Quitar")),
            Pregunta::DescartarBorrador(_) => (tr("¿Descartar el borrador?"), tr("Se borra de este equipo y de la carpeta de borradores de tu cuenta.").into(), tr("Descartar")),
            Pregunta::Vaciar(c) => (tr("¿Vaciar la copia local?"), format!("{} {}", fmt("Se borra de este equipo el contenido de «{}».", &[&c.nombre()]), tr("Los fijados, importantes, borradores y lo que está abierto se quedan. En el servidor no se borra nada y puedes volver a descargarlo.")), tr("Vaciar")),
            Pregunta::BorrarCarpeta(_, n) => (tr("¿Borrar la carpeta?"), fmt("«{}» se borra también en el servidor. Solo se puede si está vacía.", &[n]), tr("Borrar")),
            Pregunta::Enlace(dice, u) => (tr("Este enlace no lleva a donde dice"), fmt("Dice «{}», pero abre:\n{}", &[dice, &pintar_html::corto(u)]), tr("Abrir de todos modos")),
            Pregunta::ReenviarDudoso(_) => (tr("¿Enviarlo de nuevo?"), tr("El primer envío se cortó al final y pudo haber llegado. Si lo envías de nuevo, la otra persona podría recibirlo dos veces.").into(), tr("Enviar de nuevo")),
            Pregunta::Baja(b, de) => {
                let (d, si) = recibido::explicar(b, de);
                (tr("¿Cancelar esta suscripción?"), d, si)
            }
        };
        let mut fin = false;
        let m = egui::Modal::new(egui::Id::unique("pregunta")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(t).size(17.0).strong().color(kit::texto()));
            ui.label(RichText::new(d).color(kit::tenue()));
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::destructivo(ui, si, true) {
                    fin = true;
                    match &q {
                        Pregunta::EliminarDelServidor(v, _) => {
                            self.motor.eliminar(v);
                            self.elegidos.clear();
                            self.cerrar_lectura();
                        }
                        Pregunta::QuitarCuenta(id, _) => {
                            self.motor.quitar_cuenta(*id);
                            self.ambito = Ambito::Todas;
                            self.cerrar_lectura();
                        }
                        Pregunta::DescartarBorrador(id) => self.descartar(*id),
                        Pregunta::Vaciar(c) => self.motor.pedir(0, Orden::Vaciar(*c)),
                        Pregunta::BorrarCarpeta(id, _) => {
                            if let Some(x) = self.carpetas.iter().find(|x| x.id == *id) {
                                self.motor.pedir(x.cuenta, Orden::BorrarCarpeta(*id));
                            }
                        }
                        Pregunta::Enlace(_, u) => crate::abrir(u, ""),
                        Pregunta::Baja(b, _) => self.darse_de_baja(b),
                        Pregunta::ReenviarDudoso(id) => {
                            if let Some(b) = self.borradores.iter().find(|b| b.id == *id) {
                                self.motor.pedir_envio(b.cuenta, b.id, ahora());
                            }
                        }
                    }
                }
                fin |= kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        if fin || m.should_close() {
            self.pregunta = None;
        }
    }

    fn dialogo_pedir(&mut self, ctx: &egui::Context) {
        let Some((q, mut t)) = self.pedir.take() else { return };
        let (titulo, ayuda) = match &q {
            Pedir::CarpetaNueva(_) => (tr("Carpeta nueva"), tr("Usa «/» para crearla dentro de otra: Trabajo/Facturas.")),
            Pedir::RenombrarCarpeta(_) => (tr("Cambiar el nombre"), tr("Cambia también en el servidor.")),
            Pedir::Etiqueta(_) => (tr("Etiqueta nueva"), tr("Se guarda en el servidor si tu proveedor lo permite.")),
        };
        let (mut listo, mut fin) = (false, false);
        let m = egui::Modal::new(egui::Id::unique("pedir")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(titulo).size(17.0).strong().color(kit::texto()));
            let r = kit::buscar(ui, &mut t, "", 330.0);
            if ctx.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            listo = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            kit::chico(ui, ayuda);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                listo |= kit::primario(ui, tr("Guardar"), !t.trim().is_empty());
                fin = kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        if listo && !t.trim().is_empty() {
            let t = t.trim().to_string();
            match q {
                Pedir::CarpetaNueva(c) => self.motor.pedir(c, Orden::CrearCarpeta(t)),
                Pedir::RenombrarCarpeta(f) => {
                    if let Some(x) = self.carpetas.iter().find(|x| x.id == f) {
                        self.motor.pedir(x.cuenta, Orden::RenombrarCarpeta(f, t));
                    }
                }
                Pedir::Etiqueta(v) => self.motor.etiquetar(&v, &t, true),
            }
        } else if !fin && !m.should_close() {
            self.pedir = Some((q, t));
        }
    }

    fn ver_avisos(&mut self, ctx: &egui::Context) {
        if self.avisos.is_empty() && self.deshacer.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(400));
        let mut quitar = None;
        let mut volver = false;
        egui::Area::new(egui::Id::unique("avisos")).anchor(Align2::RIGHT_BOTTOM, [-16.0, -16.0]).order(egui::Order::Foreground).show(ctx, |ui| {
            let marco = |mal: bool| egui::Frame::new().fill(kit::mezcla(kit::tarjeta(), kit::texto(), 0.06)).stroke(egui::Stroke::new(1.0, if mal { kit::peligro() } else { kit::borde() })).corner_radius(kit::rc()).inner_margin(egui::Margin::symmetric(14, 10));
            if let Some((_, _, t, _)) = &self.deshacer {
                marco(false).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t).color(kit::texto()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| volver = ui.link(RichText::new(tr("Deshacer")).strong()).clicked());
                    });
                });
            }
            for (i, (_, t, mal)) in self.avisos.iter().enumerate().rev().take(4) {
                let r = marco(*mal).show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.add(egui::Label::new(RichText::new(t).color(kit::texto())).wrap());
                });
                if r.response.interact(Sense::click()).clicked() {
                    quitar = Some(i);
                }
            }
        });
        if volver {
            self.deshacer_ultimo();
        }
        if let Some(i) = quitar {
            self.avisos.remove(i);
        }
    }
    pub(crate) fn deshacer_ultimo(&mut self) {
        match self.deshacer.take().map(|d| d.3) {
            Some(Deshacer::Mover(v)) => {
                self.motor.mover(&v);
            }
            Some(Deshacer::Envio(id)) => {
                let ok = self.motor.al().cancelar_envio(id);
                self.motor.cambio();
                let b = self.motor.al().borrador(id);
                match b.filter(|_| ok) {
                    Some(b) => self.escribir(b),
                    None => self.avisar(tr("Ya salió: no se puede deshacer."), true),
                }
            }
            None => {}
        }
    }

    /// Los atajos. Las letras solas valen cuando no se esta escribiendo.
    fn teclas(&mut self, ctx: &egui::Context) {
        if self.pregunta.is_some() || self.pedir.is_some() || self.momento.is_some() {
            return;
        }
        let t = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        let (ctrl, shift) = (Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT);
        if t(ctrl, Key::N) && !self.cuentas.is_empty() {
            return self.escribir(Borrador::default());
        }
        if t(Modifiers::NONE, Key::F5) {
            self.motor.revisar();
        }
        if !matches!(self.vista, Vista::Correo(_)) || self.redactor.is_some() {
            return;
        }
        if t(ctrl, Key::F) {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("buscar_correo")));
        }
        if t(shift, Key::R) {
            return self.responder_abierto(true);
        }
        if t(ctrl, Key::R) {
            return self.responder_abierto(false);
        }
        if t(ctrl, Key::Z) && ctx.memory(|m| m.focused().is_none()) {
            return self.deshacer_ultimo();
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        for (k, d) in [(Key::ArrowDown, 1i64), (Key::ArrowUp, -1), (Key::J, 1), (Key::K, -1)] {
            if t(Modifiers::NONE, k) {
                self.paso(d, ctx);
            }
        }
        if t(Modifiers::NONE, Key::Escape) {
            if self.elegidos.is_empty() { self.cerrar_lectura() } else { self.elegidos.clear() }
        }
        if t(ctrl, Key::A) {
            self.elegidos = self.lista.iter().map(|m| m.id).collect();
        }
        let sel = self.en_mano();
        if sel.is_empty() {
            return;
        }
        if t(Modifiers::NONE, Key::E) {
            self.llevar(&sel, Tipo::Archivados);
        }
        if t(Modifiers::NONE, Key::Delete) {
            self.llevar(&sel, Tipo::Papelera);
        }
        if t(Modifiers::NONE, Key::S) {
            let si = !sel.iter().all(|m| m.importante);
            self.marcar(&sel, almacen::Marca::Importante, si);
        }
        if t(Modifiers::NONE, Key::U) {
            let si = !sel.iter().all(|m| m.leido);
            self.marcar(&sel, almacen::Marca::Leido, si);
        }
        if t(Modifiers::NONE, Key::P) {
            let si = !sel.iter().all(|m| m.pendiente);
            self.marcar(&sel, almacen::Marca::Pendiente, si);
        }
    }

    fn pintar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        kit::lienzo(ui);
        self.refrescar(&ctx);
        let sola = self.ajustes.disposicion == Disposicion::Lectura && (self.abierta.is_some() || self.redactor.is_some()) && matches!(self.vista, Vista::Correo(_) | Vista::Borradores | Vista::Programados);
        if !sola {
            egui::Panel::left("riel").exact_size(52.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 6, top: 12, bottom: 12 })).show(ui, |ui| self.riel(ui));
        }
        // Un .eml se lee aunque no haya ninguna cuenta.
        if self.cuentas.is_empty() && self.abierta.as_ref().is_some_and(|r| r.id < 0) {
            egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| self.leer(ui, true));
            return;
        }
        if self.cuentas.is_empty() && !matches!(self.vista, Vista::Opciones(_)) {
            egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
                kit::vacio(ui, "red", tr("Todo tu correo en un solo lugar"), tr("Conecta una cuenta para empezar. Tus contraseñas se guardan cifradas y solo en este equipo."));
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if kit::primario(ui, tr("Conectar una cuenta"), true) {
                        self.ir(Vista::Opciones(opciones::Pagina::Cuentas));
                        self.alta.abrir();
                    }
                });
            });
            return;
        }
        match self.vista.clone() {
            Vista::Opciones(p) => self.ver_opciones(ui, p),
            Vista::Contactos => self.ver_contactos(ui),
            v => {
                // En una ventana angosta las carpetas se esconden solas: lo primero es poder leer.
                let ancho = ctx.content_rect().width();
                if !sola && self.ajustes.lateral && ancho > 900.0 {
                    egui::Panel::left("lateral").default_size(224.0).size_range(180.0..=340.0).resizable(true).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 10, top: 12, bottom: 8 })).show(ui, |ui| self.lateral(ui));
                }
                let leyendo = self.abierta.is_some() || self.redactor.is_some();
                let dividida = self.ajustes.disposicion == Disposicion::Dividida && ancho > 820.0;
                let lista = |s: &mut App, ui: &mut Ui| match v {
                    Vista::Borradores | Vista::Programados => s.lista_borradores(ui),
                    _ => s.ver_lista(ui),
                };
                // Lista y lectura comparten una misma hoja, separadas por una linea que se arrastra.
                let hoja = kit::centro().inner_margin(egui::Margin::ZERO).outer_margin(egui::Margin { left: if sola { 8 } else { 0 }, right: 8, top: 8, bottom: 8 });
                egui::CentralPanel::default().frame(hoja).show(ui, |ui| {
                    let marco = egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 6, top: 10, bottom: 4 });
                    if dividida {
                        egui::Panel::left("lista").default_size(370.0).size_range(270.0..=620.0).resizable(true).frame(marco).show(ui, |ui| lista(self, ui));
                    } else if !leyendo {
                        egui::CentralPanel::default().frame(marco).show(ui, |ui| lista(self, ui));
                        return;
                    }
                    egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 8, top: 10, bottom: 8 })).show(ui, |ui| if self.redactor.is_some() { self.redactar(ui) } else { self.leer(ui, !dividida) });
                });
            }
        }
    }

    fn encima(&mut self, ctx: &egui::Context) {
        self.dialogo_limpieza(ctx);
        self.dialogo_politica(ctx);
        self.dialogo_alta(ctx);
        self.dialogo_momento(ctx);
        self.dialogo_pedir(ctx);
        self.preguntar(ctx);
        self.ver_avisos(ctx);
    }

    /// Otra copia que se abrio, o un aviso que se toco: «vantel-mail:123» o «mailto:ana@x.cl».
    fn atender_pedidos(&mut self, ctx: &egui::Context) {
        for (t, mal) in crate::medios::vaciar(&self.bajas) {
            self.avisar(t, mal);
        }
        let soltados: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().to_string()).filter(|p| p.to_lowercase().ends_with(".eml")).collect());
        if self.redactor.is_none() && !soltados.is_empty() {
            self.entrantes.lock().unwrap_or_else(|e| e.into_inner()).extend(soltados);
        }
        // Los correos guardados en un archivo se abren igual; lo demas necesita una cuenta.
        let emls: Vec<String> = {
            let mut l = self.entrantes.lock().unwrap_or_else(|e| e.into_inner());
            let (si, no) = std::mem::take(&mut *l).into_iter().partition(|p| p.to_lowercase().ends_with(".eml") && std::path::Path::new(p).is_file());
            *l = no;
            si
        };
        if let Some(p) = emls.last() {
            self.abrir_eml(ctx, std::path::Path::new(p));
        }
        // Sin cuentas no hay con que escribir: lo pedido espera a que se conecte una.
        if self.cuentas.is_empty() {
            return;
        }
        let v = std::mem::take(&mut *self.entrantes.lock().unwrap_or_else(|e| e.into_inner()));
        for p in v {
            if let Some(id) = p.strip_prefix(avisos::PROTOCOLO).and_then(|r| r.trim_start_matches(':').trim_matches('/').parse::<i64>().ok()) {
                self.ir(Vista::Correo(Filtro::Tipo(Tipo::Entrada)));
                self.abrir_mensaje(id);
            } else if let Some(b) = redactor::de_mailto(&p) {
                self.escribir(b);
            } else if let Some(x) = crate::enviar::de_argumento(&p) {
                // Lo mando otra app de Vantel: aqui los adjuntos si valen, los eligio la persona.
                self.escribir(Borrador { asunto: mime::una_linea(&x.titulo), cuerpo: rico::Rico::de_texto(&x.texto), adjuntos: x.archivos.iter().map(|a| a.display().to_string()).collect(), ..Default::default() });
            }
        }
    }
}

/// Fecha y hora de este equipo: (año, mes, dia, hora, minuto).
pub fn hora_local(t: i64) -> (i32, u32, u32, u32, u32) {
    modelo::local(t)
}

/// Para el buscador de la barra: los correos que calzan, del mas nuevo al mas viejo (id, asunto, de quien).
/// Lee la base sin tocarla, aunque Mail este abierto.
pub fn buscar_rapido(t: &str, max: usize) -> Vec<(i64, String, String)> {
    let p = crate::config::carpeta().join("mail").join("mail.db");
    if t.chars().count() < 3 || !p.is_file() {
        return Vec::new();
    }
    let f = || -> rusqlite::Result<Vec<(i64, String, String)>> {
        let c = rusqlite::Connection::open_with_flags(&p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        c.busy_timeout(std::time::Duration::from_millis(300))?;
        let (d, v) = busqueda::compilar(t);
        let mut s = c.prepare(&format!("SELECT m.id, m.asunto, CASE WHEN m.de_nombre<>'' THEN m.de_nombre ELSE m.de_dir END FROM mensajes m WHERE m.carpeta IN (SELECT id FROM carpetas WHERE tipo NOT IN (4,5)) AND {d} ORDER BY m.orden DESC LIMIT {max}"))?;
        let r = s.query_map(rusqlite::params_from_iter(v), |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?.collect();
        r
    };
    f().unwrap_or_default()
}

/// Un correo como texto, para «Enviar a…»: el asunto, de quien es y lo que dice.
fn para_enviar(al: &almacen::Almacen, m: &Resumen) -> crate::enviar::Paquete {
    let texto = al.mensaje(m.id).and_then(|x| x.texto).unwrap_or_else(|| m.vista.clone());
    let de = if m.de.is_empty() { m.de_dir.clone() } else { format!("{} <{}>", m.de, m.de_dir) };
    crate::enviar::Paquete::texto(&m.asunto, &format!("{de}\n\n{}", texto.trim()))
}

fn titulo(ui: &mut Ui, t: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(t.to_uppercase()).size(11.0).strong().color(kit::tenue()));
    });
    ui.add_space(2.0);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.atender_pedidos(&ctx);
        self.teclas(&ctx);
        self.pintar(ui);
        self.encima(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.cerrar_redactor();
        }
    }
}

#[cfg(test)]
pub(crate) use pruebas::foto;

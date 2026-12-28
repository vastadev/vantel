//! Vantel Descargas (`vantel.exe --descargas [enlace]`): la ventana del gestor de descargas.
//!
//! Corre en su propio proceso. Si ya esta abierta, la segunda copia le pasa el enlace y se
//! cierra. El trabajo lo hace `motor` en hilos: la ventana solo muestra y da ordenes.

mod ftp;
mod hls;
pub mod motor;
mod navegador;
pub mod nombres;
mod paginas;
pub mod puente;
#[cfg(test)]
mod pruebas;
mod sitios;
mod torrent;

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use eframe::egui;
use egui::{Align, Layout, RichText, Sense, Vec2};

use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};
use crate::kit;
use motor::{se_baja, Datos, Estado, Motor, Opciones, Tarea};
use motor::llave;
use nombres::{es_enlace, tipo_de};

const ALTO_FILA: f32 = 64.0;

#[derive(Clone, Copy, PartialEq)]
enum Vista {
    Todas,
    Activas,
    Pausadas,
    Listas,
    Fallidas,
    Opciones,
}

impl Vista {
    fn tiene(self, e: Estado) -> bool {
        match self {
            Vista::Todas => true,
            Vista::Activas => matches!(e, Estado::Bajando | Estado::EnCola | Estado::Elegir),
            Vista::Pausadas => e == Estado::Pausada,
            Vista::Listas => e == Estado::Lista,
            Vista::Fallidas => matches!(e, Estado::Error | Estado::Pagina),
            Vista::Opciones => false,
        }
    }
}

/// Lo que se esta eligiendo de una carpeta o un torrent.
struct Eleccion {
    id: u64,
    marcas: Vec<bool>,
    carpeta: std::path::PathBuf,
    filtro: String,
}

struct App {
    eligiendo: Option<Eleccion>,
    motor: Arc<Motor>,
    vista: Vista,
    enlace: String,
    filtro: String,
    aviso: Option<String>,
    /// Enlaces que dejo otra copia del programa.
    entrantes: crate::medios::Buzon<String>,
    /// Enlace del portapapeles que se ofrece, y el ultimo que ya se ofrecio.
    ofrecido: Option<String>,
    visto: String,
    con_foco: bool,
    terminadas: usize,
    preguntar_cierre: bool,
    /// Escribiendo el SHA-256 que tiene que dar una descarga: (id, texto).
    sha: Option<(u64, String)>,
    /// Agregadas en esta sesion cuya pagina aun no se abre sola.
    recientes: Vec<u64>,
    fallos: crate::medios::Buzon<String>,
}

/// Enlaces que vienen en la linea de comandos.
fn enlaces_pedidos() -> Vec<String> {
    std::env::args().skip(1).map(|a| a.trim_matches('"').to_string()).filter(|a| se_baja(a) || puente::es_captura(a)).collect()
}

pub fn ejecutar() {
    // De aqui salen el idioma y el nombre de su ventana.
    let _ = crate::config::cargar();
    // Lo abrio el navegador para pasarle un enlace: contesta y termina.
    if puente::me_llama_un_navegador() {
        return puente::atender();
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(p) = args.windows(2).find(|a| a[0] == "--esperar").and_then(|a| a[1].parse().ok()) {
        esperar_proceso(p);
    }
    let nuevos = enlaces_pedidos();
    if !kit::unica("descargas", &nuevos) {
        return;
    }
    let motor = Motor::abrir(crate::config::carpeta().join("descargas.json"));
    for u in nuevos {
        match puente::recoger(&u) {
            Some(c) => motor.agregar_captura(c),
            None => {
                motor.agregar(&u, None, None, "");
            }
        }
    }
    let m = motor.clone();
    kit::abrir(crate::i18n::tr("Vantel Descargas"), include_bytes!("../../assets/logo/apps/rgba/vantel-descargas-96.rgba"), [980.0, 640.0], [640.0, 420.0], move |ctx| {
        let c = ctx.clone();
        m.al_cambiar(move || c.request_repaint());
        let app = App::nueva(m);
        kit::vigilar("descargas", ctx, app.entrantes.clone());
        app
    });
    seguir_sin_ventana(&motor);
    motor.cerrar();
}

fn esperar_proceso(pid: u32) {
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, 8000);
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
    }
}

/// La ventana se cerro con algo bajando: se termina igual, y el programa se cierra al acabar. Si
/// mientras tanto piden otra cosa o abren la app, una copia nueva sigue con su ventana.
fn seguir_sin_ventana(motor: &Arc<Motor>) {
    let o = motor.opciones();
    // Fuera de su horario no se queda esperando toda la noche.
    if !o.seguir_cerrada || motor.activas() == 0 {
        return;
    }
    while motor.pendientes() {
        if let Some(p) = kit::pedidos_nuevos("descargas") {
            motor.cerrar();
            let mut c = std::process::Command::new(crate::asociaciones::exe_para("--descargas"));
            c.args(["--descargas", "--esperar"]).arg(std::process::id().to_string()).args(p);
            let _ = c.spawn();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        // Se acabo su horario.
        if motor.activas() == 0 && motor.opciones().horario {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if motor.activas() == 0 {
                return;
            }
        }
    }
}

/// «quedan 4 min».
fn falta(d: &Datos, v: u64) -> Option<String> {
    if v < 1024 || d.total <= d.bajado || d.hls.is_some() {
        return None;
    }
    let s = (d.total - d.bajado) / v;
    Some(match s {
        0..=59 => fmt("quedan {} s", &[&s]),
        60..=3599 => fmt("quedan {} min", &[&(s / 60)]),
        _ => fmt("quedan {} h {} min", &[&(s / 3600), &(s / 60 % 60)]),
    })
}

fn detalle(d: &Datos, t: &Tarea) -> String {
    let de = if d.total > 0 { fmt("{} de {}", &[&tamano(d.bajado), &tamano(d.total)]) } else { tamano(d.bajado) };
    match d.estado {
        Estado::EnCola => tr("En cola").into(),
        Estado::Pausada => format!("{} · {de}", tr("En pausa")),
        Estado::Error => d.error.clone(),
        Estado::Pagina => tr("Es una página, no un archivo. Ábrela y elige ahí qué descargar.").into(),
        Estado::Elegir => format!("{} · {}", fmt("{} archivos para elegir", &[&d.elementos.len()]), tamano(d.total)),
        Estado::Bajando if sitios::es_conocido(&d.url) && d.bajado == 0 && d.real.is_empty() && d.clave.is_empty() => tr("Mirando qué hay en el enlace…").into(),
        Estado::Lista if torrent::se_comparte(d.id) => format!("{} · {}", tamano(d.bajado), tr("Compartiendo")),
        Estado::Lista if d.torrent => format!("{} · Torrent", tamano(d.bajado)),
        Estado::Lista if d.calza == Some(true) => format!("{} · {}", tamano(d.bajado), tr("Coincide con el SHA-256")),
        Estado::Lista => {
            let host = d.url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or("");
            format!("{} · {host}", tamano(d.bajado))
        }
        Estado::Bajando if torrent::es_magnet(&d.url) && d.total == 0 => tr("Buscando quién comparte este torrent…").into(),
        Estado::Bajando => {
            let (v, c) = (t.velocidad.load(Relaxed), t.conexiones.load(Relaxed));
            let mut p = vec![de];
            if v > 0 {
                p.push(format!("{}/s", tamano(v)));
            }
            p.extend(falta(d, v));
            if d.torrent && c == 0 && v == 0 {
                p.push(tr("esperando a alguien que lo comparta").into());
            }
            if c > 1 {
                p.push(fmt("{} conexiones", &[&c]));
            }
            p.join(" · ")
        }
    }
}

fn mostrar(d: &Datos) {
    let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&d.carpeta).spawn();
}

impl App {
    fn nueva(motor: Arc<Motor>) -> App {
        let terminadas = motor.lista().iter().filter(|t| t.datos().estado == Estado::Lista).count();
        App { eligiendo: None, motor, vista: Vista::Todas, enlace: String::new(), filtro: String::new(), aviso: None, entrantes: Arc::default(), ofrecido: None, visto: String::new(), con_foco: false, terminadas, preguntar_cierre: false, sha: None, recientes: Vec::new(), fallos: Arc::default() }
    }

    fn agregar(&mut self, texto: &str) {
        if let Some(c) = puente::recoger(texto) {
            self.vista = Vista::Todas;
            return self.motor.agregar_captura(c);
        }
        // La ruta de un .torrent puede llevar espacios.
        let partes: Vec<&str> = if se_baja(texto.trim()) && !es_enlace(texto.trim()) { vec![texto.trim()] } else { texto.split_whitespace().collect() };
        let ids: Vec<u64> = partes.iter().filter_map(|u| self.motor.agregar(u, None, None, "")).collect();
        let n = ids.len();
        self.recientes.extend(ids);
        self.aviso = (n == 0).then(|| tr("Eso no es un enlace. Tiene que empezar con http://, https:// o magnet:").into());
        if n > 0 {
            self.enlace.clear();
            self.vista = Vista::Todas;
        }
    }

    /// Abre la pagina del enlace para elegir el archivo ahi. Lo elegido entra a la lista y la pagina
    /// sale de ella.
    fn abrir_pagina(&self, t: &Arc<Tarea>, d: &Datos) {
        let (m, t, fallos) = (self.motor.clone(), t.clone(), self.fallos.clone());
        navegador::abrir(
            if d.referer.is_empty() { d.url.clone() } else { d.referer.clone() },
            move |c| {
                m.agregar_captura(c);
                m.quitar(&t);
            },
            move |e| fallos.lock().unwrap_or_else(|e| e.into_inner()).push(e),
        );
    }

    fn lateral(&mut self, ui: &mut egui::Ui, datos: &[(Arc<Tarea>, Datos)]) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let cuenta = |v: Vista| datos.iter().filter(|d| v.tiene(d.1.estado)).count();
        for (v, i, n) in [(Vista::Todas, "menu", tr("Todas")), (Vista::Activas, "bajada", tr("Activas")), (Vista::Pausadas, "pausa", tr("En pausa")), (Vista::Listas, "documento", tr("Terminadas")), (Vista::Fallidas, "reiniciar", tr("Con error"))] {
            if kit::entrada(ui, i, n, Some(cuenta(v)), self.vista == v).clicked() {
                self.vista = v;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if kit::entrada(ui, "ajustes", tr("Opciones"), None, self.vista == Vista::Opciones).clicked() {
                self.vista = Vista::Opciones;
            }
            let v: u64 = datos.iter().map(|d| d.0.velocidad.load(Relaxed)).sum();
            // Mientras baja algo: la velocidad de todo junto y cuanto va del total.
            if v > 0 {
                let activas = datos.iter().filter(|d| matches!(d.1.estado, Estado::Bajando));
                let (suma, n) = activas.filter_map(|d| d.1.fraccion()).fold((0.0, 0), |a, f| (a.0 + f, a.1 + 1));
                kit::medidor(ui, tr("Velocidad"), &format!("{}/s", tamano(v)), if n > 0 { suma / n as f32 } else { 0.0 }, kit::acento());
            }
        });
    }

    fn cabecera(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let r = kit::buscar(ui, &mut self.enlace, tr("Pega uno o varios enlaces"), ui.available_width() - 112.0);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if kit::primario(ui, tr("Descargar"), !self.enlace.trim().is_empty()) || (enter && !self.enlace.trim().is_empty()) {
                let e = std::mem::take(&mut self.enlace);
                self.enlace = e.clone();
                self.agregar(&e);
            }
        });
        if let Some(a) = &self.aviso {
            ui.label(RichText::new(a).color(kit::peligro()));
        }
        if let Some(u) = self.ofrecido.clone() {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(kit::icono("portapapeles", 18.0, kit::tinta_acento()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if kit::boton_icono(ui, "mas", tr("Descargar"), true).clicked() {
                            self.agregar(&u);
                            self.ofrecido = None;
                        }
                        if kit::secundario(ui, tr("No"), true) {
                            self.ofrecido = None;
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            kit::truncado(ui, RichText::new(fmt("Copiaste un enlace: {}", &[&u])).color(kit::texto()));
                        });
                    });
                });
            });
        }
    }

    fn fila(&mut self, ui: &mut egui::Ui, t: &Arc<Tarea>, d: &Datos) {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ALTO_FILA), Sense::click());
        let color = match d.estado {
            Estado::Error => kit::peligro(),
            Estado::Pausada | Estado::EnCola | Estado::Pagina | Estado::Elegir => kit::tenue(),
            _ => kit::acento(),
        };
        let f = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.1);
        ui.painter().rect(r, kit::rt(), kit::mezcla(kit::tarjeta(), kit::texto(), 0.03 * f), kit::pelo(kit::tarjeta()), egui::StrokeKind::Inside);
        let dentro = r.shrink2(Vec2::new(14.0, 8.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(dentro).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut ui;
        // El tipo de archivo sobre una placa con el color de su estado: se distingue de reojo.
        let (z, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        ui.painter().rect_filled(z, kit::rc(), kit::mezcla(kit::tarjeta(), color, 0.14));
        kit::pintar_icono(ui.painter(), z.center(), tipo_de(&d.nombre).icono(), 21.0, color);
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if kit::boton_icono(ui, "basura", tr("Quitar de la lista"), false).clicked() {
                self.motor.quitar(t);
            }
            match d.estado {
                Estado::Bajando | Estado::EnCola => {
                    if kit::boton_icono(ui, "pausa", tr("Pausar"), false).clicked() {
                        self.motor.pausar(t);
                    }
                }
                Estado::Pausada => {
                    if kit::boton_icono(ui, "play", tr("Seguir"), false).clicked() {
                        self.motor.seguir(t);
                    }
                }
                Estado::Error => {
                    if kit::boton_icono(ui, "reiniciar", tr("Reintentar"), false).clicked() {
                        self.motor.seguir(t);
                    }
                    if es_enlace(&d.url) && kit::boton_icono(ui, "red", tr("Abrir la página para elegir ahí"), false).clicked() {
                        self.abrir_pagina(t, d);
                    }
                }
                Estado::Elegir => {
                    if kit::primario(ui, tr("Elegir archivos"), true) {
                        self.abrir_eleccion(d);
                    }
                }
                Estado::Pagina => {
                    if kit::primario(ui, tr("Abrir la página"), true) {
                        self.abrir_pagina(t, d);
                    }
                }
                Estado::Lista => {
                    if kit::boton_icono(ui, "carpeta", tr("Mostrar en la carpeta"), false).clicked() {
                        mostrar(d);
                    }
                }
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(if matches!(d.estado, Estado::Lista | Estado::Pagina | Estado::Elegir) { 6.0 } else { 1.0 });
                kit::truncado(ui, RichText::new(&d.nombre).strong().color(kit::texto()));
                kit::truncado(ui, RichText::new(detalle(d, t)).size(12.0).color(if d.estado == Estado::Error { kit::peligro() } else { kit::tenue() }));
                if !matches!(d.estado, Estado::Lista | Estado::Error | Estado::Pagina | Estado::Elegir) {
                    let f = if d.estado == Estado::Bajando { d.fraccion() } else { Some(d.fraccion().unwrap_or(0.0)) };
                    kit::avance(ui, f, color);
                }
            });
        });
        if resp.double_clicked() && d.estado == Estado::Lista {
            crate::abrir(&d.destino().to_string_lossy(), "");
        }
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            if d.estado == Estado::Lista && ui.button(tr("Abrir")).clicked() {
                crate::abrir(&d.destino().to_string_lossy(), "");
                ui.close();
            }
            if ui.button(tr("Mostrar en la carpeta")).clicked() {
                mostrar(d);
                ui.close();
            }
            if d.estado == Estado::Lista {
                crate::enviar::menu(ui, "descargas", || crate::enviar::Paquete::archivos(vec![d.destino()]));
            }
            if d.estado == Estado::Pagina && ui.button(tr("Guardar la página igual")).clicked() {
                llave(&t.d).guardar_pagina = true;
                self.motor.seguir(t);
                ui.close();
            }
            if torrent::se_comparte(d.id) && ui.button(tr("Dejar de compartir")).clicked() {
                torrent::dejar_de_compartir(d.id);
                ui.close();
            }
            if !d.torrent && ui.button(tr("Comprobar el SHA-256…")).clicked() {
                self.sha = Some((d.id, d.sha.clone()));
                ui.close();
            }
            if ui.button(tr("Copiar el enlace")).clicked() {
                crate::portapapeles::copiar_texto(&d.url);
                ui.close();
            }
            ui.separator();
            if ui.button(tr("Quitar de la lista")).clicked() {
                self.motor.quitar(t);
                ui.close();
            }
        });
    }

    fn lista(&mut self, ui: &mut egui::Ui, datos: &[(Arc<Tarea>, Datos)]) {
        let f = self.filtro.to_lowercase();
        let ver: Vec<_> = datos.iter().filter(|d| self.vista.tiene(d.1.estado) && (f.is_empty() || d.1.nombre.to_lowercase().contains(&f))).collect();
        ui.horizontal(|ui| {
            ui.set_min_height(kit::ALTO);
            ui.label(RichText::new(crate::tema::titulo(match self.vista {
                Vista::Activas => tr("Activas"),
                Vista::Pausadas => tr("En pausa"),
                Vista::Listas => tr("Terminadas"),
                Vista::Fallidas => tr("Con error"),
                _ => tr("Todas"),
            })).size(crate::diseno::tipo::TITULO).strong().color(kit::texto()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if datos.len() > 8 || !self.filtro.is_empty() {
                    kit::buscar(ui, &mut self.filtro, tr("Buscar…"), 160.0);
                }
                let hay = |e: &[Estado]| datos.iter().any(|d| e.contains(&d.1.estado));
                if hay(&[Estado::Lista]) && kit::secundario(ui, tr("Limpiar terminadas"), true) {
                    datos.iter().filter(|d| d.1.estado == Estado::Lista).for_each(|d| self.motor.quitar(&d.0));
                }
                if hay(&[Estado::Pausada, Estado::Error]) && kit::secundario(ui, tr("Seguir todas"), true) {
                    datos.iter().for_each(|d| self.motor.seguir(&d.0));
                }
                if hay(&[Estado::Bajando, Estado::EnCola]) && kit::secundario(ui, tr("Pausar todas"), true) {
                    datos.iter().for_each(|d| self.motor.pausar(&d.0));
                }
            });
        });
        if ver.is_empty() {
            let (t, d) = if datos.is_empty() { (tr("Aún no hay descargas"), tr("Pega un enlace arriba para empezar.")) } else { (tr("Nada por aquí"), "") };
            kit::vacio(ui, "bajada", t, d);
            return;
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ALTO_FILA, ver.len(), |ui, r| {
            for (t, d) in &ver[r] {
                self.fila(ui, t, d);
            }
        });
    }

    fn opciones(&mut self, ui: &mut egui::Ui) {
        let mut o: Opciones = self.motor.opciones();
        let antes = o.clone();
        kit::cabecera(ui, tr("Opciones"), "", |_| {});
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            kit::caja(ui, |ui| {
                kit::opcion(ui, tr("Carpeta"), &o.carpeta.display().to_string(), |ui| {
                    if kit::secundario(ui, tr("Cambiar…"), true) {
                        if let Some(c) = crate::ajustes::elegir_carpeta() {
                            o.carpeta = c.into();
                        }
                    }
                });
                kit::opcion(ui, tr("Ordenar por tipo"), tr("Guarda videos, música, documentos y programas en carpetas separadas."), |ui| {
                    kit::interruptor(ui, &mut o.por_tipo);
                });
                kit::opcion(ui, tr("Elegir antes de bajar"), tr("Si un enlace es una carpeta o un torrent, muestra la lista para marcar qué archivos quieres y dónde. Apagado, baja todo."), |ui| {
                    kit::interruptor(ui, &mut o.preguntar);
                });
                kit::opcion(ui, tr("Ofrecer lo que copio"), tr("Si copias un enlace a un archivo, al volver a esta ventana te pregunta si quieres bajarlo."), |ui| {
                    kit::interruptor(ui, &mut o.portapapeles);
                });
            });
            kit::caja(ui, |ui| {
                let quien = crate::asociaciones::quien_abre("torrent");
                let nuestro = quien.starts_with("Vantel");
                kit::opcion(ui, tr("Abrir los .torrent con Vantel"), &if nuestro { tr("Ya se abren con Vantel.").to_string() } else { fmt("Hoy se abren con: {}", &[&quien]) }, |ui| {
                    if !nuestro && kit::secundario(ui, tr("Elegir Vantel…"), true) {
                        crate::asociaciones::elegir_predeterminada("torrent");
                    }
                });
            });
            kit::caja(ui, |ui| {
                kit::opcion(ui, tr("Descargas a la vez"), tr("Las demás esperan en cola."), |ui| {
                    ui.add(egui::Slider::new(&mut o.simultaneas, 1..=10));
                });
                kit::opcion(ui, tr("Conexiones por archivo"), tr("Más conexiones suelen bajar más rápido. Si un sitio corta las descargas, prueba con menos."), |ui| {
                    ui.add(egui::Slider::new(&mut o.conexiones, 1..=32));
                });
                kit::opcion(ui, tr("Límite de velocidad"), tr("Entre todas las descargas, para no ocupar toda tu conexión."), |ui| {
                    kit::segmentos_de(ui, &mut o.limite_kb, &[(0, tr("Sin límite")), (1024, "1 MB/s"), (5 * 1024, "5 MB/s"), (20 * 1024, "20 MB/s")], 330.0);
                });
                kit::opcion(ui, tr("Solo a ciertas horas"), tr("Fuera de ese horario las descargas esperan en la cola."), |ui| {
                    if o.horario {
                        for (v, t) in [(&mut o.hasta, tr("a las")), (&mut o.desde, tr("de las"))] {
                            egui::ComboBox::from_id_salt(t).width(70.0).selected_text(format!("{v}:00")).show_ui(ui, |ui| {
                                for h in 0..24 {
                                    ui.selectable_value(v, h, format!("{h}:00"));
                                }
                            });
                            ui.label(RichText::new(t).color(kit::tenue()));
                        }
                    }
                    kit::interruptor(ui, &mut o.horario);
                });
                kit::opcion(ui, tr("Terminar aunque cierre la ventana"), tr("Lo que esté bajando sigue y te avisa la barra cuando termine. Después, el programa se cierra solo."), |ui| {
                    kit::interruptor(ui, &mut o.seguir_cerrada);
                });
                kit::opcion(ui, tr("Seguir compartiendo los torrents"), tr("Al terminar, los demás pueden seguir bajándolo de ti mientras esta ventana esté abierta. Usa tu conexión de subida."), |ui| {
                    kit::interruptor(ui, &mut o.compartir);
                });
                kit::opcion(ui, tr("Proxy"), tr("Solo si tu red lo exige: http://servidor:puerto. Los torrents y FTP no lo usan."), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut o.proxy).hint_text("http://10.0.0.1:8080").desired_width(220.0));
                });
            });
            kit::caja(ui, |ui| {
                let si = puente::conectado();
                kit::opcion(ui, tr("Conectar con el navegador"), tr("Clic derecho en un enlace > «Descargar con Vantel», o pasarle todas las descargas. Sirve en Chrome, Edge, Brave y Firefox."), |ui| {
                    if si && kit::secundario(ui, tr("Desconectar"), true) {
                        puente::desconectar();
                    }
                    if kit::secundario(ui, if si { tr("Ver la carpeta") } else { tr("Conectar…") }, true) {
                        match puente::conectar() {
                            Ok(d) => {
                                crate::portapapeles::copiar_texto(&d.display().to_string());
                                let _ = std::process::Command::new("explorer.exe").arg(&d).spawn();
                            }
                            Err(e) => self.aviso = Some(e),
                        }
                    }
                });
                if si {
                    kit::chico(ui, tr("La extensión todavía no está en las tiendas, así que se agrega a mano una vez. En Chrome, Edge o Brave: abre la página de extensiones (chrome://extensions), activa «Modo de desarrollador», pulsa «Cargar descomprimida» y elige esa carpeta (su ruta ya está copiada). En Firefox solo dura hasta cerrarlo: about:debugging > Este Firefox > Cargar complemento temporal."));
                }
            });
            kit::chico(ui, tr("Bajan archivos por HTTP y HTTPS y videos por trozos (.m3u8). También torrents: mientras bajan, tu equipo comparte lo que ya tiene con los demás; al terminar deja de compartir, salvo que actives la opción de arriba. Los videos protegidos no se pueden descargar."));
        });
        if o != antes {
            self.motor.poner_opciones(o);
        }
    }

    /// Enlaces que llegan sin escribirlos: otra copia, arrastrados o del portapapeles.
    fn entradas(&mut self, ctx: &egui::Context) {
        let nuevos = crate::medios::vaciar(&self.entrantes);
        for u in nuevos {
            self.agregar(&u);
        }
        // Un .torrent o un texto arrastrado a la ventana.
        let soltados: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().to_string()).filter(|p| !p.is_empty()).collect());
        for p in soltados {
            self.agregar(&p);
        }
        if let Some(e) = crate::medios::vaciar(&self.fallos).pop() {
            self.aviso = Some(e);
        }
        // Si lo recien pegado resulto ser una pagina o una carpeta, se abre sola (una vez).
        if !self.recientes.is_empty() {
            for t in self.motor.lista() {
                let d = t.datos();
                if !matches!(d.estado, Estado::EnCola) && self.recientes.contains(&d.id) && (d.estado != Estado::Bajando || d.bajado > 0) {
                    if d.estado == Estado::Elegir {
                        // De a una: las demas esperan su turno.
                        if self.eligiendo.is_some() {
                            continue;
                        }
                        self.abrir_eleccion(&d);
                        if !ctx.input(|i| i.focused) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                        }
                    }
                    self.recientes.retain(|i| *i != d.id);
                    if d.estado == Estado::Pagina {
                        self.abrir_pagina(&t, &d);
                    }
                }
            }
        }
        let foco = ctx.input(|i| i.focused);
        if foco && !self.con_foco && self.motor.opciones().portapapeles {
            if let Some(t) = crate::portapapeles::texto_actual().map(|t| t.trim().to_string()) {
                let archivo = torrent::es_magnet(&t) || (es_enlace(&t) && t.len() < 2000 && (tipo_de(&nombres::nombre_de_url(&t)) != nombres::Tipo::Otro || paginas::directo(&t).is_some() || sitios::es_conocido(&t)));
                if archivo && t != self.visto && !self.motor.lista().iter().any(|x| x.datos().url == t) {
                    self.visto = t.clone();
                    self.ofrecido = Some(t);
                }
            }
        }
        self.con_foco = foco;
        let listas = self.motor.lista().iter().filter(|t| t.datos().estado == Estado::Lista).count();
        if listas > self.terminadas && !foco {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        self.terminadas = listas;
    }

    fn abrir_eleccion(&mut self, d: &Datos) {
        self.eligiendo = Some(Eleccion { id: d.id, marcas: vec![true; d.elementos.len()], carpeta: d.carpeta.clone(), filtro: String::new() });
    }

    /// La lista para marcar que se baja y donde.
    fn elegir(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.eligiendo.take() else { return };
        let Some((t, d)) = self.motor.lista().into_iter().map(|t| (t.clone(), t.datos())).find(|x| x.1.id == e.id && x.1.estado == Estado::Elegir) else { return };
        let (mut aceptar, mut cerrar) = (false, false);
        let alto = (ctx.content_rect().height() - 300.0).clamp(120.0, 420.0);
        let m = egui::Modal::new(egui::Id::new("elegir")).show(ctx, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 80.0).clamp(380.0, 680.0));
            kit::truncado(ui, RichText::new(&d.nombre).size(17.0).strong().color(kit::texto()));
            let (n, peso) = d.elementos.iter().zip(&e.marcas).filter(|x| *x.1).fold((0usize, 0u64), |a, x| (a.0 + 1, a.1 + x.0.tam));
            ui.label(RichText::new(format!("{} · {}", fmt("{} de {} archivos", &[&n, &d.elementos.len()]), tamano(peso))).color(kit::tenue()));
            let f = e.filtro.to_lowercase();
            let ver: Vec<usize> = (0..d.elementos.len()).filter(|i| f.is_empty() || d.elementos[*i].nombre.to_lowercase().contains(&f)).collect();
            ui.horizontal(|ui| {
                // Con un filtro escrito, «Todos» y «Ninguno» son solo de los que se ven.
                for (t, v) in [(tr("Todos"), true), (tr("Ninguno"), false)] {
                    if kit::secundario(ui, t, true) {
                        ver.iter().for_each(|i| e.marcas[*i] = v);
                    }
                }
                if d.elementos.len() > 8 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        kit::buscar(ui, &mut e.filtro, tr("Buscar…"), 200.0);
                    });
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt(("elegir", d.id)).max_height(alto).auto_shrink([false, true]).show_rows(ui, 30.0, ver.len(), |ui, r| {
                for &i in &ver[r] {
                    let x = &d.elementos[i];
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, kit::rc(), kit::texto().gamma_multiply(0.05));
                    }
                    if resp.clicked() {
                        e.marcas[i] = !e.marcas[i];
                    }
                    let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                    u.checkbox(&mut e.marcas[i], "");
                    u.label(kit::icono(tipo_de(&x.nombre).icono(), 16.0, kit::tenue()));
                    u.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(if x.tam > 0 { tamano(x.tam) } else { String::new() }).size(12.0).color(kit::tenue()));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            kit::truncado(ui, RichText::new(&x.nombre).color(if e.marcas[i] { kit::texto() } else { kit::tenue() }));
                        });
                    });
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, e.marcas[i], &x.nombre));
                }
            });
            ui.add_space(6.0);
            kit::opcion(ui, tr("Guardar en"), &e.carpeta.display().to_string(), |ui| {
                if kit::secundario(ui, tr("Cambiar…"), true) {
                    if let Some(c) = crate::ajustes::elegir_carpeta() {
                        e.carpeta = c.into();
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                aceptar = kit::primario(ui, tr("Descargar"), n > 0);
                cerrar = kit::secundario(ui, tr("Ahora no"), true);
            });
        });
        if aceptar {
            let v: Vec<usize> = e.marcas.iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect();
            self.motor.aceptar(&t, &v, e.carpeta);
        } else if !cerrar && !m.should_close() {
            self.eligiendo = Some(e);
        }
    }

    /// Pega el SHA-256 que publica la pagina: si la descarga ya termino se compara altiro.
    fn pedir_sha(&mut self, ctx: &egui::Context) {
        let Some((id, mut t)) = self.sha.take() else { return };
        let (mut listo, mut cerrar) = (false, false);
        let m = egui::Modal::new(egui::Id::new("sha")).frame(kit::dialogo()).show(ctx, |ui| {
            ui.set_width(460.0);
            kit::titulo(ui, tr("Comprobar el SHA-256"), tr("Pega el que publica la página de la descarga. Si no coincide, el archivo está dañado o no es el original."));
            ui.add_space(6.0);
            ui.add(egui::TextEdit::singleline(&mut t).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                listo = kit::primario(ui, tr("Comprobar"), motor::sha_limpio(&t).is_some());
                cerrar = kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        if listo {
            if let (Some(x), Some(s)) = (self.motor.lista().into_iter().find(|x| llave(&x.d).id == id), motor::sha_limpio(&t)) {
                let lista = {
                    let mut d = llave(&x.d);
                    (d.sha, d.calza) = (s, None);
                    d.estado == Estado::Lista
                };
                if lista {
                    let m = self.motor.clone();
                    std::thread::spawn(move || {
                        if let Err(motor::Fallo::Error(e)) = motor::comprobar(&x) {
                            let mut d = llave(&x.d);
                            (d.estado, d.error) = (Estado::Error, e);
                        }
                        m.guardar();
                    });
                }
            }
        } else if !cerrar && !m.should_close() {
            self.sha = Some((id, t));
        }
    }

    fn cierre(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.motor.activas() > 0 && !self.preguntar_cierre && !self.motor.opciones().seguir_cerrada {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.preguntar_cierre = true;
        }
        if !self.preguntar_cierre {
            return;
        }
        let m = egui::Modal::new(egui::Id::new("cerrar")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(tr("Hay descargas en curso")).size(17.0).strong().color(kit::texto()));
            ui.label(RichText::new(tr("Si cierras, se detienen y siguen donde quedaron la próxima vez que abras Vantel Descargas.")).color(kit::tenue()));
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if kit::primario(ui, tr("Minimizar"), true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    self.preguntar_cierre = false;
                }
                if kit::secundario(ui, tr("Cerrar de todos modos"), true) {
                    self.motor.cerrar();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if m.should_close() {
            self.preguntar_cierre = false;
        }
    }

    fn pintar(&mut self, ui: &mut egui::Ui) {
        let datos: Vec<_> = self.motor.lista().into_iter().map(|t| (t.clone(), t.datos())).collect();
        kit::lienzo(ui);
        kit::panel_lateral(ui, "--descargas", |ui| self.lateral(ui, &datos));
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
            if self.vista == Vista::Opciones {
                self.opciones(ui);
            } else {
                self.cabecera(ui);
                ui.add_space(4.0);
                self.lista(ui, &datos);
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.entradas(&ctx);
        self.pintar(ui);
        self.elegir(&ctx);
        self.pedir_sha(&ctx);
        self.cierre(&ctx);
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let dir = std::env::temp_dir().join(format!("vantel-desc-foto-{}", std::process::id()));
    let mk = |id: u64, n: &str, e: &str, b: u64, t: u64, err: &str| serde_json::json!({"id": id, "url": format!("https://descargas.ejemplo.cl/{n}"), "nombre": n, "estado": e, "bajado": b, "total": t, "error": err, "carpeta": dir});
    std::fs::create_dir_all(&dir).unwrap();
    let j = serde_json::json!({"opciones": {"simultaneas": 1}, "tareas": [
        mk(5, "ubuntu-26.04-desktop-amd64.iso", "Pausada", 2_100_000_000, 5_900_000_000, ""),
        mk(4, "Clase 12 - Termodinámica.mp4", "Pausada", 310_000_000, 420_000_000, ""),
        mk(3, "Informe anual.pdf", "Lista", 8_400_000, 8_400_000, ""),
        mk(6, "ca6EO13c", "Pagina", 0, 0, ""),
        mk(2, "instalador-viejo.exe", "Error", 0, 90_000_000, "El archivo ya no está en el servidor."),
        mk(1, "fotos-viaje.zip", "Lista", 734_000_000, 734_000_000, "")]});
    std::fs::write(dir.join("l.json"), j.to_string()).unwrap();
    let mut a = App::nueva(Motor::abrir(dir.join("l.json")));
    a.ofrecido = Some("https://ejemplo.cl/canciones/album-completo.zip".into());
    crate::kit_foto::foto(&format!("descargas-{tema}"), 980, 560, tema, |ui| a.pintar(ui));
    a.vista = Vista::Opciones;
    crate::kit_foto::foto(&format!("descargas-opciones-{tema}"), 980, 560, tema, |ui| a.pintar(ui));
    // La lista para elegir, sobre la ventana.
    {
        let t = a.motor.lista()[0].clone();
        let mut d = llave(&t.d);
        d.nombre = "Clases de guitarra".into();
        d.estado = Estado::Elegir;
        d.elementos = [("Lección 1 - Acordes.mp4", 734_000_000u64), ("Lección 2 - Ritmo.mp4", 811_000_000), ("Extras/Partituras.pdf", 4_200_000), ("Extras/Audios.zip", 96_000_000)].iter().map(|(n, t)| sitios::Elemento { nombre: n.to_string(), tam: *t, ..Default::default() }).collect();
        let d2 = d.clone();
        drop(d);
        a.abrir_eleccion(&d2);
        a.eligiendo.as_mut().unwrap().marcas[1] = false;
    }
    a.vista = Vista::Todas;
    crate::kit_foto::foto(&format!("descargas-elegir-{tema}"), 980, 560, tema, |ui| {
        a.pintar(ui);
        let ctx = ui.ctx().clone();
        a.elegir(&ctx);
    });
    let _ = std::fs::remove_dir_all(&dir);
}

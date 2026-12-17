//! Actualizador de Vantel: la app (ventana propia, como Tareas o el Desinstalador) para ver los
//! programas con version nueva, elegir cuales actualizar, ignorar los que no interesan y volver a
//! ofrecer los ignorados.
//!
//! Corre en su propio proceso con su propia copia de `paquetes`: revisa al abrir y guarda los
//! ignorados en la config (la barra la relee sola). Despues de actualizar deja una marca para que
//! la barra vuelva a revisar y su numero quede al dia.

use std::collections::HashMap;
use std::time::Duration;

use eframe::egui;
use egui::{CornerRadius, RichText};

use crate::ajustes::{tarjeta, tenue, texto, verde};
use crate::paquetes::{self as pq, Paquete, Resultado};

fn tr(s: &'static str) -> &'static str {
    crate::i18n::tr(s)
}

/// Abre el actualizador en un proceso aparte (o trae al frente el que ya estaba abierto).
pub(crate) fn abrir() {
    crate::asociaciones::lanzar("--actualizador", &[]);
}

#[derive(PartialEq, Clone, Copy)]
enum Pest {
    Pendientes,
    Ignorados,
}

struct App {
    pest: Pest,
    filtro: String,
    ayuda: bool,
    /// Lo que se ve de cada programa ignorado en esta sesion (para mostrar nombre y versiones).
    vistos: HashMap<String, Paquete>,
    ignorados: Vec<String>,
}

fn titulo() -> &'static str {
    tr("Vantel Actualizador")
}

pub fn ejecutar() {
    // De aqui salen el idioma y el nombre de su ventana.
    let cfg = crate::config::cargar();
    // Una sola ventana: si ya esta abierta, se trae al frente.
    unsafe {
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE};
        if let Ok(m) = CreateMutexW(None, true, windows::core::w!("Local\\Vantel_actualizador")) {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(h) = FindWindowW(windows::core::w!("Window Class"), &windows::core::HSTRING::from(titulo())) {
                    let _ = ShowWindow(h, SW_RESTORE);
                    let _ = SetForegroundWindow(h);
                }
                return;
            }
            std::mem::forget(m);
        }
    }
    let mut c = cfg.paquetes.clone();
    // Los avisos los da la barra; aqui no se instala nada sin que se pida.
    c.avisar = false;
    c.auto = false;
    pq::configurar(&c, false);
    pq::revisar_ahora();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(titulo())
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-actualizador-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([820.0, 600.0])
            .with_min_inner_size([560.0, 380.0]),
        ..Default::default()
    };
    let ignorados = c.ignorados.clone();
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            Ok(Box::new(App { pest: Pest::Pendientes, filtro: String::new(), ayuda: false, vistos: HashMap::new(), ignorados }))
        }),
    );
}

/// Separa "fuente:id" en (nombre de la fuente, id).
fn partes(clave: &str) -> (&'static str, &str) {
    let (f, id) = clave.split_once(':').unwrap_or(("", clave));
    let fuente = pq::Fuente::TODAS.iter().find(|x| x.clave() == f).map(|x| x.nombre()).unwrap_or("");
    (fuente, id)
}

impl App {
    /// Guarda los ignorados en la config (la barra la relee sola) y los aplica aqui.
    fn guardar_ignorados(&mut self) {
        let mut cfg = crate::config::cargar();
        cfg.paquetes.ignorados = self.ignorados.clone();
        crate::config::guardar(&cfg);
        let mut c = cfg.paquetes.clone();
        c.avisar = false;
        c.auto = false;
        pq::configurar(&c, false);
    }

    fn ignorar(&mut self, p: &Paquete) {
        let k = p.clave();
        if !self.ignorados.contains(&k) {
            self.ignorados.push(k.clone());
        }
        self.vistos.insert(k, p.clone());
        self.guardar_ignorados();
    }

    /// Vuelve a ofrecer un programa ignorado (y revisa para que aparezca si tiene version nueva).
    fn designorar(&mut self, claves: &[String]) {
        self.ignorados.retain(|k| !claves.contains(k));
        self.guardar_ignorados();
        pq::revisar_ahora();
    }

    fn pendientes(&mut self, ui: &mut egui::Ui) {
        let (lista, revisando, instalando, elegidos, resultados, halladas, ultima) =
            pq::leer(|e| (e.lista.clone(), e.revisando, e.instalando, e.elegidos.clone(), e.resultados.clone(), e.halladas.clone(), e.ultima));
        let ocupado = revisando || instalando;
        ui.horizontal(|ui| {
            if ui.add_enabled(!ocupado, egui::Button::new(tr("Revisar"))).clicked() {
                pq::revisar_ahora();
            }
            if !lista.is_empty() {
                let todos = elegidos.len() == lista.len();
                if ui.add_enabled(!ocupado, egui::Button::new(if todos { tr("Ninguno") } else { tr("Todos") })).clicked() {
                    pq::alternar_todos();
                }
            }
            let n = elegidos.len();
            let b = egui::Button::new(RichText::new(crate::i18n::fmt("Actualizar ({})", &[&n])).color(crate::kit::sobre_acento())).fill(verde()).corner_radius(CornerRadius::same(8));
            if ui.add_enabled(!ocupado && n > 0, b).clicked() {
                pq::actualizar_elegidos();
            }
            ui.separator();
            let estado = if revisando {
                tr("Buscando versiones nuevas…").to_string()
            } else if instalando {
                tr("Actualizando…").to_string()
            } else {
                match pq::revisado_hace() {
                    Some(h) => crate::i18n::fmt("{} pendientes · revisado {}", &[&lista.len(), &h]),
                    None => tr("Sin revisar todavía").to_string(),
                }
            };
            if ocupado {
                ui.spinner();
            }
            ui.label(RichText::new(estado).color(tenue()));
        });
        ui.add_space(6.0);
        if lista.is_empty() {
            let t = if revisando {
                tr("Buscando versiones nuevas… (winget puede tardar un poco)")
            } else if ultima.is_none() {
                tr("Toca Revisar para buscar actualizaciones.")
            } else if halladas.is_empty() {
                tr("No se encontró winget, Scoop ni Chocolatey en este equipo.")
            } else {
                tr("Todo está al día.")
            };
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(t).size(15.0).color(tenue())));
            return;
        }
        let f = self.filtro.to_lowercase();
        let mut ignorar = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for p in lista.iter().filter(|p| f.is_empty() || p.nombre.to_lowercase().contains(&f) || p.id.to_lowercase().contains(&f)) {
                let k = p.clave();
                let res = resultados.get(&k);
                egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let mut on = elegidos.contains(&k);
                        if ui.add_enabled(!ocupado, egui::Checkbox::without_text(&mut on)).changed() {
                            pq::alternar(&k);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&p.nombre).strong().color(texto()));
                            let detalle = match res {
                                Some(Resultado::Fallo(m)) => m.clone(),
                                _ => format!("{} · {} · {} → {}", p.fuente.nombre(), p.id, p.actual, p.nueva),
                            };
                            ui.label(RichText::new(detalle).small().color(tenue()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match res {
                                Some(Resultado::EnCola) => {
                                    ui.label(RichText::new(tr("En cola")).color(tenue()));
                                }
                                Some(Resultado::Instalando) => {
                                    ui.label(RichText::new(tr("Instalando…")).color(crate::ajustes::c32(crate::tema::acento_a(1.0))));
                                    ui.spinner();
                                }
                                Some(Resultado::Listo) => {
                                    ui.label(RichText::new(tr("✓ Listo")).color(verde()));
                                }
                                Some(Resultado::Fallo(_)) => {
                                    ui.label(RichText::new(tr("✕ Error")).color(crate::kit::peligro()));
                                }
                                None => {}
                            }
                            if !ocupado && !matches!(res, Some(Resultado::Listo)) {
                                if ui.button(tr("Ignorar")).on_hover_text(tr("No volver a ofrecer este programa. Puedes deshacerlo en «Ignorados».")).clicked() {
                                    ignorar = Some(p.clone());
                                }
                                if ui.button(tr("Actualizar")).clicked() {
                                    pq::actualizar(vec![k.clone()]);
                                }
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some(p) = ignorar {
            self.ignorar(&p);
        }
    }

    fn ignorados(&mut self, ui: &mut egui::Ui) {
        for p in pq::leer(|e| e.ocultos.clone()) {
            self.vistos.insert(p.clave(), p);
        }
        ui.horizontal(|ui| {
            let n = self.ignorados.len();
            if ui.add_enabled(n > 0, egui::Button::new(tr("Volver a ofrecer todos"))).clicked() {
                let todos = self.ignorados.clone();
                self.designorar(&todos);
            }
            ui.separator();
            ui.label(RichText::new(tr("Estos programas no se revisan ni se actualizan solos.")).color(tenue()));
        });
        ui.add_space(6.0);
        if self.ignorados.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(tr("No has ignorado ningún programa.")).size(15.0).color(tenue())));
            return;
        }
        let f = self.filtro.to_lowercase();
        let mut quitar = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for k in self.ignorados.iter().filter(|k| f.is_empty() || k.to_lowercase().contains(&f) || self.vistos.get(*k).is_some_and(|p| p.nombre.to_lowercase().contains(&f))) {
                let (fuente, id) = partes(k);
                let visto = self.vistos.get(k);
                egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(visto.map(|p| p.nombre.as_str()).unwrap_or(id)).strong().color(texto()));
                            let detalle = match visto {
                                Some(p) => format!("{fuente} · {id} · {} → {}", p.actual, p.nueva),
                                None => format!("{fuente} · {id}"),
                            };
                            ui.label(RichText::new(detalle).small().color(tenue()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(tr("Volver a ofrecer")).on_hover_text(tr("Deja de ignorarlo: vuelve a aparecer si tiene versión nueva.")).clicked() {
                                quitar = Some(k.clone());
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some(k) = quitar {
            self.designorar(&[k]);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ocupado = pq::leer(|e| e.revisando || e.instalando);
        ctx.request_repaint_after(Duration::from_millis(if ocupado { 250 } else { 1000 }));
        egui::CentralPanel::default().frame(crate::kit::centro()).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                let n = pq::leer(|e| e.lista.len());
                let pend = format!("{} ({n})", tr("Pendientes"));
                let ign = format!("{} ({})", tr("Ignorados"), self.ignorados.len());
                if ui.selectable_label(self.pest == Pest::Pendientes, pend).clicked() {
                    self.pest = Pest::Pendientes;
                }
                if ui.selectable_label(self.pest == Pest::Ignorados, ign).clicked() {
                    self.pest = Pest::Ignorados;
                }
                ui.separator();
                ui.add(egui::TextEdit::singleline(&mut self.filtro).hint_text(tr("Buscar programa…")).desired_width(220.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ayuda::boton(ui) {
                        self.ayuda = !self.ayuda;
                    }
                    if ui.button(tr("Opciones")).on_hover_text(tr("Fuentes, cada cuánto revisar y actualizar solo")).clicked() {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", "paquetes"]).spawn();
                        }
                    }
                });
            });
            if self.ayuda {
                let mut a = true;
                crate::ayuda::ventana(
                    ui.ctx(),
                    &mut a,
                    &[
                        (crate::i18n::tr("Pendientes"), crate::i18n::tr("Programas con versión nueva según winget, Scoop, Chocolatey y pip.")),
                        (crate::i18n::tr("Marcar"), crate::i18n::tr("Marca los que quieras y toca Actualizar. También puedes actualizar uno solo con su botón.")),
                        (crate::i18n::tr("Ignorar"), crate::i18n::tr("Ese programa no se vuelve a ofrecer ni se actualiza solo.")),
                        (crate::i18n::tr("Ignorados"), crate::i18n::tr("La lista de lo que ignoraste. «Volver a ofrecer» lo deshace.")),
                        (crate::i18n::tr("Opciones"), crate::i18n::tr("Fuentes, cada cuánto revisar, avisos y actualizar solo (en la configuración de Vantel).")),
                    ],
                );
                self.ayuda = a;
            }
            ui.add_space(6.0);
            match self.pest {
                Pest::Pendientes => self.pendientes(ui),
                Pest::Ignorados => self.ignorados(ui),
            }
        });
    }
}

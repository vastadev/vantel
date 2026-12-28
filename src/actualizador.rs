//! La pagina «Actualizaciones» de Vantel Cleaner (hasta la 2.9 era una app aparte): los programas con
//! version nueva, elegir cuales actualizar, ignorar los que no interesan y volver a ofrecerlos.
//!
//! Corre en el proceso de Cleaner con su propia copia de `paquetes`: revisa al abrir y guarda los
//! ignorados en la config (la barra la relee sola). Despues de actualizar deja una marca para que
//! la barra vuelva a revisar y su numero quede al dia.

use std::collections::HashMap;
use std::time::Duration;

use eframe::egui;
use egui::RichText;

use crate::ajustes::{tenue, texto};
use crate::kit;
use crate::paquetes::{self as pq, Paquete, Resultado};

fn tr(s: &'static str) -> &'static str {
    crate::i18n::tr(s)
}

#[derive(PartialEq, Clone, Copy)]
enum Pest {
    Pendientes,
    Ignorados,
}

/// La pagina «Actualizaciones» de Cleaner.
pub(crate) struct App {
    pest: Pest,
    filtro: String,
    ayuda: bool,
    /// Lo que se ve de cada programa ignorado en esta sesion (para mostrar nombre y versiones).
    vistos: HashMap<String, Paquete>,
    ignorados: Vec<String>,
}

/// Separa "fuente:id" en (nombre de la fuente, id).
fn partes(clave: &str) -> (&'static str, &str) {
    let (f, id) = clave.split_once(':').unwrap_or(("", clave));
    let fuente = pq::Fuente::TODAS.iter().find(|x| x.clave() == f).map(|x| x.nombre()).unwrap_or("");
    (fuente, id)
}

impl App {
    pub(crate) fn nueva() -> Self {
        let mut c = crate::config::cargar().paquetes.clone();
        // Los avisos los da la barra; aqui no se instala nada sin que se pida.
        c.avisar = false;
        c.auto = false;
        pq::configurar(&c, false);
        pq::revisar_ahora();
        App { pest: Pest::Pendientes, filtro: String::new(), ayuda: false, vistos: HashMap::new(), ignorados: c.ignorados }
    }

    /// Cuantos programas tienen version nueva.
    pub(crate) fn cuantas() -> usize {
        pq::leer(|e| e.lista.len())
    }

    pub(crate) fn ocupada(&self) -> bool {
        pq::leer(|e| e.instalando)
    }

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
            if kit::secundario(ui, tr("Revisar"), !ocupado) {
                pq::revisar_ahora();
            }
            if !lista.is_empty() {
                let todos = elegidos.len() == lista.len();
                if kit::secundario(ui, if todos { tr("Ninguno") } else { tr("Todos") }, !ocupado) {
                    pq::alternar_todos();
                }
            }
            let n = elegidos.len();
            if kit::primario(ui, &crate::i18n::fmt("Actualizar ({})", &[&n]), !ocupado && n > 0) {
                pq::actualizar_elegidos();
            }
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
            kit::vacio(ui, if revisando { "reiniciar" } else if ultima.is_some() && !halladas.is_empty() { "estrella" } else { "subida" }, t, "");
            return;
        }
        let f = self.filtro.to_lowercase();
        let mut ignorar = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for p in lista.iter().filter(|p| f.is_empty() || p.nombre.to_lowercase().contains(&f) || p.id.to_lowercase().contains(&f)) {
                let k = p.clave();
                let res = resultados.get(&k);
                kit::marco().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let mut on = elegidos.contains(&k);
                        if ui.add_enabled_ui(!ocupado, |ui| kit::marca(ui, &mut on, "").changed()).inner {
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
                                    ui.label(RichText::new(tr("✓ Listo")).color(crate::kit::tinta_acento()));
                                }
                                Some(Resultado::Fallo(_)) => {
                                    ui.label(RichText::new(tr("✕ Error")).color(crate::kit::peligro()));
                                }
                                None => {}
                            }
                            if !ocupado && !matches!(res, Some(Resultado::Listo)) {
                                if kit::boton_icono(ui, "volumen_mute", tr("No volver a ofrecer este programa. Puedes deshacerlo en «Ignorados»."), false).clicked() {
                                    ignorar = Some(p.clone());
                                }
                                if kit::secundario(ui, tr("Actualizar"), true) {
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
            if kit::secundario(ui, tr("Volver a ofrecer todos"), n > 0) {
                let todos = self.ignorados.clone();
                self.designorar(&todos);
            }
            ui.label(RichText::new(tr("Estos programas no se revisan ni se actualizan solos.")).color(tenue()));
        });
        ui.add_space(6.0);
        if self.ignorados.is_empty() {
            kit::vacio(ui, "campana", tr("No has ignorado ningún programa."), "");
            return;
        }
        let f = self.filtro.to_lowercase();
        let mut quitar = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for k in self.ignorados.iter().filter(|k| f.is_empty() || k.to_lowercase().contains(&f) || self.vistos.get(*k).is_some_and(|p| p.nombre.to_lowercase().contains(&f))) {
                let (fuente, id) = partes(k);
                let visto = self.vistos.get(k);
                kit::marco().show(ui, |ui| {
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
                            if kit::secundario(ui, tr("Volver a ofrecer"), true) {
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

impl App {
    /// El contenido de la pagina, dentro de la hoja de Cleaner.
    pub(crate) fn pagina(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ocupado = pq::leer(|e| e.revisando || e.instalando);
        ctx.request_repaint_after(Duration::from_millis(if ocupado { 250 } else { 1000 }));
        {
            kit::cabecera(ui, tr("Actualizaciones"), "", |ui| {
                if crate::ayuda::boton(ui) {
                    self.ayuda = !self.ayuda;
                }
                if kit::boton_icono(ui, "ajustes", tr("Fuentes, cada cuánto revisar y actualizar solo"), false).clicked() {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", "paquetes"]).spawn();
                    }
                }
                kit::buscar(ui, &mut self.filtro, tr("Buscar programa…"), 200.0);
            });
            ui.add_space(4.0);
            let nombres = [(Pest::Pendientes, format!("{}  {}", tr("Pendientes"), Self::cuantas())), (Pest::Ignorados, format!("{}  {}", tr("Ignorados"), self.ignorados.len()))];
            kit::segmentos_de(ui, &mut self.pest, &nombres.each_ref().map(|x| (x.0, x.1.as_str())), ui.available_width().min(360.0));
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
        }
    }
}

#[cfg(test)]
pub(crate) fn ejemplo() -> App {
    let p = |fuente, id: &str, nombre: &str, a: &str, n: &str| Paquete { fuente, id: id.into(), nombre: nombre.into(), actual: a.into(), nueva: n.into(), donde: String::new() };
    let l = vec![p(pq::Fuente::Winget, "Mozilla.Firefox", "Mozilla Firefox", "145.0", "146.0.1"), p(pq::Fuente::Winget, "Git.Git", "Git", "2.51.0", "2.52.0"), p(pq::Fuente::Scoop, "ripgrep", "ripgrep", "14.1.0", "15.0.0"), p(pq::Fuente::Pip, "requests", "requests", "2.31.0", "2.32.5")];
    pq::ejemplo(l.clone(), &[l[1].clave()]);
    App { pest: Pest::Pendientes, filtro: String::new(), ayuda: false, vistos: l.iter().map(|p| (p.clave(), p.clone())).collect(), ignorados: vec![l[3].clave()] }
}

//! Ajustes > Aplicaciones > Administrar aplicaciones: que hay instalado, que esta activado y que se
//! puede agregar. Es parte de `ajustes`; el catalogo y lo que hace cada cambio viven en `modulos`.

use super::*;
use crate::i18n::{fmt, tr};
use crate::kit;
use crate::modulos::{self, Clase, Estado, Grupo, Modulo};

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Filtro {
    #[default]
    Todas,
    Instaladas,
    Disponibles,
}

/// Lo que esta pasando con el motor de PDF (se baja en otro hilo).
#[derive(Clone, PartialEq)]
enum Motor {
    Quieto,
    Bajando,
    Error(String),
}

static MOTOR: std::sync::Mutex<Motor> = std::sync::Mutex::new(Motor::Quieto);

fn motor() -> Motor {
    MOTOR.lock().map(|m| m.clone()).unwrap_or(Motor::Quieto)
}

fn bajar_motor(ctx: &egui::Context) {
    if let Ok(mut m) = MOTOR.lock() {
        if *m == Motor::Bajando {
            return;
        }
        *m = Motor::Bajando;
    }
    let ctx = ctx.clone();
    crate::hilo("motor de PDF", move || {
        let r = modulos::motor::instalar();
        if let Err(e) = &r {
            crate::config::log(&format!("Motor de PDF: {e}"));
        }
        *MOTOR.lock().unwrap_or_else(|e| e.into_inner()) = r.err().map_or(Motor::Quieto, Motor::Error);
        ctx.request_repaint();
    });
}

fn mb(b: u64) -> String {
    format!("{} MB", (b as f64 / 1_048_576.0).round().max(1.0))
}

impl Ajustes {
    fn icono_modulo(&mut self, ui: &mut egui::Ui, m: &Modulo, apagado: bool) {
        let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
        let fuerza = if apagado { 0.45 } else { 1.0 };
        match m.clase {
            Clase::App(b, _) => {
                let Some(a) = crate::asociaciones::APPS.iter().find(|a| a.0 == b) else { return };
                let t = self.iconos_apps_suite.entry(m.id).or_insert_with(|| ui.ctx().load_texture(m.id, egui::ColorImage::from_rgba_unmultiplied([96, 96], a.4), egui::TextureOptions::LINEAR));
                ui.painter().image(t.id(), r.shrink(1.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(fuerza));
            }
            Clase::Funcion => {
                ui.painter().rect_filled(r.shrink(1.0), crate::kit::rc(), mezcla(tarjeta(), texto(), 0.08));
                kit::pintar_icono(ui.painter(), r.center(), m.icono, 20.0, mezcla(tarjeta(), texto(), 0.85 * fuerza));
            }
        }
    }

    /// Aplica el cambio, lo guarda y pone a Windows al dia en otro hilo.
    fn cambiar_modulo(&mut self, ctx: &egui::Context, m: &Modulo, nuevo: Estado) {
        modulos::cambiar(&mut self.cfg, m, nuevo);
        modulos::fijar(&self.cfg.modulos);
        self.quitando = None;
        if m.id == "pdf" && nuevo == Estado::Activo && !modulos::motor::listo() && !cfg!(test) {
            bajar_motor(ctx);
        }
        if matches!(m.clase, Clase::App(..)) && !cfg!(test) {
            let c = self.cfg.clone();
            crate::hilo("modulos", move || modulos::sincronizar(&c));
        }
    }

    fn fila_modulo(&mut self, ui: &mut egui::Ui, m: &'static Modulo) -> bool {
        let hoy = modulos::estado(&self.cfg, m);
        let es_app = m.clase != Clase::Funcion;
        let falta_motor = m.id == "pdf" && hoy != Estado::NoInstalado && !modulos::motor::listo();
        let mut nuevo = None;
        let nombre = tr(m.nombre);
        kit::marco().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                self.icono_modulo(ui, m, hoy != Estado::Activo);
                ui.add_space(6.0);
                let ancho = (ui.available_width() - 250.0).max(200.0);
                ui.vertical(|ui| {
                    ui.set_width(ancho);
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(nombre).strong().color(texto())).selectable(false));
                        match hoy {
                            Estado::NoInstalado => kit::ficha(ui, tr("No instalada"), tenue()),
                            Estado::Desactivado if es_app => kit::ficha(ui, tr("Desactivada"), kit::aviso()),
                            _ => {}
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(tr(m.desc)).small().color(tenue())).wrap());
                    if m.id == "pdf" {
                        let (t, c) = match motor() {
                            Motor::Bajando => (tr("Bajando el motor de PDF y comprobando su firma…").to_string(), tenue()),
                            Motor::Error(e) => (e, kit::peligro()),
                            Motor::Quieto if falta_motor => (tr("Falta el motor de PDF.").to_string(), kit::aviso()),
                            Motor::Quieto => (fmt("Usa {} para su motor de PDF.", &[&mb(modulos::motor::PESO)]), tenue()),
                        };
                        ui.add(egui::Label::new(RichText::new(t).small().color(c)).wrap());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.quitando == Some(m.id) {
                        if kit::destructivo(ui, tr("Desinstalar"), true) {
                            nuevo = Some(Estado::NoInstalado);
                        }
                        if kit::secundario(ui, tr("Cancelar"), true) {
                            self.quitando = None;
                        }
                        return;
                    }
                    if hoy == Estado::NoInstalado {
                        if kit::primario(ui, tr("Instalar"), true) {
                            nuevo = Some(Estado::Activo);
                        }
                        return;
                    }
                    let mut si = hoy == Estado::Activo;
                    let r = ui.scope(|ui| interruptor(ui, &mut si));
                    r.response.on_hover_text(if si { tr("Desactivar") } else { tr("Activar") });
                    if r.inner {
                        nuevo = Some(if si { Estado::Activo } else { Estado::Desactivado });
                    }
                    if es_app && kit::boton_icono(ui, "basura", tr("Desinstalar"), false).clicked() {
                        self.quitando = Some(m.id);
                    }
                    if falta_motor {
                        if motor() == Motor::Bajando {
                            ui.spinner();
                        } else if kit::secundario(ui, tr("Reparar"), true) {
                            bajar_motor(ui.ctx());
                        }
                    }
                });
            });
            if self.quitando == Some(m.id) {
                ui.add_space(4.0);
                let t = if m.id == "archivos" { tr("Se quitan su acceso, su «Abrir con» y su lugar en Inicio. Tus carpetas se abrirán con el Explorador de Windows. Tus archivos y tus datos se conservan.") } else { tr("Se quitan su acceso, su «Abrir con» y su lugar en Inicio. Tus archivos y tus datos se conservan, y puedes volver a instalarla aquí.") };
                ui.add(egui::Label::new(RichText::new(t).small().color(texto())).wrap());
            }
        });
        if let Some(n) = nuevo {
            let ctx = ui.ctx().clone();
            self.cambiar_modulo(&ctx, m, n);
        }
        nuevo.is_some()
    }

    pub(super) fn aplicaciones(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, tr("Administrar aplicaciones"), tr("Elige qué partes de Vantel usas. Lo que quites se puede volver a instalar aquí cuando quieras."));
        let apps: Vec<&Modulo> = modulos::LISTA.iter().filter(|m| m.clase != Clase::Funcion).collect();
        let hay = apps.iter().filter(|m| modulos::estado(&self.cfg, m) != Estado::NoInstalado).count();
        ui.horizontal(|ui| {
            kit::segmentos_de(ui, &mut self.filtro_apps, &[(Filtro::Todas, tr("Todas")), (Filtro::Instaladas, tr("Instaladas")), (Filtro::Disponibles, tr("Disponibles"))], 340.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(fmt("{} de {} apps instaladas", &[&hay, &apps.len()])).small().color(tenue()));
            });
        });
        ui.add_space(8.0);
        let mut vistas = 0;
        for (g, nombre) in modulos::GRUPOS {
            let filtro = self.filtro_apps;
            let de: Vec<&'static Modulo> = modulos::LISTA
                .iter()
                .filter(|m| m.grupo == g)
                .filter(|m| match filtro {
                    Filtro::Todas => true,
                    Filtro::Instaladas => modulos::estado(&self.cfg, m) != Estado::NoInstalado,
                    Filtro::Disponibles => modulos::estado(&self.cfg, m) == Estado::NoInstalado,
                })
                .collect();
            if de.is_empty() {
                continue;
            }
            vistas += de.len();
            kit::rotulo(ui, tr(nombre));
            if g == Grupo::Escritorio {
                kit::chico(ui, tr("Son parte de la barra: se activan o se desactivan, no se instalan."));
            }
            for m in de {
                c |= self.fila_modulo(ui, m);
            }
            ui.add_space(10.0);
        }
        if vistas == 0 {
            kit::vacio(ui, "estrella", tr("Ya tienes todas las apps"), "");
            return c;
        }
        aviso(ui, tr("Todas las apps comparten un mismo programa, por eso instalar una más casi no ocupa espacio y todas se actualizan juntas con Vantel. Desactivar una la esconde; desinstalarla además borra su acceso y los archivos que solo ella usa."));
        ui.add_space(6.0);
        if ui.button(tr("Actualizar Vantel")).clicked() {
            self.seccion = Seccion::Actualizar;
        }
        c
    }
}

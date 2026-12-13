//! Dialogo «Comprimir» (`vantel.exe --comprimir <lista>`).
//!
//! La lista es un archivo temporal: la primera linea es la carpeta de destino y las demas, lo
//! que se comprime (asi no hay limite de largo en la linea de comandos). Se elige nombre,
//! formato (ZIP, 7z, TAR, TAR.GZ, TAR.XZ), nivel de compresion y, en ZIP, contrasena con
//! cifrado AES-256. Comprime aqui mismo, con barra de avance y Cancelar; el explorador ve el
//! archivo nuevo al recargar la carpeta.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{CornerRadius, Margin, RichText, Stroke};

use crate::ajustes::{borde, mezcla, subtitulo, tarjeta, tenue, texto, verde};
use crate::explorador::comprimir::{self, Formato};
use crate::explorador::datos;

enum Estado {
    Editando,
    Trabajando,
    Listo(Result<(PathBuf, usize), String>),
}

struct App {
    alto: f32,
    dir: PathBuf,
    rutas: Vec<PathBuf>,
    tam: u64,
    nombre: String,
    formato: Formato,
    nivel: u32,
    con_clave: bool,
    clave: String,
    clave2: String,
    ver_clave: bool,
    estado: Arc<Mutex<Estado>>,
}

pub fn ejecutar() {
    let args: Vec<String> = std::env::args().collect();
    let Some(lista) = args.iter().position(|a| a == "--comprimir").and_then(|i| args.get(i + 1)) else { return };
    let texto = std::fs::read_to_string(lista).unwrap_or_default();
    let _ = std::fs::remove_file(lista);
    let mut lineas = texto.lines().filter(|l| !l.trim().is_empty());
    let Some(dir) = lineas.next().map(PathBuf::from) else { return };
    let rutas: Vec<PathBuf> = lineas.map(PathBuf::from).filter(|p| p.exists()).collect();
    if rutas.is_empty() {
        return;
    }
    let base = if rutas.len() == 1 {
        let r = &rutas[0];
        if r.is_dir() { r.file_name() } else { r.file_stem() }.map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Archivo".into())
    } else {
        dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Archivo".into())
    };
    // Tamano aproximado de lo que se comprime (sin bloquear: solo el primer nivel de carpetas).
    let tam = rutas.iter().map(|r| tam_de(r)).sum();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::i18n::tr("Comprimir"))
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-vantel-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([520.0, 560.0])
            .with_min_inner_size([440.0, 420.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                for _ in 0..12 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    ctx.request_repaint();
                }
            });
            Ok(Box::new(App { dir, rutas, tam, nombre: base, formato: Formato::Zip, nivel: 6, con_clave: false, clave: String::new(), clave2: String::new(), ver_clave: false, estado: Arc::new(Mutex::new(Estado::Editando)), alto: 0.0 }))
        }),
    );
}

fn tam_de(p: &std::path::Path) -> u64 {
    let mut total = 0;
    let mut pila = vec![p.to_path_buf()];
    let mut vistos = 0;
    while let Some(d) = pila.pop() {
        let Ok(m) = std::fs::symlink_metadata(&d) else { continue };
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    pila.push(e.path());
                }
            }
        } else {
            total += m.len();
        }
        vistos += 1;
        // Tope para no tardar con carpetas enormes (es solo una referencia).
        if vistos > 200_000 {
            break;
        }
    }
    total
}

fn nombre_formato(f: Formato) -> &'static str {
    match f {
        Formato::Zip => "ZIP",
        Formato::SieteZ => "7z",
        Formato::Tar => "TAR",
        Formato::TarGz => "TAR.GZ",
        Formato::TarXz => "TAR.XZ",
    }
}

fn ayuda_formato(f: Formato) -> &'static str {
    match f {
        Formato::Zip => "Se abre en cualquier equipo. Admite contraseña (AES-256).",
        Formato::SieteZ => "Comprime más que ZIP. Necesita 7-Zip o similar en otros equipos.",
        Formato::Tar => "Solo junta los archivos, sin comprimir (Linux y macOS).",
        Formato::TarGz => "TAR comprimido con gzip, el más común en Linux.",
        Formato::TarXz => "TAR comprimido con xz: más chico, más lento.",
    }
}

fn nombre_nivel(n: u32) -> &'static str {
    match n {
        0 => "Sin compresión",
        1..=2 => "Rápida",
        3..=6 => "Normal",
        7..=8 => "Alta",
        _ => "Máxima",
    }
}

fn tarjeta_ui(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(tarjeta()).stroke(Stroke::new(1.0, borde())).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
    ui.add_space(8.0);
}

impl App {
    fn destino(&self) -> PathBuf {
        let n = self.nombre.trim();
        let n = n.strip_suffix(&format!(".{}", self.formato.ext())).unwrap_or(n);
        comprimir::libre(&self.dir, n, self.formato.ext())
    }

    fn problema(&self) -> Option<&'static str> {
        let n = self.nombre.trim();
        if n.is_empty() {
            return Some("Escribe un nombre.");
        }
        if n.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
            return Some("El nombre no puede tener estos caracteres: \\ / : * ? \" < > |");
        }
        if self.formato.admite_clave() && self.con_clave {
            if self.clave.is_empty() {
                return Some("Escribe la contraseña.");
            }
            if self.clave != self.clave2 {
                return Some("Las contraseñas no coinciden.");
            }
        }
        None
    }

    fn comprimir(&mut self, ctx: &egui::Context) {
        let destino = self.destino();
        let rutas = self.rutas.clone();
        let (formato, nivel) = (self.formato, if self.formato.admite_nivel() { self.nivel } else { 0 });
        let clave = (self.formato.admite_clave() && self.con_clave).then(|| self.clave.clone());
        let estado = self.estado.clone();
        *estado.lock().unwrap() = Estado::Trabajando;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = comprimir::crear(&destino, &rutas, formato, nivel, clave.as_deref()).map(|n| (destino, n)).map_err(|e| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    crate::i18n::tr("Compresión cancelada.").to_string()
                } else {
                    crate::i18n::fmt("No se pudo comprimir: {}", &[&e])
                }
            });
            *estado.lock().unwrap() = Estado::Listo(r);
            ctx.request_repaint();
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let tr = crate::i18n::tr;
        let ctx = ui.ctx().clone();
        let trabajando = matches!(*self.estado.lock().unwrap(), Estado::Trabajando);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if trabajando {
                comprimir::cancelar();
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        egui::CentralPanel::default().show_inside(ui, |ui| {
            let resumen = if self.rutas.len() == 1 { datos::nombre_de(&self.rutas[0]) } else { crate::i18n::fmt("{} elementos", &[&self.rutas.len()]) };
            ui.label(RichText::new(tr("Comprimir")).size(22.0).strong().color(texto()));
            ui.label(RichText::new(format!("{resumen} · {}", datos::tamano(self.tam))).color(tenue()));
            ui.add_space(8.0);

            let resultado = match &*self.estado.lock().unwrap() {
                Estado::Listo(r) => Some(r.clone()),
                _ => None,
            };
            if trabajando || resultado.is_some() {
                tarjeta_ui(ui, |ui| {
                    if trabajando {
                        let (h, t) = comprimir::progreso();
                        if t > 0 {
                            let f = (h as f32 / t as f32).min(1.0);
                            ui.label(RichText::new(crate::i18n::fmt("Comprimiendo… {} %", &[&((f * 100.0) as u32)])).color(texto()));
                            ui.add(egui::ProgressBar::new(f).fill(verde()));
                        } else {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new());
                                ui.label(RichText::new(tr("Comprimiendo…")).color(texto()));
                            });
                        }
                        ctx.request_repaint_after(std::time::Duration::from_millis(120));
                        if ui.button(tr("Cancelar")).clicked() {
                            comprimir::cancelar();
                        }
                    } else if let Some(r) = &resultado {
                        match r {
                            Ok((p, n)) => {
                                let tam = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                                ui.label(RichText::new(crate::i18n::fmt("Listo: «{}»", &[&datos::nombre_de(p)])).strong().color(verde()));
                                let ahorro = if self.tam > 0 { 100.0 - tam as f64 * 100.0 / self.tam as f64 } else { 0.0 };
                                ui.label(RichText::new(crate::i18n::fmt("{} archivos · {} ({} % menos)", &[n, &datos::tamano(tam), &(ahorro.max(0.0).round() as i64)])).color(tenue()));
                                ui.horizontal(|ui| {
                                    if ui.button(tr("Mostrar en la carpeta")).clicked() {
                                        if std::env::current_exe().is_ok() {
                                            let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&self.dir).spawn();
                                        }
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                    if ui.button(tr("Cerrar")).clicked() {
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    }
                                });
                            }
                            Err(e) => {
                                ui.label(RichText::new(e).color(egui::Color32::from_rgb(229, 72, 77)));
                                if ui.button(tr("Volver")).clicked() {
                                    *self.estado.lock().unwrap() = Estado::Editando;
                                }
                            }
                        }
                    }
                });
                return;
            }

            let arriba = ui.cursor().top() - ui.max_rect().top();
            let sa = egui::ScrollArea::vertical().max_height((ui.available_height() - 50.0).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
                tarjeta_ui(ui, |ui| {
                    subtitulo(ui, tr("NOMBRE"));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.nombre).desired_width(ui.available_width() - 70.0));
                        ui.label(RichText::new(format!(".{}", self.formato.ext())).color(tenue()));
                    });
                    ui.label(RichText::new(crate::i18n::fmt("Se guarda en {}", &[&self.dir.display()])).small().color(tenue()));
                });
                tarjeta_ui(ui, |ui| {
                    subtitulo(ui, tr("FORMATO"));
                    ui.horizontal_wrapped(|ui| {
                        for f in Formato::TODOS {
                            let sel = self.formato == f;
                            let b = egui::Button::new(RichText::new(nombre_formato(f)).color(if sel { egui::Color32::BLACK } else { texto() })).fill(if sel { verde() } else { mezcla(tarjeta(), texto(), 0.06) }).min_size(egui::vec2(64.0, 28.0));
                            if ui.add(b).clicked() {
                                self.formato = f;
                            }
                        }
                    });
                    ui.label(RichText::new(tr(ayuda_formato(self.formato))).color(tenue()));
                });
                if self.formato.admite_nivel() {
                    tarjeta_ui(ui, |ui| {
                        subtitulo(ui, tr("NIVEL DE COMPRESIÓN"));
                        ui.horizontal(|ui| {
                            ui.add(egui::Slider::new(&mut self.nivel, 0..=9).show_value(false));
                            ui.label(RichText::new(tr(nombre_nivel(self.nivel))).color(texto()));
                        });
                        ui.label(RichText::new(tr("Más alto: archivo más chico, pero tarda más.")).small().color(tenue()));
                    });
                }
                tarjeta_ui(ui, |ui| {
                    subtitulo(ui, tr("CONTRASEÑA"));
                    if !self.formato.admite_clave() {
                        ui.label(RichText::new(tr("Solo el formato ZIP se puede proteger con contraseña.")).color(tenue()));
                        return;
                    }
                    ui.checkbox(&mut self.con_clave, tr("Proteger con contraseña (AES-256)"));
                    if self.con_clave {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.clave).password(!self.ver_clave).hint_text(tr("Contraseña")).desired_width(200.0));
                            ui.add(egui::TextEdit::singleline(&mut self.clave2).password(!self.ver_clave).hint_text(tr("Repetir")).desired_width(200.0));
                        });
                        ui.checkbox(&mut self.ver_clave, tr("Mostrar"));
                        ui.label(RichText::new(tr("Los nombres de los archivos se siguen viendo; el contenido queda cifrado. Si olvidas la contraseña no hay forma de recuperarlo.")).small().color(tenue()));
                    }
                });
            });
            // Alto de la ventana segun el contenido: el boton Comprimir siempre se ve.
            crate::ajustes::ajustar_alto(&ctx, arriba + sa.content_size.y + 50.0 + 34.0, &mut self.alto);
            ui.add_space(4.0);
            let problema = self.problema();
            ui.horizontal(|ui| {
                if let Some(p) = problema {
                    ui.label(RichText::new(tr(p)).color(tenue()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Cancelar")).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    let b = egui::Button::new(RichText::new(tr("Comprimir")).strong().color(egui::Color32::BLACK)).fill(verde()).min_size(egui::vec2(110.0, 30.0));
                    if ui.add_enabled(problema.is_none(), b).clicked() || (problema.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Enter))) {
                        self.comprimir(&ctx);
                    }
                });
            });
        });
    }
}

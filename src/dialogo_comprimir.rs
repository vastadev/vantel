//! Dialogos «Comprimir» (`vantel.exe --comprimir <lista>`) y «Extraer» (`--extraer <archivo>`).
//!
//! La lista es un archivo temporal: la primera linea es la carpeta de destino y las demas, lo
//! que se comprime (asi no hay limite de largo en la linea de comandos). El trabajo lo hace
//! `explorador::empaque` en otro hilo; aqui se elige, se ve el avance y se puede cancelar.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::explorador::comprimir;
use crate::explorador::datos;
use crate::explorador::empaque::{self, Formato, Nivel, Opciones};
use crate::i18n::{fmt, tr};
use crate::kit;

const MB: u64 = 1 << 20;

enum Estado {
    Editando,
    Trabajando,
    /// Que quedo hecho, donde, y una linea con el resumen.
    Listo(PathBuf, String),
    Error(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Partes {
    No,
    Correo,
    Discord,
    Usb,
    Otro,
}

struct App {
    alto: f32,
    dir: PathBuf,
    rutas: Vec<PathBuf>,
    tam: u64,
    nombre: String,
    formato: Formato,
    nivel: Nivel,
    con_clave: bool,
    clave: String,
    clave2: String,
    ver_clave: bool,
    partes: Partes,
    otro: String,
    en_gb: bool,
    /// MB; 0 = el que corresponde al nivel.
    dic: u32,
    con_rar: bool,
    estado: Arc<Mutex<Estado>>,
}

const ICONO: &[u8] = include_bytes!("../assets/logo/apps/rgba/vantel-explorador-96.rgba");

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
    let app = App::nueva(dir, rutas);
    kit::abrir(tr("Comprimir"), ICONO, [600.0, 620.0], [480.0, 360.0], move |_| app);
}

fn tam_de(p: &std::path::Path) -> u64 {
    let mut total = 0;
    let mut pila = vec![p.to_path_buf()];
    let mut vistos = 0;
    while let Some(d) = pila.pop() {
        let Ok(m) = std::fs::symlink_metadata(&d) else { continue };
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                pila.extend(rd.flatten().map(|e| e.path()));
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

fn ayuda_formato(f: Formato) -> &'static str {
    match f {
        Formato::Zip => crate::i18n::tr("Se abre en cualquier equipo sin instalar nada."),
        Formato::SieteZ => crate::i18n::tr("El que más achica. Windows 11 lo abre; en otros equipos, 7-Zip."),
        Formato::TarZst => crate::i18n::tr("Muy rápido y achica casi como 7z. Lo abren Vantel, Linux y Windows 11."),
        Formato::TarGz => crate::i18n::tr("El más común en Linux y servidores."),
        Formato::Tar => crate::i18n::tr("Solo junta los archivos, sin comprimir."),
        Formato::Rar => crate::i18n::tr("Lo crea WinRAR, que tienes instalado."),
    }
}

/// Filas con el nombre de la opcion arriba de sus botones.
fn grupo(ui: &mut egui::Ui, t: &str, f: impl FnOnce(&mut egui::Ui)) {
    ui.spacing_mut().item_spacing.y = 6.0;
    kit::rotulo(ui, t);
    f(ui);
    ui.add_space(8.0);
}

fn mostrar(p: &std::path::Path) {
    if let Some(d) = p.parent() {
        let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(d).spawn();
    }
}

impl App {
    fn nueva(dir: PathBuf, rutas: Vec<PathBuf>) -> App {
        let nombre = if let [r] = &rutas[..] { if r.is_dir() { r.file_name() } else { r.file_stem() } } else { dir.file_name() }.map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| crate::i18n::tr("Archivo").into());
        let tam = rutas.iter().map(|r| tam_de(r)).sum();
        App { alto: 0.0, dir, rutas, tam, nombre, formato: Formato::Zip, nivel: Nivel::Normal, con_clave: false, clave: String::new(), clave2: String::new(), ver_clave: false, partes: Partes::No, otro: "100".into(), en_gb: false, dic: 0, con_rar: empaque::rar().is_some(), estado: Arc::new(Mutex::new(Estado::Editando)) }
    }

    fn tam_parte(&self) -> Option<u64> {
        Some(match self.partes {
            Partes::No => return None,
            // Un poco menos que el limite: el correo agrega lo suyo.
            Partes::Correo => 24 * MB,
            Partes::Discord => 10 * MB - 100 * 1024,
            Partes::Usb => 4095 * MB,
            Partes::Otro => {
                let n: f64 = self.otro.trim().replace(',', ".").parse().ok().filter(|n: &f64| *n > 0.0 && n.is_finite())?;
                ((n * if self.en_gb { 1024.0 } else { 1.0 }) * MB as f64) as u64
            }
        })
    }

    fn opciones(&self) -> Opciones {
        Opciones {
            formato: self.formato,
            nivel: self.nivel,
            clave: (self.con_clave && self.formato.admite_clave()).then(|| self.clave.clone()),
            partes: self.tam_parte(),
            diccionario: (self.dic > 0 && self.formato == Formato::SieteZ).then_some(self.dic),
        }
    }

    fn destino(&self) -> PathBuf {
        let n = self.nombre.trim();
        let ext = self.formato.ext();
        let n = n.strip_suffix(&format!(".{ext}")).unwrap_or(n);
        // Tampoco se pisan las partes de otro comprimido con el mismo nombre.
        let mut p = comprimir::libre(&self.dir, n, ext);
        let mut k = 2;
        while p.with_file_name(format!("{}.001", datos::nombre_de(&p))).exists() {
            p = comprimir::libre(&self.dir, &format!("{n} ({k})"), ext);
            k += 1;
        }
        p
    }

    fn problema(&self) -> Option<&'static str> {
        let n = self.nombre.trim();
        if n.is_empty() {
            return Some(crate::i18n::tr("Escribe un nombre."));
        }
        if n.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
            return Some(crate::i18n::tr("El nombre no puede tener estos caracteres: \\ / : * ? \" < > |"));
        }
        if self.formato.admite_clave() && self.con_clave {
            if self.clave.is_empty() {
                return Some(crate::i18n::tr("Escribe la contraseña."));
            }
            if self.clave != self.clave2 {
                return Some(crate::i18n::tr("Las contraseñas no coinciden."));
            }
        }
        if self.partes != Partes::No && self.tam_parte().is_none_or(|t| t < MB) {
            return Some(crate::i18n::tr("Cada parte tiene que ser de 1 MB o más."));
        }
        None
    }

    fn crear(&mut self, ctx: &egui::Context) {
        let (destino, rutas, o, antes, estado, ctx) = (self.destino(), self.rutas.clone(), self.opciones(), self.tam, self.estado.clone(), ctx.clone());
        *estado.lock().unwrap() = Estado::Trabajando;
        std::thread::spawn(move || {
            let r = match empaque::crear(&destino, &rutas, &o) {
                Ok((p, n)) => {
                    let (mut tam, mut partes) = (std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0), 1);
                    if let Some(b) = empaque::base_de_partes(&p) {
                        while let Ok(m) = std::fs::metadata(b.with_file_name(format!("{}.{:03}", datos::nombre_de(&b), partes + 1))) {
                            tam += m.len();
                            partes += 1;
                        }
                    }
                    let ahorro = if antes > 0 { (100.0 - tam as f64 * 100.0 / antes as f64).max(0.0).round() as i64 } else { 0 };
                    let mut t = fmt("{} archivos · {} ({} % menos)", &[&n, &datos::tamano(tam), &ahorro]);
                    if partes > 1 {
                        t += &format!(" · {}", fmt("{} partes. Para abrirlo, junta todas en una carpeta.", &[&partes]));
                    }
                    Estado::Listo(p, t)
                }
                Err(e) if empaque::es_cancelado(&e) => Estado::Error(tr("Compresión cancelada.").into()),
                Err(e) => Estado::Error(fmt("No se pudo comprimir: {}", &[&e])),
            };
            *estado.lock().unwrap() = r;
            ctx.request_repaint();
        });
    }

    fn formulario(&mut self, ui: &mut egui::Ui) {
        grupo(ui, tr("Nombre"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.nombre).desired_width(ui.available_width() - 72.0).margin(egui::Margin::symmetric(10, 7)));
                ui.label(RichText::new(format!(".{}", self.formato.ext())).color(kit::tenue()));
            });
        });
        grupo(ui, tr("Formato"), |ui| {
            let mut f = vec![(Formato::Zip, "ZIP"), (Formato::SieteZ, "7z"), (Formato::TarZst, "tar.zst"), (Formato::TarGz, "tar.gz"), (Formato::Tar, "tar")];
            if self.con_rar {
                f.push((Formato::Rar, "RAR"));
            }
            kit::segmentos(ui, &mut self.formato, &f);
            kit::chico(ui, tr(ayuda_formato(self.formato)));
        });
        ui.add_enabled_ui(self.formato.admite_nivel(), |ui| {
            grupo(ui, tr("Nivel"), |ui| {
                kit::segmentos(ui, &mut self.nivel, &[(Nivel::Ninguno, tr("Ninguno")), (Nivel::Rapido, tr("Rápido")), (Nivel::Normal, tr("Normal")), (Nivel::Maximo, tr("Máximo"))]);
            });
        });
        grupo(ui, tr("Contraseña"), |ui| {
            if !self.formato.admite_clave() {
                return kit::chico(ui, tr("Este formato no admite contraseña. Para proteger, elige ZIP o 7z."));
            }
            kit::segmentos(ui, &mut self.con_clave, &[(false, tr("Ninguna")), (true, tr("Establecer"))]);
            if self.con_clave {
                ui.horizontal(|ui| {
                    let an = (ui.available_width() - 92.0) / 2.0;
                    for (v, h) in [(&mut self.clave, tr("Contraseña")), (&mut self.clave2, tr("Repetir"))] {
                        ui.add(egui::TextEdit::singleline(v).password(!self.ver_clave).hint_text(h).desired_width(an - 20.0).margin(egui::Margin::symmetric(10, 7)));
                    }
                    ui.checkbox(&mut self.ver_clave, tr("Ver"));
                });
                kit::chico(ui, if self.formato == Formato::SieteZ { tr("Cifra el contenido y los nombres. Si la olvidas, no hay forma de recuperarlo.") } else { tr("Cifra el contenido; los nombres se siguen viendo. Si la olvidas, no hay forma de recuperarlo.") });
            }
        });
        grupo(ui, tr("Dividir en partes"), |ui| {
            kit::segmentos(ui, &mut self.partes, &[(Partes::No, tr("No")), (Partes::Correo, tr("Correo 25 MB")), (Partes::Discord, "Discord 10 MB"), (Partes::Usb, "USB 4 GB"), (Partes::Otro, tr("Otro"))]);
            match self.partes {
                Partes::No => {}
                Partes::Otro => {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.otro).desired_width(90.0).margin(egui::Margin::symmetric(10, 7)));
                        kit::segmentos_de(ui, &mut self.en_gb, &[(false, "MB"), (true, "GB")], 120.0);
                    });
                }
                Partes::Usb => kit::chico(ui, tr("Las memorias USB en formato FAT32 no aceptan archivos de 4 GB o más.")),
                _ => {}
            }
            if let Some(t) = self.tam_parte().filter(|t| *t >= MB && self.partes != Partes::No) {
                let n = self.tam.div_ceil(t);
                kit::chico(ui, if n <= 1 { tr("Cabe en una sola parte.").to_string() } else { fmt("Hasta {} partes, terminadas en .001, .002… Se abren con Vantel o 7-Zip.", &[&n]) });
            }
        });
        if self.formato == Formato::SieteZ && self.nivel != Nivel::Ninguno {
            grupo(ui, tr("Tamaño del diccionario"), |ui| {
                kit::segmentos(ui, &mut self.dic, &[(0, tr("Según el nivel")), (16, "16 MB"), (64, "64 MB"), (256, "256 MB"), (1024, "1 GB")]);
                kit::chico(ui, if self.dic >= 256 { tr("Achica más los datos repetidos, pero usa mucha memoria, también al extraer.") } else { tr("Más grande achica más y usa más memoria.") });
            });
        }
    }

    fn pintar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let resumen = if let [r] = &self.rutas[..] { datos::nombre_de(r) } else { fmt("{} elementos", &[&self.rutas.len()]) };
        kit::titulo(ui, tr("Comprimir"), &format!("{resumen} · {}", datos::tamano(self.tam)));
        ui.add_space(10.0);
        if !matches!(*self.estado.lock().unwrap(), Estado::Editando) {
            if trabajo(ui, &self.estado, tr("Comprimiendo…")) {
                *self.estado.lock().unwrap() = Estado::Editando;
            }
            return;
        }
        let arriba = ui.cursor().top() - ui.max_rect().top();
        let sa = egui::ScrollArea::vertical().max_height((ui.available_height() - 52.0).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            self.formulario(ui);
        });
        // Alto de la ventana segun el contenido: los botones siempre se ven.
        crate::ajustes::ajustar_alto(&ctx, arriba + sa.content_size.y + 52.0 + 40.0, &mut self.alto);
        let problema = self.problema();
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if kit::primario(ui, tr("Crear"), problema.is_none()) || (problema.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Enter))) {
                        self.crear(&ctx);
                    }
                    if kit::secundario(ui, tr("Cancelar"), true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if let Some(p) = problema {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| kit::truncado(ui, RichText::new(tr(p)).color(kit::aviso())));
                    }
                });
            });
        });
    }
}

/// El avance y el resultado, iguales para comprimir y extraer. Devuelve true si se pidio volver.
fn trabajo(ui: &mut egui::Ui, estado: &Mutex<Estado>, titulo: &str) -> bool {
    let ctx = ui.ctx().clone();
    let cerrar = || ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    let mut volver = false;
    kit::caja(ui, |ui| match &*estado.lock().unwrap() {
        Estado::Editando => {}
        Estado::Trabajando => {
            let (h, t) = comprimir::progreso();
            let f = (t > 0).then(|| (h as f32 / t as f32).min(1.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(titulo).strong().color(kit::texto()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(f) = f {
                        ui.label(RichText::new(format!("{:.0} %", f * 100.0)).color(kit::tenue()));
                    }
                });
            });
            kit::avance(ui, f, kit::acento());
            ui.add_space(4.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            if kit::secundario(ui, tr("Cancelar"), true) {
                comprimir::cancelar();
            }
        }
        Estado::Listo(p, t) => {
            ui.horizontal(|ui| {
                ui.label(kit::icono("documento", 20.0, kit::acento()));
                ui.add(egui::Label::new(RichText::new(datos::nombre_de(p)).strong().color(kit::texto())).wrap());
            });
            ui.label(RichText::new(t).color(kit::tenue()));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if kit::primario(ui, tr("Mostrar en la carpeta"), true) {
                    mostrar(p);
                    cerrar();
                }
                if kit::secundario(ui, tr("Cerrar"), true) {
                    cerrar();
                }
            });
        }
        Estado::Error(e) => {
            ui.label(RichText::new(e).color(kit::peligro()));
            ui.add_space(4.0);
            volver = kit::secundario(ui, tr("Volver"), true);
        }
    });
    volver
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        escape(ui.ctx(), &self.estado);
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| self.pintar(ui));
    }
}

/// Escape cancela lo que se esta haciendo o cierra la ventana.
fn escape(ctx: &egui::Context, estado: &Mutex<Estado>) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if matches!(*estado.lock().unwrap(), Estado::Trabajando) {
            comprimir::cancelar();
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Extraer con contrasena
// ---------------------------------------------------------------------------------------------

struct Extraer {
    archivo: PathBuf,
    clave: String,
    ver: bool,
    mala: bool,
    estado: Arc<Mutex<Estado>>,
}

pub fn extraer() {
    let args: Vec<String> = std::env::args().collect();
    let Some(archivo) = args.iter().position(|a| a == "--extraer").and_then(|i| args.get(i + 1)).map(|s| PathBuf::from(s.trim_matches('"'))).filter(|p| p.is_file()) else { return };
    kit::abrir(tr("Extraer"), ICONO, [480.0, 250.0], [380.0, 220.0], move |_| Extraer { archivo, clave: String::new(), ver: false, mala: false, estado: Arc::new(Mutex::new(Estado::Editando)) });
}

impl Extraer {
    fn empezar(&mut self, ctx: &egui::Context) {
        let (a, clave, estado, ctx) = (self.archivo.clone(), self.clave.clone(), self.estado.clone(), ctx.clone());
        *estado.lock().unwrap() = Estado::Trabajando;
        std::thread::spawn(move || {
            let dir = a.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let destino = comprimir::libre(&dir, &comprimir::base_de(&a), "");
            let r = empaque::extraer(&a, &destino, Some(&clave));
            if r.is_err() {
                // La carpeta es nueva y solo tiene lo que se alcanzo a extraer.
                let _ = std::fs::remove_dir_all(&destino);
            }
            *estado.lock().unwrap() = match r {
                Ok(()) => Estado::Listo(comprimir::aplanar(&destino, &dir), tr("Extraído").into()),
                Err(empaque::Fallo::Clave) => Estado::Error(String::new()),
                Err(empaque::Fallo::Otro(e)) if empaque::es_cancelado(&e) => Estado::Error(tr("Extracción cancelada.").into()),
                Err(empaque::Fallo::Otro(e)) => Estado::Error(fmt("No se pudo extraer: {}", &[&e])),
            };
            ctx.request_repaint();
        });
    }
}

impl eframe::App for Extraer {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        escape(&ctx, &self.estado);
        {
            let mut e = self.estado.lock().unwrap();
            if matches!(&*e, Estado::Error(t) if t.is_empty()) {
                self.mala = true;
                *e = Estado::Editando;
            }
        }
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
            kit::titulo(ui, tr("Tiene contraseña"), &datos::nombre_de(&self.archivo));
            ui.add_space(8.0);
            if !matches!(*self.estado.lock().unwrap(), Estado::Editando) {
                if trabajo(ui, &self.estado, tr("Extrayendo…")) {
                    *self.estado.lock().unwrap() = Estado::Editando;
                }
                return;
            }
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.clave).password(!self.ver).hint_text(tr("Contraseña")).desired_width(ui.available_width() - 90.0).margin(egui::Margin::symmetric(10, 7)));
                r.request_focus();
                ui.checkbox(&mut self.ver, tr("Ver"));
            });
            if self.mala {
                ui.label(RichText::new(tr("Esa no es la contraseña.")).color(kit::peligro()));
            }
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if kit::primario(ui, tr("Extraer"), !self.clave.is_empty()) || (!self.clave.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Enter))) {
                        self.mala = false;
                        self.empezar(&ctx);
                    }
                    if kit::secundario(ui, tr("Cancelar"), true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let mut a = App::nueva("C:\\Fotos".into(), vec!["C:\\Fotos\\Viaje al sur".into()]);
    a.tam = 734 * MB;
    a.formato = Formato::SieteZ;
    a.con_clave = true;
    a.partes = Partes::Correo;
    crate::kit_foto::foto(&format!("comprimir-{tema}"), 600, 700, tema, |ui| {
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| a.pintar(ui));
    });
}

//! Propiedades de Vantel (`vantel.exe --propiedades <ruta> [--hash]`).
//!
//! Reemplaza la hoja de propiedades de Windows para archivos, carpetas y unidades, con el estilo
//! y el tema de Vantel:
//! - **General**: nombre (se puede cambiar), tipo, con que se abre, ubicacion, tamano y tamano
//!   en disco (en carpetas se suma en segundo plano, con cuantos archivos y carpetas tiene),
//!   fechas, atributos y el aviso de «descargado de internet» con Desbloquear.
//! - **Unidad**: etiqueta editable, sistema de archivos, numero de serie, tamano del cluster,
//!   espacio con barra, y atajos a Liberar espacio, Optimizar y Comprobar errores.
//! - **Hash**: MD5, SHA-1, SHA-256 y SHA-512 con barra de progreso; un clic copia cada valor y
//!   se puede pegar un hash para compararlo. Con `--hash` la ventana abre chica, solo con esto.
//! - Lo que no cubre (permisos, versiones anteriores) sigue a un clic en «Propiedades de Windows».

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{CornerRadius, Margin, RichText, Stroke};

use crate::ajustes::{borde, mezcla, subtitulo, tarjeta, tenue, texto, verde};
use crate::explorador::datos;

#[derive(PartialEq, Clone, Copy)]
enum Pest {
    General,
    Unidad,
    Hash,
}

/// Suma de una carpeta en segundo plano.
#[derive(Default)]
struct Suma {
    bytes: AtomicU64,
    disco: AtomicU64,
    archivos: AtomicU64,
    carpetas: AtomicU64,
    listo: AtomicBool,
    cancelar: AtomicBool,
}

/// Hash en segundo plano.
#[derive(Default)]
struct Hash {
    leidos: AtomicU64,
    total: AtomicU64,
    resultado: Mutex<Option<Result<Vec<(String, String)>, String>>>,
}

struct Unidad {
    raiz: PathBuf,
    etiqueta: String,
    sistema: String,
    serie: u32,
    cluster: u64,
    libre: u64,
    total: u64,
    tipo: &'static str,
}

struct App {
    ruta: PathBuf,
    pest: Pest,
    compacto: bool,
    nombre: String,
    dir: bool,
    tipo: String,
    abre_con: String,
    tam: u64,
    disco: u64,
    creado: String,
    modificado: String,
    acceso: String,
    solo_lectura: bool,
    oculto: bool,
    archivo: bool,
    sistema: bool,
    comprimido: bool,
    cifrado: bool,
    attr_orig: (bool, bool, bool),
    bloqueado: bool,
    suma: Option<Arc<Suma>>,
    unidad: Option<Unidad>,
    etiqueta_nueva: String,
    hash: Option<Arc<Hash>>,
    comparar: String,
    aviso: Option<(String, bool)>,
    icono: Option<Option<egui::TextureHandle>>,
    alto: f32,
}

pub fn ejecutar() {
    let args: Vec<String> = std::env::args().collect();
    let Some(ruta) = args.iter().position(|a| a == "--propiedades").and_then(|i| args.get(i + 1)).map(|s| PathBuf::from(s.trim_matches('"'))) else { return };
    let compacto = args.iter().any(|a| a == "--hash");
    let titulo = if compacto { crate::i18n::fmt("Hash de {}", &[&datos::nombre_de(&ruta)]) } else { crate::i18n::fmt("Propiedades de {}", &[&datos::nombre_de(&ruta)]) };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(titulo)
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-vantel-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size(if compacto { [560.0, 360.0] } else { [560.0, 680.0] })
            .with_min_inner_size([460.0, 300.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            crate::kit::centrar();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                for _ in 0..12 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    ctx.request_repaint();
                }
            });
            let mut app = App::nueva(ruta, compacto);
            if compacto {
                app.empezar_hash(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    );
}

fn es_raiz(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.len() <= 3 && s.as_bytes().get(1) == Some(&b':')
}

fn hora(t: std::io::Result<std::time::SystemTime>) -> String {
    t.ok().map(|t| datos::fecha(Some(t))).unwrap_or_default()
}

fn w(s: &str) -> windows::core::HSTRING {
    windows::core::HSTRING::from(s)
}

/// Tamano que ocupa en disco (comprimidos y dispersos ocupan menos; lo demas redondea al cluster).
fn en_disco(p: &Path, len: u64, cluster: u64) -> u64 {
    use windows::Win32::Storage::FileSystem::GetCompressedFileSizeW;
    let mut alto = 0u32;
    let bajo = unsafe { GetCompressedFileSizeW(&windows::core::HSTRING::from(p.as_os_str()), Some(&mut alto)) };
    let real = if bajo == u32::MAX { len } else { ((alto as u64) << 32) | bajo as u64 };
    if cluster == 0 { real } else { real.div_ceil(cluster) * cluster }
}

fn cluster_de(raiz: &str) -> u64 {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceW;
    let (mut spc, mut bps, mut libres, mut total) = (0u32, 0u32, 0u32, 0u32);
    unsafe {
        if GetDiskFreeSpaceW(&w(raiz), Some(&mut spc), Some(&mut bps), Some(&mut libres), Some(&mut total)).is_ok() {
            return spc as u64 * bps as u64;
        }
    }
    0
}

fn raiz_de(p: &Path) -> String {
    p.to_string_lossy().chars().take(3).collect()
}

fn leer_unidad(raiz: &Path) -> Option<Unidad> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
    let r = raiz.to_string_lossy().to_string();
    let h = w(&r);
    let (mut nombre, mut fs) = ([0u16; 261], [0u16; 64]);
    let mut serie = 0u32;
    unsafe {
        let _ = GetVolumeInformationW(&h, Some(&mut nombre), Some(&mut serie), None, None, Some(&mut fs));
    }
    let corta = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]);
    let (mut libre, mut total) = (0u64, 0u64);
    unsafe {
        let _ = GetDiskFreeSpaceExW(&h, None, Some(&mut total), Some(&mut libre));
    }
    let tipo = match unsafe { GetDriveTypeW(&h) } {
        2 => crate::i18n::tr("Unidad extraíble"),
        4 => crate::i18n::tr("Unidad de red"),
        5 => crate::i18n::tr("Unidad de CD"),
        6 => crate::i18n::tr("Disco RAM"),
        _ => crate::i18n::tr("Disco local"),
    };
    Some(Unidad { raiz: raiz.to_path_buf(), etiqueta: corta(&nombre), sistema: corta(&fs), serie, cluster: cluster_de(&r), libre, total, tipo })
}

impl App {
    fn nueva(ruta: PathBuf, compacto: bool) -> Self {
        let md = std::fs::metadata(&ruta).ok();
        let at = md.as_ref().map(|m| m.file_attributes()).unwrap_or(0);
        let dir = md.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let ext = if dir { String::new() } else { ruta.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() };
        let raiz = es_raiz(&ruta);
        let tam = md.as_ref().map(|m| if dir { 0 } else { m.len() }).unwrap_or(0);
        let cluster = cluster_de(&raiz_de(&ruta));
        let bloqueado = !dir && std::fs::metadata(format!("{}:Zone.Identifier", ruta.display())).is_ok();
        let (so, oc, ar) = (at & 0x1 != 0, at & 0x2 != 0, at & 0x20 != 0);
        let mut app = App {
            nombre: if raiz { String::new() } else { datos::nombre_de(&ruta) },
            dir,
            tipo: if raiz { String::new() } else if dir { crate::i18n::tr("Carpeta de archivos").into() } else { datos::tipo_de(&ext) },
            abre_con: if dir || ext.is_empty() { String::new() } else { crate::asociaciones::quien_abre(&ext) },
            tam,
            disco: if dir { 0 } else { en_disco(&ruta, tam, cluster) },
            creado: md.as_ref().map(|m| hora(m.created())).unwrap_or_default(),
            modificado: md.as_ref().map(|m| hora(m.modified())).unwrap_or_default(),
            acceso: md.as_ref().map(|m| hora(m.accessed())).unwrap_or_default(),
            solo_lectura: so,
            oculto: oc,
            archivo: ar,
            sistema: at & 0x4 != 0,
            comprimido: at & 0x800 != 0,
            cifrado: at & 0x4000 != 0,
            attr_orig: (so, oc, ar),
            bloqueado,
            suma: None,
            unidad: if raiz { leer_unidad(&ruta) } else { None },
            etiqueta_nueva: String::new(),
            hash: None,
            comparar: String::new(),
            aviso: None,
            icono: None,
            alto: 0.0,
            pest: if compacto { Pest::Hash } else if raiz { Pest::Unidad } else { Pest::General },
            compacto,
            ruta,
        };
        if let Some(u) = &app.unidad {
            app.etiqueta_nueva = u.etiqueta.clone();
        }
        if dir && !raiz {
            app.sumar();
        }
        app
    }

    /// Suma el contenido de la carpeta en otro hilo (se ve crecer mientras cuenta).
    fn sumar(&mut self) {
        let s = Arc::new(Suma::default());
        self.suma = Some(s.clone());
        let ruta = self.ruta.clone();
        let cluster = cluster_de(&raiz_de(&ruta));
        std::thread::spawn(move || {
            let mut pila = vec![ruta];
            while let Some(d) = pila.pop() {
                if s.cancelar.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(rd) = std::fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let Ok(md) = e.metadata() else { continue };
                    // No se siguen los enlaces de carpeta (evita contar dos veces o dar vueltas).
                    if md.file_attributes() & 0x400 != 0 {
                        continue;
                    }
                    if md.is_dir() {
                        s.carpetas.fetch_add(1, Ordering::Relaxed);
                        pila.push(e.path());
                    } else {
                        s.archivos.fetch_add(1, Ordering::Relaxed);
                        s.bytes.fetch_add(md.len(), Ordering::Relaxed);
                        let d = if cluster == 0 { md.len() } else { md.len().div_ceil(cluster) * cluster };
                        s.disco.fetch_add(d, Ordering::Relaxed);
                    }
                }
            }
            s.listo.store(true, Ordering::Relaxed);
        });
    }

    fn empezar_hash(&mut self, ctx: &egui::Context) {
        if self.dir || self.hash.is_some() {
            return;
        }
        let h = Arc::new(Hash::default());
        h.total.store(self.tam, Ordering::Relaxed);
        self.hash = Some(h.clone());
        let ruta = self.ruta.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = calcular_hashes(&ruta, &h.leidos, &ctx);
            if let Ok(mut m) = h.resultado.lock() {
                *m = Some(r);
            }
            ctx.request_repaint();
        });
    }

    /// Guarda nombre y atributos cambiados.
    fn aplicar(&mut self) {
        let mut errores = Vec::new();
        let (so, oc, ar) = (self.solo_lectura, self.oculto, self.archivo);
        if (so, oc, ar) != self.attr_orig {
            use windows::Win32::Storage::FileSystem::{GetFileAttributesW, SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES};
            let h = windows::core::HSTRING::from(self.ruta.as_os_str());
            unsafe {
                let mut a = GetFileAttributesW(&h);
                for (on, bit) in [(so, 0x1u32), (oc, 0x2), (ar, 0x20)] {
                    a = if on { a | bit } else { a & !bit };
                }
                if SetFileAttributesW(&h, FILE_FLAGS_AND_ATTRIBUTES(a)).is_err() {
                    errores.push(crate::i18n::tr("No se pudieron cambiar los atributos.").to_string());
                } else {
                    self.attr_orig = (so, oc, ar);
                }
            }
        }
        if self.unidad.is_none() && !self.nombre.trim().is_empty() && self.nombre != datos::nombre_de(&self.ruta) {
            match crate::explorador::ops::renombrar(&self.ruta, &self.nombre) {
                Ok(n) => self.ruta = n,
                Err(e) => errores.push(e),
            }
        }
        if let Some(u) = &self.unidad {
            if self.etiqueta_nueva.trim() != u.etiqueta {
                let ok = unsafe { windows::Win32::Storage::FileSystem::SetVolumeLabelW(&w(&u.raiz.to_string_lossy()), &w(self.etiqueta_nueva.trim())).is_ok() };
                if !ok {
                    // Las unidades fijas piden permisos: label.exe elevado (aviso de UAC).
                    let letra: String = u.raiz.to_string_lossy().chars().take(2).collect();
                    let args = w(&format!("{letra} {}", self.etiqueta_nueva.trim()));
                    unsafe {
                        windows::Win32::UI::Shell::ShellExecuteW(None, windows::core::w!("runas"), windows::core::w!("label.exe"), &args, None, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
                    }
                }
            }
        }
        self.aviso = Some(if errores.is_empty() { (crate::i18n::tr("Cambios guardados.").into(), false) } else { (errores.join(" "), true) });
    }

    fn desbloquear(&mut self) {
        let ads = format!("{}:Zone.Identifier", self.ruta.display());
        if std::fs::remove_file(ads).is_ok() {
            self.bloqueado = false;
            self.aviso = Some((crate::i18n::tr("Archivo desbloqueado.").into(), false));
        } else {
            self.aviso = Some((crate::i18n::tr("No se pudo desbloquear.").into(), true));
        }
    }
}

fn calcular_hashes(ruta: &Path, leidos: &AtomicU64, ctx: &egui::Context) -> Result<Vec<(String, String)>, String> {
    use std::io::Read;
    use windows::core::PCWSTR;
    use windows::Win32::Security::Cryptography::*;
    let algs: [(&str, PCWSTR, usize); 4] = [("MD5", BCRYPT_MD5_ALGORITHM, 16), ("SHA-1", BCRYPT_SHA1_ALGORITHM, 20), ("SHA-256", BCRYPT_SHA256_ALGORITHM, 32), ("SHA-512", BCRYPT_SHA512_ALGORITHM, 64)];
    let err = || crate::i18n::tr("No se pudo leer el archivo.").to_string();
    unsafe {
        let mut prov = Vec::new();
        let mut hs = Vec::new();
        for (_, id, _) in algs.iter() {
            let mut a = BCRYPT_ALG_HANDLE::default();
            BCryptOpenAlgorithmProvider(&mut a, *id, PCWSTR::null(), BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).ok().map_err(|_| err())?;
            let mut h = BCRYPT_HASH_HANDLE::default();
            BCryptCreateHash(a, &mut h, None, None, 0).ok().map_err(|_| err())?;
            prov.push(a);
            hs.push(h);
        }
        let mut f = std::fs::File::open(ruta).map_err(|e| datos::error_claro(&e))?;
        let mut buf = vec![0u8; 1 << 20];
        let mut ultimo = std::time::Instant::now();
        loop {
            let n = f.read(&mut buf).map_err(|e| datos::error_claro(&e))?;
            if n == 0 {
                break;
            }
            for h in &hs {
                let _ = BCryptHashData(*h, &buf[..n], 0);
            }
            leidos.fetch_add(n as u64, Ordering::Relaxed);
            if ultimo.elapsed().as_millis() > 100 {
                ultimo = std::time::Instant::now();
                ctx.request_repaint();
            }
        }
        let mut out = Vec::new();
        for (k, (nombre, _, largo)) in algs.iter().enumerate() {
            let mut d = vec![0u8; *largo];
            let _ = BCryptFinishHash(hs[k], &mut d, 0);
            let _ = BCryptDestroyHash(hs[k]);
            let _ = BCryptCloseAlgorithmProvider(prov[k], 0);
            out.push((nombre.to_string(), d.iter().map(|b| format!("{b:02x}")).collect()));
        }
        Ok(out)
    }
}

/// Una fila "titulo: valor" (el valor se puede seleccionar para copiar).
fn dato(ui: &mut egui::Ui, t: &str, v: &str) {
    if v.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        etiqueta(ui, t);
        ui.add(egui::Label::new(RichText::new(v).color(texto())).selectable(true).wrap());
    });
    ui.add_space(2.0);
}

/// Titulo de una fila, a la izquierda y con ancho fijo (asi los valores quedan en columna).
fn etiqueta(ui: &mut egui::Ui, t: &str) {
    ui.allocate_ui_with_layout(egui::vec2(150.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(150.0);
        ui.label(RichText::new(t).color(tenue()));
    });
}

/// Anillo de uso (de 0 a 1) con el porcentaje en el centro.
fn anillo(ui: &mut egui::Ui, frac: f32, color: egui::Color32, diametro: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(diametro, diametro), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let radio = diametro / 2.0 - 8.0;
    p.circle_stroke(c, radio, Stroke::new(12.0, mezcla(tarjeta(), texto(), 0.10)));
    let n = 96;
    let fin = (n as f32 * frac.clamp(0.0, 1.0)) as usize;
    if fin > 0 {
        let pts: Vec<egui::Pos2> = (0..=fin)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
                c + egui::vec2(a.cos(), a.sin()) * radio
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(12.0, color)));
    }
    p.text(c - egui::vec2(0.0, 6.0), egui::Align2::CENTER_CENTER, format!("{:.0} %", frac * 100.0), egui::FontId::proportional(22.0), texto());
    p.text(c + egui::vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, crate::i18n::tr("usado"), egui::FontId::proportional(12.0), tenue());
}

/// Punto de color + titulo + valor grande + detalle en bytes.
fn leyenda(ui: &mut egui::Ui, color: egui::Color32, t: &str, grande: &str, detalle: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 5.0, color);
        ui.vertical(|ui| {
            ui.label(RichText::new(t).size(12.0).color(tenue()));
            ui.label(RichText::new(grande).size(17.0).strong().color(texto()));
            ui.label(RichText::new(detalle).size(11.0).color(tenue()));
        });
    });
    ui.add_space(4.0);
}

/// Boton de herramienta: titulo y una linea de ayuda.
fn herramienta(ui: &mut egui::Ui, ancho: f32, t: &str, ayuda: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ancho, 58.0), egui::Sense::click());
    let fondo = if resp.hovered() { mezcla(tarjeta(), verde(), 0.16) } else { mezcla(tarjeta(), texto(), 0.05) };
    ui.painter().rect(r, CornerRadius::same(10), fondo, Stroke::new(1.0, if resp.hovered() { verde() } else { borde() }), egui::StrokeKind::Inside);
    ui.painter().text(r.left_top() + egui::vec2(12.0, 10.0), egui::Align2::LEFT_TOP, t, egui::FontId::proportional(14.0), texto());
    ui.painter().text(r.left_top() + egui::vec2(12.0, 32.0), egui::Align2::LEFT_TOP, ayuda, egui::FontId::proportional(11.5), tenue());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn tarjeta_ui(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
    ui.add_space(8.0);
}

fn barra(ui: &mut egui::Ui, frac: f32, peligro: bool) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(4), mezcla(tarjeta(), texto(), 0.12));
    let mut lleno = r;
    lleno.set_width(r.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(lleno, CornerRadius::same(4), if peligro { crate::kit::peligro() } else { verde() });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if let Some(s) = &self.suma {
                s.cancelar.store(true, Ordering::Relaxed);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().frame(crate::kit::centro()).show_inside(ui, |ui| {
            // Cabecera: insignia con la extension (o la letra de la unidad) y el nombre.
            if !self.compacto {
                ui.horizontal(|ui| {
                    let insignia = if let Some(u) = &self.unidad {
                        u.raiz.to_string_lossy().trim_end_matches('\\').to_string()
                    } else if self.dir {
                        "📁".into()
                    } else {
                        self.ruta.extension().map(|x| x.to_string_lossy().to_uppercase()).unwrap_or_else(|| "?".into())
                    };
                    if self.icono.is_none() {
                        self.icono = Some(crate::ajustes::textura_icono(&ctx, &self.ruta, 96));
                    }
                    let (r, _) = ui.allocate_exact_size(egui::vec2(60.0, 60.0), egui::Sense::hover());
                    if let Some(Some(t)) = &self.icono {
                        // Icono real de Windows (el mismo que se ve en el explorador).
                        ui.painter().image(t.id(), r.shrink(2.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    } else {
                        ui.painter().rect(r, CornerRadius::same(14), mezcla(tarjeta(), verde(), 0.18), Stroke::new(1.0, mezcla(tarjeta(), verde(), 0.45)), egui::StrokeKind::Inside);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, insignia.chars().take(5).collect::<String>(), egui::FontId::proportional(if self.unidad.is_some() { 22.0 } else { 15.0 }), verde());
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        if self.unidad.is_some() {
                            let n = if self.etiqueta_nueva.is_empty() { crate::i18n::tr("Sin etiqueta").to_string() } else { self.etiqueta_nueva.clone() };
                            ui.label(RichText::new(n).size(22.0).strong().color(texto()));
                        } else {
                            ui.add(egui::TextEdit::singleline(&mut self.nombre).font(egui::FontId::proportional(17.0)).desired_width(f32::INFINITY));
                        }
                        let sub = self
                            .unidad
                            .as_ref()
                            .map(|u| format!("{} · {} · {}", crate::i18n::tr(u.tipo), u.sistema, crate::i18n::fmt("{} libres de {}", &[&datos::tamano(u.libre), &datos::tamano(u.total)])))
                            .unwrap_or_else(|| self.tipo.clone());
                        ui.label(RichText::new(sub).color(tenue()));
                    });
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let mut tabs = vec![];
                    if self.unidad.is_some() {
                        tabs.push((Pest::Unidad, crate::i18n::tr("Unidad")));
                    } else {
                        tabs.push((Pest::General, crate::i18n::tr("General")));
                    }
                    if !self.dir {
                        tabs.push((Pest::Hash, crate::i18n::tr("Hash")));
                    }
                    let solo = tabs.len() < 2;
                    for (p, n) in tabs {
                        if solo {
                            break;
                        }
                        let sel = self.pest == p;
                        let b = egui::Button::new(RichText::new(n).color(if sel { crate::kit::sobre_acento() } else { texto() })).fill(if sel { verde() } else { mezcla(tarjeta(), texto(), 0.05) }).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(96.0, 28.0));
                        if ui.add(b).clicked() {
                            self.pest = p;
                            if p == Pest::Hash {
                                self.empezar_hash(&ctx);
                            }
                        }
                    }
                });
                ui.separator();
            }
            let alto_pie = if self.compacto { 0.0 } else { 52.0 };
            // Alto ya usado por la cabecera (lo que hay entre el borde del panel y el cursor).
            let arriba = ui.cursor().top() - ui.max_rect().top();
            // auto_shrink vertical: content_size es el alto real del contenido, no el del area
            // (si no, la ventana se media a si misma y crecia en cada cuadro).
            let sa = egui::ScrollArea::vertical().max_height((ui.available_height() - alto_pie).max(80.0)).auto_shrink([false, true]).show(ui, |ui| match self.pest {
                Pest::General => self.general(ui, &ctx),
                Pest::Unidad => self.pagina_unidad(ui),
                Pest::Hash => self.pagina_hash(ui, &ctx),
            });
            // La ventana toma el alto de lo que muestra (cabecera + contenido + pie + margenes).
            let natural = arriba + sa.content_size.y + alto_pie + 24.0;
            crate::ajustes::ajustar_alto(&ctx, natural, &mut self.alto);
            // El pie queda siempre abajo aunque la ventana sea mas alta que el contenido.
            let resto = ui.available_height() - alto_pie;
            if resto > 0.0 {
                ui.add_space(resto);
            }
            if !self.compacto {
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Propiedades de Windows")).color(tenue())).frame(false)).clicked() {
                        crate::explorador::ops::propiedades(windows::Win32::Foundation::HWND::default(), &self.ruta);
                    }
                    if let Some((t, error)) = &self.aviso {
                        ui.label(RichText::new(t).color(if *error { crate::kit::peligro() } else { tenue() }));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(crate::i18n::tr("Cerrar")).min_size(egui::vec2(90.0, 30.0))).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Aplicar")).color(crate::kit::sobre_acento())).fill(verde()).min_size(egui::vec2(90.0, 30.0))).clicked() {
                            self.aplicar();
                        }
                    });
                });
            }
        });
    }
}

impl App {
    fn general(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        tarjeta_ui(ui, |ui| {
            dato(ui, tr("Tipo"), &self.tipo);
            if !self.abre_con.is_empty() {
                ui.horizontal(|ui| {
                    etiqueta(ui, tr("Se abre con"));
                    ui.label(RichText::new(&self.abre_con).color(texto()));
                    if ui.small_button(tr("Cambiar…")).clicked() {
                        if let Some(x) = self.ruta.extension() {
                            crate::asociaciones::elegir_predeterminada(&x.to_string_lossy().to_lowercase());
                            self.abre_con = crate::asociaciones::quien_abre(&x.to_string_lossy().to_lowercase());
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                etiqueta(ui, tr("Ubicación"));
                let u = self.ruta.parent().map(|p| p.display().to_string()).unwrap_or_default();
                ui.add(egui::Label::new(RichText::new(&u).color(texto())).selectable(true).wrap());
                if ui.small_button(tr("Copiar ruta")).clicked() {
                    ctx.copy_text(self.ruta.display().to_string());
                    self.aviso = Some((tr("Ruta copiada").into(), false));
                }
            });
        });
        tarjeta_ui(ui, |ui| {
            if let Some(s) = &self.suma {
                let listo = s.listo.load(Ordering::Relaxed);
                let (b, d) = (s.bytes.load(Ordering::Relaxed), s.disco.load(Ordering::Relaxed));
                let fin = if listo { "" } else { " …" };
                dato(ui, tr("Tamaño"), &format!("{} ({} bytes){fin}", datos::tamano(b), miles(b)));
                dato(ui, tr("Tamaño en disco"), &format!("{} ({} bytes){fin}", datos::tamano(d), miles(d)));
                dato(ui, tr("Contiene"), &crate::i18n::fmt("{} archivos, {} carpetas", &[&miles(s.archivos.load(Ordering::Relaxed)), &miles(s.carpetas.load(Ordering::Relaxed))]));
                if !listo {
                    ui.add(egui::Spinner::new());
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                }
            } else {
                dato(ui, tr("Tamaño"), &format!("{} ({} bytes)", datos::tamano(self.tam), miles(self.tam)));
                dato(ui, tr("Tamaño en disco"), &format!("{} ({} bytes)", datos::tamano(self.disco), miles(self.disco)));
            }
        });
        tarjeta_ui(ui, |ui| {
            dato(ui, tr("Creado"), &self.creado);
            dato(ui, tr("Modificado"), &self.modificado);
            dato(ui, tr("Último acceso"), &self.acceso);
        });
        tarjeta_ui(ui, |ui| {
            subtitulo(ui, tr("ATRIBUTOS"));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.solo_lectura, tr("Solo lectura"));
                ui.checkbox(&mut self.oculto, tr("Oculto"));
                ui.checkbox(&mut self.archivo, tr("Listo para archivar"));
            });
            let mut extra = Vec::new();
            if self.sistema {
                extra.push(tr("De sistema"));
            }
            if self.comprimido {
                extra.push(tr("Comprimido"));
            }
            if self.cifrado {
                extra.push(tr("Cifrado"));
            }
            if !extra.is_empty() {
                ui.label(RichText::new(extra.join(" · ")).color(tenue()));
            }
        });
        if self.bloqueado {
            egui::Frame::new().fill(mezcla(tarjeta(), crate::kit::aviso(), 0.15)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(tr("Este archivo se descargó de internet: Windows puede bloquearlo o avisar al abrirlo.")).color(texto()));
                if ui.button(tr("Desbloquear")).clicked() {
                    self.desbloquear();
                }
            });
        }
    }

    fn pagina_unidad(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let Some(u) = &self.unidad else { return };
        let (libre, total) = (u.libre, u.total);
        let usado = total.saturating_sub(libre);
        let frac = if total > 0 { usado as f32 / total as f32 } else { 0.0 };
        let raiz = u.raiz.clone();
        tarjeta_ui(ui, |ui| {
            ui.horizontal(|ui| {
                etiqueta(ui, tr("Etiqueta"));
                ui.add(egui::TextEdit::singleline(&mut self.etiqueta_nueva).char_limit(32).desired_width(220.0));
            });
            dato(ui, tr("Tipo"), tr(u.tipo));
            dato(ui, tr("Sistema de archivos"), &u.sistema);
            dato(ui, tr("Número de serie"), &format!("{:04X}-{:04X}", u.serie >> 16, u.serie & 0xFFFF));
            if u.cluster > 0 {
                dato(ui, tr("Tamaño de asignación"), &datos::tamano(u.cluster));
            }
        });
        tarjeta_ui(ui, |ui| {
            subtitulo(ui, tr("ESPACIO"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let col = if frac > 0.9 { crate::kit::peligro() } else { verde() };
                anillo(ui, frac, col, 150.0);
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    leyenda(ui, col, tr("Usado"), &datos::tamano(usado), &format!("{} bytes", miles(usado)));
                    leyenda(ui, mezcla(tarjeta(), texto(), 0.25), tr("Libre"), &datos::tamano(libre), &format!("{} bytes", miles(libre)));
                    leyenda(ui, tenue(), tr("Capacidad"), &datos::tamano(total), &format!("{} bytes", miles(total)));
                });
            });
        });
        tarjeta_ui(ui, |ui| {
            subtitulo(ui, tr("HERRAMIENTAS"));
            ui.add_space(4.0);
            let letra: String = raiz.to_string_lossy().chars().take(2).collect();
            let ancho = ((ui.available_width() - 8.0) / 2.0).floor();
            egui::Grid::new("herramientas").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
                if herramienta(ui, ancho, tr("Liberar espacio"), tr("Borra temporales y archivos que sobran")) {
                    crate::abrir("cleanmgr.exe", &format!("/d {}", &letra[..1]));
                }
                if herramienta(ui, ancho, tr("Optimizar unidad"), tr("Desfragmenta o recorta (TRIM) el disco")) {
                    crate::abrir("dfrgui.exe", "");
                }
                ui.end_row();
                if herramienta(ui, ancho, tr("Comprobar errores"), tr("Revisa el disco sin cambiar nada")) {
                    // chkdsk en modo de solo lectura, elevado, en una consola que queda abierta.
                    let args = w(&format!("/k chkdsk {letra} /scan"));
                    unsafe {
                        windows::Win32::UI::Shell::ShellExecuteW(None, windows::core::w!("runas"), windows::core::w!("cmd.exe"), &args, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
                    }
                }
                if herramienta(ui, ancho, tr("Abrir en el explorador"), tr("Ver el contenido de la unidad")) {
                    if std::env::current_exe().is_ok() {
                        let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(&raiz).spawn();
                    }
                }
                ui.end_row();
            });
        });
    }

    fn pagina_hash(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        if self.dir {
            ui.label(RichText::new(tr("El hash se calcula solo para archivos.")).color(tenue()));
            return;
        }
        self.empezar_hash(ctx);
        let Some(h) = self.hash.clone() else { return };
        if self.compacto {
            ui.label(RichText::new(datos::nombre_de(&self.ruta)).strong().color(texto()));
            ui.label(RichText::new(format!("{} · {}", datos::tamano(self.tam), self.ruta.parent().map(|p| p.display().to_string()).unwrap_or_default())).color(tenue()));
            ui.add_space(6.0);
        }
        let res = h.resultado.lock().ok().and_then(|r| r.clone());
        match res {
            None => {
                let total = h.total.load(Ordering::Relaxed).max(1);
                let frac = h.leidos.load(Ordering::Relaxed) as f32 / total as f32;
                tarjeta_ui(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::fmt("Calculando… {} %", &[&((frac * 100.0) as u32)])).color(texto()));
                    barra(ui, frac, false);
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(crate::kit::peligro()));
            }
            Some(Ok(v)) => {
                let cmp = self.comparar.trim().to_lowercase().replace([' ', '-', ':'], "");
                tarjeta_ui(ui, |ui| {
                    for (n, val) in &v {
                        let coincide = !cmp.is_empty() && cmp == *val;
                        ui.horizontal(|ui| {
                            ui.add_sized([70.0, 20.0], egui::Label::new(RichText::new(n).color(if coincide { verde() } else { tenue() }).strong()));
                            let b = egui::Button::new(RichText::new(val).monospace().color(texto())).frame(false).wrap();
                            if ui.add(b).on_hover_text(tr("Clic para copiar")).clicked() {
                                ctx.copy_text(val.clone());
                                self.aviso = Some((crate::i18n::fmt("{} copiado", &[n]), false));
                            }
                        });
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("Comparar:")).color(tenue()));
                    ui.add(egui::TextEdit::singleline(&mut self.comparar).hint_text(tr("Pega un hash para compararlo")).desired_width(f32::INFINITY));
                });
                if !cmp.is_empty() {
                    let ok = v.iter().any(|(_, x)| *x == cmp);
                    let (t, c) = if ok { (tr("✔ Coincide: el archivo es el mismo."), verde()) } else { (tr("✘ No coincide con ninguno."), crate::kit::peligro()) };
                    ui.label(RichText::new(t).strong().color(c));
                }
                if self.compacto {
                    if let Some((t, _)) = &self.aviso {
                        ui.label(RichText::new(t).color(tenue()));
                    }
                }
                if ui.button(tr("Copiar todo")).clicked() {
                    ctx.copy_text(v.iter().map(|(n, x)| format!("{n}: {x}")).collect::<Vec<_>>().join("\r\n"));
                    self.aviso = Some((tr("Copiado").into(), false));
                }
            }
        }
    }
}

/// 1234567 -> "1.234.567".
fn miles(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

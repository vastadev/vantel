//! Dialogo «Convertir» (`vantel.exe --convertir <lista>`): imagenes, tablas, documentos, musica y
//! videos, de a uno o muchos. La lista es igual a la de «Comprimir»: la carpeta y despues los archivos.
//!
//! Nunca toca los originales: lo nuevo queda al lado, con un nombre libre.

pub mod documento;
pub mod imagen;
pub mod medios;
mod rusty;
pub mod tabla;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use eframe::egui;
use egui::{Align, Layout, RichText};

use crate::explorador::{comprimir::libre, datos};
use crate::i18n::{fmt, tr};
use crate::kit;
use documento::DocFormat;
use medios::Salida;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Clase {
    Imagen,
    Tabla,
    Documento,
    Audio,
    Video,
}

fn clase(p: &Path) -> Option<Clase> {
    if imagen::es_imagen(p) {
        Some(Clase::Imagen)
    } else if tabla::es_tabla(p) {
        Some(Clase::Tabla)
    } else if documento::es_documento(p) {
        Some(Clase::Documento)
    } else if medios::es_audio(p) {
        Some(Clase::Audio)
    } else if medios::es_video(p) {
        Some(Clase::Video)
    } else {
        None
    }
}

/// El texto que se ve en una imagen, leido por Windows en este mismo equipo.
pub fn texto_de(p: &Path) -> Result<String, String> {
    // El lector de Windows no acepta imagenes muy grandes.
    let mut i = imagen::abrir(p)?.achicar(4000)?;
    i.px.chunks_exact_mut(4).for_each(|c| c.swap(0, 2));
    let t = crate::recorte::ocr(&i.px, i.w as i32, i.h as i32).ok_or_else(|| tr("Windows no tiene instalado el lector de texto para tu idioma.").to_string())?;
    if t.trim().is_empty() { Err(tr("No se encontró texto en la imagen.").into()) } else { Ok(t.trim_end().replace('\n', "\r\n")) }
}

/// Si el explorador ofrece «Convertir» para este archivo.
pub fn se_puede(p: &Path) -> bool {
    clase(p).is_some()
}

#[derive(Clone, Debug)]
struct Ajustes {
    /// None = mismo formato, solo quitar los datos ocultos.
    imagen: Option<imagen::Formato>,
    calidad: u32,
    lado: u32,
    giro: u32,
    un_pdf: bool,
    tabla: tabla::Formato,
    doc: DocFormat,
    medio: medios::Opciones,
}

#[derive(Default)]
struct Trabajo {
    hechos: AtomicUsize,
    parar: AtomicBool,
    /// Avance del archivo actual, en milesimas (audio y video).
    parte: AtomicUsize,
    fin: AtomicBool,
    /// Archivo nuevo, tamano de antes y de ahora.
    listos: Mutex<Vec<(PathBuf, u64, u64)>>,
    errores: Mutex<Vec<(String, String)>>,
}

struct App {
    clase: Clase,
    archivos: Vec<PathBuf>,
    otros: usize,
    a: Ajustes,
    propio: String,
    /// Desde y hasta, como se escriben («1:20»).
    corte: (String, String),
    trabajo: Option<Arc<Trabajo>>,
    alto: f32,
}

pub fn ejecutar() {
    let args: Vec<String> = std::env::args().collect();
    let Some(lista) = args.iter().position(|a| a == "--convertir").and_then(|i| args.get(i + 1)) else { return };
    let t = std::fs::read_to_string(lista).unwrap_or_default();
    let _ = std::fs::remove_file(lista);
    let v: Vec<PathBuf> = t.lines().skip(1).filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect();
    let Some(app) = App::nueva(v) else { return };
    kit::abrir(tr("Convertir"), include_bytes!("../../assets/logo/apps/rgba/vantel-explorador-96.rgba"), [600.0, 480.0], [480.0, 300.0], move |_| app);
}

fn nombre(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn junto(p: &Path, sufijo: &str, ext: &str) -> PathBuf {
    libre(p.parent().unwrap_or(Path::new("")), &format!("{}{sufijo}", nombre(p)), ext)
}

/// Escribe en un archivo nuevo; si falla a medias, no deja el pedazo.
fn guardar(p: &Path, b: &[u8]) -> Result<(), String> {
    std::fs::write(p, b).map_err(|e| {
        let _ = std::fs::remove_file(p);
        e.to_string()
    })
}

fn convertir_uno(p: &Path, c: Clase, a: &Ajustes, t: &Trabajo, ctx: &egui::Context) -> Result<PathBuf, String> {
    match c {
        Clase::Imagen => {
            let Some(f) = a.imagen else {
                let b = std::fs::read(p).map_err(|e| e.to_string())?;
                let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "png") {
                    return Err(tr("Los datos se quitan sin tocar la imagen solo en JPEG y PNG. Para este, elige un formato: la copia sale limpia.").into());
                }
                let limpia = imagen::limpiar(&b).ok_or_else(|| tr("No tenía datos ocultos.").to_string())?;
                let d = junto(p, tr(" (sin datos)"), &ext);
                return guardar(&d, &limpia).map(|_| d);
            };
            let i = preparar(p, a)?;
            let d = junto(p, "", f.ext());
            guardar(&d, &imagen::codificar(&i, f, a.calidad)?).map(|_| d)
        }
        Clase::Tabla => {
            let t = tabla::abrir(p)?;
            let d = junto(p, "", a.tabla.ext());
            guardar(&d, &tabla::escribir(&t, a.tabla, &nombre(p))?).map(|_| d)
        }
        Clase::Audio | Clase::Video => {
            let o = &a.medio;
            if o.salida.es_video() && !medios::sabe_escribir(o.salida) {
                return Err(tr("Este equipo no sabe escribir ese formato de video. Usa MP4 normal.").into());
            }
            let d = junto(p, "", o.salida.ext());
            let va = |f: f32| {
                let n = (f * 1000.0) as usize;
                if t.parte.swap(n, Relaxed) != n {
                    ctx.request_repaint();
                }
                !t.parar.load(Relaxed)
            };
            match medios::convertir(p, &d, o, &va)? {
                true => Ok(d),
                false => Err(tr("Cancelado").into()),
            }
        }
        Clase::Documento if a.doc == DocFormat::Pdf => {
            let d = junto(p, "", "pdf");
            documento::a_pdf(p, &d).map(|_| d)
        }
        Clase::Documento => {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if a.doc == DocFormat::source_of_ext(&ext).unwrap_or(DocFormat::Pdf) {
                return Err(tr("Ya está en ese formato.").into());
            }
            let b = match a.doc {
                DocFormat::Html => documento::a_html(p)?.unwrap_or_default().into_bytes(),
                f => documento::otro(p, f)?,
            };
            let d = junto(p, "", a.doc.ext());
            guardar(&d, &b).map(|_| d)
        }
    }
}

fn preparar(p: &Path, a: &Ajustes) -> Result<imagen::Imagen, String> {
    Ok(imagen::abrir(p)?.achicar(a.lado)?.girar(a.giro))
}

fn lanzar(v: Vec<PathBuf>, c: Clase, a: Ajustes, ctx: egui::Context) -> Arc<Trabajo> {
    let t = Arc::new(Trabajo::default());
    let w = t.clone();
    let (s, n) = (t.clone(), v.len().max(1));
    crate::avances::seguir("convertir", "--convertir", tr("Convirtiendo").into(), move || {
        let h = s.hechos.load(Relaxed);
        (!s.fin.load(Relaxed)).then(|| (Some((h as f32 + s.parte.load(Relaxed) as f32 / 1000.0) / n as f32), format!("{h} / {n}")))
    });
    std::thread::spawn(move || {
        let tam = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        if c == Clase::Imagen && a.imagen == Some(imagen::Formato::Pdf) && a.un_pdf && v.len() > 1 {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let mut l = Vec::new();
            for p in &v {
                if w.parar.load(Relaxed) {
                    break;
                }
                match preparar(p, &a) {
                    Ok(i) => l.push(i),
                    Err(e) => w.errores.lock().unwrap().push((datos::nombre_de(p), e)),
                }
                w.hechos.fetch_add(1, Relaxed);
                ctx.request_repaint();
            }
            if !l.is_empty() && !w.parar.load(Relaxed) {
                let d = junto(&v[0], "", "pdf");
                match imagen::pdf(&l, a.calidad).and_then(|b| guardar(&d, &b)) {
                    Ok(()) => w.listos.lock().unwrap().push((d.clone(), v.iter().map(|p| tam(p)).sum(), tam(&d))),
                    Err(e) => w.errores.lock().unwrap().push((datos::nombre_de(&d), e)),
                }
            }
        } else {
            let sig = AtomicUsize::new(0);
            // Edge arma un PDF a la vez; el AVIF ya reparte solo entre los nucleos.
            let n = match (c, a.imagen) {
                // Los codificadores de video ya usan toda la tarjeta o todos los nucleos.
                (Clase::Documento | Clase::Audio | Clase::Video, _) => 1,
                (_, Some(imagen::Formato::Avif)) => 2,
                _ => std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6),
            };
            // Elegir el nombre y crear el archivo va de a uno, para que dos no tomen el mismo.
            let turno = Mutex::new(());
            std::thread::scope(|s| {
                for _ in 0..n.min(v.len()) {
                    s.spawn(|| {
                        unsafe {
                            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                        }
                        while let Some(p) = v.get(sig.fetch_add(1, Relaxed)).filter(|_| !w.parar.load(Relaxed)) {
                            let r = uno_por_turno(p, c, &a, &turno, &w, &ctx);
                            w.parte.store(0, Relaxed);
                            match r {
                                Ok(d) => {
                                    let n = tam(&d);
                                    w.listos.lock().unwrap().push((d, tam(p), n));
                                }
                                Err(e) => w.errores.lock().unwrap().push((datos::nombre_de(p), e)),
                            }
                            w.hechos.fetch_add(1, Relaxed);
                            ctx.request_repaint();
                        }
                    });
                }
            });
        }
        w.fin.store(true, Relaxed);
        ctx.request_repaint();
    });
    t
}

/// Las imagenes se codifican en paralelo y solo se turnan para guardar.
fn uno_por_turno(p: &Path, c: Clase, a: &Ajustes, turno: &Mutex<()>, t: &Trabajo, ctx: &egui::Context) -> Result<PathBuf, String> {
    if let (Clase::Imagen, Some(f)) = (c, a.imagen) {
        let b = imagen::codificar(&preparar(p, a)?, f, a.calidad)?;
        let _t = turno.lock().unwrap_or_else(|e| e.into_inner());
        let d = junto(p, "", f.ext());
        return guardar(&d, &b).map(|_| d);
    }
    let _t = turno.lock().unwrap_or_else(|e| e.into_inner());
    convertir_uno(p, c, a, t, ctx)
}

impl App {
    fn nueva(v: Vec<PathBuf>) -> Option<App> {
        // Si hay de varias clases, manda la mas numerosa.
        let c = [Clase::Imagen, Clase::Tabla, Clase::Documento, Clase::Audio, Clase::Video].into_iter().rev().max_by_key(|c| v.iter().filter(|p| clase(p) == Some(*c)).count())?;
        let total = v.len();
        let archivos: Vec<PathBuf> = v.into_iter().filter(|p| clase(p) == Some(c)).collect();
        let ext = archivos.first()?.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let a = Ajustes {
            imagen: Some(if matches!(ext.as_str(), "jpg" | "jpeg") { imagen::Formato::Webp } else { imagen::Formato::Jpeg }),
            calidad: 85,
            lado: 0,
            giro: 0,
            un_pdf: true,
            tabla: if ext == "xlsx" { tabla::Formato::Csv } else { tabla::Formato::Xlsx },
            doc: DocFormat::Pdf,
            medio: medios::Opciones { salida: if c == Clase::Video { Salida::Mp4 } else if ext == "mp3" { Salida::M4a } else { Salida::Mp3 }, calidad: 85, lado: 0, desde: 0.0, hasta: 0.0 },
        };
        Some(App { clase: c, otros: total - archivos.len(), archivos, a, propio: "1600".into(), corte: Default::default(), trabajo: None, alto: 0.0 })
    }

    fn opciones(&mut self, ui: &mut egui::Ui) {
        let grupo = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(8.0);
            kit::rotulo(ui, t);
        };
        ui.spacing_mut().item_spacing.y = 6.0;
        match self.clase {
            Clase::Imagen => {
                use imagen::Formato::*;
                grupo(ui, tr("Formato"));
                kit::segmentos(ui, &mut self.a.imagen, &[(Some(Jpeg), "JPEG"), (Some(Png), "PNG"), (Some(Webp), "WebP"), (Some(Avif), "AVIF"), (Some(Tiff), "TIFF"), (Some(Pdf), "PDF"), (None, tr("Igual"))]);
                kit::segmentos(ui, &mut self.a.imagen, &[(Some(Gif), "GIF"), (Some(Bmp), "BMP"), (Some(Jxl), "JPEG XL"), (Some(Qoi), "QOI"), (Some(Ico), "ICO")]);
                kit::chico(
                    ui,
                    match self.a.imagen {
                        Some(Jpeg) => tr("Para fotos. Se abre en todas partes. No guarda transparencia."),
                        Some(Png) => tr("Sin pérdida. Para capturas, logos y dibujos."),
                        Some(Webp) => tr("Más liviana que JPEG y con transparencia. Para la web."),
                        Some(Avif) => tr("La más liviana. Tarda más y los programas antiguos no la abren."),
                        Some(Tiff) => tr("Sin pérdida. Para imprenta y archivo."),
                        Some(Ico) => tr("Ícono de Windows con todos sus tamaños."),
                        Some(Pdf) => tr("Una imagen por página."),
                        Some(Gif) => tr("256 colores. Para dibujos simples; en una foto se nota."),
                        Some(Bmp) => tr("Sin comprimir, muy pesada. Para programas antiguos."),
                        Some(Jxl) => tr("Más liviana que JPEG y con mejor calidad, pero pocos programas la abren todavía."),
                        Some(Qoi) => tr("Sin pérdida y muy rápida. La usan algunos juegos."),
                        None => tr("No cambia la imagen: solo quita el lugar, la cámara, la fecha y otros datos ocultos."),
                    },
                );
                let Some(f) = self.a.imagen else { return };
                if f == Pdf && self.archivos.len() > 1 {
                    kit::segmentos(ui, &mut self.a.un_pdf, &[(true, tr("Un solo PDF")), (false, tr("Uno por imagen"))]);
                }
                if f.con_calidad() {
                    grupo(ui, tr("Calidad"));
                    kit::segmentos(ui, &mut self.a.calidad, &[(60, tr("Liviana")), (85, tr("Normal")), (95, tr("Alta"))]);
                }
                if f != Ico {
                    grupo(ui, tr("Tamaño (lado más largo)"));
                    let mut s = if [0, 3840, 1920, 1280, 800].contains(&self.a.lado) { self.a.lado } else { 1 };
                    if kit::segmentos(ui, &mut s, &[(0, tr("Original")), (3840, "3840"), (1920, "1920"), (1280, "1280"), (800, "800"), (1, tr("Otro"))]) {
                        self.a.lado = if s == 1 { self.propio.parse().unwrap_or(1600) } else { s };
                    }
                    if s == 1 {
                        ui.horizontal(|ui| {
                            if ui.add(egui::TextEdit::singleline(&mut self.propio).desired_width(90.0).margin(egui::Margin::symmetric(10, 7))).changed() {
                                self.a.lado = self.propio.trim().parse().ok().filter(|n| (16..=30_000).contains(n)).unwrap_or(1600);
                            }
                            kit::chico(ui, tr("píxeles. Las más chicas no se agrandan."));
                        });
                    }
                }
                grupo(ui, tr("Girar"));
                kit::segmentos(ui, &mut self.a.giro, &[(0, tr("No")), (1, tr("Derecha")), (3, tr("Izquierda")), (2, tr("Media vuelta"))]);
            }
            Clase::Tabla => {
                use tabla::Formato::*;
                grupo(ui, tr("Formato"));
                kit::segmentos(ui, &mut self.a.tabla, &[(Xlsx, "Excel"), (Ods, "ODS"), (Csv, "CSV"), (Tsv, "TSV"), (Json, "JSON"), (Html, "HTML"), (Markdown, "Markdown")]);
                kit::chico(ui, tr("Pasa los valores de la primera hoja con datos. Las fórmulas, los colores y los gráficos no se copian."));
            }
            Clase::Documento => {
                grupo(ui, tr("Formato"));
                kit::segmentos(ui, &mut self.a.doc, &[(DocFormat::Pdf, "PDF"), (DocFormat::Docx, "Word"), (DocFormat::Html, "HTML"), (DocFormat::Md, "Markdown"), (DocFormat::Txt, tr("Texto"))]);
                kit::chico(ui, tr("De Word, OpenDocument y EPUB se conservan títulos, listas, tablas, imágenes y negritas. Los encabezados de página, columnas y cuadros de texto no."));
            }
            Clase::Audio | Clase::Video => self.opciones_medio(ui, &grupo),
        }
    }

    fn opciones_medio(&mut self, ui: &mut egui::Ui, grupo: &dyn Fn(&mut egui::Ui, &str)) {
        use Salida::*;
        let o = &mut self.a.medio;
        grupo(ui, tr("Formato"));
        if self.clase == Clase::Video {
            let mut v = vec![(Mp4, "MP4")];
            if medios::sabe_escribir(Hevc) {
                v.push((Hevc, "MP4 HEVC"));
            }
            if medios::sabe_escribir(Av1) {
                v.push((Av1, "MP4 AV1"));
            }
            v.extend([(Gif, "GIF"), (Png, "PNG"), (Jpeg, "JPEG")]);
            kit::segmentos(ui, &mut o.salida, &v);
            kit::chico(ui, tr("O quédate solo con el sonido:"));
        }
        kit::segmentos(ui, &mut o.salida, &[(Mp3, "MP3"), (M4a, "M4A"), (Flac, "FLAC"), (Wav, "WAV")]);
        kit::chico(
            ui,
            match o.salida {
                Mp4 => tr("H.264 con sonido AAC. Se reproduce en todas partes."),
                Hevc => tr("Pesa menos que MP4 normal con la misma calidad. Los equipos antiguos no lo abren."),
                Av1 => tr("El más liviano. Necesita un equipo o navegador reciente."),
                Gif => tr("Animado, sin sonido y con pocos colores. Para pedazos cortos."),
                Png | Jpeg => tr("Una sola imagen del video: la del segundo que pongas en «Desde»."),
                Mp3 => tr("Se reproduce en todas partes."),
                M4a => tr("AAC: suena mejor que MP3 con el mismo peso."),
                Flac => tr("Sin pérdida. No mejora lo que ya venía comprimido."),
                Wav => tr("Sin comprimir. Pesa mucho; para editar."),
            },
        );
        if o.salida.con_calidad() {
            grupo(ui, tr("Calidad"));
            kit::segmentos(ui, &mut o.calidad, &[(60, tr("Liviana")), (85, tr("Normal")), (95, tr("Alta"))]);
        }
        if o.salida == Gif {
            grupo(ui, tr("Tamaño (lado más largo)"));
            let mut l = if [320, 640, 800].contains(&o.lado) { o.lado } else { 480 };
            kit::segmentos(ui, &mut l, &[(320, "320"), (480, "480"), (640, "640"), (800, "800")]);
            o.lado = l;
        } else if !o.salida.es_sonido() {
            grupo(ui, tr("Tamaño"));
            let mut l = if [2160, 1080, 720, 480].contains(&o.lado) { o.lado } else { 0 };
            kit::segmentos(ui, &mut l, &[(0, tr("Original")), (2160, "4K"), (1080, "1080p"), (720, "720p"), (480, "480p")]);
            o.lado = l;
        }
        grupo(ui, tr("Cortar (opcional)"));
        let mut malo = false;
        ui.horizontal(|ui| {
            for (t, s, v) in [(tr("Desde"), &mut self.corte.0, &mut o.desde), (tr("Hasta"), &mut self.corte.1, &mut o.hasta)] {
                if t == tr("Hasta") && matches!(o.salida, Png | Jpeg) {
                    continue;
                }
                ui.label(RichText::new(t).color(kit::tenue()));
                ui.add(egui::TextEdit::singleline(s).hint_text("0:00").desired_width(70.0).margin(egui::Margin::symmetric(10, 7)));
                let n = segundos(s);
                malo |= n.is_none();
                *v = n.unwrap_or(0.0);
            }
        });
        kit::chico(ui, if malo { tr("Escribe el tiempo así: 1:20, o en segundos.") } else { tr("Minutos y segundos. Vacío es entero.") });
    }

    fn resultado(&mut self, ui: &mut egui::Ui, t: &Trabajo) {
        let (h, n, fin) = (t.hechos.load(Relaxed), self.archivos.len(), t.fin.load(Relaxed));
        let (listos, errores) = (t.listos.lock().unwrap().clone(), t.errores.lock().unwrap().clone());
        kit::caja(ui, |ui| {
            if !fin {
                ui.label(RichText::new(fmt("Convirtiendo {} de {}…", &[&(h + 1).min(n), &n])).strong().color(kit::texto()));
                let parte = t.parte.load(Relaxed) as f32 / 1000.0;
                let medio = matches!(self.clase, Clase::Audio | Clase::Video);
                kit::avance(ui, (n > 1 || medio).then_some((h as f32 + parte) / n as f32), kit::acento());
                if kit::secundario(ui, tr("Cancelar"), true) {
                    t.parar.store(true, Relaxed);
                }
                return;
            }
            let (antes, ahora) = listos.iter().fold((0, 0), |a, x| (a.0 + x.1, a.1 + x.2));
            let t1 = match listos.len() {
                0 => tr("No se convirtió nada").to_string(),
                1 => datos::nombre_de(&listos[0].0),
                n => fmt("{} archivos listos", &[&n]),
            };
            ui.add(egui::Label::new(RichText::new(t1).size(16.0).strong().color(kit::texto())).wrap());
            if !listos.is_empty() {
                ui.label(RichText::new(format!("{} → {}", datos::tamano(antes), datos::tamano(ahora))).color(kit::tenue()));
            }
            ui.horizontal(|ui| {
                if let Some((p, ..)) = listos.first() {
                    if kit::primario(ui, tr("Mostrar en la carpeta"), true) {
                        if let Some(d) = p.parent() {
                            let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(d).spawn();
                        }
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if kit::secundario(ui, tr("Volver"), true) {
                    self.trabajo = None;
                }
            });
        });
        if !errores.is_empty() {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (n, e) in errores {
                    ui.add(egui::Label::new(RichText::new(format!("{n}: {e}")).color(kit::peligro())).wrap());
                }
            });
        }
    }

    fn pintar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let que = if let [a] = &self.archivos[..] { datos::nombre_de(a) } else { fmt("{} archivos", &[&self.archivos.len()]) };
        let que = if self.otros > 0 { format!("{que} · {}", fmt("{} de otro tipo no se incluyen", &[&self.otros])) } else { que };
        kit::titulo(ui, tr("Convertir"), &que);
        if let Some(t) = self.trabajo.clone() {
            ui.add_space(10.0);
            return self.resultado(ui, &t);
        }
        let arriba = ui.cursor().top() - ui.max_rect().top();
        let sa = egui::ScrollArea::vertical().max_height((ui.available_height() - 52.0).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            self.opciones(ui);
        });
        crate::ajustes::ajustar_alto(&ctx, arriba + sa.content_size.y + 52.0 + 44.0, &mut self.alto);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if kit::primario(ui, if self.clase == Clase::Imagen && self.a.imagen.is_none() { tr("Quitar datos") } else { tr("Convertir") }, true) || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.trabajo = Some(lanzar(self.archivos.clone(), self.clase, self.a.clone(), ctx.clone()));
                    }
                    if kit::secundario(ui, tr("Cancelar"), true) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| kit::chico(ui, tr("Los originales no se tocan.")));
                });
            });
        });
    }
}

/// «1:20», «1:02:03», «80» o «12,5» en segundos. Vacio es 0.
fn segundos(t: &str) -> Option<f64> {
    let t = t.trim().replace(',', ".");
    if t.is_empty() {
        return Some(0.0);
    }
    t.split(':').try_fold(0.0, |a, p| p.trim().parse::<f64>().ok().filter(|n| *n >= 0.0 && n.is_finite()).map(|n| a * 60.0 + n))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            match self.trabajo.as_ref().filter(|t| !t.fin.load(Relaxed)) {
                Some(t) => t.parar.store(true, Relaxed),
                None => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        egui::CentralPanel::default().frame(kit::dialogo()).show(ui, |ui| self.pintar(ui));
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    for (n, v) in [("imagenes", vec!["C:\\a\\playa.png", "C:\\a\\cerro.heic", "C:\\a\\x.txt"]), ("tablas", vec!["C:\\a\\notas.csv"]), ("video", vec!["C:\\a\\viaje.mkv"]), ("musica", vec!["C:\\a\\tema.flac"])] {
        let mut a = App::nueva(v.into_iter().map(PathBuf::from).collect()).unwrap();
        crate::kit_foto::foto(&format!("convertir-{n}-{tema}"), 600, match n {
            "tablas" => 230,
            "imagenes" => 510,
            _ => 490,
        }, tema, |ui| {
            egui::CentralPanel::default().frame(kit::dialogo()).show(ui, |ui| a.pintar(ui));
        });
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_tiempos() {
        assert_eq!([segundos(""), segundos("1:20"), segundos("1:02:03"), segundos("12,5"), segundos("x")], [Some(0.0), Some(80.0), Some(3723.0), Some(12.5), None]);
    }

    /// De Markdown a Word, y de ese Word a Markdown, texto y HTML; y un EPUB minimo.
    #[test]
    fn documentos_ida_y_vuelta() {
        let d = std::env::temp_dir().join(format!("vantel-docs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let m = d.join("a.md");
        std::fs::write(&m, "# Título\n\nUn *párrafo* con **negrita**.\n\n- uno\n- dos\n\n| a | b |\n|---|---|\n| 1 | 2 |\n").unwrap();
        let w = d.join("b.docx");
        std::fs::write(&w, documento::otro(&m, DocFormat::Docx).unwrap()).unwrap();
        let t = |p: &Path, f| String::from_utf8(documento::otro(p, f).unwrap()).unwrap();
        let v = t(&w, DocFormat::Md);
        assert!(v.contains("# Título") && v.contains("**negrita**") && v.contains("- uno") && v.contains("| 1"), "{v}");
        assert!(t(&w, DocFormat::Txt).contains("Un párrafo con negrita."));
        let e = d.join("c.epub");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&e).unwrap());
        for (n, c) in [
            ("META-INF/container.xml", "<container xmlns='urn:oasis:names:tc:opendocument:xmlns:container'><rootfiles><rootfile full-path='o.opf' media-type='application/oebps-package+xml'/></rootfiles></container>"),
            ("o.opf", "<package xmlns='http://www.idpf.org/2007/opf'><metadata/><manifest><item id='a' href='a.xhtml' media-type='application/xhtml+xml'/></manifest><spine><itemref idref='a'/></spine></package>"),
            ("a.xhtml", "<html xmlns='http://www.w3.org/1999/xhtml'><body><h1>Capítulo</h1><p>Había una vez.</p></body></html>"),
        ] {
            use std::io::Write;
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        assert!(documento::a_html(&e).unwrap().unwrap().contains("Había una vez."));
        std::fs::write(&e, b"nada").unwrap();
        assert!(documento::otro(&e, DocFormat::Txt).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn en_masa_sin_pisar() {
        let d = std::env::temp_dir().join(format!("vantel-conv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // Dos con el mismo nombre y distinta extension: salen dos JPEG distintos.
        let img = imagen::Imagen { w: 40, h: 20, px: [200, 30, 30, 255].repeat(800) };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        std::fs::write(d.join("a.png"), imagen::codificar(&img, imagen::Formato::Png, 0).unwrap()).unwrap();
        std::fs::write(d.join("a.tif"), imagen::codificar(&img, imagen::Formato::Tiff, 0).unwrap()).unwrap();
        std::fs::write(d.join("rota.png"), b"no soy una imagen").unwrap();
        let mut a = App::nueva(vec![d.join("a.png"), d.join("a.tif"), d.join("rota.png"), d.join("x.csv")]).unwrap();
        assert_eq!((a.clase, a.otros), (Clase::Imagen, 1));
        a.a.giro = 1;
        let t = lanzar(a.archivos.clone(), a.clase, a.a.clone(), egui::Context::default());
        while !t.fin.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(t.errores.lock().unwrap().len(), 1);
        let mut n: Vec<String> = t.listos.lock().unwrap().iter().map(|x| datos::nombre_de(&x.0)).collect();
        n.sort();
        assert_eq!(n, ["a (2).jpg", "a.jpg"]);
        let i = imagen::abrir(&d.join("a.jpg")).unwrap();
        assert_eq!((i.w, i.h), (20, 40));
        let _ = std::fs::remove_dir_all(&d);
    }
}

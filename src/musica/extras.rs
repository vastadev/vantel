//! Lo que rodea a la cola: elegir varias canciones, editar sus datos, listas M3U, podcasts, el
//! ecualizador y el reproductor chico.

use std::path::{Path, PathBuf};

use super::*;

// ---------------------------------------------------------------------------------------------
// Listas M3U
// ---------------------------------------------------------------------------------------------

pub fn es_m3u(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}

/// Las canciones de una lista, en su orden. Las rutas pueden ser relativas a donde esta la lista.
pub fn leer_m3u(texto: &str, base: &Path) -> Vec<String> {
    texto
        .trim_start_matches('\u{FEFF}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            if l.starts_with("http://") || l.starts_with("https://") {
                return l.to_string();
            }
            let l = l.strip_prefix("file:///").unwrap_or(l).replace('/', "\\");
            let p = PathBuf::from(&l);
            if p.is_absolute() { l } else { base.join(p).to_string_lossy().to_string() }
        })
        .collect()
}

pub fn escribir_m3u(canciones: &[Cancion]) -> String {
    let mut s = String::from("#EXTM3U\r\n");
    for c in canciones {
        let t = if c.artista.is_empty() { c.titulo.clone() } else { format!("{} - {}", c.artista, c.titulo) };
        s.push_str(&format!("#EXTINF:{},{}\r\n{}\r\n", if c.dura > 0.0 { c.dura.round() as i64 } else { -1 }, t.replace(['\r', '\n'], " "), c.ruta));
    }
    s
}

/// Un nombre que sirve para un archivo.
fn nombre_de_archivo(n: &str) -> String {
    let n: String = n.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '-' } else { c }).collect();
    let n = n.trim().trim_end_matches('.').to_string();
    if n.is_empty() { tr("Lista").into() } else { n }
}

// ---------------------------------------------------------------------------------------------
// Editar datos
// ---------------------------------------------------------------------------------------------

/// Titulo, artista, album, artista del album, numero, año, genero.
pub const CAMPOS: [&str; 7] = ["Título", "Artista", "Álbum", "Artista del álbum", "Número de pista", "Año", "Género"];

pub struct Editor {
    pub canciones: Vec<Cancion>,
    pub valores: [String; 7],
    /// Los que se van a escribir. Con varias canciones parten todos apagados.
    pub escribe: [bool; 7],
    pub guardando: bool,
    pub error: Option<String>,
}

impl Editor {
    pub fn nuevo(canciones: Vec<Cancion>) -> Self {
        let igual = |f: &dyn Fn(&Cancion) -> String| {
            let v = canciones.first().map(f).unwrap_or_default();
            if canciones.iter().all(|c| f(c) == v) { v } else { String::new() }
        };
        let valores = [igual(&|c| c.titulo.clone()), igual(&|c| c.artista.clone()), igual(&|c| c.album.clone()), igual(&|c| c.de.clone()), igual(&|c| if c.pista > 0 { c.pista.to_string() } else { String::new() }), String::new(), String::new()];
        Editor { canciones, valores, escribe: [false; 7], guardando: false, error: None }
    }
}

/// Escribe los datos en el archivo con las propiedades de Windows (las mismas del Explorador).
pub fn escribir_datos(p: &Path, valores: &[(usize, String)]) -> Result<(), String> {
    use windows::core::{GUID, HSTRING, PROPVARIANT};
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSCoerceToCanonicalValue, SHGetPropertyStoreFromParsingName, GPS_READWRITE, PROPERTYKEY};
    const MUSICA: u128 = 0x56A3372E_CE9C_11D2_9F0E_006097C686F6;
    const TEXTO: u128 = 0xF29F85E0_4FF9_1068_AB91_08002B27B3D9;
    const CLAVES: [(u128, u32); 7] = [(TEXTO, 2), (MUSICA, 2), (MUSICA, 4), (MUSICA, 13), (MUSICA, 7), (MUSICA, 5), (MUSICA, 11)];
    let mal = |e: windows::core::Error| match e.code().0 as u32 {
        0x80070020 | 0x80030020 => tr("El archivo está en uso. Prueba cuando no esté sonando.").to_string(),
        0x80070005 | 0x80030005 => tr("El archivo es de solo lectura.").to_string(),
        _ => tr("Windows no sabe escribir datos en este formato.").to_string(),
    };
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreFromParsingName(&HSTRING::from(p.as_os_str()), None, GPS_READWRITE).map_err(mal)?;
        for (i, v) in valores {
            let k = PROPERTYKEY { fmtid: GUID::from_u128(CLAVES[*i].0), pid: CLAVES[*i].1 };
            let v = v.trim();
            let mut pv = if v.is_empty() {
                PROPVARIANT::default()
            } else if matches!(i, 4 | 5) {
                PROPVARIANT::from(v.parse::<u32>().map_err(|_| tr("El número de pista y el año van solo con números.").to_string())?)
            } else {
                PROPVARIANT::from(v)
            };
            // De texto suelto a lo que pide cada campo (el artista, por ejemplo, es una lista).
            if !v.is_empty() {
                PSCoerceToCanonicalValue(&k, &mut pv).map_err(mal)?;
            }
            s.SetValue(&k, &pv).map_err(mal)?;
        }
        s.Commit().map_err(mal)
    }
}

impl App {
    /// La ventanita para editar los datos de una o varias canciones.
    pub(super) fn dibujar_editor(&mut self, ctx: &egui::Context) {
        let Some(e) = &mut self.editor else { return };
        let (mut cerrar, mut guardar) = (false, false);
        let r = egui::Modal::new(egui::Id::new("editar_datos")).frame(kit::dialogo()).show(ctx, |ui| {
            ui.set_width(420.0);
            let n = e.canciones.len();
            kit::titulo(ui, tr("Editar datos"), &if n == 1 { e.canciones[0].ruta.clone() } else { fmt("{} canciones: solo cambia lo que marques", &[&n]) });
            ui.add_space(6.0);
            for (i, c) in CAMPOS.iter().enumerate() {
                // El titulo y el numero son de cada cancion.
                if n > 1 && matches!(i, 0 | 4) {
                    continue;
                }
                ui.horizontal(|ui| {
                    if n > 1 {
                        kit::marca(ui, &mut e.escribe[i], "");
                    }
                    ui.add_sized([130.0, 26.0], egui::Label::new(RichText::new(tr(c)).color(kit::tenue())));
                    if ui.add(egui::TextEdit::singleline(&mut e.valores[i]).desired_width(f32::INFINITY)).changed() {
                        e.escribe[i] = true;
                    }
                });
            }
            if let Some(m) = &e.error {
                ui.colored_label(kit::peligro(), m);
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                guardar = kit::primario(ui, if e.guardando { tr("Guardando…") } else { tr("Guardar") }, !e.guardando && e.escribe.contains(&true));
                cerrar = kit::secundario(ui, tr("Cancelar"), !e.guardando);
            });
        });
        if (cerrar || r.should_close()) && !e.guardando {
            self.editor = None;
        } else if guardar {
            (e.guardando, e.error) = (true, None);
            let valores: Vec<(usize, String)> = (0..CAMPOS.len()).filter(|i| e.escribe[*i]).map(|i| (i, e.valores[i].clone())).collect();
            let rutas: Vec<String> = e.canciones.iter().map(|c| c.ruta.clone()).collect();
            // La que suena esta en uso: se suelta mientras se escribe.
            if self.motor.estado().actual().is_some_and(|c| rutas.contains(&c.ruta)) {
                self.motor.mandar(Pedido::Pausar);
            }
            self.aparte(move || {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
                }
                let mut error = None;
                let l = rutas
                    .into_iter()
                    .filter_map(|r| match escribir_datos(Path::new(&r), &valores) {
                        Ok(()) => Some(biblioteca::leer(Path::new(&r))),
                        Err(e) => {
                            error = Some(e);
                            None
                        }
                    })
                    .collect();
                Noticia::Editadas(l, error)
            });
        }
    }

    /// Los datos nuevos se ponen en todas partes donde esta la cancion.
    pub(super) fn editadas(&mut self, l: Vec<Cancion>, error: Option<String>) {
        if let Some(e) = &mut self.editor {
            (e.guardando, e.error) = (false, error.clone());
        }
        if error.is_none() {
            self.editor = None;
        }
        let nuevas: HashMap<String, Cancion> = l.into_iter().map(|c| (c.ruta.clone(), c)).collect();
        let cambia = |v: &mut Vec<Cancion>| {
            for c in v.iter_mut() {
                if let Some(n) = nuevas.get(&c.ruta) {
                    *c = Cancion { cambio: c.cambio, portada: c.portada.clone(), ..n.clone() };
                }
            }
        };
        cambia(&mut self.g.favoritas);
        self.g.listas.iter_mut().for_each(|l| cambia(&mut l.canciones));
        let mut v = std::mem::take(&mut self.bib.canciones);
        cambia(&mut v);
        self.ordenar(v);
    }

    // -----------------------------------------------------------------------------------------
    // Listas
    // -----------------------------------------------------------------------------------------

    pub(super) fn importar_m3u(&mut self, p: &Path) {
        let Ok(b) = std::fs::read(p) else { return };
        // Las .m3u viejas vienen en la letra de Windows, no en UTF-8.
        let t = String::from_utf8(b).unwrap_or_else(|e| e.into_bytes().iter().map(|c| *c as char).collect());
        let conocidas: HashMap<String, Cancion> = self.bib.canciones.iter().map(|c| (c.ruta.to_lowercase(), c.clone())).collect();
        let l: Vec<Cancion> = leer_m3u(&t, p.parent().unwrap_or(p))
            .into_iter()
            .take(5000)
            .filter_map(|r| {
                if r.starts_with("http") {
                    return Some(Cancion { titulo: r.clone(), ruta: r, origen: Origen::Radio, ..Default::default() });
                }
                conocidas.get(&r.to_lowercase()).cloned().or_else(|| Path::new(&r).is_file().then(|| biblioteca::leer(Path::new(&r))))
            })
            .collect();
        let nombre = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        self.g.listas.push(Lista { nombre, canciones: l });
        self.cambios = true;
        self.ir(Vista::Lista(self.g.listas.len() - 1));
    }

    pub(super) fn exportar_m3u(&mut self, i: usize) {
        let Some(l) = self.g.listas.get(i) else { return };
        let Some(d) = crate::ajustes::elegir_carpeta().map(PathBuf::from) else { return };
        let base = nombre_de_archivo(&l.nombre);
        let r = (1..).map(|n| d.join(if n == 1 { format!("{base}.m3u8") } else { format!("{base} ({n}).m3u8") })).find(|p| !p.exists()).unwrap_or_default();
        self.nota = Some((if crate::config::escribir_entero(&r, escribir_m3u(&l.canciones).as_bytes()).is_ok() { fmt("Guardada en {}", &[&r.display()]) } else { tr("No se pudo guardar la lista").into() }, std::time::Instant::now()));
    }

    // -----------------------------------------------------------------------------------------
    // Podcasts
    // -----------------------------------------------------------------------------------------

    pub(super) fn buscar_podcasts(&mut self, q: String) {
        self.hallados = Some((q.clone(), None));
        self.aparte(move || Noticia::Podcasts(internet::podcasts(&q)));
    }

    pub(super) fn podcasts(&mut self, ui: &mut egui::Ui) {
        kit::titulo(ui, tr("Podcasts"), tr("La búsqueda usa el directorio público de Apple. Los programas se escuchan directo de quien los publica."));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let x = kit::buscar(ui, &mut self.buscar, tr("Nombre o tema"), ui.available_width() - 100.0);
            let enter = x.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (kit::secundario(ui, tr("Buscar"), !self.buscar.trim().is_empty()) || enter) && !self.buscar.trim().is_empty() {
                self.buscar_podcasts(self.buscar.trim().to_string());
            }
        });
        ui.add_space(6.0);
        let hallados = self.hallados.clone().filter(|_| !self.buscar.trim().is_empty());
        let l = match hallados {
            None if self.g.podcasts.is_empty() => return kit::vacio(ui, "microfono", tr("Aún no sigues ningún podcast"), tr("Busca uno por su nombre y tócalo para ver sus episodios.")),
            None => self.g.podcasts.clone(),
            Some((_, None)) => {
                kit::vacio(ui, "nube", tr("Buscando…"), "");
                return kit::avance(ui, None, kit::acento());
            }
            Some((_, Some(Err(m)))) => return kit::vacio(ui, "wifi_off", &m, ""),
            Some((_, Some(Ok(l)))) if l.is_empty() => return kit::vacio(ui, "nube", tr("No se encontró nada"), ""),
            Some((_, Some(Ok(l)))) => l,
        };
        let mut abrir = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, FILA, l.len(), |ui, r| {
            for p in &l[r] {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FILA), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, kit::rc(), kit::texto().gamma_multiply(0.045));
                }
                self.pintar_portada(ui, &p.imagen, Rect::from_center_size(egui::pos2(r.left() + 30.0, r.center().y), Vec2::splat(42.0)), kit::rchico(8).nw, "microfono");
                let pt = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                pt.text(egui::pos2(r.left() + 64.0, r.center().y - 9.0), Align2::LEFT_CENTER, &p.nombre, FontId::proportional(14.0), kit::texto());
                pt.text(egui::pos2(r.left() + 64.0, r.center().y + 10.0), Align2::LEFT_CENTER, &p.autor, FontId::proportional(12.0), kit::tenue());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &p.nombre));
                if resp.clicked() {
                    abrir = Some(p.clone());
                }
            }
        });
        if let Some(p) = abrir {
            let feed = p.feed.clone();
            self.programa = Some((p.clone(), None));
            self.ir(Vista::Podcast);
            self.aparte(move || Noticia::Episodios(feed.clone(), internet::episodios(&feed, &p)));
        }
    }

    pub(super) fn podcast(&mut self, ui: &mut egui::Ui, e: &Estado) {
        let Some((p, l)) = self.programa.clone() else { return };
        let lista = l.as_ref().and_then(|l| l.as_ref().ok()).cloned().unwrap_or_default();
        ui.horizontal(|ui| {
            if kit::boton_icono(ui, "chevron_izq", tr("Volver"), false).clicked() {
                self.vista = self.atras.pop().unwrap_or(Vista::Podcasts);
            }
            let (r, _) = ui.allocate_exact_size(Vec2::splat(92.0), Sense::hover());
            self.pintar_portada(ui, &p.imagen, r, kit::rt().nw, "microfono");
            ui.add_space(8.0);
            ui.vertical(|ui| {
                kit::titulo(ui, &p.nombre, &p.autor);
                let sigue = self.g.podcasts.iter().any(|x| x.feed == p.feed);
                if sigue && kit::secundario(ui, tr("Dejar de seguir"), true) {
                    self.g.podcasts.retain(|x| x.feed != p.feed);
                    self.cambios = true;
                } else if !sigue && kit::primario(ui, tr("Seguir"), true) {
                    self.g.podcasts.push(p.clone());
                    self.cambios = true;
                }
            });
        });
        ui.add_space(6.0);
        match l {
            None => {
                kit::vacio(ui, "nube", tr("Buscando episodios…"), "");
                kit::avance(ui, None, kit::acento());
            }
            Some(Err(m)) => kit::vacio(ui, "wifi_off", &m, ""),
            Some(Ok(l)) if l.is_empty() => kit::vacio(ui, "microfono", tr("Este podcast no tiene episodios"), ""),
            Some(Ok(_)) => self.canciones(ui, &lista, e, false),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Sonido
    // -----------------------------------------------------------------------------------------

    pub(super) fn aplicar_sonido(&self) {
        crate::ecualizador::poner(self.g.ecualizar, &self.g.bandas);
        self.motor.mandar(Pedido::Parejo(self.g.parejo));
    }

    pub(super) fn opciones_sonido(&mut self, ui: &mut egui::Ui) {
        use crate::ecualizador::{AJUSTES, BANDAS};
        let mut cambio = false;
        kit::caja(ui, |ui| {
            kit::opcion(ui, tr("Volumen parejo"), tr("Mide cada canción y baja las que suenan más fuerte que el resto. Se mide en tu equipo, la primera vez que suena cada una."), |ui| {
                cambio |= kit::interruptor(ui, &mut self.g.parejo);
            });
            kit::opcion(ui, tr("Ecualizador"), "", |ui| {
                cambio |= kit::interruptor(ui, &mut self.g.ecualizar);
            });
            if self.g.ecualizar {
                let cual = AJUSTES.iter().find(|a| a.1 == self.g.bandas).map_or(tr("A mi gusto"), |a| tr(a.0));
                egui::ComboBox::from_id_salt("ajuste_ecu").selected_text(cual).width(180.0).show_ui(ui, |ui| {
                    for (n, b) in AJUSTES {
                        if ui.selectable_label(self.g.bandas == b, tr(n)).clicked() {
                            self.g.bandas = b;
                            cambio = true;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let an = ((ui.available_width() - 40.0) / 10.0).clamp(30.0, 56.0);
                    for (b, hz) in self.g.bandas.iter_mut().zip(BANDAS) {
                        ui.allocate_ui(Vec2::new(an, 170.0), |ui| {
                            ui.vertical_centered(|ui| {
                                ui.spacing_mut().slider_width = 110.0;
                                ui.label(RichText::new(format!("{b:+.0}")).size(11.0).color(kit::tenue()));
                                cambio |= ui.add(egui::Slider::new(b, -12.0..=12.0).vertical().show_value(false).step_by(1.0)).changed();
                                ui.label(RichText::new(if hz >= 1000.0 { format!("{:.0}k", hz / 1000.0) } else { format!("{hz:.0}") }).size(11.0).color(kit::tenue()));
                            });
                        });
                    }
                });
            }
        });
        kit::caja(ui, |ui| {
            kit::opcion(ui, tr("Apagado automático"), tr("Baja el volumen de a poco y pausa. Sirve para quedarse dormido con música."), |ui| {
                let antes = self.dormir;
                kit::segmentos_de(ui, &mut self.dormir, &[(0, tr("No")), (15, "15 min"), (30, "30 min"), (60, "1 h"), (-1, tr("Al terminar esta"))], 420.0);
                if antes != self.dormir {
                    self.motor.mandar(Pedido::Dormir(match self.dormir {
                        0 => motor::Dormir::No,
                        -1 => motor::Dormir::AlTerminar,
                        m => motor::Dormir::En(std::time::Instant::now() + Duration::from_secs(m as u64 * 60)),
                    }));
                }
            });
        });
        if cambio {
            self.cambios = true;
            self.aplicar_sonido();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Reproductor chico
    // -----------------------------------------------------------------------------------------

    /// Pasa a una ventanita siempre encima, o vuelve a la normal.
    pub(super) fn alternar_mini(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand as C;
        let grande = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
        match self.mini.take() {
            None => {
                self.mini = Some(grande.unwrap_or(Vec2::new(1120.0, 720.0)));
                ctx.send_viewport_cmd(C::Maximized(false));
                ctx.send_viewport_cmd(C::MinInnerSize(Vec2::new(320.0, 96.0)));
                ctx.send_viewport_cmd(C::InnerSize(Vec2::new(380.0, 104.0)));
                ctx.send_viewport_cmd(C::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            }
            Some(t) => {
                ctx.send_viewport_cmd(C::WindowLevel(egui::WindowLevel::Normal));
                ctx.send_viewport_cmd(C::InnerSize(t));
                ctx.send_viewport_cmd(C::MinInnerSize(Vec2::new(760.0, 480.0)));
            }
        }
    }

    pub(super) fn pintar_mini(&mut self, ui: &mut egui::Ui, e: &Estado) {
        self.cuadro += 1;
        kit::lienzo(ui);
        let r = ui.max_rect().shrink(10.0);
        let c = e.actual().cloned();
        let lado = r.height().min(84.0);
        let rp = Rect::from_min_size(egui::pos2(r.left(), r.center().y - lado / 2.0), Vec2::splat(lado));
        let clave = c.as_ref().map(|c| c.clave_portada().to_string()).unwrap_or_default();
        self.pintar_portada(ui, &clave, rp, kit::rc().nw, "musica");
        let x = rp.right() + 12.0;
        let p = ui.painter().with_clip_rect(Rect::from_min_max(egui::pos2(x, r.top()), egui::pos2(r.right() - 34.0, r.bottom())));
        if let Some(c) = &c {
            p.text(egui::pos2(x, r.top() + 10.0), Align2::LEFT_CENTER, &c.titulo, FontId::proportional(14.0), kit::texto());
            p.text(egui::pos2(x, r.top() + 28.0), Align2::LEFT_CENTER, &c.artista, FontId::proportional(12.0), kit::tenue());
        } else {
            p.text(egui::pos2(x, r.top() + 10.0), Align2::LEFT_CENTER, tr("No suena nada"), FontId::proportional(14.0), kit::tenue());
        }
        let y = r.bottom() - 20.0;
        let mut boton = |dx: f32, lado: f32, f: &mut dyn FnMut(&mut egui::Ui)| {
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(egui::pos2(x + dx, y), Vec2::splat(lado))).id_salt(("mini", dx as i32)));
            f(&mut u);
        };
        boton(16.0, 30.0, &mut |ui| {
            if kit::boton_icono(ui, "anterior", tr("Anterior"), false).clicked() {
                self.motor.mandar(Pedido::Anterior);
            }
        });
        boton(56.0, 36.0, &mut |ui| {
            if kit::boton_redondo(ui, if e.suena { "pausa" } else { "play" }, if e.suena { tr("Pausar") } else { tr("Reproducir") }, 36.0).clicked() {
                self.motor.mandar(Pedido::Alternar);
            }
        });
        boton(96.0, 30.0, &mut |ui| {
            if kit::boton_icono(ui, "siguiente", tr("Siguiente"), false).clicked() {
                self.motor.mandar(Pedido::Siguiente);
            }
        });
        let z = Rect::from_min_max(egui::pos2(x + 122.0, y - 10.0), egui::pos2(r.right(), y + 10.0));
        if z.width() > 40.0 && e.dura > 0.0 {
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(z).id_salt("mini_tiempo"));
            if let Some((v, true)) = kit::linea(&mut u, (e.pos / e.dura) as f32, z.width(), |v| kit::duracion(e.dura * v as f64)) {
                self.motor.mandar(Pedido::Buscar(e.dura * v as f64));
            }
        }
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(egui::pos2(r.right() - 14.0, r.top() + 12.0), Vec2::splat(28.0))).id_salt("mini_volver"));
        if kit::boton_simbolo(&mut u, "\u{EE47}", tr("Volver al tamaño normal"), false).clicked() {
            let ctx = ui.ctx().clone();
            self.alternar_mini(&ctx);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn listas_de_ida_y_vuelta() {
        let c = |r: &str, t: &str, a: &str| Cancion { ruta: r.into(), titulo: t.into(), artista: a.into(), dura: 61.6, ..Default::default() };
        let l = [c("C:\\Música\\ñandú.mp3", "Ñandú", "Trío"), c("https://radio.example/a", "Radio", "")];
        let t = escribir_m3u(&l);
        assert!(t.contains("#EXTINF:62,Trío - Ñandú\r\nC:\\Música\\ñandú.mp3\r\n"));
        assert_eq!(leer_m3u(&t, Path::new("D:\\x")), ["C:\\Música\\ñandú.mp3", "https://radio.example/a"]);
        assert_eq!(leer_m3u("\u{FEFF}#EXTM3U\n\nsub/a.mp3\n..\\b.mp3\nfile:///C:/c.mp3", Path::new("D:\\x")), ["D:\\x\\sub\\a.mp3", "D:\\x\\..\\b.mp3", "C:\\c.mp3"]);
        assert_eq!(nombre_de_archivo("AC/DC: lo mejor?"), "AC-DC- lo mejor-");
    }

    #[test]
    fn edita_los_datos_de_verdad() {
        let Some(m) = crate::medios::muestra("mp3") else { return eprintln!("saltada: no hay mp3") };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        crate::i18n::fijar("es");
        let p = std::env::temp_dir().join(format!("vantel-datos-{}.mp3", std::process::id()));
        std::fs::copy(m, &p).unwrap();
        escribir_datos(&p, &[(0, "Canción nueva".into()), (1, "Las Olas".into()), (2, "Marea".into()), (4, "7".into())]).unwrap();
        let c = biblioteca::leer(&p);
        assert_eq!((c.titulo.as_str(), c.artista.as_str(), c.album.as_str(), c.pista), ("Canción nueva", "Las Olas", "Marea", 7));
        assert!(c.dura > 0.5, "se daño el sonido");
        assert!(escribir_datos(&p, &[(4, "siete".into())]).unwrap_err().contains("números"));
        let _ = std::fs::remove_file(p);
        let e = Editor::nuevo(vec![Cancion { artista: "A".into(), album: "X".into(), ..Default::default() }, Cancion { artista: "B".into(), album: "X".into(), ..Default::default() }]);
        assert_eq!((e.valores[1].as_str(), e.valores[2].as_str()), ("", "X"));
    }
}

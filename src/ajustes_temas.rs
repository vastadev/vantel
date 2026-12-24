//! Ajustes > Apariencia: galeria de temas, editor de temas propios y lo que se ajusta por encima de
//! cualquier tema. Es parte de `ajustes`.

use super::*;
use crate::i18n::tr;
use crate::kit;
use crate::tema::Tema;
use crate::temas_propios::{self as propios, Propio};

/// Como se agrupan los temas incluidos. Los que tienen version clara y oscura salen una sola vez.
const FAMILIAS: [(&str, &[&str]); 3] = [
    ("Vantel", &["premium_oscuro", "vantel", "notched", "mapple_oscuro"]),
    ("Colección", &["midnight", "graphite", "nord_oscuro", "dracula_oscuro", "catppuccin_oscuro", "solarized_oscuro", "fluent_oscuro", "contraste_oscuro"]),
    ("Con carácter", &[]),
];

/// Una sola lista ordenada de (grupo, temas), con los que no estan en ninguna familia al final.
fn grupos() -> Vec<(&'static str, Vec<&'static Tema>)> {
    let todos = propios::incluidos();
    let nombrados: Vec<&str> = FAMILIAS.iter().flat_map(|f| f.1.iter().copied()).collect();
    FAMILIAS
        .iter()
        .map(|(n, ids)| {
            let v = if ids.is_empty() {
                todos.iter().filter(|t| !nombrados.contains(&t.id) && t.par.is_none_or(|p| !nombrados.contains(&p))).collect()
            } else {
                ids.iter().filter_map(|i| todos.iter().find(|t| t.id == *i)).collect()
            };
            (*n, v)
        })
        .collect()
}

/// El escritorio en chico con los colores del tema: barra, una ventana con su menu, y el dock.
fn miniatura(p: &egui::Painter, r: egui::Rect, tm: &Tema) {
    let c = |x| c32(crate::tema::lleno(x));
    let rad = |x: f32| CornerRadius::same((x * tm.radio).round().clamp(0.0, 14.0) as u8);
    let (a, b) = (c(tm.muestra.0), c(tm.muestra.1));
    let mut m = egui::Mesh::default();
    for (x, col) in [(r.left_top(), a), (r.right_top(), a), (r.right_bottom(), b), (r.left_bottom(), b)] {
        m.colored_vertex(x, col);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
    let (tinta, acento) = (c(tm.texto), c(tm.acento));
    let caja = |r: egui::Rect, k: CornerRadius, col: Color32| {
        if tm.sombra_dura {
            p.rect_filled(r.translate(egui::vec2(2.0, 2.0)), k, tinta);
        }
        p.rect_filled(r, k, col);
        let linea = match tm.panel_borde {
            crate::tema::Borde::Color(x) => c32(x),
            crate::tema::Borde::Ninguno => return,
            _ => acento,
        };
        p.rect_stroke(r, k, Stroke::new(tm.grosor.min(1.5), linea), egui::StrokeKind::Inside);
    };
    // Barra
    let barra = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 12.0));
    p.rect_filled(barra, CornerRadius::ZERO, c(tm.barra));
    p.circle_filled(barra.left_center() + egui::vec2(9.0, 0.0), 2.5, acento);
    p.rect_filled(egui::Rect::from_center_size(barra.center(), egui::vec2(20.0, 3.0)), CornerRadius::same(1), tinta);
    for k in 0..3 {
        p.circle_filled(barra.right_center() - egui::vec2(9.0 + 8.0 * k as f32, 0.0), 1.8, tinta.gamma_multiply(0.7));
    }
    // Ventana
    let v = egui::Rect::from_min_max(egui::pos2(r.left() + r.width() * 0.12, r.top() + 21.0), egui::pos2(r.right() - r.width() * 0.12, r.bottom() - 21.0));
    caja(v, rad(6.0), c(tm.panel_abajo));
    let lateral = v.left() + v.width() * 0.28;
    for k in 0..3 {
        let f = egui::Rect::from_min_size(egui::pos2(v.left() + 6.0, v.top() + 8.0 + k as f32 * 11.0), egui::vec2(lateral - v.left() - 10.0, 7.0));
        if k == 0 {
            p.rect_filled(f, CornerRadius::same(2), mezcla(c(tm.panel_abajo), acento, 0.35));
        }
        p.rect_filled(f.shrink2(egui::vec2(3.0, 2.0)), CornerRadius::same(1), tinta.gamma_multiply(if k == 0 { 0.9 } else { 0.4 }));
    }
    let t = egui::Rect::from_min_max(egui::pos2(lateral, v.top() + 6.0), v.max - egui::vec2(6.0, 6.0));
    p.rect_filled(t, rad(4.0), tm.tarjeta.map_or(c(tm.panel_arriba), c));
    for (k, w) in [(0, 0.55), (1, 0.75), (2, 0.4)] {
        p.rect_filled(egui::Rect::from_min_size(t.min + egui::vec2(7.0, 7.0 + k as f32 * 8.0), egui::vec2((t.width() - 14.0) * w, 3.0)), CornerRadius::same(1), tinta.gamma_multiply(if k == 0 { 0.95 } else { tm.tenue }));
    }
    p.rect_filled(egui::Rect::from_min_size(t.right_bottom() - egui::vec2(32.0, 14.0), egui::vec2(26.0, 9.0)), rad(3.0), acento);
    // Dock
    let d = egui::Rect::from_center_size(egui::pos2(r.center().x, r.bottom() - 10.0), egui::vec2(66.0, 13.0));
    caja(d, rad(5.0), c(tm.barra));
    let datos = tm.estados.map_or([tinta; 3], |e| [c(e[4]), c(e[1]), c(e[5])]);
    for (k, col) in [acento, datos[0], datos[1], datos[2]].into_iter().enumerate() {
        p.rect_filled(egui::Rect::from_center_size(egui::pos2(d.left() + 12.0 + k as f32 * 14.0, d.center().y), egui::vec2(7.0, 7.0)), CornerRadius::same(2), col);
    }
}

const ALTO_MINI: f32 = 112.0;

/// Tarjeta de un tema: se elige con el mouse o con el teclado.
fn carta(ui: &mut egui::Ui, tm: &Tema, nombre: &str, elegido: bool, ancho: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ancho, ALTO_MINI + 32.0), egui::Sense::click());
    if ui.is_rect_visible(r) {
        let k = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), crate::diseno::movimiento::dur(crate::diseno::movimiento::RAPIDO));
        let p = ui.painter();
        p.rect_filled(r, crate::kit::rt(), mezcla(tarjeta(), texto(), 0.05 * k));
        let m = egui::Rect::from_min_size(r.min + egui::vec2(6.0, 6.0), egui::vec2(ancho - 12.0, ALTO_MINI - 6.0));
        miniatura(&p.with_clip_rect(m), m, tm);
        // Las esquinas de la miniatura, tapadas con el color de la tarjeta.
        p.rect_stroke(m, crate::kit::rc(), Stroke::new(3.0, mezcla(tarjeta(), texto(), 0.05 * k)), egui::StrokeKind::Outside);
        let linea = if elegido { Stroke::new(2.0, verde()) } else { Stroke::new(1.0, borde()) };
        p.rect_stroke(r, crate::kit::rt(), linea, egui::StrokeKind::Inside);
        if resp.has_focus() {
            p.rect_stroke(r.expand(2.0), crate::kit::rt(), Stroke::new(2.0, verde()), egui::StrokeKind::Outside);
        }
        let g = p.layout(nombre.to_string(), egui::FontId::proportional(13.5), texto(), f32::INFINITY);
        let y = r.bottom() - 16.0;
        p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(r.left() + 12.0, y - 12.0), egui::pos2(r.right() - 34.0, y + 12.0))).galley(egui::pos2(r.left() + 12.0, y - g.size().y / 2.0), g, texto());
        if elegido {
            let c = egui::pos2(r.right() - 20.0, y);
            p.circle_filled(c, 8.0, verde());
            p.line(vec![c + egui::vec2(-3.4, 0.2), c + egui::vec2(-0.9, 2.7), c + egui::vec2(3.6, -2.5)], Stroke::new(1.7, c32(crate::tema::sobre_acento())));
        }
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, elegido, nombre));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Reparte tarjetas en filas que llenan el ancho.
fn rejilla<T>(ui: &mut egui::Ui, v: &[T], mut cada: impl FnMut(&mut egui::Ui, &T, f32)) {
    let sep = 10.0;
    let n = ((ui.available_width() + sep) / (176.0 + sep)).floor().max(1.0);
    let w = ((ui.available_width() - sep * (n - 1.0)) / n).floor();
    for f in v.chunks(n as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = sep;
            for x in f {
                cada(ui, x, w);
            }
        });
        ui.add_space(2.0);
    }
}

/// Los temas de `ids` como tarjetas (las usa tambien el asistente de la primera vez). `cual` dice que
/// version mostrar y si es la elegida.
pub(crate) fn rejilla_temas(ui: &mut egui::Ui, ids: &[&str], cual: impl Fn(&str) -> Option<(Tema, bool)>, mut elegir: impl FnMut(Tema)) {
    rejilla(ui, ids, |ui, id, w| {
        let Some((t, sel)) = cual(id) else { return };
        if carta(ui, &t, tr(t.nombre), sel, w).clicked() && !sel {
            elegir(t);
        }
    });
}

fn dialogo_tema(guardar: Option<&str>) -> Option<std::path::PathBuf> {
    use windows::core::{w, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileDialog = CoCreateInstance(if guardar.is_some() { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: crate::i18n::w("Tema de Vantel"), pszSpec: w!("*.vanteltema") }]);
        let _ = d.SetDefaultExtension(w!("vanteltema"));
        if let Some(n) = guardar {
            let limpio: String = n.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
            let _ = d.SetFileName(&HSTRING::from(limpio));
        }
        d.Show(None).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(Into::into)
    }
}

fn color(ui: &mut egui::Ui, titulo: &str, ayuda: &str, v: &mut String) -> bool {
    fila(ui, titulo, ayuda, |ui| {
        let mut rgb = a_rgb(v);
        let c = ui.color_edit_button_srgb(&mut rgb).changed();
        if c {
            *v = a_hex(rgb);
        }
        ui.label(RichText::new(v.as_str()).monospace().small().color(tenue()));
        c
    })
}

/// Los colores listos y uno a eleccion. `a` guarda #RRGGBB (u otra palabra si no hay uno elegido).
fn muestras(ui: &mut egui::Ui, a: &mut String) -> bool {
    const LISTOS: [(&str, &str); 7] = [("#2FBF71", "Menta"), ("#2F7DE1", "Azul"), ("#7A5AF0", "Violeta"), ("#D6457A", "Rosa"), ("#E0603A", "Coral"), ("#C98A14", "Ámbar"), ("#1E9AA8", "Turquesa")];
    let mut c = false;
    for (h, n) in LISTOS {
        let [r, g, b] = a_rgb(h);
        let sel = a.eq_ignore_ascii_case(h);
        let (q, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
        let col = Color32::from_rgb(r, g, b);
        ui.painter().circle_filled(q.center(), if resp.hovered() { 11.0 } else { 10.0 }, col);
        if sel || resp.has_focus() {
            ui.painter().circle_stroke(q.center(), 13.5, Stroke::new(2.0, if sel { texto() } else { verde() }));
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, sel, tr(n)));
        if resp.on_hover_text(tr(n)).clicked() && !sel {
            *a = h.to_string();
            c = true;
        }
    }
    let mut rgb = if crate::aspecto::leer_hex(a).is_some() { a_rgb(a) } else { [verde().r(), verde().g(), verde().b()] };
    if ui.color_edit_button_srgb(&mut rgb).on_hover_text(tr("Otro color")).changed() {
        *a = a_hex(rgb);
        c = true;
    }
    c
}

impl Ajustes {
    fn usar_tema(&mut self, id: &str) {
        self.cfg.barra.usar_estilo(id);
        self.editor = None;
        self.t_msg = None;
    }

    pub(super) fn temas(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, tr("Tema"), tr("Vale para todo Vantel: la barra, el dock, el notch y cada app, también las que ya están abiertas."));
        let actual = crate::tema::por_id(&self.cfg.barra.estilo);
        // Claro, oscuro o el de Windows.
        c |= fila(ui, tr("Modo"), if actual.par.is_some() { tr("Automático sigue el modo claro u oscuro de Windows.") } else { tr("Este tema tiene una sola versión. Los que tienen clara y oscura pueden seguir a Windows.") }, |ui| {
            let Some(par) = actual.par else { return false };
            let mut v = if self.cfg.barra.seguir_windows { 2 } else { !actual.claro as u8 };
            let antes = v;
            kit::segmentos(ui, &mut v, &[(0, tr("Claro")), (1, tr("Oscuro")), (2, tr("Automático"))]);
            if v == antes {
                return false;
            }
            self.cfg.barra.seguir_windows = v == 2;
            if v < 2 {
                self.cfg.barra.usar_estilo(if (v == 0) == actual.claro { actual.id } else { par });
            }
            true
        });
        if actual.refinado {
            c |= self.acento(ui);
        }
        c |= self.controles(ui);
        ui.add_space(8.0);
        // Los de la persona, primero.
        let mios = propios::lista();
        ui.horizontal(|ui| {
            kit::rotulo(ui, tr("Tus temas"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if kit::secundario(ui, tr("Importar…"), true) {
                    if let Some(r) = dialogo_tema(None) {
                        match propios::leer(&r).and_then(|p| propios::guardar(&p, None)) {
                            Some(id) => {
                                self.usar_tema(&id);
                                c = true;
                            }
                            None => self.t_msg = Some(tr("Ese archivo no es un tema de Vantel.").into()),
                        }
                    }
                }
                if kit::secundario(ui, tr("Crear desde el actual"), true) {
                    let p = Propio::desde(&actual, tr("Mi tema").into());
                    if let Some(id) = propios::guardar(&p, None) {
                        self.usar_tema(&id);
                        self.editor = Some((id, p));
                        c = true;
                    }
                }
            });
        });
        if let Some(m) = &self.t_msg {
            ui.label(RichText::new(m).small().color(kit::peligro()));
        }
        if mios.is_empty() {
            kit::chico(ui, tr("Todavía no tienes ninguno. Crea uno a partir del que estás usando o importa un archivo .vanteltema."));
        }
        let mut elegido = None;
        rejilla(ui, &mios, |ui, (id, p), w| {
            let Some(t) = propios::buscar(id) else { return };
            if carta(ui, &t, &p.nombre, self.cfg.barra.estilo == *id, w).clicked() {
                elegido = Some(id.clone());
            }
        });
        if let Some((id, p)) = mios.iter().find(|x| x.0 == self.cfg.barra.estilo) {
            c |= self.editar_tema(ui, id, p);
        }
        for (grupo, temas) in grupos() {
            ui.add_space(8.0);
            kit::rotulo(ui, tr(grupo));
            rejilla(ui, &temas, |ui, t, w| {
                let sel = actual.id == t.id || actual.par == Some(t.id);
                // La que se esta usando se muestra en su version de ahora.
                let muestra = if sel { actual } else { crate::tema::con_color(**t) };
                if carta(ui, &muestra, tr(muestra.nombre), sel, w).on_hover_text(tr(t.desc)).clicked() && !sel {
                    elegido = Some(t.id.to_string());
                }
            });
        }
        if let Some(id) = elegido {
            self.usar_tema(&id);
            c = true;
        }
        ui.add_space(8.0);
        let b = &mut self.cfg.barra;
        c |= fila_abajo(ui, tr("Forma de la barra"), tr("Vale para cualquier tema. \"Según el tema\" usa la forma con que viene cada uno."), |ui| {
            let mut ch = false;
            for (k, n) in [("tema", tr("Según el tema")), ("barra", tr("Barra completa")), ("islas", tr("Una cápsula por zona")), ("pastillas", tr("Una pastilla por widget"))] {
                ch |= ui.selectable_value(&mut b.forma, k.to_string(), n).changed();
            }
            ch
        });
        c
    }

    /// Color de acento, para cualquier tema moderno.
    fn acento(&mut self, ui: &mut egui::Ui) -> bool {
        let a = &mut self.cfg.aspecto.acento;
        fila_abajo(ui, tr("Color de acento"), tr("Marca la acción principal y lo activo. Se ajusta solo para que siempre se lea sobre tu tema."), |ui| {
            let mut c = false;
            if ui.selectable_label(a.is_empty(), tr("El del tema")).clicked() && !a.is_empty() {
                a.clear();
                c = true;
            }
            c | muestras(ui, a)
        })
    }

    /// De que color van las barras deslizables y lo encendido en la barra, el notch y los widgets.
    fn controles(&mut self, ui: &mut egui::Ui) -> bool {
        let a = &mut self.cfg.aspecto.controles;
        fila_abajo(ui, tr("Color de los controles"), tr("Volumen, brillo, música, discos y botones encendidos en la barra, el notch y los widgets."), |ui| {
            let mut c = false;
            let propio = crate::aspecto::leer_hex(a).is_some();
            for (k, n) in [("tema", tr("El del tema")), ("tinta", tr("Blanco o negro"))] {
                let sel = a == k || (k == "tema" && !propio && a != "tinta");
                if ui.selectable_label(sel, n).clicked() && !sel {
                    *a = k.into();
                    c = true;
                }
            }
            c | muestras(ui, a)
        })
    }

    /// Los colores del tema propio en uso. Cada cambio se ve al tiro en todo Vantel.
    fn editar_tema(&mut self, ui: &mut egui::Ui, id: &str, guardado: &Propio) -> bool {
        ui.add_space(4.0);
        if self.editor.as_ref().is_none_or(|e| e.0 != id) {
            let (mut editar, mut exportar, mut borrar) = (false, false, false);
            ui.horizontal(|ui| {
                editar = kit::secundario(ui, tr("Editar"), true);
                exportar = kit::secundario(ui, tr("Exportar…"), true);
                borrar = kit::secundario(ui, tr("Borrar tema"), true);
            });
            if editar {
                self.editor = Some((id.to_string(), guardado.clone()));
            }
            if exportar {
                if let Some(r) = dialogo_tema(Some(&guardado.nombre)) {
                    self.t_msg = propios::escribir(&r, guardado).err().map(|e| crate::i18n::fmt("No se pudo guardar el archivo: {}", &[&e]));
                }
            }
            if borrar {
                // El dibujo vuelve al tema de Vantel del mismo modo.
                let claro = crate::tema::por_id(id).claro;
                propios::borrar(id);
                self.usar_tema(if claro { "premium_claro" } else { "premium_oscuro" });
            }
            return borrar;
        }
        let Some((_, mut p)) = self.editor.take() else { return false };
        let mut c = false;
        c |= fila(ui, tr("Nombre"), "", |ui| ui.add(egui::TextEdit::singleline(&mut p.nombre).char_limit(40).desired_width(220.0)).changed());
        c |= color(ui, tr("Fondo"), tr("La base de las ventanas. De él sale también el color de la barra y si el tema es claro u oscuro."), &mut p.fondo);
        c |= color(ui, tr("Superficies"), tr("Tarjetas, menús y paneles."), &mut p.superficie);
        c |= color(ui, tr("Texto"), tr("Si no se lee sobre tus fondos, Vantel lo corrige lo justo."), &mut p.texto);
        c |= color(ui, tr("Acento"), tr("La acción principal y lo activo."), &mut p.acento);
        c |= color(ui, tr("Segundo acento"), tr("Gráficos y detalles."), &mut p.acento2);
        c |= fila(ui, tr("Esquinas"), "", |ui| ui.add(egui::Slider::new(&mut p.radio, 0.0..=1.6).show_value(false)).changed());
        c |= fila_abajo(ui, tr("Marca de lo elegido"), tr("Cómo se resalta la opción activa en menús y listas."), |ui| {
            let ops: Vec<(&str, &str)> = crate::caracter::ESTILOS.iter().map(|e| (e.0, tr(e.1))).collect();
            let mut v = crate::caracter::ESTILOS.iter().find(|e| e.0 == p.estilo).map_or("marca", |e| e.0);
            let ch = kit::segmentos(ui, &mut v, &ops);
            p.estilo = v.into();
            ch
        });
        let listo = kit::primario(ui, tr("Listo"), true);
        // Con el nombre vacio no se guarda, pero se deja seguir escribiendo.
        let guarda = c && propios::guardar(&p, Some(id)).is_some();
        if !listo {
            self.editor = Some((id.to_string(), p));
        }
        guarda
    }

    /// Lo que se ajusta por encima de cualquier tema.
    pub(super) fn efectos(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::aspecto::{ESCALA_MAX, ESCALA_MIN};
        let mut c = false;
        let a = &mut self.cfg.aspecto;
        subtitulo(ui, tr("VENTANAS Y EFECTOS"));
        c |= fila(ui, tr("Tamaño de la interfaz"), tr("El texto y los controles de las ventanas de Vantel. Se suma a la escala de Windows."), |ui| {
            let mut v = (a.escala.clamp(ESCALA_MIN, ESCALA_MAX) * 100.0).round() as u32;
            let antes = v;
            kit::segmentos(ui, &mut v, &[(90, "90 %"), (100, "100 %"), (110, "110 %"), (120, "120 %"), (130, "130 %")]);
            a.escala = v as f32 / 100.0;
            v != antes
        });
        c |= fila(ui, tr("Espaciado"), tr("Compacta muestra más en menos espacio; cómoda es más fácil de tocar."), |ui| textos(ui, &mut a.densidad, &[("compacta", tr("Compacta")), ("normal", tr("Normal")), ("comoda", tr("Cómoda"))]));
        c |= fila(ui, tr("Transparencia del tema"), tr("100 % es la del tema; 0 % deja todo sólido. Necesita los efectos de transparencia de Windows."), |ui| {
            let mut p = (a.transparencia.clamp(0.0, 1.0) * 100.0).round() as u32;
            let r = deslizador(ui, &mut p, 0..=100, " %");
            if r {
                a.transparencia = p as f32 / 100.0;
            }
            r
        });
        c |= fila(ui, tr("Intensidad de los efectos"), tr("Sobrio quita los halos y acorta las sombras. Mínimo quita también el desenfoque: es lo más liviano."), |ui| textos(ui, &mut a.efectos, &[("completo", tr("Completo")), ("sobrio", tr("Sobrio")), ("minimo", tr("Mínimo"))]));
        c |= fila(ui, tr("Reducir el movimiento"), tr("Todo llega a su lugar sin animarse. Si Windows ya lo pide, Vantel lo respeta aunque esté apagado."), |ui| {
            let mut si = a.movimiento == "reducido";
            let r = interruptor(ui, &mut si);
            a.movimiento = if si { "reducido" } else { "sistema" }.into();
            r
        });
        if *a != Default::default() && ui.button(tr("Volver a los valores de fábrica")).clicked() {
            *a = Default::default();
            c = true;
        }
        c
    }
}

/// Segmentos sobre un valor de texto de la configuracion.
fn textos(ui: &mut egui::Ui, v: &mut String, ops: &[(&'static str, &str)]) -> bool {
    let mut i = ops.iter().position(|o| o.0 == v.as_str()).unwrap_or(1);
    let antes = i;
    let vista: Vec<(usize, &str)> = ops.iter().enumerate().map(|(i, o)| (i, o.1)).collect();
    kit::segmentos(ui, &mut i, &vista);
    if i != antes {
        *v = ops[i].0.into();
    }
    i != antes
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Cada tema incluido sale una vez en la galeria (los que tienen dos versiones, como uno).
    #[test]
    fn la_galeria_los_tiene_todos() {
        let v: Vec<&Tema> = grupos().into_iter().flat_map(|g| g.1).collect();
        for t in propios::incluidos() {
            let n = v.iter().filter(|x| x.id == t.id || x.par == Some(t.id)).count();
            assert_eq!(n, 1, "{}", t.id);
        }
    }
}

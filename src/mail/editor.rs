//! El campo de texto con formato: el de siempre de egui, pintado con los tramos de `Rico`, y su barra
//! de botones. Lo usan el redactor, las firmas y las plantillas.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Color32, FontId, Galley, Key, Modifiers, Stroke, Ui, Vec2};

use super::iconos;
use super::rico::{completar_enlace, Estilo, Rico};
use crate::i18n::tr;
use crate::kit;

const COLORES: [[u8; 3]; 8] = [[200, 40, 40], [210, 110, 20], [170, 130, 0], [30, 140, 70], [20, 130, 150], [30, 100, 210], [120, 70, 200], [110, 110, 115]];

#[derive(Default)]
pub struct Editor {
    /// Formato para lo proximo que se escriba, si se eligio sin nada seleccionado.
    activo: Option<Estilo>,
    sel: Range<usize>,
    enlace: Option<String>,
    /// Donde dejar el cursor en el proximo cuadro.
    cursor: Option<usize>,
    /// Palabras mal escritas, y para que texto se buscaron.
    errores: Vec<Range<usize>>,
    revisado: (String, usize),
    /// La que se eligio con clic derecho, con sus reemplazos.
    corrige: Option<(Range<usize>, Vec<String>)>,
}

fn formato(e: &Estilo) -> TextFormat {
    let tam = [14.5, 18.5, 24.0, 12.5][e.tam.min(3) as usize];
    let base = if e.enlace.is_empty() { kit::texto() } else { kit::tinta_acento() };
    // Un color elegido tiene que leerse tambien en un tema oscuro.
    let color = e.color.map_or(base, |[r, g, b]| if crate::tema::t().claro { Color32::from_rgb(r, g, b) } else { kit::mezcla(Color32::from_rgb(r, g, b), Color32::WHITE, 0.3) });
    let mut f = TextFormat { font_id: FontId::proportional(tam), color, italics: e.cursiva, line_height: Some(tam * 1.5), ..Default::default() };
    if e.negrita {
        f.coords = egui::epaint::text::VariationCoords::new([(b"wght", 700.0)]);
    }
    if e.subrayado || !e.enlace.is_empty() {
        f.underline = Stroke::new(1.0, color);
    }
    if e.tachado {
        f.strikethrough = Stroke::new(1.0, color);
    }
    f
}

/// Cada parrafo se acomoda aparte, para poder alinearlos distinto, y despues se juntan.
fn acomodar(ui: &Ui, r: &Rico, ancho: f32, errores: &[Range<usize>]) -> Arc<Galley> {
    // Las palabras mal escritas van con una linea roja debajo.
    let poner = |j: &mut LayoutJob, t: &str, desde: usize, e: &Estilo| {
        let f = formato(e);
        let mut i = 0;
        for x in errores.iter().filter(|x| x.start < desde + t.len() && x.end > desde) {
            let (a, b) = (x.start.saturating_sub(desde).max(i), (x.end - desde).min(t.len()));
            if let (Some(antes), Some(mal)) = (t.get(i..a), t.get(a..b)) {
                if !antes.is_empty() {
                    j.append(antes, 0.0, f.clone());
                }
                j.append(mal, 0.0, TextFormat { underline: Stroke::new(1.6, kit::peligro()), ..f.clone() });
                i = b;
            }
        }
        if i < t.len() {
            j.append(&t[i..], 0.0, f);
        }
    };
    let mut entero = LayoutJob { wrap: egui::text::TextWrapping::wrap_at_width(ancho), ..Default::default() };
    let mut i = 0;
    for (n, e) in &r.tramos {
        if let Some(t) = r.texto.get(i..i + n) {
            poner(&mut entero, t, i, e);
        }
        i += n;
    }
    let mut partes = Vec::new();
    let mut lados = Vec::new();
    let mut desde = 0;
    for l in r.texto.split('\n') {
        let mut j = LayoutJob { wrap: entero.wrap.clone(), ..Default::default() };
        let mut i = 0;
        for (n, e) in &r.tramos {
            let (a, b) = (i.max(desde), (i + n).min(desde + l.len()));
            if a < b {
                if let Some(t) = r.texto.get(a..b) {
                    poner(&mut j, t, a, e);
                }
            }
            i += n;
        }
        if j.sections.is_empty() {
            j.append("", 0.0, formato(&r.estilo_en(desde + 1)));
        }
        let g = ui.fonts_mut(|f| f.layout_job(j));
        lados.push((g.rows.len(), r.estilo_en(desde + 1).alinea));
        partes.push(g);
        desde += l.len() + 1;
    }
    let mut g = Galley::concat(Arc::new(entero), &partes, ui.pixels_per_point());
    let mut k = 0;
    for (n, lado) in lados {
        for f in g.rows.iter_mut().skip(k).take(n).filter(|_| lado > 0) {
            f.pos.x += (ancho - f.row.size.x).max(0.0) / if lado == 1 { 2.0 } else { 1.0 };
        }
        k += n;
    }
    if g.rows.iter().any(|f| f.pos.x > 0.0) {
        g.rect.max.x = g.rect.max.x.max(ancho);
        g.mesh_bounds = g.rect;
    }
    Arc::new(g)
}

fn byte(t: &str, c: usize) -> usize {
    t.char_indices().nth(c).map_or(t.len(), |x| x.0)
}

impl Editor {
    fn cambiar(&mut self, r: &mut Rico, es: impl Fn(&Estilo) -> bool, poner: impl Fn(&mut Estilo, bool)) {
        if self.sel.is_empty() {
            let mut e = self.activo.clone().unwrap_or_else(|| r.estilo_en(self.sel.start));
            let si = !es(&e);
            poner(&mut e, si);
            self.activo = Some(e);
        } else {
            let si = !r.todos(self.sel.clone(), es);
            r.aplicar(self.sel.clone(), |e| poner(e, si));
        }
    }

    pub fn barra(&mut self, ui: &mut Ui, r: &mut Rico) {
        let e = self.activo.clone().unwrap_or_else(|| r.estilo_en(if self.sel.is_empty() { self.sel.start } else { self.sel.start + 1 }));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if iconos::boton(ui, "negrita", tr("Negrita (Ctrl+B)"), e.negrita).clicked() {
                self.cambiar(r, |e| e.negrita, |e, si| e.negrita = si);
            }
            if iconos::boton(ui, "cursiva", tr("Cursiva (Ctrl+I)"), e.cursiva).clicked() {
                self.cambiar(r, |e| e.cursiva, |e, si| e.cursiva = si);
            }
            if iconos::boton(ui, "subrayado", tr("Subrayado (Ctrl+U)"), e.subrayado).clicked() {
                self.cambiar(r, |e| e.subrayado, |e, si| e.subrayado = si);
            }
            if iconos::boton(ui, "tachado", tr("Tachado"), e.tachado).clicked() {
                self.cambiar(r, |e| e.tachado, |e, si| e.tachado = si);
            }
            let b = iconos::boton(ui, "letra", tr("Tamaño"), e.tam > 0);
            egui::Popup::menu(&b).show(|ui| {
                for (k, n) in [(0, tr("Normal")), (1, tr("Grande")), (2, tr("Título")), (3, tr("Chico"))] {
                    if ui.selectable_label(e.tam == k, n).clicked() {
                        self.cambiar(r, |_| false, |e, _| e.tam = k);
                        ui.close();
                    }
                }
            });
            let b = iconos::boton(ui, "color", tr("Color"), e.color.is_some());
            egui::Popup::menu(&b).show(|ui| {
                ui.horizontal(|ui| {
                    for c in COLORES {
                        let (z, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                        ui.painter().circle_filled(z.center(), if resp.hovered() { 10.0 } else { 8.5 }, Color32::from_rgb(c[0], c[1], c[2]));
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", tr("Color"), c.map(|x| format!("{x:02X}")).concat())));
                        if resp.clicked() {
                            self.cambiar(r, |_| false, |e, _| e.color = Some(c));
                            ui.close();
                        }
                    }
                });
                if ui.button(tr("Color del texto normal")).clicked() {
                    self.cambiar(r, |_| false, |e, _| e.color = None);
                    ui.close();
                }
            });
            ui.add_space(6.0);
            if iconos::boton(ui, "lista", tr("Lista"), false).clicked() {
                r.lista(self.sel.clone(), false);
                self.cursor = Some(r.lineas(self.sel.start..self.sel.start).end.min(r.texto.len()));
            }
            if iconos::boton(ui, "lista_num", tr("Lista numerada"), false).clicked() {
                r.lista(self.sel.clone(), true);
                self.cursor = Some(r.lineas(self.sel.start..self.sel.start).end.min(r.texto.len()));
            }
            for (k, i, t) in [(0u8, "izquierda", tr("Alinear a la izquierda")), (1, "centro", tr("Centrar")), (2, "derecha", tr("Alinear a la derecha"))] {
                if iconos::boton(ui, i, t, e.alinea == k && k > 0).clicked() {
                    let z = r.lineas(self.sel.clone());
                    r.aplicar(z, |e| e.alinea = k);
                    if let Some(a) = self.activo.as_mut() {
                        a.alinea = k;
                    } else if r.texto.is_empty() || self.sel.is_empty() {
                        self.activo = Some(Estilo { alinea: k, ..e.clone() });
                    }
                }
            }
            ui.add_space(6.0);
            let b = iconos::boton(ui, "enlace", tr("Enlace (selecciona el texto primero)"), !e.enlace.is_empty());
            if b.clicked() {
                self.enlace = Some(e.enlace.clone());
            }
            let sel = self.sel.clone();
            let mut listo = None;
            if let Some(u) = self.enlace.as_mut() {
                let mut abierto = true;
                egui::Popup::from_response(&b).open_bool(&mut abierto).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_width(280.0);
                    let c = ui.add(egui::TextEdit::singleline(u).hint_text("https://…").desired_width(250.0));
                    if u.is_empty() && !c.has_focus() {
                        c.request_focus();
                    }
                    let enter = c.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let bueno = completar_enlace(u);
                        if kit::primario(ui, tr("Poner"), bueno.is_some()) || (enter && bueno.is_some()) {
                            listo = Some(bueno.unwrap_or_default());
                        }
                        if kit::secundario(ui, tr("Quitar"), true) {
                            listo = Some(String::new());
                        }
                    });
                });
                if !abierto && listo.is_none() {
                    self.enlace = None;
                }
            }
            if let Some(u) = listo {
                self.enlace = None;
                if sel.is_empty() && !u.is_empty() {
                    r.insertar(sel.start, &u, Estilo { enlace: u.clone(), ..Default::default() });
                } else {
                    r.aplicar(sel, |e| e.enlace = u.clone());
                }
            }
            if iconos::boton(ui, "goma", tr("Quitar el formato"), false).clicked() {
                r.aplicar(self.sel.clone(), |e| *e = Estilo { alinea: e.alinea, ..Default::default() });
                self.activo = None;
            }
        });
    }

    pub fn ver(&mut self, ui: &mut Ui, r: &mut Rico, sal: &str, ayuda: &str, filas: usize) -> egui::Response {
        let id = ui.make_persistent_id(sal);
        if ui.memory(|m| m.has_focus(id)) {
            let t = |k| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
            if t(Key::B) {
                self.cambiar(r, |e| e.negrita, |e, si| e.negrita = si);
            }
            if t(Key::I) {
                self.cambiar(r, |e| e.cursiva, |e, si| e.cursiva = si);
            }
            if t(Key::U) {
                self.cambiar(r, |e| e.subrayado, |e, si| e.subrayado = si);
            }
        }
        let antes = r.texto.clone();
        let mut nuevo = self.activo.clone().unwrap_or_else(|| r.estilo_en(self.sel.start));
        // Al terminar un enlace lo que sigue ya no es parte de el.
        if self.activo.is_none() && !nuevo.enlace.is_empty() && r.estilo_en(self.sel.end + 1).enlace != nuevo.enlace {
            nuevo.enlace.clear();
        }
        let viejo = r.clone();
        // Se revisa cuando cambia el texto o el cursor sale de una palabra.
        if self.revisado.0 != r.texto || self.revisado.1 != self.sel.end {
            self.errores = crate::ortografia::errores(&r.texto, self.sel.is_empty().then_some(self.sel.end));
            self.revisado = (r.texto.clone(), self.sel.end);
        }
        let errores = self.errores.clone();
        let mut pintar = |ui: &Ui, t: &dyn egui::TextBuffer, ancho: f32| {
            let mut x = viejo.clone();
            if t.as_str() != x.texto {
                x.texto = t.as_str().to_string();
                x.tras_editar(&viejo.texto, nuevo.clone());
            }
            // Con el texto recien cambiado los lugares ya no calzan: se marcan en el proximo cuadro.
            acomodar(ui, &x, ancho, if x.texto == viejo.texto { &errores } else { &[] })
        };
        let s = egui::TextEdit::multiline(&mut r.texto).id(id).frame(egui::Frame::NONE).hint_text(ayuda).desired_width(f32::INFINITY).desired_rows(filas).margin(egui::Margin::symmetric(4, 6)).layouter(&mut pintar).show(ui);
        let mut estado = s.state;
        if let Some(c) = s.cursor_range {
            let (a, b) = (c.primary.index.0, c.secondary.index.0);
            let n = byte(&r.texto, a.min(b))..byte(&r.texto, a.max(b));
            if r.texto != antes {
                let uno = r.texto.len() == antes.len() + 1 && r.texto.as_bytes().get(n.start.wrapping_sub(1)) == Some(&b'\n');
                r.tras_editar(&antes, nuevo.clone());
                if uno {
                    let d = r.seguir_lista(n.start);
                    if d != 0 {
                        self.cursor = Some((n.start as isize + d) as usize);
                    }
                }
                self.activo = None;
            } else if n != self.sel {
                self.activo = None;
            }
            self.sel = n;
        } else if r.texto != antes {
            r.tras_editar(&antes, nuevo.clone());
        }
        self.sel = self.sel.start.min(r.texto.len())..self.sel.end.min(r.texto.len());
        if let Some(c) = self.cursor.take() {
            let k = r.texto.get(..c).map_or(0, |t| t.chars().count());
            estado.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(k))));
            estado.store(ui.ctx(), id);
            self.sel = c..c;
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.corregir(&s.response.response, &s.galley, s.galley_pos, r);
        s.response.response
    }

    /// Clic derecho en una palabra marcada: como se escribe.
    fn corregir(&mut self, resp: &egui::Response, g: &Galley, donde: egui::Pos2, r: &mut Rico) {
        if resp.secondary_clicked() {
            let c = resp.interact_pointer_pos().map(|p| byte(&r.texto, g.cursor_from_pos(p - donde).index.0));
            self.corrige = c.and_then(|c| self.errores.iter().find(|x| c >= x.start && c <= x.end).cloned()).and_then(|x| Some((x.clone(), crate::ortografia::sugerencias(r.texto.get(x)?))));
        }
        let Some((x, l)) = self.corrige.clone() else { return };
        let mut elegida = None;
        let abierto = resp.context_menu(|ui| {
            ui.set_min_width(160.0);
            if l.is_empty() {
                ui.label(egui::RichText::new(tr("Sin sugerencias")).color(kit::tenue()));
            }
            for s in &l {
                if ui.button(egui::RichText::new(s).strong()).clicked() {
                    elegida = Some(s.clone());
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(tr("Agregar al diccionario")).clicked() {
                if let Some(w) = r.texto.get(x.clone()) {
                    crate::ortografia::agregar(w);
                }
                self.revisado.1 = usize::MAX;
                ui.close();
            }
        });
        if let Some(s) = elegida {
            let e = r.estilo_en(x.start + 1);
            let antes = r.texto.clone();
            if antes.get(x.clone()).is_some() {
                r.texto.replace_range(x.clone(), &s);
                r.tras_editar(&antes, e);
                self.cursor = Some(x.start + s.len());
            }
        }
        if abierto.is_none() && !resp.secondary_clicked() {
            self.corrige = None;
        }
    }

    /// Pone algo donde esta el cursor (una plantilla, un dato).
    pub fn insertar(&mut self, r: &mut Rico, x: &Rico) {
        let b = self.sel.start.min(r.texto.len());
        r.insertar_rico(b, x);
        self.cursor = Some(b + x.texto.len());
    }
    pub fn al_inicio(&mut self) {
        self.sel = 0..0;
        self.cursor = Some(0);
    }
}

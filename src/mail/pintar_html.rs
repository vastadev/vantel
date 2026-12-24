//! Dibuja con egui el documento que arma `html`. Las medidas de las tablas se calculan una vez y se
//! guardan; los altos se recuerdan de un cuadro al otro, y lo que queda fuera de la vista no se dibuja.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};

use super::fotos::{Foto, Fotos};
use super::html::*;
use crate::i18n::tr;
use crate::kit;

/// Lo que se recuerda de un correo mientras esta abierto.
#[derive(Default)]
pub struct Memoria {
    /// Ancho minimo y deseado de cada caja.
    pub medidas: HashMap<u32, (f32, f32)>,
    /// (ancho con que se dibujo, alto que ocupo, alto de su contenido).
    pub altos: HashMap<u32, (f32, f32, f32)>,
    /// Imagenes cargadas la ultima vez que se midio: al llegar otra hay que medir de nuevo.
    pub fotos: usize,
    pub citas: bool,
    pub zoom: f32,
}

pub struct Pintor<'a> {
    pub m: &'a mut Memoria,
    pub fotos: &'a mut Fotos,
    /// Se dibuja sobre blanco con los colores del correo. Si no, se adapta al tema.
    pub papel: bool,
    /// El enlace que se toco.
    pub tocado: Option<String>,
    /// Altura desde la que lo invisible no se dibuja (al imprimir se dibuja todo).
    pub todo: bool,
}

fn c32(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn luz(c: Color32) -> f32 {
    (c.r() as f32 * 0.299 + c.g() as f32 * 0.587 + c.b() as f32 * 0.114) / 255.0
}

impl Pintor<'_> {
    fn base(&self) -> Color32 {
        if self.papel { Color32::from_rgb(28, 28, 30) } else { kit::texto() }
    }
    fn hoja(&self) -> Color32 {
        if self.papel { Color32::WHITE } else { kit::tarjeta() }
    }
    /// Un color de letra. Adaptado al tema, si no contrasta con el fondo se acerca al del texto.
    fn tinta(&self, c: Option<Color>) -> Color32 {
        let Some(c) = c.map(c32) else { return self.base() };
        if self.papel {
            return c;
        }
        let lejos = (luz(c) - luz(self.hoja())).abs();
        if lejos < 0.35 { kit::mezcla(c, self.base(), 0.75) } else { c }
    }
    fn relleno(&self, c: Color) -> Option<Color32> {
        // Adaptado al tema los fondos claros u oscuros del diseño sobran; los de color quedan suaves.
        if self.papel {
            return Some(c32(c));
        }
        let (a, b) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        (a - b > 40).then(|| kit::mezcla(self.hoja(), c32(c), 0.28))
    }

    fn formato(&self, l: &Letra) -> TextFormat {
        let z = self.m.zoom.max(0.5);
        let tam = l.tam * z;
        let color = if l.enlace.is_some() && l.color.is_none() { if self.papel { Color32::from_rgb(20, 90, 200) } else { kit::tinta_acento() } } else { self.tinta(l.color) };
        let mut f = TextFormat { font_id: if l.mono { FontId::monospace(tam * 0.93) } else { FontId::proportional(tam) }, color, italics: l.cursiva, line_height: l.alto.map(|a| a * z).or(Some(tam * 1.42)), valign: egui::Align::Center, ..Default::default() };
        if l.negrita {
            f.coords = egui::epaint::text::VariationCoords::new([(b"wght", 700.0)]);
        }
        if l.subrayado || l.enlace.is_some() {
            f.underline = Stroke::new(1.0, color.gamma_multiply(if l.subrayado { 0.9 } else { 0.35 }));
        }
        if l.tachado {
            f.strikethrough = Stroke::new(1.0, color);
        }
        if let Some(b) = l.fondo.and_then(|b| self.relleno(b)) {
            f.background = b;
        }
        f
    }

    fn trabajo(&self, t: &[&Trozo], ancho: f32, lado: Lado) -> LayoutJob {
        let mut j = LayoutJob::default();
        for x in t {
            if let Trozo::Texto(t, l) = x {
                j.append(t, 0.0, self.formato(l));
            }
        }
        j.wrap.max_width = ancho;
        j.halign = match lado { Lado::Izquierda => egui::Align::LEFT, Lado::Centro => egui::Align::Center, Lado::Derecha => egui::Align::RIGHT };
        j
    }

    /// Cuanto mide una imagen en `disp` puntos de ancho.
    fn tam_foto(&mut self, src: &str, ancho: Medida, alto: Medida, disp: f32) -> Vec2 {
        let z = self.m.zoom.max(0.5);
        let real = match self.fotos.ver(src) {
            Foto::Lista(t) => Some(t.size_vec2()),
            _ => None,
        };
        let w = ancho.en(disp / z).map(|w| w * z);
        let h = if let Medida::Px(h) = alto { Some(h * z) } else { None };
        let mut t = match (w, h, real) {
            (Some(w), Some(h), _) if !matches!(ancho, Medida::Parte(_)) || real.is_none() => Vec2::new(w, h),
            (Some(w), _, Some(r)) => Vec2::new(w, r.y * w / r.x.max(1.0)),
            (None, Some(h), Some(r)) => Vec2::new(r.x * h / r.y.max(1.0), h),
            (None, None, Some(r)) => r * z,
            (w, h, None) => Vec2::new(w.unwrap_or(140.0 * z), h.unwrap_or(44.0 * z).min(220.0 * z)),
        };
        if t.x > disp {
            t *= disp / t.x;
        }
        t.max(Vec2::splat(1.0))
    }

    // ------------------------------------------------------------------------------------ medidas

    fn medir_nodos(&mut self, ui: &Ui, v: &[Nodo]) -> (f32, f32) {
        let (mut min, mut max) = (0f32, 0f32);
        for n in v {
            let (a, b) = match n {
                Nodo::Parrafo(p) => self.medir_parrafo(ui, p),
                Nodo::Caja(c) => self.medir(ui, c),
                Nodo::Tabla(t) => {
                    let col = self.columnas(ui, t);
                    let extra = bordes(&t.caja) + t.separacion * (col.len() + 1) as f32;
                    let (a, b) = col.iter().fold((extra, extra), |s, c| (s.0 + c.0, s.1 + c.1));
                    match t.caja.ancho {
                        Medida::Px(p) => (a.min(p), b.max(p)),
                        _ => (a, b),
                    }
                }
                Nodo::Raya(_) => (0.0, 0.0),
            };
            min = min.max(a);
            max = max.max(b);
        }
        (min, max.max(min))
    }

    fn medir_parrafo(&mut self, ui: &Ui, p: &Parrafo) -> (f32, f32) {
        let (mut min, mut max, mut fila) = (0f32, 0f32, 0f32);
        for t in &p.trozos {
            match t {
                Trozo::Texto(s, l) => {
                    let f = self.formato(l);
                    for (i, linea) in s.split('\n').enumerate() {
                        if i > 0 {
                            max = max.max(fila);
                            fila = 0.0;
                        }
                        let una = |t: &str| ui.fonts_mut(|x| x.layout_job(LayoutJob::single_section(t.to_string(), f.clone()))).size().x;
                        fila += una(linea);
                        // La palabra mas larga decide el minimo; las direcciones eternas se pueden partir.
                        if let Some(w) = linea.split(' ').max_by_key(|w| w.len()).filter(|w| !w.is_empty()) {
                            min = min.max(una(w).min(260.0));
                        }
                    }
                }
                Trozo::Imagen { src, ancho, alto, .. } => {
                    let t = self.tam_foto(src, *ancho, *alto, 1200.0);
                    fila += t.x;
                    min = min.max(if matches!(ancho, Medida::Px(_)) { t.x.min(180.0) } else { 24.0 });
                }
            }
        }
        (min.ceil(), max.max(fila).ceil() + 1.0)
    }

    /// Ancho minimo y deseado de una caja con su margen.
    fn medir(&mut self, ui: &Ui, c: &Caja) -> (f32, f32) {
        if let Some(m) = self.m.medidas.get(&c.id) {
            return *m;
        }
        let (a, b) = self.medir_nodos(ui, &c.hijos);
        let z = self.m.zoom.max(0.5);
        let e = bordes(c) * z + (c.margen[1] + c.margen[3]) * z;
        let mut r = (a + e, b + e);
        if let Medida::Px(p) = c.ancho {
            r = (r.0.min(p * z), (p * z).max(r.0));
        }
        if let Medida::Px(p) = c.max {
            r.1 = r.1.min(p * z).max(r.0);
        }
        self.m.medidas.insert(c.id, r);
        r
    }

    /// Minimo y deseado de cada columna.
    fn columnas(&mut self, ui: &Ui, t: &Tabla) -> Vec<(f32, f32)> {
        let n = t.filas.iter().map(|f| f.iter().map(|c| c.columnas).sum::<usize>()).max().unwrap_or(0).min(60);
        let mut v = vec![(0f32, 0f32); n];
        let mut anchas = Vec::new();
        for f in &t.filas {
            let mut i = 0;
            for c in f {
                let m = self.medir(ui, &c.caja);
                if c.columnas == 1 {
                    if let Some(x) = v.get_mut(i) {
                        *x = (x.0.max(m.0), x.1.max(m.1));
                    }
                } else {
                    anchas.push((i, c.columnas, m));
                }
                i += c.columnas;
            }
        }
        // Lo que ocupa varias columnas reparte lo que le falte.
        for (i, k, m) in anchas {
            let fin = (i + k).min(n);
            if i >= fin {
                continue;
            }
            let s = v[i..fin].iter().fold((0.0, 0.0), |s, c| (s.0 + c.0, s.1 + c.1));
            let k = (fin - i) as f32;
            for x in &mut v[i..fin] {
                x.0 += ((m.0 - s.0) / k).max(0.0);
                x.1 = (x.1 + ((m.1 - s.1) / k).max(0.0)).max(x.0);
            }
        }
        v
    }

    /// Reparte el ancho de la tabla entre sus columnas.
    fn repartir(&mut self, ui: &Ui, t: &Tabla, disp: f32) -> Vec<f32> {
        let col = self.columnas(ui, t);
        let z = self.m.zoom.max(0.5);
        let aire = t.separacion * (col.len() + 1) as f32 + bordes(&t.caja) * z;
        let pedido: f32 = col.iter().map(|c| c.1).sum::<f32>() + aire;
        let total = t.caja.ancho.en(disp / z).map_or(pedido, |w| w * z).min(disp).max(1.0) - aire;
        let mut w: Vec<Option<f32>> = vec![None; col.len()];
        // Los anchos que pide el correo, en porcentaje o en puntos.
        for f in &t.filas {
            let mut i = 0;
            for c in f {
                if let (1, Some(p), Some(x)) = (c.columnas, c.caja.ancho.en(total / z), w.get_mut(i)) {
                    *x = Some(x.unwrap_or(0.0).max(p * z).max(col[i].0));
                }
                i += c.columnas;
            }
        }
        let fijo: f32 = w.iter().flatten().sum();
        let libres: Vec<usize> = (0..col.len()).filter(|i| w[*i].is_none()).collect();
        let (lmin, lmax) = libres.iter().fold((0.0, 0.0), |s, i| (s.0 + col[*i].0, s.1 + col[*i].1));
        let queda = (total - fijo).max(0.0);
        for i in &libres {
            let (a, b) = col[*i];
            w[*i] = Some(if queda >= lmax {
                // Sobra: se reparte segun lo que cada una queria.
                b + (queda - lmax) * if lmax > 0.0 { b / lmax } else { 1.0 / libres.len() as f32 }
            } else if lmax > lmin {
                a + (queda - lmin).max(0.0) * (b - a) / (lmax - lmin)
            } else {
                a
            });
        }
        let mut w: Vec<f32> = w.into_iter().map(|x| x.unwrap_or(0.0)).collect();
        let suma: f32 = w.iter().sum();
        if suma > 0.0 && (suma > total + 0.5 || (libres.is_empty() && t.caja.ancho != Medida::Auto)) {
            w.iter_mut().for_each(|x| *x *= total / suma);
        }
        w
    }

    // ------------------------------------------------------------------------------------- dibujo

    pub fn documento(&mut self, ui: &mut Ui, d: &Doc) {
        let listas = self.fotos.listas();
        if self.m.fotos != listas {
            self.m.fotos = listas;
            self.m.medidas.clear();
            self.m.altos.clear();
        }
        if self.m.zoom == 0.0 {
            self.m.zoom = 1.0;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            self.caja(ui, &d.raiz);
        });
    }

    pub fn cambiar_zoom(m: &mut Memoria, z: f32) {
        m.zoom = z.clamp(0.5, 3.0);
        m.medidas.clear();
        m.altos.clear();
    }

    fn nodos(&mut self, ui: &mut Ui, v: &[Nodo]) {
        for n in v {
            match n {
                Nodo::Parrafo(p) => self.parrafo(ui, p),
                Nodo::Caja(c) => self.caja(ui, c),
                Nodo::Tabla(t) => self.tabla(ui, t),
                Nodo::Raya(c) => {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 17.0), Sense::hover());
                    let col = c.map_or(kit::mezcla(self.hoja(), self.base(), 0.2), |c| self.tinta(Some(c)));
                    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, col));
                }
            }
        }
    }

    fn caja(&mut self, ui: &mut Ui, c: &Caja) {
        let z = self.m.zoom.max(0.5);
        if c.cita && !self.m.citas && !self.todo {
            let b = ui.add(egui::Button::new(egui::RichText::new("•••").size(12.0).color(kit::tenue())).corner_radius(8).min_size(Vec2::new(38.0, 18.0))).on_hover_text(tr("Mostrar el texto citado"));
            if b.clicked() {
                self.m.citas = true;
                self.m.medidas.clear();
                self.m.altos.clear();
            }
            return;
        }
        let disp = ui.available_width();
        let ml = (c.margen[3] * z, c.margen[1] * z);
        let hueco = (disp - ml.0 - ml.1).max(20.0);
        let mut ancho = c.ancho.en(hueco / z).map_or(hueco, |w| (w * z).min(hueco));
        if let Some(m) = c.max.en(hueco / z) {
            ancho = ancho.min(m * z);
        }
        if c.marca == "=" {
            ancho = ancho.min(self.medir(ui, c).1 - ml.0 - ml.1);
        }
        let ancho = ancho.max(8.0);
        let dx = match c.lado { Lado::Izquierda => 0.0, Lado::Centro => ((hueco - ancho) / 2.0).max(0.0), Lado::Derecha => (hueco - ancho).max(0.0) };
        let o = ui.cursor().min + Vec2::new(ml.0 + dx, c.margen[0] * z);
        // Fuera de la vista y ya medida: basta con dejar su lugar.
        if let Some(a) = self.m.altos.get(&c.id).filter(|a| a.0 == disp && !self.todo) {
            let r = Rect::from_min_size(ui.cursor().min, Vec2::new(disp, a.1));
            if !ui.clip_rect().expand(200.0).intersects(r) {
                ui.allocate_rect(r, Sense::hover());
                return;
            }
        }
        let antes = ui.cursor().min.y;
        let fin = self.relleno_y_borde(ui, c, o, ancho, None, 0.0);
        let total = Rect::from_min_max(Pos2::new(ui.cursor().min.x, antes), Pos2::new(ui.cursor().min.x + disp, fin.max.y + c.margen[2] * z));
        ui.allocate_rect(total, Sense::hover());
        self.m.altos.insert(c.id, (disp, total.height(), 0.0));
    }

    /// Dibuja una caja en su lugar. `alto`: el que debe tener (las celdas de una fila miden lo mismo).
    fn relleno_y_borde(&mut self, ui: &mut Ui, c: &Caja, o: Pos2, ancho: f32, alto: Option<f32>, baja: f32) -> Rect {
        let z = self.m.zoom.max(0.5);
        let e = [0, 1, 2, 3].map(|i| (c.relleno[i] + c.borde[i]) * z);
        let atras = ui.painter().add(egui::Shape::Noop);
        let dentro = Rect::from_min_size(o + Vec2::new(e[3], e[0] + baja), Vec2::new((ancho - e[1] - e[3]).max(4.0), f32::INFINITY));
        let mut h = ui.new_child(UiBuilder::new().id_salt(c.id).max_rect(dentro).layout(egui::Layout::top_down(egui::Align::Min)));
        h.spacing_mut().item_spacing = Vec2::ZERO;
        if !c.marca.is_empty() && c.marca != "=" {
            let f = FontId::proportional(14.0 * z);
            h.painter().text(Pos2::new(dentro.left() - 8.0 * z, dentro.top() + 10.0 * z), egui::Align2::RIGHT_CENTER, &c.marca, f, self.base());
        }
        self.nodos(&mut h, &c.hijos);
        let cont = h.min_rect().height().max(0.0);
        let natural = e[0] + cont + e[2];
        let r = Rect::from_min_size(o, Vec2::new(ancho, alto.unwrap_or(natural).max(natural)));
        let radio = CornerRadius::same((c.radio * z).min(r.height() / 2.0).min(120.0) as u8);
        if let Some(f) = c.fondo.and_then(|f| self.relleno(f)) {
            ui.painter().set(atras, egui::Shape::rect_filled(r, radio, f));
        }
        let col = c.color_borde.map_or(kit::mezcla(self.hoja(), self.base(), 0.22), |x| if self.papel { c32(x) } else { kit::mezcla(self.hoja(), self.tinta(Some(x)), 0.5) });
        if c.borde[0] > 0.0 && c.borde.iter().all(|b| *b == c.borde[0]) {
            ui.painter().rect_stroke(r, radio, Stroke::new(c.borde[0] * z, col), egui::StrokeKind::Inside);
        } else {
            for (i, (a, b)) in [(r.left_top(), r.right_top()), (r.right_top(), r.right_bottom()), (r.left_bottom(), r.right_bottom()), (r.left_top(), r.left_bottom())].into_iter().enumerate() {
                if c.borde[i] > 0.0 {
                    ui.painter().line_segment([a, b], Stroke::new(c.borde[i] * z, col));
                }
            }
        }
        // El alto del contenido se guarda para centrarlo en el proximo cuadro.
        let k = self.m.altos.entry(c.id).or_default();
        if alto.is_some() && (k.2 - natural).abs() > 0.5 {
            k.2 = natural;
            ui.ctx().request_repaint();
        }
        r
    }

    fn tabla(&mut self, ui: &mut Ui, t: &Tabla) {
        let z = self.m.zoom.max(0.5);
        let c = &t.caja;
        let disp = ui.available_width();
        if let Some(a) = self.m.altos.get(&c.id).filter(|a| a.0 == disp && !self.todo) {
            let r = Rect::from_min_size(ui.cursor().min, Vec2::new(disp, a.1));
            if !ui.clip_rect().expand(200.0).intersects(r) {
                ui.allocate_rect(r, Sense::hover());
                return;
            }
        }
        let hueco = disp - (c.margen[1] + c.margen[3]) * z;
        let hueco = c.max.en(hueco / z).map_or(hueco, |m| hueco.min(m * z));
        let w = self.repartir(ui, t, hueco);
        let e = [0, 1, 2, 3].map(|i| (c.relleno[i] + c.borde[i]) * z);
        let ancho = w.iter().sum::<f32>() + t.separacion * (w.len() + 1) as f32 + e[1] + e[3];
        let libre = disp - (c.margen[1] + c.margen[3]) * z - ancho;
        let dx = match c.lado { Lado::Izquierda => 0.0, Lado::Centro => (libre / 2.0).max(0.0), Lado::Derecha => libre.max(0.0) };
        let o = ui.cursor().min + Vec2::new(c.margen[3] * z + dx, c.margen[0] * z);
        let atras = ui.painter().add(egui::Shape::Noop);
        let mut y = o.y + e[0] + t.separacion;
        for f in &t.filas {
            let guardado = |m: &Memoria, c: &Celda| m.altos.get(&c.caja.id).map_or(0.0, |a| a.2);
            let alto = f.iter().map(|c| guardado(self.m, c)).fold(0.0, f32::max);
            let (mut x, mut i, mut fin) = (o.x + e[3] + t.separacion, 0, y);
            for d in f {
                let hasta = (i + d.columnas).min(w.len());
                let a = w.get(i..hasta).map_or(0.0, |v| v.iter().sum::<f32>() + t.separacion * (v.len().max(1) - 1) as f32);
                let sobra = (alto - guardado(self.m, d)).max(0.0);
                let baja = match d.vertical { 0 => 0.0, 1 => sobra / 2.0, _ => sobra };
                let r = self.relleno_y_borde(ui, &d.caja, Pos2::new(x, y), a, Some(alto), if guardado(self.m, d) > 0.0 { baja } else { 0.0 });
                fin = fin.max(y + alto.max(r.height() - baja));
                x += a + t.separacion;
                i = hasta;
            }
            y = fin + t.separacion;
        }
        let r = Rect::from_min_max(o, Pos2::new(o.x + ancho, y + e[2]));
        if let Some(f) = c.fondo.and_then(|f| self.relleno(f)) {
            ui.painter().set(atras, egui::Shape::rect_filled(r, CornerRadius::same((c.radio * z).min(120.0) as u8), f));
        }
        if c.borde[0] > 0.0 {
            let col = c.color_borde.map_or(kit::mezcla(self.hoja(), self.base(), 0.3), c32);
            ui.painter().rect_stroke(r, CornerRadius::same((c.radio * z).min(120.0) as u8), Stroke::new(c.borde[0] * z, col), egui::StrokeKind::Inside);
        }
        let total = Rect::from_min_max(ui.cursor().min, Pos2::new(ui.cursor().min.x + disp, r.max.y + c.margen[2] * z));
        ui.allocate_rect(total, Sense::hover());
        self.m.altos.insert(c.id, (disp, total.height(), 0.0));
    }

    fn parrafo(&mut self, ui: &mut Ui, p: &Parrafo) {
        let disp = ui.available_width();
        if !p.trozos.iter().any(|t| matches!(t, Trozo::Imagen { .. })) {
            let v: Vec<&Trozo> = p.trozos.iter().collect();
            return self.texto(ui, &v, disp, p.lado);
        }
        // Con imagenes: se llenan lineas con lo que quepa, como letras muy grandes.
        enum Pieza<'a> {
            Texto(Vec<&'a Trozo>, Vec2),
            Foto(&'a Trozo, Vec2),
        }
        let mut lineas: Vec<(Vec<Pieza>, f32)> = vec![(Vec::new(), 0.0)];
        let mut i = 0;
        while i < p.trozos.len() {
            let pieza = match &p.trozos[i] {
                Trozo::Imagen { src, ancho, alto, .. } => {
                    i += 1;
                    Pieza::Foto(&p.trozos[i - 1], self.tam_foto(src, *ancho, *alto, disp))
                }
                _ => {
                    let ini = i;
                    while i < p.trozos.len() && matches!(p.trozos[i], Trozo::Texto(..)) {
                        i += 1;
                    }
                    let v: Vec<&Trozo> = p.trozos[ini..i].iter().collect();
                    let salta = matches!(v[0], Trozo::Texto(t, _) if t.starts_with('\n'));
                    let solo_salto = v.iter().all(|t| matches!(t, Trozo::Texto(t, _) if t.trim_matches([' ', '\n']).is_empty()));
                    if salta || solo_salto {
                        if v.iter().any(|t| matches!(t, Trozo::Texto(t, _) if t.contains('\n'))) {
                            lineas.push((Vec::new(), 0.0));
                        }
                        if solo_salto {
                            continue;
                        }
                    }
                    let g = ui.fonts_mut(|f| f.layout_job(self.trabajo(&v, disp, Lado::Izquierda)));
                    Pieza::Texto(v, g.size())
                }
            };
            let w = match &pieza { Pieza::Texto(_, t) | Pieza::Foto(_, t) => t.x };
            if lineas.last().is_some_and(|l| l.1 > 0.0 && l.1 + w > disp + 0.5) {
                lineas.push((Vec::new(), 0.0));
            }
            if let Some(l) = lineas.last_mut() {
                l.0.push(pieza);
                l.1 += w;
            }
        }
        for (v, w) in lineas.into_iter().filter(|l| !l.0.is_empty()) {
            if let [Pieza::Texto(t, _)] = &v[..] {
                self.texto(ui, t, disp, p.lado);
                continue;
            }
            let alto = v.iter().map(|p| match p { Pieza::Texto(_, t) | Pieza::Foto(_, t) => t.y }).fold(0.0, f32::max);
            let (fila, _) = ui.allocate_exact_size(Vec2::new(disp, alto), Sense::hover());
            let mut x = fila.left() + match p.lado { Lado::Izquierda => 0.0, Lado::Centro => ((disp - w) / 2.0).max(0.0), Lado::Derecha => (disp - w).max(0.0) };
            for p in v {
                match p {
                    Pieza::Foto(t, tam) => {
                        let r = Rect::from_min_size(Pos2::new(x, fila.bottom() - tam.y), tam);
                        self.foto(ui, t, r);
                        x += tam.x;
                    }
                    Pieza::Texto(t, tam) => {
                        let r = Rect::from_min_size(Pos2::new(x, fila.top() + (alto - tam.y) / 2.0), tam + Vec2::new(1.0, 0.0));
                        let mut h = ui.new_child(UiBuilder::new().id_salt(x as i32).max_rect(r));
                        self.texto(&mut h, &t, tam.x + 1.0, Lado::Izquierda);
                        x += tam.x;
                    }
                }
            }
        }
    }

    fn texto(&mut self, ui: &mut Ui, t: &[&Trozo], ancho: f32, lado: Lado) {
        let job = self.trabajo(t, ancho, lado);
        if job.is_empty() {
            return;
        }
        let con_enlace = t.iter().any(|t| matches!(t, Trozo::Texto(_, l) if l.enlace.is_some()));
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ancho, g.size().y), if con_enlace { Sense::click_and_drag() } else { Sense::drag() } - Sense::FOCUSABLE);
        if !ui.is_rect_visible(r) && !self.todo {
            return;
        }
        let pos = match lado { Lado::Izquierda => r.left_top(), Lado::Centro => r.center_top(), Lado::Derecha => r.right_top() };
        let resp = if resp.hovered() { resp.on_hover_cursor(CursorIcon::Text) } else { resp };
        if con_enlace {
            if let Some(u) = resp.hover_pos().and_then(|p| enlace_en(t, &g, p - pos)) {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if resp.clicked() {
                    self.tocado = Some(u.to_string());
                }
                resp.clone().on_hover_text_at_pointer(corto(&u));
            }
        }
        // El texto se puede seleccionar y copiar, tambien de un parrafo al siguiente.
        egui::text_selection::LabelSelectionState::label_text_selection(ui, &resp, pos, g, self.base(), Stroke::NONE);
    }

    fn foto(&mut self, ui: &mut Ui, t: &Trozo, r: Rect) {
        let Trozo::Imagen { src, alt, enlace, .. } = t else { return };
        let resp = ui.interact(r, ui.scope_id().with((src.len(), r.min.x as i32, r.min.y as i32, "foto")), if enlace.is_some() { Sense::click() } else { Sense::hover() });
        match self.fotos.ver(src) {
            Foto::Lista(t) => {
                ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            e => {
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                let gris = kit::mezcla(self.hoja(), self.base(), 0.5);
                p.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, kit::mezcla(self.hoja(), self.base(), 0.15)), egui::StrokeKind::Inside);
                if r.width() > 40.0 && r.height() > 14.0 {
                    let t = if !alt.is_empty() { alt.as_str() } else if matches!(e, Foto::Pidiendo) { "…" } else { tr("Imagen") };
                    let g = p.layout(t.to_string(), FontId::proportional(12.0), gris, r.width() - 10.0);
                    p.galley(r.center() - g.size() / 2.0, g, gris);
                }
            }
        }
        if let Some(u) = enlace {
            if resp.clicked() {
                self.tocado = Some(u.to_string());
            }
            resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer(corto(u));
        } else if !alt.is_empty() {
            resp.on_hover_text_at_pointer(alt.as_str());
        }
    }
}

fn bordes(c: &Caja) -> f32 {
    c.relleno[1] + c.relleno[3] + c.borde[1] + c.borde[3]
}

/// A donde lleva de verdad: es lo unico que delata un enlace que dice una cosa y abre otra.
pub fn corto(u: &str) -> String {
    let t: String = u.chars().take(160).collect();
    if t.len() < u.len() { t + "…" } else { t }
}

fn enlace_en(t: &[&Trozo], g: &egui::Galley, p: Vec2) -> Option<Arc<str>> {
    let fila = g.rows.iter().find(|r| r.rect().expand(1.0).contains(p.to_pos2()))?;
    let _ = fila;
    let mut k = g.cursor_from_pos(p).index.0;
    for x in t {
        if let Trozo::Texto(s, l) = x {
            let n = s.chars().count();
            if k < n || (k == n && l.enlace.is_some()) {
                return l.enlace.clone();
            }
            k -= n;
        }
    }
    None
}

//! Solo para pruebas: dibuja una ventana de egui en memoria y la guarda como BMP, para revisar el
//! aspecto sin abrir nada en la pantalla.

use eframe::egui;
use std::collections::HashMap;

struct Textura {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

/// Dibuja `ui` unas cuantas veces (para que terminen las animaciones) y guarda la ultima.
pub fn foto(nombre: &str, w: usize, h: usize, tema: &str, mut dibujar: impl FnMut(&mut egui::Ui)) {
    let ctx = egui::Context::default();
    crate::ajustes::estilo_con(&ctx, tema);
    crate::i18n::fijar("es");
    let mut texs: HashMap<egui::TextureId, Textura> = HashMap::new();
    let mut ultimo = None;
    for k in 0..8 {
        let entrada = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))), time: Some(k as f64 * 0.2), ..Default::default() };
        let mut s = ctx.run_ui(entrada, |ui| dibujar(ui));
        for (id, d) in std::mem::take(&mut s.textures_delta.set).into_iter().flat_map(|(id, v)| v.into_iter().map(move |d| (id, d))) {
            let egui::ImageData::Color(img) = &d.image;
            let px: Vec<[f32; 4]> = img.pixels.iter().map(|c| c.to_array().map(|v| v as f32 / 255.0)).collect();
            let [iw, ih] = img.size;
            match d.pos {
                None => {
                    texs.insert(id, Textura { w: iw, h: ih, px });
                }
                Some([x0, y0]) => {
                    if let Some(t) = texs.get_mut(&id) {
                        for y in 0..ih {
                            for x in 0..iw {
                                t.px[(y + y0) * t.w + x + x0] = px[y * iw + x];
                            }
                        }
                    }
                }
            }
        }
        ultimo = Some(ctx.tessellate(s.shapes, 1.0));
    }
    let mut lienzo = vec![[0.0f32, 0.0, 0.0, 1.0]; w * h];
    for p in ultimo.unwrap_or_default() {
        let egui::epaint::Primitive::Mesh(m) = p.primitive else { continue };
        let Some(t) = texs.get(&m.texture_id) else { continue };
        let c = p.clip_rect;
        let (cx0, cy0, cx1, cy1) = (c.min.x.max(0.0), c.min.y.max(0.0), c.max.x.min(w as f32), c.max.y.min(h as f32));
        for tri in m.indices.chunks_exact(3) {
            let v = [m.vertices[tri[0] as usize], m.vertices[tri[1] as usize], m.vertices[tri[2] as usize]];
            let area = (v[1].pos.x - v[0].pos.x) * (v[2].pos.y - v[0].pos.y) - (v[2].pos.x - v[0].pos.x) * (v[1].pos.y - v[0].pos.y);
            if area.abs() < 1e-6 {
                continue;
            }
            let min = |f: fn(&egui::epaint::Vertex) -> f32| v.iter().map(f).fold(f32::MAX, f32::min);
            let max = |f: fn(&egui::epaint::Vertex) -> f32| v.iter().map(f).fold(f32::MIN, f32::max);
            let (x0, x1) = ((min(|v| v.pos.x).max(cx0)).floor() as i32, (max(|v| v.pos.x).min(cx1)).ceil() as i32);
            let (y0, y1) = ((min(|v| v.pos.y).max(cy0)).floor() as i32, (max(|v| v.pos.y).min(cy1)).ceil() as i32);
            // Relleno parejo (casi toda la superficie): el color se calcula una vez y no por pixel.
            let igual = v[0].uv == v[1].uv && v[1].uv == v[2].uv && v[0].color == v[1].color && v[1].color == v[2].color;
            let liso = igual.then(|| {
                let (tu, tv) = (v[0].uv.x * t.w as f32 - 0.5, v[0].uv.y * t.h as f32 - 0.5);
                let (fx, fy) = (tu - tu.floor(), tv - tv.floor());
                let en = |dx: f32, dy: f32| t.px[((tv.floor() + dy).clamp(0.0, t.h as f32 - 1.0)) as usize * t.w + ((tu.floor() + dx).clamp(0.0, t.w as f32 - 1.0)) as usize];
                let (a, b, c, d) = (en(0.0, 0.0), en(1.0, 0.0), en(0.0, 1.0), en(1.0, 1.0));
                let q = v[0].color.to_array();
                std::array::from_fn::<f32, 4, _>(|k| ((a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy) * q[k] as f32 / 255.0)
            });
            for y in y0.max(0)..y1.min(h as i32) {
                for x in x0.max(0)..x1.min(w as i32) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    if px < cx0 || px > cx1 || py < cy0 || py > cy1 {
                        continue;
                    }
                    let e = |a: usize, b: usize| ((v[b].pos.x - v[a].pos.x) * (py - v[a].pos.y) - (v[b].pos.y - v[a].pos.y) * (px - v[a].pos.x)) / area;
                    let (l2, l0, l1) = (e(0, 1), e(1, 2), e(2, 0));
                    // Un borde compartido por dos triangulos se pinta una sola vez.
                    if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 || (l0 == 0.0 && area < 0.0) {
                        continue;
                    }
                    if let Some(col) = liso {
                        let f = &mut lienzo[y as usize * w + x as usize];
                        for k in 0..3 {
                            f[k] = (col[k] + f[k] * (1.0 - col[3])).clamp(0.0, 1.0);
                        }
                        continue;
                    }
                    let mezcla = |f: &dyn Fn(usize) -> f32| f(0) * l0 + f(1) * l1 + f(2) * l2;
                    let (tu, tv) = (mezcla(&|i| v[i].uv.x) * t.w as f32 - 0.5, mezcla(&|i| v[i].uv.y) * t.h as f32 - 0.5);
                    let (fx, fy) = (tu - tu.floor(), tv - tv.floor());
                    let en = |dx: f32, dy: f32| t.px[((tv.floor() + dy).clamp(0.0, t.h as f32 - 1.0)) as usize * t.w + ((tu.floor() + dx).clamp(0.0, t.w as f32 - 1.0)) as usize];
                    let (a, b, cc, d) = (en(0.0, 0.0), en(1.0, 0.0), en(0.0, 1.0), en(1.0, 1.0));
                    let mut col = [0.0; 4];
                    for (k, q) in col.iter_mut().enumerate() {
                        let tx = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (cc[k] * (1.0 - fx) + d[k] * fx) * fy;
                        *q = tx * mezcla(&|i| v[i].color.to_array()[k] as f32 / 255.0);
                    }
                    let f = &mut lienzo[y as usize * w + x as usize];
                    for k in 0..3 {
                        f[k] = (col[k] + f[k] * (1.0 - col[3])).clamp(0.0, 1.0);
                    }
                }
            }
        }
    }
    let dir = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("vantel-fotos"));
    let _ = std::fs::create_dir_all(&dir);
    let mut b: Vec<u8> = b"BM".to_vec();
    b.extend(((54 + w * h * 4) as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as i32).to_le_bytes());
    b.extend((-(h as i32)).to_le_bytes());
    b.extend([1, 0, 32, 0]);
    b.extend([0; 24]);
    for p in &lienzo {
        b.extend([p[2], p[1], p[0], 1.0].map(|v| (v * 255.0).round() as u8));
    }
    std::fs::write(dir.join(format!("{nombre}.bmp")), b).unwrap();
}

#[test]
fn piezas() {
    use crate::kit;
    for tema in crate::tema::TEMAS.iter().map(|t| t.id).chain(crate::temas_propios::incluidos().iter().map(|t| t.id)) {
        let (mut seg, mut on, mut q, mut v) = (1, true, String::new(), 0.4);
        foto(&format!("kit-{tema}"), 900, 560, tema, |ui| {
            kit::lienzo(ui);
            kit::panel_lateral(ui, "--musica", |ui| {
                kit::entrada(ui, "bajada", "Descargando", Some(3), true);
                kit::entrada(ui, "pausa", "En pausa", None, false);
                kit::entrada(ui, "musica", "Música", Some(128), false);
            });
            egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
                kit::titulo(ui, "Piezas de Vantel", "Una sola estética para todas las ventanas");
                ui.add_space(8.0);
                kit::caja(ui, |ui| {
                    kit::rotulo(ui, "Formato");
                    kit::segmentos(ui, &mut seg, &[(0, "ZIP"), (1, "7z"), (2, "tar.zst"), (3, "tar.gz")]);
                    kit::opcion(ui, "Abrir al terminar", "Muestra la carpeta cuando la descarga está lista.", |ui| {
                        kit::interruptor(ui, &mut on);
                    });
                    kit::buscar(ui, &mut q, "Buscar…", 240.0);
                });
                kit::caja(ui, |ui| {
                    kit::avance(ui, Some(0.62), kit::acento());
                    ui.horizontal(|ui| {
                        kit::boton_icono(ui, "anterior", "Anterior", false);
                        kit::boton_redondo(ui, "play", "Reproducir", 44.0);
                        kit::boton_icono(ui, "siguiente", "Siguiente", false);
                        if let Some((x, _)) = kit::linea(ui, v, 300.0, |_| String::new()) {
                            v = x;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    kit::primario(ui, "Crear", true);
                    kit::secundario(ui, "Cancelar", true);
                    kit::destructivo(ui, "Borrar", true);
                    kit::primario(ui, "Apagado", false);
                });
            });
        });
    }
}

#[test]
fn foto_descargas() {
    crate::descargas::foto("notched");
}

#[test]
fn foto_mail() {
    crate::mail::foto("notched");
}

#[test]
fn foto_musica() {
    crate::musica::foto("notched");
}

#[test]
fn foto_convertir() {
    crate::convertir::foto("notched");
}

#[test]
fn foto_tareas() {
    crate::tareas::foto("notched");
}

/// Ajustes, por partes: cada una es una prueba y corren a la vez.
macro_rules! foto_ajustes {
    ($($nombre:ident => $tema:literal, $parte:literal);* $(;)?) => {$(
        #[test]
        fn $nombre() {
            // Ajustes guarda solo los cambios: que nunca toque la configuracion de la persona.
            std::env::set_var("APPDATA", std::env::temp_dir().join("vantel-fotos-config"));
            crate::ajustes::foto_parte($tema, $parte);
        }
    )*};
}

foto_ajustes! {
    foto_ajustes_notched_0 => "notched", 0; foto_ajustes_notched_1 => "notched", 1; foto_ajustes_notched_2 => "notched", 2; foto_ajustes_notched_3 => "notched", 3;
    foto_ajustes_mapple_claro_0 => "mapple_claro", 0; foto_ajustes_mapple_claro_1 => "mapple_claro", 1; foto_ajustes_mapple_claro_2 => "mapple_claro", 2; foto_ajustes_mapple_claro_3 => "mapple_claro", 3;
    foto_ajustes_mapple_oscuro_0 => "mapple_oscuro", 0; foto_ajustes_mapple_oscuro_1 => "mapple_oscuro", 1; foto_ajustes_mapple_oscuro_2 => "mapple_oscuro", 2; foto_ajustes_mapple_oscuro_3 => "mapple_oscuro", 3;
    foto_ajustes_oscuro_0 => "premium_oscuro", 0; foto_ajustes_oscuro_1 => "premium_oscuro", 1; foto_ajustes_oscuro_2 => "premium_oscuro", 2; foto_ajustes_oscuro_3 => "premium_oscuro", 3;
    foto_ajustes_claro_0 => "premium_claro", 0; foto_ajustes_claro_1 => "premium_claro", 1; foto_ajustes_claro_2 => "premium_claro", 2; foto_ajustes_claro_3 => "premium_claro", 3;
}

#[test]
fn foto_mapple_mail_claro() {
    crate::mail::foto("mapple_claro");
}

#[test]
fn foto_mapple_mail_oscuro() {
    crate::mail::foto("mapple_oscuro");
}

/// Ningun simbolo de los textos sale como rectangulo.
#[test]
fn simbolos_con_dibujo() {
    let mut faltan: Vec<char> = Vec::new();
    foto("simbolos", 620, 60, "notched", |ui| {
        let id = egui::FontId::proportional(14.0);
        faltan = "⇧✓✔✕✘⚠↶↗▾☐♪⚙●■←↑→↓📁📎🔑…·×".chars().filter(|c| !ui.ctx().fonts_mut(|f| f.has_glyph(&id, *c))).collect();
        ui.label(egui::RichText::new("Windows + ⇧ Shift + S  ✓ Listo  ✔ ✘ ✕ ⚠ ← ↑ → ↓ ↗ ↶ ▾ ☐ ♪ ⚙ ● ■ 📁 📎 🔑").size(17.0));
    });
    assert!(faltan.is_empty(), "sin dibujo: {faltan:?}");
}

/// Vantel Dark y Vantel Light, los temas del Design System, en las ventanas principales. Una prueba por
/// ventana y tema: asi corren a la vez.
macro_rules! foto_premium {
    ($($nombre:ident => $ventana:path, $tema:literal);* $(;)?) => {$(
        #[test]
        fn $nombre() {
            std::env::set_var("APPDATA", std::env::temp_dir().join("vantel-fotos-config"));
            $ventana($tema);
        }
    )*};
}

foto_premium! {
    foto_premium_mail_oscuro => crate::mail::foto, "premium_oscuro";
    foto_premium_mail_claro => crate::mail::foto, "premium_claro";
    foto_premium_musica_oscuro => crate::musica::foto, "premium_oscuro";
    foto_premium_musica_claro => crate::musica::foto, "premium_claro";
    foto_premium_descargas_oscuro => crate::descargas::foto, "premium_oscuro";
    foto_premium_descargas_claro => crate::descargas::foto, "premium_claro";
    foto_premium_convertir_oscuro => crate::convertir::foto, "premium_oscuro";
    foto_premium_convertir_claro => crate::convertir::foto, "premium_claro";
    foto_premium_tareas_oscuro => crate::tareas::foto, "premium_oscuro";
    foto_premium_tareas_claro => crate::tareas::foto, "premium_claro";
}

/// Lo que se ve en cada app con temas de caracter distinto, repartido en pruebas que corren a la vez.
foto_premium! {
    foto_tema_musica_1 => en_varios_musica, "midnight graphite nord_oscuro";
    foto_tema_musica_2 => en_varios_musica, "dracula_oscuro catppuccin_claro solarized_claro";
    foto_tema_musica_3 => en_varios_musica, "contraste_claro bruto clasico fosforo";
    foto_tema_mail_1 => crate::mail::foto, "graphite"; foto_tema_mail_2 => crate::mail::foto, "catppuccin_claro";
    foto_tema_mail_3 => crate::mail::foto, "solarized_claro"; foto_tema_mail_4 => crate::mail::foto, "bruto";
    foto_tema_tareas_1 => en_varios_tareas, "midnight catppuccin_claro solarized_claro";
    foto_tema_tareas_2 => en_varios_tareas, "graphite dracula_oscuro bruto clasico";
    foto_tema_descargas => en_varios_descargas, "graphite dracula_oscuro catppuccin_claro solarized_claro bruto";
    foto_tema_convertir => en_varios_convertir, "graphite dracula_oscuro catppuccin_claro solarized_claro bruto";
    foto_tema_espacio => en_varios_espacio, "premium_oscuro premium_claro graphite catppuccin_claro bruto";
    foto_tema_desinstalador => en_varios_desinstalador, "premium_oscuro premium_claro graphite catppuccin_claro bruto";
    foto_tema_actualizador => en_varios_actualizador, "premium_oscuro premium_claro graphite catppuccin_claro bruto";
    foto_tema_propiedades => en_varios_propiedades, "premium_oscuro premium_claro graphite catppuccin_claro bruto";
    foto_tema_recorrido => en_varios_recorrido, "premium_oscuro graphite catppuccin_claro";
}

macro_rules! en_varios {
    ($($nombre:ident => $ventana:path);* $(;)?) => {$(
        #[cfg(test)]
        fn $nombre(temas: &str) {
            for t in temas.split(' ') {
                $ventana(t);
            }
        }
    )*};
}
en_varios! {
    en_varios_musica => crate::musica::foto; en_varios_tareas => crate::tareas::foto;
    en_varios_descargas => crate::descargas::foto; en_varios_convertir => crate::convertir::foto; en_varios_espacio => crate::espacio::foto;
    en_varios_desinstalador => crate::desinstalador::foto; en_varios_actualizador => crate::actualizador::foto;
    en_varios_propiedades => crate::propiedades::foto; en_varios_recorrido => crate::recorrido::foto;
}

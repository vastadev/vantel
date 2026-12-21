//! Imprimir un correo: se dibuja con el mismo pintor de la lectura en una hoja en memoria, se corta en
//! paginas por donde no haya texto y cada una va a la impresora con GDI.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Graphics::Gdi::{DeleteDC, GetDeviceCaps, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HORZRES, SRCCOPY, VERTRES};
use windows::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};

use super::fotos::Fotos;
use super::html::Doc;
use super::pintar_html::{Memoria, Pintor};
use crate::i18n::tr;
use crate::kit;

pub struct Hoja {
    pub asunto: String,
    pub lineas: Vec<String>,
    pub doc: Arc<Doc>,
    /// Imagenes que venian en el correo: (Content-ID, datos).
    pub dentro: Vec<(String, Vec<u8>)>,
    pub imagenes: bool,
}

/// La impresora que eligio la persona.
pub struct Impresora(isize);

/// La ventana de impresion de Windows.
pub fn elegir() -> Option<Impresora> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut pd = PRINTDLGEXW { lStructSize: std::mem::size_of::<PRINTDLGEXW>() as u32, hwndOwner: kit::mi_ventana()?, Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE, nCopies: 1, nStartPage: START_PAGE_GENERAL, ..Default::default() };
    unsafe {
        PrintDlgExW(&mut pd).ok()?;
    }
    (pd.dwResultAction == PD_RESULT_PRINT && !pd.hDC.is_invalid()).then_some(Impresora(pd.hDC.0 as isize))
}

/// Ancho de la hoja en puntos y cuanto se agranda para que la letra salga nitida.
const ANCHO: f32 = 720.0;
const ESCALA: f32 = 2.5;

impl Impresora {
    pub fn imprimir(&self, h: &Hoja, fuentes: egui::FontDefinitions) -> Result<usize, String> {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dc = HDC(self.0 as *mut _);
        let (aw, ah) = unsafe { (GetDeviceCaps(dc, HORZRES).max(1), GetDeviceCaps(dc, VERTRES).max(1)) };
        let l = dibujar(h, fuentes);
        // Un margen de 5 % por lado.
        let util = (aw as f32 * 0.9, ah as f32 * 0.92);
        let por_pagina = (l.w as f32 * util.1 / util.0) as usize;
        let cortes = cortar(&l, por_pagina);
        let nombre = HSTRING::from(if h.asunto.is_empty() { "Vantel Mail" } else { &h.asunto });
        let bien = unsafe {
            let info = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(nombre.as_ptr()), ..Default::default() };
            let mut bien = StartDocW(dc, &info) > 0;
            if bien {
                for (a, b) in &cortes {
                    let n = b - a;
                    let k = util.0 / l.w as f32;
                    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: l.w as i32, biHeight: -(n as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                    bien &= StartPage(dc) > 0;
                    bien &= StretchDIBits(dc, (aw as f32 * 0.05) as i32, (ah as f32 * 0.04) as i32, util.0 as i32, (n as f32 * k) as i32, 0, 0, l.w as i32, n as i32, Some(l.px[a * l.w..].as_ptr() as *const _), &bi, DIB_RGB_COLORS, SRCCOPY) != 0;
                    bien &= EndPage(dc) > 0;
                }
                EndDoc(dc);
            }
            let _ = DeleteDC(dc);
            bien
        };
        if bien { Ok(cortes.len()) } else { Err(tr("La impresora no aceptó el trabajo").into()) }
    }
}

struct Lienzo {
    w: usize,
    h: usize,
    /// BGRA de 32 bits, de arriba abajo.
    px: Vec<u32>,
}

/// Donde cortar cada pagina: la fila lisa mas cercana al final. Si no hay (una foto larga), en el final.
fn cortar(l: &Lienzo, alto: usize) -> Vec<(usize, usize)> {
    let lisa = |y: usize| {
        let f = &l.px[y * l.w..(y + 1) * l.w];
        f.iter().all(|p| *p == f[0])
    };
    let (mut v, mut a) = (Vec::new(), 0);
    let alto = alto.max(50);
    while l.h - a > alto {
        let b = (a + alto * 3 / 5..a + alto).rev().find(|y| lisa(*y)).unwrap_or(a + alto);
        v.push((a, b));
        a = b;
    }
    if a < l.h {
        v.push((a, l.h));
    }
    v
}

fn dibujar(h: &Hoja, fuentes: egui::FontDefinitions) -> Lienzo {
    let ctx = egui::Context::default();
    ctx.set_fonts(fuentes);
    ctx.set_visuals(egui::Visuals::light());
    let mut m = Memoria { citas: true, ..Default::default() };
    let mut fotos = Fotos::nuevas(&ctx, h.imagenes);
    let mut tex: HashMap<egui::TextureId, (usize, usize, Vec<[f32; 4]>)> = HashMap::new();
    let mut alto = 400.0;
    let t0 = Instant::now();
    let mut fin = None;
    for k in 0..2000 {
        let mut usado = 0.0;
        let mut entrada = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO, alto))), time: Some(k as f64 * 0.1), ..Default::default() };
        entrada.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ESCALA);
        let mut s = ctx.run_ui(entrada, |ui| {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(8)).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(if h.asunto.is_empty() { tr("(sin asunto)") } else { &h.asunto }).size(19.0).strong().color(Color32::BLACK)).wrap());
                for l in &h.lineas {
                    ui.add(egui::Label::new(RichText::new(l).size(12.0).color(Color32::from_gray(90))).wrap());
                }
                ui.separator();
                Pintor { m: &mut m, fotos: &mut fotos, papel: true, tocado: None, todo: true }.documento(ui, &h.doc);
                usado = ui.cursor().top() + 12.0;
            });
        });
        for (id, d) in std::mem::take(&mut s.textures_delta.set).into_iter().flat_map(|(id, v)| v.into_iter().map(move |d| (id, d))) {
            let egui::ImageData::Color(img) = &d.image;
            let px = img.pixels.iter().map(|c| c.to_array().map(|v| v as f32 / 255.0)).collect::<Vec<_>>();
            let [iw, ih] = img.size;
            match d.pos {
                None => drop(tex.insert(id, (iw, ih, px))),
                Some([x0, y0]) => {
                    if let Some(t) = tex.get_mut(&id) {
                        for y in 0..ih {
                            t.2[(y + y0) * t.0 + x0..][..iw].copy_from_slice(&px[y * iw..][..iw]);
                        }
                    }
                }
            }
        }
        for (cid, b) in &h.dentro {
            if fotos.falta(cid) {
                fotos.poner(cid, b.clone());
            }
        }
        // Un correo de cien paginas es un error, no una impresion.
        let nuevo = f32::clamp(usado, 60.0, 60_000.0);
        let quieto = (nuevo - alto).abs() < 1.0;
        alto = nuevo;
        if quieto && k > 4 && (!fotos.esperando() || t0.elapsed() > Duration::from_secs(20)) {
            fin = Some(ctx.tessellate(s.shapes, ESCALA));
            break;
        }
        if fotos.esperando() {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let (w, hh) = ((ANCHO * ESCALA) as usize, (alto * ESCALA) as usize);
    let mut l = vec![[1.0f32; 3]; w * hh];
    for p in fin.unwrap_or_default() {
        if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
            if let Some(t) = tex.get(&m.texture_id) {
                malla(&mut l, w, hh, m, t, p.clip_rect);
            }
        }
    }
    let px = l.iter().map(|c| { let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32; b(c[0]) << 16 | b(c[1]) << 8 | b(c[2]) }).collect();
    Lienzo { w, h: hh, px }
}

/// Rellena los triangulos de una malla de egui.
fn malla(l: &mut [[f32; 3]], w: usize, h: usize, m: &egui::Mesh, t: &(usize, usize, Vec<[f32; 4]>), clip: egui::Rect) {
    let (cx0, cy0, cx1, cy1) = ((clip.min.x * ESCALA).max(0.0), (clip.min.y * ESCALA).max(0.0), (clip.max.x * ESCALA).min(w as f32), (clip.max.y * ESCALA).min(h as f32));
    for tri in m.indices.chunks_exact(3) {
        let v = [0, 1, 2].map(|i| m.vertices[tri[i] as usize]);
        let q = v.map(|v| (v.pos.x * ESCALA, v.pos.y * ESCALA));
        let area = (q[1].0 - q[0].0) * (q[2].1 - q[0].1) - (q[2].0 - q[0].0) * (q[1].1 - q[0].1);
        if area.abs() < 1e-6 {
            continue;
        }
        let col = v.map(|v| v.color.to_array().map(|c| c as f32 / 255.0));
        let rango = |f: fn(&(f32, f32)) -> f32, a: f32, b: f32| (q.iter().map(f).fold(f32::MAX, f32::min).max(a).floor() as usize, q.iter().map(f).fold(0.0, f32::max).min(b).ceil().max(0.0) as usize);
        let ((x0, x1), (y0, y1)) = (rango(|p| p.0, cx0, cx1), rango(|p| p.1, cy0, cy1));
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                if px < cx0 || px > cx1 || py < cy0 || py > cy1 {
                    continue;
                }
                let e = |a: usize, b: usize| ((q[b].0 - q[a].0) * (py - q[a].1) - (q[b].1 - q[a].1) * (px - q[a].0)) / area;
                let k = [e(1, 2), e(2, 0), e(0, 1)];
                // Un borde compartido por dos triangulos se pinta una sola vez.
                if k.iter().any(|k| *k < 0.0) || (k[0] == 0.0 && area < 0.0) {
                    continue;
                }
                let mix = |f: &dyn Fn(usize) -> f32| f(0) * k[0] + f(1) * k[1] + f(2) * k[2];
                let (u, z) = (mix(&|i| v[i].uv.x) * t.0 as f32 - 0.5, mix(&|i| v[i].uv.y) * t.1 as f32 - 0.5);
                let (fx, fy) = (u - u.floor(), z - z.floor());
                let en = |dx: f32, dy: f32| t.2[(z.floor() + dy).clamp(0.0, t.1 as f32 - 1.0) as usize * t.0 + (u.floor() + dx).clamp(0.0, t.0 as f32 - 1.0) as usize];
                let (a, b, c, d) = (en(0.0, 0.0), en(1.0, 0.0), en(0.0, 1.0), en(1.0, 1.0));
                let tx = |i: usize| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
                let alfa = tx(3) * mix(&|i| col[i][3]);
                let f = &mut l[y * w + x];
                for i in 0..3 {
                    f[i] = tx(i) * mix(&|j| col[j][i]) + f[i] * (1.0 - alfa);
                }
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn paginas_sin_cortar_lineas() {
        let filas: String = (0..80).map(|i| format!("<p>Línea número {i} de un correo largo para imprimir.</p>")).collect();
        let h = Hoja { asunto: "Prueba".into(), lineas: vec!["De: Ana".into()], doc: Arc::new(super::super::html::leer(&filas)), dentro: vec![], imagenes: false };
        let l = dibujar(&h, egui::FontDefinitions::default());
        assert!(l.h > 4000 && l.px.iter().any(|p| *p != 0xffffff), "{}", l.h);
        let c = cortar(&l, 2400);
        assert!(c.len() >= 3 && c[0].0 == 0 && c.last().unwrap().1 == l.h && c.windows(2).all(|p| p[0].1 == p[1].0));
        for (_, b) in &c[..c.len() - 1] {
            assert!(l.px[b * l.w..(b + 1) * l.w].iter().all(|p| *p == l.px[b * l.w]), "corta en un renglon vacio");
        }
    }
}

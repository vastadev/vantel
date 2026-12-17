//! La firma: dibujada con el mouse, sacada de una foto o escrita con letra manuscrita, con un texto
//! opcional debajo (nombre, RUT, cargo). Se guarda para usarla de nuevo y se pone en cualquier PDF
//! como un objeto que se puede mover.
//!
//! Es la firma a mano, no un certificado digital. Se guarda solo en este equipo y cifrada con la
//! cuenta de Windows (DPAPI): copiar el archivo a otro lado no sirve de nada.

use super::*;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Firma {
    pub nombre: String,
    /// Trazos; el ancho de toda la firma es 1 y el alto, `alto`.
    pub trazos: Vec<Vec<[f32; 2]>>,
    pub alto: f32,
    pub color: [u8; 3],
    pub grosor: f32,
    /// Foto, letra o firma con texto: va como imagen con transparencia.
    #[serde(default)]
    pub imagen: Option<Imagen>,
}

/// Pixeles BGRA (sin premultiplicar).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Imagen {
    pub w: u32,
    pub h: u32,
    #[serde(with = "en_base64")]
    pub datos: Vec<u8>,
}

mod en_base64 {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(v))
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<u8>, D::Error> {
        STANDARD.decode(String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Modo {
    Dibujo,
    Foto,
    Texto,
}

pub struct Foto {
    original: Imagen,
    /// Como se va a usar (sin el papel, recortada) y su mapa para mostrarla.
    lista: Imagen,
    mapa: Option<ID2D1Bitmap1>,
}

/// Recuadro para hacer una firma.
pub struct Lienzo {
    modo: Modo,
    /// En pixeles de la ventana, desde la esquina del lienzo.
    trazos: Vec<Vec<[f32; 2]>>,
    apretado: bool,
    azul: bool,
    foto: Option<Foto>,
    sin_fondo: bool,
    escrito: Campo,
    debajo: Campo,
    letra: usize,
    /// Campo que recibe el teclado: 0 ninguno, 1 la firma escrita, 2 el texto de debajo.
    foco: u8,
}

const AZUL: [u8; 3] = [18, 52, 140];
const NEGRO: [u8; 3] = [15, 15, 18];
const LETRAS: [&str; 4] = ["Segoe Script", "Ink Free", "Segoe Print", "Gabriola"];
/// Lienzo y grosor del trazo (logicos).
const ANCHO: f32 = 560.0;
const ALTO: f32 = 220.0;
const GROSOR: f32 = 2.6;
/// Lo mas grande que entra la firma en la pagina (puntos).
const MAX_W: f32 = 170.0;
const MAX_H: f32 = 100.0;

// ---------------------------------------------------------------------------------------------
// Guardadas
// ---------------------------------------------------------------------------------------------

fn archivo() -> PathBuf {
    crate::config::carpeta().join("pdf_firmas.dat")
}

fn dpapi(datos: &[u8], cifrar: bool) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    unsafe {
        let ent = CRYPT_INTEGER_BLOB { cbData: datos.len() as u32, pbData: datos.as_ptr() as *mut u8 };
        let mut sal = CRYPT_INTEGER_BLOB::default();
        let r = if cifrar { CryptProtectData(&ent, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sal) } else { CryptUnprotectData(&ent, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut sal) };
        r.ok()?;
        let v = std::slice::from_raw_parts(sal.pbData, sal.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(sal.pbData as *mut _));
        Some(v)
    }
}

pub fn guardadas() -> Vec<Firma> {
    std::fs::read(archivo()).ok().and_then(|b| dpapi(&b, false)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn guardar_todas(v: &[Firma]) -> bool {
    serde_json::to_vec(v).ok().and_then(|b| dpapi(&b, true)).is_some_and(|b| motor::escribir(&archivo(), &b).is_ok())
}

/// Lleva los trazos a un cuadro de ancho 1, sin los bordes vacios: (trazos, alto, grosor).
pub fn ajustar(trazos: &[Vec<[f32; 2]>], grosor: f32) -> Option<(Vec<Vec<[f32; 2]>>, f32, f32)> {
    let ps = || trazos.iter().flatten();
    let lim = |k: usize| (ps().map(|p| p[k]).fold(f32::MAX, f32::min), ps().map(|p| p[k]).fold(f32::MIN, f32::max));
    let ((x0, x1), (y0, y1)) = (lim(0), lim(1));
    if x1 - x0 < 12.0 && y1 - y0 < 12.0 {
        return None;
    }
    let w = (x1 - x0).max(1.0);
    Some((trazos.iter().map(|t| t.iter().map(|p| [(p[0] - x0) / w, (p[1] - y0) / w]).collect()).collect(), (y1 - y0) / w, grosor / w))
}

// ---------------------------------------------------------------------------------------------
// Fotos
// ---------------------------------------------------------------------------------------------

impl Imagen {
    fn girar(&self) -> Imagen {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut datos = vec![0; self.datos.len()];
        for y in 0..h {
            for x in 0..w {
                let (o, d) = ((y * w + x) * 4, (x * h + h - 1 - y) * 4);
                datos[d..d + 4].copy_from_slice(&self.datos[o..o + 4]);
            }
        }
        Imagen { w: self.h, h: self.w, datos }
    }

    /// Solo la parte con tinta. Una motita suelta no cuenta: hacen falta varias en la fila.
    fn recortar(&self) -> Option<Imagen> {
        let (w, h) = (self.w as usize, self.h as usize);
        let (mut cols, mut filas) = (vec![0u32; w], vec![0u32; h]);
        for y in 0..h {
            for x in 0..w {
                if self.datos[(y * w + x) * 4 + 3] > 60 {
                    cols[x] += 1;
                    filas[y] += 1;
                }
            }
        }
        let lim = |v: &[u32]| Some((v.iter().position(|n| *n >= 2)?, v.iter().rposition(|n| *n >= 2)? + 1));
        let ((x0, x1), (y0, y1)) = (lim(&cols)?, lim(&filas)?);
        let datos = (y0..y1).flat_map(|y| self.datos[(y * w + x0) * 4..(y * w + x1) * 4].iter().copied()).collect();
        Some(Imagen { w: (x1 - x0) as u32, h: (y1 - y0) as u32, datos })
    }

    /// Deja transparente el papel de una foto y conserva la tinta. Compara cada punto con el papel
    /// que tiene alrededor, asi las sombras y la luz despareja no dejan manchas.
    pub fn sin_papel(&self) -> Imagen {
        let (w, h) = (self.w as usize, self.h as usize);
        let total = w * h;
        // Ya venia con transparencia (un PNG recortado): no se toca.
        if self.datos.chunks_exact(4).filter(|p| p[3] < 250).count() * 20 > total {
            return self.clone();
        }
        let luz = |i: usize| {
            let p = &self.datos[i * 4..i * 4 + 4];
            0.114 * p[0] as f32 + 0.587 * p[1] as f32 + 0.299 * p[2] as f32
        };
        // El papel, por bloques: la luz del 15 % mas claro.
        let lado = (w.max(h) / 14).max(8);
        let (bw, bh) = (w.div_ceil(lado), h.div_ceil(lado));
        let mut papel = vec![255.0f32; bw * bh];
        for by in 0..bh {
            for bx in 0..bw {
                let mut v: Vec<f32> = (by * lado..((by + 1) * lado).min(h)).step_by(2).flat_map(|y| (bx * lado..((bx + 1) * lado).min(w)).step_by(2).map(move |x| y * w + x)).map(luz).collect();
                v.sort_by(f32::total_cmp);
                papel[by * bw + bx] = v.get(v.len() * 85 / 100).copied().unwrap_or(255.0).max(20.0);
            }
        }
        let en = |x: usize, y: usize| {
            let (fx, fy) = (((x as f32 + 0.5) / lado as f32 - 0.5).clamp(0.0, bw as f32 - 1.0), ((y as f32 + 0.5) / lado as f32 - 0.5).clamp(0.0, bh as f32 - 1.0));
            let (x0, y0) = (fx as usize, fy as usize);
            let (x1, y1) = ((x0 + 1).min(bw - 1), (y0 + 1).min(bh - 1));
            let (a, b) = (fx - x0 as f32, fy - y0 as f32);
            (papel[y0 * bw + x0] * (1.0 - a) + papel[y0 * bw + x1] * a) * (1.0 - b) + (papel[y1 * bw + x0] * (1.0 - a) + papel[y1 * bw + x1] * a) * b
        };
        let mut datos = vec![0u8; total * 4];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let p = en(x, y);
                let a = ((0.84 - luz(i) / p) / 0.30).clamp(0.0, 1.0);
                if a <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    // Se le quita al borde lo que tenia de papel.
                    datos[i * 4 + c] = ((self.datos[i * 4 + c] as f32 - p * (1.0 - a)) / a).clamp(0.0, 255.0) as u8;
                }
                datos[i * 4 + 3] = (a * 255.0) as u8;
            }
        }
        Imagen { w: self.w, h: self.h, datos }
    }

    fn premultiplicada(&self) -> Vec<u8> {
        self.datos.chunks_exact(4).flat_map(|p| { let m = |c: u8| (c as u32 * p[3] as u32 / 255) as u8; [m(p[0]), m(p[1]), m(p[2]), p[3]] }).collect()
    }

    fn de_premultiplicada(w: u32, h: u32, b: &[u8]) -> Imagen {
        let datos = b.chunks_exact(4).flat_map(|p| { let m = |c: u8| if p[3] == 0 { 0 } else { (c as u32 * 255 / p[3] as u32).min(255) as u8 }; [m(p[0]), m(p[1]), m(p[2]), p[3]] }).collect();
        Imagen { w, h, datos }
    }

    fn leer(ruta: &Path) -> Option<Imagen> {
        unsafe {
            let f = crate::portapapeles::wic()?;
            let s = crate::portapapeles::decodificar(&f, &ruta.to_string_lossy(), 1400)?;
            let (mut w, mut h) = (0, 0);
            s.GetSize(&mut w, &mut h).ok()?;
            let mut b = vec![0u8; (w * h * 4) as usize];
            s.CopyPixels(std::ptr::null(), w * 4, &mut b).ok()?;
            Some(Self::de_premultiplicada(w, h, &b))
        }
    }
}

/// Rehace la foto lista para usar (al elegirla, girarla o cambiar si se quita el papel).
fn preparar_foto(v: &mut Visor, original: Imagen) -> bool {
    let dc = v.surface.as_ref().map(|s| s.dc.clone());
    let Some(l) = v.lienzo.as_mut() else { return false };
    let lista = if l.sin_fondo { original.sin_papel().recortar() } else { Some(original.clone()) };
    let Some(lista) = lista else { return false };
    let mapa = dc.and_then(|dc| render::bitmap_bgra(&dc, lista.w, lista.h, &lista.premultiplicada()));
    l.foto = Some(Foto { original, lista, mapa });
    true
}

fn elegir_foto() {
    let h = con(|v| v.hwnd).unwrap_or_default();
    let carpeta = std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Pictures")).filter(|p| p.is_dir());
    let Some(Some(r)) = crate::explorador::elegir(h, false, carpeta, None) else { return };
    let ok = match Imagen::leer(&r) {
        Some(i) => con(|v| preparar_foto(v, i)).unwrap_or(false),
        None => false,
    };
    if !ok {
        con(|v| avisar(v, crate::i18n::tr("No se encontró una firma en esa imagen").into()));
    }
}

// ---------------------------------------------------------------------------------------------
// Menu y acciones
// ---------------------------------------------------------------------------------------------

/// Menu del boton Firma: las guardadas, crear una y borrar.
pub fn menu(hwnd: HWND, pt: POINT) {
    let tr = crate::i18n::tr;
    let v = guardadas();
    let r = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, f) in v.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, 100 + i, &HSTRING::from(crate::i18n::fmt("Poner «{}»", &[&f.nombre])));
        }
        if !v.is_empty() {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        }
        for (id, t) in [(1, crate::i18n::tr("Dibujar una firma…")), (2, crate::i18n::tr("Usar una foto de mi firma…")), (3, crate::i18n::tr("Escribir una firma…"))] {
            let _ = AppendMenuW(m, MF_STRING, id, &HSTRING::from(tr(t)));
        }
        if let (false, Ok(b)) = (v.is_empty(), CreatePopupMenu()) {
            for (i, f) in v.iter().enumerate() {
                let _ = AppendMenuW(b, MF_STRING, 1000 + i, &HSTRING::from(f.nombre.as_str()));
            }
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(m, MF_POPUP, b.0 as usize, &HSTRING::from(tr("Borrar una guardada")));
        }
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        r.0 as usize
    };
    match r {
        1..=3 => {
            let modo = [Modo::Dibujo, Modo::Foto, Modo::Texto][r - 1];
            con(|v| {
                v.lienzo = Some(Lienzo { modo, trazos: Vec::new(), apretado: false, azul: true, foto: None, sin_fondo: true, escrito: Campo::default(), debajo: Campo::default(), letra: 0, foco: (modo == Modo::Texto) as u8 });
            });
            pintar();
            if modo == Modo::Foto {
                elegir_foto();
                pintar();
            }
        }
        100..=999 => {
            if let Some(f) = v.get(r - 100) {
                poner(f.clone());
            }
        }
        n if n >= 1000 && n - 1000 < v.len() => {
            let t = crate::i18n::fmt("¿Borrar «{}»? No cambia los PDF donde ya la pusiste.", &[&v[n - 1000].nombre]);
            if unsafe { MessageBoxW(hwnd, &HSTRING::from(t), crate::i18n::w("Vantel PDF"), MB_OKCANCEL | MB_ICONQUESTION) } == IDOK {
                let mut v = v;
                v.remove(n - 1000);
                guardar_todas(&v);
            }
        }
        _ => {}
    }
}

/// Pone la firma en el centro de lo que se ve, elegida y lista para moverla.
fn poner(f: Firma) {
    con(|v| {
        if !matches!(v.estado, Estado::Listo) {
            return;
        }
        let a = area(v);
        let (cx, cy) = ((a.left + a.right) / 2.0, (a.top + a.bottom) / 2.0);
        let (pag, x, y) = navegar::en_pagina(v, cx, cy).unwrap_or((pagina_actual(v), 0.5, 0.5));
        let ancho = MAX_W.min(MAX_H / f.alto.max(0.01));
        v.editando = true;
        v.cambios = true;
        avisar(v, crate::i18n::tr("Arrastra la firma a su lugar; la esquina le cambia el tamaño.").into());
        let _ = v.tx.send(Pedido::Operar(motor::Op::Firmar { pag, x, y, ancho, firma: f }));
    });
    pintar();
}

// ---------------------------------------------------------------------------------------------
// Componer: lo que se ve en el recuadro, como una sola firma
// ---------------------------------------------------------------------------------------------

fn tinta(c: [u8; 3]) -> D2D1_COLOR_F {
    rgba(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0)
}

fn trazar(dc: &ID2D1DeviceContext, trazos: &[Vec<[f32; 2]>], x: f32, y: f32, k: f32, g: f32, c: D2D1_COLOR_F) {
    let Ok(b) = render::pincel(dc, &c) else { return };
    let p = |q: &[f32; 2]| D2D_POINT_2F { x: x + q[0] * k, y: y + q[1] * k };
    unsafe {
        for t in trazos {
            for s in t.windows(2) {
                dc.DrawLine(p(&s[0]), p(&s[1]), &b, g, None);
            }
            for q in t {
                dc.FillEllipse(&D2D1_ELLIPSE { point: p(q), radiusX: g / 2.0, radiusY: g / 2.0 }, &b);
            }
        }
    }
}

/// Dibuja en un mapa aparte y devuelve sus pixeles.
fn a_imagen(dc: &ID2D1DeviceContext, w: u32, h: u32, dibujar: impl FnOnce(&ID2D1DeviceContext)) -> Option<Imagen> {
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    unsafe {
        let mapa = |op: D2D1_BITMAP_OPTIONS| {
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: op, colorContext: std::mem::ManuallyDrop::new(None) };
            dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props).ok()
        };
        let (b, lectura) = (mapa(D2D1_BITMAP_OPTIONS_TARGET)?, mapa(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?);
        let antes = dc.GetTarget().ok();
        dc.SetTarget(&b);
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dibujar(dc);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_DEFAULT);
        let r = dc.EndDraw(None, None);
        dc.SetTarget(antes.as_ref());
        r.ok()?;
        lectura.CopyFromBitmap(None, &b, None).ok()?;
        let m = lectura.Map(D2D1_MAP_OPTIONS_READ).ok()?;
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            v.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4));
        }
        let _ = lectura.Unmap();
        Some(Imagen::de_premultiplicada(w, h, &v))
    }
}

/// Firma con lo que hay en el recuadro (sin nombre). None = todavia no hay nada.
fn componer(v: &Visor, l: &Lienzo) -> Option<Firma> {
    let color = if l.azul { AZUL } else { NEGRO };
    let debajo = l.debajo.texto.trim();
    let dibujo = if l.modo == Modo::Dibujo { Some(ajustar(&l.trazos, GROSOR * v.dpi)?) } else { None };
    // Dibujada y sin texto: queda como trazo, nitida a cualquier tamano.
    if let (Some((trazos, alto, grosor)), true) = (&dibujo, debajo.is_empty()) {
        return Some(Firma { nombre: String::new(), trazos: trazos.clone(), alto: *alto, color, grosor: *grosor, imagen: None });
    }
    let dc = v.surface.as_ref()?.dc.clone();
    // Medidas en una hoja de 300 de ancho, a 3 pixeles por unidad.
    const K: f32 = 3.0;
    let cabe = |w: f32, h: f32| { let e = (300.0 / w).min(130.0 / h); (w * e, h * e) };
    let letra = |nombre: &str, t: f32| render::text_format(&v.gpu.dwrite, nombre, t * K, false).ok();
    let escrito = l.escrito.texto.trim();
    let mut cuerpo_letra = None;
    let (cw, ch) = match l.modo {
        Modo::Dibujo => cabe(1.0, dibujo.as_ref()?.1.max(0.05)),
        Modo::Foto => l.foto.as_ref().map(|f| cabe(f.lista.w as f32, f.lista.h as f32))?,
        Modo::Texto => {
            if escrito.is_empty() {
                return None;
            }
            let n = LETRAS[l.letra % LETRAS.len()];
            let w = render::medir(&v.gpu.dwrite, &letra(n, 54.0)?, escrito) / K;
            let t = 54.0 * (290.0 / w.max(1.0)).min(1.0);
            cuerpo_letra = letra(n, t);
            (w * t / 54.0 + 20.0, t * 2.0)
        }
    };
    let f_abajo = letra("Segoe UI", 15.0)?;
    let tw = if debajo.is_empty() { 0.0 } else { render::medir(&v.gpu.dwrite, &f_abajo, debajo) / K + 6.0 };
    let (w, h) = (cw.max(tw) + 12.0, ch + 12.0 + if debajo.is_empty() { 0.0 } else { 24.0 });
    let img = a_imagen(&dc, ((w * K) as u32).clamp(1, 4000), ((h * K) as u32).max(1), |dc| {
        let (x, y) = ((w - cw) / 2.0 * K, 6.0 * K);
        match l.modo {
            Modo::Dibujo => {
                if let Some((t, _, g)) = &dibujo {
                    trazar(dc, t, x, y, cw * K, (g * cw * K).max(2.0), tinta(color));
                }
            }
            Modo::Foto => {
                if let Some(m) = l.foto.as_ref().and_then(|f| f.mapa.as_ref()) {
                    unsafe { dc.DrawBitmap(m, Some(&rect(x, y, x + cw * K, y + ch * K)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
                }
            }
            Modo::Texto => {
                if let Some(f) = &cuerpo_letra {
                    render::draw_text(dc, f, escrito, rect(0.0, y, w * K, y + ch * K), tinta(color), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
        }
        if !debajo.is_empty() {
            render::draw_text(dc, &f_abajo, debajo, rect(0.0, (h - 26.0) * K, w * K, (h - 2.0) * K), tinta(NEGRO), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    })?
    .recortar()?;
    Some(Firma { nombre: String::new(), trazos: Vec::new(), alto: img.h as f32 / img.w as f32, color, grosor: 0.0, imagen: Some(img) })
}

// ---------------------------------------------------------------------------------------------
// Recuadro
// ---------------------------------------------------------------------------------------------

/// Donde va el lienzo en la ventana.
fn caja_lienzo(v: &Visor) -> D2D_RECT_F {
    let (w, h) = tam(v.hwnd);
    let d = v.dpi;
    let an = (ANCHO * d).min(w - 60.0 * d);
    let al = (ALTO * d).min(h - 240.0 * d).max(80.0 * d);
    let (x, y) = ((w - an) / 2.0, (h - al) / 2.0 - 24.0 * d);
    rect(x, y, x + an, y + al)
}

/// Clic en algo del recuadro.
pub fn clic(z: &Zona) {
    match z {
        Zona::FirmaFoto => elegir_foto(),
        Zona::FirmaCancelar => {
            con(|v| v.lienzo = None);
        }
        Zona::FirmaGuardar => aceptar(),
        Zona::FirmaGirar => {
            con(|v| {
                if let Some(o) = v.lienzo.as_ref().and_then(|l| l.foto.as_ref()).map(|f| f.original.girar()) {
                    preparar_foto(v, o);
                }
            });
        }
        Zona::FirmaFondo => {
            con(|v| {
                let Some(l) = v.lienzo.as_mut() else { return };
                l.sin_fondo = !l.sin_fondo;
                if let Some(o) = l.foto.as_ref().map(|f| f.original.clone()) {
                    preparar_foto(v, o);
                }
            });
        }
        _ => {
            con(|v| {
                let Some(l) = v.lienzo.as_mut() else { return };
                match z {
                    Zona::FirmaModo(m) => {
                        l.modo = [Modo::Dibujo, Modo::Foto, Modo::Texto][*m as usize % 3];
                        l.foco = (l.modo == Modo::Texto) as u8;
                    }
                    Zona::FirmaColor => l.azul = !l.azul,
                    Zona::FirmaLimpiar => l.trazos.clear(),
                    Zona::FirmaLetra => l.letra = (l.letra + 1) % LETRAS.len(),
                    Zona::FirmaCampo(n) => l.foco = *n,
                    _ => {}
                }
            });
        }
    }
    pintar();
}

pub fn aceptar() {
    let Some(f) = con(|v| v.lienzo.as_ref().and_then(|l| componer(v, l))).flatten() else {
        con(|v| {
            let t = match v.lienzo.as_ref().map(|l| l.modo) {
                Some(Modo::Foto) => crate::i18n::tr("Primero elige la foto de tu firma"),
                Some(Modo::Texto) => crate::i18n::tr("Primero escribe tu firma"),
                _ => crate::i18n::tr("Primero dibuja tu firma en el recuadro"),
            };
            avisar(v, crate::i18n::tr(t).into());
        });
        return;
    };
    let mut v = guardadas();
    // El primer numero libre (pudo borrarse alguna).
    let nombre = (1..).map(|n| crate::i18n::fmt("Firma {}", &[&n])).find(|n| v.iter().all(|f| f.nombre != *n)).unwrap_or_default();
    let f = Firma { nombre, ..f };
    v.push(f.clone());
    let ok = guardar_todas(&v);
    con(|v| v.lienzo = None);
    poner(f);
    if !ok {
        con(|v| avisar(v, crate::i18n::tr("La firma no se pudo guardar para otra vez").into()));
    }
}

fn campo_activo(l: &mut Lienzo) -> Option<&mut Campo> {
    match l.foco {
        1 if l.modo == Modo::Texto => Some(&mut l.escrito),
        2 => Some(&mut l.debajo),
        _ => None,
    }
}

pub fn caracter(c: u32) {
    con(|v| {
        if let Some(k) = v.lienzo.as_mut().and_then(campo_activo) {
            if k.texto.chars().count() < 120 || c < 32 || c == 127 {
                k.caracter(c);
            }
        }
        v.cursor_vis = true;
    });
}

pub fn tecla(vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
    match vk {
        VK_ESCAPE => return clic(&Zona::FirmaCancelar),
        VK_RETURN => return clic(&Zona::FirmaGuardar),
        _ => {}
    }
    con(|v| {
        let h = v.hwnd;
        let Some(l) = v.lienzo.as_mut() else { return };
        match campo_activo(l) {
            Some(k) => {
                k.tecla(vk, ctrl, shift, h);
            }
            None if ctrl && vk == VK_Z => {
                l.trazos.pop();
            }
            None => {}
        }
        v.cursor_vis = true;
    });
    pintar();
}

/// Mouse en el lienzo. `fase`: 0 aprieta, 1 mueve, 2 suelta. true = lo uso.
pub fn mouse(x: f32, y: f32, fase: u8) -> bool {
    con(|v| {
        let r = caja_lienzo(v);
        let Some(l) = v.lienzo.as_mut().filter(|l| l.modo == Modo::Dibujo) else { return false };
        let p = [(x.clamp(r.left, r.right) - r.left), (y.clamp(r.top, r.bottom) - r.top)];
        match fase {
            0 if x >= r.left && x < r.right && y >= r.top && y < r.bottom => {
                l.apretado = true;
                l.foco = 0;
                l.trazos.push(vec![p]);
                true
            }
            1 if l.apretado => {
                if let Some(t) = l.trazos.last_mut() {
                    if t.last().is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1.5) {
                        t.push(p);
                    }
                }
                true
            }
            2 => std::mem::take(&mut l.apretado),
            _ => false,
        }
    })
    .unwrap_or(false)
}

/// El recuadro, encima de todo. Devuelve sus zonas, que reemplazan a las demas.
pub fn dibujar(dc: &ID2D1DeviceContext, v: &Visor, f: &Option<IDWriteTextFormat>, acento: D2D1_COLOR_F) -> Option<Vec<(Zona, D2D_RECT_F)>> {
    let l = v.lienzo.as_ref()?;
    let tr = crate::i18n::tr;
    let (w, h) = tam(v.hwnd);
    let px = |x: f32| x * v.dpi;
    let r = caja_lienzo(v);
    let blanco = |a: f32| rgba(1.0, 1.0, 1.0, a);
    let texto = |t: &str, q: D2D_RECT_F, c: D2D1_COLOR_F, al: DWRITE_TEXT_ALIGNMENT| {
        if let Some(f) = f.as_ref() {
            render::draw_text(dc, f, t, q, c, al);
        }
    };
    let zonas = RefCell::new(Vec::new());
    let boton = |z: Zona, t: &str, q: D2D_RECT_F, fondo: D2D1_COLOR_F| {
        caja(dc, q, px(8.0), fondo);
        if v.hover.as_ref() == Some(&z) {
            caja(dc, q, px(8.0), blanco(0.12));
        }
        texto(t, q, blanco(0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        zonas.borrow_mut().push((z, q));
    };
    let gris = blanco(0.10);
    caja(dc, rect(0.0, 0.0, w, h), 0.0, rgba(0.0, 0.0, 0.0, 0.55));
    caja(dc, rect(r.left - px(16.0), r.top - px(56.0), r.right + px(16.0), r.bottom + px(106.0)), px(14.0), rgba(0.13, 0.13, 0.15, 1.0));
    // Arriba, las tres formas de hacerla.
    let an = (r.right - r.left - px(16.0)) / 3.0;
    for (i, t) in [crate::i18n::tr("Dibujar"), crate::i18n::tr("Usar una foto"), crate::i18n::tr("Escribir")].iter().enumerate() {
        let x = r.left + i as f32 * (an + px(8.0));
        let este = l.modo as usize == i;
        boton(Zona::FirmaModo(i as u8), tr(t), rect(x, r.top - px(44.0), x + an, r.top - px(12.0)), if este { con_a(acento, 0.55) } else { gris });
    }
    caja(dc, r, px(8.0), blanco(1.0));
    let c = tinta(if l.azul { AZUL } else { NEGRO });
    let apagado = rgba(0.0, 0.0, 0.0, 0.4);
    let oscuro = rgba(0.08, 0.08, 0.1, 1.0);
    let debajo = l.debajo.texto.trim();
    // El texto de debajo ocupa la franja de abajo del lienzo.
    let fin = if debajo.is_empty() { r.bottom - px(10.0) } else { r.bottom - px(34.0) };
    match l.modo {
        Modo::Dibujo => {
            if l.trazos.is_empty() {
                texto(tr("Dibuja aquí tu firma con el mouse"), r, apagado, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            trazar(dc, &l.trazos, r.left, r.top, 1.0, px(GROSOR), c);
        }
        Modo::Foto => match l.foto.as_ref().and_then(|f| f.mapa.as_ref()) {
            Some(m) => {
                let s = unsafe { m.GetSize() };
                let (aw, ah) = (r.right - r.left - px(40.0), fin - r.top - px(12.0));
                let e = (aw / s.width).min(ah / s.height);
                let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + px(12.0) + fin) / 2.0);
                let q = rect(cx - s.width * e / 2.0, cy - s.height * e / 2.0, cx + s.width * e / 2.0, cy + s.height * e / 2.0);
                unsafe { dc.DrawBitmap(m, Some(&q), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
            }
            None => texto(tr("Elige una foto de tu firma en papel blanco"), r, apagado, DWRITE_TEXT_ALIGNMENT_CENTER),
        },
        Modo::Texto => {
            let q = rect(r.left + px(12.0), r.top + px(10.0), r.right - px(12.0), r.top + px(42.0));
            caja(dc, q, px(6.0), rgba(0.0, 0.0, 0.0, 0.06));
            if l.escrito.texto.is_empty() {
                texto(tr("Escribe tu nombre"), rect(q.left + px(8.0), q.top, q.right, q.bottom), apagado, DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            campo_de(dc, v, &l.escrito, l.foco == 1 && v.cursor_vis, f, q, oscuro, acento);
            zonas.borrow_mut().push((Zona::FirmaCampo(1), q));
            let n = LETRAS[l.letra % LETRAS.len()];
            let t = l.escrito.texto.trim();
            let aw = r.right - r.left - px(40.0);
            let t0 = px(56.0);
            if let Some(g) = render::text_format(&v.gpu.dwrite, n, t0, false).ok().filter(|_| !t.is_empty()) {
                let e = (aw / render::medir(&v.gpu.dwrite, &g, t).max(1.0)).min(1.0);
                if let Ok(g) = render::text_format(&v.gpu.dwrite, n, t0 * e, false) {
                    render::draw_text(dc, &g, t, rect(r.left, q.bottom, r.right, fin), c, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
        }
    }
    texto(debajo, rect(r.left, r.bottom - px(34.0), r.right, r.bottom - px(6.0)), oscuro, DWRITE_TEXT_ALIGNMENT_CENTER);
    // Texto de debajo.
    let q = rect(r.left, r.bottom + px(12.0), r.right, r.bottom + px(44.0));
    caja(dc, q, px(8.0), blanco(if l.foco == 2 { 0.14 } else { 0.07 }));
    if l.debajo.texto.is_empty() {
        texto(tr("Texto debajo (opcional): nombre, RUT, cargo…"), rect(q.left + px(8.0), q.top, q.right, q.bottom), blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    campo_de(dc, v, &l.debajo, l.foco == 2 && v.cursor_vis, f, q, blanco(0.95), acento);
    zonas.borrow_mut().push((Zona::FirmaCampo(2), q));
    // Botones.
    let (y0, y1) = (r.bottom + px(56.0), r.bottom + px(88.0));
    let en = |x0: f32, an: f32| rect(r.left + px(x0), y0, r.left + px(x0 + an), y1);
    let color = if l.azul { tr("Tinta azul") } else { tr("Tinta negra") };
    match l.modo {
        Modo::Dibujo => {
            boton(Zona::FirmaColor, color, en(0.0, 100.0), c);
            boton(Zona::FirmaLimpiar, tr("Limpiar"), en(108.0, 84.0), gris);
        }
        Modo::Foto => {
            boton(Zona::FirmaFoto, tr("Elegir foto…"), en(0.0, 104.0), gris);
            boton(Zona::FirmaGirar, tr("Girar"), en(110.0, 62.0), gris);
            boton(Zona::FirmaFondo, tr("Quitar papel"), en(178.0, 108.0), if l.sin_fondo { con_a(acento, 0.55) } else { gris });
        }
        Modo::Texto => {
            boton(Zona::FirmaColor, color, en(0.0, 100.0), c);
            boton(Zona::FirmaLetra, tr("Cambiar letra"), en(108.0, 112.0), gris);
        }
    }
    boton(Zona::FirmaCancelar, tr("Cancelar"), rect(r.right - px(224.0), y0, r.right - px(144.0), y1), gris);
    boton(Zona::FirmaGuardar, tr("Guardar y poner"), rect(r.right - px(136.0), y0, r.right, y1), rgba(0.16, 0.6, 0.34, 1.0));
    Some(zonas.into_inner())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_firma_se_recorta_y_se_cifra() {
        let (t, alto, g) = ajustar(&[vec![[50.0, 20.0], [250.0, 120.0]]], 2.0).unwrap();
        assert_eq!(t, vec![vec![[0.0, 0.0], [1.0, 0.5]]]);
        assert_eq!((alto, g), (0.5, 0.01));
        // Un punto suelto no es una firma.
        assert!(ajustar(&[vec![[50.0, 20.0], [52.0, 21.0]]], 2.0).is_none());
        let c = dpapi(b"trazos", true).unwrap();
        assert!(!c.windows(6).any(|w| w == b"trazos"));
        assert_eq!(dpapi(&c, false).unwrap(), b"trazos");
    }

    #[test]
    fn la_foto_pierde_el_papel_y_conserva_la_tinta() {
        // Papel con una sombra fuerte de lado a lado y una raya de tinta azul.
        let (w, h) = (400u32, 200u32);
        let tinta = |x: u32, y: u32| (100..300).contains(&x) && (95..101).contains(&y);
        let datos = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let p = 245.0 - 120.0 * x as f32 / w as f32;
                let k = |c: f32| (p * c) as u8;
                if tinta(x, y) { [k(0.55), k(0.2), k(0.1), 255] } else { [k(1.0), k(1.0), k(1.0), 255] }
            })
            .collect();
        let i = Imagen { w, h, datos };
        let s = i.sin_papel();
        let alfa = |x: usize, y: usize| s.datos[(y * w as usize + x) * 4 + 3];
        for (x, y) in [(5, 5), (395, 5), (200, 50), (395, 195), (350, 98)] {
            assert_eq!(alfa(x, y), 0, "papel en {x},{y}");
        }
        assert!(alfa(110, 98) > 240 && alfa(290, 98) > 240);
        let r = s.recortar().unwrap();
        assert_eq!((r.w, r.h), (200, 6));
        assert_eq!((r.girar().w, r.girar().h), (6, 200));
        // Guardar y leer de nuevo no la cambia.
        let j = serde_json::to_vec(&r).unwrap();
        assert_eq!(serde_json::from_slice::<Imagen>(&j).unwrap(), r);
    }
}

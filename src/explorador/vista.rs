//! Vista previa rapida (Espacio), como Quick Look: una tarjeta sobre la ventana con el contenido
//! del elemento con el foco. Las flechas pasan al siguiente sin cerrarla, Enter lo abre y
//! Espacio o Esc la cierran.
//!
//! - Texto y codigo: las primeras lineas en letra monoespaciada (lee hasta 256 KB).
//! - Todo lo demas (fotos, videos, PDF, documentos): la miniatura grande que da Windows, que
//!   entiende los mismos formatos que el Explorador (incluye HEIC o RAW si hay codecs).
//! - Comprimidos: la lista de lo que traen. Word, planillas y Markdown: su texto.
//! - Carpetas: cuantos elementos tiene.

use std::io::Read;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

use super::*;
use crate::render::{self, rgba};

/// Extensiones que se muestran como texto aunque no se pueda adivinar por el contenido.
const TEXTO: &[&str] = &[
    "txt", "md", "markdown", "log", "ini", "cfg", "conf", "toml", "yaml", "yml", "json", "jsonc", "xml", "csv", "tsv", "rs", "py", "js", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php", "lua", "sh", "bat", "cmd", "ps1", "psm1", "sql", "html", "htm", "css", "scss", "vue", "svelte", "gitignore", "env", "iss", "rc", "srt", "vtt", "reg", "svg",
];
const MAX_LINEAS: usize = 400;

pub(super) enum Contenido {
    Texto(Vec<String>),
    /// Se pide la miniatura al dibujar (necesita el contexto de Direct2D).
    Imagen,
    Carpeta(usize),
}

pub(super) struct Previa {
    pub ruta: PathBuf,
    /// El elemento de la lista: dentro de un comprimido, `ruta` es una copia.
    pub de: PathBuf,
    pub item: Item,
    pub contenido: Contenido,
    /// Miniatura ya cargada (o None si Windows no dio ninguna) y su parte util.
    pub imagen: Option<Option<(ID2D1Bitmap1, D2D_RECT_F)>>,
    /// Pagina de un PDF y cuantas tiene (0 si no es uno).
    pub pag: (usize, usize),
}

/// Decide si un archivo es texto: por la extension o porque sus primeros bytes no tienen ceros.
fn es_texto(it: &Item) -> bool {
    let ext = it.ext.to_lowercase();
    if TEXTO.contains(&ext.as_str()) || it.nombre.starts_with('.') && it.ext.is_empty() {
        return true;
    }
    if !ext.is_empty() && it.tam > 0 {
        let mut b = [0u8; 2048];
        if let Ok(mut f) = std::fs::File::open(&it.ruta) {
            let n = f.read(&mut b).unwrap_or(0);
            let b = &b[..n];
            // UTF-16 con BOM, o bytes sin ceros con texto imprimible.
            if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
                return true;
            }
            return n > 0 && !b.contains(&0) && std::str::from_utf8(&b[..n.saturating_sub(4)]).is_ok();
        }
    }
    false
}

/// Primeras lineas de un archivo de texto (UTF-8, UTF-16 o, si no, Latin-1).
fn leer_texto(ruta: &Path) -> Vec<String> {
    let mut b = Vec::new();
    if let Ok(f) = std::fs::File::open(ruta) {
        let _ = f.take(256 * 1024).read_to_end(&mut b);
    }
    let texto = if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&u)
    } else {
        let s = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
        match std::str::from_utf8(s) {
            Ok(t) => t.to_string(),
            // Si se corto a la mitad de una letra, vale hasta ahi; si no es UTF-8, Latin-1.
            Err(e) if e.valid_up_to() + 4 >= s.len() => String::from_utf8_lossy(&s[..e.valid_up_to()]).to_string(),
            Err(_) => s.iter().map(|c| *c as char).collect(),
        }
    };
    texto.lines().take(MAX_LINEAS).map(|l| l.replace('\t', "    ")).collect()
}

/// Comprimidos, Word y planillas como lineas de texto. None si no es uno de ellos o no se pudo leer.
fn otros(it: &Item) -> Option<Vec<String>> {
    // Los muy grandes tardarian en abrir y la vista previa tiene que ser inmediata.
    let ext = it.ext.to_lowercase();
    if matches!(ext.as_str(), "zip" | "7z" | "001") || (matches!(ext.as_str(), "tar" | "gz" | "tgz" | "zst") && it.tam < 60 << 20) {
        let v = super::empaque::contenido(&it.ruta, MAX_LINEAS)?;
        let mut l = vec![crate::i18n::fmt(if v.len() == MAX_LINEAS { crate::i18n::tr("Los primeros {} elementos:") } else { "{} elementos:" }, &[&v.len()]), String::new()];
        l.extend(v.into_iter().map(|(n, t)| match t {
            Some(t) => format!("{n}   ·   {}", datos::tamano(t)),
            None => n,
        }));
        return Some(l);
    }
    if matches!(ext.as_str(), "xlsx" | "xls" | "ods" | "xlsm") && it.tam < 8 << 20 {
        let t = crate::convertir::tabla::abrir(&it.ruta).ok()?;
        let b = crate::convertir::tabla::escribir(&t.into_iter().take(MAX_LINEAS).collect(), crate::convertir::tabla::Formato::Tsv, "").ok()?;
        return Some(String::from_utf8_lossy(&b).lines().map(|l| l.replace('\t', "  |  ")).collect());
    }
    if ext == "docx" && it.tam < 20 << 20 {
        return Some(crate::convertir::documento::a_texto(&it.ruta)?.lines().take(MAX_LINEAS).map(str::to_string).collect());
    }
    None
}

fn preparar(it: &Item) -> Previa {
    // De un comprimido se muestra una copia, si no es muy pesada.
    let copia = if !it.dir && it.tam < 60 << 20 && super::dentro::adentro(&it.ruta) { super::dentro::sacar(&[it.ruta.clone()]).ok().and_then(|v| super::datos::item_de(&v[0])) } else { None };
    let it = copia.as_ref().unwrap_or(it);
    let contenido = if it.dir {
        Contenido::Carpeta(std::fs::read_dir(&it.ruta).map(|r| r.count()).unwrap_or(0))
    } else if let Some(l) = otros(it) {
        Contenido::Texto(l)
    } else if es_texto(it) {
        Contenido::Texto(leer_texto(&it.ruta))
    } else {
        Contenido::Imagen
    };
    Previa { ruta: it.ruta.clone(), item: it.clone(), contenido, imagen: None, de: PathBuf::new(), pag: (0, 0) }
}

/// Abre (o actualiza) la vista previa con el elemento que tiene el foco.
pub(super) fn mostrar() {
    let it = con(|e| e.pest_ref().item_foco().cloned()).flatten();
    let Some(it) = it else {
        cerrar();
        return;
    };
    if con(|e| e.previa.as_ref().map(|p| p.ruta == it.ruta || p.de == it.ruta)).flatten() == Some(true) {
        return;
    }
    let mut p = preparar(&it);
    p.de = it.ruta.clone();
    con(|e| e.previa = Some(p));
    pintar();
}

pub(super) fn abierta() -> bool {
    con(|e| e.previa.is_some()).unwrap_or(false)
}

pub(super) fn cerrar() {
    if con(|e| e.previa.take().is_some()).unwrap_or(false) {
        pintar();
    }
}

/// Teclas con la vista previa abierta. Devuelve true si la atendio.
pub(super) fn tecla(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    match vk {
        VK_SPACE | VK_ESCAPE => cerrar(),
        VK_RETURN => {
            cerrar();
            abrir_seleccion(false);
        }
        // Las paginas de un PDF.
        VK_NEXT | VK_PRIOR => {
            con(|e| {
                if let Some(p) = e.previa.as_mut().filter(|p| p.pag.1 > 1) {
                    let n = if vk == VK_NEXT { (p.pag.0 + 1).min(p.pag.1 - 1) } else { p.pag.0.saturating_sub(1) };
                    if n != p.pag.0 {
                        p.pag.0 = n;
                        p.imagen = None;
                    }
                }
            });
            pintar();
        }
        VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
            let (vertical, adelante) = match vk {
                VK_UP => (true, false),
                VK_DOWN => (true, true),
                VK_LEFT => (false, false),
                _ => (false, true),
            };
            // En la lista, izquierda y derecha tambien pasan de archivo.
            let lista = con(|e| !e.iconos_grandes()).unwrap_or(true);
            if lista && !vertical {
                mover_foco(if adelante { 1 } else { -1 }, false, false);
            } else {
                flecha(vertical, adelante, false, false);
            }
            mostrar();
        }
        VK_HOME | VK_END => {
            mover_foco(if vk == VK_HOME { i32::MIN } else { i32::MAX }, false, false);
            mostrar();
        }
        _ => return false,
    }
    true
}

fn con_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: c.a * a, ..c }
}

/// Dibuja la tarjeta encima de todo. `tinta` y `superficie` vienen del tema.
pub(super) fn dibujar(e: &mut Ex, dc: &ID2D1DeviceContext, tinta: D2D1_COLOR_F, superficie: D2D1_COLOR_F, acento: D2D1_COLOR_F) -> bool {
    let Some(p) = e.previa.as_mut() else { return false };
    let (wf, hf) = tam(e.hwnd);
    let d = e.dpi;
    let px = |v: f32| v * d;
    // Miniatura grande la primera vez.
    if matches!(p.contenido, Contenido::Imagen) && p.imagen.is_none() {
        let lado = (wf.max(hf) as i32).clamp(512, 1600);
        // PDF: la primera pagina de verdad con PDFium (nitida); si no, la miniatura de Windows.
        let pdf = p.item.ext.eq_ignore_ascii_case("pdf");
        let propia = if pdf {
            crate::pdf::pdfium::pagina_de(&p.ruta, p.pag.0, (hf * 0.8) as i32).and_then(|((w, h, datos), n)| {
                p.pag.1 = n;
                crate::render::bitmap_bgra(dc, w as u32, h as u32, &datos).map(|bm| (bm, rect(0.0, 0.0, w as f32, h as f32)))
            })
        } else {
            None
        };
        p.imagen = Some(propia.or_else(|| datos::miniatura(dc, &p.ruta, lado)));
    }
    let fuente = crate::tema::letra(&e.cfg.barra.estilo, &e.cfg.barra.fuente);
    let f_tit = render::text_format(&e.gpu.dwrite, &fuente, px(14.0), true).ok();
    let f_info = render::text_format(&e.gpu.dwrite, &fuente, px(12.0), false).ok();
    let f_mono = render::text_format(&e.gpu.dwrite, "Cascadia Mono", px(12.5), false).ok();
    let f_grande = render::text_format(&e.gpu.dwrite, &fuente, px(18.0), false).ok();
    let p = e.previa.as_ref().unwrap();
    unsafe {
        // Fondo oscurecido y tarjeta centrada.
        if let Ok(b) = render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.45)) {
            dc.FillRectangle(&rect(0.0, 0.0, wf, hf), &b);
        }
        let mw = (wf * 0.10).max(px(40.0));
        let mh = (hf * 0.08).max(px(30.0));
        let r = rect(mw, mh, wf - mw, hf - mh);
        let fondo = D2D1_COLOR_F { a: 0.98, ..superficie };
        if let Ok(b) = render::pincel(dc, &fondo) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: px(12.0), radiusY: px(12.0) }, &b);
        }
        if let Ok(b) = render::pincel(dc, &con_a(tinta, 0.12)) {
            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: px(12.0), radiusY: px(12.0) }, &b, px(1.0), None);
        }
        // Cabecera: nombre y datos.
        let it = &p.item;
        if let Some(f) = f_tit.as_ref() {
            render::draw_text(dc, f, &it.nombre, rect(r.left + px(20.0), r.top + px(10.0), r.right - px(220.0), r.top + px(36.0)), tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        let mut info = vec![it.tipo()];
        if !it.dir {
            info.push(datos::tamano(it.tam));
        }
        info.push(datos::fecha(it.fecha));
        if p.pag.1 > 1 {
            info.push(crate::i18n::fmt("Página {} de {} (Re Pág y Av Pág)", &[&(p.pag.0 + 1), &p.pag.1]));
        }
        if let Some(f) = f_info.as_ref() {
            render::draw_text(dc, f, &info.join("  ·  "), rect(r.left + px(20.0), r.top + px(34.0), r.right - px(20.0), r.top + px(54.0)), con_a(tinta, 0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            render::draw_text(dc, f, crate::i18n::tr("Espacio cierra · Enter abre · flechas: siguiente"), rect(r.right - px(380.0), r.top + px(10.0), r.right - px(20.0), r.top + px(36.0)), con_a(tinta, 0.45), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
        let cuerpo = rect(r.left + px(20.0), r.top + px(64.0), r.right - px(20.0), r.bottom - px(20.0));
        if let Ok(b) = render::pincel(dc, &con_a(tinta, 0.08)) {
            dc.FillRectangle(&rect(r.left, cuerpo.top - px(6.0), r.right, cuerpo.top - px(5.0)), &b);
        }
        match &p.contenido {
            Contenido::Texto(lineas) => {
                if let Some(f) = f_mono.as_ref() {
                    dc.PushAxisAlignedClip(&cuerpo, D2D1_ANTIALIAS_MODE_ALIASED);
                    let alto = px(18.0);
                    let ancho_num = px(48.0);
                    for (i, l) in lineas.iter().enumerate() {
                        let y = cuerpo.top + i as f32 * alto;
                        if y > cuerpo.bottom {
                            break;
                        }
                        render::draw_text(dc, f, &(i + 1).to_string(), rect(cuerpo.left, y, cuerpo.left + ancho_num - px(12.0), y + alto), con_a(tinta, 0.3), DWRITE_TEXT_ALIGNMENT_TRAILING);
                        render::draw_text(dc, f, l, rect(cuerpo.left + ancho_num, y, cuerpo.right, y + alto), con_a(tinta, 0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    if lineas.is_empty() {
                        render::draw_text(dc, f, crate::i18n::tr("(archivo vacío)"), rect(cuerpo.left, cuerpo.top, cuerpo.right, cuerpo.top + alto), con_a(tinta, 0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    dc.PopAxisAlignedClip();
                }
            }
            Contenido::Imagen => match p.imagen.as_ref().and_then(|x| x.as_ref()) {
                Some((bm, util)) => {
                    let (w0, h0) = (util.right - util.left, util.bottom - util.top);
                    let (cw, ch) = (cuerpo.right - cuerpo.left, cuerpo.bottom - cuerpo.top);
                    // Nunca se agranda mas del doble (los iconos chicos se verian borrosos).
                    let k = (cw / w0.max(1.0)).min(ch / h0.max(1.0)).min(2.0);
                    let (w1, h1) = (w0 * k, h0 * k);
                    let cx = (cuerpo.left + cuerpo.right) / 2.0;
                    let cy = (cuerpo.top + cuerpo.bottom) / 2.0;
                    let dst = rect(cx - w1 / 2.0, cy - h1 / 2.0, cx + w1 / 2.0, cy + h1 / 2.0);
                    dc.DrawBitmap(bm, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(util), None);
                }
                None => {
                    if let Some(f) = f_grande.as_ref() {
                        render::draw_text(dc, f, crate::i18n::tr("No hay vista previa para este archivo."), cuerpo, con_a(tinta, 0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
            },
            Contenido::Carpeta(n) => {
                if let Some(f) = f_grande.as_ref() {
                    render::draw_text(dc, f, &crate::i18n::fmt("Carpeta con {} elementos", &[n]), cuerpo, con_a(tinta, 0.7), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
        }
        let _ = acento;
    }
    true
}

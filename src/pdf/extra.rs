//! Lo que va mas alla de leer: a donde llevan los enlaces y el indice, los archivos incrustados en
//! un PDF (que pueden traer otros adentro) y la edicion del texto de una pagina.

use std::ffi::c_void;

use windows::core::PCSTR;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::GetProcAddress;

use super::gotoe::{Mapa, Paso};
use super::pdfium::{bytes_doc, usar, Doc, Documento, Lib, Pagina, TextoPag};

type P = *mut c_void;

macro_rules! funciones {
    ($($n:ident = $s:literal : $t:ty;)*) => {
        /// Van todas o ninguna: si a la DLL le falta alguna, el visor sigue leyendo sin estas funciones.
        #[allow(non_snake_case)]
        pub struct Extra { $(pub $n: $t,)* }

        impl Extra {
            pub unsafe fn cargar(dll: HMODULE) -> Option<Self> {
                Some(Extra { $($n: {
                    let p = GetProcAddress(dll, PCSTR(concat!($s, "\0").as_ptr()))?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(p)
                },)* })
            }
        }
    };
}

funciones! {
    ActionGetType = "FPDFAction_GetType": unsafe extern "C" fn(P) -> u32;
    ActionGetFilePath = "FPDFAction_GetFilePath": unsafe extern "C" fn(P, P, u32) -> u32;
    ActionGetURIPath = "FPDFAction_GetURIPath": unsafe extern "C" fn(Doc, P, P, u32) -> u32;
    LinkEnumerate = "FPDFLink_Enumerate": unsafe extern "C" fn(Pagina, *mut i32, *mut P) -> i32;
    LinkGetAnnotRect = "FPDFLink_GetAnnotRect": unsafe extern "C" fn(P, *mut [f32; 4]) -> i32;
    LinkGetDest = "FPDFLink_GetDest": unsafe extern "C" fn(Doc, P) -> P;
    LinkGetAction = "FPDFLink_GetAction": unsafe extern "C" fn(P) -> P;
    AttachmentCount = "FPDFDoc_GetAttachmentCount": unsafe extern "C" fn(Doc) -> i32;
    Attachment = "FPDFDoc_GetAttachment": unsafe extern "C" fn(Doc, i32) -> P;
    AttachmentName = "FPDFAttachment_GetName": unsafe extern "C" fn(P, *mut u16, u32) -> u32;
    AttachmentFile = "FPDFAttachment_GetFile": unsafe extern "C" fn(P, P, u32, *mut u32) -> i32;
    AttachmentSetFile = "FPDFAttachment_SetFile": unsafe extern "C" fn(P, Doc, *const c_void, u32) -> i32;
    PageToDevice = "FPDF_PageToDevice": unsafe extern "C" fn(Pagina, i32, i32, i32, i32, i32, f64, f64, *mut i32, *mut i32) -> i32;
    DeviceToPage = "FPDF_DeviceToPage": unsafe extern "C" fn(Pagina, i32, i32, i32, i32, i32, i32, i32, *mut f64, *mut f64) -> i32;
    AnnotCount = "FPDFPage_GetAnnotCount": unsafe extern "C" fn(Pagina) -> i32;
    Annot = "FPDFPage_GetAnnot": unsafe extern "C" fn(Pagina, i32) -> P;
    CloseAnnot = "FPDFPage_CloseAnnot": unsafe extern "C" fn(P);
    AnnotSubtype = "FPDFAnnot_GetSubtype": unsafe extern "C" fn(P) -> i32;
    AnnotRect = "FPDFAnnot_GetRect": unsafe extern "C" fn(P, *mut [f32; 4]) -> i32;
    AnnotFile = "FPDFAnnot_GetFileAttachment": unsafe extern "C" fn(P) -> P;
    CountObjects = "FPDFPage_CountObjects": unsafe extern "C" fn(Pagina) -> i32;
    GetObject = "FPDFPage_GetObject": unsafe extern "C" fn(Pagina, i32) -> P;
    ObjType = "FPDFPageObj_GetType": unsafe extern "C" fn(P) -> i32;
    ObjBounds = "FPDFPageObj_GetBounds": unsafe extern "C" fn(P, *mut f32, *mut f32, *mut f32, *mut f32) -> i32;
    ObjMatrix = "FPDFPageObj_GetMatrix": unsafe extern "C" fn(P, *mut [f32; 6]) -> i32;
    ObjSetMatrix = "FPDFPageObj_SetMatrix": unsafe extern "C" fn(P, *const [f32; 6]) -> i32;
    ObjFill = "FPDFPageObj_GetFillColor": unsafe extern "C" fn(P, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
    ObjSetFill = "FPDFPageObj_SetFillColor": unsafe extern "C" fn(P, u32, u32, u32, u32) -> i32;
    ObjDestroy = "FPDFPageObj_Destroy": unsafe extern "C" fn(P);
    NewText = "FPDFPageObj_NewTextObj": unsafe extern "C" fn(Doc, *const i8, f32) -> P;
    SetText = "FPDFText_SetText": unsafe extern "C" fn(P, *const u16) -> i32;
    ObjText = "FPDFTextObj_GetText": unsafe extern "C" fn(P, TextoPag, *mut u16, u32) -> u32;
    ObjFont = "FPDFTextObj_GetFont": unsafe extern "C" fn(P) -> P;
    ObjFontSize = "FPDFTextObj_GetFontSize": unsafe extern "C" fn(P, *mut f32) -> i32;
    FontName = "FPDFFont_GetBaseFontName": unsafe extern "C" fn(P, *mut i8, usize) -> usize;
    FontEmbedded = "FPDFFont_GetIsEmbedded": unsafe extern "C" fn(P) -> i32;
    InsertObject = "FPDFPage_InsertObject": unsafe extern "C" fn(Pagina, P);
    RemoveObject = "FPDFPage_RemoveObject": unsafe extern "C" fn(Pagina, P) -> i32;
    GenerateContent = "FPDFPage_GenerateContent": unsafe extern "C" fn(Pagina) -> i32;
    CharAt = "FPDFText_GetCharIndexAtPos": unsafe extern "C" fn(TextoPag, f64, f64, f64, f64) -> i32;
    AddMark = "FPDFPageObj_AddMark": unsafe extern "C" fn(P, *const i8) -> P;
    CountMarks = "FPDFPageObj_CountMarks": unsafe extern "C" fn(P) -> i32;
    Mark = "FPDFPageObj_GetMark": unsafe extern "C" fn(P, u32) -> P;
    MarkName = "FPDFPageObjMark_GetName": unsafe extern "C" fn(P, *mut u16, u32, *mut u32) -> i32;
    Transform = "FPDFPageObj_Transform": unsafe extern "C" fn(P, f64, f64, f64, f64, f64, f64);
    NewPath = "FPDFPageObj_CreateNewPath": unsafe extern "C" fn(f32, f32) -> P;
    MoveTo = "FPDFPath_MoveTo": unsafe extern "C" fn(P, f32, f32) -> i32;
    LineTo = "FPDFPath_LineTo": unsafe extern "C" fn(P, f32, f32) -> i32;
    BezierTo = "FPDFPath_BezierTo": unsafe extern "C" fn(P, f32, f32, f32, f32, f32, f32) -> i32;
    DrawMode = "FPDFPath_SetDrawMode": unsafe extern "C" fn(P, i32, i32) -> i32;
    SetStroke = "FPDFPageObj_SetStrokeColor": unsafe extern "C" fn(P, u32, u32, u32, u32) -> i32;
    SetStrokeWidth = "FPDFPageObj_SetStrokeWidth": unsafe extern "C" fn(P, f32) -> i32;
    SetLineCap = "FPDFPageObj_SetLineCap": unsafe extern "C" fn(P, i32) -> i32;
    SetLineJoin = "FPDFPageObj_SetLineJoin": unsafe extern "C" fn(P, i32) -> i32;
    NewImage = "FPDFPageObj_NewImageObj": unsafe extern "C" fn(Doc) -> P;
    ImageSetBitmap = "FPDFImageObj_SetBitmap": unsafe extern "C" fn(*mut Pagina, i32, P, P) -> i32;
    BitmapCreateEx = "FPDFBitmap_CreateEx": unsafe extern "C" fn(i32, i32, i32, P, i32) -> P;
    HasTransparency = "FPDFPageObj_HasTransparency": unsafe extern "C" fn(P) -> i32;
    ImageBitmap = "FPDFImageObj_GetBitmap": unsafe extern "C" fn(P) -> P;
    ImageDataRaw = "FPDFImageObj_GetImageDataRaw": unsafe extern "C" fn(P, P, u32) -> u32;
    ImageLoadJpeg = "FPDFImageObj_LoadJpegFileInline": unsafe extern "C" fn(*mut Pagina, i32, P, P) -> i32;
    BitmapWidth = "FPDFBitmap_GetWidth": unsafe extern "C" fn(P) -> i32;
    BitmapHeight = "FPDFBitmap_GetHeight": unsafe extern "C" fn(P) -> i32;
    BitmapFormat = "FPDFBitmap_GetFormat": unsafe extern "C" fn(P) -> i32;
    Signatures = "FPDF_GetSignatureCount": unsafe extern "C" fn(Doc) -> i32;
}

/// Donde esta un archivo incrustado.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origen {
    /// En la lista de adjuntos del documento.
    Adjunto(i32),
    /// En una nota de la pagina (el clip): (pagina, numero de anotacion).
    Nota(i32, i32),
}

/// A donde lleva una entrada del indice o un enlace.
#[derive(Clone, PartialEq, Debug)]
pub enum Destino {
    Pagina(i32),
    Interno(Origen),
    Camino(Vec<Paso>),
    Archivo(String),
    Web(String),
    /// Apunta a un documento incrustado que no se pudo identificar.
    Perdido,
    Nada,
}

#[derive(Clone, Debug)]
pub struct Entrada {
    pub nivel: usize,
    pub titulo: String,
    pub destino: Destino,
}

impl Entrada {
    /// Pagina de este documento a la que lleva (-1 si lleva a otro lado).
    pub fn pagina(&self) -> i32 {
        if let Destino::Pagina(p) = self.destino {
            p
        } else {
            -1
        }
    }
}

/// Texto que hay en un punto de la pagina, listo para editar.
#[derive(Clone, Debug)]
pub struct TextoEn {
    /// Objeto de la pagina; None = lugar vacio (se escribe texto nuevo).
    pub objeto: Option<i32>,
    pub texto: String,
    pub rect: [f32; 4],
}

/// Algo agregado con Vantel (texto o firma): se puede mover.
#[derive(Clone, Debug, PartialEq)]
pub struct Propio {
    pub objeto: i32,
    pub rect: [f32; 4],
    pub texto: bool,
}

/// Marca que llevan los objetos agregados con Vantel. Queda en el PDF, asi se reconocen al abrirlo
/// de nuevo.
const MARCA: &str = "Vantel";
const MARCA_C: &[u8] = b"Vantel\0";

unsafe fn es_propio(x: &Extra, o: P) -> bool {
    (0..(x.CountMarks)(o).max(0)).any(|i| {
        let m = (x.Mark)(o, i as u32);
        let mut b = [0u16; 32];
        let mut n = 0;
        !m.is_null() && (x.MarkName)(m, b.as_mut_ptr(), 64, &mut n) != 0 && de_u16(&b).split('\0').next() == Some(MARCA)
    })
}

const SIN_EDICION: &str = "Este PDFium no permite editar";

/// Lado del cuadro ficticio con que se pasa de puntos de la pagina a 0..1 (respeta el recorte y el
/// giro propio de la pagina).
const LADO: i32 = 100_000;

unsafe fn a_norma(x: &Extra, p: Pagina, px: f32, py: f32) -> (f32, f32) {
    let (mut a, mut b) = (0, 0);
    (x.PageToDevice)(p, 0, 0, LADO, LADO, 0, px as f64, py as f64, &mut a, &mut b);
    (a as f32 / LADO as f32, b as f32 / LADO as f32)
}

pub(super) unsafe fn rect_norma(x: &Extra, p: Pagina, r: [f32; 4]) -> [f32; 4] {
    let ((a, b), (c, d)) = (a_norma(x, p, r[0], r[1]), a_norma(x, p, r[2], r[3]));
    [a.min(c), b.min(d), a.max(c), b.max(d)]
}

pub(super) unsafe fn de_norma(x: &Extra, p: Pagina, u: f32, v: f32) -> (f32, f32) {
    let (mut a, mut b) = (0.0, 0.0);
    (x.DeviceToPage)(p, 0, 0, LADO, LADO, 0, (u * LADO as f32) as i32, (v * LADO as f32) as i32, &mut a, &mut b);
    (a as f32, b as f32)
}

pub(super) fn de_u16(b: &[u16]) -> String {
    String::from_utf16_lossy(b).trim_end_matches('\0').to_string()
}

unsafe fn nombre_adjunto(x: &Extra, a: P) -> String {
    let n = (x.AttachmentName)(a, std::ptr::null_mut(), 0);
    let mut buf = vec![0u16; (n as usize / 2).max(1)];
    (x.AttachmentName)(a, buf.as_mut_ptr(), n);
    de_u16(&buf)
}

/// Entrega a `f` el archivo incrustado.
unsafe fn con_origen<R>(l: &Lib, x: &Extra, doc: Doc, o: Origen, f: impl FnOnce(P) -> R) -> Option<R> {
    match o {
        Origen::Adjunto(i) => {
            let a = (x.Attachment)(doc, i);
            (!a.is_null()).then(|| f(a))
        }
        Origen::Nota(pag, i) => {
            let p = (l.LoadPage)(doc, pag);
            if p.is_null() {
                return None;
            }
            let an = (x.Annot)(p, i);
            let mut r = None;
            if !an.is_null() {
                let a = (x.AnnotFile)(an);
                if !a.is_null() {
                    r = Some(f(a));
                }
                (x.CloseAnnot)(an);
            }
            (l.ClosePage)(p);
            r
        }
    }
}

unsafe fn texto_objeto(x: &Extra, o: P, tp: TextoPag) -> String {
    let n = (x.ObjText)(o, tp, std::ptr::null_mut(), 0);
    let mut buf = vec![0u16; (n as usize / 2).max(1)];
    (x.ObjText)(o, tp, buf.as_mut_ptr(), n);
    de_u16(&buf)
}

unsafe fn fuente_objeto(x: &Extra, o: P) -> (String, bool) {
    let f = (x.ObjFont)(o);
    if f.is_null() {
        return (String::new(), false);
    }
    let mut buf = [0u8; 200];
    (x.FontName)(f, buf.as_mut_ptr() as *mut i8, buf.len());
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    (String::from_utf8_lossy(&buf[..n]).into_owned(), (x.FontEmbedded)(f) == 1)
}

/// La letra estandar mas parecida a `nombre` (todo visor la tiene).
fn letra_estandar(nombre: &str) -> &'static [u8] {
    let n = nombre.to_lowercase();
    let tiene = |v: &[&str]| v.iter().any(|k| n.contains(k));
    let negrita = tiene(&["bold", "black", "heavy", "semib"]);
    let cursiva = tiene(&["italic", "oblique"]);
    let familia = if tiene(&["courier", "mono", "consol"]) {
        2
    } else if tiene(&["times", "serif", "georgia", "garamond", "cambria", "roman", "book"]) && !n.contains("sans") {
        1
    } else {
        0
    };
    match (familia, negrita, cursiva) {
        (0, false, false) => b"Helvetica\0",
        (0, true, false) => b"Helvetica-Bold\0",
        (0, false, true) => b"Helvetica-Oblique\0",
        (0, true, true) => b"Helvetica-BoldOblique\0",
        (1, false, false) => b"Times-Roman\0",
        (1, true, false) => b"Times-Bold\0",
        (1, false, true) => b"Times-Italic\0",
        (1, true, true) => b"Times-BoldItalic\0",
        (_, false, false) => b"Courier\0",
        (_, true, false) => b"Courier-Bold\0",
        (_, false, true) => b"Courier-Oblique\0",
        (_, true, true) => b"Courier-BoldOblique\0",
    }
}

impl Documento {
    /// Enlaces a incrustados: se leen del archivo la primera vez que hacen falta.
    unsafe fn mapa(&self, l: &Lib) -> &Mapa {
        self.gotoe.get_or_init(|| bytes_doc(l, self.doc).map(|b| super::gotoe::leer(&b)).unwrap_or_default())
    }

    /// Camino de un marcador que lleva a un documento incrustado, por su titulo.
    pub(super) unsafe fn camino_titulo(&self, l: &Lib, titulo: &str) -> Option<Vec<Paso>> {
        self.mapa(l).titulos.iter().find(|x| x.0 == titulo).map(|x| x.1.clone())
    }

    /// Traduce un destino o una accion de PDFium. `camino`: busca el de un enlace a un incrustado.
    pub(super) unsafe fn destino(&self, l: &Lib, dest: P, accion: P, camino: impl FnOnce() -> Option<Vec<Paso>>) -> Destino {
        let pagina = |d: P| {
            let p = if d.is_null() { -1 } else { (l.DestGetDestPageIndex)(self.doc, d) };
            if p >= 0 {
                Destino::Pagina(p)
            } else {
                Destino::Nada
            }
        };
        // La accion manda: en un enlace a otro archivo PDFium tambien entrega un destino, pero es
        // una pagina del otro.
        if accion.is_null() {
            return pagina(dest);
        }
        let Some(x) = l.extra.as_ref() else { return pagina(if dest.is_null() { (l.ActionGetDest)(self.doc, accion) } else { dest }) };
        let cadena = |f: &dyn Fn(P, u32) -> u32| {
            let n = f(std::ptr::null_mut(), 0);
            let mut b = vec![0u8; n as usize];
            f(b.as_mut_ptr() as P, n);
            String::from_utf8_lossy(&b).trim_end_matches('\0').to_string()
        };
        match (x.ActionGetType)(accion) {
            1 => pagina((l.ActionGetDest)(self.doc, accion)),
            2 | 4 => {
                let s = cadena(&|b, n| (x.ActionGetFilePath)(accion, b, n));
                if s.is_empty() {
                    Destino::Nada
                } else {
                    Destino::Archivo(s)
                }
            }
            3 => Destino::Web(cadena(&|b, n| (x.ActionGetURIPath)(self.doc, accion, b, n))),
            5 => camino().map(Destino::Camino).unwrap_or(Destino::Perdido),
            _ => pagina(dest),
        }
    }

    /// Zonas de la pagina que llevan a otro lado: (rectangulo 0..1, destino).
    pub fn enlaces(&self, pagina: i32) -> Vec<([f32; 4], Destino)> {
        usar(|l| unsafe {
            let mut v = Vec::new();
            let Some(x) = l.extra.as_ref() else { return v };
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return v;
            }
            let (mut pos, mut e): (i32, P) = (0, std::ptr::null_mut());
            while v.len() < 5000 && (x.LinkEnumerate)(p, &mut pos, &mut e) != 0 {
                let mut r = [0.0f32; 4];
                if (x.LinkGetAnnotRect)(e, &mut r) == 0 {
                    continue;
                }
                let q = [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])];
                let d = self.destino(l, (x.LinkGetDest)(self.doc, e), (x.LinkGetAction)(e), || {
                    self.mapa(l).enlaces.iter().find(|(n, s, _)| *n == pagina && s.iter().zip(&q).all(|(a, b)| (a - b).abs() < 0.6)).map(|t| t.2.clone())
                });
                if d != Destino::Nada {
                    v.push((rect_norma(x, p, r), d));
                }
            }
            // Archivos pegados en la pagina (el dibujo de un clip): tipo 17.
            for i in 0..(x.AnnotCount)(p).clamp(0, 5000) {
                let an = (x.Annot)(p, i);
                if an.is_null() {
                    continue;
                }
                let mut r = [0.0f32; 4];
                if (x.AnnotSubtype)(an) == 17 && (x.AnnotRect)(an, &mut r) != 0 && !(x.AnnotFile)(an).is_null() {
                    v.push((rect_norma(x, p, r), Destino::Interno(Origen::Nota(pagina, i))));
                }
                (x.CloseAnnot)(an);
            }
            (l.ClosePage)(p);
            v
        })
        .unwrap_or_default()
    }

    /// Lo agregado con Vantel en una pagina.
    pub fn propios(&self, pagina: i32) -> Vec<Propio> {
        usar(|l| unsafe {
            let mut v = Vec::new();
            let Some(x) = l.extra.as_ref() else { return v };
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return v;
            }
            for i in 0..(x.CountObjects)(p) {
                let o = (x.GetObject)(p, i);
                let (mut a, mut b, mut c, mut d) = (0.0, 0.0, 0.0, 0.0);
                if !o.is_null() && es_propio(x, o) && (x.ObjBounds)(o, &mut a, &mut b, &mut c, &mut d) != 0 {
                    v.push(Propio { objeto: i, rect: rect_norma(x, p, [a, b, c, d]), texto: (x.ObjType)(o) == 1 });
                }
            }
            (l.ClosePage)(p);
            v
        })
        .unwrap_or_default()
    }

    /// Cambia una pagina: `f` recibe la pagina y dice si lo logro.
    fn en_pagina(&self, pagina: i32, f: impl FnOnce(&Lib, &Extra, Pagina) -> bool) -> Result<(), String> {
        usar(|l| unsafe {
            let x = l.extra.as_ref().ok_or(crate::i18n::tr(SIN_EDICION))?;
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return Err(crate::i18n::tr("No se pudo abrir la página").to_string());
            }
            let ok = f(l, x, p) && (x.GenerateContent)(p) != 0;
            (l.ClosePage)(p);
            if ok {
                Ok(())
            } else {
                Err(crate::i18n::tr("No se pudo cambiar la página").to_string())
            }
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// Mueve (en fracciones de la pagina) y agranda desde su esquina de arriba a la izquierda.
    pub fn transformar(&self, pagina: i32, objeto: i32, r: [f32; 4], dx: f32, dy: f32, escala: f32) -> Result<(), String> {
        self.en_pagina(pagina, |_, x, p| unsafe {
            let o = (x.GetObject)(p, objeto);
            if o.is_null() || !es_propio(x, o) {
                return false;
            }
            let (ax, ay) = de_norma(x, p, r[0], r[1]);
            let (bx, by) = de_norma(x, p, r[0] + dx, r[1] + dy);
            let k = escala as f64;
            (x.Transform)(o, k, 0.0, 0.0, k, bx as f64 - ax as f64 * k, by as f64 - ay as f64 * k);
            true
        })
    }

    pub fn quitar(&self, pagina: i32, objeto: i32) -> Result<(), String> {
        self.en_pagina(pagina, |_, x, p| unsafe {
            let o = (x.GetObject)(p, objeto);
            if o.is_null() || !es_propio(x, o) || (x.RemoveObject)(p, o) == 0 {
                return false;
            }
            (x.ObjDestroy)(o);
            true
        })
    }

    /// Dibuja una firma centrada en (u, v), de `ancho` puntos, como un solo trazado.
    pub fn firmar(&self, pagina: i32, u: f32, v: f32, ancho: f32, tam: super::pdfium::Tam, f: &super::firmas::Firma) -> Result<(), String> {
        self.en_pagina(pagina, |l, x, p| unsafe {
            let (w, h) = (ancho / tam.w, ancho / tam.h);
            // Entera dentro de la pagina, si cabe.
            let (u0, v0) = ((u - w / 2.0).clamp(0.0, (1.0 - w).max(0.0)), (v - f.alto * h / 2.0).clamp(0.0, (1.0 - f.alto * h).max(0.0)));
            let pt = |q: &[f32; 2]| de_norma(x, p, u0 + q[0] * w, v0 + q[1] * h);
            if let Some(img) = &f.imagen {
                let mut datos = img.datos.clone();
                if datos.len() != (img.w * img.h * 4) as usize {
                    return false;
                }
                let o = (x.NewImage)(self.doc);
                if o.is_null() {
                    return false;
                }
                // Formato 4: BGRA con transparencia.
                let b = (x.BitmapCreateEx)(img.w as i32, img.h as i32, 4, datos.as_mut_ptr() as P, img.w as i32 * 4);
                let ok = !b.is_null() && (x.ImageSetBitmap)(&mut { p }, 1, o, b) != 0;
                if !b.is_null() {
                    (l.BitmapDestroy)(b);
                }
                if !ok {
                    (x.ObjDestroy)(o);
                    return false;
                }
                let (a, d, c) = (pt(&[0.0, f.alto]), pt(&[1.0, f.alto]), pt(&[0.0, 0.0]));
                (x.ObjSetMatrix)(o, &[d.0 - a.0, d.1 - a.1, c.0 - a.0, c.1 - a.1, a.0, a.1]);
                (x.AddMark)(o, MARCA_C.as_ptr() as *const i8);
                (x.InsertObject)(p, o);
                return true;
            }
            let Some(primero) = f.trazos.iter().find_map(|t| t.first()) else { return false };
            let (a, b) = pt(primero);
            let o = (x.NewPath)(a, b);
            if o.is_null() {
                return false;
            }
            for t in f.trazos.iter().filter(|t| !t.is_empty()) {
                let q: Vec<(f32, f32)> = t.iter().map(pt).collect();
                (x.MoveTo)(o, q[0].0, q[0].1);
                // Curva por los puntos medios: alisa el temblor del mouse.
                let mut c = q[0];
                for s in q.windows(2).skip(1) {
                    let m = ((s[0].0 + s[1].0) / 2.0, (s[0].1 + s[1].1) / 2.0);
                    let k = s[0];
                    let t3 = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
                    (x.BezierTo)(o, t3(c.0, k.0), t3(c.1, k.1), t3(m.0, k.0), t3(m.1, k.1), m.0, m.1);
                    c = m;
                }
                let z = q[q.len() - 1];
                (x.LineTo)(o, z.0 + if q.len() == 1 { 0.01 } else { 0.0 }, z.1);
            }
            (x.DrawMode)(o, 0, 1);
            (x.SetStroke)(o, f.color[0] as u32, f.color[1] as u32, f.color[2] as u32, 255);
            (x.SetStrokeWidth)(o, (f.grosor * ancho).clamp(0.5, 6.0));
            (x.SetLineCap)(o, 1);
            (x.SetLineJoin)(o, 1);
            (x.AddMark)(o, MARCA_C.as_ptr() as *const i8);
            (x.InsertObject)(p, o);
            true
        })
    }

    /// Nombres de los archivos incrustados en el documento.
    pub fn adjuntos(&self) -> Vec<String> {
        usar(|l| unsafe {
            let Some(x) = l.extra.as_ref() else { return Vec::new() };
            (0..(x.AttachmentCount)(self.doc).clamp(0, 5000)).map(|i| con_origen(l, x, self.doc, Origen::Adjunto(i), |a| nombre_adjunto(x, a)).unwrap_or_default()).collect()
        })
        .unwrap_or_default()
    }

    /// El adjunto con ese nombre (el que usan los enlaces, o el del archivo).
    pub fn adjunto_llamado(&self, nombre: &str) -> Option<Origen> {
        let claves = usar(|l| unsafe { self.mapa(l).claves.clone() }).unwrap_or_default();
        let en = |v: &[String]| v.iter().position(|n| n == nombre).or_else(|| v.iter().position(|n| n.eq_ignore_ascii_case(nombre)));
        en(&claves).or_else(|| en(&self.adjuntos())).map(|i| Origen::Adjunto(i as i32))
    }

    /// Nombre y contenido de un archivo incrustado.
    pub fn sacar(&self, o: Origen) -> Option<(String, Vec<u8>)> {
        usar(|l| unsafe {
            let x = l.extra.as_ref()?;
            con_origen(l, x, self.doc, o, |a| {
                let mut n = 0u32;
                if (x.AttachmentFile)(a, std::ptr::null_mut(), 0, &mut n) == 0 || n == 0 {
                    return None;
                }
                let mut b = vec![0u8; n as usize];
                if (x.AttachmentFile)(a, b.as_mut_ptr() as P, n, &mut n) == 0 {
                    return None;
                }
                Some((nombre_adjunto(x, a), b))
            })
            .flatten()
        })
        .flatten()
    }

    /// Cambia el contenido de un archivo incrustado, en memoria.
    pub fn meter(&self, o: Origen, datos: &[u8]) -> Result<(), String> {
        usar(|l| unsafe {
            let x = l.extra.as_ref().ok_or(crate::i18n::tr(SIN_EDICION))?;
            match con_origen(l, x, self.doc, o, |a| (x.AttachmentSetFile)(a, self.doc, datos.as_ptr() as *const c_void, datos.len() as u32) != 0) {
                Some(true) => Ok(()),
                _ => Err(crate::i18n::tr("No se pudo actualizar el documento que lo contiene").to_string()),
            }
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// El documento, con sus cambios, como archivo.
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        let b = usar(|l| unsafe { bytes_doc(l, self.doc) }).unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))?;
        if !self.barrer.get() {
            return Ok(b);
        }
        super::cifrar::barrer(&b).ok_or_else(|| crate::i18n::tr("No se pudo borrar del todo lo tapado; no se guardó nada.").to_string())
    }

    /// Lleva firma digital (cualquier cambio la invalida).
    pub fn firmado(&self) -> bool {
        usar(|l| unsafe { l.extra.as_ref().is_some_and(|x| (x.Signatures)(self.doc) > 0) }).unwrap_or(false)
    }

    /// El texto que hay en un punto (0..1) de la pagina. Err si hay texto pero no se puede editar.
    pub fn texto_en(&self, pagina: i32, u: f32, v: f32) -> Result<TextoEn, String> {
        usar(|l| unsafe {
            let x = l.extra.as_ref().ok_or(crate::i18n::tr(SIN_EDICION))?;
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return Err(crate::i18n::tr("No se pudo abrir la página").to_string());
            }
            let tp = (l.TextLoadPage)(p);
            let (px, py) = de_norma(x, p, u, v);
            // El mas chico de los que contienen el punto.
            let mut mejor: Option<(f32, i32, [f32; 4])> = None;
            for i in 0..(x.CountObjects)(p) {
                let o = (x.GetObject)(p, i);
                if o.is_null() || (x.ObjType)(o) != 1 {
                    continue;
                }
                let (mut a, mut b, mut c, mut d) = (0.0, 0.0, 0.0, 0.0);
                if (x.ObjBounds)(o, &mut a, &mut b, &mut c, &mut d) == 0 {
                    continue;
                }
                let area = (c - a) * (d - b);
                if px >= a - 2.0 && px <= c + 2.0 && py >= b - 2.0 && py <= d + 2.0 && mejor.is_none_or(|m| area < m.0) {
                    mejor = Some((area, i, [a, b, c, d]));
                }
            }
            let r = match mejor {
                Some((_, i, q)) => Ok(TextoEn { objeto: Some(i), texto: texto_objeto(x, (x.GetObject)(p, i), tp).replace(['\r', '\n'], ""), rect: rect_norma(x, p, q) }),
                None if !tp.is_null() && (x.CharAt)(tp, px as f64, py as f64, 2.0, 2.0) >= 0 => Err(crate::i18n::tr("Ese texto está dentro de un bloque que no se puede editar.").to_string()),
                None => Ok(TextoEn { objeto: None, texto: String::new(), rect: [u, v, u, v] }),
            };
            if !tp.is_null() {
                (l.TextClosePage)(tp);
            }
            (l.ClosePage)(p);
            r
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// Cambia el texto de un objeto (vacio = lo quita) o, sin objeto, escribe texto nuevo en el punto.
    pub fn poner_texto(&self, pagina: i32, objeto: Option<i32>, texto: &str, u: f32, v: f32) -> Result<(), String> {
        let t16: Vec<u16> = texto.encode_utf16().chain(Some(0)).collect();
        usar(|l| unsafe {
            let x = l.extra.as_ref().ok_or(crate::i18n::tr(SIN_EDICION))?;
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return Err(crate::i18n::tr("No se pudo abrir la página").to_string());
            }
            let nuevo = |letra: &[u8], tam: f32, m: [f32; 6], c: [u32; 4], propio: bool| {
                let o = (x.NewText)(self.doc, letra.as_ptr() as *const i8, tam);
                if o.is_null() {
                    return false;
                }
                if (x.SetText)(o, t16.as_ptr()) == 0 {
                    (x.ObjDestroy)(o);
                    return false;
                }
                (x.ObjSetMatrix)(o, &m);
                (x.ObjSetFill)(o, c[0], c[1], c[2], c[3]);
                if propio {
                    (x.AddMark)(o, MARCA_C.as_ptr() as *const i8);
                }
                (x.InsertObject)(p, o);
                true
            };
            let quitar = |o: P| {
                let ok = (x.RemoveObject)(p, o) != 0;
                if ok {
                    (x.ObjDestroy)(o);
                }
                ok
            };
            let cambiar = |o: P| {
                // Las letras incrustadas suelen traer solo los signos que usa el documento. Si el texto
                // nuevo usa otros, se escribe con la letra estandar mas parecida.
                let (letra, incrustada) = fuente_objeto(x, o);
                let tp = (l.TextLoadPage)(p);
                let mut hay = std::collections::HashSet::new();
                for k in 0..(x.CountObjects)(p) {
                    let q = (x.GetObject)(p, k);
                    if !q.is_null() && (x.ObjType)(q) == 1 && fuente_objeto(x, q).0 == letra {
                        hay.extend(texto_objeto(x, q, tp).chars());
                    }
                }
                if !tp.is_null() {
                    (l.TextClosePage)(tp);
                }
                if !incrustada || texto.chars().all(|c| hay.contains(&c)) {
                    return (x.SetText)(o, t16.as_ptr()) != 0;
                }
                let (mut tam, mut m) = (12.0, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                let (mut r, mut g, mut b, mut a) = (0, 0, 0, 255);
                (x.ObjFontSize)(o, &mut tam);
                (x.ObjMatrix)(o, &mut m);
                (x.ObjFill)(o, &mut r, &mut g, &mut b, &mut a);
                nuevo(letra_estandar(&letra), tam, m, [r, g, b, a], es_propio(x, o)) && quitar(o)
            };
            let ok = match objeto {
                None if texto.trim().is_empty() => true,
                None => {
                    let (px, py) = de_norma(x, p, u, v);
                    nuevo(b"Helvetica\0", 12.0, [1.0, 0.0, 0.0, 1.0, px, py], [0, 0, 0, 255], true)
                }
                Some(i) => {
                    let o = (x.GetObject)(p, i);
                    if o.is_null() || (x.ObjType)(o) != 1 {
                        false
                    } else if texto.trim().is_empty() {
                        quitar(o)
                    } else {
                        cambiar(o)
                    }
                }
            };
            let ok = ok && (x.GenerateContent)(p) != 0;
            (l.ClosePage)(p);
            if ok {
                Ok(())
            } else {
                Err(crate::i18n::tr("No se pudo cambiar el texto").to_string())
            }
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }
}

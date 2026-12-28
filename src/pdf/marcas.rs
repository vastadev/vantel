//! Lo que hace falta para leer y trabajar un PDF sin cambiar su contenido: donde esta cada letra (para
//! elegir texto con el mouse), los resaltados y comentarios, los formularios y el orden de las paginas.
//!
//! Los resaltados y comentarios son anotaciones normales de PDF: se ven y se borran en cualquier otro
//! lector. Todo va en 0..1 sobre la pagina sin girar, con el origen arriba a la izquierda.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::PCSTR;
use windows::Win32::System::LibraryLoader::GetProcAddress;

use super::extra::{de_norma, de_u16, rect_norma};
use super::pdfium::{usar, Doc, Documento, Lib, Pagina, TextoPag};

type P = *mut c_void;

macro_rules! funciones {
    ($($n:ident = $s:literal : $t:ty;)*) => {
        #[allow(non_snake_case)]
        struct Fun { $($n: $t,)* }
        unsafe fn cargar(l: &Lib) -> Option<Fun> {
            Some(Fun { $($n: {
                let p = GetProcAddress(l.dll(), PCSTR(concat!($s, "\0").as_ptr()))?;
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(p)
            },)* })
        }
    };
}

funciones! {
    Unicode = "FPDFText_GetUnicode": unsafe extern "C" fn(TextoPag, i32) -> u32;
    CharBox = "FPDFText_GetCharBox": unsafe extern "C" fn(TextoPag, i32, *mut f64, *mut f64, *mut f64, *mut f64) -> i32;
    CreateAnnot = "FPDFPage_CreateAnnot": unsafe extern "C" fn(Pagina, i32) -> P;
    RemoveAnnot = "FPDFPage_RemoveAnnot": unsafe extern "C" fn(Pagina, i32) -> i32;
    SetColor = "FPDFAnnot_SetColor": unsafe extern "C" fn(P, i32, u32, u32, u32, u32) -> i32;
    GetColor = "FPDFAnnot_GetColor": unsafe extern "C" fn(P, i32, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
    SetRect = "FPDFAnnot_SetRect": unsafe extern "C" fn(P, *const [f32; 4]) -> i32;
    AppendQuad = "FPDFAnnot_AppendAttachmentPoints": unsafe extern "C" fn(P, *const [f32; 8]) -> i32;
    CountQuads = "FPDFAnnot_CountAttachmentPoints": unsafe extern "C" fn(P) -> usize;
    GetQuad = "FPDFAnnot_GetAttachmentPoints": unsafe extern "C" fn(P, usize, *mut [f32; 8]) -> i32;
    SetString = "FPDFAnnot_SetStringValue": unsafe extern "C" fn(P, *const i8, *const u16) -> i32;
    GetString = "FPDFAnnot_GetStringValue": unsafe extern "C" fn(P, *const i8, *mut u16, u32) -> u32;
    FormInit = "FPDFDOC_InitFormFillEnvironment": unsafe extern "C" fn(Doc, *mut Formulario) -> P;
    FormExit = "FPDFDOC_ExitFormFillEnvironment": unsafe extern "C" fn(P);
    FormType = "FPDF_GetFormType": unsafe extern "C" fn(Doc) -> i32;
    AfterLoad = "FORM_OnAfterLoadPage": unsafe extern "C" fn(Pagina, P);
    BeforeClose = "FORM_OnBeforeClosePage": unsafe extern "C" fn(Pagina, P);
    MouseDown = "FORM_OnLButtonDown": unsafe extern "C" fn(P, Pagina, i32, f64, f64) -> i32;
    MouseUp = "FORM_OnLButtonUp": unsafe extern "C" fn(P, Pagina, i32, f64, f64) -> i32;
    Focus = "FORM_SetFocusedAnnot": unsafe extern "C" fn(P, P) -> i32;
    SelectAll = "FORM_SelectAllText": unsafe extern "C" fn(P, Pagina) -> i32;
    Replace = "FORM_ReplaceSelection": unsafe extern "C" fn(P, Pagina, *const u16);
    KillFocus = "FORM_ForceToKillFocus": unsafe extern "C" fn(P) -> i32;
    SetIndex = "FORM_SetIndexSelected": unsafe extern "C" fn(P, Pagina, i32, i32) -> i32;
    FieldType = "FPDFAnnot_GetFormFieldType": unsafe extern "C" fn(P, P) -> i32;
    FieldValue = "FPDFAnnot_GetFormFieldValue": unsafe extern "C" fn(P, P, *mut u16, u32) -> u32;
    FieldFlags = "FPDFAnnot_GetFormFieldFlags": unsafe extern "C" fn(P, P) -> i32;
    OptionCount = "FPDFAnnot_GetOptionCount": unsafe extern "C" fn(P, P) -> i32;
    OptionLabel = "FPDFAnnot_GetOptionLabel": unsafe extern "C" fn(P, P, i32, *mut u16, u32) -> u32;
    IsChecked = "FPDFAnnot_IsChecked": unsafe extern "C" fn(P, P) -> i32;
    FormDraw = "FPDF_FFLDraw": unsafe extern "C" fn(P, P, Pagina, i32, i32, i32, i32, i32, i32);
    MovePages = "FPDF_MovePages": unsafe extern "C" fn(Doc, *const i32, u32, i32) -> i32;
}

/// Van todas o ninguna, como en `extra`.
fn fun(l: &Lib) -> Option<&'static Fun> {
    static F: OnceLock<Option<Fun>> = OnceLock::new();
    F.get_or_init(|| unsafe { cargar(l) }).as_ref()
}

/// FPDF_FORMFILLINFO. PDFium avisa aqui de lo que haria una ventana (cursores, relojes): como el
/// formulario se llena de una vez y no letra a letra, casi todo se ignora.
#[repr(C)]
struct Formulario {
    version: i32,
    release: Option<unsafe extern "C" fn(*mut Formulario)>,
    invalidar: unsafe extern "C" fn(*mut Formulario, Pagina, f64, f64, f64, f64),
    seleccion: Option<unsafe extern "C" fn(*mut Formulario, Pagina, f64, f64, f64, f64)>,
    cursor: unsafe extern "C" fn(*mut Formulario, i32),
    reloj: unsafe extern "C" fn(*mut Formulario, i32, P) -> i32,
    sin_reloj: unsafe extern "C" fn(*mut Formulario, i32),
    hora: unsafe extern "C" fn(*mut Formulario) -> [u16; 8],
    cambio: Option<unsafe extern "C" fn(*mut Formulario)>,
    pagina: unsafe extern "C" fn(*mut Formulario, Doc, i32) -> Pagina,
    pagina_actual: unsafe extern "C" fn(*mut Formulario, Doc) -> Pagina,
    giro: unsafe extern "C" fn(*mut Formulario, Pagina) -> i32,
    accion: unsafe extern "C" fn(*mut Formulario, *const i8),
    foco_texto: Option<unsafe extern "C" fn(*mut Formulario, *const u16, u32, i32)>,
    direccion: Option<unsafe extern "C" fn(*mut Formulario, *const i8)>,
    ir_a: Option<unsafe extern "C" fn(*mut Formulario, i32, i32, *mut f32, i32)>,
    js: P,
    /// Lo que las versiones nuevas agregan despues; en la version 1 PDFium no lo lee.
    _resto: [usize; 32],
    /// Nuestro: la pagina abierta, para responder `pagina`.
    abierta: Pagina,
}

unsafe extern "C" fn f_nada(_: *mut Formulario, _: Pagina, _: f64, _: f64, _: f64, _: f64) {}
unsafe extern "C" fn f_num(_: *mut Formulario, _: i32) {}
unsafe extern "C" fn f_reloj(_: *mut Formulario, _: i32, _: P) -> i32 {
    0
}
unsafe extern "C" fn f_hora(_: *mut Formulario) -> [u16; 8] {
    let t = windows::Win32::System::SystemInformation::GetLocalTime();
    [t.wYear, t.wMonth, t.wDayOfWeek, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds]
}
unsafe extern "C" fn f_pagina(f: *mut Formulario, _: Doc, _: i32) -> Pagina {
    (*f).abierta
}
unsafe extern "C" fn f_actual(f: *mut Formulario, _: Doc) -> Pagina {
    (*f).abierta
}
unsafe extern "C" fn f_giro(_: *mut Formulario, _: Pagina) -> i32 {
    0
}
unsafe extern "C" fn f_accion(_: *mut Formulario, _: *const i8) {}

/// Una letra y donde esta. Los saltos de linea van con el rectangulo de la letra anterior.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letra {
    pub c: char,
    pub r: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TipoMarca {
    Resaltado,
    Subrayado,
    Tachado,
    /// Un comentario suelto en la pagina.
    Nota,
}

impl TipoMarca {
    fn subtipo(self) -> i32 {
        match self {
            TipoMarca::Nota => 1,
            TipoMarca::Resaltado => 9,
            TipoMarca::Subrayado => 10,
            TipoMarca::Tachado => 12,
        }
    }
    fn de(s: i32) -> Option<Self> {
        Some(match s {
            1 => TipoMarca::Nota,
            9 => TipoMarca::Resaltado,
            // El ondulado se muestra y se borra igual que un subrayado.
            10 | 11 => TipoMarca::Subrayado,
            12 => TipoMarca::Tachado,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marca {
    /// Su lugar entre las anotaciones de la pagina.
    pub indice: i32,
    pub tipo: TipoMarca,
    pub rects: Vec<[f32; 4]>,
    pub color: u32,
    pub nota: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TipoCampo {
    Casilla,
    Opcion,
    Lista,
    Texto,
}

/// Un campo de formulario que se puede llenar.
#[derive(Clone, Debug, PartialEq)]
pub struct CampoForm {
    pub indice: i32,
    pub tipo: TipoCampo,
    pub rect: [f32; 4],
    pub valor: String,
    pub opciones: Vec<String>,
    pub marcado: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Valor {
    Texto(String),
    /// La opcion de una lista, por su lugar.
    Indice(i32),
    /// Un clic: casillas y botones de opcion.
    Alternar,
}

fn ancho(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

unsafe fn cadena(f: impl Fn(*mut u16, u32) -> u32) -> String {
    let n = f(std::ptr::null_mut(), 0);
    let mut b = vec![0u16; (n as usize / 2).max(1)];
    f(b.as_mut_ptr(), n);
    de_u16(&b)
}

fn sin_motor<T>() -> Result<T, String> {
    Err(crate::i18n::tr("Esta versión de PDFium no puede editar.").into())
}

/// Abre una pagina, corre `f` y la cierra.
unsafe fn con_pagina<R>(l: &Lib, doc: Doc, pag: i32, f: impl FnOnce(Pagina) -> R) -> Option<R> {
    let p = (l.LoadPage)(doc, pag);
    if p.is_null() {
        return None;
    }
    let r = f(p);
    (l.ClosePage)(p);
    Some(r)
}

/// Lo mismo, con el formulario del documento activo. `f` recibe (formulario, pagina).
unsafe fn con_formulario<R>(l: &Lib, x: &Fun, doc: Doc, pag: i32, f: impl FnOnce(P, Pagina) -> R) -> Option<R> {
    let mut info = Box::new(Formulario { version: 1, release: None, invalidar: f_nada, seleccion: None, cursor: f_num, reloj: f_reloj, sin_reloj: f_num, hora: f_hora, cambio: None, pagina: f_pagina, pagina_actual: f_actual, giro: f_giro, accion: f_accion, foco_texto: None, direccion: None, ir_a: None, js: std::ptr::null_mut(), _resto: [0; 32], abierta: std::ptr::null_mut() });
    let h = (x.FormInit)(doc, &mut *info);
    if h.is_null() {
        return None;
    }
    let r = con_pagina(l, doc, pag, |p| {
        info.abierta = p;
        (x.AfterLoad)(p, h);
        let r = f(h, p);
        // Al perder el foco el valor queda en el documento y se redibuja el campo.
        (x.KillFocus)(h);
        (x.BeforeClose)(p, h);
        r
    });
    (x.FormExit)(h);
    r
}

/// ¿Trae un formulario?
pub(super) unsafe fn hay_formulario(l: &Lib, doc: Doc) -> bool {
    fun(l).is_some_and(|x| (x.FormType)(doc) != 0)
}

/// Dibuja los campos encima de la pagina ya dibujada. PDFium los deja aparte: sin esto, un formulario
/// lleno se ve vacio.
pub(super) unsafe fn dibujar_campos(l: &Lib, doc: Doc, pag: i32, mapa: P, w: i32, h: i32, giro: i32, banderas: i32) {
    if let Some(x) = fun(l).filter(|x| (x.FormType)(doc) != 0) {
        con_formulario(l, x, doc, pag, |f, p| (x.FormDraw)(f, mapa, p, 0, 0, w, h, giro, banderas));
    }
}

impl Documento {
    /// Las letras de una pagina en su orden de lectura.
    pub fn letras(&self, pag: i32) -> Vec<Letra> {
        usar(|l| unsafe {
            let (Some(x), Some(e), Some(contar)) = (fun(l), l.extra.as_ref(), l.TextCountChars) else { return Vec::new() };
            con_pagina(l, self.doc, pag, |p| {
                let tp = (l.TextLoadPage)(p);
                if tp.is_null() {
                    return Vec::new();
                }
                let mut v: Vec<Letra> = Vec::new();
                for i in 0..contar(tp).clamp(0, 200_000) {
                    let Some(c) = char::from_u32((x.Unicode)(tp, i)).filter(|c| *c != '\r' && *c != '\0') else { continue };
                    let (mut a, mut b, mut c0, mut d) = (0.0, 0.0, 0.0, 0.0);
                    // izquierda, derecha, abajo, arriba
                    (x.CharBox)(tp, i, &mut a, &mut b, &mut c0, &mut d);
                    let vacia = (b - a).abs() < 1e-6 && (d - c0).abs() < 1e-6;
                    let r = match v.last() {
                        // Espacios que PDFium deduce y saltos de linea: pegados a la letra anterior.
                        Some(u) if vacia || c == '\n' => [u.r[2], u.r[1], u.r[2], u.r[3]],
                        _ => rect_norma(e, p, [a as f32, d as f32, b as f32, c0 as f32]),
                    };
                    v.push(Letra { c, r });
                }
                (l.TextClosePage)(tp);
                v
            })
            .unwrap_or_default()
        })
        .unwrap_or_default()
    }

    /// Resaltados, subrayados, tachados y comentarios de una pagina.
    pub fn marcas(&self, pag: i32) -> Vec<Marca> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return Vec::new() };
            con_pagina(l, self.doc, pag, |p| (0..(e.AnnotCount)(p).max(0)).filter_map(|i| {
                let a = (e.Annot)(p, i);
                if a.is_null() {
                    return None;
                }
                let m = TipoMarca::de((e.AnnotSubtype)(a)).map(|tipo| {
                    let mut rects = Vec::new();
                    for k in 0..(x.CountQuads)(a) {
                        let mut q = [0.0f32; 8];
                        if (x.GetQuad)(a, k, &mut q) != 0 {
                            let xs = [q[0], q[2], q[4], q[6]];
                            let ys = [q[1], q[3], q[5], q[7]];
                            let (f, g) = (|v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min), |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max));
                            rects.push(rect_norma(e, p, [f(xs), g(ys), g(xs), f(ys)]));
                        }
                    }
                    if rects.is_empty() {
                        let mut r = [0.0f32; 4];
                        (e.AnnotRect)(a, &mut r);
                        rects.push(rect_norma(e, p, r));
                    }
                    let (mut r, mut g, mut b, mut al) = (255, 212, 0, 255);
                    (x.GetColor)(a, 0, &mut r, &mut g, &mut b, &mut al);
                    Marca { indice: i, tipo, rects, color: r << 16 | g << 8 | b, nota: cadena(|b, n| (x.GetString)(a, c"Contents".as_ptr(), b, n)) }
                });
                (e.CloseAnnot)(a);
                m
            }).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default()
    }

    /// Agrega una marca. `rects`: una por linea de texto (en una nota, el punto donde va).
    pub fn marcar(&self, pag: i32, tipo: TipoMarca, rects: &[[f32; 4]], color: u32, nota: &str) -> Result<(), String> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return sin_motor() };
            con_pagina(l, self.doc, pag, |p| {
                let a = (x.CreateAnnot)(p, tipo.subtipo());
                if a.is_null() {
                    return sin_motor();
                }
                let (mut izq, mut arr, mut der, mut aba) = (f32::MAX, f32::MIN, f32::MIN, f32::MAX);
                for r in rects {
                    let ((x0, y0), (x1, y1)) = (de_norma(e, p, r[0], r[1]), de_norma(e, p, r[2], r[3]));
                    let (x0, x1, y0, y1) = (x0.min(x1), x0.max(x1), y0.max(y1), y0.min(y1));
                    // Una nota mide 20 puntos y su esquina de arriba queda en el punto.
                    let (x1, y1) = if tipo == TipoMarca::Nota { (x0 + 20.0, y0 - 20.0) } else { (x1, y1) };
                    (izq, arr, der, aba) = (izq.min(x0), arr.max(y0), der.max(x1), aba.min(y1));
                    if tipo != TipoMarca::Nota {
                        // Arriba izquierda, arriba derecha, abajo izquierda, abajo derecha.
                        (x.AppendQuad)(a, &[x0, y0, x1, y0, x0, y1, x1, y1]);
                    }
                }
                (x.SetRect)(a, &[izq, arr, der, aba]);
                (x.SetColor)(a, 0, color >> 16 & 255, color >> 8 & 255, color & 255, 255);
                if !nota.is_empty() {
                    (x.SetString)(a, c"Contents".as_ptr(), ancho(nota).as_ptr());
                }
                (e.CloseAnnot)(a);
                Ok(())
            })
            .unwrap_or_else(sin_motor)
        })
        .unwrap_or_else(sin_motor)
    }

    pub fn anotar(&self, pag: i32, indice: i32, nota: &str) -> Result<(), String> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return sin_motor() };
            con_pagina(l, self.doc, pag, |p| {
                let a = (e.Annot)(p, indice);
                if a.is_null() {
                    return sin_motor();
                }
                let r = (x.SetString)(a, c"Contents".as_ptr(), ancho(nota).as_ptr());
                (e.CloseAnnot)(a);
                if r != 0 { Ok(()) } else { sin_motor() }
            })
            .unwrap_or_else(sin_motor)
        })
        .unwrap_or_else(sin_motor)
    }

    pub fn desmarcar(&self, pag: i32, indice: i32) -> Result<(), String> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return sin_motor() };
            con_pagina(l, self.doc, pag, |p| {
                // Solo lo que se muestra como marca: nunca un enlace ni un campo.
                let a = (e.Annot)(p, indice);
                let es = !a.is_null() && TipoMarca::de((e.AnnotSubtype)(a)).is_some();
                if !a.is_null() {
                    (e.CloseAnnot)(a);
                }
                if es && (x.RemoveAnnot)(p, indice) != 0 { Ok(()) } else { sin_motor() }
            })
            .unwrap_or_else(sin_motor)
        })
        .unwrap_or_else(sin_motor)
    }

    /// Los campos de una pagina que se pueden llenar (los de solo lectura no aparecen).
    pub fn campos(&self, pag: i32) -> Vec<CampoForm> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return Vec::new() };
            // 0 = sin formulario: ni se arma el entorno.
            if (x.FormType)(self.doc) == 0 {
                return Vec::new();
            }
            con_formulario(l, x, self.doc, pag, |h, p| (0..(e.AnnotCount)(p).max(0)).filter_map(|i| {
                let a = (e.Annot)(p, i);
                if a.is_null() {
                    return None;
                }
                let tipo = match (x.FieldType)(h, a) {
                    2 => Some(TipoCampo::Casilla),
                    3 => Some(TipoCampo::Opcion),
                    4 | 5 => Some(TipoCampo::Lista),
                    6 => Some(TipoCampo::Texto),
                    _ => None,
                };
                let r = tipo.filter(|_| (x.FieldFlags)(h, a) & 1 == 0).map(|tipo| {
                    let mut r = [0.0f32; 4];
                    (e.AnnotRect)(a, &mut r);
                    let n = if tipo == TipoCampo::Lista { (x.OptionCount)(h, a).clamp(0, 500) } else { 0 };
                    CampoForm {
                        indice: i,
                        tipo,
                        rect: rect_norma(e, p, r),
                        valor: cadena(|b, n| (x.FieldValue)(h, a, b, n)),
                        opciones: (0..n).map(|k| cadena(|b, n| (x.OptionLabel)(h, a, k, b, n))).collect(),
                        marcado: (x.IsChecked)(h, a) != 0,
                    }
                });
                (e.CloseAnnot)(a);
                r
            }).collect())
            .unwrap_or_default()
        })
        .unwrap_or_default()
    }

    /// Llena un campo como lo haria una persona: asi PDFium redibuja el campo y respeta los grupos.
    pub fn llenar(&self, pag: i32, indice: i32, valor: &Valor) -> Result<(), String> {
        usar(|l| unsafe {
            let (Some(x), Some(e)) = (fun(l), l.extra.as_ref()) else { return sin_motor() };
            con_formulario(l, x, self.doc, pag, |h, p| {
                let a = (e.Annot)(p, indice);
                if a.is_null() {
                    return sin_motor();
                }
                let bien = match valor {
                    Valor::Alternar => {
                        let mut r = [0.0f32; 4];
                        (e.AnnotRect)(a, &mut r);
                        let (cx, cy) = ((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0);
                        (x.MouseDown)(h, p, 0, cx, cy);
                        (x.MouseUp)(h, p, 0, cx, cy);
                        true
                    }
                    Valor::Texto(t) => {
                        let ok = (x.Focus)(h, a) != 0;
                        if ok {
                            (x.SelectAll)(h, p);
                            (x.Replace)(h, p, ancho(t).as_ptr());
                        }
                        ok
                    }
                    Valor::Indice(i) => (x.Focus)(h, a) != 0 && (x.SetIndex)(h, p, *i, 1) != 0,
                };
                (e.CloseAnnot)(a);
                if bien { Ok(()) } else { Err(crate::i18n::tr("No se pudo llenar ese campo").to_string()) }
            })
            .unwrap_or_else(sin_motor)
        })
        .unwrap_or_else(sin_motor)
    }

    /// Lleva la pagina `de` al lugar `a` (contado sin ella).
    pub fn mover_pagina(&self, de: i32, a: i32) -> Result<(), String> {
        usar(|l| unsafe {
            let Some(x) = fun(l) else { return sin_motor() };
            if (x.MovePages)(self.doc, &de, 1, a) != 0 { Ok(()) } else { Err(crate::i18n::tr("No se pudo mover la página").to_string()) }
        })
        .unwrap_or_else(sin_motor)
    }
}

/// Las palabras que reconocio Windows en una foto de la pagina, como si fueran letras del documento.
/// `l`: por linea, cada palabra y su rectangulo en pixeles.
pub fn de_palabras(l: &[Vec<(String, [f32; 4])>], w: f32, h: f32) -> Vec<Letra> {
    let mut v: Vec<Letra> = Vec::new();
    for (i, linea) in l.iter().enumerate() {
        for (j, (t, r)) in linea.iter().enumerate() {
            let ([x0, y0, x1, y1], n) = (*r, t.chars().count().max(1) as f32);
            if let (true, Some(u)) = (i + j > 0, v.last().copied()) {
                let r = if j == 0 { [u.r[2], u.r[1], u.r[2], u.r[3]] } else { [u.r[2], y0 / h, x0 / w, y1 / h] };
                v.push(Letra { c: if j == 0 { '\n' } else { ' ' }, r });
            }
            // Dentro de la palabra se reparten parejo.
            v.extend(t.chars().enumerate().map(|(k, c)| Letra { c, r: [(x0 + (x1 - x0) * k as f32 / n) / w, y0 / h, (x0 + (x1 - x0) * (k + 1) as f32 / n) / w, y1 / h] }));
        }
    }
    v
}

/// Junta las letras elegidas en un rectangulo por linea, para pintarlas o marcarlas.
pub fn lineas(l: &[Letra]) -> Vec<[f32; 4]> {
    let mut v: Vec<[f32; 4]> = Vec::new();
    for x in l.iter().filter(|x| x.r[2] > x.r[0] && x.c != '\n') {
        let r = x.r;
        match v.last_mut() {
            // La misma linea: se traslapan a lo alto y sigue hacia la derecha, sin saltar a otra columna.
            Some(u) if r[1] < u[3] - (u[3] - u[1]).min(r[3] - r[1]) * 0.4 && r[3] > u[1] + (u[3] - u[1]).min(r[3] - r[1]) * 0.4 && r[0] >= u[0] - 0.002 && r[0] - u[2] < 0.06 => {
                *u = [u[0], u[1].min(r[1]), u[2].max(r[2]), u[3].max(r[3])];
            }
            _ => v.push(r),
        }
    }
    v
}

/// El texto elegido, como para pegarlo: sin guiones de corte de linea.
pub fn texto(l: &[Letra]) -> String {
    let t: String = l.iter().map(|x| x.c).collect();
    // U+FFFE y U+00AD: PDFium marca asi un guion que solo corta la palabra al final de la linea.
    t.replace("\u{FFFE}\n", "").replace("\u{00AD}\n", "").replace(['\u{FFFE}', '\u{00AD}'], "").trim_end_matches('\n').to_string()
}

/// La letra mas cercana a un punto y si de verdad esta encima de texto. `prop`: alto / ancho de la pagina.
pub fn cerca(l: &[Letra], x: f32, y: f32, prop: f32) -> Option<(usize, bool)> {
    let dist = |r: &[f32; 4]| {
        let dx = (r[0] - x).max(x - r[2]).max(0.0);
        let dy = (r[1] - y).max(y - r[3]).max(0.0) * prop;
        // Cambiar de linea cuesta mas que alejarse por ella.
        (dx, dy, dx + dy * 4.0)
    };
    let (i, d) = l.iter().enumerate().filter(|(_, a)| a.r[2] > a.r[0]).map(|(i, a)| (i, dist(&a.r))).min_by(|a, b| a.1 .2.total_cmp(&b.1 .2))?;
    let alto = (l[i].r[3] - l[i].r[1]) * prop;
    Some((i, d.0 < alto * 1.2 && d.1 < alto * 0.35))
}

/// La palabra que contiene la letra `i`: [desde, hasta).
pub fn palabra(l: &[Letra], i: usize) -> (usize, usize) {
    let es = |c: char| c.is_alphanumeric() || c == '_';
    if !l.get(i).is_some_and(|x| es(x.c)) {
        return (i, (i + 1).min(l.len()));
    }
    let a = l[..i].iter().rposition(|x| !es(x.c)).map_or(0, |k| k + 1);
    let b = l[i..].iter().position(|x| !es(x.c)).map_or(l.len(), |k| i + k);
    (a, b)
}

/// La linea que contiene la letra `i`: [desde, hasta).
pub fn linea(l: &[Letra], i: usize) -> (usize, usize) {
    let a = l[..i.min(l.len())].iter().rposition(|x| x.c == '\n').map_or(0, |k| k + 1);
    let b = l[i.min(l.len())..].iter().position(|x| x.c == '\n').map_or(l.len(), |k| i + k);
    (a, b)
}


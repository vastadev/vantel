//! Enlace minimo con PDFium (el motor de PDF de Chrome), cargado en tiempo de ejecucion.
//!
//! `pdfium.dll` va junto a `vantel.exe` y se carga con su ruta completa (nunca se busca en el
//! PATH ni en la carpeta actual, para que no se pueda colar otro DLL). Si falta, solo el visor
//! de PDF queda sin funcionar y lo avisa; el resto de Vantel no lo nota.
//!
//! PDFium no es seguro entre hilos: todo lo que lo usa pasa por un candado global (`usar`).

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows::core::{HSTRING, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};

use super::extra::Entrada;

pub type Doc = *mut c_void;
pub type Pagina = *mut c_void;
pub type Mapa = *mut c_void;
pub type TextoPag = *mut c_void;
pub type Busqueda = *mut c_void;
pub type Marcador = *mut c_void;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Tam {
    pub w: f32,
    pub h: f32,
}

/// Errores de FPDF_GetLastError.
pub const ERR_CLAVE: u32 = 4;

/// Banderas de dibujo.
pub const ANOTACIONES: i32 = 0x01;
pub const TEXTO_LCD: i32 = 0x02;

#[allow(non_snake_case)]
pub struct Lib {
    _dll: HMODULE,
    pub InitLibrary: unsafe extern "C" fn(),
    pub GetLastError: unsafe extern "C" fn() -> u32,
    pub LoadMemDocument64: unsafe extern "C" fn(*const c_void, usize, *const i8) -> Doc,
    pub CloseDocument: unsafe extern "C" fn(Doc),
    pub GetPageCount: unsafe extern "C" fn(Doc) -> i32,
    pub GetPageSizeByIndexF: unsafe extern "C" fn(Doc, i32, *mut Tam) -> i32,
    pub LoadPage: unsafe extern "C" fn(Doc, i32) -> Pagina,
    pub ClosePage: unsafe extern "C" fn(Pagina),
    pub BitmapCreate: unsafe extern "C" fn(i32, i32, i32) -> Mapa,
    pub BitmapFillRect: unsafe extern "C" fn(Mapa, i32, i32, i32, i32, u32),
    pub BitmapGetBuffer: unsafe extern "C" fn(Mapa) -> *mut u8,
    pub BitmapGetStride: unsafe extern "C" fn(Mapa) -> i32,
    pub BitmapDestroy: unsafe extern "C" fn(Mapa),
    pub RenderPageBitmap: unsafe extern "C" fn(Mapa, Pagina, i32, i32, i32, i32, i32, i32),
    pub TextLoadPage: unsafe extern "C" fn(Pagina) -> TextoPag,
    pub TextClosePage: unsafe extern "C" fn(TextoPag),
    pub TextFindStart: unsafe extern "C" fn(TextoPag, *const u16, u32, i32) -> Busqueda,
    pub TextFindNext: unsafe extern "C" fn(Busqueda) -> i32,
    pub TextGetSchResultIndex: unsafe extern "C" fn(Busqueda) -> i32,
    pub TextGetSchCount: unsafe extern "C" fn(Busqueda) -> i32,
    pub TextFindClose: unsafe extern "C" fn(Busqueda),
    pub TextCountRects: unsafe extern "C" fn(TextoPag, i32, i32) -> i32,
    pub TextGetRect: unsafe extern "C" fn(TextoPag, i32, *mut f64, *mut f64, *mut f64, *mut f64) -> i32,
    pub BookmarkGetFirstChild: unsafe extern "C" fn(Doc, Marcador) -> Marcador,
    pub BookmarkGetNextSibling: unsafe extern "C" fn(Doc, Marcador) -> Marcador,
    pub BookmarkGetTitle: unsafe extern "C" fn(Marcador, *mut c_void, u32) -> u32,
    pub BookmarkGetDest: unsafe extern "C" fn(Doc, Marcador) -> *mut c_void,
    pub BookmarkGetAction: unsafe extern "C" fn(Marcador) -> *mut c_void,
    pub ActionGetDest: unsafe extern "C" fn(Doc, *mut c_void) -> *mut c_void,
    pub DestGetDestPageIndex: unsafe extern "C" fn(Doc, *mut c_void) -> i32,
    pub GetMetaText: unsafe extern "C" fn(Doc, *const i8, *mut c_void, u32) -> u32,
    // Opcionales (exportar, editar paginas, imprimir): si faltan, solo esas opciones no andan.
    pub TextCountChars: Option<unsafe extern "C" fn(TextoPag) -> i32>,
    pub TextGetText: Option<unsafe extern "C" fn(TextoPag, i32, i32, *mut u16) -> i32>,
    pub CreateNewDocument: Option<unsafe extern "C" fn() -> Doc>,
    pub ImportPages: Option<unsafe extern "C" fn(Doc, Doc, *const i8, i32) -> i32>,
    pub SaveAsCopy: Option<unsafe extern "C" fn(Doc, *mut Escritor, u32) -> i32>,
    pub PageSetRotation: Option<unsafe extern "C" fn(Pagina, i32)>,
    pub PageGetRotation: Option<unsafe extern "C" fn(Pagina) -> i32>,
    pub PageDelete: Option<unsafe extern "C" fn(Doc, i32)>,
    pub extra: Option<super::extra::Extra>,
    pub RenderPage: Option<unsafe extern "C" fn(*mut c_void, Pagina, i32, i32, i32, i32, i32, i32)>,
}

/// FPDF_FILEWRITE: PDFium llama a `escribir` con cada pedazo del archivo.
#[repr(C)]
pub struct Escritor {
    version: i32,
    escribir: unsafe extern "C" fn(*mut Escritor, *const c_void, u32) -> i32,
    datos: Vec<u8>,
}

unsafe extern "C" fn escribir_pedazo(w: *mut Escritor, d: *const c_void, n: u32) -> i32 {
    (*w).datos.extend_from_slice(std::slice::from_raw_parts(d as *const u8, n as usize));
    1
}

/// El documento completo como archivo.
pub(super) unsafe fn bytes_doc(l: &Lib, doc: Doc) -> Result<Vec<u8>, String> {
    let f = l.SaveAsCopy.ok_or(crate::i18n::tr("PDFium no puede guardar"))?;
    let mut w = Escritor { version: 1, escribir: escribir_pedazo, datos: Vec::new() };
    if f(doc, &mut w, 0) == 0 {
        return Err(crate::i18n::tr("PDFium no pudo guardar el documento").into());
    }
    Ok(w.datos)
}

/// Guarda un documento en `destino`.
unsafe fn guardar_doc(l: &Lib, doc: Doc, destino: &std::path::Path) -> Result<(), String> {
    std::fs::write(destino, bytes_doc(l, doc)?).map_err(|e| e.to_string())
}

// Los punteros de funcion y el modulo se pueden compartir: el uso real pasa por el candado.
impl Lib {
    pub(super) fn dll(&self) -> HMODULE {
        self._dll
    }
}

unsafe impl Send for Lib {}
unsafe impl Sync for Lib {}

/// PDFium no trae firma. En su lugar, `vantel.exe` (que si va firmado) sabe cual es el SHA-256 de la
/// version con que se publico y no carga ninguna otra.
fn es_el_nuestro(ruta: &std::path::Path) -> Option<std::fs::File> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    // 1 = los demas pueden leerlo, pero no escribirlo ni borrarlo.
    let mut f = std::fs::OpenOptions::new().read(true).share_mode(1).open(ruta).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let mut h = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &b, &mut h) }.ok().ok()?;
    let es: String = h.iter().map(|x| format!("{x:02x}")).collect();
    if es != include_str!("../../vendor/pdfium/SHA256").trim() {
        crate::config::log(&format!("PDF: {} no es el que trae Vantel (SHA-256 {es}); no se carga", ruta.display()));
        return None;
    }
    Some(f)
}

fn cargar() -> Option<Lib> {
    let exe = std::env::current_exe().ok()?;
    // Las pruebas corren desde una carpeta interna de cargo: usan el del repositorio.
    let ruta = if cfg!(test) { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium/pdfium.dll") } else { exe.parent()?.join("pdfium.dll") };
    if !ruta.is_file() {
        crate::config::log(&format!("PDF: no esta {}", ruta.display()));
        return None;
    }
    // Mientras esto siga abierto nadie puede cambiar el archivo entre que se revisa y se carga.
    let _abierto = es_el_nuestro(&ruta)?;
    unsafe {
        let dll = LoadLibraryExW(&HSTRING::from(ruta.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
        macro_rules! f {
            ($n:literal) => {{
                let p = GetProcAddress(dll, PCSTR(concat!($n, "\0").as_ptr()));
                match p {
                    Some(p) => std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(p),
                    None => {
                        crate::config::log(concat!("PDF: falta la funcion ", $n));
                        return None;
                    }
                }
            }};
        }
        macro_rules! opc {
            ($n:literal) => {{
                GetProcAddress(dll, PCSTR(concat!($n, "\0").as_ptr())).map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(p))
            }};
        }
        let lib = Lib {
            _dll: dll,
            InitLibrary: f!("FPDF_InitLibrary"),
            GetLastError: f!("FPDF_GetLastError"),
            LoadMemDocument64: f!("FPDF_LoadMemDocument64"),
            CloseDocument: f!("FPDF_CloseDocument"),
            GetPageCount: f!("FPDF_GetPageCount"),
            GetPageSizeByIndexF: f!("FPDF_GetPageSizeByIndexF"),
            LoadPage: f!("FPDF_LoadPage"),
            ClosePage: f!("FPDF_ClosePage"),
            BitmapCreate: f!("FPDFBitmap_Create"),
            BitmapFillRect: f!("FPDFBitmap_FillRect"),
            BitmapGetBuffer: f!("FPDFBitmap_GetBuffer"),
            BitmapGetStride: f!("FPDFBitmap_GetStride"),
            BitmapDestroy: f!("FPDFBitmap_Destroy"),
            RenderPageBitmap: f!("FPDF_RenderPageBitmap"),
            TextLoadPage: f!("FPDFText_LoadPage"),
            TextClosePage: f!("FPDFText_ClosePage"),
            TextFindStart: f!("FPDFText_FindStart"),
            TextFindNext: f!("FPDFText_FindNext"),
            TextGetSchResultIndex: f!("FPDFText_GetSchResultIndex"),
            TextGetSchCount: f!("FPDFText_GetSchCount"),
            TextFindClose: f!("FPDFText_FindClose"),
            TextCountRects: f!("FPDFText_CountRects"),
            TextGetRect: f!("FPDFText_GetRect"),
            BookmarkGetFirstChild: f!("FPDFBookmark_GetFirstChild"),
            BookmarkGetNextSibling: f!("FPDFBookmark_GetNextSibling"),
            BookmarkGetTitle: f!("FPDFBookmark_GetTitle"),
            BookmarkGetDest: f!("FPDFBookmark_GetDest"),
            BookmarkGetAction: f!("FPDFBookmark_GetAction"),
            ActionGetDest: f!("FPDFAction_GetDest"),
            DestGetDestPageIndex: f!("FPDFDest_GetDestPageIndex"),
            GetMetaText: f!("FPDF_GetMetaText"),
            TextCountChars: opc!("FPDFText_CountChars"),
            TextGetText: opc!("FPDFText_GetText"),
            CreateNewDocument: opc!("FPDF_CreateNewDocument"),
            ImportPages: opc!("FPDF_ImportPages"),
            SaveAsCopy: opc!("FPDF_SaveAsCopy"),
            PageSetRotation: opc!("FPDFPage_SetRotation"),
            PageGetRotation: opc!("FPDFPage_GetRotation"),
            PageDelete: opc!("FPDFPage_Delete"),
            RenderPage: opc!("FPDF_RenderPage"),
            extra: super::extra::Extra::cargar(dll),
        };
        (lib.InitLibrary)();
        Some(lib)
    }
}

fn lib() -> Option<&'static Lib> {
    static L: OnceLock<Option<Lib>> = OnceLock::new();
    L.get_or_init(cargar).as_ref()
}

/// Ejecuta `f` con PDFium, de a un hilo por vez. None si PDFium no esta.
pub fn usar<R>(f: impl FnOnce(&Lib) -> R) -> Option<R> {
    static CANDADO: Mutex<()> = Mutex::new(());
    let l = lib()?;
    let _g = CANDADO.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(l))
}

pub fn disponible() -> bool {
    lib().is_some()
}

/// Documento abierto. Guarda los bytes del archivo: PDFium los lee mientras el documento vive.
pub struct Documento {
    /// Se tapo algo: al escribirlo hay que descartar los objetos sueltos.
    pub(super) barrer: std::cell::Cell<bool>,
    pub doc: Doc,
    _bytes: Vec<u8>,
    pub(super) gotoe: std::cell::OnceCell<super::gotoe::Mapa>,
}

unsafe impl Send for Documento {}

#[derive(Debug, PartialEq)]
pub enum ErrorAbrir {
    SinMotor,
    Archivo(String),
    Clave,
    Danado,
}

impl Documento {
    pub fn abrir(ruta: &std::path::Path, clave: &str) -> Result<Self, ErrorAbrir> {
        if super::obrar::es_comic(ruta) {
            return Self::de_bytes(super::obrar::comic(ruta).map_err(ErrorAbrir::Archivo)?, "");
        }
        Self::de_bytes(std::fs::read(ruta).map_err(|e| ErrorAbrir::Archivo(e.to_string()))?, clave)
    }

    pub fn de_bytes(bytes: Vec<u8>, clave: &str) -> Result<Self, ErrorAbrir> {
        let c = std::ffi::CString::new(clave).unwrap_or_default();
        usar(|l| unsafe {
            let doc = (l.LoadMemDocument64)(bytes.as_ptr() as *const c_void, bytes.len(), if clave.is_empty() { std::ptr::null() } else { c.as_ptr() });
            if doc.is_null() {
                return Err(if (l.GetLastError)() == ERR_CLAVE { ErrorAbrir::Clave } else { ErrorAbrir::Danado });
            }
            Ok(doc)
        })
        .unwrap_or(Err(ErrorAbrir::SinMotor))
        .map(|doc| Documento { doc, _bytes: bytes, gotoe: Default::default(), barrer: Default::default() })
    }

    /// Tamano de cada pagina en puntos (1/72 de pulgada).
    pub fn tamanos(&self) -> Vec<Tam> {
        usar(|l| unsafe {
            let n = (l.GetPageCount)(self.doc).max(0);
            (0..n)
                .map(|i| {
                    let mut t = Tam::default();
                    if (l.GetPageSizeByIndexF)(self.doc, i, &mut t) == 0 || t.w <= 0.0 || t.h <= 0.0 {
                        t = Tam { w: 612.0, h: 792.0 };
                    }
                    t
                })
                .collect()
        })
        .unwrap_or_default()
    }

    /// Dibuja una pagina a `w` x `h` pixeles (BGRA, opaco) con giro 0-3 (cuartos de vuelta).
    pub fn dibujar(&self, pagina: i32, w: i32, h: i32, giro: i32, oscuro: bool) -> Option<Vec<u8>> {
        if w <= 0 || h <= 0 || (w as i64) * (h as i64) > 80_000_000 {
            return None;
        }
        usar(|l| unsafe {
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return None;
            }
            let m = (l.BitmapCreate)(w, h, 1);
            if m.is_null() {
                (l.ClosePage)(p);
                return None;
            }
            (l.BitmapFillRect)(m, 0, 0, w, h, 0xFFFF_FFFF);
            (l.RenderPageBitmap)(m, p, 0, 0, w, h, giro, ANOTACIONES | TEXTO_LCD);
            super::marcas::dibujar_campos(l, self.doc, pagina, m, w, h, giro, ANOTACIONES | TEXTO_LCD);
            let paso = (l.BitmapGetStride)(m) as usize;
            let buf = (l.BitmapGetBuffer)(m);
            let mut v = vec![0u8; w as usize * h as usize * 4];
            for y in 0..h as usize {
                let src = std::slice::from_raw_parts(buf.add(y * paso), w as usize * 4);
                v[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(src);
            }
            (l.BitmapDestroy)(m);
            (l.ClosePage)(p);
            for px in v.chunks_exact_mut(4) {
                if oscuro {
                    // Modo oscuro: se invierte el brillo y se calienta un poco el negro para cansar menos la vista.
                    px[0] = 255 - px[0];
                    px[1] = 255 - px[1];
                    px[2] = 255 - px[2];
                    px[0] = (px[0] as u16 * 225 / 255 + 22) as u8;
                    px[1] = (px[1] as u16 * 225 / 255 + 24) as u8;
                    px[2] = (px[2] as u16 * 225 / 255 + 27) as u8;
                }
                px[3] = 255;
            }
            Some(v)
        })
        .flatten()
    }

    /// Texto de una pagina (sin formato).
    pub fn texto_pagina(&self, pagina: i32) -> String {
        usar(|l| unsafe {
            let (Some(contar), Some(leer)) = (l.TextCountChars, l.TextGetText) else { return String::new() };
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return String::new();
            }
            let tp = (l.TextLoadPage)(p);
            let mut s = String::new();
            if !tp.is_null() {
                let n = contar(tp).max(0);
                let mut buf = vec![0u16; n as usize + 1];
                let k = leer(tp, 0, n, buf.as_mut_ptr()).max(1) as usize - 1;
                s = String::from_utf16_lossy(&buf[..k.min(buf.len())]).replace('\r', "");
                (l.TextClosePage)(tp);
            }
            (l.ClosePage)(p);
            s
        })
        .unwrap_or_default()
    }

    /// Paginas nuevas (rango "1,3,5-7"; None = todas) de este documento y, si se da, de otro.
    pub fn exportar(&self, rango: Option<&str>, otro: Option<&Documento>, destino: &std::path::Path) -> Result<(), String> {
        let r = rango.map(|s| std::ffi::CString::new(s).unwrap_or_default());
        usar(|l| unsafe {
            let (Some(nuevo), Some(importar)) = (l.CreateNewDocument, l.ImportPages) else { return Err(crate::i18n::tr("PDFium no puede crear documentos").to_string()) };
            let d = nuevo();
            if d.is_null() {
                return Err(crate::i18n::tr("No se pudo crear el documento").into());
            }
            let mut ok = importar(d, self.doc, r.as_ref().map(|c| c.as_ptr()).unwrap_or(std::ptr::null()), 0) != 0;
            if let (true, Some(o)) = (ok, otro) {
                ok = importar(d, o.doc, std::ptr::null(), (l.GetPageCount)(d)) != 0;
            }
            let res = if ok { guardar_doc(l, d, destino) } else { Err(crate::i18n::tr("No se pudieron copiar las páginas").into()) };
            (l.CloseDocument)(d);
            res
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// Gira paginas (None = todas) un cuarto de vuelta a la derecha, en memoria.
    pub fn girar(&self, pagina: Option<i32>) -> Result<(), String> {
        usar(|l| unsafe {
            let (Some(poner), Some(leer)) = (l.PageSetRotation, l.PageGetRotation) else { return Err(crate::i18n::tr("PDFium no puede girar páginas").to_string()) };
            let n = (l.GetPageCount)(self.doc);
            for i in 0..n {
                if pagina.is_some_and(|p| p != i) {
                    continue;
                }
                let p = (l.LoadPage)(self.doc, i);
                if !p.is_null() {
                    poner(p, (leer(p) + 1) % 4);
                    (l.ClosePage)(p);
                }
            }
            Ok(())
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// Quita una pagina, en memoria.
    pub fn eliminar(&self, pagina: i32) -> Result<(), String> {
        usar(|l| unsafe {
            let f = l.PageDelete.ok_or(crate::i18n::tr("PDFium no puede eliminar páginas"))?;
            if (l.GetPageCount)(self.doc) <= 1 {
                return Err(crate::i18n::tr("No se puede eliminar la única página").into());
            }
            f(self.doc, pagina);
            Ok(())
        })
        .unwrap_or(Err(crate::i18n::tr("Falta PDFium").into()))
    }

    /// Imprime paginas [desde, hasta] en un HDC de impresora (ya con StartDoc hecho por quien llama).
    pub fn imprimir_pagina(&self, hdc: *mut c_void, pagina: i32, x: i32, y: i32, w: i32, h: i32) -> bool {
        // Los campos de un formulario solo se dibujan en una imagen: la pagina se manda como foto.
        if usar(|l| unsafe { super::marcas::hay_formulario(l, self.doc) }) == Some(true) {
            use windows::Win32::Graphics::Gdi::{StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HDC, SRCCOPY};
            let k = (30_000_000.0 / (w as f32 * h as f32)).sqrt().min(1.0);
            let (pw, ph) = ((w as f32 * k) as i32, (h as f32 * k) as i32);
            let Some(px) = self.dibujar(pagina, pw, ph, 0, false) else { return false };
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: pw, biHeight: -ph, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            return unsafe { StretchDIBits(HDC(hdc), x, y, w, h, 0, 0, pw, ph, Some(px.as_ptr() as *const _), &i, DIB_RGB_COLORS, SRCCOPY) } > 0;
        }
        usar(|l| unsafe {
            let Some(f) = l.RenderPage else { return false };
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return false;
            }
            // 0x800 = FPDF_PRINTING
            f(hdc, p, x, y, w, h, 0, ANOTACIONES | 0x800);
            (l.ClosePage)(p);
            true
        })
        .unwrap_or(false)
    }

    /// Busca `texto` en una pagina. Devuelve, por cada coincidencia, sus rectangulos en
    /// coordenadas de la pagina sin girar y normalizadas (0..1, origen arriba a la izquierda).
    pub fn buscar(&self, pagina: i32, texto: &str, tam: Tam) -> Vec<Vec<[f32; 4]>> {
        let q: Vec<u16> = texto.encode_utf16().chain(Some(0)).collect();
        usar(|l| unsafe {
            let mut res = Vec::new();
            let p = (l.LoadPage)(self.doc, pagina);
            if p.is_null() {
                return res;
            }
            let tp = (l.TextLoadPage)(p);
            if !tp.is_null() {
                let b = (l.TextFindStart)(tp, q.as_ptr(), 0, 0);
                if !b.is_null() {
                    while (l.TextFindNext)(b) != 0 && res.len() < 2000 {
                        let i = (l.TextGetSchResultIndex)(b);
                        let n = (l.TextGetSchCount)(b);
                        let nr = (l.TextCountRects)(tp, i, n);
                        let mut rs = Vec::new();
                        for k in 0..nr.max(0) {
                            let (mut a, mut t, mut r, mut bo) = (0.0, 0.0, 0.0, 0.0);
                            if (l.TextGetRect)(tp, k, &mut a, &mut t, &mut r, &mut bo) != 0 {
                                rs.push([a as f32 / tam.w, 1.0 - t as f32 / tam.h, r as f32 / tam.w, 1.0 - bo as f32 / tam.h]);
                            }
                        }
                        if !rs.is_empty() {
                            res.push(rs);
                        }
                    }
                    (l.TextFindClose)(b);
                }
                (l.TextClosePage)(tp);
            }
            (l.ClosePage)(p);
            res
        })
        .unwrap_or_default()
    }

    /// Indice (marcadores) aplanado.
    pub fn indice(&self) -> Vec<Entrada> {
        usar(|l| unsafe {
            let mut v = Vec::new();
            fn recorrer(l: &Lib, d: &Documento, padre: Marcador, nivel: usize, v: &mut Vec<Entrada>) {
                let doc = d.doc;
                unsafe {
                    let mut m = (l.BookmarkGetFirstChild)(doc, padre);
                    let mut vistos = 0;
                    while !m.is_null() && v.len() < 5000 && vistos < 5000 {
                        vistos += 1;
                        let n = (l.BookmarkGetTitle)(m, std::ptr::null_mut(), 0);
                        let mut buf = vec![0u16; (n as usize / 2).max(1)];
                        (l.BookmarkGetTitle)(m, buf.as_mut_ptr() as *mut c_void, n);
                        let titulo = String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string();
                        let destino = d.destino(l, (l.BookmarkGetDest)(doc, m), (l.BookmarkGetAction)(m), || d.camino_titulo(l, &titulo));
                        v.push(Entrada { nivel, titulo, destino });
                        if nivel < 12 {
                            recorrer(l, d, m, nivel + 1, v);
                        }
                        m = (l.BookmarkGetNextSibling)(doc, m);
                    }
                }
            }
            recorrer(l, self, std::ptr::null_mut(), 0, &mut v);
            v
        })
        .unwrap_or_default()
    }

    pub fn titulo(&self) -> String {
        usar(|l| unsafe {
            let k = b"Title\0";
            let n = (l.GetMetaText)(self.doc, k.as_ptr() as *const i8, std::ptr::null_mut(), 0);
            if n <= 2 {
                return String::new();
            }
            let mut buf = vec![0u16; n as usize / 2];
            (l.GetMetaText)(self.doc, k.as_ptr() as *const i8, buf.as_mut_ptr() as *mut c_void, n);
            String::from_utf16_lossy(&buf).trim_end_matches('\0').trim().to_string()
        })
        .unwrap_or_default()
    }
}

impl Drop for Documento {
    fn drop(&mut self) {
        let d = self.doc;
        usar(|l| unsafe { (l.CloseDocument)(d) });
    }
}

/// Primera pagina de un PDF como imagen BGRA de hasta `lado` pixeles (para la vista previa).
pub fn primera_pagina(ruta: &std::path::Path, lado: i32) -> Option<(i32, i32, Vec<u8>)> {
    pagina_de(ruta, 0, lado).map(|p| p.0)
}

/// Una pagina cualquiera, y cuantas tiene el documento.
#[allow(clippy::type_complexity)]
pub fn pagina_de(ruta: &std::path::Path, n: usize, lado: i32) -> Option<((i32, i32, Vec<u8>), usize)> {
    let d = Documento::abrir(ruta, "").ok()?;
    let l = d.tamanos();
    let n = n.min(l.len().saturating_sub(1));
    let t = *l.get(n)?;
    let k = lado as f32 / t.w.max(t.h);
    let (w, h) = ((t.w * k).round() as i32, (t.h * k).round() as i32);
    d.dibujar(n as i32, w, h, 0, false).map(|v| ((w, h, v), l.len()))
}

#[cfg(test)]
mod pruebas_huella {
    #[test]
    fn rechaza_uno_cambiado() {
        let bueno = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium/pdfium.dll");
        if !bueno.exists() {
            return eprintln!("saltada: sin pdfium.dll");
        }
        assert!(super::es_el_nuestro(&bueno).is_some());
        let malo = std::env::temp_dir().join(format!("vantel-pdfium-{}.dll", std::process::id()));
        let mut b = std::fs::read(&bueno).unwrap();
        *b.last_mut().unwrap() ^= 1;
        std::fs::write(&malo, b).unwrap();
        assert!(super::es_el_nuestro(&malo).is_none());
        let _ = std::fs::remove_file(malo);
    }
}

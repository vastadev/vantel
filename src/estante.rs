//! Estante de arrastre: un lugar temporal donde soltar archivos, textos o enlaces mientras se
//! arrastra, para despues arrastrarlos a otra ventana.
//!
//! De los archivos solo se guarda la ruta (nunca se copian). Nada sale a internet. La lista se
//! vacia al cerrar Vantel, salvo que se apague esa opcion en Configurar: entonces se guarda en
//! estante.json, en la carpeta de Vantel.
//!
//! Soltar: la barra, el panel del estante y el notch son destinos de arrastre (OLE). Al arrastrar algo
//! sobre el widget o el notch, el estante se abre solo para recibirlo. Sacar: arrastrar una fila del panel inicia
//! un arrastre del shell de Windows (con su imagen), como desde el Explorador.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use windows::core::{implement, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HWND, POINT, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, ReleaseStgMedium, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, ILCreateFromPathW, ILFindLastID, ILFree, SHCreateDataObject, SHDoDragDrop, HDROP};

/// Tope de elementos: al pasarlo se va el mas antiguo.
pub const MAXIMO: usize = 20;
const CF_UNICODETEXT: u16 = 13;
const CF_HDROP: u16 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tipo {
    Archivos,
    Texto,
    Enlace,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Elem {
    pub tipo: Tipo,
    /// Rutas (solo para archivos).
    #[serde(default)]
    pub archivos: Vec<String>,
    /// Texto o enlace.
    #[serde(default)]
    pub texto: String,
}

impl Elem {
    /// Los archivos siguen en su lugar (si se movieron o borraron, la fila se ve apagada).
    pub fn existe(&self) -> bool {
        self.tipo != Tipo::Archivos || self.archivos.iter().all(|r| std::path::Path::new(r).exists())
    }

    pub fn titulo(&self) -> String {
        match self.tipo {
            Tipo::Archivos => {
                let primero = self.archivos.first().map(|r| nombre(r)).unwrap_or_default();
                if self.archivos.len() > 1 {
                    crate::i18n::fmt("{} y {} más", &[&primero, &(self.archivos.len() - 1)])
                } else {
                    primero
                }
            }
            _ => crate::portapapeles::vista(&self.texto, 60),
        }
    }

    pub fn detalle(&self) -> String {
        match self.tipo {
            Tipo::Archivos => self.archivos.first().and_then(|r| std::path::Path::new(r).parent()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            Tipo::Texto => crate::i18n::fmt("Texto · {} caracteres", &[&self.texto.chars().count()]),
            Tipo::Enlace => crate::i18n::tr("Enlace").to_string(),
        }
    }
}

fn nombre(ruta: &str) -> String {
    std::path::Path::new(ruta).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| ruta.to_string())
}

thread_local! {
    static LISTA: RefCell<Vec<Elem>> = const { RefCell::new(Vec::new()) };
    static CAMBIO: Cell<bool> = const { Cell::new(false) };
    /// Arrastre que entro a la barra: desde cuando esta sobre el widget del estante.
    static SOBRE_WIDGET: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Fila que se empezo a arrastrar desde el panel: (indice, x, y del clic).
    static TOMADA: Cell<Option<(usize, i32, i32)>> = const { Cell::new(None) };
    static PAGINA: Cell<usize> = const { Cell::new(0) };
    /// Recien termino un arrastre hacia fuera: el soltar del boton no cuenta como clic.
    static TRAS_ARRASTRE: Cell<bool> = const { Cell::new(false) };
}

/// true una sola vez despues de un arrastre (lo consulta el soltar del boton del mouse).
pub fn tras_arrastre() -> bool {
    TRAS_ARRASTRE.with(|t| t.replace(false))
}

thread_local! {
    /// Icono de cada archivo (se pide al shell una sola vez).
    static ICONOS: RefCell<std::collections::HashMap<String, Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>>> = RefCell::new(Default::default());
}

/// Icono del archivo para la fila del panel.
pub fn icono(dc: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext, ruta: &str) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1> {
    ICONOS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 64 {
            c.clear();
        }
        c.entry(ruta.to_string()).or_insert_with(|| crate::portapapeles::icono_archivo(dc, ruta)).clone()
    })
}

pub fn pagina() -> usize {
    PAGINA.with(|p| p.get())
}

pub fn fijar_pagina(p: usize) {
    PAGINA.with(|x| x.set(p));
}

fn ruta_archivo() -> std::path::PathBuf {
    crate::config::carpeta().join("estante.json")
}

fn vaciar_al_cerrar() -> bool {
    crate::con_app(|a| a.cfg.estante.vaciar_al_cerrar).unwrap_or(true)
}

/// Al abrir Vantel: si el estante se conserva, se carga; si no, se borra lo que hubiera quedado.
pub fn iniciar(vaciar: bool) {
    if vaciar {
        let _ = std::fs::remove_file(ruta_archivo());
        return;
    }
    let l: Vec<Elem> = std::fs::read_to_string(ruta_archivo()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    LISTA.with(|x| *x.borrow_mut() = l.into_iter().take(MAXIMO).collect());
}

/// Guarda o borra el archivo segun la opcion (lo llama cada cambio y la config al cambiar).
pub fn sincronizar_disco() {
    if vaciar_al_cerrar() {
        let _ = std::fs::remove_file(ruta_archivo());
    } else {
        let l = lista();
        if let Ok(t) = serde_json::to_string(&l) {
            let _ = crate::config::escribir_entero(&ruta_archivo(), t.as_bytes());
        }
    }
}

fn cambiar(f: impl FnOnce(&mut Vec<Elem>)) {
    LISTA.with(|x| f(&mut x.borrow_mut()));
    CAMBIO.with(|c| c.set(true));
    sincronizar_disco();
}

pub fn lista() -> Vec<Elem> {
    LISTA.with(|x| x.borrow().clone())
}

pub fn cantidad() -> usize {
    LISTA.with(|x| x.borrow().len())
}

/// true una vez despues de cada cambio (para repintar la barra y el panel).
pub fn hay_cambio() -> bool {
    CAMBIO.with(|c| c.replace(false))
}

pub fn agregar(e: Elem) {
    cambiar(|l| {
        // Lo mismo dos veces no se repite: sube arriba.
        l.retain(|x| !(x.tipo == e.tipo && x.archivos == e.archivos && x.texto == e.texto));
        l.insert(0, e);
        l.truncate(MAXIMO);
    });
    // Lo recien soltado se ve arriba.
    fijar_pagina(0);
}

pub fn quitar(i: usize) {
    cambiar(|l| {
        if i < l.len() {
            l.remove(i);
        }
    });
}

pub fn vaciar() {
    cambiar(|l| l.clear());
}

/// Clic en una fila: abre el archivo, la carpeta o el enlace. El texto se copia.
pub fn abrir(i: usize) {
    let Some(e) = lista().get(i).cloned() else { return };
    match e.tipo {
        Tipo::Archivos => {
            if let Some(r) = e.archivos.first() {
                crate::abrir(r, "");
            }
        }
        Tipo::Enlace => crate::abrir(&e.texto, ""),
        Tipo::Texto => crate::portapapeles::copiar_texto(&e.texto),
    }
}

// ---------------------------------------------------------------------------------------------
// Soltar (destino de arrastre)
// ---------------------------------------------------------------------------------------------

/// Lee lo que trae un arrastre: archivos (CF_HDROP) o texto (CF_UNICODETEXT).
fn leer(datos: &IDataObject) -> Option<Elem> {
    unsafe {
        let mut f = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if let Ok(mut m) = datos.GetData(&f) {
            let hdrop = HDROP(m.u.hGlobal.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            let mut archivos = Vec::new();
            for i in 0..n.min(500) {
                let largo = DragQueryFileW(hdrop, i, None) as usize;
                let mut b = vec![0u16; largo + 1];
                let l = DragQueryFileW(hdrop, i, Some(&mut b)) as usize;
                archivos.push(String::from_utf16_lossy(&b[..l]));
            }
            ReleaseStgMedium(&mut m);
            if !archivos.is_empty() {
                return Some(Elem { tipo: Tipo::Archivos, archivos, texto: String::new() });
            }
        }
        f.cfFormat = CF_UNICODETEXT;
        if let Ok(mut m) = datos.GetData(&f) {
            let p = GlobalLock(m.u.hGlobal) as *const u16;
            let mut texto = String::new();
            if !p.is_null() {
                let mut n = 0usize;
                // Tope: 1 MB de texto.
                while n < 512 * 1024 && *p.add(n) != 0 {
                    n += 1;
                }
                texto = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let _ = GlobalUnlock(m.u.hGlobal);
            }
            ReleaseStgMedium(&mut m);
            let t = texto.trim();
            if !t.is_empty() {
                let enlace = (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace);
                return Some(Elem { tipo: if enlace { Tipo::Enlace } else { Tipo::Texto }, archivos: Vec::new(), texto: t.to_string() });
            }
        }
    }
    None
}

/// El arrastre trae algo que el estante sabe guardar.
fn sirve(datos: &IDataObject) -> bool {
    unsafe {
        [CF_HDROP, CF_UNICODETEXT].iter().any(|c| {
            let f = FORMATETC { cfFormat: *c, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            datos.QueryGetData(&f).is_ok()
        })
    }
}

#[implement(IDropTarget)]
struct Destino {
    hwnd: isize,
    sirve: Cell<bool>,
}

impl Destino {
    /// En el panel del estante se puede soltar en cualquier parte; en la barra, solo sobre el widget.
    fn efecto(&self, pt: &POINTL) -> DROPEFFECT {
        if !self.sirve.get() {
            return DROPEFFECT_NONE;
        }
        let h = HWND(self.hwnd as *mut _);
        if crate::notch::es_notch(h) {
            // Lo que sale del propio estante no lo vuelve a abrir.
            if TOMADA.with(|t| t.get()).is_none() {
                crate::notch::recibir_arrastre(h);
            }
            return DROPEFFECT_LINK;
        }
        if crate::es_panel_de(h, "estante") {
            return DROPEFFECT_LINK;
        }
        if crate::sobre_zona(h, POINT { x: pt.x, y: pt.y }, "estante") {
            // Apenas un instante sobre el widget (no al pasar de largo): se abre para soltar ahi.
            let desde = SOBRE_WIDGET.with(|s| s.get().unwrap_or_else(|| {
                let a = Instant::now();
                s.set(Some(a));
                a
            }));
            if desde.elapsed().as_millis() > 120 {
                SOBRE_WIDGET.with(|s| s.set(None));
                crate::abrir_estante(h);
            }
            return DROPEFFECT_LINK;
        }
        SOBRE_WIDGET.with(|s| s.set(None));
        DROPEFFECT_NONE
    }
}

impl IDropTarget_Impl for Destino_Impl {
    fn DragEnter(&self, datos: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.sirve.set(datos.map(sirve).unwrap_or(false));
        unsafe { *ef = self.efecto(pt) };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe { *ef = self.efecto(pt) };
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        SOBRE_WIDGET.with(|s| s.set(None));
        crate::notch::fin_arrastre(HWND(self.hwnd as *mut _), 900);
        Ok(())
    }
    fn Drop(&self, datos: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        SOBRE_WIDGET.with(|s| s.set(None));
        let e = self.efecto(pt);
        unsafe { *ef = e };
        if e != DROPEFFECT_NONE {
            // Arrastrando desde el propio estante y soltando en el: no se duplica.
            if TOMADA.with(|t| t.get()).is_none() {
                if let Some(el) = datos.and_then(leer) {
                    agregar(el);
                    crate::refrescar_estante();
                }
            }
        }
        // Queda a la vista un momento, para ver que llego.
        crate::notch::fin_arrastre(HWND(self.hwnd as *mut _), 1800);
        Ok(())
    }
}

/// Registra una ventana de Vantel (barra, panel o notch) como destino de arrastre.
pub fn registrar(hwnd: HWND) {
    let d: IDropTarget = Destino { hwnd: hwnd.0 as isize, sirve: Cell::new(false) }.into();
    unsafe {
        let _ = windows::Win32::System::Ole::RegisterDragDrop(hwnd, &d);
    }
}

/// Para las pruebas: arrastra `ruta` sobre la ventana y, si se pide, la suelta.
#[cfg(test)]
pub fn simular(hwnd: HWND, ruta: &str, soltar: bool) {
    let d: IDropTarget = Destino { hwnd: hwnd.0 as isize, sirve: Cell::new(false) }.into();
    let datos = objeto_datos(&Elem { tipo: Tipo::Archivos, archivos: vec![ruta.into()], texto: String::new() }).unwrap();
    let mut ef = DROPEFFECT_COPY;
    let pt = POINTL::default();
    unsafe {
        d.DragEnter(&datos, MODIFIERKEYS_FLAGS(0), pt, &mut ef).unwrap();
        assert!(ef == DROPEFFECT_LINK);
        d.DragOver(MODIFIERKEYS_FLAGS(0), pt, &mut ef).unwrap();
        if soltar {
            d.Drop(&datos, MODIFIERKEYS_FLAGS(0), pt, &mut ef).unwrap();
        }
    }
}

pub fn quitar_registro(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::System::Ole::RevokeDragDrop(hwnd);
    }
}

// ---------------------------------------------------------------------------------------------
// Sacar (origen de arrastre)
// ---------------------------------------------------------------------------------------------

/// Clic sobre una fila del panel: se recuerda por si el mouse se mueve (arrastre) en vez de soltar.
pub fn tomar(i: usize, x: i32, y: i32) {
    TOMADA.with(|t| t.set(Some((i, x, y))));
}

pub fn soltar_toma() -> bool {
    TOMADA.with(|t| t.take()).is_some()
}

/// Con el boton apretado: si el mouse se alejo unos pixeles, empieza el arrastre hacia otra ventana.
/// Devuelve true si hubo arrastre (el clic ya no cuenta como clic).
pub fn mover(hwnd: HWND, x: i32, y: i32) -> bool {
    let Some((i, x0, y0)) = TOMADA.with(|t| t.get()) else { return false };
    if (x - x0).abs() < 6 && (y - y0).abs() < 6 {
        return false;
    }
    let Some(e) = lista().get(i).cloned() else {
        TOMADA.with(|t| t.set(None));
        return false;
    };
    unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
    }
    if let Some(datos) = objeto_datos(&e) {
        let permitidos = if e.tipo == Tipo::Archivos { DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK } else { DROPEFFECT_COPY };
        // Bloquea hasta que se suelta (Windows atiende los mensajes mientras tanto).
        let _ = unsafe { SHDoDragDrop(hwnd, &datos, None, permitidos) };
    }
    TOMADA.with(|t| t.set(None));
    TRAS_ARRASTRE.with(|t| t.set(true));
    // Si el archivo se movio a otra carpeta, la fila queda apagada hasta quitarla.
    CAMBIO.with(|c| c.set(true));
    true
}

/// Objeto de datos del shell: para archivos, el mismo que da el Explorador (referencias, no copias);
/// para texto y enlaces, uno vacio del shell con el texto.
fn objeto_datos(e: &Elem) -> Option<IDataObject> {
    unsafe {
        match e.tipo {
            Tipo::Archivos => {
                let anchos: Vec<Vec<u16>> = e.archivos.iter().filter(|r| std::path::Path::new(r).exists()).map(|r| r.encode_utf16().chain(Some(0)).collect()).collect();
                let pidls: Vec<_> = anchos.iter().map(|w| ILCreateFromPathW(PCWSTR(w.as_ptr()))).filter(|p| !p.is_null()).collect();
                if pidls.is_empty() {
                    return None;
                }
                // La carpeta de origen y cada archivo relativo a ella, como el Explorador: con rutas
                // absolutas sueltas no trae la lista de archivos y muchos programas no lo aceptan.
                let padres: Vec<_> = e.archivos.iter().filter(|r| std::path::Path::new(r).exists()).map(|r| std::path::Path::new(r).parent()).collect();
                let padre = padres[0].filter(|_| padres.iter().all(|p| *p == padres[0])).map(|p| {
                    let w: Vec<u16> = p.to_string_lossy().encode_utf16().chain(Some(0)).collect();
                    ILCreateFromPathW(PCWSTR(w.as_ptr()))
                });
                let r = if let Some(pp) = padre.filter(|p| !p.is_null()) {
                    let hijos: Vec<_> = pidls.iter().map(|p| ILFindLastID(*p as *const _) as *const _).collect();
                    let r = SHCreateDataObject::<_, IDataObject>(Some(pp as *const _), Some(&hijos), None).ok();
                    ILFree(Some(pp));
                    r
                } else {
                    let consts: Vec<_> = pidls.iter().map(|p| *p as *const _).collect();
                    SHCreateDataObject::<_, IDataObject>(None, Some(&consts), None).ok()
                };
                for p in pidls {
                    ILFree(Some(p));
                }
                r
            }
            _ => {
                let d: IDataObject = SHCreateDataObject(None, None, None).ok()?;
                let w: Vec<u16> = e.texto.encode_utf16().chain(Some(0)).collect();
                let h: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2).ok()?;
                let p = GlobalLock(h) as *mut u16;
                if p.is_null() {
                    return None;
                }
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(h);
                let f = FORMATETC { cfFormat: CF_UNICODETEXT, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
                let mut m = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() };
                m.u.hGlobal = h;
                // fRelease = true: el objeto de datos se queda con la memoria.
                d.SetData(&f, &m, true).ok()?;
                Some(d)
            }
        }
    }
}

//! Arrastrar y soltar, en los dos sentidos y con cualquier programa:
//! - Origen: arrastrar archivos desde la lista hacia otra carpeta, otro panel, el escritorio,
//!   un correo o el navegador. Usa el objeto de datos del shell (el mismo que da el Explorador
//!   de Windows), asi el destino recibe los archivos reales.
//! - Destino: soltar archivos sobre una carpeta de la lista, el espacio libre de un panel, una
//!   pestana, un segmento de la ruta, un lugar del panel lateral o la Papelera.
//!
//! Como en Windows: dentro de la misma unidad se mueve y entre unidades se copia; Ctrl fuerza
//! copiar, Shift fuerza mover y Alt crea un acceso directo... salvo que eso ultimo no aplica aqui
//! (se copia). La copia y el movimiento los hace IFileOperation (con progreso y deshacer).

use std::path::{Path, PathBuf};

use windows::core::implement;
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, ReleaseStgMedium, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
const MK_ALT: MODIFIERKEYS_FLAGS = MODIFIERKEYS_FLAGS(0x20);
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, IDropTargetHelper, ILCreateFromPathW, ILFree, SHCreateDataObject, SHDoDragDrop, HDROP};
use windows::Win32::Graphics::Gdi::ScreenToClient;

use super::*;

thread_local! {
    /// Lo que se esta arrastrando desde esta ventana (el objeto de datos del shell no siempre
    /// trae CF_HDROP para el propio proceso).
    static PROPIO: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Rutas de archivos que trae un objeto de datos (formato CF_HDROP).
fn rutas(datos: &IDataObject) -> Vec<PathBuf> {
    let propio = PROPIO.with(|p| p.borrow().clone());
    if !propio.is_empty() {
        return propio;
    }
    let mut v = Vec::new();
    unsafe {
        let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if let Ok(mut m) = datos.GetData(&f) {
            let hdrop = HDROP(m.u.hGlobal.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..n {
                let largo = DragQueryFileW(hdrop, i, None) as usize;
                let mut b = vec![0u16; largo + 1];
                let l = DragQueryFileW(hdrop, i, Some(&mut b)) as usize;
                v.push(PathBuf::from(String::from_utf16_lossy(&b[..l])));
            }
            ReleaseStgMedium(&mut m);
        }
    }
    v
}

/// Unidad de una ruta ("C:" o "\\servidor\recurso"), para decidir entre mover y copiar.
fn unidad(p: &Path) -> String {
    p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Carpeta destino de una zona de la ventana (None si ahi no se puede soltar).
fn destino_de(z: &Zona) -> Option<Destino> {
    match z {
        Zona::Fila(lado, k) => con(|e| {
            let p = e.panel(*lado);
            p.vista.get(*k).and_then(|i| p.items.get(*i)).filter(|x| x.dir).map(|x| Destino::Carpeta(x.ruta.clone()))
        })
        .flatten(),
        Zona::Lista(lado) => con(|e| Destino::Carpeta(e.panel(*lado).ruta().to_path_buf())),
        Zona::Tab(i) => con(|e| e.pestanas.get(*i).map(|p| Destino::Carpeta(p.ruta().to_path_buf()))).flatten(),
        Zona::Segmento(r) | Zona::Lugar(r) => Some(Destino::Carpeta(r.clone())),
        Zona::Papelera => Some(Destino::Papelera),
        _ => None,
    }
}

#[derive(Clone, PartialEq)]
enum Destino {
    Carpeta(PathBuf),
    Papelera,
}

/// Zona bajo el punto de la pantalla; una fila de archivo (no carpeta) cuenta como su panel.
fn zona_soltar(hwnd: HWND, pt: &POINTL) -> Option<Zona> {
    let mut p = POINT { x: pt.x, y: pt.y };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    let z = ventana::zona_en(p.x as f32, p.y as f32)?;
    match &z {
        Zona::Fila(lado, _) => {
            if destino_de(&z).is_some() {
                Some(z)
            } else {
                Some(Zona::Lista(*lado))
            }
        }
        _ if destino_de(&z).is_some() => Some(z),
        _ => None,
    }
}

#[implement(IDropTarget)]
struct Receptor {
    hwnd: isize,
    ayuda: Option<IDropTargetHelper>,
    /// Lo que trae el arrastre en curso.
    origen: std::cell::RefCell<Vec<PathBuf>>,
    /// Zona sobre la que esta detenido el arrastre y desde cuando (para abrirla si se queda).
    sobre: std::cell::RefCell<Option<(Zona, std::time::Instant)>>,
}

/// Abre lo que quedo bajo el arrastre: la pestaña pasa al frente y la carpeta se abre en su panel.
fn abrir_bajo_arrastre(z: Zona) {
    match z {
        Zona::Tab(i) => {
            let cambia = con(|e| {
                let c = e.activa != i && i < e.pestanas.len();
                if c {
                    e.activa = i;
                    e.lado = 0;
                }
                c
            })
            .unwrap_or(false);
            if cambia {
                pintar();
            }
        }
        Zona::Fila(lado, _) => {
            if let Some(Destino::Carpeta(dir)) = destino_de(&z) {
                con(|e| e.lado = lado);
                ir(dir);
            }
        }
        Zona::Lugar(r) | Zona::Segmento(r) => ir(r),
        _ => {}
    }
}

impl Receptor {
    fn h(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    /// Efecto segun la zona y las teclas. Marca la zona para que se vea resaltada.
    fn efecto(&self, teclas: MODIFIERKEYS_FLAGS, pt: &POINTL, permitido: DROPEFFECT) -> DROPEFFECT {
        let origen = self.origen.borrow();
        let z = if origen.is_empty() { None } else { zona_soltar(self.h(), pt) };
        let destino = z.as_ref().and_then(destino_de);
        // Quedarse encima un momento abre: la pestaña enseguida, una carpeta un poco despues.
        // Asi se puede bajar carpeta por carpeta sin soltar.
        let abrir = {
            let mut s = self.sobre.borrow_mut();
            match z.as_ref().filter(|z| matches!(z, Zona::Fila(..) | Zona::Tab(_) | Zona::Lugar(_) | Zona::Segmento(_))) {
                Some(z) => match s.as_ref() {
                    Some((a, t)) if a == z => {
                        let espera = if matches!(z, Zona::Tab(_)) { 450 } else { 800 };
                        if t.elapsed().as_millis() >= espera {
                            *s = None;
                            Some(z.clone())
                        } else {
                            None
                        }
                    }
                    _ => {
                        *s = Some((z.clone(), std::time::Instant::now()));
                        None
                    }
                },
                None => {
                    *s = None;
                    None
                }
            }
        };
        if let Some(z) = abrir {
            drop(origen);
            abrir_bajo_arrastre(z);
            return self.efecto(teclas, pt, permitido);
        }
        let cambio = con(|e| {
            let n = z.clone();
            std::mem::replace(&mut e.soltar_en, n.clone()) != n
        })
        .unwrap_or(false);
        if cambio {
            pintar();
        }
        let Some(destino) = destino else { return DROPEFFECT_NONE };
        let ef = match destino {
            Destino::Papelera => DROPEFFECT_MOVE,
            Destino::Carpeta(dir) => {
                // No se suelta algo dentro de si mismo ni en la carpeta donde ya esta (moviendo).
                if origen.iter().any(|o| dir.starts_with(o)) || super::dentro::mirando(&dir) {
                    return DROPEFFECT_NONE;
                }
                let mismo_lugar = origen.iter().all(|o| o.parent() == Some(dir.as_path()));
                let k = teclas.0;
                if k & MK_CONTROL.0 != 0 {
                    DROPEFFECT_COPY
                } else if k & MK_SHIFT.0 != 0 || k & MK_ALT.0 == 0 && origen.iter().all(|o| unidad(o) == unidad(&dir)) {
                    if mismo_lugar {
                        return DROPEFFECT_NONE;
                    }
                    DROPEFFECT_MOVE
                } else {
                    DROPEFFECT_COPY
                }
            }
        };
        if permitido.0 & ef.0 != 0 {
            ef
        } else if permitido.0 & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }

    fn limpiar(&self) {
        self.origen.borrow_mut().clear();
        *self.sobre.borrow_mut() = None;
        if con(|e| e.soltar_en.take().is_some()).unwrap_or(false) {
            pintar();
        }
    }
}

impl IDropTarget_Impl for Receptor_Impl {
    fn DragEnter(&self, datos: Option<&IDataObject>, teclas: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        *self.origen.borrow_mut() = datos.map(rutas).unwrap_or_default();
        unsafe {
            let permitido = *ef;
            *ef = self.efecto(teclas, pt, permitido);
            if let (Some(a), Some(d)) = (&self.ayuda, datos) {
                let mut p = POINT { x: pt.x, y: pt.y };
                let _ = a.DragEnter(self.h(), d, &mut p, *ef);
            }
        }
        Ok(())
    }
    fn DragOver(&self, teclas: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            let permitido = *ef;
            *ef = self.efecto(teclas, pt, permitido);
            if let Some(a) = &self.ayuda {
                let mut p = POINT { x: pt.x, y: pt.y };
                let _ = a.DragOver(&mut p, *ef);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Some(a) = &self.ayuda {
            unsafe {
                let _ = a.DragLeave();
            }
        }
        self.limpiar();
        Ok(())
    }
    fn Drop(&self, datos: Option<&IDataObject>, teclas: MODIFIERKEYS_FLAGS, pt: &POINTL, ef: *mut DROPEFFECT) -> windows::core::Result<()> {
        let efecto = unsafe {
            let permitido = *ef;
            let r = self.efecto(teclas, pt, permitido);
            *ef = r;
            if let (Some(a), Some(d)) = (&self.ayuda, datos) {
                let mut p = POINT { x: pt.x, y: pt.y };
                let _ = a.Drop(d, &mut p, r);
            }
            r
        };
        let zona = zona_soltar(self.h(), pt);
        let origen = std::mem::take(&mut *self.origen.borrow_mut());
        self.limpiar();
        if efecto == DROPEFFECT_NONE || origen.is_empty() {
            return Ok(());
        }
        match zona.as_ref().and_then(destino_de) {
            Some(Destino::Papelera) => ops::lanzar(self.h(), Tipo::Papelera, origen, None),
            Some(Destino::Carpeta(dir)) => {
                // Lo que se suelta en el panel queda marcado al recargar.
                let nombres: Vec<String> = origen.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
                con(|e| {
                    for lado in 0..2 {
                        if lado == 1 && e.derecha.is_none() {
                            continue;
                        }
                        let p = e.panel_mut(lado);
                        if p.ruta() == dir {
                            p.reseleccionar = nombres.clone();
                        }
                    }
                });
                let tipo = if efecto == DROPEFFECT_MOVE { Tipo::Mover } else { Tipo::Copiar };
                ops::lanzar(self.h(), tipo, origen, Some(dir));
            }
            None => {}
        }
        Ok(())
    }
}

/// Registra la ventana como destino de arrastre.
pub fn registrar(hwnd: HWND) {
    let ayuda: Option<IDropTargetHelper> = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
    let r: IDropTarget = Receptor { hwnd: hwnd.0 as isize, ayuda, origen: Default::default(), sobre: Default::default() }.into();
    unsafe {
        let _ = windows::Win32::System::Ole::RegisterDragDrop(hwnd, &r);
    }
}

pub fn quitar(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::System::Ole::RevokeDragDrop(hwnd);
    }
}

/// Empieza a arrastrar los archivos marcados. Bloquea hasta que se sueltan (Windows atiende los
/// mensajes mientras tanto). Devuelve el efecto que eligio el destino.
pub fn arrastrar(hwnd: HWND, archivos: &[PathBuf]) -> DROPEFFECT {
    // De la papelera se sale restaurando: sus archivos tienen otro nombre.
    if archivos.iter().any(|a| super::papelera::adentro(a)) {
        return DROPEFFECT_NONE;
    }
    // Lo de un comprimido se saca antes, y solo se copia.
    let de_comprimido = archivos.iter().any(|a| super::dentro::adentro(a));
    let Some(archivos) = ops::listos(hwnd, archivos) else { return DROPEFFECT_NONE };
    let archivos = &archivos[..];
    let anchos: Vec<Vec<u16>> = archivos.iter().map(|r| r.as_os_str().encode_wide_z()).collect();
    unsafe {
        let pidls: Vec<_> = anchos.iter().map(|w| ILCreateFromPathW(windows::core::PCWSTR(w.as_ptr()))).filter(|p| !p.is_null()).collect();
        if pidls.is_empty() {
            return DROPEFFECT_NONE;
        }
        // Como el Explorador de Windows: la carpeta de origen y cada archivo relativo a ella.
        // Con rutas absolutas sueltas, muchos programas (navegadores, Discord) no lo aceptan.
        let padre_w = archivos[0].parent().map(|p| p.as_os_str().encode_wide_z());
        let padre = padre_w.as_ref().map(|w| ILCreateFromPathW(windows::core::PCWSTR(w.as_ptr()))).filter(|p| !p.is_null());
        let mismo_padre = archivos.iter().all(|a| a.parent() == archivos[0].parent());
        let datos = match (padre, mismo_padre) {
            (Some(pp), true) => {
                let hijos: Vec<_> = pidls.iter().map(|p| windows::Win32::UI::Shell::ILFindLastID(*p as *const _) as *const _).collect();
                SHCreateDataObject::<_, IDataObject>(Some(pp as *const _), Some(&hijos), None).ok()
            }
            _ => {
                let consts: Vec<_> = pidls.iter().map(|p| *p as *const _).collect();
                SHCreateDataObject::<_, IDataObject>(None, Some(&consts), None).ok()
            }
        };
        if let Some(pp) = padre {
            ILFree(Some(pp));
        }
        for p in pidls {
            ILFree(Some(p));
        }
        let Some(datos) = datos else { return DROPEFFECT_NONE };
        PROPIO.with(|p| *p.borrow_mut() = archivos.to_vec());
        let r = SHDoDragDrop(hwnd, &datos, None, if de_comprimido { DROPEFFECT_COPY } else { DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK }).unwrap_or(DROPEFFECT_NONE);
        PROPIO.with(|p| p.borrow_mut().clear());
        r
    }
}

trait AnchoZ {
    fn encode_wide_z(&self) -> Vec<u16>;
}
impl AnchoZ for std::ffi::OsStr {
    fn encode_wide_z(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(Some(0)).collect()
    }
}

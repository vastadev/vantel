//! Lo que un lector de pantalla (Narrador, NVDA, JAWS) puede leer en las ventanas dibujadas con Direct2D.
//!
//! Cada ventana, al terminar de dibujarse, cuenta que partes se pueden tocar (`cuadro`). El nombre de cada
//! una sale de lo que se escribio adentro; si solo tiene un simbolo, del nombre de ese simbolo. Con eso se
//! le responde a UI Automation. «Pulsar» una parte es un clic de verdad en su lugar: no hay otro camino que
//! mantener.
//!
//! Sin un lector escuchando no se junta nada.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::{implement, Error, IUnknown, Result, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::VT_I4;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tipo {
    #[default]
    Boton,
    /// De una lista: un clic lo elige y dos lo abren.
    Elemento,
    /// De una lista: un clic lo abre.
    Opcion,
    Pestana,
    Texto,
    /// Donde se escribe.
    Campo,
    Documento,
    Deslizador,
}

/// Una parte de la ventana.
#[derive(Clone, Default, Debug)]
pub struct Pieza {
    pub r: D2D_RECT_F,
    /// Vacio: lo que tenga escrito adentro.
    pub nombre: String,
    pub tipo: Tipo,
    pub foco: bool,
    pub marcada: Option<bool>,
    pub valor: Option<Arc<str>>,
}

impl Pieza {
    pub fn nueva(r: D2D_RECT_F, tipo: Tipo) -> Self {
        Self { r, tipo, ..Default::default() }
    }
}

type Arbol = Arc<Vec<Pieza>>;
static ARBOLES: Mutex<BTreeMap<isize, Arbol>> = Mutex::new(BTreeMap::new());
static ACTIVO: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct Escrito {
    t: String,
    r: D2D_RECT_F,
    simbolo: bool,
}

thread_local! {
    static ESCRITOS: RefCell<Vec<Escrito>> = const { RefCell::new(Vec::new()) };
    static CALLADO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Hay un lector (u otro programa de accesibilidad) escuchando. Se pregunta como mucho cada dos segundos.
pub fn activo() -> bool {
    static MIRADO: AtomicU64 = AtomicU64::new(0);
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    if cfg!(test) {
        return ACTIVO.load(Ordering::Relaxed);
    }
    let ahora = T0.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    if ahora > MIRADO.load(Ordering::Relaxed) + 2000 || MIRADO.load(Ordering::Relaxed) == 0 {
        MIRADO.store(ahora, Ordering::Relaxed);
        let mut b = BOOL(0);
        let lector = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some(&mut b as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok() && b.as_bool();
        if lector || unsafe { UiaClientsAreListening() }.as_bool() {
            ACTIVO.store(true, Ordering::Relaxed);
        }
    }
    ACTIVO.load(Ordering::Relaxed)
}

/// Lo llama `render` por cada texto o simbolo que dibuja.
pub fn anotar(dc: &ID2D1DeviceContext, t: &str, r: D2D_RECT_F, simbolo: bool) {
    if !activo() || t.trim().is_empty() || CALLADO.with(|c| c.get()) {
        return;
    }
    let mut m = Default::default();
    unsafe { dc.GetTransform(&mut m) };
    let p = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
    let (a, b) = (p(r.left, r.top), p(r.right, r.bottom));
    let r = D2D_RECT_F { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) };
    ESCRITOS.with(|e| {
        let mut e = e.borrow_mut();
        if e.len() < 6000 {
            e.push(Escrito { t: t.to_string(), r, simbolo });
        }
    });
}

/// Lo escrito hasta ahora en este cuadro: lo que se dibuja aparte (y despues se pega en otro lugar) se
/// toma con esto y se vuelve a poner con `reponer`.
pub fn tomar() -> Vec<Escrito> {
    ESCRITOS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}
pub fn reponer(v: &[Escrito], dx: f32, dy: f32) {
    if v.is_empty() {
        return;
    }
    ESCRITOS.with(|e| e.borrow_mut().extend(v.iter().map(|x| Escrito { r: D2D_RECT_F { left: x.r.left + dx, top: x.r.top + dy, right: x.r.right + dx, bottom: x.r.bottom + dy }, ..x.clone() })));
}

/// Lo que esta entre `callar(true)` y `callar(false)` no se lee (un globo de ayuda repite el boton).
pub fn callar(si: bool) {
    CALLADO.with(|c| c.set(si));
}

/// Para las ventanas que guardan sus zonas con un nombre: `f` dice como se llama cada una (None: lo que
/// tenga escrito) y que es.
pub fn de_zonas<Z>(z: &[(Z, D2D_RECT_F)], f: impl Fn(&Z) -> Option<(String, Tipo, bool)>) -> Vec<Pieza> {
    z.iter().filter_map(|(k, r)| f(k).map(|(nombre, tipo, foco)| Pieza { nombre, tipo, foco, ..Pieza::nueva(*r, tipo) })).collect()
}

/// La ventana termino de dibujarse: estas son sus partes, en el orden en que se leen.
pub fn cuadro(h: HWND, piezas: impl FnOnce() -> Vec<Pieza>) {
    if !activo() {
        return;
    }
    let v = armar(piezas(), tomar());
    let clave = h.0 as isize;
    let foco = v.iter().position(|p| p.foco).map(|i| (i, v[i].nombre.clone()));
    let (antes, igual) = {
        let mut a = ARBOLES.lock().unwrap_or_else(|e| e.into_inner());
        let antes = a.get(&clave).cloned().unwrap_or_default();
        let igual = antes.len() == v.len() && antes.iter().zip(&v).all(|(a, b)| a.nombre == b.nombre && a.tipo == b.tipo);
        a.insert(clave, Arc::new(v));
        // Las ventanas que ya no existen no se guardan.
        if a.len() > 24 {
            a.retain(|h, _| unsafe { IsWindow(HWND(*h as *mut _)) }.as_bool());
        }
        (antes, igual)
    };
    if cfg!(test) {
        return;
    }
    let foco_antes = antes.iter().position(|p| p.foco).map(|i| (i, antes[i].nombre.clone()));
    unsafe {
        if !igual {
            let raiz: IRawElementProviderSimple = Raiz { h: clave }.into();
            let _ = UiaRaiseStructureChangedEvent(&raiz, StructureChangeType_ChildrenInvalidated, &mut 0, 0);
        }
        if let Some((i, _)) = foco.filter(|f| Some(f) != foco_antes.as_ref()) {
            if GetForegroundWindow() == h {
                let p: IRawElementProviderSimple = Parte { h: clave, i: i as i32 }.into();
                let _ = UiaRaiseAutomationEvent(&p, UIA_AutomationFocusChangedEventId);
            }
        }
    }
}

/// Le pone nombre a cada parte y suma los textos que no son de ninguna.
fn armar(mut v: Vec<Pieza>, escritos: Vec<Escrito>) -> Vec<Pieza> {
    let area = |r: &D2D_RECT_F| (r.right - r.left) * (r.bottom - r.top);
    let mut de: Vec<Vec<&Escrito>> = vec![Vec::new(); v.len()];
    let mut sueltos: Vec<Pieza> = Vec::new();
    for e in &escritos {
        let (x, y) = ((e.r.left + e.r.right) / 2.0, (e.r.top + e.r.bottom) / 2.0);
        // La parte mas chica que lo contiene: la «×» de una pestaña es de la «×», no de la pestaña.
        let mejor = v.iter().enumerate().filter(|(_, p)| x >= p.r.left && x <= p.r.right && y >= p.r.top && y <= p.r.bottom).min_by(|a, b| area(&a.1.r).total_cmp(&area(&b.1.r))).map(|x| x.0);
        match mejor {
            Some(i) => de[i].push(e),
            None if !e.simbolo => sueltos.push(Pieza { r: e.r, nombre: e.t.trim().to_string(), tipo: Tipo::Texto, ..Default::default() }),
            None => {}
        }
    }
    for (p, e) in v.iter_mut().zip(de) {
        if p.nombre.is_empty() {
            let mut t: Vec<&str> = e.iter().filter(|x| !x.simbolo).map(|x| x.t.trim()).filter(|t| !t.is_empty()).collect();
            t.dedup();
            p.nombre = if t.is_empty() { e.iter().filter(|x| x.simbolo).filter_map(|x| x.t.chars().next()).find_map(nombre_de).unwrap_or_default().to_string() } else { t.join(", ") };
        }
    }
    // Sin nombre no hay nada que decir.
    v.retain(|p| !p.nombre.is_empty() || p.valor.is_some());
    v.extend(sueltos);
    v
}

/// Dice algo sin que haya un control: la linea donde quedo el cursor, «3 copiados»…
pub fn avisar(h: HWND, t: &str) {
    if !activo() || cfg!(test) || t.trim().is_empty() {
        return;
    }
    let raiz: IRawElementProviderSimple = Raiz { h: h.0 as isize }.into();
    unsafe {
        let _ = UiaRaiseNotificationEvent(&raiz, NotificationKind_Other, NotificationProcessing_MostRecent, &BSTR::from(t), &BSTR::from("vantel"));
    }
}

/// Para el WM_GETOBJECT de cada ventana. None: que siga como siempre.
pub fn responder(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if msg != WM_GETOBJECT || lp.0 as i32 != UiaRootObjectId {
        return None;
    }
    // La primera vez todavia no hay nada junto: se pide otro cuadro.
    if !ACTIVO.swap(true, Ordering::Relaxed) {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, false);
        }
    }
    let raiz: IRawElementProviderSimple = Raiz { h: h.0 as isize }.into();
    Some(unsafe { UiaReturnRawElementProvider(h, wp, lp, &raiz) })
}

fn arbol(h: isize) -> Arbol {
    ARBOLES.lock().unwrap_or_else(|e| e.into_inner()).get(&h).cloned().unwrap_or_default()
}

/// «No hay» para UI Automation: todo bien y nada que devolver.
fn nada<T>() -> Result<T> {
    Err(Error::empty())
}

fn en_pantalla(h: isize, r: &D2D_RECT_F) -> UiaRect {
    let mut p = POINT::default();
    unsafe {
        let _ = ClientToScreen(HWND(h as *mut _), &mut p);
    }
    UiaRect { left: (p.x as f32 + r.left) as f64, top: (p.y as f32 + r.top) as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 }
}

unsafe fn numeros(v: &[i32]) -> *mut SAFEARRAY {
    let a = SafeArrayCreateVector(VT_I4, 0, v.len() as u32);
    for (i, x) in v.iter().enumerate() {
        let _ = SafeArrayPutElement(a, &(i as i32), x as *const i32 as *const _);
    }
    a
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Raiz {
    h: isize,
}

impl IRawElementProviderSimple_Impl for Raiz_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        nada()
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        match p {
            UIA_ControlTypePropertyId => Ok(VARIANT::from(UIA_PaneControlTypeId.0)),
            UIA_NamePropertyId => {
                let mut b = [0u16; 300];
                let n = unsafe { GetWindowTextW(HWND(self.h as *mut _), &mut b) };
                Ok(VARIANT::from(BSTR::from_wide(&b[..n.max(0) as usize])?))
            }
            UIA_IsKeyboardFocusablePropertyId => Ok(VARIANT::from(true)),
            _ => Ok(VARIANT::default()),
        }
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.h as *mut _)) }
    }
}

impl IRawElementProviderFragment_Impl for Raiz_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let n = arbol(self.h).len() as i32;
        match d {
            NavigateDirection_FirstChild if n > 0 => Ok(Parte { h: self.h, i: 0 }.into()),
            NavigateDirection_LastChild if n > 0 => Ok(Parte { h: self.h, i: n - 1 }.into()),
            _ => nada(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // El de una ventana lo pone Windows.
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let mut r = RECT::default();
        unsafe { GetClientRect(HWND(self.h as *mut _), &mut r)? };
        Ok(en_pantalla(self.h, &D2D_RECT_F { left: 0.0, top: 0.0, right: r.right as f32, bottom: r.bottom as f32 }))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Raiz { h: self.h }.into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Raiz_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT::default();
        unsafe {
            let _ = ClientToScreen(HWND(self.h as *mut _), &mut p);
        }
        let (x, y) = (x as f32 - p.x as f32, y as f32 - p.y as f32);
        let a = arbol(self.h);
        let dentro = a.iter().enumerate().filter(|(_, p)| x >= p.r.left && x < p.r.right && y >= p.r.top && y < p.r.bottom).min_by(|a, b| ((a.1.r.right - a.1.r.left) * (a.1.r.bottom - a.1.r.top)).total_cmp(&((b.1.r.right - b.1.r.left) * (b.1.r.bottom - b.1.r.top))));
        match dentro {
            Some((i, _)) => Ok(Parte { h: self.h, i: i as i32 }.into()),
            None => nada(),
        }
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match arbol(self.h).iter().position(|p| p.foco) {
            Some(i) => Ok(Parte { h: self.h, i: i as i32 }.into()),
            None => nada(),
        }
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IValueProvider, IToggleProvider, ISelectionItemProvider)]
struct Parte {
    h: isize,
    i: i32,
}

impl Parte {
    fn ver(&self) -> Result<Pieza> {
        arbol(self.h).get(self.i as usize).cloned().ok_or_else(|| Error::from(windows::core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)))
    }

    /// Un clic de verdad en el medio.
    fn clic(&self, doble: bool) -> Result<()> {
        let p = self.ver()?;
        let (x, y) = (((p.r.left + p.r.right) / 2.0) as i32, ((p.r.top + p.r.bottom) / 2.0) as i32);
        let lp = LPARAM(((y & 0xFFFF) << 16 | (x & 0xFFFF)) as isize);
        let h = HWND(self.h as *mut _);
        unsafe {
            PostMessageW(h, WM_MOUSEMOVE, WPARAM(0), lp)?;
            PostMessageW(h, WM_LBUTTONDOWN, WPARAM(1), lp)?;
            PostMessageW(h, WM_LBUTTONUP, WPARAM(0), lp)?;
            if doble {
                PostMessageW(h, WM_LBUTTONDBLCLK, WPARAM(1), lp)?;
                PostMessageW(h, WM_LBUTTONUP, WPARAM(0), lp)?;
            }
        }
        Ok(())
    }
}

fn tipo_uia(t: Tipo) -> UIA_CONTROLTYPE_ID {
    match t {
        Tipo::Boton => UIA_ButtonControlTypeId,
        Tipo::Elemento | Tipo::Opcion => UIA_ListItemControlTypeId,
        Tipo::Pestana => UIA_TabItemControlTypeId,
        Tipo::Texto => UIA_TextControlTypeId,
        Tipo::Campo => UIA_EditControlTypeId,
        Tipo::Documento => UIA_DocumentControlTypeId,
        Tipo::Deslizador => UIA_SliderControlTypeId,
    }
}

impl IRawElementProviderSimple_Impl for Parte_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, k: UIA_PATTERN_ID) -> Result<IUnknown> {
        let p = self.ver()?;
        let yo = || -> IUnknown { Parte { h: self.h, i: self.i }.into() };
        match k {
            UIA_InvokePatternId if !matches!(p.tipo, Tipo::Texto | Tipo::Documento | Tipo::Campo) => Ok(yo()),
            UIA_ValuePatternId if p.valor.is_some() => Ok(yo()),
            UIA_TogglePatternId if p.marcada.is_some() && p.tipo == Tipo::Boton => Ok(yo()),
            UIA_SelectionItemPatternId if matches!(p.tipo, Tipo::Elemento | Tipo::Opcion | Tipo::Pestana) => Ok(yo()),
            _ => nada(),
        }
    }
    fn GetPropertyValue(&self, k: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let p = self.ver()?;
        Ok(match k {
            UIA_ControlTypePropertyId => VARIANT::from(tipo_uia(p.tipo).0),
            UIA_NamePropertyId => VARIANT::from(BSTR::from(p.nombre.as_str())),
            UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(p.tipo != Tipo::Texto),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(p.foco && unsafe { GetForegroundWindow() }.0 as isize == self.h),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nada()
    }
}

impl IRawElementProviderFragment_Impl for Parte_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let n = arbol(self.h).len() as i32;
        match d {
            NavigateDirection_Parent => Ok(Raiz { h: self.h }.into()),
            NavigateDirection_NextSibling if self.i + 1 < n => Ok(Parte { h: self.h, i: self.i + 1 }.into()),
            NavigateDirection_PreviousSibling if self.i > 0 => Ok(Parte { h: self.h, i: self.i - 1 }.into()),
            _ => nada(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(unsafe { numeros(&[UiaAppendRuntimeId as i32, self.i]) })
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(en_pantalla(self.h, &self.ver()?.r))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        if self.ver()?.tipo == Tipo::Elemento { self.clic(false) } else { Ok(()) }
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Raiz { h: self.h }.into())
    }
}

impl IInvokeProvider_Impl for Parte_Impl {
    fn Invoke(&self) -> Result<()> {
        let t = self.ver()?.tipo;
        self.clic(t == Tipo::Elemento)
    }
}

impl IValueProvider_Impl for Parte_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> {
        // Se escribe con el teclado, como todo el mundo.
        Err(E_NOTIMPL.into())
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.ver()?.valor.as_deref().unwrap_or("")))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}

impl IToggleProvider_Impl for Parte_Impl {
    fn Toggle(&self) -> Result<()> {
        self.clic(false)
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.ver()?.marcada == Some(true) { ToggleState_On } else { ToggleState_Off })
    }
}

impl ISelectionItemProvider_Impl for Parte_Impl {
    fn Select(&self) -> Result<()> {
        self.clic(false)
    }
    fn AddToSelection(&self) -> Result<()> {
        self.clic(false)
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Ok(())
    }
    fn IsSelected(&self) -> Result<BOOL> {
        let p = self.ver()?;
        Ok((p.marcada == Some(true) || p.foco).into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        nada()
    }
}

/// Que dice un simbolo que esta solo en un boton.
pub fn nombre_de(c: char) -> Option<&'static str> {
    let t = match c as u32 {
        0xE700 | 0xE712 => "Más opciones",
        0xE708 => "Modo oscuro",
        0xE70D => "Desplegar",
        0xE70E => "Subir",
        0xE70F => "Editar",
        0xE710 => "Nuevo",
        0xE711 => "Cancelar",
        0xE713 => "Ajustes",
        0xE718 | 0xE842 | 0xE840 => "Fijar",
        0xE71B => "Enlace",
        0xE71E => "Tamaño real",
        0xE71F => "Alejar",
        0xE721 => "Buscar",
        0xE72A => "Adelante",
        0xE72B => "Atrás",
        0xE72C => "Actualizar",
        0xE72D => "Compartir",
        0xE734 => "Favorito",
        0xE73E | 0xE8FB => "Listo",
        0xE73F => "Salir de pantalla completa",
        0xE740 => "Pantalla completa",
        0xE74A => "Subir",
        0xE74D => "Borrar",
        0xE74E => "Guardar",
        0xE74F | 0xE767 => "Volumen",
        0xE756 => "Terminal",
        0xE768 | 0xF5B0 => "Reproducir",
        0xE769 | 0xF8AE => "Pausar",
        0xE76B => "Anterior",
        0xE76C => "Siguiente",
        0xE77F => "Pegar",
        0xE7A6 => "Rehacer",
        0xE7A7 => "Deshacer",
        0xE7A8 => "Recortar",
        0xE7AD => "Girar",
        0xE7E6 => "Resaltar",
        0xE7F0 => "Subtítulos",
        0xE80A => "Tabla",
        0xE838 | 0xE8B7 | 0xE8E5 | 0xED25 => "Carpeta",
        0xE892 => "Anterior",
        0xE893 => "Siguiente",
        0xE896 => "Descargar",
        0xE897 => "Ayuda",
        0xE89F => "Dos paneles",
        0xE8A0 => "Vista previa",
        0xE8A3 => "Acercar",
        0xE8A9 => "Miniaturas",
        0xE8AB => "Ajustar al ancho",
        0xE8AC => "Renombrar",
        0xE8B1 => "Al azar",
        0xE8BB => "Cerrar",
        0xE8C6 => "Cortar",
        0xE8C8 => "Copiar",
        0xE8CB => "Ordenar",
        0xE8D2 => "Letra",
        0xE8DB => "Cursiva",
        0xE8DC => "Subrayado",
        0xE8DD => "Negrita",
        0xE8EC => "Etiquetas",
        0xE8ED | 0xE8EE => "Repetir",
        0xE8F4 => "Carpeta nueva",
        0xE8FD => "Lista",
        0xE90A => "Comentar",
        0xE921 => "Minimizar",
        0xE922 => "Maximizar",
        0xE923 => "Restaurar",
        0xE943 => "Código",
        0xE946 => "Información",
        0xE9A6 => "Ajustar a la ventana",
        0xED3C => "Retroceder 10 segundos",
        0xED3D => "Avanzar 10 segundos",
        0xEDE0 => "Tachado",
        0xEE47 | 0xEE49 => "Mini reproductor",
        0xEE56 => "Firmar",
        0xF012 => "Comprimir",
        _ => return crate::iconos::nombre_de(c).map(crate::i18n::tr),
    };
    Some(crate::i18n::tr(t))
}

/// Para las pruebas de cada app: lo que se oiria de esa ventana, con su foco.
#[cfg(test)]
pub fn oir(h: HWND, pintar: impl Fn()) -> Vec<(String, Tipo, bool, Option<Arc<str>>)> {
    let antes = ACTIVO.swap(true, Ordering::Relaxed);
    tomar();
    pintar();
    ACTIVO.store(antes, Ordering::Relaxed);
    arbol(h.0 as isize).iter().map(|p| (p.nombre.clone(), p.tipo, p.foco, p.valor.clone())).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn r(l: f32, t: f32, a: f32, b: f32) -> D2D_RECT_F {
        D2D_RECT_F { left: l, top: t, right: a, bottom: b }
    }

    #[test]
    fn cada_parte_con_su_nombre() {
        let e = |t: &str, q: D2D_RECT_F, simbolo: bool| Escrito { t: t.into(), r: q, simbolo };
        let v = armar(
            vec![Pieza::nueva(r(0.0, 0.0, 200.0, 30.0), Tipo::Pestana), Pieza::nueva(r(170.0, 5.0, 195.0, 25.0), Tipo::Boton), Pieza::nueva(r(300.0, 0.0, 330.0, 30.0), Tipo::Boton), Pieza::nueva(r(400.0, 0.0, 430.0, 30.0), Tipo::Boton)],
            vec![e("Documentos", r(10.0, 0.0, 160.0, 30.0), false), e("\u{E8BB}", r(170.0, 5.0, 195.0, 25.0), true), e("\u{E8C8}", r(300.0, 0.0, 330.0, 30.0), true), e("12 elementos", r(0.0, 500.0, 200.0, 520.0), false)],
        );
        // La que no tiene nada escrito ni simbolo no se lee.
        assert_eq!(v.iter().map(|p| p.nombre.as_str()).collect::<Vec<_>>(), ["Documentos", crate::i18n::tr("Cerrar"), crate::i18n::tr("Copiar"), "12 elementos"]);
        assert_eq!(v[3].tipo, Tipo::Texto);
    }

    /// Se le pregunta a la ventana igual que lo hace un lector: por UI Automation y desde afuera del hilo.
    #[test]
    fn un_lector_la_recorre() {
        use windows::core::w;
        use windows::Win32::System::Com::*;
        unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if let Some(r) = responder(h, m, wp, lp) {
                return r;
            }
            if m == WM_LBUTTONUP {
                CLICS.store((lp.0 & 0xFFFF) as u64, Ordering::Relaxed);
            }
            DefWindowProcW(h, m, wp, lp)
        }
        static CLICS: AtomicU64 = AtomicU64::new(0);
        ACTIVO.store(true, Ordering::Relaxed);
        let (envia, recibe) = std::sync::mpsc::channel();
        let hilo = std::thread::spawn(move || unsafe {
            let c = WNDCLASSW { lpfnWndProc: Some(proc_), lpszClassName: w!("Vantel_Prueba_Lector"), ..Default::default() };
            RegisterClassW(&c);
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Vantel_Prueba_Lector"), w!("Prueba"), WS_POPUP, -30000, -30000, 500, 300, None, None, None, None).unwrap();
            cuadro(h, || {
                vec![
                    Pieza { nombre: "Abrir".into(), ..Pieza::nueva(r(10.0, 10.0, 110.0, 40.0), Tipo::Boton) },
                    Pieza { nombre: "informe.pdf".into(), foco: true, ..Pieza::nueva(r(10.0, 50.0, 300.0, 80.0), Tipo::Elemento) },
                    Pieza { nombre: "Texto".into(), valor: Some("hola mundo".into()), ..Pieza::nueva(r(10.0, 90.0, 300.0, 280.0), Tipo::Documento) },
                ]
            });
            envia.send(h.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let h = recibe.recv().unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let raiz = u.ElementFromHandle(HWND(h as *mut _)).unwrap();
            assert_eq!(raiz.CurrentName().unwrap().to_string(), "Prueba");
            let hijos = raiz.FindAll(TreeScope_Children, &u.CreateTrueCondition().unwrap()).unwrap();
            assert_eq!(hijos.Length().unwrap(), 3);
            let e = |i| hijos.GetElement(i).unwrap();
            assert_eq!((e(0).CurrentName().unwrap().to_string(), e(0).CurrentControlType().unwrap()), ("Abrir".to_string(), UIA_ButtonControlTypeId));
            assert_eq!((e(1).CurrentName().unwrap().to_string(), e(1).CurrentControlType().unwrap()), ("informe.pdf".to_string(), UIA_ListItemControlTypeId));
            let b = e(1).CurrentBoundingRectangle().unwrap();
            assert_eq!((b.right - b.left, b.bottom - b.top), (290, 30));
            let v: IUIAutomationValuePattern = e(2).GetCurrentPatternAs(UIA_ValuePatternId).unwrap();
            assert_eq!(v.CurrentValue().unwrap().to_string(), "hola mundo");
            // Pulsar es un clic en el medio del boton.
            let i: IUIAutomationInvokePattern = e(0).GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            i.Invoke().unwrap();
            for _ in 0..100 {
                if CLICS.load(Ordering::Relaxed) != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(CLICS.load(Ordering::Relaxed), 60);
            let _ = PostMessageW(HWND(h as *mut _), WM_QUIT, WPARAM(0), LPARAM(0));
        }
        hilo.join().unwrap();
    }
}

//! Historial del portapapeles: texto, enlaces, archivos e imágenes.
//! De archivos e imágenes solo se guarda la ruta; la barra muestra el ícono o una miniatura,
//! y al elegirlo se vuelve a copiar el archivo original desde su carpeta.
//! Una imagen sin archivo (captura o copiada desde una app) se busca en la carpeta de capturas;
//! si no está ahí, se guarda una copia en %APPDATA%\Vantel\portapapeles\.
//! Respeta a los gestores de contraseñas: lo que marcan como privado no entra al historial.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PostMessageW};

const CF_BITMAP: u32 = 2;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const MAX_TEXTO: usize = 20_000;
pub const POR_PAGINA: usize = 8;
const EXT_IMAGEN: [&str; 9] = ["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "ico"];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tipo {
    #[default]
    Texto,
    Enlace,
    Archivos,
    Imagen,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Entrada {
    pub tipo: Tipo,
    pub texto: String,
    /// Rutas originales (archivos o imagen).
    pub archivos: Vec<String>,
    pub fijada: bool,
}

impl Entrada {
    fn mismo(&self, o: &Entrada) -> bool {
        self.tipo == o.tipo && self.texto == o.texto && self.archivos == o.archivos
    }

    /// Los archivos originales siguen en su lugar.
    pub fn existe(&self) -> bool {
        self.archivos.iter().all(|a| Path::new(a).exists())
    }

    /// Texto principal de la fila.
    pub fn titulo(&self) -> String {
        match self.tipo {
            Tipo::Texto | Tipo::Enlace => vista(&self.texto, 90),
            Tipo::Archivos | Tipo::Imagen => {
                let primero = self.archivos.first().map(|a| nombre(a)).unwrap_or_default();
                match self.archivos.len() {
                    0 | 1 => primero,
                    n => crate::i18n::fmt("{} y {} más", &[&primero, &(n - 1)]),
                }
            }
        }
    }

    /// Detalle bajo el titulo.
    pub fn detalle(&self, existe: bool) -> String {
        if !existe {
            return crate::i18n::tr("Ya no está en su carpeta").into();
        }
        let carpeta = || self.archivos.first().and_then(|a| Path::new(a).parent()).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        match self.tipo {
            Tipo::Texto => detalle_texto(&self.texto),
            Tipo::Enlace => crate::i18n::fmt("Enlace · {}", &[&dominio(&self.texto)]),
            Tipo::Archivos => {
                let n = self.archivos.len();
                format!("{} · {}", if n == 1 { crate::i18n::tr("1 archivo").to_string() } else { crate::i18n::fmt("{} archivos", &[&n]) }, carpeta())
            }
            Tipo::Imagen => {
                if self.archivos.first().map(|a| Path::new(a).starts_with(carpeta_propia())).unwrap_or(false) {
                    crate::i18n::tr("Imagen copiada").into()
                } else {
                    crate::i18n::fmt("Imagen · {}", &[&carpeta()])
                }
            }
        }
    }

    /// Texto corto para la barra.
    pub fn corto(&self, max: usize) -> String {
        match self.tipo {
            Tipo::Texto | Tipo::Enlace => vista(&self.texto, max),
            _ => vista(&self.titulo(), max),
        }
    }
}

#[derive(Default)]
pub struct Historial {
    pub lista: Vec<Entrada>,
    pub pagina: usize,
    /// Imagen guardada por nosotros mientras se espera que la herramienta de recortes guarde la suya.
    pendiente: Option<(Instant, SystemTime, String)>,
    miniaturas: RefCell<HashMap<String, Option<ID2D1Bitmap1>>>,
    /// Si cada archivo sigue en su lugar, y cuando se miro (dibujar no puede ir al disco cada vez).
    vistos: RefCell<HashMap<String, (Instant, bool)>>,
}

/// Lo que hay que escribir en el disco: la lista, o nada (borrar el archivo).
enum Escribir {
    Lista(Option<Vec<Entrada>>),
    /// Avisa cuando ya se escribio todo lo anterior.
    Fin(std::sync::mpsc::Sender<()>),
}

/// Escribe el historial en otro hilo: con textos largos eran varios MB por cada copia.
fn escritor() -> &'static std::sync::mpsc::Sender<Escribir> {
    static E: std::sync::OnceLock<std::sync::mpsc::Sender<Escribir>> = std::sync::OnceLock::new();
    E.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::hilo("portapapeles", move || {
            while let Ok(p) = rx.recv() {
                let (mut ultima, mut fines) = (None, Vec::new());
                // De varias copias seguidas solo importa la ultima.
                for p in std::iter::once(p).chain(rx.try_iter()) {
                    match p {
                        Escribir::Lista(l) => ultima = Some(l),
                        Escribir::Fin(f) => fines.push(f),
                    }
                }
                match ultima {
                    Some(Some(l)) => {
                        // Primero aparte: si se corta a la mitad, queda el anterior entero.
                        let nueva = ruta().with_extension("nueva");
                        let _ = std::fs::create_dir_all(crate::config::carpeta());
                        if serde_json::to_string(&l).is_ok_and(|t| std::fs::write(&nueva, t).is_ok()) {
                            let _ = std::fs::rename(&nueva, ruta());
                        }
                    }
                    Some(None) => {
                        let _ = std::fs::remove_file(ruta());
                    }
                    None => {}
                }
                for f in fines {
                    let _ = f.send(());
                }
            }
        });
        tx
    })
}

/// Al salir de Vantel: espera a que quede escrito.
pub fn terminar() {
    let (tx, rx) = std::sync::mpsc::channel();
    if escritor().send(Escribir::Fin(tx)).is_ok() {
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

fn ruta() -> PathBuf {
    crate::config::carpeta().join("portapapeles.json")
}

/// Carpeta de las imagenes que no tenian archivo propio.
fn carpeta_propia() -> PathBuf {
    crate::config::carpeta().join("portapapeles")
}

impl Historial {
    pub fn cargar() -> Self {
        let lista = std::fs::read_to_string(ruta()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self { lista, ..Default::default() }
    }

    pub fn guardar(&self, cfg: &crate::config::Portapapeles) {
        let _ = escritor().send(Escribir::Lista(cfg.guardar.then(|| self.lista.clone())));
    }

    /// Los archivos de la entrada siguen en su lugar (se mira como mucho cada 3 segundos).
    pub fn existe(&self, e: &Entrada) -> bool {
        let Some(r) = e.archivos.first() else { return true };
        let mut v = self.vistos.borrow_mut();
        if let Some((_, si)) = v.get(r).filter(|x| x.0.elapsed() < Duration::from_secs(3)) {
            return *si;
        }
        if v.len() > 200 {
            v.clear();
        }
        let si = e.existe();
        v.insert(r.clone(), (Instant::now(), si));
        si
    }

    /// Indices de `lista` en el orden en que se muestran: fijadas primero.
    pub fn orden(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.lista.len()).filter(|i| self.lista[*i].fijada).collect();
        v.extend((0..self.lista.len()).filter(|i| !self.lista[*i].fijada));
        v
    }

    pub fn paginas(&self) -> usize {
        self.orden().len().div_ceil(POR_PAGINA).max(1)
    }

    pub fn visibles(&self) -> Vec<usize> {
        self.orden().into_iter().skip(self.pagina * POR_PAGINA).take(POR_PAGINA).collect()
    }

    fn ajustar_pagina(&mut self) {
        self.pagina = self.pagina.min(self.paginas() - 1);
    }

    /// Agrega al historial lo que ya leyo el otro hilo (ver `pedir`). Devuelve true si cambio algo.
    pub fn recibir(&mut self, cfg: &crate::config::Portapapeles) -> bool {
        let listos = LEIDOS.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default();
        let mut cambio = false;
        for l in listos {
            cambio |= self.incorporar(l, cfg);
        }
        cambio
    }

    fn incorporar(&mut self, (e, propia, cuando): Leido, cfg: &crate::config::Portapapeles) -> bool {
        if e.tipo == Tipo::Imagen {
            // La herramienta de recortes copia la misma captura dos veces (primero la imagen,
            // luego el archivo ya guardado). Si llega el archivo, reemplaza a la copia propia.
            let de_capturas = e.archivos.first().zip(carpeta_capturas()).map(|(r, c)| Path::new(r).starts_with(c)).unwrap_or(false);
            if propia.is_none() && de_capturas && self.pendiente.as_ref().map(|x| x.0.elapsed() < Duration::from_secs(8)).unwrap_or(false) {
                if let Some((_, _, p)) = self.pendiente.take() {
                    let real = e.archivos.clone();
                    for x in self.lista.iter_mut().filter(|x| x.archivos.first() == Some(&p)) {
                        x.archivos = real.clone();
                    }
                    let _ = std::fs::remove_file(&p);
                    self.sin_duplicados();
                    self.guardar(cfg);
                    return true;
                }
            }
            // Misma imagen copiada de nuevo: no se repite.
            if let Some(p) = &propia {
                let igual = self.lista.iter().find(|x| x.tipo == Tipo::Imagen).and_then(|x| x.archivos.first()).map(|q| mismos_bytes(p, q)).unwrap_or(false);
                if igual {
                    let _ = std::fs::remove_file(p);
                    return false;
                }
            }
        }
        if let Some(p) = propia {
            self.pendiente = Some((Instant::now(), cuando, p));
        }
        self.agregar(e, cfg)
    }

    /// Deja solo la primera aparicion de cada elemento (conserva si estaba fijado).
    fn sin_duplicados(&mut self) {
        let mut i = 0;
        while i < self.lista.len() {
            if let Some(j) = (0..i).find(|j| self.lista[*j].mismo(&self.lista[i])) {
                let x = self.lista.remove(i);
                self.lista[j].fijada |= x.fijada;
            } else {
                i += 1;
            }
        }
        self.ajustar_pagina();
    }

    fn agregar(&mut self, e: Entrada, cfg: &crate::config::Portapapeles) -> bool {
        if self.lista.first().map(|x| x.mismo(&e)).unwrap_or(false) {
            return false;
        }
        let fijada = match self.lista.iter().position(|x| x.mismo(&e)) {
            Some(i) => self.lista.remove(i).fijada,
            None => false,
        };
        self.lista.insert(0, Entrada { fijada, ..e });
        let max = cfg.max_entradas.clamp(10, 200) as usize;
        while self.lista.iter().filter(|x| !x.fijada).count() > max {
            match self.lista.iter().rposition(|x| !x.fijada) {
                Some(i) => {
                    let x = self.lista.remove(i);
                    borrar_copia(&x);
                }
                None => break,
            }
        }
        self.ajustar_pagina();
        self.guardar(cfg);
        true
    }

    /// Cada segundo: si la herramienta de recortes guardo la captura en su carpeta,
    /// el elemento pasa a apuntar a ese archivo y se borra nuestra copia.
    pub fn revisar_pendiente(&mut self, cfg: &crate::config::Portapapeles) -> bool {
        let Some((t, desde, propia)) = self.pendiente.clone() else { return false };
        if t.elapsed() > Duration::from_secs(8) {
            self.pendiente = None;
            return false;
        }
        let Some(real) = captura_reciente(desde) else { return false };
        self.pendiente = None;
        let mut cambio = false;
        for e in self.lista.iter_mut().filter(|e| e.archivos.first() == Some(&propia)) {
            e.archivos = vec![real.clone()];
            cambio = true;
        }
        if cambio {
            let _ = std::fs::remove_file(&propia);
            self.sin_duplicados();
            self.guardar(cfg);
        }
        cambio
    }

    /// Vuelve a poner el elemento en el portapapeles, leyendo el archivo original.
    pub fn usar(&self, i: usize) -> bool {
        let Some(e) = self.lista.get(i) else { return false };
        if !e.existe() {
            return false;
        }
        match e.tipo {
            Tipo::Texto | Tipo::Enlace => copiar_texto(&e.texto),
            Tipo::Archivos => copiar_archivos(&e.archivos, None),
            Tipo::Imagen => copiar_archivos(&e.archivos, e.archivos.first().map(|s| s.as_str())),
        }
        true
    }

    pub fn fijar(&mut self, i: usize, cfg: &crate::config::Portapapeles) {
        if let Some(e) = self.lista.get_mut(i) {
            e.fijada = !e.fijada;
            self.guardar(cfg);
        }
    }

    pub fn borrar(&mut self, i: usize, cfg: &crate::config::Portapapeles) {
        if i < self.lista.len() {
            let e = self.lista.remove(i);
            borrar_copia(&e);
            self.ajustar_pagina();
            self.guardar(cfg);
        }
    }

    /// Borra todo menos lo fijado.
    pub fn limpiar(&mut self, cfg: &crate::config::Portapapeles) {
        for e in self.lista.iter().filter(|e| !e.fijada) {
            borrar_copia(e);
        }
        self.lista.retain(|e| e.fijada);
        self.pagina = 0;
        self.guardar(cfg);
    }

    /// Miniatura (imagen) o icono del archivo, guardado en memoria para no leer el disco en cada repintado.
    pub fn miniatura(&self, dc: &ID2D1DeviceContext, e: &Entrada) -> Option<ID2D1Bitmap1> {
        let ruta = e.archivos.first()?;
        let clave = format!("{:?}:{ruta}", e.tipo);
        let mut cache = self.miniaturas.borrow_mut();
        if let Some(b) = cache.get(&clave) {
            return b.clone();
        }
        if cache.len() > 64 {
            cache.clear();
        }
        let b = if !self.existe(e) {
            None
        } else if e.tipo == Tipo::Imagen {
            // Abrir una foto grande toma su tiempo: se achica en otro hilo y mientras va un icono.
            let Some(m) = pedir_miniatura(ruta) else { return None };
            m.and_then(|(w, h, px)| crate::render::bitmap_bgra(dc, w, h, &px)).or_else(|| icono_archivo(dc, ruta))
        } else {
            icono_archivo(dc, ruta)
        };
        cache.insert(clave, b.clone());
        b
    }
}

fn mismos_bytes(a: &str, b: &str) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => std::fs::read(a).ok() == std::fs::read(b).ok(),
        _ => false,
    }
}

/// Borra la copia propia de una imagen (nunca toca archivos del usuario).
fn borrar_copia(e: &Entrada) {
    for a in &e.archivos {
        if Path::new(a).starts_with(carpeta_propia()) {
            let _ = std::fs::remove_file(a);
        }
    }
}

/// Avisa a la ventana con WM_CLIPBOARDUPDATE cada vez que cambia el portapapeles.
pub fn escuchar(hwnd: HWND) {
    unsafe {
        let _ = AddClipboardFormatListener(hwnd);
    }
}

/// Lo leido, la copia propia de la imagen (si se creo) y cuando se copio.
type Leido = (Entrada, Option<String>, SystemTime);
static LEIDOS: std::sync::Mutex<Vec<Leido>> = std::sync::Mutex::new(Vec::new());

/// Lee el portapapeles en otro hilo y avisa a `hwnd` con `mensaje` cuando esta listo.
/// Nunca en el de la barra: el programa que copio puede tardar segundos en entregar los datos, y
/// guardar una imagen grande tambien toma su tiempo; mientras, la barra y el dock quedaban pegados.
pub fn pedir(hwnd: HWND, mensaje: u32) {
    static L: std::sync::OnceLock<std::sync::mpsc::Sender<(isize, u32, SystemTime)>> = std::sync::OnceLock::new();
    let tx = L.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(isize, u32, SystemTime)>();
        crate::hilo("leer portapapeles", move || {
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            while let Ok(p) = rx.recv() {
                // De varios avisos seguidos basta leer una vez: solo existe lo ultimo copiado.
                let (h, mensaje, cuando) = rx.try_iter().last().unwrap_or(p);
                let Some((e, propia)) = leer(cuando) else { continue };
                if let Ok(mut l) = LEIDOS.lock() {
                    l.push((e, propia, cuando));
                }
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), mensaje, WPARAM(0), LPARAM(0));
                }
            }
        });
        tx
    });
    let _ = tx.send((hwnd.0 as isize, mensaje, SystemTime::now()));
}

pub(crate) fn abrir() -> bool {
    abrir_con(HWND::default())
}

/// Abre el portapapeles; si otro programa lo esta usando, insiste un momento.
pub(crate) fn abrir_con(hwnd: HWND) -> bool {
    for i in 0..8 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(15));
        }
        if unsafe { OpenClipboard(hwnd) }.is_ok() {
            return true;
        }
    }
    false
}

fn disponible(f: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(f).is_ok() }
}

fn es_imagen(ruta: &str) -> bool {
    Path::new(ruta).extension().map(|x| EXT_IMAGEN.contains(&x.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

fn es_enlace(t: &str) -> bool {
    let t = t.trim();
    !t.contains(char::is_whitespace) && (t.starts_with("http://") || t.starts_with("https://") || t.starts_with("www.") || t.starts_with("ftp://") || t.starts_with("mailto:"))
}

/// Lee lo copiado. El segundo valor es la ruta de una copia propia de imagen, si se creo.
fn leer(cuando: SystemTime) -> Option<(Entrada, Option<String>)> {
    unsafe {
        let excluir = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let ignorar = RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"));
        let permitir = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if disponible(excluir) || disponible(ignorar) {
            return None;
        }
        let hay_archivos = disponible(CF_HDROP);
        let hay_texto = disponible(CF_UNICODETEXT);
        let hay_imagen = disponible(CF_BITMAP) || disponible(CF_DIB);
        if !(hay_archivos || hay_texto || hay_imagen) || !abrir() {
            return None;
        }
        let mut privado = false;
        if disponible(permitir) {
            if let Ok(h) = GetClipboardData(permitir) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u32;
                if !p.is_null() {
                    privado = *p == 0;
                    let _ = GlobalUnlock(g);
                }
            }
        }
        let mut res = None;
        let mut mapa = None;
        if !privado {
            if hay_archivos {
                res = leer_archivos().map(|a| {
                    let tipo = if a.len() == 1 && es_imagen(&a[0]) { Tipo::Imagen } else { Tipo::Archivos };
                    (Entrada { tipo, archivos: a, ..Default::default() }, None)
                });
            }
            if res.is_none() && hay_texto {
                res = leer_texto().filter(|t| !t.trim().is_empty()).map(|t| {
                    let t: String = t.chars().take(MAX_TEXTO).collect();
                    let tipo = if es_enlace(&t) { Tipo::Enlace } else { Tipo::Texto };
                    (Entrada { tipo, texto: if tipo == Tipo::Enlace { t.trim().to_string() } else { t }, ..Default::default() }, None)
                });
            }
            if res.is_none() && hay_imagen {
                mapa = GetClipboardData(CF_BITMAP).ok().and_then(|h| copiar_mapa(HBITMAP(h.0)));
            }
        }
        // Se suelta antes de guardar la imagen: mientras esta abierto, ningun programa puede pegar.
        let _ = CloseClipboard();
        res.or_else(|| guardar_imagen(&mapa?, cuando))
    }
}

unsafe fn leer_texto() -> Option<String> {
    let h = GetClipboardData(CF_UNICODETEXT).ok()?;
    let g = HGLOBAL(h.0);
    let p = GlobalLock(g) as *const u16;
    if p.is_null() {
        return None;
    }
    let max = GlobalSize(g) / 2;
    let mut n = 0;
    while n < max && *p.add(n) != 0 {
        n += 1;
    }
    let t = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    let _ = GlobalUnlock(g);
    Some(t)
}

unsafe fn leer_archivos() -> Option<Vec<String>> {
    let h = GetClipboardData(CF_HDROP).ok()?;
    let drop = HDROP(h.0);
    let n = DragQueryFileW(drop, u32::MAX, None);
    let mut v = Vec::new();
    for i in 0..n {
        let largo = DragQueryFileW(drop, i, None) as usize;
        let mut buf = vec![0u16; largo + 1];
        let l = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
        v.push(String::from_utf16_lossy(&buf[..l]));
    }
    (!v.is_empty()).then_some(v)
}

/// Imagen sin archivo: primero se busca en la carpeta de capturas; si no, se guarda una copia propia.
unsafe fn guardar_imagen(mapa: &IWICBitmap, cuando: SystemTime) -> Option<(Entrada, Option<String>)> {
    if let Some(r) = captura_reciente(cuando - Duration::from_secs(5)) {
        return Some((Entrada { tipo: Tipo::Imagen, archivos: vec![r], ..Default::default() }, None));
    }
    let _ = std::fs::create_dir_all(carpeta_propia());
    let seg = cuando.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let ruta = carpeta_propia().join(format!("imagen_{seg}.png")).to_string_lossy().to_string();
    escribir_png(mapa, &ruta)?;
    Some((Entrada { tipo: Tipo::Imagen, archivos: vec![ruta.clone()], ..Default::default() }, Some(ruta)))
}

/// Carpeta de capturas de Windows (Imagenes\Capturas de pantalla).
fn carpeta_capturas() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Screenshots, KNOWN_FOLDER_FLAG(0), HANDLE::default()).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Imagen mas nueva de la carpeta de capturas creada despues de `desde`.
fn captura_reciente(desde: SystemTime) -> Option<String> {
    let dir = carpeta_capturas()?;
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| es_imagen(&e.path().to_string_lossy()))
        .filter_map(|e| e.metadata().ok().and_then(|m| m.modified().ok()).map(|t| (t, e.path())))
        .filter(|(t, _)| *t >= desde)
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p.to_string_lossy().to_string())
}

pub(crate) fn wic() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

/// Copia los pixeles: el original se puede soltar en seguida.
unsafe fn copiar_mapa(bmp: HBITMAP) -> Option<IWICBitmap> {
    wic()?.CreateBitmapFromHBITMAP(bmp, HPALETTE::default(), WICBitmapIgnoreAlpha).ok()
}

pub(crate) unsafe fn guardar_png(bmp: HBITMAP, ruta: &str) -> Option<()> {
    escribir_png(&copiar_mapa(bmp)?, ruta)
}

unsafe fn escribir_png(b: &IWICBitmap, ruta: &str) -> Option<()> {
    let f = wic()?;
    let s = f.CreateStream().ok()?;
    s.InitializeFromFilename(&HSTRING::from(ruta), GENERIC_WRITE.0).ok()?;
    let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
    enc.Initialize(&s.cast::<IStream>().ok()?, WICBitmapEncoderNoCache).ok()?;
    let mut frame = None;
    enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).ok()?;
    let frame = frame?;
    frame.Initialize(None).ok()?;
    frame.WriteSource(&b.cast::<IWICBitmapSource>().ok()?, std::ptr::null()).ok()?;
    frame.Commit().ok()?;
    enc.Commit().ok()?;
    Some(())
}

/// Decodifica un archivo de imagen, reducido para que el lado mayor mida `max` como mucho.
pub(crate) unsafe fn decodificar(f: &IWICImagingFactory, ruta: &str, max: u32) -> Option<IWICBitmapSource> {
    let dec = f.CreateDecoderFromFilename(&HSTRING::from(ruta), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
    let frame = dec.GetFrame(0).ok()?;
    let (mut w, mut h) = (0u32, 0u32);
    frame.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let fuente: IWICBitmapSource = frame.cast().ok()?;
    let conv = f.CreateFormatConverter().ok()?;
    if max > 0 && w.max(h) > max {
        let esc = max as f32 / w.max(h) as f32;
        let sc = f.CreateBitmapScaler().ok()?;
        sc.Initialize(&fuente, ((w as f32 * esc) as u32).max(1), ((h as f32 * esc) as u32).max(1), WICBitmapInterpolationModeFant).ok()?;
        conv.Initialize(&sc.cast::<IWICBitmapSource>().ok()?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
    } else {
        conv.Initialize(&fuente, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
    }
    conv.cast().ok()
}

type Pixeles = Option<(u32, u32, Vec<u8>)>;

/// Miniatura de una imagen hecha en otro hilo. None = todavia no esta; Some(None) = no se pudo.
#[allow(clippy::option_option)]
fn pedir_miniatura(ruta: &str) -> Option<Pixeles> {
    static M: std::sync::Mutex<Option<HashMap<String, Option<Pixeles>>>> = std::sync::Mutex::new(None);
    let mut g = M.lock().ok()?;
    let m = g.get_or_insert_with(HashMap::new);
    match m.get(ruta) {
        Some(Some(_)) => return m.remove(ruta).flatten(),
        Some(None) => return None,
        None => {}
    }
    m.insert(ruta.to_string(), None);
    drop(g);
    let r = ruta.to_string();
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let px = (|| {
            let s = decodificar(&wic()?, &r, 96)?;
            let (mut w, mut h) = (0u32, 0u32);
            s.GetSize(&mut w, &mut h).ok()?;
            let mut v = vec![0u8; (w * h * 4) as usize];
            s.CopyPixels(std::ptr::null(), w * 4, &mut v).ok()?;
            Some((w, h, v))
        })();
        CoUninitialize();
        if let Ok(mut g) = M.lock() {
            if let Some(m) = g.as_mut() {
                m.insert(r, Some(px));
            }
        }
    });
    None
}

pub(crate) fn icono_archivo(dc: &ID2D1DeviceContext, ruta: &str) -> Option<ID2D1Bitmap1> {
    unsafe {
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(&HSTRING::from(ruta), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let b = crate::render::bitmap_icono(dc, info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        b
    }
}

/// Texto que hay ahora en el portapapeles (para pegar en un campo).
pub fn texto_actual() -> Option<String> {
    if !disponible(CF_UNICODETEXT) || !abrir() {
        return None;
    }
    let t = unsafe { leer_texto() };
    unsafe {
        let _ = CloseClipboard();
    }
    t
}

/// Pone un texto en el portapapeles.
pub(crate) fn copiar_texto(texto: &str) {
    let datos: Vec<u16> = texto.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if !abrir() {
            return;
        }
        let _ = EmptyClipboard();
        poner_global(CF_UNICODETEXT, bytes_u16(&datos));
        let _ = CloseClipboard();
    }
}

fn bytes_u16(v: &[u16]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) }
}

unsafe fn poner_global(formato: u32, datos: &[u8]) {
    if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, datos.len()) {
        let p = GlobalLock(g) as *mut u8;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(datos.as_ptr(), p, datos.len());
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(formato, HANDLE(g.0));
        }
    }
}

/// Copia los archivos originales (como al hacer Ctrl+C en el Explorador).
/// Si es una imagen, ademas pone la imagen leida del archivo para pegarla en chats y editores.
fn copiar_archivos(rutas: &[String], imagen: Option<&str>) {
    // DROPFILES: pFiles (u32), pt (2 x i32), fNC (u32), fWide (u32) y luego la lista terminada en doble nulo.
    let mut datos: Vec<u8> = Vec::new();
    for v in [20u32, 0, 0, 0, 1] {
        datos.extend_from_slice(&v.to_le_bytes());
    }
    let mut lista: Vec<u16> = Vec::new();
    for r in rutas {
        lista.extend(r.encode_utf16());
        lista.push(0);
    }
    lista.push(0);
    datos.extend_from_slice(bytes_u16(&lista));
    let hbm = imagen.and_then(hbitmap_de);
    unsafe {
        if !abrir() {
            return;
        }
        let _ = EmptyClipboard();
        poner_global(CF_HDROP, &datos);
        let efecto = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        poner_global(efecto, &1u32.to_le_bytes());
        if let Some(h) = hbm {
            let _ = SetClipboardData(CF_BITMAP, HANDLE(h.0));
        }
        let _ = CloseClipboard();
    }
}

/// Lee una imagen del disco como HBITMAP (de arriba hacia abajo, 32 bits).
fn hbitmap_de(ruta: &str) -> Option<HBITMAP> {
    unsafe {
        let f = wic()?;
        let s = decodificar(&f, ruta, 0)?;
        let (mut w, mut h) = (0u32, 0u32);
        s.GetSize(&mut w, &mut h).ok()?;
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(HDC::default(), &bi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(hbm);
            return None;
        }
        let largo = (w * h * 4) as usize;
        let buf = std::slice::from_raw_parts_mut(bits as *mut u8, largo);
        if s.CopyPixels(std::ptr::null(), w * 4, buf).is_err() {
            let _ = DeleteObject(hbm);
            return None;
        }
        Some(hbm)
    }
}

fn nombre(ruta: &str) -> String {
    Path::new(ruta).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| ruta.to_string())
}

fn dominio(url: &str) -> String {
    let sin = url.split("://").nth(1).unwrap_or(url);
    sin.split(['/', '?', '#']).next().unwrap_or(sin).trim_start_matches("www.").to_string()
}

/// Texto en una sola linea para mostrar.
pub fn vista(t: &str, max: usize) -> String {
    let una: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = una.chars();
    let corto: String = c.by_ref().take(max).collect();
    if c.next().is_some() {
        format!("{corto}…")
    } else {
        corto
    }
}

fn detalle_texto(t: &str) -> String {
    let lineas = t.lines().count().max(1);
    let car = t.chars().count();
    let fmt = |n: usize| crate::num(n as f32, 0);
    if lineas > 1 {
        crate::i18n::fmt("{} líneas · {} caracteres", &[&fmt(lineas), &fmt(car)])
    } else {
        crate::i18n::fmt("{} caracteres", &[&fmt(car)])
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::StationsAndDesktops::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const DEMORA: Duration = Duration::from_millis(1500);

    /// Programa lento: promete un texto y tarda en entregarlo cuando se lo piden.
    unsafe extern "system" fn lento(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == WM_RENDERFORMAT {
            std::thread::sleep(DEMORA);
            let t: Vec<u16> = "hola\0".encode_utf16().collect();
            poner_global(CF_UNICODETEXT, bytes_u16(&t));
            return LRESULT(0);
        }
        DefWindowProcW(h, m, wp, lp)
    }

    /// Cambia la estacion de ventanas del proceso para no tocar el portapapeles del usuario, asi
    /// que va sola: `cargo test copiar_no_detiene -- --ignored`.
    #[test]
    #[ignore]
    fn copiar_no_detiene_la_barra() {
        unsafe {
            let est = CreateWindowStationW(None, 0, 0x37F, None).unwrap();
            SetProcessWindowStation(est).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let esc = CreateDesktopW(w!("prueba"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1FF, None).unwrap();
                SetThreadDesktop(esc).unwrap();
                let hinst = GetModuleHandleW(None).unwrap();
                let wc = WNDCLASSW { lpfnWndProc: Some(lento), hInstance: hinst.into(), lpszClassName: w!("PruebaLento"), ..Default::default() };
                RegisterClassW(&wc);
                let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("PruebaLento"), None, WS_POPUP, 0, 0, 1, 1, None, None, hinst, None).unwrap();
                OpenClipboard(h).unwrap();
                EmptyClipboard().unwrap();
                let _ = SetClipboardData(CF_UNICODETEXT, HANDLE::default());
                CloseClipboard().unwrap();
                tx.send(()).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    DispatchMessageW(&m);
                }
            });
            rx.recv().unwrap();
            let t = Instant::now();
            pedir(HWND::default(), WM_NULL);
            let pedido = t.elapsed();
            while LEIDOS.lock().unwrap().is_empty() && t.elapsed() < Duration::from_secs(6) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let leido = t.elapsed();
            println!("la barra espero {pedido:?}; la lectura tomo {leido:?}");
            assert!(pedido < Duration::from_millis(100));
            assert!(leido >= DEMORA);
            assert_eq!(LEIDOS.lock().unwrap()[0].0.texto, "hola");
        }
    }
}

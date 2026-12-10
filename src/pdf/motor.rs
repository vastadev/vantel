//! Hilo del motor: es el unico que toca el documento (PDFium no es seguro entre hilos).
//! La ventana le pide paginas y busquedas; el motor responde por una cola y avisa con WM_PDF.
//!
//! Prioridad: primero las paginas pedidas (las ultimas pedidas primero, y se descartan las de un
//! zoom viejo), y entre una y otra avanza la busqueda pagina por pagina, asi buscar en un libro
//! de mil paginas nunca traba el desplazamiento.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::pdfium::{Documento, ErrorAbrir, Tam};

pub const WM_PDF: u32 = WM_APP + 60;

pub enum Pedido {
    Abrir { ruta: PathBuf, clave: String },
    Dibujar { pag: i32, w: i32, h: i32, giro: i32, oscuro: bool, gen: u64 },
    Buscar { texto: String, gen: u64 },
}

pub enum Respuesta {
    Abierto { tams: Vec<Tam>, indice: Vec<(usize, String, i32)>, titulo: String },
    NoAbierto(ErrorAbrir),
    Pagina { pag: i32, w: i32, h: i32, gen: u64, datos: Vec<u8> },
    Encontrado { gen: u64, pag: i32, rects: Vec<Vec<[f32; 4]>> },
    BusquedaFin { gen: u64 },
}

fn salida() -> &'static Mutex<Vec<Respuesta>> {
    static S: Mutex<Vec<Respuesta>> = Mutex::new(Vec::new());
    &S
}

pub fn recibir() -> Vec<Respuesta> {
    salida().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

pub fn iniciar(hwnd: HWND) -> Sender<Pedido> {
    let (tx, rx) = channel();
    let h = hwnd.0 as isize;
    std::thread::spawn(move || bucle(rx, h));
    tx
}

fn responder(h: isize, r: Respuesta) {
    if let Ok(mut v) = salida().lock() {
        v.push(r);
    }
    unsafe {
        let _ = PostMessageW(HWND(h as *mut _), WM_PDF, WPARAM(0), LPARAM(0));
    }
}

fn bucle(rx: Receiver<Pedido>, h: isize) {
    let mut doc: Option<Documento> = None;
    let mut tams: Vec<Tam> = Vec::new();
    let mut cola: VecDeque<Pedido> = VecDeque::new();
    // Busqueda en curso: (texto, gen, proxima pagina).
    let mut busq: Option<(String, u64, i32)> = None;
    loop {
        // Junta todo lo pendiente sin bloquear; si no hay nada que hacer, espera.
        loop {
            match rx.try_recv() {
                Ok(p) => cola.push_back(p),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if cola.is_empty() && busq.is_none() {
            match rx.recv() {
                Ok(p) => cola.push_back(p),
                Err(_) => return,
            }
            continue;
        }
        // Abrir y buscar reemplazan a lo anterior; de los dibujos vale el gen mas nuevo.
        let gen_max = cola.iter().filter_map(|p| if let Pedido::Dibujar { gen, .. } = p { Some(*gen) } else { None }).max().unwrap_or(0);
        cola.retain(|p| !matches!(p, Pedido::Dibujar { gen, .. } if *gen < gen_max));
        if let Some(i) = cola.iter().rposition(|p| matches!(p, Pedido::Abrir { .. })) {
            let Some(Pedido::Abrir { ruta, clave }) = cola.remove(i) else { continue };
            cola.retain(|p| !matches!(p, Pedido::Abrir { .. } | Pedido::Dibujar { .. }));
            busq = None;
            doc = None;
            match Documento::abrir(&ruta, &clave) {
                Ok(d) => {
                    tams = d.tamanos();
                    let indice = d.indice();
                    let titulo = d.titulo();
                    responder(h, Respuesta::Abierto { tams: tams.clone(), indice, titulo });
                    doc = Some(d);
                }
                Err(e) => responder(h, Respuesta::NoAbierto(e)),
            }
            continue;
        }
        if let Some(i) = cola.iter().rposition(|p| matches!(p, Pedido::Buscar { .. })) {
            if let Some(Pedido::Buscar { texto, gen }) = cola.remove(i) {
                cola.retain(|p| !matches!(p, Pedido::Buscar { .. }));
                busq = if texto.trim().is_empty() { None } else { Some((texto, gen, 0)) };
            }
            continue;
        }
        let Some(d) = doc.as_ref() else {
            cola.clear();
            continue;
        };
        // La pagina pedida mas recientemente primero (es la que se esta mirando).
        if let Some(Pedido::Dibujar { pag, w, h: alto, giro, oscuro, gen }) = cola.pop_back() {
            if let Some(datos) = d.dibujar(pag, w, alto, giro, oscuro) {
                responder(h, Respuesta::Pagina { pag, w, h: alto, gen, datos });
            }
            continue;
        }
        if let Some((texto, gen, pag)) = busq.take() {
            if pag as usize >= tams.len() {
                responder(h, Respuesta::BusquedaFin { gen });
                continue;
            }
            let rects = d.buscar(pag, &texto, tams[pag as usize]);
            if !rects.is_empty() {
                responder(h, Respuesta::Encontrado { gen, pag, rects });
            }
            busq = Some((texto, gen, pag + 1));
        }
    }
}

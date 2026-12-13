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
    Operar(Op),
}

/// Operaciones sobre el documento abierto (exportar, editar paginas, imprimir).
pub enum Op {
    Texto(PathBuf),
    CopiarTexto(i32),
    Imagen { pag: i32, destino: PathBuf },
    Extraer { rango: String, destino: PathBuf },
    Unir { otro: PathBuf, destino: PathBuf },
    Girar { pag: Option<i32>, destino: PathBuf },
    Eliminar { pag: i32, destino: PathBuf },
    /// HDC de la impresora (ya elegida) y paginas [desde, hasta] (desde 0).
    Imprimir { hdc: isize, desde: i32, hasta: i32, copias: u16, nombre: String },
}

pub enum Respuesta {
    Abierto { tams: Vec<Tam>, indice: Vec<(usize, String, i32)>, titulo: String },
    NoAbierto(ErrorAbrir),
    Pagina { pag: i32, w: i32, h: i32, gen: u64, datos: Vec<u8> },
    Encontrado { gen: u64, pag: i32, rects: Vec<Vec<[f32; 4]>> },
    BusquedaFin { gen: u64 },
    /// Termino una operacion: mensaje (o error), texto para copiar y archivo para volver a abrir.
    Hecho { res: Result<String, String>, copiar: Option<String>, reabrir: Option<PathBuf> },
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
        if let Some(i) = cola.iter().position(|p| matches!(p, Pedido::Operar(_))) {
            if let (Some(Pedido::Operar(op)), Some(d)) = (cola.remove(i), doc.as_ref()) {
                let r = operar(d, &tams, op);
                responder(h, r);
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

fn operar(d: &Documento, tams: &[Tam], op: Op) -> Respuesta {
    let hecho = |res: Result<String, String>| Respuesta::Hecho { res, copiar: None, reabrir: None };
    match op {
        Op::Texto(destino) => {
            let mut s = String::new();
            for i in 0..tams.len() as i32 {
                if i > 0 {
                    s.push_str("\r\n\r\n");
                }
                s.push_str(&d.texto_pagina(i).replace('\n', "\r\n"));
            }
            hecho(std::fs::write(&destino, s).map(|_| crate::i18n::tr("Texto exportado").to_string()).map_err(|e| e.to_string()))
        }
        Op::CopiarTexto(pag) => {
            let s = d.texto_pagina(pag);
            if s.trim().is_empty() {
                hecho(Err(crate::i18n::tr("Esta página no tiene texto (puede ser una imagen escaneada).").into()))
            } else {
                Respuesta::Hecho { res: Ok(crate::i18n::tr("Texto de la página copiado").into()), copiar: Some(s), reabrir: None }
            }
        }
        Op::Imagen { pag, destino } => {
            let Some(t) = tams.get(pag as usize) else { return hecho(Err("Página inválida".into())) };
            // 2x (144 ppp): nitida para compartir sin pesar demasiado.
            let (w, h) = ((t.w * 2.0) as i32, (t.h * 2.0) as i32);
            match d.dibujar(pag, w, h, 0, false) {
                Some(bgra) => hecho(std::fs::write(&destino, png(w as u32, h as u32, &bgra)).map(|_| crate::i18n::tr("Imagen guardada").to_string()).map_err(|e| e.to_string())),
                None => hecho(Err("No se pudo dibujar la página".into())),
            }
        }
        Op::Extraer { rango, destino } => hecho(d.exportar(Some(&rango), None, &destino).map(|_| crate::i18n::tr("Páginas extraídas").to_string())),
        Op::Unir { otro, destino } => match Documento::abrir(&otro, "") {
            Ok(o) => {
                let r = d.exportar(None, Some(&o), &destino);
                Respuesta::Hecho { res: r.map(|_| crate::i18n::tr("PDF unidos").to_string()), copiar: None, reabrir: Some(destino) }
            }
            Err(_) => hecho(Err(crate::i18n::tr("No se pudo abrir el otro PDF").into())),
        },
        Op::Girar { pag, destino } => {
            let r = d.girar(pag).and_then(|_| d.guardar(&destino));
            Respuesta::Hecho { reabrir: r.is_ok().then(|| destino.clone()), res: r.map(|_| crate::i18n::tr("Guardado con las páginas giradas").to_string()), copiar: None }
        }
        Op::Eliminar { pag, destino } => {
            let r = d.eliminar(pag).and_then(|_| d.guardar(&destino));
            Respuesta::Hecho { reabrir: r.is_ok().then(|| destino.clone()), res: r.map(|_| crate::i18n::tr("Página eliminada").to_string()), copiar: None }
        }
        Op::Imprimir { hdc, desde, hasta, copias, nombre } => hecho(imprimir(d, tams, hdc, desde, hasta, copias, &nombre)),
    }
}

/// Imprime con GDI: cada pagina ajustada al area imprimible, centrada.
fn imprimir(d: &Documento, tams: &[Tam], hdc: isize, desde: i32, hasta: i32, copias: u16, nombre: &str) -> Result<String, String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Graphics::Gdi::{DeleteDC, GetDeviceCaps, HDC, HORZRES, VERTRES};
    use windows::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    let dc = HDC(hdc as *mut _);
    let titulo = HSTRING::from(nombre);
    let res = unsafe {
        let info = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(titulo.as_ptr()), ..Default::default() };
        if StartDocW(dc, &info) <= 0 {
            let _ = DeleteDC(dc);
            return Err(crate::i18n::tr("La impresora no aceptó el trabajo").into());
        }
        let (aw, ah) = (GetDeviceCaps(dc, HORZRES) as f32, GetDeviceCaps(dc, VERTRES) as f32);
        let mut ok = true;
        for _ in 0..copias.max(1) {
            for p in desde.max(0)..=hasta.min(tams.len() as i32 - 1) {
                let t = tams[p as usize];
                let k = (aw / t.w).min(ah / t.h);
                let (w, h) = ((t.w * k) as i32, (t.h * k) as i32);
                StartPage(dc);
                ok &= d.imprimir_pagina(dc.0, p, ((aw as i32) - w) / 2, ((ah as i32) - h) / 2, w, h);
                EndPage(dc);
            }
        }
        EndDoc(dc);
        let _ = DeleteDC(dc);
        if ok { Ok(crate::i18n::tr("Enviado a la impresora").to_string()) } else { Err(crate::i18n::tr("No se pudo imprimir").into()) }
    };
    res
}

/// PNG sin comprimir (bloques "stored" de deflate): valido en cualquier visor y sin dependencias.
fn png(w: u32, h: u32, bgra: &[u8]) -> Vec<u8> {
    fn crc(datos: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for b in datos {
            c ^= *b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn trozo(out: &mut Vec<u8>, tipo: &[u8; 4], datos: &[u8]) {
        out.extend_from_slice(&(datos.len() as u32).to_be_bytes());
        let mut td = tipo.to_vec();
        td.extend_from_slice(datos);
        out.extend_from_slice(&td);
        out.extend_from_slice(&crc(&td).to_be_bytes());
    }
    // Filas RGB con su byte de filtro (0).
    let mut crudo = Vec::with_capacity((w * 3 + 1) as usize * h as usize);
    for y in 0..h as usize {
        crudo.push(0);
        for x in 0..w as usize {
            let i = (y * w as usize + x) * 4;
            crudo.extend_from_slice(&[bgra[i + 2], bgra[i + 1], bgra[i]]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let n = crudo.chunks(65535).count();
    for (k, c) in crudo.chunks(65535).enumerate() {
        z.push((k + 1 == n) as u8);
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in &crudo {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    trozo(&mut out, b"IHDR", &ihdr);
    trozo(&mut out, b"IDAT", &z);
    trozo(&mut out, b"IEND", &[]);
    out
}

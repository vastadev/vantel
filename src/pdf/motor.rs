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

use super::extra::{Destino, Entrada, Origen, Propio, TextoEn};
use super::marcas::{CampoForm, Letra, Marca, TipoMarca, Valor};
use super::pdfium::{Documento, ErrorAbrir, Tam};

pub const WM_PDF: u32 = WM_APP + 60;

pub enum Pedido {
    Abrir { ruta: PathBuf, clave: String },
    Dibujar { pag: i32, w: i32, h: i32, giro: i32, oscuro: bool, gen: u64 },
    Buscar { texto: String, gen: u64 },
    /// Miniatura de una pagina para el panel lateral.
    Mini { pag: i32, w: i32, h: i32 },
    Operar(Op),
    /// Guarda en el mismo archivo. `padres`: los documentos que lo contienen, del mas cercano al de
    /// mas afuera (archivo, contrasena y donde esta adentro); tambien se actualizan.
    Guardar { ruta: PathBuf, padres: Vec<Padre>, aviso: Sender<Result<(), String>> },
}

pub type Padre = (PathBuf, String, Origen);

/// Operaciones sobre el documento abierto (exportar, editar paginas, imprimir).
pub enum Op {
    Texto(PathBuf),
    CopiarTexto(i32),
    Imagen { pag: i32, destino: PathBuf },
    Extraer { rango: String, destino: PathBuf },
    Unir { otro: PathBuf, destino: PathBuf },
    /// Estas cambian el documento en memoria; se guarda aparte.
    Girar(Option<i32>),
    Eliminar(i32),
    TextoEn { pag: i32, x: f32, y: f32 },
    Deshacer,
    Rehacer,
    /// `ancho` en puntos; (x, y) es el centro.
    Firmar { pag: i32, x: f32, y: f32, ancho: f32, firma: super::firmas::Firma },
    /// Solo lo agregado con Vantel. `rect`: donde esta ahora.
    Transformar { pag: i32, objeto: i32, rect: [f32; 4], dx: f32, dy: f32, escala: f32 },
    Quitar { pag: i32, objeto: i32 },
    PonerTexto { pag: i32, objeto: Option<i32>, texto: String, x: f32, y: f32 },
    /// Una marca por pagina: de una eleccion que pasa de una a otra salen varias, en un solo paso.
    Marcar { tipo: TipoMarca, paginas: Vec<(i32, Vec<[f32; 4]>)>, color: u32, nota: String },
    Anotar { pag: i32, indice: i32, nota: String },
    Desmarcar { pag: i32, indice: i32 },
    Llenar { pag: i32, indice: i32, valor: Valor },
    MoverPagina { de: i32, a: i32 },
    /// Lee con el reconocedor de Windows una pagina que es una foto.
    Reconocer(i32),
    /// Deja zonas en negro y borra lo que habia debajo.
    Tapar { paginas: Vec<(i32, Vec<[f32; 4]>)> },
    Agua(String),
    /// Una copia que pide contrasena para abrirse.
    Proteger { destino: PathBuf, clave: String },
    Firmas(PathBuf),
    /// El documento con sus cambios, en otro archivo.
    Copia(PathBuf),
    /// Una copia con las fotos a menor resolucion.
    Aligerar(PathBuf),
    /// Saca un archivo incrustado.
    Sacar(Origen),
    SacarNombre(String),
    /// HDC de la impresora (ya elegida) y paginas [desde, hasta] (desde 0).
    Imprimir { hdc: isize, desde: i32, hasta: i32, copias: u16, nombre: String },
}

pub enum Respuesta {
    Abierto { tams: Vec<Tam>, indice: Vec<Entrada>, titulo: String, adjuntos: Vec<String>, firmado: bool },
    Enlaces { pag: i32, lista: Vec<([f32; 4], Destino)>, propios: Vec<Propio>, letras: Vec<Letra>, marcas: Vec<Marca>, campos: Vec<CampoForm> },
    Mini { pag: i32, w: i32, h: i32, datos: Vec<u8> },
    Reconocido { pag: i32, letras: Vec<Letra> },
    Firmas(Vec<super::obrar::FirmaDigital>),
    /// Cambio el documento: tamanos nuevos y la pagina tocada (None = todas).
    /// `ir`: pagina donde mirar el cambio. `sucio`: difiere de lo guardado. Y cuantos pasos se
    /// pueden deshacer y rehacer. `nuevo`: objeto recien puesto o movido, para dejarlo elegido.
    Editado { tams: Vec<Tam>, indice: Vec<Entrada>, pag: Option<i32>, ir: Option<i32>, sucio: bool, pasos: (usize, usize), nuevo: Option<i32> },
    TextoEn { pag: i32, x: f32, y: f32, hay: TextoEn },
    Sacado { origen: Origen, nombre: String, datos: Vec<u8> },
    NoAbierto(ErrorAbrir),
    Pagina { pag: i32, w: i32, h: i32, gen: u64, datos: Vec<u8> },
    Encontrado { gen: u64, pag: i32, rects: Vec<Vec<[f32; 4]>> },
    BusquedaFin { gen: u64 },
    /// Termino una operacion: mensaje (o error), texto para copiar y archivo para volver a abrir.
    Hecho { res: Result<String, String>, copiar: Option<String>, reabrir: Option<PathBuf> },
}

/// Como estaba el documento en un momento.
struct Foto {
    id: u64,
    datos: Vec<u8>,
    /// Pagina del cambio que separa esta foto de la vecina.
    pag: Option<i32>,
}

/// Estados anteriores y siguientes del documento, para deshacer y rehacer de a un cambio.
#[derive(Default)]
pub struct Historia {
    atras: Vec<Foto>,
    adelante: Vec<Foto>,
    actual: u64,
    guardado: u64,
    ultimo: u64,
}

impl Historia {
    const PASOS: usize = 100;
    const PESO: usize = 400 << 20;

    /// Se hizo un cambio; `datos` es el documento de antes.
    pub fn anotar(&mut self, datos: Vec<u8>, pag: Option<i32>) {
        self.adelante.clear();
        self.atras.push(Foto { id: self.actual, datos, pag });
        self.ultimo += 1;
        self.actual = self.ultimo;
        // Memoria acotada: se olvidan los mas viejos (siempre queda al menos uno).
        while self.atras.len() > 1 && (self.atras.len() > Self::PASOS || self.atras.iter().map(|f| f.datos.len()).sum::<usize>() > Self::PESO) {
            self.atras.remove(0);
        }
    }

    /// Un paso atras o adelante. Recibe el documento actual y devuelve el que hay que mostrar.
    pub fn mover(&mut self, adelante: bool, ahora: Vec<u8>) -> Option<(Vec<u8>, Option<i32>)> {
        let (de, a) = if adelante { (&mut self.adelante, &mut self.atras) } else { (&mut self.atras, &mut self.adelante) };
        let f = de.pop()?;
        a.push(Foto { id: self.actual, datos: ahora, pag: f.pag });
        self.actual = f.id;
        Some((f.datos, f.pag))
    }

    pub fn se_guardo(&mut self) {
        self.guardado = self.actual;
    }

    pub fn sucio(&self) -> bool {
        self.actual != self.guardado
    }

    pub fn pasos(&self) -> (usize, usize) {
        (self.atras.len(), self.adelante.len())
    }
}

/// Respuestas sin leer, con el motor (la pestana) que las dio.
fn salida() -> &'static Mutex<Vec<(u32, Respuesta)>> {
    static S: Mutex<Vec<(u32, Respuesta)>> = Mutex::new(Vec::new());
    &S
}

/// Lo que respondio el motor `id`. Lo de las otras pestanas espera a que se miren.
pub fn recibir(id: u32) -> Vec<Respuesta> {
    let Ok(mut v) = salida().lock() else { return Vec::new() };
    let (mias, otras): (Vec<_>, Vec<_>) = std::mem::take(&mut *v).into_iter().partition(|x| x.0 == id);
    *v = otras;
    mias.into_iter().map(|x| x.1).collect()
}

pub fn iniciar(hwnd: HWND, id: u32) -> Sender<Pedido> {
    let (tx, rx) = channel();
    let h = (hwnd.0 as isize, id);
    std::thread::spawn(move || bucle(rx, h));
    tx
}

fn responder(h: (isize, u32), r: Respuesta) {
    if let Ok(mut v) = salida().lock() {
        v.push((h.1, r));
    }
    unsafe {
        let _ = PostMessageW(HWND(h.0 as *mut _), WM_PDF, WPARAM(0), LPARAM(0));
    }
}

fn bucle(rx: Receiver<Pedido>, h: (isize, u32)) {
    let mut doc: Option<Documento> = None;
    let mut tams: Vec<Tam> = Vec::new();
    let mut historia = Historia::default();
    let mut clave_doc = String::new();
    let mut cola: VecDeque<Pedido> = VecDeque::new();
    // Paginas cuyos enlaces ya se mandaron.
    let mut con_enlaces = std::collections::HashSet::new();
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
        // Lo que se pidio antes de abrir otro documento se termina con el que estaba.
        let ultimo = cola.iter().rposition(|p| matches!(p, Pedido::Abrir { .. }));
        let pendiente = cola.iter().position(|p| matches!(p, Pedido::Operar(_) | Pedido::Guardar { .. })).filter(|i| ultimo.is_none_or(|u| *i < u));
        if let Some(i) = ultimo.filter(|_| pendiente.is_none()) {
            let Some(Pedido::Abrir { ruta, clave }) = cola.remove(i) else { continue };
            cola.retain(|p| !matches!(p, Pedido::Abrir { .. } | Pedido::Dibujar { .. }));
            busq = None;
            doc = None;
            historia = Historia::default();
            clave_doc = clave.clone();
            match Documento::abrir(&ruta, &clave) {
                Ok(d) => {
                    tams = d.tamanos();
                    let indice = d.indice();
                    let titulo = d.titulo();
                    con_enlaces.clear();
                    responder(h, Respuesta::Abierto { tams: tams.clone(), indice, titulo, adjuntos: d.adjuntos(), firmado: d.firmado() });
                    doc = Some(d);
                }
                Err(e) => responder(h, Respuesta::NoAbierto(e)),
            }
            continue;
        }
        if let Some(i) = pendiente {
            match (cola.remove(i), doc.as_ref()) {
                (Some(Pedido::Operar(op @ (Op::Deshacer | Op::Rehacer))), Some(d)) => {
                    let adelante = matches!(op, Op::Rehacer);
                    let (atras, sigue) = historia.pasos();
                    if (if adelante { sigue } else { atras }) == 0 {
                        let m = if adelante { crate::i18n::tr("No hay nada que rehacer") } else { crate::i18n::tr("No hay nada que deshacer") };
                        responder(h, Respuesta::Hecho { res: Ok(m.into()), copiar: None, reabrir: None });
                        continue;
                    }
                    let nuevo = d.bytes().and_then(|b| historia.mover(adelante, b).ok_or_else(String::new)).and_then(|(b, p)| Documento::de_bytes(b, &clave_doc).map(|n| (n, p)).map_err(|e| format!("{e:?}")));
                    match nuevo {
                        Ok((n, p)) => {
                            tams = n.tamanos();
                            con_enlaces.clear();
                            responder(h, Respuesta::Editado { tams: tams.clone(), indice: n.indice(), pag: None, ir: p, sucio: historia.sucio(), pasos: historia.pasos(), nuevo: None });
                            doc = Some(n);
                        }
                        Err(e) => responder(h, Respuesta::Hecho { res: Err(e), copiar: None, reabrir: None }),
                    }
                }
                (Some(Pedido::Operar(op)), Some(d)) => {
                    // Antes de cambiar el documento se guarda como estaba.
                    let pag = match &op {
                        Op::Girar(p) => Some(*p),
                        Op::Eliminar(p) => Some(Some(*p)),
                        Op::PonerTexto { pag, .. } | Op::Firmar { pag, .. } | Op::Transformar { pag, .. } | Op::Quitar { pag, .. } | Op::Anotar { pag, .. } | Op::Desmarcar { pag, .. } | Op::Llenar { pag, .. } => Some(Some(*pag)),
                        Op::Tapar { paginas } => Some(paginas.first().map(|p| p.0)),
                        Op::Agua(_) => Some(None),
                        Op::Marcar { paginas, .. } => Some(paginas.first().map(|p| p.0)),
                        Op::MoverPagina { a, .. } => Some(Some(*a)),
                        _ => None,
                    };
                    let antes = pag.and_then(|p| d.bytes().ok().map(|b| (b, p)));
                    let mut r = operar(d, &tams, op);
                    if let Respuesta::Editado { tams: t, sucio, pasos, pag, .. } = &mut r {
                        if let Some((b, p)) = antes {
                            historia.anotar(b, p);
                        }
                        (*sucio, *pasos) = (true, historia.pasos());
                        tams = t.clone();
                        match pag {
                            Some(p) => {
                                con_enlaces.remove(p);
                            }
                            None => con_enlaces.clear(),
                        }
                    }
                    responder(h, r);
                }
                (Some(Pedido::Guardar { ruta, padres, aviso }), d) => {
                    let r = d.ok_or_else(|| crate::i18n::tr("No hay documento").to_string()).and_then(|d| guardar(d, &ruta, &padres));
                    if r.is_ok() {
                        historia.se_guardo();
                    }
                    let _ = aviso.send(r);
                }
                _ => {}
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
        // Las miniaturas van despues de las paginas que se estan mirando.
        if !cola.iter().any(|p| matches!(p, Pedido::Dibujar { .. })) {
            if let Some(Pedido::Mini { pag, w, h: alto }) = cola.iter().rposition(|p| matches!(p, Pedido::Mini { .. })).and_then(|i| cola.remove(i)) {
                if let Some(datos) = d.dibujar(pag, w, alto, 0, false) {
                    responder(h, Respuesta::Mini { pag, w, h: alto, datos });
                }
                continue;
            }
        }
        // La pagina pedida mas recientemente primero (es la que se esta mirando).
        if let Some(Pedido::Dibujar { pag, w, h: alto, giro, oscuro, gen }) = cola.iter().rposition(|p| matches!(p, Pedido::Dibujar { .. })).and_then(|i| cola.remove(i)) {
            if let Some(datos) = d.dibujar(pag, w, alto, giro, oscuro) {
                responder(h, Respuesta::Pagina { pag, w, h: alto, gen, datos });
            }
            if con_enlaces.insert(pag) {
                responder(h, Respuesta::Enlaces { pag, lista: d.enlaces(pag), propios: d.propios(pag), letras: d.letras(pag), marcas: d.marcas(pag), campos: d.campos(pag) });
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
            let Some(t) = tams.get(pag as usize) else { return hecho(Err(crate::i18n::tr("Página inválida").into())) };
            // 2x (144 ppp): nitida para compartir sin pesar demasiado.
            let (w, h) = ((t.w * 2.0) as i32, (t.h * 2.0) as i32);
            match d.dibujar(pag, w, h, 0, false) {
                Some(bgra) => hecho(std::fs::write(&destino, png(w as u32, h as u32, &bgra)).map(|_| crate::i18n::tr("Imagen guardada").to_string()).map_err(|e| e.to_string())),
                None => hecho(Err(crate::i18n::tr("No se pudo dibujar la página").into())),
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
        // Los atiende el ciclo: reemplazan el documento entero.
        Op::Deshacer | Op::Rehacer => hecho(Ok(String::new())),
        Op::Girar(pag) => editado(d, d.girar(pag), pag),
        Op::Eliminar(pag) => editado(d, d.eliminar(pag), None),
        Op::PonerTexto { pag, objeto, texto, x, y } => {
            let r = editado(d, d.poner_texto(pag, objeto, &texto, x, y), Some(pag));
            // El texto nuevo queda elegido, listo para moverlo.
            if objeto.is_none() { elegir_ultimo(d, pag, r) } else { r }
        }
        Op::Firmar { pag, x, y, ancho, firma } => match tams.get(pag as usize) {
            Some(t) => elegir_ultimo(d, pag, editado(d, d.firmar(pag, x, y, ancho, *t, &firma), Some(pag))),
            None => hecho(Err(crate::i18n::tr("Página inválida").into())),
        },
        Op::Transformar { pag, objeto, rect, dx, dy, escala } => editado(d, d.transformar(pag, objeto, rect, dx, dy, escala), Some(pag)),
        Op::Quitar { pag, objeto } => editado(d, d.quitar(pag, objeto), Some(pag)),
        Op::Marcar { tipo, paginas, color, nota } => {
            // El comentario va una sola vez, en la primera.
            let r = paginas.iter().enumerate().try_for_each(|(i, (p, rects))| d.marcar(*p, tipo, rects, color, if i == 0 { &nota } else { "" }));
            editado(d, r, if let [p] = paginas.as_slice() { Some(p.0) } else { None })
        }
        Op::Anotar { pag, indice, nota } => editado(d, d.anotar(pag, indice, &nota), Some(pag)),
        Op::Desmarcar { pag, indice } => editado(d, d.desmarcar(pag, indice), Some(pag)),
        Op::Llenar { pag, indice, valor } => editado(d, d.llenar(pag, indice, &valor), Some(pag)),
        Op::Tapar { paginas } => {
            let r = paginas.iter().try_for_each(|(p, rects)| d.tapar(*p, *tams.get(*p as usize).ok_or("")?, rects));
            editado(d, r, if let [p] = paginas.as_slice() { Some(p.0) } else { None })
        }
        Op::Agua(t) => editado(d, d.marca_agua(&t), None),
        Op::Proteger { destino, clave } => hecho((|| {
            let b = super::cifrar::proteger(&d.bytes()?, &clave)?;
            // Se comprueba antes de escribirlo: que abra con la contrasena y no sin ella.
            if Documento::de_bytes(b.clone(), &clave).is_err() || Documento::de_bytes(b.clone(), "").is_ok() {
                return Err(crate::i18n::tr("No se pudo cifrar este PDF").into());
            }
            escribir(&destino, &b)?;
            Ok(crate::i18n::tr("Copia con contraseña guardada. Si la olvidas, no hay forma de abrirla.").into())
        })()),
        Op::Firmas(ruta) => Respuesta::Firmas(std::fs::read(ruta).map(|b| d.firmas_digitales(&b)).unwrap_or_default()),
        Op::MoverPagina { de, a } => editado(d, d.mover_pagina(de, a), None),
        Op::Reconocer(pag) => {
            let Some(t) = tams.get(pag as usize) else { return hecho(Err(crate::i18n::tr("Página inválida").into())) };
            // Unos 200 puntos por pulgada, sin pasar el tope del reconocedor de Windows.
            let k = (200.0 / 72.0f32).min(2500.0 / t.w.max(t.h));
            let (w, h) = ((t.w * k) as i32, (t.h * k) as i32);
            match d.dibujar(pag, w, h, 0, false).and_then(|px| crate::recorte::palabras(&px, w, h)) {
                Some(l) if !l.is_empty() => Respuesta::Reconocido { pag, letras: super::marcas::de_palabras(&l, w as f32, h as f32) },
                _ => hecho(Err(crate::i18n::tr("No se encontró texto en esta página.").into())),
            }
        }
        Op::TextoEn { pag, x, y } => match d.texto_en(pag, x, y) {
            Ok(hay) => Respuesta::TextoEn { pag, x, y, hay },
            Err(e) => hecho(Err(e)),
        },
        Op::Copia(destino) => hecho(d.bytes().and_then(|b| escribir(&destino, &b)).map(|_| crate::i18n::tr("Copia guardada").to_string())),
        Op::Aligerar(destino) => hecho((|| {
            let antes = d.bytes()?;
            // Se trabaja en una copia: el documento abierto queda igual.
            let c = Documento::de_bytes(antes.clone(), "").map_err(|_| crate::i18n::tr("No se puede aligerar un PDF con contraseña.").to_string())?;
            let n = c.aligerar(120.0, 75)?;
            let ahora = c.bytes()?;
            if n == 0 || ahora.len() >= antes.len() {
                return Err(crate::i18n::tr("Este PDF ya está liviano: no se guardó otra copia.").into());
            }
            escribir(&destino, &ahora)?;
            Ok(crate::i18n::fmt("Guardado: {} → {}", &[&crate::explorador::datos::tamano(antes.len() as u64), &crate::explorador::datos::tamano(ahora.len() as u64)]))
        })()),
        Op::SacarNombre(n) => match d.adjunto_llamado(&n) {
            Some(o) => operar(d, tams, Op::Sacar(o)),
            None => hecho(Err(crate::i18n::fmt("No se encontró «{}» dentro de este PDF.", &[&n]))),
        },
        Op::Sacar(origen) => match d.sacar(origen) {
            Some((nombre, datos)) => Respuesta::Sacado { origen, nombre, datos },
            None => hecho(Err(crate::i18n::tr("No se pudo leer el documento de adentro").into())),
        },
        Op::Imprimir { hdc, desde, hasta, copias, nombre } => hecho(imprimir(d, tams, hdc, desde, hasta, copias, &nombre)),
    }
}

/// Lo recien agregado va al final de la pagina: se pide dejarlo elegido.
fn elegir_ultimo(d: &Documento, pag: i32, mut r: Respuesta) -> Respuesta {
    if let Respuesta::Editado { nuevo, .. } = &mut r {
        *nuevo = d.propios(pag).last().map(|p| p.objeto);
    }
    r
}

fn editado(d: &Documento, r: Result<(), String>, pag: Option<i32>) -> Respuesta {
    match r {
        Ok(()) => Respuesta::Editado { tams: d.tamanos(), indice: d.indice(), pag, ir: None, sucio: true, pasos: (0, 0), nuevo: None },
        Err(e) => Respuesta::Hecho { res: Err(e), copiar: None, reabrir: None },
    }
}

/// Escribe al lado y despues reemplaza: si algo falla a medias, el archivo original queda entero.
pub fn escribir(ruta: &std::path::Path, datos: &[u8]) -> Result<(), String> {
    let mut tmp = ruta.as_os_str().to_owned();
    tmp.push(".vantel-tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, datos).and_then(|_| std::fs::rename(&tmp, ruta)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Guarda el documento en su archivo y actualiza, hacia afuera, los que lo contienen. Primero se
/// arma y se comprueba todo en memoria; recien despues se escribe.
pub fn guardar(d: &Documento, ruta: &std::path::Path, padres: &[Padre]) -> Result<(), String> {
    let malo = || crate::i18n::tr("El PDF guardado no se pudo comprobar; el archivo original no se tocó").to_string();
    let mut datos = d.bytes()?;
    match Documento::de_bytes(datos.clone(), "") {
        Ok(q) if q.tamanos().len() == d.tamanos().len() => {}
        // Con contrasena no se puede volver a abrir sin ella: eso no es un error.
        Err(ErrorAbrir::Clave) => {}
        _ => return Err(malo()),
    }
    let mut salidas = vec![(ruta.to_path_buf(), datos.clone())];
    for (r, c, o) in padres {
        let p = Documento::abrir(r, c).map_err(|_| crate::i18n::tr("No se pudo abrir el documento que lo contiene").to_string())?;
        let n = p.tamanos().len();
        p.meter(*o, &datos)?;
        let nuevos = p.bytes()?;
        let q = Documento::de_bytes(nuevos.clone(), c).map_err(|_| malo())?;
        if q.tamanos().len() != n || q.sacar(*o).map(|x| x.1) != Some(datos) {
            return Err(malo());
        }
        datos = nuevos;
        salidas.push((r.clone(), datos.clone()));
    }
    // El de mas afuera es el archivo de verdad: va primero.
    for (r, b) in salidas.iter().rev() {
        escribir(r, b)?;
    }
    Ok(())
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

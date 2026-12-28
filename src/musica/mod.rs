//! Vantel Musica (`vantel.exe --musica [archivo]`): la musica del equipo, radios y canciones libres.
//!
//! Ideas de Spotube, escritas de nuevo y sin su codigo. A diferencia de el, no saca canciones de
//! YouTube ni de Spotify: usa los archivos propios y servicios abiertos (`internet`).

pub mod biblioteca;
mod extras;
pub(crate) mod internet;
pub mod motor;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use eframe::egui;
use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Vec2};
use serde::{Deserialize, Serialize};

use crate::i18n::{fmt, tr};
use crate::kit;
use crate::medios::{vaciar, Buzon};
use biblioteca::{Biblioteca, Cancion, Orden, Origen};
use internet::Letra;
use motor::{Estado, Motor, Pedido, Repetir};

const FILA: f32 = 54.0;
const PIE: f32 = 88.0;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    carpetas: Vec<PathBuf>,
    volumen: f32,
    aleatorio: bool,
    repetir: Repetir,
    /// Segundos de mezcla entre canciones.
    mezcla: u32,
    /// Buscar letras en internet sin preguntar cada vez.
    letras: bool,
    favoritas: Vec<Cancion>,
    listas: Vec<Lista>,
    cola: Vec<Cancion>,
    idx: usize,
    pos: f64,
    orden: Orden,
    /// Rutas en el orden de la persona (para `Orden::Mio`).
    mio: Vec<String>,
    /// Podcasts que se siguen.
    podcasts: Vec<internet::Podcast>,
    parejo: bool,
    ecualizar: bool,
    bandas: [f32; 10],
}

impl Default for Guardado {
    fn default() -> Self {
        Guardado { carpetas: vec![biblioteca::carpeta_musica()], volumen: 0.8, aleatorio: false, repetir: Repetir::No, mezcla: 0, letras: false, favoritas: Vec::new(), listas: Vec::new(), cola: Vec::new(), idx: 0, pos: 0.0, orden: Orden::Titulo, mio: Vec::new(), podcasts: Vec::new(), parejo: false, ecualizar: false, bandas: [0.0; 10] }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Lista {
    nombre: String,
    canciones: Vec<Cancion>,
}

#[derive(Clone, PartialEq)]
enum Vista {
    Canciones,
    Albumes,
    Album(usize),
    Artistas,
    Artista(usize),
    Favoritas,
    Lista(usize),
    Internet,
    Radio,
    Podcasts,
    /// Los episodios de `App::programa`.
    Podcast,
    Cola,
    Sonando,
    Opciones,
}

enum Noticia {
    Biblioteca(u32, Vec<Cancion>),
    Avance(usize, usize),
    Resultado(Vista, Result<Vec<Cancion>, String>),
    Letra(String, Result<Letra, String>),
    Podcasts(Result<Vec<internet::Podcast>, String>),
    /// De que programa son.
    Episodios(String, Result<Vec<Cancion>, String>),
    /// Datos cambiados: las canciones como quedaron, y el problema si lo hubo.
    Editadas(Vec<Cancion>, Option<String>),
    /// Portada pedida (clave y nivel) y lo que se pudo leer.
    Portada(String, u32, Option<crate::imagenes::Mini>),
}

/// Que hacer con una cancion desde su menu.
enum Accion {
    Tocar(usize),
    Despues(Vec<Cancion>),
    Agregar(Vec<Cancion>),
    /// Si alguna no era favorita, todas pasan a serlo.
    Favorita(Vec<Cancion>),
    ALista(usize, Vec<Cancion>),
    ListaNueva(Vec<Cancion>),
    Quitar(Vec<usize>),
    Editar(Vec<Cancion>),
    /// De donde estaba a donde queda.
    Mover(usize, usize),
}

type Cola = Arc<(Mutex<VecDeque<(String, u32)>>, Condvar)>;

/// Lados (en pixeles) en que se leen las portadas: cada una se pide al nivel que cubre el tamano con
/// que se ve en pantalla (ya multiplicado por la escala de Windows), nunca mas chica.
const NIVELES: [u32; 3] = [128, 256, 512];
/// Memoria de la tarjeta grafica para portadas. Las que se vieron en el ultimo cuadro nunca se sueltan.
const TOPE_GPU: usize = 48 << 20;
/// Memoria del lector para imagenes bajadas de internet (comprimidas), para no bajarlas de nuevo en
/// otro nivel.
const TOPE_CPU: usize = 8 << 20;

fn nivel_para(px: f32) -> u32 {
    NIVELES.iter().copied().find(|n| *n as f32 >= px).unwrap_or(NIVELES[NIVELES.len() - 1])
}

struct Portada {
    t: egui::TextureHandle,
    color: Color32,
    uso: u64,
    /// Lo que ocupa en la tarjeta grafica.
    bytes: usize,
}

/// Suelta las portadas que hace mas tiempo no se ven hasta quedar bajo `tope`. Nunca las del cuadro
/// actual ni las del anterior (asi no parpadea lo que esta a la vista). Devuelve las soltadas.
fn recortar(portadas: &mut HashMap<(String, u32), Portada>, gpu: &mut usize, tope: usize, cuadro: u64) -> Vec<(String, u32)> {
    if *gpu <= tope {
        return Vec::new();
    }
    let mut viejas: Vec<((String, u32), u64)> = portadas.iter().filter(|(_, p)| p.uso + 1 < cuadro).map(|(k, p)| (k.clone(), p.uso)).collect();
    viejas.sort_by_key(|x| x.1);
    let mut fuera = Vec::new();
    for (k, _) in viejas {
        if *gpu <= tope {
            break;
        }
        if let Some(p) = portadas.remove(&k) {
            *gpu -= p.bytes;
            fuera.push(k);
        }
    }
    fuera
}

struct App {
    motor: Motor,
    g: Guardado,
    bib: Biblioteca,
    vista: Vista,
    atras: Vec<Vista>,
    buscar: String,
    /// Canciones que cumplen la busqueda (se recalcula al escribir).
    halladas: Option<(String, Vec<usize>)>,
    noticias: Buzon<Noticia>,
    entrantes: Buzon<String>,
    avance: Option<(usize, usize)>,
    turno: u32,
    /// Cancion que se esta arrastrando.
    arrastra: Option<usize>,
    /// Cambio de lugar en «Canciones», para cuando la lista vuelva de estar prestada.
    mudanza: Option<(usize, usize)>,
    en_linea: HashMap<bool, (String, Option<Result<Vec<Cancion>, String>>)>,
    letra: Option<(String, Option<Result<Letra, String>>)>,
    portadas: HashMap<(String, u32), Portada>,
    /// Lo que ocupan las portadas en la tarjeta grafica.
    gpu: usize,
    /// Canciones sin portada (no se vuelven a buscar en otro nivel).
    sin_portada: HashSet<String>,
    pedidas: HashSet<(String, u32)>,
    cola_portadas: Cola,
    cuadro: u64,
    vez: u64,
    renombrando: Option<(usize, String)>,
    /// Canciones elegidas en la lista que se ve (y cuantas tenia, para soltarlas si cambia).
    elegidas: HashSet<usize>,
    ancla: usize,
    elegidas_en: (Option<Vista>, usize),
    editor: Option<extras::Editor>,
    /// Lo buscado en podcasts y lo que llego.
    hallados: Option<(String, Option<Result<Vec<internet::Podcast>, String>>)>,
    programa: Option<(internet::Podcast, Option<Result<Vec<Cancion>, String>>)>,
    /// Minutos del apagado automatico (-1: al terminar la cancion).
    dormir: i32,
    /// En el reproductor chico: de que tamano era la ventana.
    mini: Option<Vec2>,
    /// Aviso corto y cuando se puso.
    nota: Option<(String, std::time::Instant)>,
    ctx: egui::Context,
    sistema: bool,
    cambios: bool,
    guardado: std::time::Instant,
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("musica.json")
}

pub fn ejecutar() {
    // De aqui salen el idioma y el nombre de su ventana.
    let _ = crate::config::cargar();
    let pedidos: Vec<String> = std::env::args().skip(1).map(|a| a.trim_matches('"').to_string()).filter(|a| !a.starts_with("--")).collect();
    if !kit::unica("musica", &pedidos) {
        return;
    }
    let g: Guardado = std::fs::read(archivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    kit::abrir(crate::i18n::tr("Vantel Música"), include_bytes!("../../assets/logo/apps/rgba/vantel-musica-96.rgba"), [1120.0, 720.0], [760.0, 480.0], move |ctx| {
        let mut a = App::nueva(ctx, g, biblioteca::guardada());
        kit::vigilar("musica", ctx, a.entrantes.clone());
        for _ in 0..3 {
            a.lector_de_portadas();
        }
        a.escanear();
        if pedidos.is_empty() {
            a.retomar();
        } else {
            a.abrir(pedidos);
        }
        a
    });
}

impl App {
    fn nueva(ctx: &egui::Context, g: Guardado, canciones: Vec<Cancion>) -> App {
        let c = ctx.clone();
        let motor = Motor::nuevo(move || c.request_repaint());
        motor.mandar(Pedido::Volumen(g.volumen));
        motor.mandar(Pedido::Aleatorio(g.aleatorio));
        motor.mandar(Pedido::Repetir(g.repetir));
        motor.mandar(Pedido::Mezcla(g.mezcla as f32));
        crate::ecualizador::poner(g.ecualizar, &g.bandas);
        motor.mandar(Pedido::Parejo(g.parejo));
        App {
            motor,
            bib: Biblioteca::armar(canciones, g.orden, &g.mio),
            g,
            vista: Vista::Canciones,
            atras: Vec::new(),
            buscar: String::new(),
            halladas: None,
            noticias: Default::default(),
            entrantes: Default::default(),
            avance: None,
            turno: 0,
            arrastra: None,
            mudanza: None,
            en_linea: HashMap::new(),
            letra: None,
            portadas: HashMap::new(),
            gpu: 0,
            sin_portada: HashSet::new(),
            pedidas: HashSet::new(),
            cola_portadas: Default::default(),
            cuadro: 0,
            vez: 0,
            renombrando: None,
            elegidas: HashSet::new(),
            ancla: 0,
            elegidas_en: (None, 0),
            editor: None,
            hallados: None,
            programa: None,
            dormir: 0,
            mini: None,
            nota: None,
            ctx: ctx.clone(),
            sistema: false,
            cambios: false,
            guardado: std::time::Instant::now(),
        }
    }

    /// Hace algo en otro hilo y deja el resultado en el buzon.
    fn aparte(&self, f: impl FnOnce() -> Noticia + Send + 'static) {
        let (n, c) = (self.noticias.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = f();
            n.lock().unwrap_or_else(|e| e.into_inner()).push(r);
            c.request_repaint();
        });
    }

    fn lector_de_portadas(&self) {
        let (cola, n, c) = (self.cola_portadas.clone(), self.noticias.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            // Imagenes bajadas de internet, comprimidas: otro nivel de la misma no se vuelve a bajar.
            let mut bajadas: VecDeque<(String, Vec<u8>)> = VecDeque::new();
            loop {
                let (clave, nivel) = {
                    let mut q = cola.0.lock().unwrap();
                    loop {
                        // Primero lo ultimo pedido: es lo que esta a la vista.
                        if let Some(k) = q.pop_back() {
                            break k;
                        }
                        q = cola.1.wait(q).unwrap();
                    }
                };
                let m = if clave.starts_with("http") {
                    let guardada = bajadas.iter().position(|x| x.0 == clave);
                    let b = match guardada {
                        Some(i) => bajadas.remove(i).map(|x| x.1),
                        None => internet::bajar_imagen(&clave),
                    };
                    let m = b.as_deref().and_then(|b| crate::imagenes::mini_de_bytes(b, nivel));
                    if let Some(b) = b {
                        bajadas.push_back((clave.clone(), b));
                        while bajadas.len() > 1 && bajadas.iter().map(|x| x.1.len()).sum::<usize>() > TOPE_CPU {
                            bajadas.pop_front();
                        }
                    }
                    m
                } else {
                    crate::imagenes::mini_de_archivo(&clave, nivel)
                };
                n.lock().unwrap_or_else(|e| e.into_inner()).push(Noticia::Portada(clave, nivel, m));
                c.request_repaint();
            }
        });
    }

    fn escanear(&mut self) {
        self.avance = Some((0, 0));
        // Si se agrega una carpeta mientras se buscaba en otra, vale solo la ultima busqueda.
        self.turno += 1;
        let turno = self.turno;
        let (carpetas, n, c) = (self.g.carpetas.clone(), self.noticias.clone(), self.ctx.clone());
        let previas = self.bib.canciones.clone();
        self.aparte(move || {
            Noticia::Biblioteca(turno, biblioteca::escanear(&carpetas, previas, |h, t| {
                n.lock().unwrap_or_else(|e| e.into_inner()).push(Noticia::Avance(h, t));
                c.request_repaint();
            }))
        });
    }

    fn retomar(&mut self) {
        if !self.g.cola.is_empty() {
            self.motor.mandar(Pedido::Cargar(self.g.cola.clone(), self.g.idx, self.g.pos));
        }
    }

    /// Abre archivos: uno solo trae consigo los de su carpeta.
    fn abrir(&mut self, rutas: Vec<String>) {
        for l in rutas.iter().map(PathBuf::from).filter(|p| extras::es_m3u(p)) {
            self.importar_m3u(&l);
        }
        let mut v: Vec<PathBuf> = Vec::new();
        for r in rutas.iter().map(PathBuf::from) {
            if r.is_dir() {
                v.extend(std::fs::read_dir(&r).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| biblioteca::es_musica(p)));
            } else if biblioteca::es_musica(&r) {
                v.push(r);
            }
        }
        let mut i = 0;
        if let ([uno], Some(d)) = (&v[..], v.first().and_then(|p| p.parent().map(|d| d.to_path_buf()))) {
            let uno = uno.clone();
            v = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| biblioteca::es_musica(p)).collect();
            v.sort_by(|a, b| crate::explorador::datos::natural(&a.to_string_lossy(), &b.to_string_lossy()));
            i = v.iter().position(|p| *p == uno).unwrap_or(0);
        }
        if v.is_empty() {
            return;
        }
        let conocidas: HashMap<&str, &Cancion> = self.bib.canciones.iter().map(|c| (c.ruta.as_str(), c)).collect();
        let c: Vec<Cancion> = v.iter().take(2000).map(|p| conocidas.get(p.to_string_lossy().as_ref()).map(|c| (*c).clone()).unwrap_or_else(|| biblioteca::leer(p))).collect();
        self.motor.mandar(Pedido::Tocar(c, i));
        self.vista = Vista::Sonando;
    }

    fn ir(&mut self, v: Vista) {
        if v != self.vista {
            self.atras.push(std::mem::replace(&mut self.vista, v));
            let n = self.atras.len();
            if n > 30 {
                self.atras.remove(0);
            }
        }
        self.buscar.clear();
        self.halladas = None;
        let red = match self.vista {
            Vista::Radio => Some(true),
            Vista::Internet => Some(false),
            _ => None,
        };
        if let Some(radio) = red.filter(|r| !self.en_linea.contains_key(r)) {
            self.consultar(radio, String::new());
        }
    }

    fn consultar(&mut self, radio: bool, q: String) {
        self.en_linea.insert(radio, (q.clone(), None));
        self.aparte(move || if radio { Noticia::Resultado(Vista::Radio, internet::radios(&q, &internet::pais())) } else { Noticia::Resultado(Vista::Internet, internet::canciones(&q)) });
    }

    fn leer_noticias(&mut self) {
        for n in vaciar(&self.noticias) {
            match n {
                Noticia::Avance(h, t) => self.avance = Some((h, t)),
                Noticia::Biblioteca(t, _) if t != self.turno => {}
                Noticia::Biblioteca(_, c) => {
                    self.avance = None;
                    self.bib = Biblioteca::armar(c, self.g.orden, &self.g.mio);
                    self.halladas = None;
                    // Los numeros de album y artista cambiaron.
                    let suelta = |v: &Vista| matches!(v, Vista::Album(_) | Vista::Artista(_));
                    self.atras.retain(|v| !suelta(v));
                    if suelta(&self.vista) {
                        self.vista = if matches!(self.vista, Vista::Album(_)) { Vista::Albumes } else { Vista::Artistas };
                    }
                }
                Noticia::Resultado(v, r) => {
                    if let Some(x) = self.en_linea.get_mut(&(v == Vista::Radio)) {
                        x.1 = Some(r);
                    }
                }
                Noticia::Podcasts(r) => {
                    if let Some(h) = self.hallados.as_mut() {
                        h.1 = Some(r);
                    }
                }
                Noticia::Episodios(f, r) => {
                    if let Some(p) = self.programa.as_mut().filter(|p| p.0.feed == f) {
                        p.1 = Some(r);
                    }
                }
                Noticia::Editadas(l, e) => self.editadas(l, e),
                Noticia::Letra(clave, r) => {
                    if let Some(l) = self.letra.as_mut().filter(|l| l.0 == clave) {
                        l.1 = Some(r);
                    }
                }
                Noticia::Portada(clave, nivel, m) => match m {
                    None => {
                        self.pedidas.remove(&(clave.clone(), nivel));
                        self.sin_portada.insert(clave);
                    }
                    Some(m) => {
                        let n = (m.px.len() / 4).max(1) as u64;
                        let s = m.px.chunks_exact(4).fold([0u64; 3], |a, p| [a[0] + p[0] as u64, a[1] + p[1] as u64, a[2] + p[2] as u64]);
                        let color = Color32::from_rgb((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8);
                        let bytes = m.w * m.h * 4;
                        let img = egui::ColorImage::from_rgba_premultiplied([m.w, m.h], &m.px);
                        // Los pixeles ya van a la tarjeta grafica: se sueltan de inmediato.
                        drop(m);
                        let t = self.ctx.load_texture(format!("{clave}@{nivel}"), img, egui::TextureOptions::LINEAR);
                        self.gpu += bytes;
                        if let Some(vieja) = self.portadas.insert((clave, nivel), Portada { t, color, uso: self.cuadro, bytes }) {
                            self.gpu -= vieja.bytes;
                        }
                        for k in recortar(&mut self.portadas, &mut self.gpu, TOPE_GPU, self.cuadro) {
                            self.pedidas.remove(&k);
                        }
                    }
                },
            }
        }
        let e = vaciar(&self.entrantes);
        if !e.is_empty() {
            self.abrir(e);
        }
        let soltados: Vec<String> = self.ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().to_string()).filter(|p| !p.is_empty()).collect());
        if !soltados.is_empty() {
            self.abrir(soltados);
        }
    }

    /// La portada para verla de `px` pixeles de lado. Si aun no esta en ese nivel, la pide y mientras
    /// tanto devuelve la mas grande que ya haya (sin parpadeo). Si ya hay una de nivel mayor, usa esa
    /// y no lee otra.
    fn portada(&mut self, clave: &str, px: f32) -> Option<&Portada> {
        if clave.is_empty() || self.sin_portada.contains(clave) {
            return None;
        }
        let nivel = nivel_para(px);
        let mut k = (clave.to_string(), nivel);
        let tiene = |p: &HashMap<(String, u32), Portada>, k: &mut (String, u32), n: u32| {
            k.1 = n;
            p.contains_key(k)
        };
        let cubre = NIVELES.iter().copied().filter(|n| *n >= nivel).find(|n| tiene(&self.portadas, &mut k, *n));
        let elegido = match cubre {
            Some(n) => Some(n),
            None => {
                k.1 = nivel;
                if self.pedidas.insert(k.clone()) {
                    self.cola_portadas.0.lock().unwrap().push_back(k.clone());
                    self.cola_portadas.1.notify_one();
                }
                NIVELES.iter().rev().copied().find(|n| tiene(&self.portadas, &mut k, *n))
            }
        };
        k.1 = elegido?;
        let c = self.cuadro;
        self.portadas.get_mut(&k).map(|p| {
            p.uso = c;
            &*p
        })
    }

    /// Color de la portada, de cualquier nivel que ya este leido (no pide nada).
    fn color_portada(&mut self, clave: &str) -> Option<Color32> {
        let c = self.cuadro;
        for n in NIVELES.iter().rev() {
            if let Some(p) = self.portadas.get_mut(&(clave.to_string(), *n)) {
                p.uso = c;
                return Some(p.color);
            }
        }
        None
    }

    /// Dibuja la portada (o un icono) en `r`.
    fn pintar_portada(&mut self, ui: &egui::Ui, clave: &str, r: Rect, radio: u8, icono: &str) {
        let p = ui.painter();
        let px = r.width().max(r.height()) * ui.ctx().pixels_per_point();
        match self.portada(clave, px).map(|p| (p.t.id(), p.t.size_vec2())) {
            Some((id, s)) => {
                // Se recorta al centro para que siempre quede cuadrada.
                let (u, v) = if s.x > s.y { ((1.0 - s.y / s.x) / 2.0, 0.0) } else { (0.0, (1.0 - s.x / s.y) / 2.0) };
                let uv = Rect::from_min_max(egui::pos2(u, v), egui::pos2(1.0 - u, 1.0 - v));
                p.add(egui::epaint::RectShape::filled(r, CornerRadius::same(radio), Color32::WHITE).with_texture(id, uv));
            }
            None => portada_generada(p, clave, r, radio, icono),
        }
    }

    fn es_favorita(&self, c: &Cancion) -> bool {
        self.g.favoritas.iter().any(|f| f.ruta == c.ruta)
    }

    fn hacer(&mut self, a: Accion, lista: &[Cancion]) {
        match a {
            Accion::Tocar(i) => {
                // De una radio no se pasa sola a la otra: la cola es solo esa.
                if lista[i].origen == Origen::Radio {
                    self.motor.mandar(Pedido::Tocar(vec![lista[i].clone()], 0));
                } else {
                    self.motor.mandar(Pedido::Tocar(lista.to_vec(), i));
                }
            }
            Accion::Despues(c) => self.motor.mandar(Pedido::Despues(c)),
            Accion::Agregar(c) => self.motor.mandar(Pedido::Agregar(c)),
            Accion::Editar(c) => self.editor = Some(extras::Editor::nuevo(c)),
            Accion::Favorita(l) => {
                if l.iter().all(|c| self.es_favorita(c)) {
                    self.g.favoritas.retain(|f| l.iter().all(|c| f.ruta != c.ruta));
                } else {
                    for c in l.into_iter().rev() {
                        if !self.es_favorita(&c) {
                            self.g.favoritas.insert(0, c);
                        }
                    }
                }
                self.cambios = true;
            }
            Accion::ALista(i, c) => {
                if let Some(l) = self.g.listas.get_mut(i) {
                    l.canciones.extend(c);
                    self.cambios = true;
                }
            }
            Accion::ListaNueva(c) => {
                self.g.listas.push(Lista { nombre: fmt("Lista {}", &[&(self.g.listas.len() + 1)]), canciones: c });
                self.cambios = true;
            }
            Accion::Mover(de, a) => {
                match self.vista {
                    Vista::Cola => self.motor.mandar(Pedido::Mover(de, a)),
                    Vista::Favoritas => biblioteca::mover(&mut self.g.favoritas, de, a),
                    Vista::Canciones => self.mudanza = Some((de, a)),
                    Vista::Lista(l) => {
                        if let Some(l) = self.g.listas.get_mut(l) {
                            biblioteca::mover(&mut l.canciones, de, a);
                        }
                    }
                    _ => return,
                }
                self.cambios = true;
            }
            Accion::Quitar(mut v) => {
                // De atras hacia adelante: asi las que faltan no cambian de numero.
                v.sort();
                for i in v.into_iter().rev() {
                    match self.vista {
                        Vista::Cola => self.motor.mandar(Pedido::Quitar(i)),
                        Vista::Lista(l) => {
                            if let Some(l) = self.g.listas.get_mut(l).filter(|l| i < l.canciones.len()) {
                                l.canciones.remove(i);
                            }
                        }
                        _ => {}
                    }
                }
                self.elegidas.clear();
                self.cambios = true;
            }
        }
    }

    /// Lista de canciones. Solo se dibujan las que se ven, asi da igual si son diez o diez mil.
    fn canciones(&mut self, ui: &mut egui::Ui, lista: &[Cancion], e: &Estado, numeradas: bool) {
        let actual = e.actual().map(|c| c.ruta.clone());
        let se_quita = matches!(self.vista, Vista::Cola | Vista::Lista(_));
        let ancho_album = ui.available_width() > 700.0;
        // Buscando se ve solo una parte: ahi no tiene sentido cambiar el orden.
        let se_ordena = lista.len() > 1 && (matches!(self.vista, Vista::Cola | Vista::Lista(_) | Vista::Favoritas) || (self.vista == Vista::Canciones && self.buscar.is_empty()));
        let paso = FILA + 2.0;
        let puntero = ui.input(|i| i.pointer.interact_pos());
        let mut destino = None;
        let mut hacer = None;
        // Lo elegido vale mientras se mire la misma lista.
        let aqui = (Some(self.vista.clone()), lista.len());
        if self.elegidas_en != aqui {
            self.elegidas.clear();
            self.elegidas_en = aqui;
        }
        if !ui.ctx().egui_wants_keyboard_input() && self.editor.is_none() {
            let (todo, suelta, quita) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::CTRL, egui::Key::A), !self.elegidas.is_empty() && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape), i.key_pressed(egui::Key::Delete)));
            if todo {
                self.elegidas = (0..lista.len()).collect();
            } else if suelta && self.arrastra.is_none() {
                self.elegidas.clear();
            } else if quita && se_quita && !self.elegidas.is_empty() {
                hacer = Some(Accion::Quitar(self.elegidas.iter().copied().collect()));
            }
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().id_salt(lista.len()).auto_shrink([false, false]).show_rows(ui, FILA, lista.len(), |ui, rango| {
            let cero = ui.cursor().top() - rango.start as f32 * paso;
            let (izq, ancho) = (ui.cursor().left(), ui.available_width());
            for i in rango {
                let c = &lista[i];
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FILA), if se_ordena { Sense::click_and_drag() } else { Sense::click() });
                if se_ordena && resp.drag_started_by(egui::PointerButton::Primary) {
                    self.arrastra = Some(i);
                }
                if self.arrastra == Some(i) {
                    ui.painter().rect_filled(r, kit::rc(), kit::acento().gamma_multiply(0.16));
                }
                let sonando = if self.vista == Vista::Cola { e.idx == Some(i) } else { actual.as_deref() == Some(&c.ruta) };
                let encima = resp.contains_pointer();
                let elegida = self.elegidas.contains(&i);
                if elegida && !sonando {
                    ui.painter().rect_filled(r, kit::rc(), kit::acento().gamma_multiply(0.14));
                }
                let mut colores = (kit::tenue(), kit::texto());
                if encima || sonando {
                    colores = kit::resaltar(ui.painter(), r, sonando as u8 as f32, encima as u8 as f32);
                }
                let (c_ico, c_tit) = colores;
                let c_det = if sonando { kit::mezcla(c_tit, kit::hoja(), 0.25) } else { kit::tenue() };
                let cy = r.center().y;
                let rp = Rect::from_center_size(egui::pos2(r.left() + 30.0, cy), Vec2::splat(42.0));
                let clave = c.clave_portada().to_string();
                let ic = if c.origen == Origen::Radio { "ondas" } else { "musica" };
                if numeradas {
                    if !encima {
                        ui.painter().text(rp.center(), Align2::CENTER_CENTER, if c.pista > 0 { c.pista } else { i as u32 + 1 }, FontId::proportional(13.0), if sonando { c_ico } else { kit::tenue() });
                    }
                } else {
                    self.pintar_portada(ui, &clave, rp, kit::rchico(8).nw, ic);
                }
                if encima {
                    if !numeradas {
                        ui.painter().rect_filled(rp, kit::rchico(8), Color32::from_black_alpha(140));
                    }
                    kit::pintar_icono(ui.painter(), rp.center(), if sonando && e.suena { "pausa" } else { "play" }, 18.0, if numeradas { c_tit } else { Color32::WHITE });
                }
                let der = r.right() - 14.0;
                let dura = if c.dura > 0.0 { kit::duracion(c.dura) } else { c.album.clone() };
                ui.painter().text(egui::pos2(der, cy), Align2::RIGHT_CENTER, if c.origen == Origen::Archivo || c.dura > 0.0 { dura } else { c.album.clone() }, FontId::proportional(12.5), c_det);
                let fav = self.es_favorita(c);
                let rf = Rect::from_center_size(egui::pos2(der - 78.0, cy), Vec2::splat(30.0));
                let mut en_fav = false;
                if encima || fav {
                    en_fav = encima && ui.rect_contains_pointer(rf);
                    kit::pintar_icono(ui.painter(), rf.center(), "corazon", 16.0, if fav && sonando { c_ico } else if fav { kit::tinta_acento() } else if en_fav { c_tit } else { c_det });
                }
                let x0 = rp.right() + 12.0;
                let fin = rf.left() - 12.0;
                let medio = if ancho_album && c.origen == Origen::Archivo && !numeradas { x0 + (fin - x0) * 0.58 } else { fin };
                let pinta = |t: &str, x: f32, hasta: f32, y: f32, tam: f32, col: Color32| {
                    let z = Rect::from_min_max(egui::pos2(x, r.top()), egui::pos2(hasta - 10.0, r.bottom()));
                    ui.painter().with_clip_rect(z.intersect(ui.clip_rect())).text(egui::pos2(x, y), Align2::LEFT_CENTER, t, FontId::proportional(tam), col);
                };
                if c.artista.is_empty() {
                    pinta(&c.titulo, x0, medio, cy, 14.0, if sonando { c_tit } else { kit::texto() });
                } else {
                    pinta(&c.titulo, x0, medio, cy - 9.0, 14.0, if sonando { c_tit } else { kit::texto() });
                    pinta(&c.artista, x0, medio, cy + 10.0, 12.0, c_det);
                }
                if medio < fin {
                    pinta(&c.album, medio, fin, cy, 12.5, c_det);
                }
                if resp.clicked() {
                    let donde = resp.interact_pointer_pos().unwrap_or_default();
                    let m = ui.input(|i| i.modifiers);
                    if en_fav {
                        hacer = Some(Accion::Favorita(vec![c.clone()]));
                    } else if m.shift {
                        self.elegidas = (self.ancla.min(i)..=self.ancla.max(i)).collect();
                    } else if m.ctrl {
                        if !self.elegidas.remove(&i) {
                            self.elegidas.insert(i);
                        }
                        self.ancla = i;
                    } else if rp.contains(donde) {
                        if sonando {
                            self.motor.mandar(Pedido::Alternar);
                        } else {
                            hacer = Some(Accion::Tocar(i));
                        }
                    } else {
                        self.elegidas = HashSet::from([i]);
                        self.ancla = i;
                    }
                }
                if resp.double_clicked() && !en_fav && !resp.interact_pointer_pos().is_some_and(|p| rp.contains(p)) {
                    hacer = Some(Accion::Tocar(i));
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", c.titulo, c.artista)));
                if resp.secondary_clicked() && !elegida {
                    self.elegidas = HashSet::from([i]);
                    self.ancla = i;
                }
                resp.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    // El menu vale para todas las elegidas.
                    let mut cuales: Vec<usize> = if self.elegidas.contains(&i) { self.elegidas.iter().copied().filter(|k| *k < lista.len()).collect() } else { vec![i] };
                    cuales.sort();
                    let todas = || cuales.iter().map(|k| lista[*k].clone()).collect::<Vec<_>>();
                    let varias = cuales.len() > 1;
                    if varias {
                        ui.label(RichText::new(fmt("{} canciones elegidas", &[&cuales.len()])).size(12.0).color(kit::tenue()));
                    }
                    if ui.button(tr("Reproducir")).clicked() {
                        hacer = Some(Accion::Tocar(i));
                        ui.close();
                    }
                    if c.origen != Origen::Radio {
                        if ui.button(tr("Reproducir a continuación")).clicked() {
                            hacer = Some(Accion::Despues(todas()));
                            ui.close();
                        }
                        if ui.button(tr("Agregar a la cola")).clicked() {
                            hacer = Some(Accion::Agregar(todas()));
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button(if fav { tr("Quitar de favoritas") } else { tr("Agregar a favoritas") }).clicked() {
                        hacer = Some(Accion::Favorita(todas()));
                        ui.close();
                    }
                    ui.menu_button(tr("Agregar a una lista"), |ui| {
                        for (k, l) in self.g.listas.iter().enumerate() {
                            if ui.button(&l.nombre).clicked() {
                                hacer = Some(Accion::ALista(k, todas()));
                                ui.close();
                            }
                        }
                        if ui.button(tr("Lista nueva")).clicked() {
                            hacer = Some(Accion::ListaNueva(todas()));
                            ui.close();
                        }
                    });
                    if c.origen == Origen::Archivo {
                        ui.separator();
                        crate::enviar::menu(ui, "musica", || crate::enviar::Paquete::archivos(todas().into_iter().filter(|c| c.origen == Origen::Archivo).map(|c| c.ruta.into()).collect()));
                        if ui.button(tr("Editar datos…")).clicked() {
                            hacer = Some(Accion::Editar(todas().into_iter().filter(|c| c.origen == Origen::Archivo).collect()));
                            ui.close();
                        }
                        if ui.button(tr("Mostrar en la carpeta")).clicked() {
                            if let Some(d) = std::path::Path::new(&c.ruta).parent() {
                                let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").arg(d).spawn();
                            }
                            ui.close();
                        }
                    }
                    if se_ordena && !varias {
                        ui.separator();
                        for (t, a, puede) in [(tr("Subir"), i.saturating_sub(1), i > 0), (tr("Bajar"), i + 1, i + 1 < lista.len()), (tr("Al principio"), 0, i > 0), (tr("Al final"), lista.len() - 1, i + 1 < lista.len())] {
                            if ui.add_enabled(puede, egui::Button::new(t)).clicked() {
                                hacer = Some(Accion::Mover(i, a));
                                ui.close();
                            }
                        }
                    }
                    if se_quita && !(self.vista == Vista::Cola && sonando) {
                        ui.separator();
                        if ui.button(tr("Quitar de aquí")).clicked() {
                            hacer = Some(Accion::Quitar(cuales.clone()));
                            ui.close();
                        }
                    }
                });
            }
            if let (Some(de), Some(p)) = (self.arrastra.filter(|d| *d < lista.len()), puntero) {
                let hueco = ((p.y - cero) / paso).round().clamp(0.0, lista.len() as f32) as usize;
                destino = Some((de, if hueco > de { hueco - 1 } else { hueco }));
                let y = cero + hueco as f32 * paso - 1.0;
                ui.painter().rect_filled(Rect::from_min_size(egui::pos2(izq + 8.0, y - 1.5), Vec2::new(ancho - 16.0, 3.0)), CornerRadius::same(2), kit::acento());
                // Cerca del borde, la lista corre sola.
                let z = ui.clip_rect();
                let fuera = if p.y < z.top() + 40.0 { z.top() + 40.0 - p.y } else { (z.bottom() - 40.0 - p.y).min(0.0) };
                if fuera != 0.0 {
                    ui.scroll_with_delta_animation(Vec2::new(0.0, fuera.clamp(-40.0, 40.0) * 0.4), egui::style::ScrollAnimation::none());
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                ui.ctx().request_repaint();
                // La cancion acompana al mouse.
                let capa = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("arrastra")));
                let g = capa.layout_no_wrap(lista[de].titulo.clone(), FontId::proportional(13.5), kit::texto());
                let caja = Rect::from_min_size(p + Vec2::new(14.0, 4.0), g.size() + Vec2::new(20.0, 12.0));
                capa.rect_filled(caja, kit::rc(), kit::mezcla(kit::fondo(), kit::texto(), 0.16));
                capa.galley(caja.min + Vec2::new(10.0, 6.0), g, kit::texto());
            }
        });
        if self.arrastra.is_some() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.arrastra = None;
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.arrastra = None;
                hacer = destino.filter(|(de, a)| de != a).map(|(de, a)| Accion::Mover(de, a)).or(hacer);
            }
        }
        if let Some(a) = hacer {
            // Si lo que suena es esta misma lista, la cola sigue el orden nuevo.
            if let Accion::Mover(de, a) = a {
                if self.vista != Vista::Cola && e.cola.len() == lista.len() && e.cola.iter().zip(lista).all(|(x, y)| x.ruta == y.ruta) {
                    self.motor.mandar(Pedido::Mover(de, a));
                }
            }
            self.hacer(a, lista);
        }
    }

    /// Guarda el orden en que quedaron las canciones despues de mover una.
    fn mudar(&mut self) {
        let Some((de, a)) = self.mudanza.take() else { return };
        let mut v = std::mem::take(&mut self.bib.canciones);
        biblioteca::mover(&mut v, de, a);
        self.g.mio = v.iter().map(|c| c.ruta.clone()).collect();
        self.g.orden = Orden::Mio;
        self.ordenar(v);
    }

    fn ordenar(&mut self, v: Vec<Cancion>) {
        self.bib = Biblioteca::armar(v, self.g.orden, &self.g.mio);
        self.halladas = None;
        self.cambios = true;
        // Los numeros de album y artista pueden haber cambiado.
        self.atras.retain(|v| !matches!(v, Vista::Album(_) | Vista::Artista(_)));
    }

    fn lateral(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut ir = None;
        let mut item = |ui: &mut egui::Ui, v: Vista, i: &str, t: &str, n: Option<usize>, sel: bool| {
            if kit::entrada(ui, i, t, n, sel).clicked() {
                ir = Some(v);
            }
        };
        let v = self.vista.clone();
        // «Opciones» queda fija abajo; lo demas se desplaza si la ventana es baja (antes se montaban).
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            item(ui, Vista::Opciones, "ajustes", tr("Opciones"), None, v == Vista::Opciones);
            ui.add_space(4.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    item(ui, Vista::Sonando, "play", tr("Sonando"), None, v == Vista::Sonando);
                    item(ui, Vista::Cola, "menu", tr("Cola"), None, v == Vista::Cola);
                    ui.add_space(12.0);
                    item(ui, Vista::Canciones, "musica", tr("Canciones"), Some(self.bib.canciones.len()), v == Vista::Canciones);
                    item(ui, Vista::Albumes, "cuadricula", tr("Álbumes"), Some(self.bib.albumes.len()), matches!(v, Vista::Albumes | Vista::Album(_)));
                    item(ui, Vista::Artistas, "microfono", tr("Artistas"), Some(self.bib.artistas.len()), matches!(v, Vista::Artistas | Vista::Artista(_)));
                    item(ui, Vista::Favoritas, "corazon", tr("Favoritas"), Some(self.g.favoritas.len()), v == Vista::Favoritas);
                    ui.add_space(12.0);
                    item(ui, Vista::Internet, "nube", tr("Música libre"), None, v == Vista::Internet);
                    item(ui, Vista::Radio, "ondas", tr("Radios"), None, v == Vista::Radio);
                    item(ui, Vista::Podcasts, "microfono", tr("Podcasts"), (!self.g.podcasts.is_empty()).then_some(self.g.podcasts.len()), matches!(v, Vista::Podcasts | Vista::Podcast));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.available_width() > 80.0 {
                            ui.add_space(10.0);
                            kit::rotulo(ui, tr("Listas"));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if kit::boton_icono_de(ui, "mas", tr("Lista nueva"), false, 26.0, 14.0).clicked() {
                                self.g.listas.push(Lista { nombre: fmt("Lista {}", &[&(self.g.listas.len() + 1)]), canciones: Vec::new() });
                                self.cambios = true;
                            }
                        });
                    });
                    for (i, l) in self.g.listas.iter().enumerate() {
                        item(ui, Vista::Lista(i), "nota", &l.nombre, Some(l.canciones.len()), v == Vista::Lista(i));
                    }
                });
            });
        });
        if let Some(x) = ir {
            self.ir(x);
        }
    }

    /// Titulo de la vista con los botones para reproducir todo.
    fn encabezado(&mut self, ui: &mut egui::Ui, t: &str, detalle: &str, lista: &[Cancion]) {
        ui.horizontal(|ui| {
            if matches!(self.vista, Vista::Album(_) | Vista::Artista(_)) && kit::boton_icono(ui, "chevron_izq", tr("Volver"), false).clicked() {
                self.vista = self.atras.pop().unwrap_or(Vista::Canciones);
            }
            // Un album o un artista se presenta con su portada, no solo con su nombre.
            if let (Vista::Album(_) | Vista::Artista(_), Some(c)) = (&self.vista, lista.first()) {
                let (clave, redondo) = (c.clave_portada().to_string(), matches!(self.vista, Vista::Artista(_)));
                let (r, _) = ui.allocate_exact_size(Vec2::splat(92.0), Sense::hover());
                self.pintar_portada(ui, &clave, r, if redondo { 46 } else { kit::rt().nw }, if redondo { "microfono" } else { "musica" });
                ui.add_space(8.0);
            }
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 110.0).max(100.0));
                ui.spacing_mut().item_spacing.y = 2.0;
                kit::titulo(ui, &crate::tema::titulo(t), detalle);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if lista.len() > 1 && lista[0].origen != Origen::Radio {
                    if kit::boton_redondo(ui, "play", tr("Reproducir todo"), 40.0).clicked() {
                        self.motor.mandar(Pedido::Tocar(lista.to_vec(), 0));
                    }
                    if kit::boton_simbolo(ui, "\u{E8B1}", tr("Reproducir al azar"), false).clicked() {
                        self.g.aleatorio = true;
                        self.cambios = true;
                        self.motor.mandar(Pedido::Aleatorio(true));
                        let i = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) as usize % lista.len();
                        self.motor.mandar(Pedido::Tocar(lista.to_vec(), i));
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    fn albumes(&mut self, ui: &mut egui::Ui) {
        let q = biblioteca::plano(&self.buscar);
        let ver: Vec<usize> = (0..self.bib.albumes.len()).filter(|i| q.is_empty() || biblioteca::plano(&format!("{} {}", self.bib.albumes[*i].nombre, self.bib.albumes[*i].artista)).contains(&q)).collect();
        let an = ui.available_width() - 12.0;
        let n = ((an / 172.0) as usize).max(2);
        let lado = an / n as f32 - 12.0;
        let mut ir = None;
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, lado + 46.0, ver.len().div_ceil(n), |ui, filas| {
            for f in filas {
                ui.horizontal(|ui| {
                    for &i in ver.iter().skip(f * n).take(n) {
                        let a = self.bib.albumes[i].clone();
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(lado, lado + 46.0), Sense::click());
                        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
                        let rp = Rect::from_min_size(r.min, Vec2::splat(lado)).expand(2.0 * t - 2.0);
                        let clave = a.canciones.first().map(|c| self.bib.canciones[*c].clave_portada().to_string()).unwrap_or_default();
                        self.pintar_portada(ui, &clave, rp, kit::rt().nw, "musica");
                        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                        p.text(egui::pos2(r.left(), r.top() + lado + 12.0), Align2::LEFT_CENTER, &a.nombre, FontId::proportional(13.5), kit::texto());
                        p.text(egui::pos2(r.left(), r.top() + lado + 31.0), Align2::LEFT_CENTER, &a.artista, FontId::proportional(12.0), kit::tenue());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &a.nombre));
                        if resp.clicked() {
                            ir = Some(i);
                        }
                    }
                });
            }
        });
        if let Some(i) = ir {
            self.ir(Vista::Album(i));
        }
    }

    fn artistas(&mut self, ui: &mut egui::Ui) {
        let q = biblioteca::plano(&self.buscar);
        let ver: Vec<usize> = (0..self.bib.artistas.len()).filter(|i| q.is_empty() || biblioteca::plano(&self.bib.artistas[*i].0).contains(&q)).collect();
        let mut ir = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, FILA, ver.len(), |ui, r| {
            for &i in &ver[r] {
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), FILA), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, kit::rc(), kit::texto().gamma_multiply(0.045));
                }
                let (n, c) = self.bib.artistas[i].clone();
                let clave = c.first().map(|c| self.bib.canciones[*c].clave_portada().to_string()).unwrap_or_default();
                self.pintar_portada(ui, &clave, Rect::from_center_size(egui::pos2(r.left() + 30.0, r.center().y), Vec2::splat(42.0)), 21, "microfono");
                ui.painter().text(egui::pos2(r.left() + 64.0, r.center().y), Align2::LEFT_CENTER, &n, FontId::proportional(14.5), kit::texto());
                ui.painter().text(egui::pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, if c.len() == 1 { tr("1 canción").to_string() } else { fmt("{} canciones", &[&c.len()]) }, FontId::proportional(12.5), kit::tenue());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &n));
                if resp.clicked() {
                    ir = Some(i);
                }
            }
        });
        if let Some(i) = ir {
            self.ir(Vista::Artista(i));
        }
    }

    fn en_internet(&mut self, ui: &mut egui::Ui, radio: bool, e: &Estado) {
        let (t, d) = if radio { (tr("Radios"), tr("Directorio comunitario Radio Browser")) } else { (tr("Música libre"), tr("Canciones que sus autores publican gratis en Audius")) };
        let (q, r) = self.en_linea.get(&radio).cloned().unwrap_or_default();
        let lista = r.as_ref().and_then(|r| r.as_ref().ok()).cloned().unwrap_or_default();
        self.encabezado(ui, t, d, &lista);
        ui.horizontal(|ui| {
            let x = kit::buscar(ui, &mut self.buscar, if radio { tr("Nombre de la radio") } else { tr("Canción o artista") }, ui.available_width() - 100.0);
            let enter = x.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if kit::secundario(ui, tr("Buscar"), true) || enter {
                let t = self.buscar.trim().to_string();
                self.consultar(radio, t);
            }
        });
        kit::chico(ui, if !q.is_empty() { fmt("Resultados para «{}»", &[&q]) } else if radio { tr("Las más votadas de tu país").into() } else { tr("Lo más escuchado de la semana").into() });
        ui.add_space(4.0);
        match r {
            None => {
                kit::vacio(ui, "nube", tr("Buscando…"), "");
                kit::avance(ui, None, kit::acento());
            }
            Some(Err(m)) => {
                kit::vacio(ui, "wifi_off", &m, "");
                ui.vertical_centered(|ui| {
                    if kit::secundario(ui, tr("Reintentar"), true) {
                        self.consultar(radio, q);
                    }
                });
            }
            Some(Ok(l)) if l.is_empty() => kit::vacio(ui, "nube", tr("No se encontró nada"), ""),
            Some(Ok(l)) => self.canciones(ui, &l, e, false),
        }
    }

    fn pedir_letra(&mut self, c: &Cancion, e: &Estado, buscar: bool) {
        if self.letra.as_ref().is_some_and(|l| l.0 == c.ruta) && !buscar {
            return;
        }
        if let Some(l) = internet::letra_local(c) {
            self.letra = Some((c.ruta.clone(), Some(Ok(l))));
        } else if (buscar || self.g.letras) && c.origen != Origen::Radio {
            let mut c = c.clone();
            if c.dura <= 1.0 {
                // El archivo no dice cuanto dura: lo sabe el reproductor al rato de abrirlo.
                c.dura = e.dura;
                if e.dura <= 1.0 && e.suena && e.pos < 3.0 && !buscar {
                    self.letra = None;
                    return;
                }
            }
            self.letra = Some((c.ruta.clone(), None));
            self.aparte(move || Noticia::Letra(c.ruta.clone(), internet::letra(&c)));
        } else {
            self.letra = Some((c.ruta.clone(), Some(Err(String::new()))));
        }
    }

    fn sonando(&mut self, ui: &mut egui::Ui, e: &Estado) {
        let Some(c) = e.actual().cloned() else {
            return kit::vacio(ui, "musica", tr("No suena nada"), tr("Elige una canción o arrastra archivos a esta ventana."));
        };
        self.pedir_letra(&c, e, false);
        // El fondo toma el color de la portada.
        let clave = c.clave_portada().to_string();
        let todo = ui.max_rect().expand2(Vec2::new(19.0, 0.0));
        if let Some(col) = self.color_portada(&clave) {
            // Se apaga hacia abajo hasta el color de la hoja, asi no se nota donde termina.
            let (a, b) = (kit::mezcla(kit::hoja(), col, 0.42), kit::hoja());
            let mut m = egui::Mesh::default();
            for (p, c) in [(todo.left_top(), a), (todo.right_top(), a), (todo.left_bottom(), b), (todo.right_bottom(), b)] {
                m.colored_vertex(p, c);
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 2, 3);
            ui.painter().add(egui::Shape::mesh(m));
        }
        let an = ui.available_width();
        let alto = ui.available_height();
        let letra = self.letra.clone().and_then(|l| l.1);
        let doble = an > 640.0;
        let col = if doble { an * 0.44 } else { an };
        let lado = (col - 20.0).min(alto - 110.0).clamp(80.0, 420.0);
        let izq = Rect::from_min_size(ui.cursor().min, Vec2::new(col, alto));
        let y0 = izq.center().y - (lado + 80.0) / 2.0;
        let rp = Rect::from_min_size(egui::pos2(izq.center().x - lado / 2.0, y0.max(izq.top())), Vec2::splat(lado));
        self.pintar_portada(ui, &clave, rp, kit::rt().nw + 4, if c.origen == Origen::Radio { "ondas" } else { "musica" });
        let mut abajo = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(izq.left() + 8.0, rp.bottom() + 14.0), egui::pos2(izq.right() - 8.0, izq.bottom()))).layout(Layout::top_down(Align::Center)));
        abajo.spacing_mut().item_spacing.y = 4.0;
        kit::truncado(&mut abajo, RichText::new(&c.titulo).size(21.0).strong().color(kit::texto()));
        let quien = if c.album.is_empty() || c.origen == Origen::Radio { c.artista.clone() } else { format!("{} · {}", c.artista, c.album) };
        kit::truncado(&mut abajo, RichText::new(quien).color(kit::tenue()));
        if !doble {
            return;
        }
        let der = Rect::from_min_max(egui::pos2(izq.right() + 24.0, izq.top()), egui::pos2(izq.left() + an, izq.bottom()));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(der));
        let ui = &mut ui;
        match letra {
            None => kit::vacio(ui, "nota", tr("Buscando la letra…"), ""),
            Some(Err(m)) => {
                let puede = c.origen != Origen::Radio;
                kit::vacio(ui, "nota", if m.is_empty() { tr("Sin letra") } else { &m }, if puede { tr("Se busca en LRCLIB por título, artista y duración.") } else { "" });
                if puede {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        if kit::secundario(ui, tr("Buscar la letra"), true) {
                            self.pedir_letra(&c, e, true);
                        }
                    });
                }
            }
            Some(Ok(l)) => {
                let con_tiempo = l.iter().any(|x| x.0 >= 0.0);
                let va = if con_tiempo { l.partition_point(|x| x.0 <= e.pos + 0.2).checked_sub(1) } else { None };
                let seguir = self.letra.as_ref().map(|x| egui::Id::new(("letra", &x.0)));
                let antes: Option<Option<usize>> = seguir.and_then(|i| ui.data(|d| d.get_temp(i)));
                egui::ScrollArea::vertical().id_salt(&c.ruta).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(alto * 0.35);
                    ui.spacing_mut().item_spacing.y = 12.0;
                    for (i, (t, s)) in l.iter().enumerate() {
                        let sel = va == Some(i);
                        let f = ui.ctx().animate_bool_with_time(egui::Id::new(("linea", i)), sel || !con_tiempo, 0.25);
                        let col = kit::mezcla(kit::mezcla(kit::hoja(), kit::texto(), 0.42), kit::texto(), f);
                        let r = ui.add(egui::Label::new(RichText::new(if s.is_empty() { "♪" } else { s }).size(if con_tiempo { 20.0 } else { 16.0 }).strong().color(col)).wrap().selectable(false).sense(Sense::click()));
                        if con_tiempo && r.clicked() {
                            self.motor.mandar(Pedido::Buscar(*t));
                        }
                        if sel && antes != Some(va) {
                            r.scroll_to_me(Some(Align::Center));
                        }
                    }
                    ui.add_space(alto * 0.5);
                });
                if let Some(i) = seguir {
                    ui.data_mut(|d| d.insert_temp(i, va));
                }
            }
        }
    }

    fn opciones(&mut self, ui: &mut egui::Ui) {
        kit::titulo(ui, tr("Opciones"), "");
        ui.add_space(4.0);
        let mut escanear = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            kit::caja(ui, |ui| {
                kit::rotulo(ui, tr("Carpetas con música"));
                let mut quitar = None;
                for (i, c) in self.g.carpetas.iter().enumerate() {
                    kit::opcion(ui, &c.display().to_string(), "", |ui| {
                        if kit::boton_icono(ui, "basura", tr("Quitar de la lista (no borra nada)"), false).clicked() {
                            quitar = Some(i);
                        }
                    });
                }
                if let Some(i) = quitar {
                    self.g.carpetas.remove(i);
                    escanear = true;
                }
                ui.horizontal(|ui| {
                    if kit::secundario(ui, tr("Agregar carpeta…"), true) {
                        if let Some(c) = crate::ajustes::elegir_carpeta().map(PathBuf::from).filter(|c| !self.g.carpetas.contains(c)) {
                            self.g.carpetas.push(c);
                            escanear = true;
                        }
                    }
                    if kit::secundario(ui, tr("Buscar de nuevo"), self.avance.is_none()) {
                        escanear = true;
                    }
                });
            });
            kit::caja(ui, |ui| {
                kit::opcion(ui, tr("Mezclar canciones"), tr("El final de una se funde con el comienzo de la siguiente."), |ui| {
                    if kit::segmentos_de(ui, &mut self.g.mezcla, &[(0, "No"), (3, "3 s"), (6, "6 s"), (10, "10 s")], 280.0) {
                        self.motor.mandar(Pedido::Mezcla(self.g.mezcla as f32));
                        self.cambios = true;
                    }
                });
                kit::opcion(ui, tr("Buscar letras siempre"), tr("Envía el título, el artista y la duración a LRCLIB. Si el archivo no dice quién canta y viene de YouTube, se lo pregunta a YouTube."), |ui| {
                    self.cambios |= kit::interruptor(ui, &mut self.g.letras);
                });
            });
            self.opciones_sonido(ui);
            kit::caja(ui, |ui| {
                kit::opcion(ui, tr("Listas de otros programas"), tr("Abre una lista .m3u o .m3u8. También puedes arrastrarla a esta ventana."), |ui| {
                    if kit::secundario(ui, tr("Importar lista…"), true) {
                        if let Some(p) = crate::ajustes::elegir_un_archivo("Listas de música", "*.m3u;*.m3u8") {
                            self.importar_m3u(std::path::Path::new(&p));
                        }
                    }
                });
            });
            kit::chico(ui, tr("Vantel Música reproduce tus archivos, radios y canciones publicadas gratis por sus autores. No se conecta a Spotify ni a YouTube."));
        });
        if escanear {
            self.cambios = true;
            self.letra = None;
            self.escanear();
        }
    }

    /// Los controles de abajo.
    fn pie(&mut self, ui: &mut egui::Ui, e: &Estado) {
        let r = ui.max_rect();
        let c = e.actual().cloned();
        let cen_an = (r.width() * 0.42).clamp(260.0, 560.0);
        let cen = Rect::from_center_size(r.center(), Vec2::new(cen_an, r.height()));
        // Que suena.
        let rp = Rect::from_center_size(egui::pos2(r.left() + 30.0, r.center().y), Vec2::splat(56.0));
        if let Some(c) = &c {
            let clave = c.clave_portada().to_string();
            self.pintar_portada(ui, &clave, rp, kit::rc().nw, if c.origen == Origen::Radio { "ondas" } else { "musica" });
            let zona = Rect::from_min_max(egui::pos2(rp.right() + 12.0, r.top()), egui::pos2(cen.left() - 44.0, r.bottom()));
            let p = ui.painter().with_clip_rect(zona);
            let (t2, col) = match &e.error {
                Some(m) => (m.as_str(), kit::peligro()),
                None => (c.artista.as_str(), kit::tenue()),
            };
            p.text(egui::pos2(zona.left(), r.center().y - 10.0), Align2::LEFT_CENTER, &c.titulo, FontId::proportional(14.0), kit::texto());
            p.text(egui::pos2(zona.left(), r.center().y + 11.0), Align2::LEFT_CENTER, t2, FontId::proportional(12.0), col);
            let abre = ui.interact(Rect::from_min_max(rp.min, egui::pos2(zona.right().max(rp.right()), rp.bottom())), egui::Id::new("abre_sonando"), Sense::click()).on_hover_text(tr("Ver la letra"));
            if abre.clicked() {
                self.ir(Vista::Sonando);
            }
            let mut f = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(egui::pos2(cen.left() - 22.0, r.center().y), Vec2::splat(32.0))));
            let fav = self.es_favorita(c);
            if kit::boton_icono(&mut f, "corazon", if fav { tr("Quitar de favoritas") } else { tr("Agregar a favoritas") }, fav).clicked() {
                self.hacer(Accion::Favorita(vec![c.clone()]), &[]);
            }
        }
        // Botones, centrados a mano para que el de reproducir quede justo al medio.
        let hay = c.is_some();
        let y = cen.top() + 26.0;
        let mut en = |dx: f32, lado: f32, f: &mut dyn FnMut(&mut egui::Ui)| {
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(egui::pos2(cen.center().x + dx, y), Vec2::splat(lado))).id_salt(dx as i32));
            f(&mut u);
        };
        en(0.0, 42.0, &mut |ui| {
            ui.add_enabled_ui(hay, |ui| {
                if kit::boton_redondo(ui, if e.suena { "pausa" } else { "play" }, if e.suena { tr("Pausar") } else { tr("Reproducir") }, 42.0).clicked() {
                    self.motor.mandar(Pedido::Alternar);
                }
            });
        });
        en(-50.0, 32.0, &mut |ui| {
            if kit::boton_icono(ui, "anterior", tr("Anterior"), false).clicked() {
                self.motor.mandar(Pedido::Anterior);
            }
        });
        en(50.0, 32.0, &mut |ui| {
            if kit::boton_icono(ui, "siguiente", tr("Siguiente"), false).clicked() {
                self.motor.mandar(Pedido::Siguiente);
            }
        });
        en(-94.0, 32.0, &mut |ui| {
            if kit::boton_simbolo(ui, "\u{E8B1}", tr("Al azar"), self.g.aleatorio).clicked() {
                self.g.aleatorio = !self.g.aleatorio;
                self.motor.mandar(Pedido::Aleatorio(self.g.aleatorio));
                self.cambios = true;
            }
        });
        en(94.0, 32.0, &mut |ui| {
            let (s, t) = match self.g.repetir {
                Repetir::No => ("\u{E8EE}", tr("Repetir: no")),
                Repetir::Todo => ("\u{E8EE}", tr("Repetir: todo")),
                Repetir::Una => ("\u{E8ED}", tr("Repetir: esta canción")),
            };
            if kit::boton_simbolo(ui, s, t, self.g.repetir != Repetir::No).clicked() {
                self.g.repetir = match self.g.repetir {
                    Repetir::No => Repetir::Todo,
                    Repetir::Todo => Repetir::Una,
                    Repetir::Una => Repetir::No,
                };
                self.motor.mandar(Pedido::Repetir(self.g.repetir));
                self.cambios = true;
            }
        });
        // Linea de tiempo.
        let yl = cen.top() + 64.0;
        let radio = c.as_ref().is_some_and(|c| c.origen == Origen::Radio);
        if radio {
            ui.painter().text(egui::pos2(cen.center().x, yl), Align2::CENTER_CENTER, if e.suena { tr("En vivo") } else { "" }, FontId::proportional(12.0), kit::tenue());
        } else {
            let p = ui.painter();
            p.text(egui::pos2(cen.left() + 38.0, yl), Align2::RIGHT_CENTER, kit::duracion(e.pos), FontId::proportional(11.5), kit::tenue());
            p.text(egui::pos2(cen.right() - 38.0, yl), Align2::LEFT_CENTER, kit::duracion(e.dura), FontId::proportional(11.5), kit::tenue());
            let z = Rect::from_min_max(egui::pos2(cen.left() + 48.0, yl - 10.0), egui::pos2(cen.right() - 48.0, yl + 10.0));
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(z).id_salt("tiempo"));
            let f = if e.dura > 0.0 { (e.pos / e.dura) as f32 } else { 0.0 };
            if let Some((v, true)) = kit::linea(&mut u, f, z.width(), |v| if e.dura > 0.0 { kit::duracion(e.dura * v as f64) } else { String::new() }) {
                self.motor.mandar(Pedido::Buscar(e.dura * v as f64));
            }
        }
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), Vec2::splat(32.0))).id_salt("mini"));
        if kit::boton_simbolo(&mut u, "\u{EE49}", tr("Reproductor chico"), false).clicked() {
            let ctx = ui.ctx().clone();
            self.alternar_mini(&ctx);
        }
        // Lo que falta para que se apague sola.
        if let motor::Dormir::En(t) = e.duerme {
            let m = t.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60);
            ui.painter().text(egui::pos2(r.right() - 36.0, r.bottom() - 12.0), Align2::RIGHT_CENTER, fmt("Se apaga en {} min", &[&m]), FontId::proportional(11.0), kit::tenue());
        } else if e.duerme == motor::Dormir::AlTerminar {
            ui.painter().text(egui::pos2(r.right() - 36.0, r.bottom() - 12.0), Align2::RIGHT_CENTER, tr("Se apaga al terminar esta"), FontId::proportional(11.0), kit::tenue());
        }
        // Volumen.
        let r = Rect::from_min_max(r.min, egui::pos2(r.right() - 34.0, r.bottom()));
        let z = Rect::from_min_max(egui::pos2((r.right() - 170.0).max(cen.right() + 8.0), r.center().y - 16.0), egui::pos2(r.right(), r.center().y + 16.0));
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(z).id_salt("volumen").layout(Layout::right_to_left(Align::Center)));
        u.spacing_mut().item_spacing.x = 8.0;
        let an = (z.width() - 40.0).max(30.0);
        let mut nuevo = kit::linea(&mut u, self.g.volumen, an, |v| format!("{:.0} %", v * 100.0)).map(|v| v.0);
        if kit::boton_icono(&mut u, if self.g.volumen <= 0.0 { "volumen_mute" } else { "volumen" }, tr("Volumen"), false).clicked() {
            nuevo = Some(if self.g.volumen > 0.0 { 0.0 } else { 0.6 });
        }
        let rueda = if ui.rect_contains_pointer(z) { ui.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
        if rueda != 0.0 {
            nuevo = Some((self.g.volumen + rueda * 0.002).clamp(0.0, 1.0));
        }
        if let Some(v) = nuevo {
            self.g.volumen = v;
            self.motor.mandar(Pedido::Volumen(v));
            self.cambios = true;
        }
    }

    fn centro(&mut self, ui: &mut egui::Ui, e: &Estado) {
        let cuenta = |n: usize| if n == 1 { tr("1 canción").to_string() } else { fmt("{} canciones", &[&n]) };
        match self.vista.clone() {
            Vista::Sonando => self.sonando(ui, e),
            Vista::Opciones => self.opciones(ui),
            Vista::Radio => self.en_internet(ui, true, e),
            Vista::Internet => self.en_internet(ui, false, e),
            Vista::Podcasts => self.podcasts(ui),
            Vista::Podcast => self.podcast(ui, e),
            Vista::Cola => {
                let l = e.cola.clone();
                ui.horizontal(|ui| {
                    kit::titulo(ui, tr("Cola"), "");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if l.len() > 1 && kit::secundario(ui, tr("Vaciar"), true) {
                            self.motor.mandar(Pedido::Vaciar);
                        }
                    });
                });
                if l.is_empty() {
                    return kit::vacio(ui, "menu", tr("La cola está vacía"), tr("Lo que pongas a sonar aparece aquí."));
                }
                // En la cola, elegir una no la arma de nuevo: salta a ella.
                let antes = std::mem::replace(&mut self.vista, Vista::Cola);
                let m = self.motor.clone();
                self.canciones_de_cola(ui, &l, e, &m);
                self.vista = antes;
            }
            Vista::Canciones | Vista::Albumes | Vista::Artistas => {
                let t = match self.vista {
                    Vista::Albumes => tr("Álbumes"),
                    Vista::Artistas => tr("Artistas"),
                    _ => tr("Canciones"),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::tema::titulo(t)).size(crate::diseno::tipo::TITULO + 1.0).strong().color(kit::texto()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Con la ventana angosta cede el buscador: antes tapaban el titulo.
                        let orden = if self.vista == Vista::Canciones { 150.0 } else { 0.0 };
                        kit::buscar(ui, &mut self.buscar, tr("Buscar…"), (ui.available_width() - orden - 16.0).clamp(90.0, 230.0));
                        if self.vista == Vista::Canciones {
                            let op = [(Orden::Titulo, tr("Título")), (Orden::Artista, tr("Artista")), (Orden::Album, tr("Álbum")), (Orden::Nuevas, tr("Más nuevas")), (Orden::Mio, tr("A mi gusto"))];
                            let antes = self.g.orden;
                            let t = op.iter().find(|o| o.0 == antes).map(|o| o.1).unwrap_or("");
                            egui::ComboBox::from_id_salt("orden").selected_text(t).width(120.0).show_ui(ui, |ui| {
                                for (o, t) in op {
                                    ui.selectable_value(&mut self.g.orden, o, t);
                                }
                            }).response.on_hover_text(tr("Orden. También puedes arrastrar las canciones para dejarlas a tu gusto."));
                            if self.g.orden != antes {
                                let v = std::mem::take(&mut self.bib.canciones);
                                // La primera vez, «A mi gusto» parte de como se veian.
                                if self.g.orden == Orden::Mio && self.g.mio.is_empty() {
                                    self.g.mio = v.iter().map(|c| c.ruta.clone()).collect();
                                }
                                self.ordenar(v);
                            }
                        }
                    });
                });
                if let Some((h, n)) = self.avance {
                    kit::avance(ui, (n > 0).then(|| h as f32 / n as f32), kit::acento());
                }
                ui.add_space(4.0);
                if self.bib.canciones.is_empty() {
                    if self.avance.is_some() {
                        return kit::vacio(ui, "musica", tr("Buscando tu música…"), "");
                    }
                    kit::vacio(ui, "musica", tr("No hay música en tus carpetas"), tr("Agrega otra carpeta, arrastra archivos a esta ventana o prueba las radios."));
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        if kit::secundario(ui, tr("Elegir carpetas"), true) {
                            self.ir(Vista::Opciones);
                        }
                    });
                    return;
                }
                match self.vista {
                    Vista::Albumes => self.albumes(ui),
                    Vista::Artistas => self.artistas(ui),
                    _ => {
                        if self.halladas.as_ref().map(|h| h.0.as_str()) != Some(self.buscar.as_str()) {
                            self.halladas = Some((self.buscar.clone(), self.bib.buscar(&self.buscar)));
                        }
                        let l: Vec<Cancion> = if self.buscar.is_empty() { std::mem::take(&mut self.bib.canciones) } else { self.halladas.as_ref().map(|h| h.1.iter().map(|i| self.bib.canciones[*i].clone()).collect()).unwrap_or_default() };
                        if l.is_empty() {
                            kit::vacio(ui, "musica", tr("No se encontró nada"), "");
                        } else {
                            self.canciones(ui, &l, e, false);
                        }
                        // Se presto la lista entera para no copiarla en cada cuadro.
                        if self.buscar.is_empty() {
                            self.bib.canciones = l;
                            self.mudar();
                        }
                    }
                }
            }
            Vista::Album(i) => {
                let Some(a) = self.bib.albumes.get(i).cloned() else { return };
                let l: Vec<Cancion> = a.canciones.iter().map(|i| self.bib.canciones[*i].clone()).collect();
                let dura: f64 = l.iter().map(|c| c.dura).sum();
                self.encabezado(ui, &a.nombre, &format!("{} · {} · {}", a.artista, cuenta(l.len()), kit::duracion(dura)), &l);
                self.canciones(ui, &l, e, true);
            }
            Vista::Artista(i) => {
                let Some((n, c)) = self.bib.artistas.get(i).cloned() else { return };
                let l: Vec<Cancion> = c.iter().map(|i| self.bib.canciones[*i].clone()).collect();
                self.encabezado(ui, &n, &cuenta(l.len()), &l);
                self.canciones(ui, &l, e, false);
            }
            Vista::Favoritas => {
                let l = self.g.favoritas.clone();
                self.encabezado(ui, tr("Favoritas"), &cuenta(l.len()), &l);
                if l.is_empty() {
                    return kit::vacio(ui, "corazon", tr("Aún no tienes favoritas"), tr("Toca el corazón de una canción o de una radio."));
                }
                self.canciones(ui, &l, e, false);
            }
            Vista::Lista(i) => self.lista(ui, i, e, cuenta(self.g.listas.get(i).map(|l| l.canciones.len()).unwrap_or(0))),
        }
    }

    fn canciones_de_cola(&mut self, ui: &mut egui::Ui, l: &[Cancion], e: &Estado, m: &Motor) {
        // `canciones` pide tocar la lista entera; aqui se cambia ese pedido por un salto.
        let (falso, rx) = Motor::espia();
        let real = std::mem::replace(&mut self.motor, falso);
        self.canciones(ui, l, e, false);
        self.motor = real;
        for p in rx.try_iter() {
            m.mandar(match p {
                Pedido::Tocar(_, i) => Pedido::Ir(i),
                p => p,
            });
        }
    }

    fn lista(&mut self, ui: &mut egui::Ui, i: usize, e: &Estado, cuenta: String) {
        let Some(l) = self.g.listas.get(i).cloned() else { return };
        match self.renombrando.clone().filter(|r| r.0 == i) {
            Some((_, mut t)) => {
                ui.horizontal(|ui| {
                    let r = kit::buscar(ui, &mut t, tr("Nombre de la lista"), 260.0);
                    r.request_focus();
                    let listo = kit::primario(ui, tr("Guardar"), !t.trim().is_empty()) || ui.input(|i| i.key_pressed(egui::Key::Enter));
                    self.renombrando = Some((i, t.clone()));
                    if listo && !t.trim().is_empty() {
                        self.g.listas[i].nombre = t.trim().into();
                        self.renombrando = None;
                        self.cambios = true;
                    }
                    if kit::secundario(ui, tr("Cancelar"), true) || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.renombrando = None;
                    }
                });
            }
            None => {
                self.encabezado(ui, &l.nombre, &cuenta, &l.canciones);
                ui.horizontal(|ui| {
                    if kit::secundario(ui, tr("Cambiar nombre"), true) {
                        self.renombrando = Some((i, l.nombre.clone()));
                    }
                    if kit::secundario(ui, tr("Exportar…"), !l.canciones.is_empty()) {
                        self.exportar_m3u(i);
                    }
                    if kit::secundario(ui, tr("Eliminar la lista"), true) {
                        self.g.listas.remove(i);
                        self.cambios = true;
                        self.atras.retain(|v| !matches!(v, Vista::Lista(_)));
                        self.vista = Vista::Canciones;
                    }
                });
            }
        }
        if l.canciones.is_empty() {
            return kit::vacio(ui, "nota", tr("Esta lista está vacía"), tr("Clic derecho en una canción > Agregar a una lista."));
        }
        self.canciones(ui, &l.canciones, e, false);
    }

    fn pintar(&mut self, ui: &mut egui::Ui, e: &Estado) {
        if self.mini.is_some() {
            return self.pintar_mini(ui, e);
        }
        // Se durmio sola: el ajuste vuelve a «No».
        if e.duerme == motor::Dormir::No && self.dormir != 0 && e.vez > 0 && !e.suena {
            self.dormir = 0;
        }
        self.dibujar_editor(&ui.ctx().clone());
        self.cuadro += 1;
        kit::lienzo(ui);
        // El reproductor es una tarjeta que cruza toda la ventana: lo mas a mano de la app.
        let marco = kit::marco().inner_margin(egui::Margin::symmetric(14, 0)).outer_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 });
        egui::Panel::bottom("pie").exact_size(PIE + 8.0).resizable(false).show_separator_line(false).frame(marco).show(ui, |ui| self.pie(ui, e));
        kit::panel_lateral(ui, "--musica", |ui| self.lateral(ui));
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| self.centro(ui, e));
        if let Some((t, _)) = self.nota.clone().filter(|n| n.1.elapsed() < Duration::from_secs(5)) {
            egui::Area::new(egui::Id::new("nota")).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -PIE - 24.0)).show(ui.ctx(), |ui| kit::dialogo().show(ui, |ui| ui.label(t)));
        }
    }

    fn teclas(&mut self, ctx: &egui::Context, e: &Estado) {
        if ctx.egui_wants_keyboard_input() || self.editor.is_some() {
            return;
        }
        let k = |x| ctx.input(|i| i.key_pressed(x));
        use egui::Key::*;
        if k(Space) {
            self.motor.mandar(Pedido::Alternar);
        }
        let ctrl = ctx.input(|i| i.modifiers.ctrl);
        for (t, d) in [(ArrowLeft, -5.0), (ArrowRight, 5.0)] {
            if k(t) {
                self.motor.mandar(match (ctrl, d < 0.0) {
                    (true, true) => Pedido::Anterior,
                    (true, false) => Pedido::Siguiente,
                    _ => Pedido::Buscar(e.pos + d),
                });
            }
        }
        if (k(Backspace) || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1))) && !self.atras.is_empty() {
            self.vista = self.atras.pop().unwrap_or(Vista::Canciones);
            self.buscar.clear();
        }
    }

    fn guardar(&mut self, e: &Estado) {
        self.g.cola = e.cola.iter().take(3000).cloned().collect();
        self.g.idx = e.idx.unwrap_or(0);
        self.g.pos = e.pos;
        if let Ok(b) = serde_json::to_vec(&self.g) {
            let _ = std::fs::create_dir_all(crate::config::carpeta());
            let _ = crate::config::escribir_entero(&archivo(), &b);
        }
        self.cambios = false;
        self.guardado = std::time::Instant::now();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.sistema {
            if let Some(h) = kit::mi_ventana() {
                self.sistema = true;
                let m = self.motor.clone();
                if let Ok(s) = crate::medios::Sistema::nuevo(h, move |o| {
                    use crate::medios::Orden::*;
                    m.mandar(match o {
                        Seguir => Pedido::Seguir,
                        Pausar | Detener => Pedido::Pausar,
                        Siguiente => Pedido::Siguiente,
                        Anterior => Pedido::Anterior,
                    });
                }) {
                    self.motor.mandar(Pedido::Sistema(s));
                }
            }
        }
        self.leer_noticias();
        let e = self.motor.estado();
        if e.vez != self.vez {
            self.vez = e.vez;
            self.cambios = true;
            if let Some(c) = e.actual() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(if c.artista.is_empty() { format!("{} · {}", c.titulo, tr("Vantel Música")) } else { format!("{} · {} · {}", c.titulo, c.artista, tr("Vantel Música")) }));
                // La portada tambien va a los controles de Windows y al notch.
                let (clave, m) = (c.clave_portada().to_string(), self.motor.clone());
                if !clave.is_empty() {
                    std::thread::spawn(move || {
                        unsafe {
                            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
                        }
                        let p = if clave.starts_with("http") { internet::bajar_imagen(&clave) } else { crate::imagenes::mini_de_archivo(&clave, 300).and_then(|m| crate::imagenes::a_png(&m)) };
                        if let Some(p) = p {
                            m.mandar(Pedido::Portada(clave, p));
                        }
                    });
                }
            }
        }
        self.teclas(&ctx, &e);
        self.pintar(ui, &e);
        if self.cambios && self.guardado.elapsed() > Duration::from_secs(2) {
            self.guardar(&e);
        }
        if e.suena || self.cambios {
            // Con la letra a la vista se refresca mas seguido para ir a tiempo.
            ctx.request_repaint_after(Duration::from_millis(if self.vista == Vista::Sonando { 100 } else { 250 }));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let e = self.motor.estado();
        self.guardar(&e);
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let c = |n: u32, t: &str, a: &str, al: &str, d: f64| Cancion { ruta: format!("C:\\Música\\{al}\\{t}.flac"), titulo: t.into(), artista: a.into(), album: al.into(), de: a.into(), pista: n, dura: d, ..Default::default() };
    let l = vec![c(1, "Amanecer en la costa", "Las Olas", "Marea alta", 214.0), c(2, "Faro", "Las Olas", "Marea alta", 187.0), c(3, "Carta sin destino", "Las Olas", "Marea alta", 263.0), c(1, "Neón", "Ciudad Norte", "Autopista", 201.0), c(2, "Kilómetro cero", "Ciudad Norte", "Autopista", 305.0), c(1, "Invierno", "Elena Ríos", "Doce lunas", 178.0), c(2, "Doce lunas", "Elena Ríos", "Doce lunas", 242.0)];
    let mut app: Option<App> = None;
    for (n, v) in [("canciones", Vista::Canciones), ("albumes", Vista::Albumes), ("sonando", Vista::Sonando), ("opciones", Vista::Opciones), ("podcasts", Vista::Podcasts), ("mini", Vista::Canciones), ("editar", Vista::Canciones)] {
        crate::kit_foto::foto(&format!("musica-{n}-{tema}"), if n == "mini" { 380 } else { 1100 }, if n == "mini" { 104 } else { 640 }, tema, |ui| {
            // Cada foto usa su propio contexto de dibujo.
            if app.as_ref().is_none_or(|a| a.ctx != *ui.ctx()) {
                let mut a = App::nueva(ui.ctx(), Guardado { volumen: 0.6, listas: vec![Lista { nombre: "Para el viaje".into(), canciones: l[..3].to_vec() }], favoritas: vec![l[1].clone()], ..Default::default() }, l.clone());
                a.vista = v.clone();
                a.letra = Some((l[1].ruta.clone(), Some(Ok(vec![(0.0, "Gira la luz sobre el agua".into()), (40.0, "y nadie duerme en el muelle".into()), (70.0, "un barco vuelve despacio".into()), (95.0, "buscando dónde quedarse".into())]))));
                a.g.ecualizar = true;
                a.g.bandas = crate::ecualizador::AJUSTES[4].1;
                a.g.podcasts = vec![internet::Podcast { nombre: "Ciencia en voz alta".into(), autor: "Ana Soto".into(), feed: "https://ejemplo.cl/feed".into(), imagen: String::new() }];
                a.mini = (n == "mini").then_some(Vec2::ZERO);
                if n == "editar" {
                    a.elegidas = HashSet::from([1, 2, 3]);
                    a.elegidas_en = (Some(Vista::Canciones), l.len());
                    a.editor = Some(extras::Editor::nuevo(l[..3].to_vec()));
                }
                app = Some(a);
            }
            let e = Estado { cola: Arc::new(l.clone()), idx: Some(1), suena: n != "albumes", pos: 72.0, dura: 187.0, error: None, vez: 1, duerme: Default::default() };
            app.as_mut().unwrap().pintar(ui, &e);
        });
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Cada portada se pide al nivel que cubre su tamano en pantalla, nunca a uno mas chico.
    #[test]
    fn nivel_de_portada() {
        assert_eq!(nivel_para(42.0), 128);
        assert_eq!(nivel_para(42.0 * 2.0), 128);
        assert_eq!(nivel_para(56.0 * 2.5), 256);
        assert_eq!(nivel_para(256.0), 256);
        assert_eq!(nivel_para(420.0 * 1.25), 512);
        assert_eq!(nivel_para(420.0 * 2.0), 512);
    }

    /// Con la memoria llena se sueltan primero las que hace mas no se ven, y nunca las de los dos
    /// ultimos cuadros, aunque eso deje la cuenta sobre el tope.
    #[test]
    fn recorte_por_memoria() {
        let ctx = egui::Context::default();
        let mut m = HashMap::new();
        let mut gpu = 0;
        for (i, uso) in [(0, 1u64), (1, 5), (2, 9), (3, 10)] {
            let t = ctx.load_texture(format!("p{i}"), egui::ColorImage::filled([128, 128], Color32::RED), egui::TextureOptions::LINEAR);
            m.insert((format!("p{i}"), 128), Portada { t, color: Color32::RED, uso, bytes: 128 * 128 * 4 });
            gpu += 128 * 128 * 4;
        }
        let fuera = recortar(&mut m, &mut gpu, 2 * 128 * 128 * 4, 10);
        assert_eq!(fuera, vec![("p0".to_string(), 128), ("p1".to_string(), 128)]);
        assert_eq!(gpu, 2 * 128 * 128 * 4);
        // Tope en cero: solo se puede soltar lo que no esta a la vista.
        let fuera = recortar(&mut m, &mut gpu, 0, 10);
        assert!(fuera.is_empty(), "solto una portada a la vista: {fuera:?}");
        assert_eq!(m.len(), 2);
    }

    /// Arrastra con el mouse la primera cancion hasta debajo de la tercera.
    #[test]
    fn arrastrar_cambia_el_orden() {
        let ctx = egui::Context::default();
        crate::ajustes::estilo_con(&ctx, "notched");
        let c = |t: &str| Cancion { ruta: format!("C:\\x\\{t}.mp3"), titulo: t.into(), dura: 100.0, ..Default::default() };
        let mut a = App::nueva(&ctx, Guardado::default(), ["A", "B", "C", "D"].map(c).to_vec());
        let cuadro = |a: &mut App, k: f64, ev: Vec<egui::Event>| {
            let e = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900.0, 600.0))), time: Some(k * 0.1), events: ev, ..Default::default() };
            ctx.run_ui(e, |ui| a.pintar(ui, &Estado::default())).textures_delta.clear();
        };
        let boton = |p, pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let orden = |a: &App| a.bib.canciones.iter().map(|c| c.titulo.clone()).collect::<String>();
        let mut arrastrar = |a: &mut App, k0: f64, desde: egui::Pos2, hasta: egui::Pos2| {
            cuadro(a, k0, vec![]);
            cuadro(a, k0 + 1.0, vec![egui::Event::PointerMoved(desde)]);
            cuadro(a, k0 + 2.0, vec![boton(desde, true)]);
            cuadro(a, k0 + 3.0, vec![egui::Event::PointerMoved(desde + Vec2::new(0.0, 20.0))]);
            cuadro(a, k0 + 4.0, vec![egui::Event::PointerMoved(hasta)]);
            cuadro(a, k0 + 5.0, vec![boton(hasta, false)]);
            cuadro(a, k0 + 6.0, vec![]);
        };
        assert_eq!(orden(&a), "ABCD");
        // La primera fila empieza cerca de los 70 px; cada una mide 56.
        arrastrar(&mut a, 0.0, egui::pos2(500.0, 95.0), egui::pos2(500.0, 95.0 + 56.0 * 2.0 + 25.0));
        assert_eq!(orden(&a), "BCAD");
        assert!(a.g.orden == Orden::Mio && a.g.mio.len() == 4 && a.cambios);
        a.vista = Vista::Favoritas;
        a.g.favoritas = a.bib.canciones.clone();
        arrastrar(&mut a, 10.0, egui::pos2(500.0, 95.0 + 56.0 * 3.0), egui::pos2(500.0, 60.0));
        assert_eq!(a.g.favoritas[0].titulo, "D");
        // Buscando no se mueve nada.
        a.vista = Vista::Canciones;
        a.buscar = "c".into();
        arrastrar(&mut a, 20.0, egui::pos2(500.0, 95.0), egui::pos2(500.0, 300.0));
        assert_eq!(orden(&a), "BCAD");
    }
}

/// Portada propia para lo que no trae imagen: un color sacado del nombre (siempre el mismo para el
/// mismo album), dos luces suaves y el simbolo encima. Una biblioteca sin portadas se ve cuidada.
fn portada_generada(p: &egui::Painter, clave: &str, r: Rect, radio: u8, icono: &str) {
    let h = clave.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    // Dos tonos del tema elegidos por el nombre: siempre los mismos para un album, y en la gama de cada tema.
    let i = (h % 7) as usize;
    let (uno, dos) = (kit::tono(i), kit::tono(i + 1 + (h / 7 % 3) as usize));
    let claro = crate::tema::t().claro;
    let (base, luz, sombra) = (kit::mezcla(kit::tarjeta(), uno, if claro { 0.30 } else { 0.34 }), kit::mezcla(kit::tarjeta(), uno, if claro { 0.55 } else { 0.72 }), kit::mezcla(kit::tarjeta(), dos, if claro { 0.45 } else { 0.55 }));
    let rad = CornerRadius::same(radio);
    p.rect_filled(r, rad, base);
    // Luces lejos de las esquinas, para no salirse de la curva.
    let (w, hh) = (r.width(), r.height());
    let q = p.with_clip_rect(r.intersect(p.clip_rect()));
    // Cada luz son capas concentricas muy tenues: se ve difuminada, sin borde.
    for (cx, cy, rad, col) in [(0.32, 0.28, 0.42, luz), (0.74, 0.76, 0.38, sombra)] {
        for k in 0..10 {
            let f = 1.0 - k as f32 / 10.0;
            q.circle_filled(egui::pos2(r.left() + w * cx, r.top() + hh * cy), w * rad * f, col.gamma_multiply(0.10));
        }
    }
    p.rect_stroke(r, rad, egui::Stroke::new(1.0, Color32::from_white_alpha(if claro { 40 } else { 14 })), egui::StrokeKind::Inside);
    let tinta = kit::mezcla(uno, kit::texto(), 0.55);
    kit::pintar_icono(p, r.center(), icono, r.height() * 0.36, tinta);
}

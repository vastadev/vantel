//! Lo que suena: la cola, el orden y el paso de una cancion a la otra. Corre en su propio hilo, asi
//! la musica sigue igual con la ventana minimizada u ocupada.
//!
//! La cancion siguiente se prepara antes de que termine la actual: no hay silencio entre ambas, y si
//! se quiere, una se mezcla con la otra.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::biblioteca::{Cancion, Origen};
use crate::medios::{Aviso, Reproductor, Sistema};

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Repetir {
    #[default]
    No,
    Todo,
    Una,
}

pub enum Pedido {
    Tocar(Vec<Cancion>, usize),
    /// Deja la cola lista, sin sonar, en esa posicion.
    Cargar(Vec<Cancion>, usize, f64),
    Agregar(Vec<Cancion>),
    Despues(Vec<Cancion>),
    Ir(usize),
    Alternar,
    Seguir,
    Pausar,
    Siguiente,
    Anterior,
    Buscar(f64),
    Volumen(f32),
    Aleatorio(bool),
    Repetir(Repetir),
    Mezcla(f32),
    Quitar(usize),
    /// Cambia una cancion de lugar en la cola: de donde estaba a donde queda.
    Mover(usize, usize),
    Vaciar,
    /// Que todas suenen igual de fuerte.
    Parejo(bool),
    /// Se midio una cancion: (ruta, LUFS).
    Medida(String, f32),
    Dormir(Dormir),
    Sistema(Sistema),
    Portada(String, Vec<u8>),
    Motor(u64, Aviso),
}

/// Cuando dejar de sonar sola.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Dormir {
    #[default]
    No,
    En(Instant),
    AlTerminar,
}

/// Foto de lo que pasa, para dibujar.
#[derive(Clone, Default)]
pub struct Estado {
    pub cola: Arc<Vec<Cancion>>,
    pub idx: Option<usize>,
    pub suena: bool,
    pub pos: f64,
    pub dura: f64,
    pub error: Option<String>,
    /// Cambia cada vez que cambia la cancion.
    pub vez: u64,
    pub duerme: Dormir,
}

impl Estado {
    pub fn actual(&self) -> Option<&Cancion> {
        self.cola.get(self.idx?)
    }
}

#[derive(Clone)]
pub struct Motor {
    tx: Sender<Pedido>,
    e: Arc<Mutex<Estado>>,
}

impl Motor {
    pub fn nuevo(avisar: impl Fn() + Send + 'static) -> Motor {
        let (tx, rx) = std::sync::mpsc::channel();
        let e: Arc<Mutex<Estado>> = Default::default();
        let (tx2, e2) = (tx.clone(), e.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            Hilo { tx: tx2, e: e2, cola: Arc::default(), orden: Vec::new(), lugar: 0, hay: false, actual: None, proximo: None, saliente: None, vol: 0.8, aleatorio: false, repetir: Repetir::No, mezcla: 0.0, vez: 0, fallos: 0, error: None, sistema: None, portada: None, pendiente: None, fin_visto: None, parejo: false, medidas: leer_medidas(), midiendo: Default::default(), duerme: Dormir::No, azar: std::process::id() as u64 ^ 0x9E37_79B9_7F4A_7C15 }.correr(rx, avisar);
        });
        Motor { tx, e }
    }
    /// Un motor que no suena: solo junta lo que le piden.
    pub fn espia() -> (Motor, Receiver<Pedido>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Motor { tx, e: Default::default() }, rx)
    }
    pub fn mandar(&self, p: Pedido) {
        let _ = self.tx.send(p);
    }
    pub fn estado(&self) -> Estado {
        self.e.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

struct Hilo {
    tx: Sender<Pedido>,
    e: Arc<Mutex<Estado>>,
    cola: Arc<Vec<Cancion>>,
    /// En que orden suena la cola (al azar o seguido) y en que lugar de ese orden va.
    orden: Vec<usize>,
    lugar: usize,
    hay: bool,
    actual: Option<(u64, Reproductor)>,
    /// La siguiente, ya abierta: (lugar, numero, reproductor).
    proximo: Option<(usize, u64, Reproductor)>,
    /// La que se va mientras entra la otra, desde cuando y a que volumen estaba.
    saliente: Option<(Reproductor, Instant, f32)>,
    vol: f32,
    aleatorio: bool,
    repetir: Repetir,
    mezcla: f32,
    vez: u64,
    fallos: u32,
    error: Option<String>,
    sistema: Option<Sistema>,
    portada: Option<(String, Vec<u8>)>,
    /// Cancion que el motor ya vio terminada y desde cuando (para no quedarse ahi si se pierde el aviso).
    fin_visto: Option<(u64, Instant)>,
    /// Donde tiene que partir la cancion que se esta abriendo.
    pendiente: Option<(u64, f64)>,
    parejo: bool,
    /// LUFS de cada archivo ya medido.
    medidas: std::collections::HashMap<String, f32>,
    midiendo: std::collections::HashSet<String>,
    duerme: Dormir,
    azar: u64,
}

fn archivo_medidas() -> std::path::PathBuf {
    crate::config::carpeta().join("musica-volumen.json")
}

fn leer_medidas() -> std::collections::HashMap<String, f32> {
    std::fs::read(archivo_medidas()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Baraja `0..n` dejando `primero` adelante.
fn barajar(n: usize, primero: usize, semilla: &mut u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).filter(|i| *i != primero).collect();
    for i in (1..v.len()).rev() {
        *semilla ^= *semilla << 13;
        *semilla ^= *semilla >> 7;
        *semilla ^= *semilla << 17;
        v.swap(i, (*semilla % (i as u64 + 1)) as usize);
    }
    if primero < n {
        v.insert(0, primero);
    }
    v
}

impl Hilo {
    fn correr(mut self, rx: Receiver<Pedido>, avisar: impl Fn()) {
        loop {
            // Mientras se mezclan dos canciones se ajusta el volumen mas seguido.
            let espera = if self.saliente.is_some() { 30 } else if self.suena() { 120 } else { 1000 };
            let cambio = match rx.recv_timeout(Duration::from_millis(espera)) {
                Ok(p) => {
                    self.atender(p);
                    while let Ok(p) = rx.try_recv() {
                        self.atender(p);
                    }
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(_) => return,
            };
            self.paso();
            self.publicar();
            if cambio {
                avisar();
            }
        }
    }

    fn suena(&self) -> bool {
        self.actual.as_ref().is_some_and(|a| !a.1.pausado())
    }
    fn indice(&self) -> Option<usize> {
        self.hay.then(|| self.orden.get(self.lugar).copied()).flatten()
    }
    fn ordenar(&mut self, desde: usize) {
        if self.aleatorio {
            self.orden = barajar(self.cola.len(), desde, &mut self.azar);
            self.lugar = 0;
        } else {
            self.orden = (0..self.cola.len()).collect();
            self.lugar = desde;
        }
        self.proximo = None;
    }

    /// El volumen que le toca a la cancion de ese lugar.
    fn vol_de(&self, lugar: usize) -> f32 {
        let lufs = self.orden.get(lugar).and_then(|i| self.cola.get(*i)).and_then(|c| self.medidas.get(&c.ruta)).filter(|_| self.parejo);
        // El reproductor eleva el volumen al cuadrado: se le da la raiz.
        self.vol * lufs.map_or(1.0, |l| crate::ecualizador::factor(*l).sqrt())
    }

    /// Mide un archivo en otro hilo, si hace falta.
    fn medir(&mut self, c: &Cancion) {
        if !self.parejo || c.origen != Origen::Archivo || self.medidas.contains_key(&c.ruta) || !self.midiendo.insert(c.ruta.clone()) {
            return;
        }
        let (tx, r) = (self.tx.clone(), c.ruta.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            // Un archivo que no se puede medir queda como esta.
            let m = crate::convertir::medios::sonoridad(std::path::Path::new(&r)).unwrap_or(crate::ecualizador::META);
            let _ = tx.send(Pedido::Medida(r, m));
        });
    }

    fn abrir(&mut self, lugar: usize) -> Option<(u64, Reproductor)> {
        let c = self.cola.get(*self.orden.get(lugar)?)?.clone();
        self.medir(&c);
        self.vez += 1;
        let (tx, n) = (self.tx.clone(), self.vez);
        let r = Reproductor::nuevo(None, move |a| {
            let _ = tx.send(Pedido::Motor(n, a));
        })
        .ok()?;
        r.volumen(self.vol_de(lugar));
        r.preparar(&c.ruta).ok()?;
        Some((n, r))
    }

    /// Pasa a la cancion del lugar `l`, con mezcla si corresponde.
    fn pasar(&mut self, l: usize, mezclar: bool, sonar: bool) {
        let nuevo = match self.proximo.take() {
            Some((x, n, r)) if x == l => Some((n, r)),
            _ => self.abrir(l),
        };
        if let Some((_, viejo)) = self.actual.take() {
            if mezclar && self.mezcla > 0.0 {
                self.saliente = Some((viejo, Instant::now(), self.vol_de(self.lugar)));
            }
        }
        self.lugar = l;
        self.hay = true;
        self.error = None;
        match nuevo {
            Some((n, r)) => {
                if sonar {
                    r.seguir();
                }
                self.actual = Some((n, r));
            }
            None => self.fallar(crate::i18n::tr("No se pudo abrir.").into()),
        }
        self.anunciar();
    }

    fn fallar(&mut self, e: String) {
        self.error = Some(e);
        self.fallos += 1;
        // Se salta lo que no abre, pero no se recorre toda la cola en silencio.
        if self.fallos < 4 && self.indice().and_then(|i| self.cola.get(i)).is_some_and(|c| c.origen == Origen::Archivo) {
            if let Some(l) = self.que_sigue(true) {
                let e = self.error.take();
                self.pasar(l, false, true);
                self.error = self.error.take().or(e);
            }
        }
    }

    fn que_sigue(&self, a_mano: bool) -> Option<usize> {
        if self.duerme == Dormir::AlTerminar && !a_mano {
            return None;
        }
        if self.repetir == Repetir::Una && !a_mano {
            return Some(self.lugar);
        }
        if self.lugar + 1 < self.orden.len() {
            Some(self.lugar + 1)
        } else if self.repetir != Repetir::No && !self.orden.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    fn atender(&mut self, p: Pedido) {
        match p {
            Pedido::Tocar(c, i) => {
                self.cola = Arc::new(c);
                self.fallos = 0;
                self.ordenar(i);
                if !self.cola.is_empty() {
                    self.pasar(self.lugar, false, true);
                }
            }
            Pedido::Cargar(c, i, pos) => {
                if c.get(i).is_none() {
                    return;
                }
                self.cola = Arc::new(c);
                self.ordenar(i);
                self.pasar(self.lugar, false, false);
                self.pendiente = self.actual.as_ref().map(|a| (a.0, pos));
            }
            Pedido::Agregar(mut c) => {
                if !self.hay {
                    return self.atender(Pedido::Tocar(c, 0));
                }
                let n = self.cola.len();
                self.orden.extend(n..n + c.len());
                Arc::make_mut(&mut self.cola).append(&mut c);
                self.proximo = None;
            }
            Pedido::Despues(c) => {
                if !self.hay {
                    return self.atender(Pedido::Tocar(c, 0));
                }
                let (i, k) = (self.indice().unwrap_or(0) + 1, c.len());
                self.orden.iter_mut().filter(|x| **x >= i).for_each(|x| *x += k);
                let l = self.lugar + 1;
                self.orden.splice(l..l, i..i + k);
                Arc::make_mut(&mut self.cola).splice(i..i, c);
                self.proximo = None;
            }
            Pedido::Ir(i) => {
                if let Some(l) = self.orden.iter().position(|x| *x == i) {
                    self.fallos = 0;
                    self.pasar(l, false, true);
                }
            }
            Pedido::Alternar => {
                let p = if self.suena() { Pedido::Pausar } else { Pedido::Seguir };
                self.atender(p);
            }
            Pedido::Seguir => {
                self.fallos = 0;
                match &self.actual {
                    Some((_, r)) if self.error.is_none() => {
                        if r.dura() > 0.0 && r.pos() >= r.dura() - 0.1 {
                            r.ir(0.0);
                        }
                        r.seguir();
                    }
                    _ if self.hay => self.pasar(self.lugar, false, true),
                    _ => {}
                }
                self.avisar_estado();
            }
            Pedido::Pausar => {
                if let Some((_, r)) = &self.actual {
                    r.pausar();
                }
                self.saliente = None;
                self.avisar_estado();
            }
            Pedido::Siguiente => {
                self.fallos = 0;
                if let Some(l) = self.que_sigue(true) {
                    self.pasar(l, false, true);
                }
            }
            Pedido::Anterior => {
                self.fallos = 0;
                let pos = self.actual.as_ref().map(|a| a.1.pos()).unwrap_or(0.0);
                if pos > 4.0 || self.lugar == 0 {
                    if let Some((_, r)) = &self.actual {
                        r.ir(0.0);
                    }
                } else {
                    self.pasar(self.lugar - 1, false, true);
                }
            }
            Pedido::Buscar(s) => {
                if let Some((_, r)) = &self.actual {
                    r.ir(s);
                }
                self.saliente = None;
                self.avisar_estado();
            }
            Pedido::Volumen(v) => {
                self.vol = v;
                self.poner_volumen();
            }
            Pedido::Parejo(si) => {
                self.parejo = si;
                if let Some(c) = self.indice().and_then(|i| self.cola.get(i)).cloned() {
                    self.medir(&c);
                }
                self.poner_volumen();
            }
            Pedido::Medida(r, l) => {
                self.midiendo.remove(&r);
                self.medidas.insert(r, l);
                if let Ok(b) = serde_json::to_vec(&self.medidas) {
                    let _ = crate::config::escribir_entero(&archivo_medidas(), &b);
                }
                self.poner_volumen();
            }
            Pedido::Dormir(d) => {
                self.duerme = d;
                self.poner_volumen();
            }
            Pedido::Aleatorio(si) => {
                self.aleatorio = si;
                if let Some(i) = self.indice() {
                    self.ordenar(i);
                }
            }
            Pedido::Repetir(r) => {
                self.repetir = r;
                self.proximo = None;
            }
            Pedido::Mezcla(s) => self.mezcla = s.clamp(0.0, 12.0),
            Pedido::Quitar(i) => {
                if i >= self.cola.len() || self.indice() == Some(i) {
                    return;
                }
                Arc::make_mut(&mut self.cola).remove(i);
                let l = self.orden.iter().position(|x| *x == i).unwrap_or(0);
                self.orden.remove(l);
                self.orden.iter_mut().filter(|x| **x > i).for_each(|x| *x -= 1);
                if l < self.lugar {
                    self.lugar -= 1;
                }
                self.proximo = None;
            }
            Pedido::Mover(de, a) => {
                let n = self.cola.len();
                if de >= n || a >= n || de == a {
                    return;
                }
                super::biblioteca::mover(Arc::make_mut(&mut self.cola), de, a);
                let va = |x: usize| match x {
                    x if x == de => a,
                    x if de < a && x > de && x <= a => x - 1,
                    x if a < de && x >= a && x < de => x + 1,
                    x => x,
                };
                if self.aleatorio {
                    self.orden.iter_mut().for_each(|x| *x = va(*x));
                } else {
                    self.lugar = va(self.lugar);
                }
                self.proximo = None;
            }
            Pedido::Vaciar => {
                // Queda solo lo que esta sonando.
                let c = self.indice().and_then(|i| self.cola.get(i).cloned());
                self.cola = Arc::new(c.into_iter().collect());
                self.hay = !self.cola.is_empty();
                self.ordenar(0);
            }
            Pedido::Sistema(s) => {
                self.sistema = Some(s);
                self.anunciar();
            }
            Pedido::Portada(clave, b) => {
                self.portada = Some((clave, b));
                self.anunciar();
            }
            Pedido::Motor(n, a) => {
                if self.actual.as_ref().map(|x| x.0) != Some(n) {
                    // La que se estaba preparando no abrio: se suelta y se vera al llegar.
                    if a == Aviso::Error && self.proximo.as_ref().map(|x| x.1) == Some(n) {
                        self.proximo = None;
                    }
                    return;
                }
                match a {
                    Aviso::Termino => match self.que_sigue(false) {
                        Some(l) => self.pasar(l, false, true),
                        None => {
                            // Se durmio al terminar esta: la proxima vez sigue normal.
                            if self.duerme == Dormir::AlTerminar {
                                self.duerme = Dormir::No;
                            }
                            self.avisar_estado()
                        }
                    },
                    Aviso::Error => {
                        let e = self.actual.as_ref().and_then(|x| x.1.error()).unwrap_or_default();
                        self.fallar(e);
                    }
                    Aviso::Listo => {
                        self.fallos = 0;
                        if let (Some((x, pos)), Some((_, r))) = (self.pendiente.take(), &self.actual) {
                            if x == n && pos > 1.0 {
                                r.ir(pos);
                            }
                        }
                        self.avisar_estado();
                    }
                    Aviso::Cambio => self.avisar_estado(),
                }
            }
        }
    }

    fn poner_volumen(&self) {
        if let (Some((_, r)), None) = (&self.actual, &self.saliente) {
            r.volumen(self.vol_de(self.lugar));
        }
    }

    /// Prepara la siguiente y hace la mezcla.
    fn paso(&mut self) {
        // Apagado automatico: los ultimos 20 segundos baja de a poco.
        if let Dormir::En(t) = self.duerme {
            let falta = t.saturating_duration_since(Instant::now()).as_secs_f32();
            if falta <= 0.0 {
                self.duerme = Dormir::No;
                self.atender(Pedido::Pausar);
                self.poner_volumen();
            } else if falta < 20.0 {
                if let Some((_, r)) = &self.actual {
                    r.volumen(self.vol_de(self.lugar) * (falta / 20.0).sqrt());
                }
            }
        }
        // Red de seguridad: si la cancion ya termino y no llego el aviso de Windows (a veces se
        // pierde), se pasa igual a la siguiente. Se espera un poco por si el aviso viene en camino.
        match self.actual.as_ref().map(|a| (a.0, a.1.terminado())) {
            Some((n, true)) => match self.fin_visto {
                Some((m, t)) if m == n && t.elapsed() > Duration::from_millis(1500) => {
                    match self.que_sigue(false) {
                        Some(l) => {
                            self.fin_visto = None;
                            self.pasar(l, false, true);
                        }
                        // Fin de la cola: queda ahi, y no se vuelve a mirar.
                        None => {
                            self.fin_visto = Some((n, Instant::now() + Duration::from_secs(86_400)));
                            self.avisar_estado();
                        }
                    }
                    return;
                }
                Some((m, _)) if m == n => {}
                _ => self.fin_visto = Some((n, Instant::now())),
            },
            _ => self.fin_visto = None,
        }
        let Some((pos, dura)) = self.actual.as_ref().map(|a| (a.1.pos(), a.1.dura())) else { return };
        if self.suena() && dura > 1.0 {
            let falta = dura - pos;
            let sigue = self.que_sigue(false);
            if let Some(l) = sigue.filter(|_| falta < 12.0 + self.mezcla as f64 && self.proximo.is_none()) {
                if let Some((n, r)) = self.abrir(l) {
                    self.proximo = Some((l, n, r));
                }
            }
            // Con mezcla entra antes; las canciones muy cortas no se mezclan.
            if let Some(l) = sigue.filter(|_| self.mezcla > 0.0 && falta < self.mezcla as f64 && dura > self.mezcla as f64 * 4.0) {
                self.pasar(l, true, true);
            }
        }
        let meta = self.vol_de(self.lugar);
        if let Some((r, t, de)) = &self.saliente {
            let f = t.elapsed().as_secs_f32() / self.mezcla.max(0.1);
            if f >= 1.0 {
                self.saliente = None;
                if let Some((_, a)) = &self.actual {
                    a.volumen(meta);
                }
            } else {
                // Suma de potencias pareja: no se nota un bajon en la mitad.
                r.volumen(de * (1.0 - f).sqrt().sqrt());
                if let Some((_, a)) = &self.actual {
                    a.volumen(meta * f.sqrt().sqrt());
                }
            }
        }
    }

    fn publicar(&self) {
        let (pos, dura) = self.actual.as_ref().map(|a| (a.1.pos(), a.1.dura())).unwrap_or((0.0, 0.0));
        let idx = self.indice();
        let dura = if dura > 0.0 { dura } else { idx.and_then(|i| self.cola.get(i)).map(|c| c.dura).unwrap_or(0.0) };
        let e = Estado { cola: self.cola.clone(), idx, suena: self.suena(), pos, dura, error: self.error.clone(), vez: self.actual.as_ref().map(|a| a.0).unwrap_or(0), duerme: self.duerme };
        *self.e.lock().unwrap_or_else(|e| e.into_inner()) = e;
    }

    fn anunciar(&self) {
        if let (Some(s), Some(c)) = (&self.sistema, self.indice().and_then(|i| self.cola.get(i))) {
            let p = self.portada.as_ref().filter(|p| p.0 == c.clave_portada()).map(|p| p.1.as_slice());
            s.que_suena(false, &c.titulo, &c.artista, &c.album, p);
        }
        self.avisar_estado();
    }
    fn avisar_estado(&self) {
        if let (Some(s), Some((_, r))) = (&self.sistema, &self.actual) {
            s.estado(!r.pausado());
            s.tiempo(r.pos(), r.dura());
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn esperar(m: &Motor, que: &str, f: impl Fn(&Estado) -> bool) -> Estado {
        for _ in 0..200 {
            let e = m.estado();
            if f(&e) {
                return e;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let e = m.estado();
        panic!("{que}: idx {:?} pos {} de {} suena {} error {:?}", e.idx, e.pos, e.dura, e.suena, e.error);
    }

    #[test]
    fn pasa_de_una_a_otra() {
        let Some(r) = crate::medios::muestra("mp3") else { return eprintln!("saltada: no hay mp3") };
        let c = |t: &str, r: &str| Cancion { ruta: r.into(), titulo: t.into(), ..Default::default() };
        let m = Motor::nuevo(|| {});
        m.mandar(Pedido::Volumen(0.0));
        m.mandar(Pedido::Tocar(vec![c("a", &r), c("rota", "C:\\no-existe.mp3"), c("b", &r)], 0));
        let e = esperar(&m, "empieza", |e| e.suena && e.pos > 0.1 && e.dura > 0.5);
        assert_eq!(e.idx, Some(0));
        m.mandar(Pedido::Buscar(e.dura - 0.4));
        // Termina sola, se salta la que no existe y sigue con la ultima.
        esperar(&m, "sigue", |e| e.idx == Some(2) && e.suena);
        m.mandar(Pedido::Despues(vec![c("c", &r)]));
        esperar(&m, "se agrega", |e| e.cola.len() == 4 && e.cola[3].titulo == "c");
        m.mandar(Pedido::Siguiente);
        esperar(&m, "siguiente", |e| e.idx == Some(3));
        m.mandar(Pedido::Quitar(1));
        esperar(&m, "quitar", |e| e.idx == Some(2) && e.cola.len() == 3);
        // Mover las de alrededor no cambia la que suena.
        let antes = m.estado();
        let (i, t) = (antes.idx.unwrap(), antes.actual().unwrap().titulo.clone());
        m.mandar(Pedido::Mover(i, 0));
        esperar(&m, "se mueve la que suena", |e| e.idx == Some(0) && e.actual().is_some_and(|c| c.titulo == t));
        m.mandar(Pedido::Mover(0, i));
        esperar(&m, "vuelve", |e| e.idx == Some(i) && e.actual().is_some_and(|c| c.titulo == t));
        m.mandar(Pedido::Pausar);
        esperar(&m, "pausa", |e| !e.suena);
        // Con «repetir todo», despues de la ultima vuelve la primera.
        m.mandar(Pedido::Repetir(Repetir::Todo));
        m.mandar(Pedido::Siguiente);
        esperar(&m, "vuelta", |e| e.idx == Some(0) && e.suena);
    }

    #[test]
    fn baraja_completa() {
        let mut s = 42;
        let mut v = barajar(50, 7, &mut s);
        assert_eq!(v[0], 7);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
    }
}

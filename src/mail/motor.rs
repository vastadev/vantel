//! El trabajo de Mail: una cola de ordenes y unos pocos hilos que la atienden. La ventana nunca espera
//! a la red: cambia lo de este equipo, deja una orden y mira el estado. Cada cuenta tiene dos carriles,
//! las revisiones y lo que pide la persona: abrir o enviar un correo no espera a que termine una
//! descarga. En cada carril va una orden por vez, y una cuenta caida no frena a las demas.
//!
//! Son hilos y no Tokio porque aqui casi todo el tiempo se espera a SQLite o a un solo servidor por
//! cuenta: unos hilos dormidos no cuestan nada y cada conversacion IMAP se lee de corrido.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::almacen::{disco, Almacen, Marca};
use super::avisos::{self, Novedad};
use super::extras::Operacion;
use super::filtros::{self, Accion};
use super::imap::Imap;
use super::jmap::Jmap;
use super::modelo::*;
use super::recomendacion::{recomendar, Recomendacion};
use super::red::{Res, MAX_BLOQUE};
use super::retencion::*;
use super::{mime, oauth, smtp};
use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};

/// Seis hilos, pero las revisiones de fondo usan a lo mas cuatro: siempre hay quien atienda a la persona.
const HILOS: usize = 6;
const DE_FONDO: usize = 4;

thread_local!(
    /// Por que carril va este hilo: 0 las revisiones, 1 lo que pidio la persona. Cada uno con su conexion.
    static CARRIL: std::cell::Cell<u8> = const { std::cell::Cell::new(1) }
);

fn carril(o: &Orden) -> u8 {
    !matches!(o, Orden::Sincronizar { .. } | Orden::Mantenimiento | Orden::Reglas) as u8
}
/// Mensajes que se traen de cada carpeta la primera vez. Los demas se piden con «Cargar anteriores».
const PRIMERA: usize = 200;
/// De los recien llegados, a cuantos se les baja el texto sin que nadie los abra.
const DE_ANTEMANO: usize = 60;
const MAX_PARTE: u64 = 8 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Como {
    /// Solo dejarlo en este equipo.
    Guardar,
    Abrir,
    /// Guardarlo en las Descargas de Mail.
    Descargas,
    /// Copiarlo a donde dijo la persona: desde ahi es suyo y Mail no lo vuelve a tocar.
    Exportar(PathBuf),
    /// Llevar una copia a otra app de Vantel.
    Enviar(crate::enviar::Destino),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Orden {
    Sincronizar { completa: bool },
    /// Mandar al servidor los cambios que esperan.
    Cola,
    Texto(i64),
    Adjunto(i64, Como),
    /// Todos los adjuntos de un mensaje a una carpeta de la persona.
    Adjuntos(i64, PathBuf),
    /// Armar un borrador y ponerlo en la salida para esa hora.
    Programar(i64, i64),
    Enviar(i64),
    /// Comprobar si un envio en duda llego a salir.
    Comprobar(i64),
    SubirBorrador(i64),
    /// Quitar del servidor la copia de un borrador que ya no existe aqui.
    OlvidarBorrador(String),
    Anteriores(i64),
    /// Buscar en el servidor lo que no esta en este equipo.
    Buscar(String),
    CrearCarpeta(String),
    RenombrarCarpeta(i64, String),
    BorrarCarpeta(i64),
    /// Aplicar las reglas a lo que ya hay en la bandeja.
    Reglas,
    Medir,
    Previa { irrecuperables: bool },
    Limpiar { irrecuperables: bool },
    Vaciar(Categoria),
    Mantenimiento,
    /// Dejar al dia las tareas programadas de Windows.
    Tareas,
}

/// Lo que se liberaria.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Previa {
    pub bytes: u64,
    pub por_categoria: BTreeMap<Categoria, (usize, u64)>,
    pub protegidos: usize,
    pub irrecuperables: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Panel {
    pub usos: Vec<Uso>,
    pub libre: u64,
    pub en_disco: u64,
    pub recomendacion: Option<Recomendacion>,
}

#[derive(Default)]
pub struct Estado {
    /// Sube con cada cambio en la base: la ventana vuelve a leer.
    pub version: u64,
    pub sincronizando: HashSet<i64>,
    /// Por que carpeta va cada cuenta: (nombre, numero, de cuantas).
    pub avance: HashMap<i64, (String, usize, usize)>,
    /// Mensajes, adjuntos y carpetas que se estan pidiendo.
    pub pidiendo: HashSet<(char, i64)>,
    pub avisos: Vec<(String, bool)>,
    /// Textos que no caben en los limites: se muestran, pero no se guardan. (texto, html)
    pub sueltos: HashMap<i64, (String, Option<String>)>,
    pub panel: Option<Panel>,
    pub previa: Option<Previa>,
    /// Bytes que esperan el permiso de la persona para limpiarse.
    pub pendiente: u64,
    /// Resultado de conectar una cuenta nueva.
    pub alta: Option<Res<i64>>,
    /// Servidores averiguados para una direccion.
    pub hallada: Option<(String, Option<Conexion>)>,
}

#[derive(Default)]
struct Cola {
    v: VecDeque<(i64, Orden)>,
    ocupadas: HashSet<(i64, u8)>,
}

#[derive(Default)]
struct Turno {
    toca: Option<Instant>,
    vueltas: u32,
    fallos: u32,
}

pub struct Motor {
    al: Mutex<Almacen>,
    /// Que hilo la tomo por ultima vez (solo se mira al desarrollar).
    #[cfg(debug_assertions)]
    duena: AtomicU64,
    cola: Mutex<Cola>,
    hay: Condvar,
    estado: Mutex<Estado>,
    avisar: Mutex<Option<Box<dyn Fn() + Send>>>,
    parar: AtomicBool,
    abiertos: Mutex<HashSet<i64>>,
    sesiones: Mutex<HashMap<(i64, u8), (Instant, Imap)>>,
    jmaps: Mutex<HashMap<i64, Arc<Jmap>>>,
    /// Lo que se esta bajando ahora: cuenta para los limites aunque no haya llegado.
    reservas: Mutex<Vec<(u64, Entrante)>>,
    num: AtomicU64,
    turnos: Mutex<HashMap<i64, Turno>>,
    /// Cuentas que ya tienen quien espere novedades (IMAP IDLE).
    oyentes: Mutex<HashSet<i64>>,
    /// Correos que se fueron de la bandeja en Gmail: se buscan en «Todos» por su Message-ID.
    perdidos: Mutex<HashMap<i64, Vec<String>>>,
    novedades: Mutex<Vec<Novedad>>,
    /// Sin ventanas ni tareas de Windows: para las pruebas.
    pub mudo: AtomicBool,
}

#[cfg(not(debug_assertions))]
pub type Base<'a> = MutexGuard<'a, Almacen>;
#[cfg(debug_assertions)]
pub struct Base<'a>(MutexGuard<'a, Almacen>, &'a AtomicU64);
#[cfg(debug_assertions)]
impl std::ops::Deref for Base<'_> {
    type Target = Almacen;
    fn deref(&self) -> &Almacen {
        &self.0
    }
}
#[cfg(debug_assertions)]
impl std::ops::DerefMut for Base<'_> {
    fn deref_mut(&mut self) -> &mut Almacen {
        &mut self.0
    }
}
#[cfg(debug_assertions)]
impl Drop for Base<'_> {
    fn drop(&mut self) {
        self.1.store(0, Relaxed);
    }
}

fn llave<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// ¿El servidor contesto que no? (y no es que falte la red).
fn rechazo(e: &str) -> bool {
    e.starts_with(tr("El servidor respondió: {}").split("{}").next().unwrap_or("?"))
}

pub fn texto_rechazo(r: &Rechazo) -> String {
    let t = |n: &u64| tamano(*n);
    match r {
        Rechazo::Adjunto { max } => fmt("No se descargó: pesa más que el máximo por archivo ({}).", &[&t(max)]),
        Rechazo::Cantidad { categoria, max } => fmt("No se descargó: «{}» ya tiene su máximo de {} elementos.", &[&categoria.nombre(), max]),
        Rechazo::Carpeta { categoria, max, usado } => fmt("No se descargó: «{}» usa {} de {} y no cabe.", &[&categoria.nombre(), &t(usado), &t(max)]),
        Rechazo::Cuenta { max, usado } => fmt("No se descargó: esta cuenta usa {} de los {} que puede ocupar.", &[&t(usado), &t(max)]),
        Rechazo::Espacio { max, usado } => fmt("No se descargó: el espacio de trabajo usa {} de {}.", &[&t(usado), &t(max)]),
        Rechazo::Global { max, usado } => fmt("No se descargó: Mail usa {} de {} en total.", &[&t(usado), &t(max)]),
        Rechazo::Disco { libre } => fmt("No se descargó: al disco le quedan {} y Mail deja 1 GB libre.", &[&t(libre)]),
    }
}

impl Motor {
    pub fn abrir(dir: &Path) -> Res<Arc<Motor>> {
        let al = Almacen::abrir(dir)?;
        al.quitar_a_medias();
        al.soltar_operaciones();
        Ok(Arc::new(Motor {
            al: Mutex::new(al),
            #[cfg(debug_assertions)]
            duena: AtomicU64::new(0),
            cola: Default::default(),
            hay: Condvar::new(),
            estado: Default::default(),
            avisar: Default::default(),
            parar: AtomicBool::new(false),
            abiertos: Default::default(),
            sesiones: Default::default(),
            jmaps: Default::default(),
            reservas: Default::default(),
            num: AtomicU64::new(1),
            turnos: Default::default(),
            oyentes: Default::default(),
            perdidos: Default::default(),
            novedades: Default::default(),
            mudo: AtomicBool::new(false),
        }))
    }
    /// Pone a trabajar los hilos. Sin esto las ordenes solo se juntan (asi se prueban).
    pub fn iniciar(self: &Arc<Self>) {
        self.trabajadores();
        let m = self.clone();
        std::thread::spawn(move || {
            let mut mantener = Instant::now() + Duration::from_secs(20);
            m.pedir(0, Orden::Tareas);
            while !m.parar.load(Relaxed) {
                m.repartir();
                m.escuchar();
                m.despachar();
                m.despertar();
                if Instant::now() > mantener {
                    mantener = Instant::now() + Duration::from_secs(600);
                    m.pedir(0, Orden::Mantenimiento);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
    fn trabajadores(self: &Arc<Self>) {
        for _ in 0..HILOS {
            let m = self.clone();
            // La pila grande es por los correos con muchas tablas una dentro de otra.
            let _ = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                }
                while m.atender(Duration::from_secs(2)) {}
            });
        }
    }
    /// Sin ventana: envia lo que toca, revisa si se pidio, avisa y termina.
    pub fn de_fondo(self: &Arc<Self>) {
        self.trabajadores();
        let a = self.al().ajustes();
        self.despertar();
        self.despachar();
        if a.fondo > 0 {
            for c in self.al().cuentas() {
                self.pedir(c.id, Orden::Sincronizar { completa: false });
            }
        }
        self.esperar_vacia(Duration::from_secs(240));
        self.avisar_novedades();
        self.cerrar();
    }
    fn esperar_vacia(&self, max: Duration) {
        let t = Instant::now();
        while t.elapsed() < max {
            std::thread::sleep(Duration::from_millis(200));
            let c = llave(&self.cola);
            if c.v.is_empty() && c.ocupadas.is_empty() {
                return;
            }
        }
    }
    /// Se cerro la ventana: lo que esta por salir en el proximo minuto sale antes de terminar.
    pub fn terminar(self: &Arc<Self>) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(90) && self.al().proximo_envio().is_some_and(|p| p <= ahora() + 60) {
            std::thread::sleep(Duration::from_millis(300));
        }
        self.esperar_vacia(Duration::from_secs(20));
        avisos::programar_tareas(&self.al());
        self.cerrar();
    }
    pub fn al_cambiar(&self, f: impl Fn() + Send + 'static) {
        *llave(&self.avisar) = Some(Box::new(f));
    }
    pub fn cerrar(&self) {
        self.parar.store(true, Relaxed);
        self.hay.notify_all();
    }
    /// La base. En una misma expresion se pide una sola vez: si no, el hilo se esperaria a si mismo. Al
    /// desarrollar, eso se detecta y dice donde.
    #[track_caller]
    pub fn al(&self) -> Base<'_> {
        #[cfg(debug_assertions)]
        {
            thread_local!(static YO: u8 = const { 0 });
            let yo = YO.with(|y| y as *const u8 as u64);
            if self.duena.load(Relaxed) == yo {
                panic!("la base ya estaba tomada por este mismo hilo");
            }
            let g = llave(&self.al);
            self.duena.store(yo, Relaxed);
            Base(g, &self.duena)
        }
        #[cfg(not(debug_assertions))]
        llave(&self.al)
    }
    pub fn estado(&self) -> MutexGuard<'_, Estado> {
        llave(&self.estado)
    }
    /// Los mensajes a la vista: mientras lo esten, no se limpian.
    pub fn a_la_vista(&self, v: HashSet<i64>) {
        *llave(&self.abiertos) = v;
    }
    fn repintar(&self) {
        if let Some(f) = llave(&self.avisar).as_ref() {
            f();
        }
    }
    pub fn cambio(&self) {
        self.estado().version += 1;
        self.repintar();
    }
    pub fn aviso(&self, t: impl Into<String>, error: bool) {
        let t = t.into();
        let mut e = self.estado();
        if !e.avisos.iter().any(|a| a.0 == t) {
            e.avisos.push((t, error));
        }
        drop(e);
        self.repintar();
    }

    // -------------------------------------------------------------------------------------- cola

    pub fn pedir(&self, cuenta: i64, o: Orden) {
        let clave = Self::clave(&o);
        let de_fondo = |o: &Orden| matches!(o, Orden::Sincronizar { .. } | Orden::Mantenimiento | Orden::Tareas);
        let mut c = llave(&self.cola);
        if c.v.iter().any(|x| x.0 == cuenta && x.1 == o) {
            return;
        }
        // Lo que pidio la persona va antes que las revisiones de fondo.
        if de_fondo(&o) {
            c.v.push_back((cuenta, o));
        } else {
            let i = c.v.iter().position(|x| de_fondo(&x.1)).unwrap_or(c.v.len());
            c.v.insert(i, (cuenta, o));
        }
        drop(c);
        if let Some(k) = clave {
            self.estado().pidiendo.insert(k);
        }
        self.hay.notify_one();
    }
    #[cfg(test)]
    pub fn en_cola(&self) -> usize {
        llave(&self.cola).v.len()
    }
    fn clave(o: &Orden) -> Option<(char, i64)> {
        Some(match o {
            Orden::Texto(i) => ('m', *i),
            Orden::Adjunto(i, _) => ('a', *i),
            Orden::Anteriores(i) => ('c', *i),
            Orden::Programar(i, _) | Orden::Enviar(i) | Orden::Comprobar(i) => ('b', *i),
            Orden::Buscar(_) => ('s', 0),
            Orden::Reglas => ('r', 0),
            Orden::Previa { .. } | Orden::Limpiar { .. } | Orden::Vaciar(_) => ('l', 0),
            _ => return None,
        })
    }

    /// Atiende una orden, si hay. False cuando toca terminar.
    pub fn atender(&self, espera: Duration) -> bool {
        let (cuenta, o) = {
            let mut c = llave(&self.cola);
            loop {
                if self.parar.load(Relaxed) {
                    return false;
                }
                let fondo = c.ocupadas.iter().filter(|x| x.1 == 0).count();
                let i = c.v.iter().position(|x| !c.ocupadas.contains(&(x.0, carril(&x.1))) && (carril(&x.1) == 1 || fondo < DE_FONDO));
                if let Some(x) = i.and_then(|i| c.v.remove(i)) {
                    c.ocupadas.insert((x.0, carril(&x.1)));
                    break x;
                }
                let (g, t) = self.hay.wait_timeout(c, espera).unwrap_or_else(|e| e.into_inner());
                c = g;
                if t.timed_out() {
                    return true;
                }
            }
        };
        CARRIL.set(carril(&o));
        // Un fallo inesperado en una orden no puede dejar la cuenta tomada para siempre.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.hacer(cuenta, &o)));
        llave(&self.cola).ocupadas.remove(&(cuenta, carril(&o)));
        self.hay.notify_one();
        let mut e = self.estado();
        if let Some(k) = Self::clave(&o) {
            e.pidiendo.remove(&k);
        }
        e.version += 1;
        drop(e);
        match r {
            // Lo de fondo se vuelve a intentar solo: no hace falta interrumpir.
            Ok(Err(x)) if !matches!(o, Orden::Sincronizar { .. } | Orden::Mantenimiento | Orden::Cola | Orden::SubirBorrador(_) | Orden::OlvidarBorrador(_) | Orden::Tareas) => self.aviso(x, true),
            Err(_) => self.aviso(tr("Algo falló por dentro. Vuelve a intentarlo."), true),
            _ => self.repintar(),
        }
        true
    }

    /// Encarga las cuentas a las que ya les toca revisarse.
    fn repartir(&self) {
        let cuentas = self.al().cuentas();
        let mut t = llave(&self.turnos);
        for c in cuentas {
            let x = t.entry(c.id).or_default();
            if x.toca.is_some_and(|t| Instant::now() < t) {
                continue;
            }
            let cada = c.pref.cada.clamp(1, 240) as u64 * 60;
            // Si falla, cada vez espera el doble (hasta media hora): insistir puede bloquear la cuenta.
            let espera = if x.fallos == 0 { cada } else if super::es_de_acceso(&c.error) { 1800 } else { (30u64 << x.fallos.min(6)).min(1800) };
            x.toca = Some(Instant::now() + Duration::from_secs(espera));
            let completa = x.vueltas.is_multiple_of(4);
            x.vueltas += 1;
            self.pedir(c.id, Orden::Sincronizar { completa });
        }
    }
    /// Revisar todo ahora.
    pub fn revisar(&self) {
        for c in self.al().cuentas() {
            self.pedir(c.id, Orden::Sincronizar { completa: true });
        }
    }
    /// Pone a salir los correos a los que les llego la hora.
    fn despachar(&self) {
        let (v, dudas, pedidos) = {
            let al = self.al();
            (al.por_enviar(), al.envios_en_duda(), al.envios_pedidos())
        };
        // Se pidio enviarlo y todavia no se arma (por ejemplo, se cerro Mail justo ahi).
        for (id, cuenta, cuando) in pedidos {
            self.pedir(cuenta, Orden::Programar(id, cuando));
        }
        for (id, cuenta) in v {
            self.pedir(cuenta, Orden::Enviar(id));
        }
        // Se comprueba una vez por sesion; despues decide la persona.
        for (id, cuenta) in dudas {
            if cuenta != 0 && llave(&self.turnos).entry(-id).or_default().toca.replace(Instant::now()).is_none() {
                self.pedir(cuenta, Orden::Comprobar(id));
            }
        }
    }
    /// Pospuestos que vuelven, recordatorios y correos que nadie contesto.
    fn despertar(&self) {
        let (v, r, s) = {
            let al = self.al();
            let m = |v: Vec<i64>| v.into_iter().filter_map(|i| al.mensaje(i)).collect::<Vec<_>>();
            (m(al.despertar()), m(al.recordatorios()), al.sin_respuesta())
        };
        if v.is_empty() && r.is_empty() && s.is_empty() {
            return;
        }
        let mut n = llave(&self.novedades);
        n.extend(v.into_iter().map(|m| Novedad { titulo: fmt("Volvió: {}", &[&m.asunto]), texto: quien(&m).into(), mensaje: m.id, silenciosa: false }));
        n.extend(r.into_iter().map(|m| Novedad { titulo: fmt("Te falta responder: {}", &[&m.asunto]), texto: quien(&m).into(), mensaje: m.id, silenciosa: false }));
        n.extend(s.into_iter().map(|(a, p)| Novedad { titulo: fmt("Sin respuesta: {}", &[&a]), texto: p, mensaje: 0, silenciosa: false }));
        drop(n);
        self.avisar_novedades();
        self.cambio();
    }
    fn avisar_novedades(&self) {
        let v = std::mem::take(&mut *llave(&self.novedades));
        if !v.is_empty() && !self.mudo.load(Relaxed) {
            avisos::mostrar(&self.al().ajustes().avisos, &v);
        }
    }

    /// Un hilo por cuenta que solo espera a que el servidor diga que llego algo.
    fn escuchar(self: &Arc<Self>) {
        for c in self.al().cuentas() {
            if c.con.protocolo != Protocolo::Imap || !c.pref.instantaneo || c.sincronizada == 0 || !c.error.is_empty() || !llave(&self.oyentes).insert(c.id) {
                continue;
            }
            let m = self.clone();
            std::thread::spawn(move || {
                let mut fallos = 0u32;
                loop {
                    // Aparte: dentro de un `while let` la base quedaria tomada mientras se espera.
                    let actual = m.al().cuenta(c.id).filter(|c| c.pref.instantaneo && c.error.is_empty());
                    let Some(c) = actual else { break };
                    if m.parar.load(Relaxed) {
                        return;
                    }
                    let t = Instant::now();
                    match m.oir(&c) {
                        Ok(false) => break,
                        Ok(true) => fallos = 0,
                        Err(_) => fallos = if t.elapsed().as_secs() > 120 { 1 } else { fallos + 1 },
                    }
                    for _ in 0..(5u64 << fallos.min(7)).min(600) * (fallos > 0) as u64 {
                        if m.parar.load(Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                }
                llave(&m.oyentes).remove(&c.id);
            });
        }
    }
    /// False si este servidor no sabe avisar.
    fn oir(&self, c: &Cuenta) -> Res<bool> {
        let mut i = self.entrar(c)?;
        if !i.puede("IDLE") {
            // Se revisa cada tantos minutos, como siempre; no tiene sentido volver a preguntar.
            let mut c = c.clone();
            c.pref.instantaneo = false;
            let _ = self.al().guardar_cuenta(&c, None);
            return Ok(false);
        }
        let Some(x) = self.al().carpeta_tipo(c.id, Tipo::Entrada) else { return Err("?".into()) };
        i.abrir(&x.remoto, false)?;
        while !self.parar.load(Relaxed) {
            // Los servidores cortan a la media hora: se renueva antes.
            if i.esperar(Instant::now() + Duration::from_secs(24 * 60), &|| self.parar.load(Relaxed))? {
                self.pedir(c.id, Orden::Sincronizar { completa: false });
            }
            if self.al().cuenta(c.id).is_none_or(|x| !x.pref.instantaneo) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn hacer(&self, id: i64, o: &Orden) -> Res<()> {
        if id == 0 {
            return self.hacer_local(o);
        }
        let Some(c) = self.al().cuenta(id) else { return Ok(()) };
        match o {
            Orden::Sincronizar { completa } => {
                self.estado().sincronizando.insert(id);
                self.repintar();
                let r = self.mandar_cola(&c).and_then(|_| match c.con.protocolo {
                    Protocolo::Imap => self.sincronizar_imap(&c, *completa),
                    Protocolo::Jmap => self.sincronizar_jmap(&c, *completa),
                });
                {
                    let mut e = self.estado();
                    e.sincronizando.remove(&id);
                    e.avance.remove(&id);
                }
                let error = r.as_ref().err().cloned().unwrap_or_default();
                if error != c.error || error.is_empty() {
                    self.al().estado_cuenta(id, &error);
                }
                if let Some(t) = llave(&self.turnos).get_mut(&id) {
                    t.fallos = if r.is_ok() { 0 } else { t.fallos + 1 };
                }
                self.avisar_novedades();
                r
            }
            Orden::Cola => self.mandar_cola(&c),
            Orden::Texto(m) => self.traer_texto(&c, *m, true),
            Orden::Adjunto(a, como) => self.adjunto(&c, *a, como),
            Orden::Adjuntos(m, d) => {
                let v = self.al().mensaje(*m).map(|m| m.adjuntos).unwrap_or_default();
                for a in v.iter().filter(|a| a.cid.is_empty()) {
                    self.adjunto(&c, a.id, &Como::Exportar(libre(d, &a.nombre)))?;
                }
                Ok(())
            }
            Orden::Programar(b, cuando) => self.programar(&c, *b, *cuando),
            Orden::Enviar(b) => self.enviar(&c, *b),
            Orden::Comprobar(b) => self.comprobar(&c, *b),
            Orden::SubirBorrador(b) => self.subir_borrador(&c, *b),
            Orden::OlvidarBorrador(r) => self.olvidar_borrador(&c, r),
            Orden::Anteriores(carpeta) => self.anteriores(&c, *carpeta),
            Orden::Buscar(t) => self.buscar(&c, t),
            Orden::CrearCarpeta(n) => self.crear_carpeta(&c, n),
            Orden::RenombrarCarpeta(f, n) => self.renombrar_carpeta(&c, *f, n),
            Orden::BorrarCarpeta(f) => self.borrar_carpeta(&c, *f),
            Orden::Reglas => self.aplicar_reglas(&c),
            _ => Ok(()),
        }
    }

    /// Donde esta un correo en el servidor.
    fn ubicar(&self, m: i64) -> Res<(Carpeta, String)> {
        let al = self.al();
        let x = al.mensaje(m).ok_or_else(|| tr("Ese mensaje ya no está en este equipo.").to_string())?;
        let c = al.carpeta(x.carpeta).ok_or("?")?;
        if x.remoto.starts_with("local-") {
            return Err(tr("Este mensaje ya no está en el servidor: solo queda la copia de este equipo.").into());
        }
        if x.remoto.starts_with("mov-") {
            return Err(tr("Ese mensaje se está moviendo. Espera un momento.").into());
        }
        Ok((c, x.remoto))
    }

    // -------------------------------------------------------------------------------- conexiones

    pub(super) fn credencial(&self, c: &Cuenta) -> Res<Secreto> {
        let s = self.al().secreto(c.id).ok_or_else(|| tr("Falta la contraseña de esta cuenta. Vuelve a conectarla.").to_string())?;
        if !c.con.oauth || s.expira > ahora() + 60 {
            return Ok(s);
        }
        let n = oauth::renovar(&oauth::cliente(&c.con).ok_or_else(|| sin_cliente(&c.con))?, &s)?;
        self.al().guardar_secreto(c.id, &n)?;
        Ok(n)
    }
    fn entrar(&self, c: &Cuenta) -> Res<Imap> {
        let s = self.credencial(c)?;
        let mut i = Imap::conectar(&c.con.imap)?;
        if c.con.oauth { i.entrar_oauth(&c.con.usuario, &s.acceso)? } else { i.entrar(&c.con.usuario, &s.clave)? }
        Ok(i)
    }
    pub(super) fn con_imap<T>(&self, c: &Cuenta, mut f: impl FnMut(&mut Imap) -> Res<T>) -> Res<T> {
        let lugar = (c.id, CARRIL.get());
        let previa = llave(&self.sesiones).remove(&lugar);
        // Si paso un rato, el servidor pudo haberla cerrado.
        let previa = previa.and_then(|(t, mut i)| {
            let s = t.elapsed().as_secs();
            (s < 20 || (s < 900 && i.viva())).then_some(i)
        });
        let mut i = match previa {
            Some(i) => i,
            None => self.entrar(c)?,
        };
        let r = f(&mut i);
        // Un «no» del servidor deja la conexion sana; un corte no.
        if r.as_ref().err().is_none_or(|e| rechazo(e)) {
            llave(&self.sesiones).insert(lugar, (Instant::now(), i));
        }
        r
    }
    pub(super) fn jmap(&self, c: &Cuenta) -> Res<Arc<Jmap>> {
        if let Some(j) = llave(&self.jmaps).get(&c.id) {
            return Ok(j.clone());
        }
        let j = Arc::new(Jmap::conectar(&c.con.jmap, &c.con.usuario, &self.credencial(c)?.clave)?);
        llave(&self.jmaps).insert(c.id, j.clone());
        Ok(j)
    }

    // ------------------------------------------------------------------------- cambios al servidor

    fn mandar_cola(&self, c: &Cuenta) -> Res<()> {
        loop {
            let g = self.al().tomar_operaciones(c.id)?;
            let Some(p) = g.first() else { return Ok(()) };
            let origen = self.al().carpeta(p.carpeta);
            let destino = p.dato.parse().ok().and_then(|d| self.al().carpeta(d));
            // Lo que ya no existe aqui ni alla no tiene nada que hacer.
            let (vivos, sin): (Vec<_>, Vec<_>) = g.iter().partition(|o| !o.remoto.starts_with("local-") && !o.remoto.starts_with("mov-") && !o.remoto.is_empty());
            for o in sin {
                self.al().operacion_hecha(o, None)?;
            }
            let Some(origen) = origen.filter(|_| !vivos.is_empty()) else {
                for o in vivos {
                    self.al().operacion_hecha(o, None)?;
                }
                continue;
            };
            match self.mandar(c, &vivos, &origen, destino.as_ref()) {
                Ok(nuevos) => {
                    let al = self.al();
                    for o in vivos {
                        al.operacion_hecha(o, nuevos.get(&o.remoto).map(String::as_str))?;
                    }
                }
                Err(e) => {
                    let no = rechazo(&e);
                    let mut deshechas = 0;
                    for o in &vivos {
                        deshechas += self.al().operacion_fallida(o, no)? as usize;
                    }
                    if deshechas > 0 {
                        self.aviso(fmt("El proveedor no aceptó un cambio y se deshizo: {}", &[&e]), true);
                    }
                    return Err(e);
                }
            }
        }
    }
    /// Un grupo de cambios iguales. Para los que se mueven devuelve su identificador nuevo.
    fn mandar(&self, c: &Cuenta, g: &[&Operacion], origen: &Carpeta, destino: Option<&Carpeta>) -> Res<HashMap<String, String>> {
        let p = g[0];
        let sin_destino = || tr("La carpeta de destino ya no existe.").to_string();
        if c.con.protocolo == Protocolo::Jmap {
            let j = self.jmap(c)?;
            let ids: Vec<String> = g.iter().map(|o| o.remoto.clone()).collect();
            match p.clase.as_str() {
                "mover" => {
                    let mal = j.mover(&ids, &origen.remoto, &destino.ok_or_else(sin_destino)?.remoto)?;
                    return Ok(ids.into_iter().filter(|i| !mal.contains(i)).map(|i| (i.clone(), i)).collect());
                }
                "borrar" => j.borrar(&ids)?,
                "leido" => j.clave(&ids, "$seen", p.si).map(|_| ())?,
                "importante" => j.clave(&ids, "$flagged", p.si).map(|_| ())?,
                "respondido" => j.clave(&ids, "$answered", p.si).map(|_| ())?,
                _ => j.clave(&ids, &p.dato, p.si).map(|_| ())?,
            }
            return Ok(HashMap::new());
        }
        let uids: Vec<i64> = g.iter().filter_map(|o| o.remoto.parse().ok()).collect();
        self.con_imap(c, |i| {
            i.asegurar(&origen.remoto, true)?;
            match p.clase.as_str() {
                "mover" => return Ok(i.mover(&uids, &destino.ok_or_else(sin_destino)?.remoto)?.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()),
                "borrar" => i.borrar(&uids)?,
                "leido" => i.marcar(&uids, "\\Seen", p.si)?,
                "importante" => i.marcar(&uids, "\\Flagged", p.si)?,
                "respondido" => i.marcar(&uids, "\\Answered", p.si)?,
                _ => i.etiquetar(&uids, &p.dato, p.si)?,
            }
            Ok(HashMap::new())
        })
    }

    // ------------------------------------------------------------------------------ sincronizacion

    fn sincronizar_imap(&self, c: &Cuenta, completa: bool) -> Res<()> {
        let conocidas = self.al().carpetas().iter().any(|x| x.cuenta == c.id);
        if completa || !conocidas {
            let v = self.con_imap(c, |i| i.carpetas())?;
            if v.is_empty() {
                return Err(tr("El servidor respondió algo que no se entiende.").into());
            }
            self.al().fijar_carpetas(c.id, &v)?;
        }
        let mut v: Vec<Carpeta> = self.al().carpetas().into_iter().filter(|x| x.cuenta == c.id && (completa || !conocidas || x.tipo == Tipo::Entrada)).collect();
        // «Todos» de Gmail al final: asi se sabe que correos ya estan en otra carpeta.
        v.sort_by_key(|x| (x.tipo == Tipo::Archivados, x.tipo));
        let mut fallo = None;
        for (i, x) in v.iter().enumerate() {
            if self.parar.load(Relaxed) {
                return Ok(());
            }
            if v.len() > 1 {
                self.estado().avance.insert(c.id, (if x.tipo == Tipo::Otra { x.nombre.clone() } else { x.tipo.nombre().into() }, i + 1, v.len()));
            }
            // Una carpeta con problemas no impide revisar las demas.
            if let Err(e) = self.sincronizar_carpeta(c, x) {
                if x.tipo == Tipo::Entrada {
                    return Err(e);
                }
                fallo = Some(e);
            }
        }
        fallo.map_or(Ok(()), Err)
    }

    fn sincronizar_carpeta(&self, c: &Cuenta, x: &Carpeta) -> Res<()> {
        let pol = self.al().reglas().politica(c.id, x.id, x.tipo.categoria());
        let mut ultimo = x.ultimo;
        let a = self.con_imap(c, |i| i.abrir(&x.remoto, false))?;
        let huella = a.huella();
        let buscados = if x.tipo == Tipo::Archivados { llave(&self.perdidos).remove(&c.id).unwrap_or_default() } else { Vec::new() };
        if !huella.is_empty() && huella == x.huella && buscados.is_empty() {
            return Ok(());
        }
        if x.uidvalidity != 0 && a.uidvalidity != x.uidvalidity {
            self.al().reiniciar_carpeta(x.id)?;
            ultimo = 0;
        }
        let primera = ultimo == 0;
        let locales = self.al().recientes(x.id, 300);
        let mut uids = if a.total == 0 {
            Vec::new()
        } else if primera {
            let criterio = match pol.historial {
                Some(d) => format!("SINCE {}", fecha_imap(ahora() - d as i64 * DIA)),
                None => "ALL".into(),
            };
            let v = self.con_imap(c, |i| i.buscar(&criterio))?;
            v[v.len().saturating_sub(PRIMERA)..].to_vec()
        } else {
            // «N:*» siempre devuelve al menos el ultimo, aunque sea mas viejo que N.
            self.con_imap(c, |i| i.buscar(&format!("UID {}:*", ultimo + 1)))?.into_iter().filter(|u| *u > ultimo).collect()
        };
        for id in buscados.iter().take(40) {
            uids.extend(self.con_imap(c, |i| i.asegurar(&x.remoto, false).and_then(|_| i.buscar_texto(&[("HEADER Message-ID", id)], "")))?);
        }
        uids.sort_unstable();
        uids.dedup();
        let mut nuevos = Vec::new();
        for t in uids.chunks(50) {
            let mut n = self.con_imap(c, |i| i.asegurar(&x.remoto, false).and_then(|_| i.cabeceras(t)))?;
            let mut al = self.al();
            if x.tipo == Tipo::Archivados {
                n.retain(|m| !al.repetido(c.id, x.id, &m.msgid));
            }
            n.iter_mut().for_each(|m| m.mio = m.de_dir.eq_ignore_ascii_case(&c.direccion));
            nuevos.extend(al.insertar(c.id, x.id, &n, false)?);
            al.fijar_avance(x.id, a.uidvalidity, t.iter().copied().max().unwrap_or(0))?;
            drop(al);
            self.cambio();
        }
        if uids.is_empty() && x.uidvalidity != a.uidvalidity {
            self.al().fijar_avance(x.id, a.uidvalidity, 0)?;
        }
        if let Some(desde) = locales.first().copied() {
            let m = if a.total == 0 { Vec::new() } else { self.con_imap(c, |i| i.asegurar(&x.remoto, false).and_then(|_| i.marcas(desde)))? };
            // En Gmail, lo que sale de la bandeja sigue en «Todos», pero ahi ya paso su numero.
            if x.tipo != Tipo::Archivados && self.con_imap(c, |i| Ok(i.puede("X-GM-EXT-1")))? {
                let hay: HashSet<i64> = m.iter().map(|m| m.uid).collect();
                let idos: Vec<String> = locales.iter().filter(|u| !hay.contains(u)).filter_map(|u| self.al().msgid_de(x.id, *u)).collect();
                llave(&self.perdidos).entry(c.id).or_default().extend(idos);
            }
            if self.al().comparar(x.id, &locales, &m)? {
                self.cambio();
            }
        }
        self.llegaron(c, x, &nuevos, primera)?;
        self.de_antemano(c, &pol, &nuevos);
        self.al().fijar_huella(x.id, &huella);
        Ok(())
    }

    fn sincronizar_jmap(&self, c: &Cuenta, completa: bool) -> Res<()> {
        // La sesion se renueva en cada vuelta completa: las direcciones del servidor pueden cambiar.
        if completa {
            llave(&self.jmaps).remove(&c.id);
        }
        let j = self.jmap(c)?;
        if completa || self.al().carpetas().iter().all(|x| x.cuenta != c.id) {
            self.al().fijar_carpetas(c.id, &j.carpetas()?)?;
        }
        let carpetas: Vec<Carpeta> = self.al().carpetas().into_iter().filter(|x| x.cuenta == c.id).collect();
        let mut cambios = if c.cursor.is_empty() { super::jmap::Cambios { perdido: true, ..Default::default() } } else { j.cambios(&c.cursor)? };
        let primera = c.cursor.is_empty();
        if cambios.perdido {
            cambios.estado = j.estado()?;
            for x in &carpetas {
                let pol = self.al().reglas().politica(c.id, x.id, x.tipo.categoria());
                cambios.traer.extend(j.consultar(&x.remoto, pol.historial.map(|d| ahora() - d as i64 * DIA), 0, PRIMERA)?);
            }
            cambios.traer.sort();
            cambios.traer.dedup();
        }
        for id in &cambios.idos {
            self.al().quitar_remoto(c.id, id)?;
        }
        let mut por_carpeta: HashMap<i64, Vec<i64>> = HashMap::new();
        for t in cambios.traer.chunks(50) {
            for mut m in j.traer(t)? {
                m.nuevo.mio = m.nuevo.de_dir.eq_ignore_ascii_case(&c.direccion);
                // Puede estar en varias carpetas; aqui se guarda una vez, en la mas importante.
                let Some(x) = carpetas.iter().filter(|x| m.carpetas.contains(&x.remoto)).min_by_key(|x| (x.tipo == Tipo::Archivados, x.tipo)) else { continue };
                if let Some(id) = self.al().recibir(c.id, x.id, &m.nuevo)? {
                    por_carpeta.entry(x.id).or_default().push(id);
                }
            }
            self.cambio();
        }
        for x in &carpetas {
            let Some(v) = por_carpeta.get(&x.id) else { continue };
            self.llegaron(c, x, v, primera || cambios.perdido)?;
            let pol = self.al().reglas().politica(c.id, x.id, x.tipo.categoria());
            self.de_antemano(c, &pol, v);
        }
        self.al().fijar_cursor(c.id, &cambios.estado)
    }

    /// Anota contactos, aplica las reglas y junta los avisos de lo que acaba de llegar.
    fn llegaron(&self, c: &Cuenta, x: &Carpeta, nuevos: &[i64], primera: bool) -> Res<()> {
        if nuevos.is_empty() || matches!(x.tipo, Tipo::Spam | Tipo::Papelera | Tipo::Borradores) {
            return Ok(());
        }
        let (reglas, aj) = {
            let al = self.al();
            (al.filtros(), al.ajustes().avisos)
        };
        for id in nuevos {
            let Some(mut m) = self.al().mensaje(*id) else { continue };
            {
                let al = self.al();
                if m.mio {
                    mime::direcciones(&format!("{}, {}", m.para, m.cc)).iter().for_each(|d| al.ver_contacto(&d.0, &d.1, m.fecha, true));
                } else {
                    al.ver_contacto(&m.de_nombre, &m.de_dir, m.fecha, false);
                }
            }
            // La primera vez llega la historia, no novedades.
            if primera || m.mio || x.tipo != Tipo::Entrada && !aj.carpetas.get(&x.id).copied().unwrap_or(false) {
                continue;
            }
            let mut callar = false;
            if x.tipo == Tipo::Entrada {
                if reglas.iter().any(|r| r.mira_texto()) {
                    let _ = self.traer_texto(c, *id, false);
                    m = self.al().mensaje(*id).unwrap_or(m);
                }
                callar = self.aplicar(c, &m, &filtros::decidir(&reglas, &m));
            }
            let Some(m) = self.al().mensaje(*id).filter(|m| !m.leido && m.carpeta == x.id) else { continue };
            let avisa = aj.activos && c.pref.avisar && aj.carpetas.get(&x.id).copied().unwrap_or(x.tipo == Tipo::Entrada);
            let pasa = (!aj.solo_importantes || m.importante) && (!aj.solo_favoritos || self.al().es_favorito(&m.de_dir));
            if avisa && pasa && !callar {
                llave(&self.novedades).push(Novedad { titulo: quien(&m).into(), texto: if m.asunto.is_empty() { tr("(sin asunto)").into() } else { m.asunto.clone() }, mensaje: m.id, silenciosa: false });
            }
        }
        Ok(())
    }
    /// Hace lo que dicen las reglas. Devuelve si pidieron no avisar.
    fn aplicar(&self, c: &Cuenta, m: &Mensaje, v: &[Accion]) -> bool {
        let tipo = |t| self.al().carpeta_tipo(c.id, t).map(|x| x.id);
        let mut destino = None;
        for a in v {
            match a {
                Accion::Leido => self.marcar(&[m.id], Marca::Leido, true),
                Accion::Importante => self.marcar(&[m.id], Marca::Importante, true),
                Accion::Fijar => self.marcar(&[m.id], Marca::Fijado, true),
                Accion::Pendiente => self.marcar(&[m.id], Marca::Pendiente, true),
                Accion::Etiqueta(n) => self.etiquetar(&[m.id], n, true),
                Accion::Archivar => destino = tipo(Tipo::Archivados),
                Accion::Papelera => destino = tipo(Tipo::Papelera),
                Accion::Spam => destino = tipo(Tipo::Spam),
                Accion::Mover(n) => destino = self.al().carpetas().into_iter().find(|x| x.cuenta == c.id && x.nombre.eq_ignore_ascii_case(n)).map(|x| x.id),
                Accion::Callar => {}
            }
        }
        if let Some(d) = destino {
            let _ = self.al().pedir_mover(m.id, d);
            self.pedir(c.id, Orden::Cola);
        }
        v.contains(&Accion::Callar)
    }
    fn aplicar_reglas(&self, c: &Cuenta) -> Res<()> {
        let reglas = self.al().filtros();
        let Some(x) = self.al().carpeta_tipo(c.id, Tipo::Entrada) else { return Ok(()) };
        let mut n = 0;
        let ids = self.al().ids_de(x.id);
        for id in ids {
            let Some(m) = self.al().mensaje(id) else { continue };
            let v = filtros::decidir(&reglas, &m);
            n += !v.is_empty() as usize;
            self.aplicar(c, &m, &v);
        }
        self.aviso(fmt("Las reglas se aplicaron a {} mensajes de {}.", &[&n, &c.direccion]), false);
        Ok(())
    }

    fn de_antemano(&self, c: &Cuenta, pol: &Politica, nuevos: &[i64]) {
        if pol.bajar == Bajar::Nada {
            return;
        }
        let desde = pol.dias.map_or(0, |d| ahora() - d as i64 * DIA);
        for id in nuevos.iter().rev().take(DE_ANTEMANO) {
            let Some(m) = self.al().mensaje(*id).filter(|m| m.fecha >= desde) else { continue };
            // Lo que no cabe se pide al abrirlo: aqui no es un error.
            if self.traer_texto(c, *id, false).is_err() {
                break;
            }
            if pol.bajar == Bajar::Todo {
                for a in &m.adjuntos {
                    let _ = self.adjunto(c, a.id, &Como::Guardar);
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------ lectura

    /// Pide el texto de un correo. `pedido`: lo esta esperando la persona.
    fn traer_texto(&self, c: &Cuenta, id: i64, pedido: bool) -> Res<()> {
        let Some(m) = self.al().mensaje(id).filter(|m| m.texto.is_none() || (pedido && m.html.is_none() && m.cuerpo.html.is_some())) else { return Ok(()) };
        // El diseño se guarda desde el principio: es lo que se muestra al abrirlo.
        let html = match &m.cuerpo.html {
            Some(p) => Some(self.parte(c, id, p, true)?),
            None => None,
        };
        let texto = match (&m.texto, &m.cuerpo.texto, &html) {
            (Some(t), ..) => t.clone(),
            (_, Some(p), _) => self.parte(c, id, p, false)?,
            (_, _, Some(h)) => mime::html_a_texto(h),
            _ => String::new(),
        };
        let e = self.entrante(c, &m, None, texto.len() as u64);
        match self.hacer_lugar(&e) {
            Ok(_) => {
                let e = Entrante { categoria: Categoria::Cache, bytes: html.as_ref().map_or(0, |h| h.len() as u64), ..e };
                let cabe = html.is_none() || self.hacer_lugar(&e).is_ok();
                if !cabe && pedido {
                    self.suelto(id, &texto, &html);
                }
                self.al().guardar_texto(id, &texto, html.as_deref().filter(|_| cabe), pedido)
            }
            Err(_) if pedido => {
                self.suelto(id, &texto, &html);
                Ok(())
            }
            Err(r) => Err(texto_rechazo(&r)),
        }
    }
    fn suelto(&self, id: i64, t: &str, h: &Option<String>) {
        let mut e = self.estado();
        if e.sueltos.len() > 20 {
            e.sueltos.clear();
        }
        e.sueltos.insert(id, (t.into(), h.clone()));
    }
    fn parte(&self, c: &Cuenta, id: i64, p: &ParteTexto, html: bool) -> Res<String> {
        if p.tam > MAX_PARTE {
            return Err(tr("El texto de este correo es demasiado grande para mostrarlo.").into());
        }
        Ok(mime::texto_parte(p, html, &self.bytes_remotos(c, id, &p.parte)?))
    }
    fn bytes_remotos(&self, c: &Cuenta, id: i64, parte: &str) -> Res<Vec<u8>> {
        let (carpeta, remoto) = self.ubicar(id)?;
        if c.con.protocolo == Protocolo::Jmap {
            return self.jmap(c)?.blob(parte, MAX_BLOQUE);
        }
        let uid = remoto.parse().map_err(|_| "?")?;
        match self.con_imap(c, |i| i.asegurar(&carpeta.remoto, false).and_then(|_| i.parte(uid, parte)))? {
            Some(b) => Ok(b),
            None => {
                self.al().ya_no_esta(id)?;
                Err(tr("Ese mensaje ya no está en el servidor.").into())
            }
        }
    }

    fn anteriores(&self, c: &Cuenta, carpeta: i64) -> Res<()> {
        let x = self.al().carpeta(carpeta).ok_or("?")?;
        let v = if c.con.protocolo == Protocolo::Jmap {
            let j = self.jmap(c)?;
            let salta = self.al().ids_de(carpeta).len().saturating_sub(5);
            let ids = j.consultar(&x.remoto, None, salta, 60)?;
            j.traer(&ids)?.into_iter().map(|m| m.nuevo).collect()
        } else {
            let hay: HashSet<i64> = self.al().recientes(carpeta, u32::MAX >> 1).into_iter().collect();
            let uids = self.con_imap(c, |i| i.abrir(&x.remoto, false).and_then(|a| if a.total == 0 { Ok(Vec::new()) } else { i.buscar("ALL") }))?;
            // Los que faltan, empezando por los mas nuevos: tambien vuelven los que se limpiaron.
            let faltan: Vec<i64> = uids.into_iter().filter(|u| !hay.contains(u) && *u <= x.ultimo).collect();
            self.con_imap(c, |i| i.asegurar(&x.remoto, false).and_then(|_| i.cabeceras(&faltan[faltan.len().saturating_sub(50)..])))?
        };
        if self.guardar_viejos(c, carpeta, v)? == 0 {
            self.aviso(tr("No hay mensajes anteriores."), false);
        }
        Ok(())
    }
    fn guardar_viejos(&self, c: &Cuenta, carpeta: i64, mut v: Vec<Nuevo>) -> Res<usize> {
        let mut al = self.al();
        v.retain(|m| !al.repetido(c.id, carpeta, &m.msgid));
        v.iter_mut().for_each(|m| m.mio = m.de_dir.eq_ignore_ascii_case(&c.direccion));
        Ok(al.insertar(c.id, carpeta, &v, true)?.len())
    }
    fn buscar(&self, c: &Cuenta, t: &str) -> Res<()> {
        let mut n = 0;
        let carpetas: Vec<Carpeta> = self.al().carpetas().into_iter().filter(|x| x.cuenta == c.id && !matches!(x.tipo, Tipo::Spam | Tipo::Papelera | Tipo::Borradores)).collect();
        let (textos, resto) = super::busqueda::para_imap(t);
        if textos.is_empty() && resto.is_empty() {
            return Ok(());
        }
        if c.con.protocolo == Protocolo::Jmap {
            let j = self.jmap(c)?;
            let ids = j.buscar(&textos.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(" "))?;
            for m in j.traer(&ids)? {
                if let Some(x) = carpetas.iter().find(|x| m.carpetas.contains(&x.remoto)) {
                    n += self.guardar_viejos(c, x.id, vec![m.nuevo])?;
                }
            }
        } else {
            let gmail = self.con_imap(c, |i| Ok(i.puede("X-GM-EXT-1")))?;
            let v: Vec<(&str, &str)> = textos.iter().map(|x| (x.0, x.1.as_str())).collect();
            // En Gmail «Todos» ya lo tiene todo.
            for x in carpetas.iter().filter(|x| !gmail || x.tipo == Tipo::Archivados) {
                let hay: HashSet<i64> = self.al().recientes(x.id, u32::MAX >> 1).into_iter().collect();
                let uids = self.con_imap(c, |i| i.abrir(&x.remoto, false).and_then(|a| if a.total == 0 { Ok(Vec::new()) } else { i.buscar_texto(&v, &resto) }))?;
                let faltan: Vec<i64> = uids.into_iter().filter(|u| !hay.contains(u)).collect();
                let m = self.con_imap(c, |i| i.asegurar(&x.remoto, false).and_then(|_| i.cabeceras(&faltan[faltan.len().saturating_sub(50)..])))?;
                // El texto hace falta para que la busqueda de este equipo los encuentre.
                let antes = self.al().ids_de(x.id).into_iter().collect::<HashSet<_>>();
                n += self.guardar_viejos(c, x.id, m)?;
                let nuevos: Vec<i64> = self.al().ids_de(x.id).into_iter().filter(|i| !antes.contains(i)).collect();
                nuevos.iter().for_each(|i| drop(self.traer_texto(c, *i, false)));
                self.cambio();
            }
        }
        self.aviso(if n > 0 { fmt("{}: llegaron {} mensajes más del servidor.", &[&c.direccion, &n]) } else { fmt("{}: el servidor no tiene más resultados.", &[&c.direccion]) }, false);
        Ok(())
    }

    // ----------------------------------------------------------------------------------- carpetas

    fn crear_carpeta(&self, c: &Cuenta, n: &str) -> Res<()> {
        let n = n.trim().trim_matches('/');
        if n.is_empty() || n.chars().any(char::is_control) {
            return Err(tr("Ese nombre no sirve para una carpeta.").into());
        }
        if c.con.protocolo == Protocolo::Jmap {
            let (padre, n) = n.rsplit_once('/').unwrap_or(("", n));
            let p = self.al().carpetas().into_iter().find(|x| x.cuenta == c.id && x.nombre == padre).map(|x| x.remoto);
            self.jmap(c)?.crear_carpeta(n, p.as_deref())?;
        } else {
            let raiz = self.raiz(c);
            self.con_imap(c, |i| {
                let s = i.separador()?;
                i.crear_carpeta(&super::imap::a_utf7(&format!("{raiz}{}", n.replace('/', &s))))
            })?;
        }
        self.pedir(c.id, Orden::Sincronizar { completa: true });
        Ok(())
    }
    /// Algunos servidores (Dovecot antiguo, Courier) solo aceptan carpetas dentro de INBOX.
    fn raiz(&self, c: &Cuenta) -> String {
        let v: Vec<Carpeta> = self.al().carpetas().into_iter().filter(|x| x.cuenta == c.id && x.tipo != Tipo::Entrada).collect();
        match v.first().and_then(|x| x.remoto.get(..6)) {
            Some(p) if p.to_uppercase().starts_with("INBOX") && v.iter().all(|x| x.remoto.starts_with(p)) => p.into(),
            _ => String::new(),
        }
    }
    fn renombrar_carpeta(&self, c: &Cuenta, f: i64, n: &str) -> Res<()> {
        let x = self.al().carpeta(f).filter(|x| x.tipo == Tipo::Otra).ok_or_else(|| tr("Esa carpeta es del sistema y no se puede cambiar.").to_string())?;
        let n = n.trim().replace('/', "-");
        if n.is_empty() || n.chars().any(char::is_control) {
            return Err(tr("Ese nombre no sirve para una carpeta.").into());
        }
        if c.con.protocolo == Protocolo::Jmap {
            self.jmap(c)?.renombrar_carpeta(&x.remoto, &n)?;
        } else {
            let nuevo = self.con_imap(c, |i| {
                let s = i.separador()?;
                let n = super::imap::a_utf7(&n);
                let nuevo = x.remoto.rsplit_once(&s).map_or(n.clone(), |(p, _)| format!("{p}{s}{n}"));
                i.renombrar_carpeta(&x.remoto, &nuevo).map(|_| nuevo)
            })?;
            // Es la misma carpeta: sus mensajes no se vuelven a bajar.
            self.al().renombrada(f, &nuevo)?;
        }
        self.pedir(c.id, Orden::Sincronizar { completa: true });
        Ok(())
    }
    fn borrar_carpeta(&self, c: &Cuenta, f: i64) -> Res<()> {
        let x = self.al().carpeta(f).filter(|x| x.tipo == Tipo::Otra).ok_or_else(|| tr("Esa carpeta es del sistema y no se puede cambiar.").to_string())?;
        if c.con.protocolo == Protocolo::Jmap {
            self.jmap(c)?.borrar_carpeta(&x.remoto)?;
        } else {
            // Solo vacia: borrar una carpeta con correos los borraria tambien del servidor.
            let total = self.con_imap(c, |i| i.abrir(&x.remoto, false))?.total;
            if total > 0 {
                return Err(fmt("«{}» todavía tiene {} mensajes en el servidor. Muévelos antes de borrarla.", &[&x.nombre, &total]));
            }
            self.con_imap(c, |i| i.borrar_carpeta(&x.remoto))?;
        }
        self.pedir(c.id, Orden::Sincronizar { completa: true });
        Ok(())
    }

    // ---------------------------------------------------------------------------------- archivos

    fn entrante(&self, c: &Cuenta, m: &Mensaje, categoria: Option<Categoria>, bytes: u64) -> Entrante {
        let propia = || self.al().carpeta(m.carpeta).map_or(Categoria::Personalizadas, |x| x.tipo.categoria());
        Entrante { espacio: c.espacio, cuenta: c.id, carpeta: m.carpeta, categoria: categoria.unwrap_or_else(propia), bytes }
    }

    /// Revisa los limites y, si la persona lo dejo en automatico, limpia lo menos usado para que quepa.
    fn hacer_lugar(&self, e: &Entrante) -> Result<(), Rechazo> {
        let mirar = || {
            let al = self.al();
            let mut reglas = al.reglas();
            // Sin ningun limite puesto basta con el disco: sumar usos en cada mensaje cuesta.
            let libres = reglas.global.is_none() && reglas.cuentas.is_empty() && reglas.espacios.is_empty() && reglas.general.values().chain(reglas.propias.iter().map(|p| &p.politica)).all(|p| p.max_bytes.is_none() && p.max_items.is_none());
            let mut usos = if libres { Vec::new() } else { al.usos() };
            usos.extend(llave(&self.reservas).iter().map(|r| Uso { espacio: r.1.espacio, cuenta: r.1.cuenta, carpeta: r.1.carpeta, categoria: r.1.categoria, bytes: r.1.bytes, items: 1 }));
            if e.categoria.de_mensajes() || e.categoria == Categoria::Cache {
                // Un texto no es un mensaje mas (ya se conto), ni un adjunto.
                reglas.general.values_mut().chain(reglas.propias.iter_mut().map(|p| &mut p.politica)).for_each(|p| {
                    p.max_items = None;
                    p.max_adjunto = None;
                });
            }
            let r = cabe(e, &usos, &reglas, al.cuentas().len(), disco(&al.dir).0);
            (r, reglas)
        };
        let (r, reglas) = mirar();
        let Err(x) = r else { return Ok(()) };
        if matches!(x, Rechazo::Adjunto { .. } | Rechazo::Disco { .. }) || !reglas.general.values().chain(reglas.propias.iter().map(|p| &p.politica)).any(|p| p.limpieza == Limpieza::Automatica) {
            return Err(x);
        }
        let _ = self.limpiar(true, false, Some(e));
        mirar().0
    }

    /// Los bytes de un adjunto: de este equipo o del servidor.
    pub(super) fn bytes_adjunto(&self, c: &Cuenta, id: i64, como: &Como) -> Res<(Adjunto, Vec<u8>)> {
        let (a, m) = {
            let al = self.al();
            let a = al.adjunto(id).ok_or_else(|| tr("Ese adjunto ya no está.").to_string())?;
            let m = al.mensaje(a.mensaje).ok_or("?")?;
            (a, m)
        };
        let guardado = a.archivo.as_ref().and_then(|n| self.al().ruta(n)).and_then(|r| std::fs::read(r).ok());
        let datos = match guardado {
            Some(d) => d,
            None => match self.traer_adjunto(c, &a, &m, como) {
                Ok(d) => d,
                Err(e) => {
                    self.al().motivo(id, &e);
                    return Err(format!("{}: {e}", a.nombre));
                }
            },
        };
        Ok((a, datos))
    }
    fn adjunto(&self, c: &Cuenta, id: i64, como: &Como) -> Res<()> {
        let (a, datos) = self.bytes_adjunto(c, id, como)?;
        match como {
            Como::Guardar => {}
            Como::Abrir => {
                if mime::peligroso(&a.nombre) {
                    return Err(fmt("«{}» puede ejecutar programas. Mail no lo abre; si confías en quien lo mandó, guárdalo y ábrelo tú.", &[&a.nombre]));
                }
                self.al().tocar_adjunto(id);
                let r = self.al().temporal(c.id, a.mensaje, &a.nombre, &datos)?;
                crate::abrir(&r.to_string_lossy(), "");
            }
            Como::Enviar(d) => {
                self.al().tocar_adjunto(id);
                let r = self.al().temporal(c.id, a.mensaje, &a.nombre, &datos)?;
                if !crate::enviar::enviar(*d, &crate::enviar::Paquete::archivos(vec![r])) {
                    return Err(tr("No se pudo enviar. Revisa que Vantel esté abierto.").into());
                }
            }
            Como::Descargas => {
                self.al().a_descargas(id);
                self.aviso(fmt("«{}» quedó en Descargas de Mail.", &[&a.nombre]), false);
            }
            Como::Exportar(d) => {
                std::fs::write(d, &datos).map_err(|_| fmt("No se pudo guardar en «{}».", &[&d.display()]))?;
                super::almacen::marcar_de_internet(d);
                self.aviso(fmt("Guardado en {}", &[&d.display()]), false);
            }
        }
        Ok(())
    }

    fn traer_adjunto(&self, c: &Cuenta, a: &Adjunto, m: &Mensaje, como: &Como) -> Res<Vec<u8>> {
        let bajar = || -> Res<Vec<u8>> {
            let b = self.bytes_remotos(c, m.id, &a.parte)?;
            Ok(if c.con.protocolo == Protocolo::Jmap { b } else { mime::bytes_parte(&a.codif, &b) })
        };
        if a.tam > MAX_BLOQUE as u64 / 4 * 3 {
            return Err(fmt("El archivo pesa más de {}, el máximo permitido.", &[&tamano(MAX_BLOQUE as u64 / 4 * 3)]));
        }
        if let Como::Exportar(d) = como {
            // Va a una carpeta de la persona: no ocupa los limites de Mail, solo el disco.
            let libre = disco(d.parent().unwrap_or(d)).0;
            if libre < a.tam + RESERVA_DISCO {
                return Err(texto_rechazo(&Rechazo::Disco { libre }));
            }
            return bajar();
        }
        let e = self.entrante(c, m, Some(if *como == Como::Descargas { Categoria::Descargas } else { Categoria::Adjuntos }), a.tam);
        // La carpeta del mensaje tambien puede tener su maximo por adjunto.
        let de_carpeta = self.entrante(c, m, None, 0).categoria;
        if let Some(max) = self.al().reglas().politica(c.id, m.carpeta, de_carpeta).max_adjunto.filter(|x| a.tam > *x) {
            return Err(texto_rechazo(&Rechazo::Adjunto { max }));
        }
        self.hacer_lugar(&e).map_err(|r| texto_rechazo(&r))?;
        let n = self.num.fetch_add(1, Relaxed);
        llave(&self.reservas).push((n, e));
        let r = bajar();
        llave(&self.reservas).retain(|x| x.0 != n);
        let d = r?;
        // El tamaño anunciado es aproximado (o mentira): se revisa el de verdad.
        if d.len() as u64 > a.tam {
            self.hacer_lugar(&Entrante { bytes: d.len() as u64, ..e }).map_err(|r| texto_rechazo(&r))?;
        }
        self.al().guardar_adjunto(a.id, &d, *como == Como::Descargas)?;
        Ok(d)
    }

    // ---------------------------------------------------------------------------- almacenamiento

    fn hacer_local(&self, o: &Orden) -> Res<()> {
        match o {
            Orden::Medir => self.medir(),
            Orden::Tareas => {
                if !self.mudo.load(Relaxed) {
                    avisos::programar_tareas(&self.al());
                }
            }
            Orden::Previa { irrecuperables } => {
                let p = self.previa(*irrecuperables)?;
                self.estado().previa = Some(p);
            }
            Orden::Limpiar { irrecuperables } => {
                let b = self.limpiar(false, *irrecuperables, None)?;
                self.liberado(b);
            }
            Orden::Vaciar(c) => {
                let ab = llave(&self.abiertos).clone();
                let mut al = self.al();
                let el = al.elementos(&ab)?;
                // Vaciar una carpeta de mensajes quita el contenido y deja la lista.
                let v: Vec<&Elemento> = el.iter().filter(|e| e.categoria == *c && e.proteccion.is_none() && e.recuperable && e.clase != Clase::Ficha).collect();
                let b = al.limpiar(&v, &ab)?;
                drop(al);
                self.liberado(b);
            }
            Orden::Mantenimiento => {
                let (reglas, d) = {
                    let al = self.al();
                    al.medir();
                    (al.reglas(), disco(&al.dir))
                };
                if reglas.modo == Modo::Automatico {
                    // Se vuelve a ajustar al espacio y al uso de ahora.
                    let mut r = reglas;
                    recomendar(&self.al().senales(d), Limpieza::Automatica).aplicar(&mut r);
                    self.al().guardar_reglas(&r)?;
                }
                self.limpiar(true, false, None)?;
                let p = self.previa(false)?;
                self.estado().pendiente = p.bytes;
            }
            _ => {}
        }
        Ok(())
    }
    fn liberado(&self, b: u64) {
        let mut e = self.estado();
        e.previa = None;
        e.pendiente = 0;
        drop(e);
        self.aviso(if b > 0 { fmt("Se liberaron {}. En el servidor no se borró nada.", &[&tamano(b)]) } else { tr("No había nada que limpiar.").into() }, false);
        self.medir();
    }
    pub fn medir(&self) {
        let p = {
            let al = self.al();
            let d = disco(&al.dir);
            Panel { usos: al.usos(), libre: d.0, en_disco: al.en_disco(), recomendacion: Some(recomendar(&al.senales(d), Limpieza::Preguntar)) }
        };
        self.estado().panel = Some(p);
        self.repintar();
    }
    fn plan(al: &Almacen, reglas: &Reglas, el: &[Elemento], automatica: bool, irrec: bool, entra: Option<&Entrante>) -> Plan {
        planificar(el, &Contexto { reglas, ahora: ahora(), automatica, permitir_irrecuperable: irrec, cuentas: al.cuentas().len() }, entra)
    }
    pub fn previa(&self, irrec: bool) -> Res<Previa> {
        let ab = llave(&self.abiertos).clone();
        let al = self.al();
        let (reglas, el) = (al.reglas(), al.elementos(&ab)?);
        let p = Self::plan(&al, &reglas, &el, false, irrec, None);
        let mut r = Previa { bytes: p.bytes, protegidos: p.protegidos, irrecuperables: p.irrecuperables, ..Default::default() };
        for (i, _) in &p.quitar {
            let x = r.por_categoria.entry(el[*i].categoria).or_default();
            x.0 += 1;
            x.1 += el[*i].bytes;
        }
        Ok(r)
    }
    /// Limpia segun las reglas. Solo copias locales: de aqui no sale ninguna orden al servidor.
    pub fn limpiar(&self, automatica: bool, irrec: bool, entra: Option<&Entrante>) -> Res<u64> {
        let ab = llave(&self.abiertos).clone();
        let mut al = self.al();
        let (reglas, el) = (al.reglas(), al.elementos(&ab)?);
        let p = Self::plan(&al, &reglas, &el, automatica, irrec, entra);
        if p.quitar.is_empty() {
            return Ok(0);
        }
        let v: Vec<&Elemento> = p.quitar.iter().map(|q| &el[q.0]).collect();
        al.limpiar(&v, &ab)
    }
    pub fn guardar_reglas(&self, r: &Reglas) {
        let hecho = self.al().guardar_reglas(r);
        if let Err(e) = hecho {
            self.aviso(e, true);
        }
        self.pedir(0, Orden::Medir);
    }

    // ----------------------------------------------------------------------------------- cuentas

    /// Averigua los servidores de una direccion sin trabar la ventana.
    pub fn averiguar(self: &Arc<Self>, correo: String) {
        let m = self.clone();
        self.estado().pidiendo.insert(('d', 0));
        std::thread::spawn(move || {
            let r = super::proveedores::buscar(&correo);
            let mut e = m.estado();
            e.pidiendo.remove(&('d', 0));
            e.hallada = Some((correo, r));
            drop(e);
            m.repintar();
        });
    }
    /// Prueba la cuenta y, si entra, la guarda y empieza a traer lo suyo.
    pub fn conectar(self: &Arc<Self>, mut c: Cuenta, mut s: Secreto) {
        let m = self.clone();
        self.estado().pidiendo.insert(('n', 0));
        std::thread::spawn(move || {
            let r = m.probar(&mut c, &mut s).and_then(|_| m.al().guardar_cuenta(&c, Some(&s)));
            if let Ok(id) = r {
                llave(&m.sesiones).retain(|k, _| k.0 != id);
                llave(&m.jmaps).remove(&id);
                llave(&m.turnos).remove(&id);
                m.al().estado_cuenta(id, "");
                m.pedir(id, Orden::Sincronizar { completa: true });
            }
            let mut e = m.estado();
            e.pidiendo.remove(&('n', 0));
            e.alta = Some(r);
            drop(e);
            m.cambio();
        });
    }
    fn probar(&self, c: &mut Cuenta, s: &mut Secreto) -> Res<()> {
        let otras = self.al().cuentas();
        if !smtp::direccion_valida(&c.direccion) {
            return Err(fmt("«{}» no es una dirección de correo.", &[&c.direccion]));
        }
        if otras.iter().any(|o| o.id != c.id && o.direccion.eq_ignore_ascii_case(&c.direccion)) {
            return Err(tr("Esa cuenta ya está conectada.").into());
        }
        if c.id == 0 {
            // Cada cuenta nueva con un tono que no se este usando.
            c.pref.color = (0..8).find(|k| otras.iter().all(|o| o.pref.color != *k)).unwrap_or(otras.len() as u8 % 8);
        }
        if c.con.protocolo == Protocolo::Jmap {
            return Jmap::conectar(&c.con.jmap, &c.con.usuario, &s.clave).map(|_| ());
        }
        if c.con.oauth {
            *s = oauth::iniciar(&oauth::cliente(&c.con).ok_or_else(|| sin_cliente(&c.con))?, &c.direccion)?;
        }
        let mut i = Imap::conectar(&c.con.imap)?;
        if c.con.oauth { i.entrar_oauth(&c.con.usuario, &s.acceso)? } else { i.entrar(&c.con.usuario, &s.clave)? }
        smtp::probar(&c.con.smtp, &entrada(c, s)).map_err(|e| fmt("La entrada funciona, pero la salida (SMTP) no: {}", &[&e]))
    }
    pub fn quitar_cuenta(&self, id: i64) {
        llave(&self.cola).v.retain(|x| x.0 != id);
        llave(&self.sesiones).retain(|k, _| k.0 != id);
        llave(&self.jmaps).remove(&id);
        let r = {
            let al = self.al();
            al.borrar_cuenta(id).and_then(|_| {
                let mut r = al.reglas();
                r.depurar(&al.cuentas().iter().map(|c| c.id).collect::<Vec<_>>(), &al.espacios().iter().map(|e| e.id).collect::<Vec<_>>());
                al.guardar_reglas(&r)
            })
        };
        if let Err(e) = r {
            self.aviso(e, true);
        }
        self.pedir(0, Orden::Tareas);
        self.cambio();
    }

    // ---------------------------------------------------------------------------------- acciones

    fn cuentas_de(&self, ids: &[i64]) -> HashSet<i64> {
        let al = self.al();
        ids.iter().filter_map(|i| al.mensaje(*i)).map(|m| m.cuenta).collect()
    }
    fn al_servidor(&self, ids: &[i64]) {
        for c in self.cuentas_de(ids) {
            self.pedir(c, Orden::Cola);
        }
        self.cambio();
    }
    /// Marca en este equipo al tiro y despues en el servidor. Fijar y pendiente son solo de aqui.
    pub fn marcar(&self, ids: &[i64], que: Marca, si: bool) {
        {
            let al = self.al();
            for i in ids {
                let _ = al.marcar(*i, que, si);
                let _ = match que {
                    Marca::Leido => al.pedir_marca(*i, "leido", "", si),
                    Marca::Importante => al.pedir_marca(*i, "importante", "", si),
                    _ => Ok(()),
                };
            }
        }
        if matches!(que, Marca::Leido | Marca::Importante) { self.al_servidor(ids) } else { self.cambio() }
    }
    /// Mueve a la carpeta de ese tipo de cada cuenta. Devuelve de donde salio cada uno, para deshacer.
    pub fn mover_a(&self, ids: &[i64], t: Tipo) -> Vec<(i64, i64)> {
        let v: Vec<(i64, Option<Carpeta>)> = {
            let al = self.al();
            ids.iter().filter_map(|i| al.mensaje(*i)).map(|m| (m.id, al.carpeta_tipo(m.cuenta, t))).collect()
        };
        if v.iter().any(|x| x.1.is_none()) {
            self.aviso(fmt("Esta cuenta no tiene una carpeta «{}».", &[&t.nombre()]), true);
        }
        self.mover(&v.into_iter().filter_map(|(m, c)| Some((m, c?.id))).collect::<Vec<_>>())
    }
    /// (mensaje, carpeta de destino) → (mensaje, carpeta de origen).
    pub fn mover(&self, v: &[(i64, i64)]) -> Vec<(i64, i64)> {
        let mut antes = Vec::new();
        let mut mal = None;
        {
            let al = self.al();
            for (m, d) in v {
                let Some(x) = al.mensaje(*m).filter(|x| x.carpeta != *d) else { continue };
                match al.pedir_mover(*m, *d) {
                    Ok(_) => antes.push((*m, x.carpeta)),
                    Err(e) => mal = Some(e),
                }
            }
        }
        if let Some(e) = mal {
            self.aviso(e, true);
        }
        self.al_servidor(&antes.iter().map(|x| x.0).collect::<Vec<_>>());
        antes
    }
    /// Eliminar del servidor: solo por orden expresa de la persona.
    pub fn eliminar(&self, ids: &[i64]) {
        let cuentas = self.cuentas_de(ids);
        for i in ids {
            let r = self.al().pedir_borrar(*i);
            if let Err(e) = r {
                self.aviso(e, true);
            }
        }
        for c in cuentas {
            self.pedir(c, Orden::Cola);
        }
        self.cambio();
    }
    pub fn etiquetar(&self, ids: &[i64], nombre: &str, si: bool) {
        {
            let al = self.al();
            for i in ids {
                let Some(c) = al.mensaje(*i).and_then(|m| al.cuenta(m.cuenta)) else { continue };
                let remota = match c.con.protocolo {
                    Protocolo::Jmap => super::imap::palabra(nombre).to_lowercase(),
                    _ if c.con.imap.host.ends_with("gmail.com") => nombre.to_string(),
                    _ => super::imap::palabra(nombre),
                };
                let _ = al.etiquetar(*i, nombre, si, Some(&remota));
            }
        }
        self.al_servidor(ids);
    }
    pub fn posponer(&self, ids: &[i64], hasta: i64) {
        {
            let al = self.al();
            ids.iter().for_each(|i| drop(al.posponer(*i, hasta)));
        }
        self.pedir(0, Orden::Tareas);
        self.cambio();
    }
    /// La persona pulso «Enviar». Queda anotado en la base antes que nada: aunque Mail se cierre en ese
    /// instante, el correo sale.
    pub fn pedir_envio(&self, cuenta: i64, id: i64, cuando: i64) {
        self.al().pedir_envio(id, cuando);
        self.pedir(cuenta, Orden::Programar(id, cuando));
        self.cambio();
    }
    pub fn recordar(&self, id: i64, cuando: i64) {
        let _ = self.al().recordar(id, cuando);
        self.pedir(0, Orden::Tareas);
        self.cambio();
    }
}

pub(super) fn entrada<'a>(c: &'a Cuenta, s: &'a Secreto) -> smtp::Entrada<'a> {
    if c.con.oauth { smtp::Entrada::OAuth(&c.con.usuario, &s.acceso) } else { smtp::Entrada::Clave(&c.con.usuario, &s.clave) }
}

fn quien(m: &Mensaje) -> &str {
    if m.de_nombre.is_empty() { &m.de_dir } else { &m.de_nombre }
}

fn sin_cliente(c: &Conexion) -> String {
    fmt("Falta el identificador de {}: esta versión de Vantel todavía no lo trae. Puedes poner el tuyo.", &[&c.emisor.nombre()])
}

/// Un nombre que no pise otro archivo: «informe (2).pdf».
fn libre(d: &Path, n: &str) -> PathBuf {
    let r = d.join(super::almacen::nombre_seguro(n));
    let (base, ext) = (r.file_stem().unwrap_or_default().to_string_lossy().into_owned(), r.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (1..).map(|k| if k == 1 { r.clone() } else { d.join(format!("{base} ({k}){ext}")) }).find(|p| !p.exists()).unwrap_or(r)
}

/// «4-Dec-2026», como lo pide IMAP.
pub fn fecha_imap(t: i64) -> String {
    const MES: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let f = local(t);
    format!("{}-{}-{}", f.2, MES[(f.1.clamp(1, 12) - 1) as usize], f.0)
}

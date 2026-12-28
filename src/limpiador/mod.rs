//! Vantel Cleaner (`vantel.exe --cleaner`): limpiar, quitar y poner al dia programas, ver que parte con
//! Windows, que ocupa el disco y apagar lo que Windows trae de mas.
//!
//! Reune tres apps de antes (Desinstalador, Actualizador y Espacio), que ahora son paginas suyas.
//!
//! Todo lleva un color y su texto: verde, recomendado; naranjo, con cuidado; rojo, mejor no tocar. Lo
//! que no es verde dice que se pierde, ahi mismo y otra vez antes de hacerlo.

pub mod admin;
pub mod ajustes_win;
mod apps_win;
pub mod arranque;
pub mod limpieza;
mod memoria;
mod navegadores;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use egui::{Align, Color32, Layout, RichText, Sense, Vec2};
use serde::{Deserialize, Serialize};

use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};
use crate::kit;
use admin::Fin;
use ajustes_win::{self as aj, Estado};
use limpieza::{Avance, Categoria, Edad, Hallazgo, Unidad};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Nivel {
    Verde,
    Naranja,
    Rojo,
}

impl Nivel {
    pub const TODOS: [Nivel; 3] = [Nivel::Verde, Nivel::Naranja, Nivel::Rojo];
    fn texto(self) -> &'static str {
        match self {
            Nivel::Verde => tr("Recomendado"),
            Nivel::Naranja => tr("Con cuidado"),
            Nivel::Rojo => tr("Mejor no tocar"),
        }
    }
    fn color(self) -> Color32 {
        use crate::tema::Estado as E;
        crate::ajustes::c32(crate::tema::estado(match self {
            Nivel::Verde => E::Bien,
            Nivel::Naranja => E::Alerta,
            Nivel::Rojo => E::Peligro,
        }))
    }
}

/// Abre Cleaner (o trae el que ya esta abierto). `pagina`: "programas", "actualizaciones"…
pub(crate) fn abrir(pagina: &str) {
    let p = std::ffi::OsString::from(pagina);
    crate::asociaciones::lanzar("--cleaner", if pagina.is_empty() { &[] } else { std::slice::from_ref(&p) }.iter().map(|x| x.as_os_str()).collect::<Vec<_>>().as_slice());
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pagina {
    Limpieza,
    Instalados,
    Actualizaciones,
    Arranque,
    Uso,
    Duplicados,
    Windows,
    Apps,
}

impl Pagina {
    /// De lo que se escribio en la linea de ordenes. Las banderas de las apps de antes siguen sirviendo.
    fn de(t: &str) -> Option<Self> {
        Some(match t {
            "limpieza" => Pagina::Limpieza,
            "programas" | "--desinstalador" => Pagina::Instalados,
            "actualizaciones" | "--actualizador" => Pagina::Actualizaciones,
            "arranque" => Pagina::Arranque,
            "uso" | "--espacio" => Pagina::Uso,
            "duplicados" | "--duplicados" => Pagina::Duplicados,
            "windows" => Pagina::Windows,
            "apps" => Pagina::Apps,
            _ => return None,
        })
    }
}

/// Lo que la persona dejo elegido la ultima vez.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Guardado {
    /// Lo que cambio respecto de lo recomendado: marcado a mano y desmarcado a mano.
    mas: Vec<String>,
    menos: Vec<String>,
    edad: usize,
    modo: usize,
    cuanto: u32,
    unidad: usize,
}

impl Default for Guardado {
    fn default() -> Self {
        // De fabrica, lo de hace mas de un dia: lo de hoy puede estar usandose.
        Self { mas: Vec::new(), menos: Vec::new(), edad: 1, modo: 0, cuanto: 2, unidad: 3 }
    }
}

fn archivo() -> PathBuf {
    crate::config::carpeta().join("cleaner-opciones.json")
}

const EDADES: [(Edad, &str); 5] = [(Edad::Todo, "Todo"), (Edad::MasDe(1, Unidad::Dias), "Más de 1 día"), (Edad::MasDe(1, Unidad::Semanas), "Más de 1 semana"), (Edad::MasDe(1, Unidad::Meses), "Más de 1 mes"), (Edad::MasDe(1, Unidad::Anios), "Más de 1 año")];

/// Un trabajo en su hilo; la ventana solo mira.
#[derive(Default)]
struct Trabajo {
    avance: Avance,
    actual: Mutex<String>,
    medidas: Mutex<Vec<(String, Hallazgo)>>,
    limpiando: bool,
    listo: AtomicBool,
    /// Que paso con lo que pide permiso.
    admin: Mutex<Option<Fin>>,
}

type Buzon<T> = Arc<Mutex<Option<T>>>;

fn en_hilo<T: Send + 'static>(b: &Buzon<T>, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
    let (b, c) = (b.clone(), ctx.clone());
    std::thread::spawn(move || {
        let v = f();
        *b.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
        c.request_repaint();
    });
}

fn sacar<T>(b: &Buzon<T>) -> Option<T> {
    b.lock().unwrap_or_else(|e| e.into_inner()).take()
}

enum Dialogo {
    Limpiar,
    Windows,
    QuitarApps,
    Memoria,
}

pub(crate) struct App {
    pagina: Pagina,
    pedidos: crate::medios::Buzon<String>,
    dialogo: Option<Dialogo>,
    entiendo: bool,
    aviso: Option<String>,
    // Limpieza
    cats: Vec<Categoria>,
    marcadas: HashSet<String>,
    abiertas: HashSet<String>,
    medidas: HashMap<String, Hallazgo>,
    /// Con que antiguedad se midio: si se cambia, hay que medir de nuevo.
    medido_con: Option<Edad>,
    trabajo: Option<Arc<Trabajo>>,
    corriendo: HashSet<&'static str>,
    mirado: Option<std::time::Instant>,
    g: Guardado,
    entre: ((i32, u32, u32), (i32, u32, u32)),
    memoria: Buzon<(usize, u64)>,
    liberando: bool,
    // Paginas de las apps de antes, recien al entrar.
    prog: Option<crate::desinstalador::App>,
    act: Option<crate::actualizador::App>,
    esp: Option<crate::espacio::App>,
    ruta: Option<PathBuf>,
    // Al iniciar
    arranque: Option<Vec<arranque::Programa>>,
    b_arranque: Buzon<Vec<arranque::Programa>>,
    b_cambio: Buzon<(usize, bool, Fin)>,
    // Windows
    estados: HashMap<&'static str, Estado>,
    b_estados: Buzon<HashMap<&'static str, Estado>>,
    pendientes: HashMap<&'static str, bool>,
    punto: bool,
    b_aplicar: Buzon<(usize, Fin)>,
    aplicando: bool,
    // Apps de Windows
    apps: Option<Vec<apps_win::AppWin>>,
    b_apps: Buzon<Vec<apps_win::AppWin>>,
    apps_sel: HashSet<String>,
    b_quitar: Buzon<(usize, Vec<String>)>,
}

pub fn ejecutar() {
    let _ = crate::config::cargar();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pedido: Vec<String> = args.iter().filter(|a| *a != "--cleaner" && (Pagina::de(a).is_some() || std::path::Path::new(a).is_dir())).cloned().collect();
    if !kit::unica("cleaner", &pedido) {
        return;
    }
    kit::abrir(tr("Vantel Cleaner"), include_bytes!("../../assets/logo/apps/rgba/vantel-cleaner-96.rgba"), [1180.0, 760.0], [820.0, 520.0], move |ctx| {
        let mut a = App::nueva();
        kit::vigilar("cleaner", ctx, a.pedidos.clone());
        a.cats = limpieza::catalogo();
        a.marcar_guardado();
        pedido.into_iter().for_each(|p| a.pedir(p));
        a
    });
}

impl App {
    fn nueva() -> Self {
        let hoy = {
            let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
        };
        App {
            pagina: Pagina::Limpieza, pedidos: Default::default(), dialogo: None, entiendo: false, aviso: None,
            cats: Vec::new(), marcadas: HashSet::new(), abiertas: HashSet::new(), medidas: HashMap::new(), medido_con: None, trabajo: None, corriendo: HashSet::new(), mirado: None,
            g: std::fs::read(archivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(),
            entre: ((hoy.0 - 1, hoy.1, hoy.2.min(28)), hoy), memoria: Buzon::default(), liberando: false,
            prog: None, act: None, esp: None, ruta: None,
            arranque: None, b_arranque: Buzon::default(), b_cambio: Buzon::default(),
            estados: HashMap::new(), b_estados: Buzon::default(), pendientes: HashMap::new(), punto: true, b_aplicar: Buzon::default(), aplicando: false,
            apps: None, b_apps: Buzon::default(), apps_sel: HashSet::new(), b_quitar: Buzon::default(),
        }
    }

    fn pedir(&mut self, t: String) {
        if let Some(p) = Pagina::de(&t) {
            // «--espacio --duplicados»: gana la segunda.
            self.pagina = p;
        } else if std::path::Path::new(&t).is_dir() {
            match &mut self.esp {
                Some(e) => e.abrir_en(PathBuf::from(t)),
                None => self.ruta = Some(PathBuf::from(t)),
            }
        }
    }

    fn marcar_guardado(&mut self) {
        let g = &self.g;
        self.marcadas = self.cats.iter().filter(|c| if c.nivel == Nivel::Verde { !g.menos.contains(&c.id) } else { g.mas.contains(&c.id) }).map(|c| c.id.clone()).collect();
    }

    fn guardar(&mut self) {
        let en = |v: &HashSet<String>, id: &String| v.contains(id);
        self.g.mas = self.cats.iter().filter(|c| c.nivel != Nivel::Verde && en(&self.marcadas, &c.id)).map(|c| c.id.clone()).collect();
        self.g.menos = self.cats.iter().filter(|c| c.nivel == Nivel::Verde && !en(&self.marcadas, &c.id)).map(|c| c.id.clone()).collect();
        if let Ok(b) = serde_json::to_vec(&self.g) {
            let _ = crate::config::escribir_entero(&archivo(), &b);
        }
    }

    fn edad(&self) -> Edad {
        if let Some(e) = EDADES.get(self.g.edad) {
            return e.0;
        }
        let u = Unidad::TODAS[self.g.unidad.min(5)].0;
        match self.g.modo {
            0 => Edad::MasDe(self.g.cuanto, u),
            1 => Edad::Ultimos(self.g.cuanto, u),
            _ => Edad::Entre(self.entre.0, self.entre.1),
        }
    }

    fn abierto(&self, c: &Categoria) -> bool {
        c.cerrado.as_ref().is_some_and(|x| self.corriendo.contains(x.1))
    }

    /// Lo marcado que se puede limpiar ahora.
    fn elegidas(&self) -> Vec<Categoria> {
        self.cats.iter().filter(|c| self.marcadas.contains(&c.id) && !self.abierto(c)).cloned().collect()
    }

    fn medir(&mut self, ctx: &egui::Context) {
        let edad = self.edad();
        let rango = edad.rango(limpieza::ahora());
        self.medidas.clear();
        self.medido_con = Some(edad);
        let (l, c) = (self.elegidas(), ctx.clone());
        let t = Arc::new(Trabajo::default());
        t.avance.total.store(l.len() as u64, Ordering::Relaxed);
        self.trabajo = Some(t.clone());
        std::thread::spawn(move || {
            for x in l {
                *t.actual.lock().unwrap() = x.nombre.clone();
                let h = limpieza::medir(&x, rango, &t.avance.parar);
                t.medidas.lock().unwrap().push((x.id, h));
                t.avance.hechos.fetch_add(1, Ordering::Relaxed);
                c.request_repaint();
            }
            t.listo.store(true, Ordering::Release);
            c.request_repaint();
        });
    }

    fn limpiar(&mut self, ctx: &egui::Context) {
        let Some(edad) = self.medido_con else { return };
        let rango = edad.rango(limpieza::ahora());
        let l: Vec<(Categoria, Hallazgo)> = self.elegidas().into_iter().filter_map(|c| self.medidas.remove(&c.id).map(|h| (c, h))).collect();
        let c = ctx.clone();
        let t = Arc::new(Trabajo { limpiando: true, ..Default::default() });
        t.avance.total.store(l.iter().filter(|x| !x.0.admin).map(|x| (x.1.archivos.len() as u64).max(1)).sum(), Ordering::Relaxed);
        self.trabajo = Some(t.clone());
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            // Primero lo que pide permiso: la pregunta de Windows sale al tiro y no a mitad de camino.
            let ids: Vec<&str> = l.iter().filter(|x| x.0.admin).map(|x| x.0.id.as_str()).collect();
            if !ids.is_empty() {
                *t.actual.lock().unwrap() = tr("Esperando tu permiso…").into();
                c.request_repaint();
                let f = admin::pedir(&admin::orden_limpiar(&ids, rango));
                if let Fin::Bien(b) = f {
                    t.avance.libres.fetch_add(b, Ordering::Relaxed);
                }
                *t.admin.lock().unwrap() = Some(f);
            }
            for (x, h) in l.iter().filter(|x| !x.0.admin) {
                if t.avance.parar.load(Ordering::Relaxed) {
                    break;
                }
                *t.actual.lock().unwrap() = x.nombre.clone();
                limpieza::limpiar(x, h, rango, &t.avance);
            }
            t.listo.store(true, Ordering::Release);
            c.request_repaint();
        });
    }

    /// Lo que dejaron los hilos.
    fn recoger(&mut self, ctx: &egui::Context) {
        let pedidos: Vec<String> = std::mem::take(&mut *self.pedidos.lock().unwrap_or_else(|e| e.into_inner()));
        pedidos.into_iter().for_each(|p| self.pedir(p));
        // Que programas estan abiertos: cada dos segundos, y solo en esta pagina.
        if self.pagina == Pagina::Limpieza && self.mirado.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.mirado = Some(std::time::Instant::now());
            let exes: HashSet<&'static str> = self.cats.iter().filter_map(|c| c.cerrado.as_ref().map(|x| x.1)).collect();
            self.corriendo = exes.into_iter().filter(|e| limpieza::corriendo(e)).collect();
        }
        if let Some(t) = self.trabajo.clone() {
            self.medidas.extend(t.medidas.lock().unwrap().drain(..));
            if t.listo.load(Ordering::Acquire) {
                self.trabajo = None;
                if t.limpiando {
                    let (libres, saltados) = (t.avance.libres.load(Ordering::Relaxed), t.avance.saltados.load(Ordering::Relaxed));
                    let mut m = fmt("Listo: se liberaron {}.", &[&tamano(libres)]);
                    if saltados > 0 {
                        m += &format!(" {}", fmt("{} archivos estaban en uso y se quedaron.", &[&saltados]));
                    }
                    if matches!(*t.admin.lock().unwrap(), Some(Fin::Cancelado)) {
                        m += &format!(" {}", tr("Lo de Windows quedó igual porque no diste permiso."));
                    }
                    self.aviso = Some(m);
                    self.medido_con = None;
                    self.medidas.clear();
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        if let Some((_, b)) = sacar(&self.memoria) {
            self.liberando = false;
            self.aviso = Some(fmt("La memoria en uso bajó {}. Va a volver a subir a medida que uses tus programas.", &[&tamano(b)]));
        }
        if let Some(v) = sacar(&self.b_arranque) {
            self.arranque = Some(v);
        }
        if let Some((i, on, f)) = sacar(&self.b_cambio) {
            match (f, self.arranque.as_mut().and_then(|v| v.get_mut(i))) {
                (Fin::Bien(_), Some(p)) => p.activo = on,
                (Fin::Cancelado, _) => self.aviso = Some(tr("Quedó igual: hace falta tu permiso para cambiarlo.").into()),
                _ => self.aviso = Some(tr("Windows no dejó cambiarlo.").into()),
            }
        }
        if let Some(e) = sacar(&self.b_estados) {
            self.estados = e;
        }
        if let Some((n, f)) = sacar(&self.b_aplicar) {
            self.aplicando = false;
            self.pendientes.clear();
            self.estados.clear();
            self.aviso = Some(match f {
                Fin::Bien(_) => fmt("{} cambios aplicados. Algunos se notan recién al reiniciar.", &[&n]),
                Fin::Cancelado => tr("Se aplicó solo lo que no pide permiso.").into(),
                _ => tr("Windows no dejó cambiar todo. Lo que falta sigue como estaba.").into(),
            });
        }
        if let Some(v) = sacar(&self.b_apps) {
            self.apps = Some(v);
        }
        if let Some((n, malas)) = sacar(&self.b_quitar) {
            self.aplicando = false;
            self.apps = None;
            self.apps_sel.clear();
            self.aviso = Some(if malas.is_empty() { fmt("{} apps quitadas.", &[&n]) } else { fmt("{} apps quitadas. Windows no dejó quitar: {}.", &[&n, &malas.join(", ")]) });
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        let ancho = ui.available_width() > 80.0;
        let mut ir = None;
        let titulo = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(10.0);
            if ancho {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    kit::rotulo(ui, t);
                });
            }
        };
        let actual = self.pagina;
        let mut fila = |ui: &mut egui::Ui, p: Pagina, i: &str, t: &str, n: Option<usize>| {
            if kit::entrada(ui, i, t, n, actual == p).clicked() {
                ir = Some(p);
            }
        };
        fila(ui, Pagina::Limpieza, "hoja", tr("Limpieza"), None);
        titulo(ui, tr("Programas"));
        fila(ui, Pagina::Instalados, "cuadricula", tr("Instalados"), None);
        fila(ui, Pagina::Actualizaciones, "subida", tr("Actualizaciones"), self.act.as_ref().map(|_| crate::actualizador::App::cuantas()));
        fila(ui, Pagina::Arranque, "cohete", tr("Al prender el equipo"), None);
        titulo(ui, tr("Espacio"));
        fila(ui, Pagina::Uso, "disco", tr("Uso del disco"), None);
        fila(ui, Pagina::Duplicados, "documento", tr("Duplicados"), None);
        titulo(ui, tr("Windows"));
        fila(ui, Pagina::Windows, "deslizadores", tr("Privacidad y servicios"), None);
        fila(ui, Pagina::Apps, "basura", tr("Apps de Windows"), None);
        if let Some(p) = ir {
            self.pagina = p;
            self.aviso = None;
        }
        if let (Pagina::Uso | Pagina::Duplicados, Some(e)) = (self.pagina, self.esp.as_mut()) {
            e.lateral(ui);
        }
    }

    fn cuerpo(&mut self, ui: &mut egui::Ui) {
        match self.pagina {
            Pagina::Limpieza => self.p_limpieza(ui),
            Pagina::Instalados => self.prog.get_or_insert_with(crate::desinstalador::App::nueva).pagina(ui),
            Pagina::Actualizaciones => self.act.get_or_insert_with(crate::actualizador::App::nueva).pagina(ui),
            Pagina::Arranque => self.p_arranque(ui),
            Pagina::Uso | Pagina::Duplicados => {
                let p = if self.pagina == Pagina::Uso { crate::espacio::Pest::Uso } else { crate::espacio::Pest::Duplicados };
                let ruta = self.ruta.take();
                let e = self.esp.get_or_insert_with(|| crate::espacio::App::nueva(ruta, p));
                e.ver(p);
                e.pagina(ui);
            }
            Pagina::Windows => self.p_windows(ui),
            Pagina::Apps => self.p_apps(ui),
        }
    }

    // ----------------------------------------------------------------------------------- Limpieza

    fn p_limpieza(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let trabajando = self.trabajo.is_some();
        let edad = self.edad();
        let medido = self.medido_con == Some(edad) && !trabajando;
        let total: u64 = self.elegidas().iter().filter_map(|c| self.medidas.get(&c.id)).map(|h| h.tam).sum();
        let hay = self.elegidas().iter().any(|c| c.admin || matches!(c.fuente, limpieza::Que::Dns) || self.medidas.get(&c.id).is_some_and(|h| !h.vacio()));
        kit::cabecera(ui, tr("Limpieza"), tr("Marca qué limpiar y de qué fechas. Primero se mide; nada se borra hasta que tú lo digas."), |ui| {
            if trabajando {
                if kit::secundario(ui, tr("Detener"), true) {
                    if let Some(t) = &self.trabajo {
                        t.avance.parar.store(true, Ordering::Relaxed);
                    }
                }
            } else if medido {
                if kit::primario(ui, &fmt("Limpiar {}", &[&tamano(total)]), hay) {
                    if self.elegidas().iter().any(|c| c.nivel != Nivel::Verde) {
                        self.entiendo = false;
                        self.dialogo = Some(Dialogo::Limpiar);
                    } else {
                        self.limpiar(&ctx);
                    }
                }
                if kit::secundario(ui, tr("Medir de nuevo"), true) {
                    self.medir(&ctx);
                }
            } else if kit::primario(ui, tr("Medir"), !self.marcadas.is_empty()) {
                self.medir(&ctx);
            }
        });
        self.avisos(ui);
        ui.add_enabled_ui(!trabajando, |ui| self.antiguedad(ui));
        if let Some(t) = self.trabajo.clone() {
            ui.add_space(6.0);
            let (h, n) = (t.avance.hechos.load(Ordering::Relaxed), t.avance.total.load(Ordering::Relaxed).max(1));
            ui.horizontal(|ui| {
                ui.spinner();
                let q = t.actual.lock().unwrap().clone();
                ui.label(if t.limpiando { fmt("Limpiando: {}", &[&q]) } else { fmt("Midiendo: {}", &[&q]) });
            });
            kit::avance(ui, Some(h as f32 / n as f32), kit::acento());
        }
        ui.add_space(8.0);
        self.leyenda(ui, true);
        ui.add_space(4.0);
        let mut cambio = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut grupos: Vec<String> = Vec::new();
            for c in &self.cats {
                if !grupos.contains(&c.grupo) {
                    grupos.push(c.grupo.clone());
                }
            }
            for g in grupos {
                ui.add_space(6.0);
                kit::rotulo(ui, &g);
                kit::caja(ui, |ui| {
                    let filas: Vec<Categoria> = self.cats.iter().filter(|c| c.grupo == g).cloned().collect();
                    for (i, c) in filas.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        cambio |= self.fila_cat(ui, c, trabajando);
                    }
                });
            }
            ui.add_space(6.0);
            kit::rotulo(ui, tr("Memoria"));
            self.tarjeta_memoria(ui);
            ui.add_space(8.0);
        });
        if cambio {
            self.guardar();
        }
    }

    fn antiguedad(&mut self, ui: &mut egui::Ui) {
        let mut n = self.g.edad.min(EDADES.len());
        let ops: Vec<(usize, &str)> = EDADES.iter().enumerate().map(|(i, e)| (i, tr(e.1))).chain([(EDADES.len(), tr("Elegir…"))]).collect();
        let mut cambio = kit::segmentos(ui, &mut n, &ops);
        self.g.edad = n;
        if n == EDADES.len() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                cambio |= kit::segmentos_de(ui, &mut self.g.modo, &[(0, tr("De hace más de")), (1, tr("De los últimos")), (2, tr("Entre dos fechas"))], 420.0);
                ui.add_space(8.0);
                if self.g.modo < 2 {
                    cambio |= ui.add(egui::DragValue::new(&mut self.g.cuanto).range(1..=9999).speed(0.2)).changed();
                    egui::ComboBox::from_id_salt("unidad").selected_text(tr(Unidad::TODAS[self.g.unidad.min(5)].1)).show_ui(ui, |ui| {
                        for (i, u) in Unidad::TODAS.iter().enumerate() {
                            cambio |= ui.selectable_value(&mut self.g.unidad, i, tr(u.1)).changed();
                        }
                    });
                } else {
                    let dia = |ui: &mut egui::Ui, d: &mut (i32, u32, u32)| {
                        ui.add(egui::DragValue::new(&mut d.2).range(1..=dias_del_mes(d.0, d.1)).speed(0.1));
                        ui.label("/");
                        ui.add(egui::DragValue::new(&mut d.1).range(1..=12).speed(0.05));
                        ui.label("/");
                        ui.add(egui::DragValue::new(&mut d.0).range(1990..=2100).speed(0.05).custom_formatter(|v, _| format!("{v:.0}")));
                        d.2 = d.2.min(dias_del_mes(d.0, d.1));
                    };
                    dia(ui, &mut self.entre.0);
                    ui.label(tr("y"));
                    dia(ui, &mut self.entre.1);
                }
            });
        }
        if self.edad() == Edad::Todo {
            ui.add_space(2.0);
            kit::chico(ui, tr("«Todo» incluye lo de hoy. Si estás instalando algo, espera a que termine."));
        }
        if cambio {
            self.guardar();
        }
    }

    /// Que significa cada color, y un boton para volver a lo recomendado.
    fn leyenda(&mut self, ui: &mut egui::Ui, boton: bool) {
        ui.horizontal(|ui| {
            for n in Nivel::TODOS {
                punto(ui, n);
                ui.label(RichText::new(n.texto()).size(12.0).color(kit::tenue()));
                ui.add_space(8.0);
            }
            if boton {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link(tr("Volver a lo recomendado")).clicked() {
                        self.g.mas.clear();
                        self.g.menos.clear();
                        self.marcar_guardado();
                        self.guardar();
                    }
                });
            }
        });
    }

    fn fila_cat(&mut self, ui: &mut egui::Ui, c: &Categoria, trabajando: bool) -> bool {
        let abierto = self.abierto(c);
        let mut cambio = false;
        let h = self.medidas.get(&c.id);
        let detalle = match h {
            _ if abierto => String::new(),
            Some(h) if h.filas > 0 => fmt("{} registros", &[&h.filas]),
            Some(h) if h.vacio() => tr("Limpio").into(),
            Some(h) => tamano(h.tam),
            None => String::new(),
        };
        ui.horizontal(|ui| {
            let mut si = self.marcadas.contains(&c.id);
            if ui.add_enabled_ui(!trabajando && !abierto, |ui| kit::marca(ui, &mut si, "").changed()).inner {
                if si { self.marcadas.insert(c.id.clone()) } else { self.marcadas.remove(&c.id) };
                // Lo nuevo todavia no esta medido.
                if si && !self.medidas.contains_key(&c.id) {
                    self.medido_con = None;
                }
                cambio = true;
            }
            descripcion(ui, c.nivel, &c.nombre, &c.que, &c.aviso, 130.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if h.is_some_and(|h| !h.archivos.is_empty()) {
                    let ab = self.abiertas.contains(&c.id);
                    if kit::boton_icono(ui, if ab { "chevron_arriba" } else { "chevron_abajo" }, tr("Ver los archivos"), false).clicked() && !self.abiertas.remove(&c.id) {
                        self.abiertas.insert(c.id.clone());
                    }
                }
                ui.label(RichText::new(detalle).strong().color(kit::texto()));
                if c.admin {
                    ui.add(egui::Label::new(kit::icono("candado", 13.0, kit::tenue())).sense(Sense::hover())).on_hover_text(tr("Windows pedirá tu permiso de administrador."));
                }
            });
        });
        if let Some(x) = c.cerrado.as_ref().filter(|_| abierto) {
            ui.horizontal(|ui| {
                ui.add_space(28.0);
                ui.label(RichText::new(fmt("Cierra {} para poder limpiarlo.", &[&x.0])).size(12.0).color(kit::aviso()));
            });
        }
        if let Some(h) = h.filter(|_| self.abiertas.contains(&c.id)) {
            for x in h.archivos.iter().take(12) {
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    ui.label(RichText::new(tamano(x.tam)).size(12.0).color(kit::tenue()));
                    kit::truncado(ui, RichText::new(x.ruta.display().to_string()).size(12.0).color(kit::tenue()));
                });
            }
            if h.archivos.len() > 12 {
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    kit::chico(ui, fmt("y {} más", &[&(h.archivos.len() - 12)]));
                });
            }
        }
        cambio
    }

    fn tarjeta_memoria(&mut self, ui: &mut egui::Ui) {
        let (uso, total) = memoria::estado();
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        kit::caja(ui, |ui| {
            ui.horizontal(|ui| {
                descripcion(ui, Nivel::Naranja, &fmt("{} de {} en uso", &[&tamano(uso), &tamano(total)]), tr("Les pide a tus programas que suelten la memoria que no usan en este momento."), tr("El número baja un rato, pero después todo anda más lento mientras se vuelve a cargar. Sirve justo antes de abrir algo muy pesado; no lo hagas seguido."), 190.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.liberando {
                        ui.spinner();
                    } else if kit::secundario(ui, tr("Liberar memoria"), true) {
                        self.dialogo = Some(Dialogo::Memoria);
                    }
                });
            });
        });
    }

    fn avisos(&mut self, ui: &mut egui::Ui) {
        let mut cerrar = false;
        if let Some(a) = &self.aviso {
            kit::caja(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(a).wrap());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| cerrar = kit::secundario(ui, tr("Entendido"), true));
                });
            });
            ui.add_space(6.0);
        }
        if cerrar {
            self.aviso = None;
        }
    }

    // ----------------------------------------------------------------------------------- Arranque

    fn p_arranque(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut leer = self.arranque.is_none() && Arc::strong_count(&self.b_arranque) == 1;
        kit::cabecera(ui, tr("Al prender el equipo"), tr("Lo que parte solo con Windows. Apagar uno no lo borra: lo abres cuando quieras."), |ui| {
            leer |= kit::boton_icono(ui, "reiniciar", tr("Actualizar"), false).clicked();
            if kit::secundario(ui, tr("Más en Windows"), true) {
                crate::abrir("ms-settings:startupapps", "");
            }
        });
        if leer {
            en_hilo(&self.b_arranque, &ctx, arranque::listar);
        }
        self.avisos(ui);
        self.leyenda(ui, false);
        ui.add_space(6.0);
        let Some(v) = &self.arranque else {
            ui.spinner();
            return;
        };
        if v.is_empty() {
            kit::vacio(ui, "cohete", tr("Nada parte con Windows."), "");
            return;
        }
        let mut cambiar = None;
        let esperando = Arc::strong_count(&self.b_cambio) > 1;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, p) in v.iter().enumerate() {
                kit::caja(ui, |ui| {
                    ui.horizontal(|ui| {
                        let que = match (p.editor.is_empty(), &p.exe) {
                            (false, _) => p.editor.clone(),
                            (_, Some(e)) => e.display().to_string(),
                            _ => String::new(),
                        };
                        descripcion(ui, p.nivel, &p.nombre, &que, tr(p.aviso), 110.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut on = p.activo;
                            if ui.add_enabled_ui(!esperando, |ui| kit::interruptor(ui, &mut on)).inner {
                                cambiar = Some((i, on, p.clone()));
                            }
                            if arranque::LUGARES[p.lugar].admin {
                                ui.add(egui::Label::new(kit::icono("candado", 13.0, kit::tenue())).sense(Sense::hover())).on_hover_text(tr("Es para todas las cuentas del equipo: Windows pedirá tu permiso."));
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
        if let Some((i, on, p)) = cambiar {
            en_hilo(&self.b_cambio, &ctx, move || (i, on, arranque::cambiar(&p, on)));
        }
    }

    // ------------------------------------------------------------------------------------ Windows

    fn p_windows(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.estados.is_empty() && !self.aplicando && Arc::strong_count(&self.b_estados) == 1 {
            en_hilo(&self.b_estados, &ctx, || aj::LISTA.iter().map(|a| (a.id, aj::estado(a))).collect());
        }
        let n = self.pendientes.len();
        kit::cabecera(ui, tr("Privacidad y servicios"), "", |ui| {
            if self.aplicando {
                ui.spinner();
            } else {
                if kit::primario(ui, &fmt("Aplicar ({})", &[&n]), n > 0) {
                    self.entiendo = false;
                    self.dialogo = Some(Dialogo::Windows);
                }
                if n > 0 && kit::secundario(ui, tr("Descartar"), true) {
                    self.pendientes.clear();
                }
                let faltan = aj::LISTA.iter().any(|a| a.nivel == Nivel::Verde && self.estados.get(a.id) == Some(&Estado::Encendido) && !self.pendientes.contains_key(a.id));
                if kit::secundario(ui, tr("Marcar lo recomendado"), faltan) {
                    let l: Vec<&'static str> = aj::LISTA.iter().filter(|a| a.nivel == Nivel::Verde && self.estados.get(a.id) == Some(&Estado::Encendido)).map(|a| a.id).collect();
                    self.pendientes.extend(l.into_iter().map(|i| (i, true)));
                }
            }
        });
        kit::chico(ui, tr("Apaga lo que no quieras de Windows. Se guarda cómo estaba cada cosa y la devuelves con su mismo interruptor."));
        ui.add_space(6.0);
        self.avisos(ui);
        self.leyenda(ui, false);
        if self.estados.is_empty() {
            ui.add_space(20.0);
            ui.spinner();
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for g in aj::GRUPOS {
                let l: Vec<&aj::Ajuste> = aj::LISTA.iter().filter(|a| a.grupo == g && self.estados.get(a.id).is_some_and(|e| *e != Estado::NoEsta)).collect();
                if l.is_empty() {
                    continue;
                }
                ui.add_space(8.0);
                kit::rotulo(ui, tr(g));
                kit::caja(ui, |ui| {
                    for (i, a) in l.into_iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        ui.horizontal(|ui| {
                            descripcion(ui, a.nivel, tr(a.nombre), tr(a.que), tr(a.aviso), 150.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let hoy = self.estados[a.id] == Estado::Encendido;
                                let mut on = self.pendientes.get(a.id).map_or(hoy, |apagar| !apagar);
                                if ui.add_enabled_ui(!self.aplicando, |ui| kit::interruptor(ui, &mut on)).inner {
                                    if on == hoy { self.pendientes.remove(a.id) } else { self.pendientes.insert(a.id, !on) };
                                }
                                if a.acciones.iter().any(|x| x.admin()) {
                                    ui.add(egui::Label::new(kit::icono("candado", 13.0, kit::tenue())).sense(Sense::hover())).on_hover_text(tr("Windows pedirá tu permiso de administrador."));
                                }
                                if self.pendientes.contains_key(a.id) {
                                    ui.label(RichText::new(tr("sin aplicar")).size(12.0).color(kit::tenue()));
                                }
                            });
                        });
                    }
                });
            }
            ui.add_space(8.0);
            kit::rotulo(ui, tr("Lo que protege tu equipo"));
            kit::chico(ui, tr("Vantel no apaga nada de esto. Si de verdad lo necesitas, se cambia en Windows."));
            kit::caja(ui, |ui| {
                for (i, (n, q, a, enlace)) in aj::PROTEGIDO.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        descripcion(ui, Nivel::Rojo, tr(n), tr(q), tr(a), 170.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if kit::secundario(ui, tr("Ver en Windows"), true) {
                                crate::abrir(enlace, "");
                            }
                        });
                    });
                }
            });
            ui.add_space(8.0);
        });
    }

    fn aplicar(&mut self, ctx: &egui::Context) {
        let l: Vec<(&'static aj::Ajuste, bool)> = aj::LISTA.iter().filter_map(|a| self.pendientes.get(a.id).map(|s| (a, *s))).collect();
        let punto = self.punto;
        self.aplicando = true;
        en_hilo(&self.b_aplicar, ctx, move || {
            let mut r = aj::Respaldo::cargar();
            l.iter().filter(|x| x.1).for_each(|(a, _)| r.anotar(a));
            // Sin respaldo no se toca nada.
            if !r.guardar() {
                return (0, Fin::Fallo);
            }
            let mio = l.iter().fold(true, |ok, (a, si)| aj::aplicar_mio(a, *si, &r) && ok);
            let f = admin::orden_ajustes(&l, &r, punto).map_or(Fin::Bien(0), |o| admin::pedir(&o));
            (l.len(), if mio { f } else { Fin::AMedias })
        });
    }

    // ---------------------------------------------------------------------------- Apps de Windows

    fn p_apps(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.apps.is_none() && !self.aplicando && Arc::strong_count(&self.b_apps) == 1 {
            en_hilo(&self.b_apps, &ctx, apps_win::listar);
        }
        let n = self.apps_sel.len();
        kit::cabecera(ui, tr("Apps de Windows"), "", |ui| {
            if self.aplicando {
                ui.spinner();
            } else {
                if kit::destructivo(ui, &fmt("Quitar ({})", &[&n]), n > 0) {
                    self.entiendo = false;
                    self.dialogo = Some(Dialogo::QuitarApps);
                }
                if kit::secundario(ui, tr("Marcar lo recomendado"), self.apps.as_ref().is_some_and(|v| v.iter().any(|a| a.nivel == Nivel::Verde && !self.apps_sel.contains(&a.paquete)))) {
                    self.apps_sel.extend(self.apps.iter().flatten().filter(|a| a.nivel == Nivel::Verde).map(|a| a.paquete.clone()));
                }
                if kit::secundario(ui, tr("Abrir Microsoft Store"), true) {
                    crate::abrir("ms-windows-store://home", "");
                }
            }
        });
        kit::chico(ui, tr("Las que vienen instaladas y quizás no usas. Se quitan solo de tu cuenta y vuelven desde Microsoft Store."));
        ui.add_space(6.0);
        self.avisos(ui);
        self.leyenda(ui, false);
        ui.add_space(6.0);
        let Some(v) = &self.apps else {
            ui.spinner();
            return;
        };
        if v.is_empty() {
            kit::vacio(ui, "estrella", tr("Ya no queda ninguna de las que conocemos."), "");
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for a in v {
                kit::caja(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut si = self.apps_sel.contains(&a.paquete);
                        if ui.add_enabled_ui(!self.aplicando, |ui| kit::marca(ui, &mut si, "").changed()).inner {
                            if si { self.apps_sel.insert(a.paquete.clone()) } else { self.apps_sel.remove(&a.paquete) };
                        }
                        descripcion(ui, a.nivel, &a.nombre, tr(a.que), tr(a.aviso), 20.0);
                    });
                });
                ui.add_space(4.0);
            }
        });
    }

    // ----------------------------------------------------------------------------------- Dialogos

    fn dialogos(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dialogo else { return };
        // (titulo, lo que hay que saber de cada cosa, boton)
        let mut l: Vec<(Nivel, String, String)> = Vec::new();
        let (titulo, boton) = match d {
            Dialogo::Limpiar => {
                l.extend(self.elegidas().into_iter().filter(|c| c.nivel != Nivel::Verde && (c.admin || self.medidas.get(&c.id).is_some_and(|h| !h.vacio()))).map(|c| (c.nivel, format!("{} · {}", c.nombre, c.grupo), c.aviso)));
                (tr("Antes de limpiar"), tr("Limpiar"))
            }
            Dialogo::Windows => {
                l.extend(aj::LISTA.iter().filter(|a| a.nivel != Nivel::Verde && self.pendientes.get(a.id) == Some(&true)).map(|a| (a.nivel, tr(a.nombre).to_string(), tr(a.aviso).to_string())));
                (tr("Antes de aplicar"), tr("Aplicar"))
            }
            Dialogo::QuitarApps => {
                l.extend(self.apps.iter().flatten().filter(|a| a.nivel != Nivel::Verde && self.apps_sel.contains(&a.paquete)).map(|a| (a.nivel, a.nombre.clone(), tr(a.aviso).to_string())));
                (tr("Quitar apps de Windows"), tr("Quitar"))
            }
            Dialogo::Memoria => (tr("Liberar memoria"), tr("Liberar memoria")),
        };
        l.sort_by_key(|x| std::cmp::Reverse(x.0 as u8));
        let rojo = l.iter().any(|x| x.0 == Nivel::Rojo);
        let (es_win, es_mem) = (matches!(d, Dialogo::Windows), matches!(d, Dialogo::Memoria));
        let pide = es_win && aj::LISTA.iter().any(|a| self.pendientes.contains_key(a.id) && a.acciones.iter().any(|x| x.admin()));
        let (mut si, mut no) = (false, false);
        egui::Window::new(titulo).collapsible(false).resizable(false).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if es_mem {
                ui.add(egui::Label::new(tr("El número baja un rato, pero después todo anda más lento mientras se vuelve a cargar. Sirve justo antes de abrir algo muy pesado; no lo hagas seguido.")).wrap());
            } else if l.is_empty() {
                ui.label(tr("Todo lo que elegiste es recomendado."));
            } else {
                ui.label(tr("Esto es lo que cambia con lo que elegiste:"));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (n, t, a) in &l {
                        ui.horizontal(|ui| {
                            descripcion(ui, *n, t, "", a, 10.0);
                        });
                        ui.add_space(4.0);
                    }
                });
            }
            if pide {
                ui.add_space(6.0);
                kit::marca(ui, &mut self.punto, tr("Crear antes un punto de restauración de Windows"));
                kit::chico(ui, tr("Windows pedirá tu permiso. Hace uno por día como máximo, y solo si tienes activada la protección del sistema."));
                kit::chico(ui, tr("Si tu antivirus pregunta, es por cambiar servicios de Windows."));
            }
            if rojo {
                ui.add_space(6.0);
                kit::marca(ui, &mut self.entiendo, tr("Entiendo lo que puede dejar de funcionar"));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let listo = !rojo || self.entiendo;
                si = if rojo || matches!(self.dialogo, Some(Dialogo::Limpiar | Dialogo::QuitarApps)) { kit::destructivo(ui, boton, listo) } else { kit::primario(ui, boton, listo) };
                no = kit::secundario(ui, tr("Cancelar"), true);
            });
        });
        if no || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialogo = None;
        } else if si {
            match self.dialogo.take() {
                Some(Dialogo::Limpiar) => self.limpiar(ctx),
                Some(Dialogo::Windows) => self.aplicar(ctx),
                Some(Dialogo::Memoria) => {
                    self.liberando = true;
                    en_hilo(&self.memoria, ctx, memoria::liberar);
                }
                Some(Dialogo::QuitarApps) => {
                    let v: Vec<apps_win::AppWin> = self.apps.iter().flatten().filter(|a| self.apps_sel.contains(&a.paquete)).cloned().collect();
                    self.aplicando = true;
                    en_hilo(&self.b_quitar, ctx, move || {
                        let malas: Vec<String> = v.iter().filter(|a| crate::desinstalador::quitar_de_la_tienda(&a.paquete).is_err()).map(|a| a.nombre.clone()).collect();
                        (v.len() - malas.len(), malas)
                    });
                }
                None => {}
            }
        }
    }
}

fn dias_del_mes(a: i32, m: u32) -> u32 {
    match m {
        2 if a % 4 == 0 && (a % 100 != 0 || a % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// El color de un nivel. Quien no distingue colores lo lee al lado o al pasar el mouse.
fn punto(ui: &mut egui::Ui, n: Nivel) {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    // Colores fijos: en los temas claros el naranjo y el rojo del texto se oscurecen y se parecen mucho.
    let c = match n {
        Nivel::Verde => Color32::from_rgb(0x2F, 0xB8, 0x6A),
        Nivel::Naranja => Color32::from_rgb(0xF5, 0x90, 0x1E),
        Nivel::Rojo => Color32::from_rgb(0xE0, 0x2F, 0x35),
    };
    ui.painter().circle_filled(r.center(), 4.5, c);
    resp.on_hover_text(n.texto());
}

/// Punto de color, nombre, para que sirve y, si no es verde, que se pierde. `der`: lo que se reserva.
fn descripcion(ui: &mut egui::Ui, n: Nivel, nombre: &str, que: &str, aviso: &str, der: f32) {
    let ancho = (ui.available_width() - der).max(160.0);
    ui.vertical(|ui| {
        ui.set_width(ancho);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            punto(ui, n);
            ui.add(egui::Label::new(RichText::new(nombre).color(kit::texto())).truncate());
        });
        if !que.is_empty() {
            ui.add(egui::Label::new(RichText::new(que).size(12.0).color(kit::tenue())).wrap());
        }
        if !aviso.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("{}: {aviso}", n.texto())).size(12.0).color(n.color())).wrap());
        }
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.recoger(&ctx);
        kit::lienzo(ui);
        kit::panel_lateral(ui, "--cleaner", |ui| self.menu(ui));
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| self.cuerpo(ui));
        self.dialogos(&ctx);
        // Cerrar a medias una desinstalacion o una actualizacion la dejaria sin terminar de revisar.
        if ctx.input(|i| i.viewport().close_requested()) && (self.prog.as_ref().is_some_and(|p| p.ocupada()) || self.act.as_ref().is_some_and(|a| a.ocupada()) || self.trabajo.as_ref().is_some_and(|t| t.limpiando)) && self.aviso.as_deref() != Some(tr("Todavía hay algo trabajando. Cierra otra vez para salir igual.")) {
            self.aviso = Some(tr("Todavía hay algo trabajando. Cierra otra vez para salir igual.").into());
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let ejemplo = |p: Pagina| {
        let mut a = App::nueva();
        a.g = Guardado::default();
        a.pagina = p;
        a
    };
    let mut fotos: Vec<(&str, App)> = Vec::new();
    let mut a = ejemplo(Pagina::Limpieza);
    a.cats = limpieza::catalogo();
    a.marcar_guardado();
    a.mirado = Some(std::time::Instant::now());
    a.medido_con = Some(a.edad());
    for (i, c) in a.cats.iter().enumerate() {
        let tam = (c.id.len() as u64 * 7919 % 900) << 20;
        a.medidas.insert(c.id.clone(), Hallazgo { archivos: vec![limpieza::Hallado { ruta: format!("C:\\Ejemplo\\archivo-{i}.tmp").into(), tam, fecha: 0 }], tam, filas: 0 });
    }
    fotos.push(("limpieza", a));
    let mut a = ejemplo(Pagina::Limpieza);
    a.cats = limpieza::catalogo();
    a.g.edad = 5;
    a.marcadas = a.cats.iter().map(|c| c.id.clone()).collect();
    a.mirado = Some(std::time::Instant::now());
    a.medidas = a.cats.iter().map(|c| (c.id.clone(), Hallazgo { filas: 9, ..Default::default() })).collect();
    a.dialogo = Some(Dialogo::Limpiar);
    fotos.push(("confirmar", a));
    let mut a = ejemplo(Pagina::Windows);
    a.estados = aj::LISTA.iter().map(|x| (x.id, if x.nivel == Nivel::Verde && x.id.len() % 2 == 0 { Estado::Apagado } else { Estado::Encendido })).collect();
    a.pendientes.insert("bing", true);
    fotos.push(("windows", a));
    let mut a = ejemplo(Pagina::Apps);
    a.apps = Some(["Microsoft.BingNews", "Microsoft.MicrosoftSolitaireCollection", "Microsoft.Copilot", "MSTeams", "Microsoft.WindowsStore"].iter().map(|n| { let (nivel, que, aviso) = apps_win::conocida(n).unwrap(); apps_win::AppWin { paquete: n.to_string(), nombre: n.rsplit('.').next().unwrap().into(), que, aviso, nivel } }).collect());
    a.apps_sel.insert("Microsoft.BingNews".into());
    fotos.push(("apps", a));
    let mut a = ejemplo(Pagina::Arranque);
    a.arranque = Some([("Discord", "Discord Inc.", true), ("Realtek HD Audio", "Realtek", true), ("Mi programa", "", false)].iter().map(|(n, e, on)| { let (nivel, aviso) = arranque::juzgar(n, e, ""); arranque::Programa { lugar: 0, clave: n.to_string(), nombre: n.to_string(), exe: None, editor: e.to_string(), activo: *on, nivel, aviso } }).collect());
    fotos.push(("arranque", a));
    let mut a = ejemplo(Pagina::Instalados);
    a.prog = Some(crate::desinstalador::ejemplo());
    fotos.push(("programas", a));
    let mut a = ejemplo(Pagina::Actualizaciones);
    a.act = Some(crate::actualizador::ejemplo());
    fotos.push(("actualizaciones", a));
    let mut a = ejemplo(Pagina::Uso);
    a.esp = Some(crate::espacio::ejemplo(crate::espacio::Pest::Uso));
    fotos.push(("uso", a));
    for (n, mut a) in fotos {
        crate::kit_foto::foto(&format!("cleaner-{n}-{tema}"), 1180, 760, tema, |ui| eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest()));
    }
}

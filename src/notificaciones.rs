//! Notificaciones de Windows: la capsula que aparece junto al reloj, la lista del panel del
//! reloj, las insignias del dock y "No molestar".
//!
//! Se leen con la API oficial de Windows (UserNotificationListener), que da acceso a las apps
//! de escritorio sin pedir permiso. Un hilo las vuelve a pedir cuando Windows avisa un cambio,
//! cuando cambia la carpeta donde las guarda, o cada poco menos de un segundo como respaldo.
//!
//! Vantel guarda su propio historial: las apps retiran sus avisos al abrirlas o cuando vencen, y
//! antes desaparecian tambien de aqui. Quedan hasta que la persona las borra, o tres dias (lo mismo
//! que las guarda Windows).
//!
//! "No molestar" es el de Windows (el mismo interruptor del centro de notificaciones). Si
//! Windows no deja cambiarlo, queda un "No molestar" propio de Vantel que solo calla la capsula.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PCSTR};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// Una notificacion tal como se muestra.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Noti {
    pub id: u32,
    /// Nombre de la app que la envio.
    pub app: String,
    /// Identificador de la app (para unirla con su icono en el dock).
    pub aumid: String,
    pub titulo: String,
    pub cuerpo: String,
    /// Momento en que llego (100 ns desde 1601, en UTC, como lo entrega Windows).
    pub llegada: i64,
}

#[derive(Default)]
struct Estado {
    /// La mas nueva primero.
    lista: Vec<Noti>,
    /// Las que Windows todavia tiene (las demas son historial): de aqui salen las insignias del dock.
    vivas: HashSet<u32>,
    /// Llegaron juntas y esperan su turno en la capsula.
    cola: VecDeque<Noti>,
    /// Cuantas se saltaron con la rueda al mirar la lista.
    desde: usize,
    /// La ultima que llego mientras Vantel corre, y cuando llego.
    capsula: Option<(Noti, Instant)>,
    /// La ultima que se mostro en la capsula (para dibujarla mientras se recoge).
    ultima: Option<Noti>,
    /// Windows no dio acceso a las notificaciones.
    sin_acceso: bool,
    /// Borradas desde Vantel. Si Windows no deja quitarlas de su centro de notificaciones,
    /// igual dejan de verse en Vantel.
    descartadas: HashSet<u32>,
}

static ESTADO: OnceLock<Mutex<Estado>> = OnceLock::new();
/// Sube cada vez que cambia la lista (la barra y el dock lo usan para saber si redibujar).
static VERSION: AtomicU64 = AtomicU64::new(0);
/// Ordenes al hilo (borrar una o todas).
static ORDENES: OnceLock<Mutex<Vec<Orden>>> = OnceLock::new();

enum Orden {
    /// id, identificador de la app y textos (para buscarla en el historial si falla por id).
    Borrar(u32, String, String, String),
    /// Identificadores de las apps que tenian notificaciones.
    BorrarTodas(Vec<String>),
}

fn estado() -> &'static Mutex<Estado> {
    ESTADO.get_or_init(|| Mutex::new(Estado::default()))
}

fn ordenes() -> &'static Mutex<Vec<Orden>> {
    ORDENES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Arranca el hilo que vigila las notificaciones (una sola vez).
pub fn iniciar() {
    static INICIADO: OnceLock<()> = OnceLock::new();
    if INICIADO.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("notificaciones".into()).spawn(ciclo);
}

/// Sube con cada aviso que se muestra. El id no sirve para saber si es otro: los avisos propios
/// comparten uno solo, y desde el segundo la barra y el notch creian que ya lo habian mostrado.
static TURNO: AtomicU64 = AtomicU64::new(0);

/// Numero del aviso que se esta mostrando (o del ultimo que se mostro).
pub fn turno() -> u64 {
    TURNO.load(Ordering::Relaxed)
}

/// Version de la lista: si cambia, hay algo nuevo que dibujar.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// Ultimas notificaciones (la mas nueva primero).
pub fn lista() -> Vec<Noti> {
    estado().lock().map(|e| e.lista.clone()).unwrap_or_default()
}

/// Las `max` que tocan segun lo desplazado con la rueda, y el lugar de la primera.
pub fn pagina(max: usize) -> (usize, Vec<Noti>) {
    let Ok(mut e) = estado().lock() else { return (0, Vec::new()) };
    e.desde = e.desde.min(e.lista.len().saturating_sub(max));
    (e.desde, e.lista.iter().skip(e.desde).take(max).cloned().collect())
}

/// Rueda sobre la lista: hacia las mas antiguas (1) o las mas nuevas (-1).
pub fn desplazar(paso: i32) {
    if let Ok(mut e) = estado().lock() {
        e.desde = e.desde.saturating_add_signed(paso as isize).min(e.lista.len());
    }
}

const MAXIMO: usize = 100;
/// Tres dias, en centesimas de microsegundo.
const DURA: i64 = 3 * 24 * 3600 * 10_000_000;

fn archivo() -> std::path::PathBuf {
    crate::config::carpeta().join("notificaciones.json")
}

fn guardar(lista: &[Noti]) {
    if let Ok(t) = serde_json::to_string(lista) {
        let _ = crate::config::escribir_entero(&archivo(), t.as_bytes());
    }
}

/// Lo que Windows tiene ahora mas lo que ya se habia visto. Una app que repite el mismo aviso deja
/// solo el mas nuevo.
fn unir(antes: &[Noti], ahora: &[Noti], momento: i64) -> Vec<Noti> {
    let mut v: Vec<Noti> = ahora.to_vec();
    v.extend(antes.iter().filter(|a| momento - a.llegada < DURA && !ahora.iter().any(|n| n.id == a.id)).cloned());
    v.sort_by(|a, b| b.llegada.cmp(&a.llegada));
    let mut vistas = HashSet::new();
    v.retain(|n| vistas.insert((n.aumid.clone(), n.titulo.clone(), n.cuerpo.clone())));
    v.truncate(MAXIMO);
    v
}

/// Se vacio el centro de notificaciones de Windows: habia avisos de varias apps y no queda ninguno.
/// (Una sola app que retira los suyos no cuenta: esos quedan en el historial.)
fn vaciado(antes: &[Noti], ahora: &[Noti]) -> bool {
    ahora.is_empty() && antes.iter().map(|n| &n.aumid).collect::<HashSet<_>>().len() > 1
}

fn ahora_ft() -> i64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64
}

/// Windows no dio acceso a leer las notificaciones.
pub fn sin_acceso() -> bool {
    estado().lock().map(|e| e.sin_acceso).unwrap_or(false)
}

/// Notificacion que se esta mostrando en la capsula, con su avance (0 recien llegada, 1 por irse).
pub fn capsula(segundos: u32) -> Option<(Noti, f32)> {
    let mut e = estado().lock().ok()?;
    // Con mas esperando, cada una se ve un momento mas corto.
    let dur = Duration::from_secs(if e.cola.is_empty() { segundos.clamp(2, 30) } else { segundos.clamp(2, 3) } as u64);
    if e.capsula.as_ref().map_or(true, |(_, t)| t.elapsed() >= dur) {
        if let Some(n) = e.cola.pop_front() {
            e.ultima = Some(n.clone());
            e.capsula = Some((n, Instant::now()));
            TURNO.fetch_add(1, Ordering::Relaxed);
        }
    }
    let (n, t) = e.capsula.as_ref()?;
    let pasado = t.elapsed();
    (pasado < dur).then(|| (n.clone(), pasado.as_secs_f32() / dur.as_secs_f32()))
}

/// La ultima notificacion mostrada en la capsula, aunque ya haya pasado su tiempo: el aviso la
/// sigue dibujando mientras se recoge (asi no queda un recuadro vacio).
pub fn ultima_capsula() -> Option<Noti> {
    estado().lock().ok()?.ultima.clone()
}

/// Apps que la persona no quiere que avisen (`Notificaciones::calladas`, al dia con la configuracion).
static CALLADAS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn poner_calladas(v: &[String]) {
    if let Ok(mut c) = CALLADAS.lock() {
        if c.as_slice() != v {
            *c = v.to_vec();
        }
    }
}

/// Las apps que han avisado hace poco (de lo que guarda la barra), para elegir cuales pueden.
pub fn apps_vistas() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_to_string(archivo()).ok().and_then(|t| serde_json::from_str::<Vec<Noti>>(&t).ok()).unwrap_or_default().into_iter().map(|n| n.app).filter(|a| !a.is_empty()).collect();
    v.sort_by_key(|a| a.to_lowercase());
    v.dedup();
    v
}

/// El archivo del ultimo aviso propio (una captura, una grabacion): el clic ofrece que hacer con el.
static ARCHIVO: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Aviso propio sobre un archivo recien creado.
pub fn notificar_archivo(titulo: &str, cuerpo: &str, ruta: &str) {
    notificar_propio(titulo, cuerpo);
    if let Ok(mut a) = ARCHIVO.lock() {
        *a = Some(ruta.into());
    }
}

/// Aviso propio que al tocarlo abre un enlace (una reunion por empezar).
pub fn notificar_enlace(titulo: &str, cuerpo: &str, enlace: &str) {
    notificar_propio(titulo, cuerpo);
    if let Ok(mut a) = ARCHIVO.lock() {
        *a = Some(enlace.into());
    }
}

/// Muestra un aviso propio de Vantel (cuenta, actualizaciones) en la capsula de la barra.
pub fn notificar_propio(titulo: &str, cuerpo: &str) {
    if let Ok(mut a) = ARCHIVO.lock() {
        *a = None;
    }
    if let Ok(mut e) = estado().lock() {
        let n = Noti { id: u32::MAX, app: "Vantel".into(), aumid: String::new(), titulo: titulo.into(), cuerpo: cuerpo.into(), llegada: 0 };
        e.ultima = Some(n.clone());
        e.capsula = Some((n, Instant::now()));
        TURNO.fetch_add(1, Ordering::Relaxed);
        VERSION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Sonidos que se pueden elegir para el aviso: (clave, nombre visible, sonido de Windows).
pub const SONIDOS: [(&str, &str, &str); 6] = [
    ("ninguno", "Sin sonido", ""),
    ("predeterminado", "Notificación de Windows", "Notification.Default"),
    ("correo", "Correo nuevo", "Notification.Mail"),
    ("mensaje", "Mensaje", "Notification.IM"),
    ("recordatorio", "Recordatorio", "Notification.Reminder"),
    ("propio", "Mi propio sonido (.wav)", ""),
];

/// Hace sonar el sonido elegido para los avisos (sin esperar a que termine).
pub fn sonar(c: &crate::config::Notificaciones) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
    let sonido = c.sonido.as_str();
    unsafe {
        match sonido {
            "ninguno" => {}
            "propio" if !c.sonido_archivo.trim().is_empty() => {
                let _ = PlaySoundW(&HSTRING::from(c.sonido_archivo.trim()), None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
            }
            k => {
                let alias = SONIDOS.iter().find(|s| s.0 == k).map(|s| s.2).filter(|a| !a.is_empty()).unwrap_or("Notification.Default");
                let _ = PlaySoundW(&HSTRING::from(alias), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
            }
        }
    }
}

/// Con el mouse encima el aviso no se va ni lo reemplaza otro: se alcanza a leer y a tocar.
pub fn retener_capsula() {
    if let Ok(mut e) = estado().lock() {
        if let Some((_, t)) = e.capsula.as_mut() {
            *t = Instant::now();
        }
    }
}

/// Clic en un aviso: abre el programa que lo mando y lo quita de la lista. False si no se sabe cual es.
pub fn abrir_programa(n: &Noti) -> bool {
    if n.id == u32::MAX {
        let ruta = ARCHIVO.lock().ok().and_then(|mut a| a.take());
        if let Some(u) = ruta.as_ref().and_then(|r| r.to_str()).filter(|u| u.starts_with("https://")) {
            crate::abrir(u, "");
            return true;
        }
        let ruta = ruta.filter(|r| r.is_file());
        let Some(r) = ruta else { return false };
        crate::enviar::menu_de_archivo(crate::notch::ventanas().first().copied().unwrap_or_default(), &r);
        return true;
    }
    let ok = crate::apps::abrir_origen(n);
    if ok {
        borrar(n.id);
    }
    ok
}

/// Cierra la capsula antes de tiempo (al hacerle clic).
pub fn cerrar_capsula() {
    if let Ok(mut e) = estado().lock() {
        e.capsula = None;
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Momentos de llegada de las notificaciones de cada app (por AUMID y por "nombre:app").
pub fn llegadas_por_app() -> HashMap<String, Vec<i64>> {
    let mut m: HashMap<String, Vec<i64>> = HashMap::new();
    if let Ok(e) = estado().lock() {
        for n in e.lista.iter().filter(|n| e.vivas.contains(&n.id)) {
            m.entry(n.aumid.to_lowercase()).or_default().push(n.llegada);
            m.entry(format!("nombre:{}", n.app.to_lowercase())).or_default().push(n.llegada);
        }
    }
    m
}

/// Borra una notificacion del centro de notificaciones de Windows.
pub fn borrar(id: u32) {
    let mut orden = Orden::Borrar(id, String::new(), String::new(), String::new());
    if let Ok(mut e) = estado().lock() {
        e.descartadas.insert(id);
        if let Some(n) = e.lista.iter().find(|n| n.id == id) {
            orden = Orden::Borrar(id, n.aumid.clone(), n.titulo.clone(), n.cuerpo.clone());
        }
        e.lista.retain(|n| n.id != id);
        e.cola.retain(|n| n.id != id);
        guardar(&e.lista);
        if e.capsula.as_ref().is_some_and(|(n, _)| n.id == id) {
            e.capsula = None;
        }
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut o) = ordenes().lock() {
        o.push(orden);
    }
    despertar();
}

/// Borra todas las notificaciones.
pub fn borrar_todas() {
    let mut apps: Vec<String> = Vec::new();
    if let Ok(mut e) = estado().lock() {
        let ids: Vec<u32> = e.lista.iter().map(|n| n.id).collect();
        for n in &e.lista {
            if !n.aumid.is_empty() && !apps.contains(&n.aumid) {
                apps.push(n.aumid.clone());
            }
        }
        e.descartadas.extend(ids);
        e.lista.clear();
        e.cola.clear();
        guardar(&e.lista);
        e.capsula = None;
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut o) = ordenes().lock() {
        o.push(Orden::BorrarTodas(apps));
    }
    despertar();
}

/// Texto corto de cuanto hace que llego: "ahora", "hace 5 min", "hace 2 h", "ayer".
pub fn hace(llegada: i64) -> String {
    let min = ((ahora_ft() - llegada).max(0) / 10_000_000 / 60) as u64;
    match min {
        0 => crate::i18n::tr("ahora").into(),
        1..=59 => crate::i18n::fmt("hace {} min", &[&min]),
        60..=1439 => crate::i18n::fmt("hace {} h", &[&(min / 60)]),
        1440..=2879 => "ayer".into(),
        _ => crate::i18n::fmt("hace {} días", &[&(min / 1440)]),
    }
}

// ---------------------------------------------------------------------------------------------
// Hilo
// ---------------------------------------------------------------------------------------------

/// Evento para despertar al hilo antes de tiempo (al borrar).
static EVENTO: OnceLock<isize> = OnceLock::new();

fn despertar() {
    if let Some(h) = EVENTO.get() {
        unsafe {
            let _ = windows::Win32::System::Threading::SetEvent(windows::Win32::Foundation::HANDLE(*h as *mut _));
        }
    }
}

fn texto(h: windows::core::Result<HSTRING>) -> String {
    h.map(|s| s.to_string()).unwrap_or_default()
}

/// Convierte una notificacion de Windows a la nuestra.
fn leer(u: &UserNotification) -> Option<Noti> {
    let id = u.Id().ok()?;
    let (app, aumid) = match u.AppInfo() {
        Ok(a) => (a.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default(), texto(a.AppUserModelId())),
        Err(_) => (String::new(), String::new()),
    };
    let mut lineas: Vec<String> = Vec::new();
    let plantilla = KnownNotificationBindings::ToastGeneric().unwrap_or_else(|_| HSTRING::from("ToastGeneric"));
    if let Ok(b) = u.Notification().and_then(|n| n.Visual()).and_then(|v| v.GetBinding(&plantilla)) {
        if let Ok(t) = b.GetTextElements() {
            for x in t {
                let s = texto(x.Text());
                if !s.trim().is_empty() {
                    lineas.push(s.trim().to_string());
                }
            }
        }
    }
    let titulo = lineas.first().cloned().unwrap_or_else(|| app.clone());
    let cuerpo = lineas.iter().skip(1).cloned().collect::<Vec<_>>().join(" · ");
    let llegada = u.CreationTime().map(|t| t.UniversalTime).unwrap_or(0);
    Some(Noti { id, app: if app.is_empty() { crate::i18n::tr("Notificación").into() } else { app }, aumid, titulo, cuerpo, llegada })
}

/// Plan B para borrar una notificacion cuando Windows no la encuentra por su id: se busca en el
/// historial de su app por los textos y se quita por su etiqueta y grupo.
fn quitar_del_historial(aumid: &str, titulo: &str, cuerpo: &str) -> Option<()> {
    use windows::UI::Notifications::ToastNotificationManager;
    if aumid.is_empty() {
        return None;
    }
    let app = HSTRING::from(aumid);
    let h = ToastNotificationManager::History().ok()?;
    let lista = h.GetHistoryWithId(&app).ok()?;
    let limpiar = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (t, c) = (limpiar(titulo), limpiar(cuerpo));
    let mut borrada = false;
    for n in lista {
        let xml = n.Content().and_then(|d| d.GetXml()).map(|x| x.to_string()).unwrap_or_default();
        let xml = limpiar(&xml.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'"));
        let parecida = (!t.is_empty() && xml.contains(&t)) && (c.is_empty() || c.split(" · ").all(|p| xml.contains(p)));
        if !parecida {
            continue;
        }
        let (tag, grupo) = (n.Tag().unwrap_or_default(), n.Group().unwrap_or_default());
        if h.RemoveGroupedTagWithId(&tag, &grupo, &app).is_ok() {
            borrada = true;
        }
    }
    borrada.then_some(())
}

fn ciclo() {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE};
    use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let Ok(l) = UserNotificationListener::Current() else {
        crate::config::log(crate::i18n::tr("No se pudo abrir el lector de notificaciones de Windows."));
        return;
    };
    let mut acceso = l.GetAccessStatus().unwrap_or(UserNotificationListenerAccessStatus::Unspecified);
    if acceso == UserNotificationListenerAccessStatus::Unspecified {
        acceso = l.RequestAccessAsync().and_then(|a| a.get()).unwrap_or(UserNotificationListenerAccessStatus::Denied);
    }
    if acceso != UserNotificationListenerAccessStatus::Allowed {
        if let Ok(mut e) = estado().lock() {
            e.sin_acceso = true;
        }
        crate::config::log(crate::i18n::tr("Windows no dio acceso a las notificaciones."));
        return;
    }
    // Carpeta donde Windows guarda las notificaciones: cuando cambia, hay algo nuevo.
    let carpeta = std::env::var("LOCALAPPDATA").map(|p| format!("{p}\\Microsoft\\Windows\\Notifications")).unwrap_or_default();
    let cambio: Option<HANDLE> = unsafe { FindFirstChangeNotificationW(&HSTRING::from(carpeta.as_str()), false, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE).ok() };
    let evento: Option<HANDLE> = unsafe { CreateEventW(None, false, false, windows::core::PCWSTR::null()).ok() };
    if let Some(ev) = evento {
        let _ = EVENTO.set(ev.0 as isize);
    }
    // Aviso inmediato de Windows cuando llega o se va una notificacion: con el no se revisa cada
    // tanto (solo un respaldo cada minuto). Si Windows no lo da, se revisa cada segundo y medio.
    let mut con_aviso = false;
    if let Some(ev) = evento {
        let ev = ev.0 as isize;
        let r = l.NotificationChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
            unsafe {
                let _ = windows::Win32::System::Threading::SetEvent(HANDLE(ev as *mut _));
            }
            Ok(())
        }));
        con_aviso = r.is_ok();
        if let Err(e) = r {
            crate::config::log(&format!("Windows no da el aviso de notificaciones nuevas: {e}"));
        }
    }
    // Lo que quedo de la vez anterior.
    if let Some(v) = std::fs::read_to_string(archivo()).ok().and_then(|t| serde_json::from_str::<Vec<Noti>>(&t).ok()) {
        if let Ok(mut e) = estado().lock() {
            e.lista = unir(&v, &[], ahora_ft());
        }
    }
    let mut vistos: HashSet<u32> = HashSet::new();
    let mut en_windows: Vec<Noti> = Vec::new();
    let mut primera = true;
    loop {
        // Ordenes pendientes.
        let pendientes: Vec<Orden> = ordenes().lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default();
        for o in pendientes {
            let r = match o {
                Orden::Borrar(id, aumid, titulo, cuerpo) => l.RemoveNotification(id).or_else(|e| quitar_del_historial(&aumid, &titulo, &cuerpo).ok_or(e)),
                Orden::BorrarTodas(apps) => l.ClearNotifications().or_else(|e| {
                    // Plan B: el historial de cada app.
                    let h = windows::UI::Notifications::ToastNotificationManager::History()?;
                    let mut ok = false;
                    for a in &apps {
                        ok |= h.ClearWithId(&HSTRING::from(a.as_str())).is_ok();
                    }
                    if ok { Ok(()) } else { Err(e) }
                }),
            };
            if let Err(e) = r {
                crate::config::log(&format!("Windows no dejo borrar notificaciones: {e}"));
            }
        }
        // Lista actual.
        if let Ok(v) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.get()) {
            let descartadas = estado().lock().map(|e| e.descartadas.clone()).unwrap_or_default();
            let mut lista: Vec<Noti> = v.into_iter().filter_map(|u| leer(&u)).filter(|n| !descartadas.contains(&n.id)).collect();
            lista.sort_by(|a, b| b.llegada.cmp(&a.llegada));
            let ids: HashSet<u32> = lista.iter().map(|n| n.id).collect();
            // La mas antigua primero: se muestran en el orden en que llegaron.
            let nuevas: Vec<Noti> = if primera { Vec::new() } else { lista.iter().rev().filter(|n| !vistos.contains(&n.id)).cloned().collect() };
            // (Tambien si una app cambia el texto de un aviso que ya estaba.)
            let cambio_lista = primera || lista != en_windows;
            let vacio = !primera && vaciado(&en_windows, &lista);
            en_windows = lista.clone();
            vistos = ids;
            primera = false;
            if let Ok(mut e) = estado().lock() {
                e.vivas = vistos.clone();
                if cambio_lista {
                    // Entre medio se pudo borrar alguna desde Vantel.
                    let lista: Vec<Noti> = lista.into_iter().filter(|n| !e.descartadas.contains(&n.id)).collect();
                    e.lista = if vacio { Vec::new() } else { unir(&e.lista, &lista, ahora_ft()) };
                    guardar(&e.lista);
                }
                if !nuevas.is_empty() {
                    e.desde = 0;
                }
                let calladas = CALLADAS.lock().map(|c| c.clone()).unwrap_or_default();
                e.cola.extend(nuevas.iter().filter(|n| !calladas.contains(&n.app)).cloned());
                // Tras una rafaga larga no se quedan avisos viejos esperando: estan en la lista.
                while e.cola.len() > 5 {
                    e.cola.pop_front();
                }
            }
            for n in &nuevas {
                crate::banners::vista(&n.aumid);
            }
            if cambio_lista {
                VERSION.fetch_add(1, Ordering::Relaxed);
            }
        }
        // Esperar a que cambie la carpeta (o a una orden), con un tope por si el aviso se pierde.
        unsafe {
            let mut esperar: Vec<HANDLE> = Vec::new();
            if let Some(c) = cambio {
                esperar.push(c);
            }
            if let Some(e) = evento {
                esperar.push(e);
            }
            if esperar.is_empty() {
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            let r = WaitForMultipleObjects(&esperar, false, if con_aviso { 60_000 } else { 800 });
            if cambio.is_some() && r == WAIT_OBJECT_0 {
                // Windows escribe en rafagas: se espera un poco para leer todo de una vez.
                std::thread::sleep(Duration::from_millis(80));
                if let Some(c) = cambio {
                    let _ = FindNextChangeNotification(c);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// No molestar
// ---------------------------------------------------------------------------------------------

/// Estado de "No molestar" de Windows (Asistente de concentracion). Se guarda en un estado de
/// notificacion del sistema (WNF) que Windows expone en ntdll; 0 = apagado.
const WNF_NO_MOLESTAR: u64 = 0x0D83_063E_A3BF_1C75;

type Consulta = unsafe extern "system" fn(*const u64, *const core::ffi::c_void, *const core::ffi::c_void, *mut u32, *mut core::ffi::c_void, *mut u32) -> i32;
type Cambio = unsafe extern "system" fn(*const u64, *const core::ffi::c_void, u32, *const core::ffi::c_void, *const core::ffi::c_void, u32, u32) -> i32;

fn ntdll(nombre: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        let m = GetModuleHandleW(windows::core::w!("ntdll.dll")).ok()?;
        GetProcAddress(m, PCSTR(nombre.as_ptr()))
    }
}

/// Lee el "No molestar" de Windows. None si no se pudo leer.
fn leer_windows() -> Option<bool> {
    let f = ntdll(b"NtQueryWnfStateData\0")?;
    let f: Consulta = unsafe { std::mem::transmute(f) };
    let nombre = WNF_NO_MOLESTAR;
    let (mut sello, mut valor, mut tam) = (0u32, 0u32, 4u32);
    let r = unsafe { f(&nombre, std::ptr::null(), std::ptr::null(), &mut sello, &mut valor as *mut u32 as *mut _, &mut tam) };
    (r == 0).then_some(valor != 0)
}

/// Cambia el "No molestar" de Windows. Devuelve si se pudo.
fn fijar_windows(activo: bool) -> bool {
    let Some(f) = ntdll(b"NtUpdateWnfStateData\0") else { return false };
    let f: Cambio = unsafe { std::mem::transmute(f) };
    let nombre = WNF_NO_MOLESTAR;
    // 1 = solo prioridad (en Windows 11 es "No molestar"); 0 = apagado.
    let valor: u32 = if activo { 1 } else { 0 };
    let r = unsafe { f(&nombre, &valor as *const u32 as *const _, 4, std::ptr::null(), std::ptr::null(), 0, 0) };
    r == 0 && leer_windows() == Some(activo)
}

/// "No molestar" activo: el de Windows, o el propio de Vantel si el de Windows no se puede leer.
pub fn no_molestar(propio: bool) -> bool {
    leer_windows().unwrap_or(false) || propio
}

/// Enciende o apaga "No molestar". Devuelve el valor que debe quedar en el ajuste propio de
/// Vantel (true solo si Windows no dejo cambiar el suyo).
pub fn fijar_no_molestar(activo: bool) -> bool {
    if fijar_windows(activo) {
        false
    } else {
        activo
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn n(id: u32, app: &str, titulo: &str, llegada: i64) -> Noti {
        Noti { id, app: app.into(), aumid: app.into(), titulo: titulo.into(), cuerpo: String::new(), llegada }
    }

    /// Los avisos propios comparten id: cada uno cuenta como nuevo aunque diga lo mismo.
    #[test]
    fn cada_aviso_propio_es_uno_nuevo() {
        let mut antes = turno();
        for _ in 0..3 {
            notificar_archivo("Captura copiada", "Clic para abrirla", "C:\\a.png");
            assert_eq!(capsula(6).unwrap().0.titulo, "Captura copiada");
            assert!(turno() > antes);
            antes = turno();
        }
        // Mirarlo otra vez no lo repite.
        let _ = capsula(6);
        assert_eq!(turno(), antes);
    }

    #[test]
    fn lo_retirado_por_la_app_queda() {
        let (a, b) = (n(1, "discord", "Hola", 10), n(2, "correo", "Factura", 20));
        assert_eq!(unir(&[b.clone(), a.clone()], &[b.clone()], 30), vec![b.clone(), a.clone()]);
        // Vencidas a los tres dias, y sin repetir el mismo aviso.
        assert_eq!(unir(&[a.clone()], &[], DURA + 11), vec![]);
        assert_eq!(unir(&[a.clone()], &[n(3, "discord", "Hola", 25)], 30), vec![n(3, "discord", "Hola", 25)]);
        // El texto nuevo de un aviso que ya estaba manda.
        assert_eq!(unir(&[a.clone()], &[n(1, "discord", "Hola (2)", 10)], 30)[0].titulo, "Hola (2)");
        let muchas: Vec<Noti> = (0..150).map(|i| n(i, "x", &i.to_string(), i as i64)).collect();
        assert_eq!(unir(&[], &muchas, 200).len(), MAXIMO);
    }

    #[test]
    fn vaciar_en_windows_vacia_aqui() {
        let (a, b, c) = (n(1, "discord", "Hola", 10), n(2, "discord", "Otra", 20), n(3, "correo", "Factura", 20));
        assert!(!vaciado(&[a.clone(), b.clone()], &[]));
        assert!(vaciado(&[a.clone(), c.clone()], &[]));
        assert!(!vaciado(&[a, b], &[c]));
    }
}

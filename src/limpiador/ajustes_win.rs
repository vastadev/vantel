//! Lo que trae Windows y mucha gente quiere apagar: publicidad, telemetria, servicios y apps.
//!
//! Todo se puede devolver: antes de cambiar algo se anota como estaba. Si no hay anotacion (lo cambio
//! otro programa), vuelve a como viene Windows. Lo que toca al equipo entero lo hace `admin`, que solo
//! acepta los nombres de esta lista: nadie puede pedirle otra cosa.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use windows::core::{BSTR, HSTRING};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;

use super::Nivel;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accion {
    /// Solo esta persona: (clave, nombre, valor apagado, como viene Windows; None = no existe).
    Yo(&'static str, &'static str, u32, Option<u32>),
    /// Todo el equipo, en HKEY_LOCAL_MACHINE.
    Equipo(&'static str, &'static str, u32, Option<u32>),
    /// Servicio que se deja apagado, y su inicio de fabrica (2 automatico, 3 manual).
    Servicio(&'static str, u32),
    /// Tarea programada que se desactiva.
    Tarea(&'static str),
}

impl Accion {
    pub fn admin(&self) -> bool {
        !matches!(self, Accion::Yo(..))
    }
    /// Como estaba, para poder devolverlo. None si aqui no existe (un servicio que esta edicion no trae).
    pub fn leer(&self) -> Option<Antes> {
        match self {
            Accion::Yo(k, n, ..) => Some(leer(HKEY_CURRENT_USER, k, n).map_or(Antes::Nada, Antes::Valor)),
            Accion::Equipo(k, n, ..) => Some(leer(HKEY_LOCAL_MACHINE, k, n).map_or(Antes::Nada, Antes::Valor)),
            Accion::Servicio(s, _) => leer(HKEY_LOCAL_MACHINE, &format!("SYSTEM\\CurrentControlSet\\Services\\{s}"), "Start").map(Antes::Valor),
            Accion::Tarea(t) => tarea(t, None).map(|on| Antes::Valor(on as u32)),
        }
    }
    fn hecha(&self, a: Antes) -> bool {
        match self {
            Accion::Yo(_, _, v, _) | Accion::Equipo(_, _, v, _) => a == Antes::Valor(*v),
            Accion::Servicio(..) => a == Antes::Valor(4),
            Accion::Tarea(_) => a == Antes::Valor(0),
        }
    }
    pub fn de_fabrica(&self) -> Antes {
        match self {
            Accion::Yo(_, _, _, d) | Accion::Equipo(_, _, _, d) => d.map_or(Antes::Nada, Antes::Valor),
            Accion::Servicio(_, d) => Antes::Valor(*d),
            Accion::Tarea(_) => Antes::Valor(1),
        }
    }
    pub fn apagado(&self) -> Antes {
        match self {
            Accion::Yo(_, _, v, _) | Accion::Equipo(_, _, v, _) => Antes::Valor(*v),
            Accion::Servicio(..) => Antes::Valor(4),
            Accion::Tarea(_) => Antes::Valor(0),
        }
    }
    pub fn poner(&self, a: Antes) -> bool {
        match self {
            Accion::Yo(k, n, ..) => escribir(HKEY_CURRENT_USER, k, n, a),
            Accion::Equipo(k, n, ..) => escribir(HKEY_LOCAL_MACHINE, k, n, a),
            Accion::Servicio(s, _) => matches!(a, Antes::Valor(v @ 2..=4) if servicio(s, v)),
            Accion::Tarea(t) => matches!(a, Antes::Valor(v) if tarea(t, Some(v != 0)) == Some(v != 0)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Antes {
    Nada,
    Valor(u32),
}

pub struct Ajuste {
    pub id: &'static str,
    pub grupo: &'static str,
    pub nombre: &'static str,
    pub que: &'static str,
    /// Lo que se pierde. Obligatorio si no es verde.
    pub aviso: &'static str,
    pub nivel: Nivel,
    pub acciones: &'static [Accion],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Estado {
    /// Como viene Windows.
    Encendido,
    Apagado,
    /// Esta edicion de Windows no lo trae.
    NoEsta,
}

const CDM: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager";
const AVANZADO: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";

pub const GRUPOS: [&str; 4] = ["Publicidad y sugerencias", "Telemetría y privacidad", "Funciones que quizás no usas", "Servicios"];

/// La lista. Cada `id` queda anotado en el respaldo: no se cambia ni se reusa.
#[rustfmt::skip]
pub const LISTA: &[Ajuste] = &[
    Ajuste { id: "sugeridas", grupo: GRUPOS[0], nombre: "Apps que se instalan solas", que: "Windows agrega al menú Inicio juegos y apps que no pediste.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(CDM, "SilentInstalledAppsEnabled", 0, Some(1)), Accion::Yo(CDM, "PreInstalledAppsEnabled", 0, Some(1)), Accion::Yo(CDM, "OemPreInstalledAppsEnabled", 0, Some(1))] },
    Ajuste { id: "inicio_avisos", grupo: GRUPOS[0], nombre: "Sugerencias en el menú Inicio", que: "Apps y páginas recomendadas entre las tuyas.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(CDM, "SystemPaneSuggestionsEnabled", 0, Some(1)), Accion::Yo(CDM, "SubscribedContent-338388Enabled", 0, Some(1)), Accion::Yo(AVANZADO, "Start_IrisRecommendations", 0, Some(1))] },
    Ajuste { id: "consejos", grupo: GRUPOS[0], nombre: "Consejos y avisos de Windows", que: "Los mensajes para que pruebes funciones o servicios de Microsoft.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(CDM, "SubscribedContent-338389Enabled", 0, Some(1)), Accion::Yo(CDM, "SoftLandingEnabled", 0, Some(1)), Accion::Yo(CDM, "SubscribedContent-310093Enabled", 0, Some(1))] },
    Ajuste { id: "config_avisos", grupo: GRUPOS[0], nombre: "Sugerencias en Configuración", que: "Las propuestas que salen dentro de Configuración de Windows.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(CDM, "SubscribedContent-338393Enabled", 0, Some(1)), Accion::Yo(CDM, "SubscribedContent-353694Enabled", 0, Some(1)), Accion::Yo(CDM, "SubscribedContent-353696Enabled", 0, Some(1))] },
    Ajuste { id: "bloqueo_avisos", grupo: GRUPOS[0], nombre: "Datos y anuncios en la pantalla de bloqueo", que: "Los textos sobre la foto al prender el equipo. La foto sigue.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(CDM, "RotatingLockScreenOverlayEnabled", 0, Some(1)), Accion::Yo(CDM, "SubscribedContent-338387Enabled", 0, Some(1))] },
    Ajuste { id: "terminar", grupo: GRUPOS[0], nombre: "«Terminemos de configurar tu dispositivo»", que: "La pantalla que insiste con OneDrive, Microsoft 365 y Edge.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Microsoft\\Windows\\CurrentVersion\\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0, None)] },
    Ajuste { id: "explorador_avisos", grupo: GRUPOS[0], nombre: "Anuncios en el Explorador de Windows", que: "Las franjas que ofrecen OneDrive y otros servicios.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo(AVANZADO, "ShowSyncProviderNotifications", 0, Some(1))] },
    Ajuste { id: "bing", grupo: GRUPOS[0], nombre: "Resultados de internet al buscar en Windows", que: "La búsqueda de Windows deja de mandar a Bing lo que escribes.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Policies\\Microsoft\\Windows\\Explorer", "DisableSearchBoxSuggestions", 1, None), Accion::Yo("Software\\Microsoft\\Windows\\CurrentVersion\\Search", "BingSearchEnabled", 0, None)] },

    Ajuste { id: "id_publicidad", grupo: GRUPOS[1], nombre: "Identificador de publicidad", que: "El número con que las apps te reconocen para mostrarte anuncios.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Microsoft\\Windows\\CurrentVersion\\AdvertisingInfo", "Enabled", 0, Some(1))] },
    Ajuste { id: "a_medida", grupo: GRUPOS[1], nombre: "Experiencias a tu medida", que: "Microsoft usa tus datos de diagnóstico para ofrecerte cosas.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Microsoft\\Windows\\CurrentVersion\\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0, Some(1))] },
    Ajuste { id: "escritura", grupo: GRUPOS[1], nombre: "Aprender de lo que escribes", que: "Windows guarda palabras y trazos tuyos para sus sugerencias.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Microsoft\\InputPersonalization", "RestrictImplicitTextCollection", 1, Some(0)), Accion::Yo("Software\\Microsoft\\InputPersonalization", "RestrictImplicitInkCollection", 1, Some(0)), Accion::Yo("Software\\Microsoft\\InputPersonalization\\TrainedDataStore", "HarvestContacts", 0, Some(1))] },
    Ajuste { id: "opinion", grupo: GRUPOS[1], nombre: "Pedidos de opinión", que: "Las encuestas que Windows te muestra cada cierto tiempo.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Yo("Software\\Microsoft\\Siuf\\Rules", "NumberOfSIUFInPeriod", 0, None)] },
    Ajuste { id: "diagnostico", grupo: GRUPOS[1], nombre: "Datos de diagnóstico opcionales", que: "Windows envía solo lo que Microsoft exige. En Home y Pro no se puede dejar en cero.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection", "AllowTelemetry", 1, None)] },
    Ajuste { id: "mejora", grupo: GRUPOS[1], nombre: "Programa de mejora de Windows", que: "Tareas que juntan estadísticas de uso y de tus programas.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Tarea("\\Microsoft\\Windows\\Application Experience\\Microsoft Compatibility Appraiser"), Accion::Tarea("\\Microsoft\\Windows\\Customer Experience Improvement Program\\Consolidator"), Accion::Tarea("\\Microsoft\\Windows\\Customer Experience Improvement Program\\UsbCeip")] },
    Ajuste { id: "compartir_wu", grupo: GRUPOS[1], nombre: "Enviar actualizaciones a otros equipos", que: "Windows usa tu internet para repartir actualizaciones.", aviso: "", nivel: Nivel::Verde, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\DeliveryOptimization", "DODownloadMode", 0, None)] },
    Ajuste { id: "actividad", grupo: GRUPOS[1], nombre: "Historial de actividad", que: "El registro de lo que abres, que puede ir a tu cuenta de Microsoft.", aviso: "No podrás seguir en otro equipo lo que dejaste abierto en este.", nivel: Nivel::Naranja, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\System", "PublishUserActivities", 0, None), Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\System", "UploadUserActivities", 0, None)] },
    Ajuste { id: "errores_ms", grupo: GRUPOS[1], nombre: "Envío de errores a Microsoft", que: "Los informes que se mandan cuando un programa se cae.", aviso: "Microsoft no podrá ofrecerte soluciones para esos errores, y el soporte técnico tendrá menos datos.", nivel: Nivel::Naranja, acciones: &[
        Accion::Equipo("SOFTWARE\\Microsoft\\Windows\\Windows Error Reporting", "Disabled", 1, None)] },

    Ajuste { id: "copilot", grupo: GRUPOS[2], nombre: "Copilot", que: "El asistente de Microsoft dentro de Windows.", aviso: "En las versiones nuevas de Windows, Copilot es una app: quítala también en «Apps de Windows».", nivel: Nivel::Naranja, acciones: &[
        Accion::Yo("Software\\Policies\\Microsoft\\Windows\\WindowsCopilot", "TurnOffWindowsCopilot", 1, None), Accion::Yo(AVANZADO, "ShowCopilotButton", 0, None)] },
    Ajuste { id: "recall", grupo: GRUPOS[2], nombre: "Recall", que: "Las capturas que Windows toma de tu pantalla para buscar en ellas (solo equipos Copilot+).", aviso: "Se deja de guardar lo nuevo y Windows borra lo guardado.", nivel: Nivel::Naranja, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsAI", "DisableAIDataAnalysis", 1, None)] },
    Ajuste { id: "widgets", grupo: GRUPOS[2], nombre: "Widgets y noticias", que: "El panel de clima y noticias de la barra de tareas.", aviso: "El panel deja de abrirse. Los widgets de Vantel no cambian.", nivel: Nivel::Naranja, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Dsh", "AllowNewsAndInterests", 0, None)] },
    Ajuste { id: "juegos_grabar", grupo: GRUPOS[2], nombre: "Grabar juegos en segundo plano", que: "Windows graba por si quieres guardar los últimos segundos.", aviso: "No podrás guardar lo que acaba de pasar en un juego con la barra de Xbox.", nivel: Nivel::Naranja, acciones: &[
        Accion::Yo("System\\GameConfigStore", "GameDVR_Enabled", 0, Some(1)), Accion::Yo("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR", "AppCaptureEnabled", 0, Some(1))] },
    Ajuste { id: "segundo_plano_edge", grupo: GRUPOS[2], nombre: "Edge trabajando cerrado", que: "Microsoft Edge queda corriendo y se adelanta a abrir.", aviso: "Edge tarda un poco más en abrir y no avisa nada si está cerrado.", nivel: Nivel::Naranja, acciones: &[
        Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Edge", "StartupBoostEnabled", 0, None), Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Edge", "BackgroundModeEnabled", 0, None)] },

    Ajuste { id: "diagtrack", grupo: GRUPOS[3], nombre: "Servicio de telemetría (DiagTrack)", que: "El que junta y envía los datos de diagnóstico.", aviso: "Algunos logros de Xbox y el programa Windows Insider dejan de funcionar.", nivel: Nivel::Naranja, acciones: &[Accion::Servicio("DiagTrack", 2)] },
    Ajuste { id: "wap", grupo: GRUPOS[3], nombre: "Avisos WAP de telemetría", que: "Recibe órdenes de administración a distancia.", aviso: "Déjalo si el equipo lo administra tu trabajo o tu colegio.", nivel: Nivel::Naranja, acciones: &[Accion::Servicio("dmwappushservice", 3)] },
    Ajuste { id: "mapas", grupo: GRUPOS[3], nombre: "Mapas sin conexión", que: "Mantiene al día los mapas bajados.", aviso: "Los mapas guardados dejan de actualizarse.", nivel: Nivel::Naranja, acciones: &[Accion::Servicio("MapsBroker", 2)] },
    Ajuste { id: "tienda_demo", grupo: GRUPOS[3], nombre: "Modo de vitrina", que: "Muestra Windows en los equipos de las tiendas.", aviso: "", nivel: Nivel::Verde, acciones: &[Accion::Servicio("RetailDemo", 3)] },
    Ajuste { id: "registro_remoto", grupo: GRUPOS[3], nombre: "Registro remoto", que: "Deja que otro equipo cambie la configuración de este.", aviso: "", nivel: Nivel::Verde, acciones: &[Accion::Servicio("RemoteRegistry", 4)] },
    Ajuste { id: "fax", grupo: GRUPOS[3], nombre: "Fax", que: "Enviar y recibir faxes con un módem.", aviso: "", nivel: Nivel::Verde, acciones: &[Accion::Servicio("Fax", 3)] },
    Ajuste { id: "impresion", grupo: GRUPOS[3], nombre: "Cola de impresión", que: "Lo que manda los documentos a la impresora.", aviso: "No podrás imprimir, tampoco a PDF, hasta que lo devuelvas.", nivel: Nivel::Rojo, acciones: &[Accion::Servicio("Spooler", 2)] },
    Ajuste { id: "busqueda", grupo: GRUPOS[3], nombre: "Índice de búsqueda de Windows", que: "Lo que hace rápida la búsqueda de Windows y la de Outlook.", aviso: "Buscar en Windows, en Outlook y en algunas apps se pone muy lento o deja de encontrar. El buscador de Vantel no lo usa.", nivel: Nivel::Rojo, acciones: &[Accion::Servicio("WSearch", 2)] },
    Ajuste { id: "sysmain", grupo: GRUPOS[3], nombre: "Precarga de programas (SysMain)", que: "Deja en memoria lo que más usas.", aviso: "Tus programas abren más lento. Solo ayuda en equipos con disco duro mecánico y muy poca memoria.", nivel: Nivel::Rojo, acciones: &[Accion::Servicio("SysMain", 2)] },
    Ajuste { id: "windows_update", grupo: GRUPOS[3], nombre: "Actualizaciones automáticas de Windows", que: "Windows deja de bajar e instalar actualizaciones por su cuenta.", aviso: "Tu equipo queda sin parches de seguridad si no las buscas tú. Es la forma más común de terminar con un virus.", nivel: Nivel::Rojo, acciones: &[Accion::Equipo("SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate\\AU", "NoAutoUpdate", 1, None)] },
];

/// Protecciones que Vantel no apaga: se explican y se abren en Windows. (nombre, que, por que, enlace).
pub const PROTEGIDO: [(&str, &str, &str, &str); 4] = [
    ("Antivirus de Windows", "Revisa lo que abres y lo que bajas.", "Sin él, cualquier archivo malo corre sin aviso.", "windowsdefender://threat"),
    ("Firewall", "Decide qué programas reciben conexiones.", "Sin él, otros equipos de la red pueden entrar al tuyo.", "windowsdefender://network"),
    ("SmartScreen", "Avisa de descargas y páginas peligrosas.", "Es lo que detiene la mayoría de las estafas.", "windowsdefender://appbrowser"),
    ("Control de cuentas (UAC)", "Pregunta antes de cambiar el equipo.", "Sin él, un programa puede cambiar Windows sin que lo sepas.", "useraccountcontrolsettings.exe"),
];

pub fn buscar(id: &str) -> Option<&'static Ajuste> {
    LISTA.iter().find(|a| a.id == id)
}

pub fn estado(a: &Ajuste) -> Estado {
    let l: Vec<bool> = a.acciones.iter().filter_map(|x| x.leer().map(|v| x.hecha(v))).collect();
    match (l.is_empty(), l.iter().all(|x| *x)) {
        (true, _) => Estado::NoEsta,
        (_, true) => Estado::Apagado,
        _ => Estado::Encendido,
    }
}

// ---------------------------------------------------------------------------------------------
// Respaldo
// ---------------------------------------------------------------------------------------------

/// Como estaba cada cosa antes de que Cleaner la cambiara, por ajuste y en el orden de sus acciones.
#[derive(Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(transparent)]
pub struct Respaldo(pub BTreeMap<String, Vec<Option<Antes>>>);

fn archivo() -> std::path::PathBuf {
    crate::config::carpeta().join("cleaner.json")
}

impl Respaldo {
    pub fn cargar() -> Self {
        std::fs::read(archivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn guardar(&self) -> bool {
        let _ = std::fs::create_dir_all(crate::config::carpeta());
        serde_json::to_vec_pretty(self).is_ok_and(|b| crate::config::escribir_entero(&archivo(), &b).is_ok())
    }
    /// Se anota una vez: si ya habia respaldo, el que vale es el primero.
    pub fn anotar(&mut self, a: &Ajuste) {
        self.0.entry(a.id.into()).or_insert_with(|| a.acciones.iter().map(|x| x.leer()).collect());
    }
    /// A que valor vuelve la accion `i`.
    pub fn volver(&self, a: &Ajuste, i: usize) -> Antes {
        let guardado = self.0.get(a.id).and_then(|v| v.get(i)).copied().flatten();
        // Si ya estaba apagado cuando se anoto, «devolver» es dejarlo como viene Windows.
        guardado.filter(|g| *g != a.acciones[i].apagado()).unwrap_or_else(|| a.acciones[i].de_fabrica())
    }
}

/// Lo de esta persona, sin permisos. `si`: apagarlo. Devuelve si todo quedo como se pidio.
pub fn aplicar_mio(a: &Ajuste, si: bool, r: &Respaldo) -> bool {
    a.acciones.iter().enumerate().filter(|(_, x)| !x.admin()).fold(true, |ok, (i, x)| x.poner(if si { x.apagado() } else { r.volver(a, i) }) && ok)
}

// ---------------------------------------------------------------------------------------------
// Registro, servicios y tareas
// ---------------------------------------------------------------------------------------------

fn leer(raiz: HKEY, clave: &str, nombre: &str) -> Option<u32> {
    let (mut v, mut t) = (0u32, 4u32);
    unsafe { RegGetValueW(raiz, &HSTRING::from(clave), &HSTRING::from(nombre), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut t)) }.is_ok().then_some(v)
}

fn escribir(raiz: HKEY, clave: &str, nombre: &str, a: Antes) -> bool {
    let (k, n) = (HSTRING::from(clave), HSTRING::from(nombre));
    unsafe {
        match a {
            Antes::Valor(v) => RegSetKeyValueW(raiz, &k, &n, REG_DWORD.0, Some(&v as *const u32 as *const _), 4).is_ok(),
            Antes::Nada => {
                let r = RegDeleteKeyValueW(raiz, &k, &n);
                // 2 = no existia, que es justo lo que se quiere.
                r == ERROR_SUCCESS || r.0 == 2
            }
        }
    }
}

/// Cambia el inicio de un servicio; si queda apagado, tambien lo detiene.
fn servicio(nombre: &str, inicio: u32) -> bool {
    use windows::Win32::System::Services::*;
    unsafe {
        let Ok(m) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return false };
        let bien = match OpenServiceW(m, &HSTRING::from(nombre), SERVICE_CHANGE_CONFIG | SERVICE_STOP) {
            Ok(s) => {
                let bien = ChangeServiceConfigW(s, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), SERVICE_START_TYPE(inicio), SERVICE_ERROR(SERVICE_NO_CHANGE), None, None, None, None, None, None, None).is_ok();
                if bien && inicio == 4 {
                    let mut e = SERVICE_STATUS::default();
                    let _ = ControlService(s, SERVICE_CONTROL_STOP, &mut e);
                }
                let _ = CloseServiceHandle(s);
                bien
            }
            Err(_) => false,
        };
        let _ = CloseServiceHandle(m);
        bien
    }
}

/// Lee si una tarea esta activa y, si se pide, la cambia. None si no existe.
fn tarea(ruta: &str, poner: Option<bool>) -> Option<bool> {
    use windows::core::{Interface, VARIANT};
    use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_TRUE};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).ok()?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).ok()?;
        let (carpeta, nombre) = ruta.rsplit_once('\\')?;
        let t = s.GetFolder(&BSTR::from(if carpeta.is_empty() { "\\" } else { carpeta })).ok()?.GetTask(&BSTR::from(nombre)).ok()?;
        if let Some(on) = poner {
            t.SetEnabled(VARIANT_BOOL(if on { -1 } else { 0 })).ok()?;
        }
        let _ = s.cast::<windows::core::IUnknown>();
        Some(t.Enabled().ok()? == VARIANT_TRUE)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn catalogo_sano() {
        for a in LISTA {
            assert_eq!(LISTA.iter().filter(|x| x.id == a.id).count(), 1, "{}", a.id);
            assert!(GRUPOS.contains(&a.grupo) && !a.acciones.is_empty() && !a.que.is_empty(), "{}", a.id);
            // Lo que no es verde dice que se pierde.
            assert!(a.nivel == Nivel::Verde || !a.aviso.is_empty(), "{}", a.id);
            assert!(!a.id.contains([',', '=', ';', ' ']), "{}", a.id);
            for x in a.acciones {
                // Apagar algo y devolverlo no puede ser lo mismo (salvo lo que Windows ya trae apagado).
                assert!(x.apagado() != x.de_fabrica() || a.id == "registro_remoto", "{}: {x:?}", a.id);
            }
        }
        // Ninguna proteccion de Windows se apaga desde aqui.
        let t = format!("{:?}", LISTA.iter().flat_map(|a| a.acciones).collect::<Vec<_>>()).to_lowercase();
        for p in ["windefend", "defender", "mpssvc", "firewall", "smartscreen", "enablelua", "securityhealth", "wscsvc", "sense"] {
            assert!(!t.contains(p), "{p}");
        }
    }

    /// Ida y vuelta de verdad en el registro, en una clave propia.
    #[test]
    fn apaga_y_devuelve() {
        const K: &str = "Software\\Vantel\\PruebaCleaner";
        const A: Ajuste = Ajuste { id: "prueba", grupo: "", nombre: "", que: "", aviso: "", nivel: Nivel::Verde, acciones: &[Accion::Yo(K, "Existia", 0, Some(1)), Accion::Yo(K, "NoExistia", 1, None)] };
        assert!(escribir(HKEY_CURRENT_USER, K, "Existia", Antes::Valor(7)) && escribir(HKEY_CURRENT_USER, K, "NoExistia", Antes::Nada));
        let mut r = Respaldo::default();
        assert_eq!(estado(&A), Estado::Encendido);
        r.anotar(&A);
        assert!(aplicar_mio(&A, true, &r));
        assert_eq!(estado(&A), Estado::Apagado);
        // Volver a anotar no pisa lo que habia al principio.
        r.anotar(&A);
        assert_eq!(serde_json::from_str::<Respaldo>(&serde_json::to_string(&r).unwrap()).unwrap(), r);
        assert!(aplicar_mio(&A, false, &r));
        assert_eq!((leer(HKEY_CURRENT_USER, K, "Existia"), leer(HKEY_CURRENT_USER, K, "NoExistia")), (Some(7), None));
        // Sin respaldo, como viene Windows.
        assert!(aplicar_mio(&A, true, &r) && aplicar_mio(&A, false, &Respaldo::default()));
        assert_eq!(leer(HKEY_CURRENT_USER, K, "Existia"), Some(1));
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(K));
        }
    }
}

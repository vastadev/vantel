//! Vantel: barra superior para Windows 10 y 11.
//! Vantel by capataz.cl. Copyright (c) 2026 capataz.cl. Licencia GPL-3.0-or-later (ver LICENSE).

#![windows_subsystem = "windows"]

mod ajustes;
mod ajustes_indice;
mod kit;
mod descargas;
mod video;
mod visor;
mod visor_formatos;
mod ecualizador;
mod avances;
mod ortografia;
mod preguntar;
mod medios;
mod medios_mkv;
mod convertir;
mod menu;
mod imagenes;
mod musica;
#[cfg(test)]
mod kit_foto;
mod recorrido;
mod asistente;
mod recorte;
mod recorte_largo;
mod atajos;
mod colores_auto;
mod globo;
mod grabar;
mod alarmas;
mod audio;
mod brillo;
mod bt;
mod clima;
mod config;
mod i18n;
mod i18n_tablas;
mod i18n_ui;
mod datos;
mod desplegables;
mod diag;
mod guardian;
mod actualizacion;
mod actualizaciones;
mod paquetes;
mod fondos;
mod fondo_vivo;
mod lanzador;
mod lector;
mod mail;
mod explorador;
mod explorador_windows;
mod pdf;
mod buscador;
mod buscar_mas;
mod escritorios;
mod estante;
mod dock;
mod dock_extras;
mod dock_lado;
mod indice;
mod menu_inicio;
mod iconos;
mod inicio;
mod media;
mod notificaciones;
mod banners;
mod barra_extras;
mod bandeja;
mod notas;
mod editor;
mod asociaciones;
mod tema;
mod medida;
mod enviar;
mod temas_propios;
mod caracter;
mod aspecto;
mod modulos;
mod diseno;
mod anim;
mod temperatura;
mod google;
mod apps;
mod procesos;
mod campo;
mod portapapeles;
mod cierre;
mod radios;
mod red;
mod render;
mod sistema;
mod soporte;
mod propiedades;
mod empacar;
mod escritorio_menu;
mod escritorio_widgets;
mod tareas;
mod desinstalador;
mod limpiador;
mod actualizador;
mod notch;
mod notch_vistas;
mod notch_vivo;
mod interruptores;
mod accesible;
mod acomodar;
mod tinte;
mod espacio;
mod ayuda;

use std::cell::{Cell, RefCell};
use std::time::SystemTime;

use config::Config;
use render::{draw_text, icon_format, medir, medir_icono, rect, rgba, text_format, Gpu, Surface};
use sistema::{Sistema, TipoPlan};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) const CLASE: PCWSTR = w!("Vantel_Barra");
const TIMER_RELOJ: usize = 1;
const TIMER_CONFIG: usize = 2;
const TIMER_VIS: usize = 3;
/// Animacion del alto del desplegable.
const TIMER_ALTO: usize = 10;
/// Parpadeo del cursor del campo de texto.
const TIMER_CURSOR: usize = 12;
/// Cuadros de animacion (60 por segundo mientras algo se mueve).
const TIMER_ANIM: usize = 13;
/// Redibujo continuo del aviso de notificacion (su linea de tiempo).
const TIMER_TOAST: usize = 31;
/// Espera corta antes de abrir la vista previa de una app al pasar el mouse.
const TIMER_VISTA: usize = 14;
/// Revisa si el mouse salio del icono y de la vista previa para cerrarla.
const TIMER_VISTA_SALIDA: usize = 15;
/// true cuando el desplegable abierto es una vista previa abierta por pasar el mouse (se cierra sola).
static VISTA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Revisiones seguidas con el mouse fuera de la vista previa.
static SALIDAS_VISTA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

thread_local! {
    /// Paneles y avisos que se estan abriendo o cerrando: los dibuja el ciclo principal, un
    /// cuadro por refresco de pantalla (mas parejo que un temporizador de Windows, que salta).
    static ANIMADOS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// Corre un panel pegado para que el cuerpo y sus orejas queden dentro de la parte recta de la
/// barra (sin meterse bajo sus esquinas redondeadas).
fn limitar_pegado(a: &App, wr: &RECT, x: f32, w: f32, oreja: f32, d: f32) -> f32 {
    let b = &a.cfg.barra;
    let tm = tema::por_id(&b.estilo);
    let radio = if crate::tema::colores_propios(tm.id) || b.radio > 0.0 { b.radio * d } else { 8.0 * d };
    let izq = wr.left as f32 + b.margen_izquierda as f32 * d + radio + oreja;
    let der = wr.right as f32 - b.margen_derecha as f32 * d - radio - oreja - w;
    if der < izq {
        x
    } else {
        x.clamp(izq, der)
    }
}

/// Suma un panel al ciclo de animacion sincronizado con la pantalla.
fn animar_panel(h: HWND) {
    con_app(|a| a.anim.despertar());
    ANIMADOS.with(|v| {
        let mut v = v.borrow_mut();
        if !v.contains(&h) {
            v.push(h);
        }
    });
}

fn hay_paneles_animando() -> bool {
    ANIMADOS.with(|v| !v.borrow().is_empty())
}

/// Un cuadro de todos los paneles que se mueven. Devuelve true si dibujo algo.
fn cuadro_paneles() -> bool {
    let lista = ANIMADOS.with(|v| v.borrow().clone());
    if lista.is_empty() {
        return false;
    }
    let sigue = con_app(|a| {
        let r = a.cfg.animacion.rapidez();
        a.anim.paso(r)
    })
    .unwrap_or(false);
    let mut quitar = Vec::new();
    for h in lista {
        if unsafe { !IsWindow(h).as_bool() } {
            quitar.push(h);
            continue;
        }
        pintar(h);
        let k = format!("abrir:{}", h.0 as isize);
        let (cerrando, termino) = con_app(|a| (a.bars.iter().any(|b| b.hwnd == h && b.cerrando), a.anim.termino(&k))).unwrap_or((false, true));
        if termino {
            quitar.push(h);
            // Uno que termino de recogerse se destruye recien despues de su ultimo cuadro.
            if cerrando {
                destruir_panel(h);
            }
        }
    }
    ANIMADOS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|h| !quitar.contains(h));
        if !sigue {
            v.clear();
        }
    });
    true
}

/// Arranca los cuadros de animacion en una ventana.
fn animar(hwnd: HWND) {
    con_app(|a| a.anim.despertar());
    unsafe {
        SetTimer(hwnd, TIMER_ANIM, 16, None);
    }
}
/// Ctrl+Alt+B: con la barra "solo en el escritorio", la trae al frente (o la devuelve al fondo).
const HOTKEY_FRENTE: i32 = 2;
/// Alt+Espacio: abre el buscador flotante al centro de la pantalla (estilo Spotlight).
const HOTKEY_BUSCAR: i32 = 3;

/// La barra "solo en el escritorio" esta traida al frente con el atajo.
static AL_FRENTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// La barra reserva espacio (con "solo en el escritorio" nunca: quedaria un hueco vacio).
fn reserva_activa(b: &config::Barra) -> bool {
    b.reservar_espacio && !b.solo_escritorio && b.ocultar == "nunca" && !notch::solo()
}

/// Hay un menu de Vantel abierto.
fn menu_a_la_vista() -> bool {
    unsafe { FindWindowW(w!("Vantel_Menu"), None).is_ok_and(|h| IsWindowVisible(h).as_bool()) }
}

/// El monitor de una barra.
pub(crate) fn monitor_de_barra(h: HWND) -> Option<RECT> {
    con_app(|a| a.bars.iter().find(|b| b.hwnd == h && b.panel.is_none()).map(|b| b.monitor)).flatten()
}

/// Donde va la barra en el orden de las ventanas: encima de todo, o con "solo en el escritorio"
/// como una ventana normal, que las demas tapan (salvo traida al frente con Ctrl+Alt+B).
fn z_barra() -> HWND {
    let solo = con_app(|a| a.cfg.barra.solo_escritorio).unwrap_or(false);
    if solo && !AL_FRENTE.load(std::sync::atomic::Ordering::Relaxed) {
        return HWND_NOTOPMOST;
    }
    // Con notch, la barra va justo debajo de el (sigue siendo siempre-encima). Antes las dos
    // pedian ir "encima de todo" y se turnaban: el notch parpadeaba delante y detras.
    notch::ventanas().into_iter().find(|h| unsafe { IsWindowVisible(*h).as_bool() }).unwrap_or(HWND_TOPMOST)
}

/// Aplica el orden a todas las barras. `arriba`: ademas la sube sobre las ventanas normales
/// (al mostrar el escritorio o al cambiar la opcion).
fn ordenar_barras(arriba: bool) {
    let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none() && !b.oculta).map(|b| b.hwnd).collect()).unwrap_or_default();
    let z = z_barra();
    for h in hwnds {
        unsafe {
            let _ = SetWindowPos(h, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if arriba && z == HWND_NOTOPMOST {
                let _ = SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

/// Deja las barras justo debajo del notch (sin tocar nada mas).
pub fn barras_bajo_notch() {
    ordenar_barras(false);
}

/// Ctrl+Alt+B: alterna la barra al frente / de vuelta al escritorio.
fn alternar_frente() {
    if !con_app(|a| a.cfg.barra.solo_escritorio).unwrap_or(false) {
        return;
    }
    let ahora = !AL_FRENTE.load(std::sync::atomic::Ordering::Relaxed);
    AL_FRENTE.store(ahora, std::sync::atomic::Ordering::Relaxed);
    if !ahora {
        cerrar_panel();
    }
    ordenar_barras(false);
    if !ahora {
        // Devuelta al fondo: queda debajo de la ventana activa.
        let fg = unsafe { GetForegroundWindow() };
        let nuestra = con_app(|a| a.bars.iter().any(|b| b.hwnd == fg)).unwrap_or(true);
        if !fg.is_invalid() && !nuestra {
            let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect()).unwrap_or_default();
            for h in hwnds {
                unsafe {
                    let _ = SetWindowPos(h, fg, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
}
/// Elemento de la barra con la ultima notificacion.
const ID_CAPSULA: &str = "noti";
/// Elemento de aviso de actualizacion de Vantel en la barra (aparece solo cuando hay una nueva).
const ID_ACTUALIZACION: &str = "vantel_update";
/// Aviso de notificacion que sale de la barra (independiente del desplegable abierto).
pub(crate) const ID_TOAST: &str = "toast";
/// Desplegable del clic derecho en la barra.
pub(crate) const ID_MENU: &str = "menu";
const WM_APPBAR: u32 = WM_APP + 1;
/// "Mantener activo": el equipo no se suspende ni apaga la pantalla mientras este encendido.
static MANTENER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TICKS_RESERVA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn mantener_activo() -> bool {
    MANTENER.load(std::sync::atomic::Ordering::Relaxed)
}

/// Enciende o apaga "Mantener activo" (lo usan el widget y el menu del dock).
pub(crate) fn alternar_activo() {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE};
    let on = !mantener_activo();
    MANTENER.store(on, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let estado = if on { EXECUTION_STATE(ES_CONTINUOUS.0 | ES_SYSTEM_REQUIRED.0 | ES_DISPLAY_REQUIRED.0) } else { ES_CONTINUOUS };
        let _ = SetThreadExecutionState(estado);
    }
    pintar_todo();
}

/// Mensaje al hilo (sin ventana) para recrear las barras despues de un cambio de pantallas.
const WM_RECREAR_BARRAS: u32 = WM_APP + 20;
/// Mensaje al hilo: abrir el lanzador de apps (desde el menu del clic derecho).
pub(crate) const WM_ABRIR_LANZADOR: u32 = WM_APP + 30;
/// Evita encolar varias recreaciones cuando cada barra recibe WM_DISPLAYCHANGE.
static RECREAR_PENDIENTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const ID_FLECHA: &str = "__flecha";
/// Clave de animacion del giro de la flecha (0 cerrada, 1 abierta).
const CLAVE_FLECHA: &str = "flecha_abierta";

/// Gira la flecha de Desbordamiento hacia `objetivo` (1 abierta, 0 cerrada) en todas las barras.
fn girar_flecha(objetivo: f32) {
    con_app(|a| a.anim.ir(CLAVE_FLECHA, objetivo));
    let barras: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect()).unwrap_or_default();
    for b in barras {
        animar(b);
    }
}
const WM_SALIDA_MOUSE: u32 = 0x02A3;

/// Un elemento dibujado en la barra o en el panel de la flecha.
pub(crate) struct Item {
    pub id: String,
    pub icono: Option<char>,
    pub texto: String,
    pub color: D2D1_COLOR_F,
    /// Imagen en vez de icono: caratula de la musica o icono de una ventana.
    pub imagen: Option<Imagen>,
    /// Barras animadas del visualizador de sonido.
    pub visual: bool,
    /// Estilo de iconos de este elemento.
    pub estilo: String,
}

#[derive(Clone)]
pub(crate) enum Imagen {
    Portada(String, std::sync::Arc<Vec<u8>>),
    /// Caratula de fondo detras del texto (estilo YASB).
    Fondo(String, std::sync::Arc<Vec<u8>>),
    Icono(isize),
    /// Icono de la bandeja del sistema: (clave, version del icono, HICON).
    Bandeja(String, u32, isize),
}

struct Bar {
    hwnd: HWND,
    monitor: RECT,
    dpi: f32,
    surface: Option<Surface>,
    appbar: bool,
    /// None = barra; Some(id) = desplegable de ese widget (o de la flecha).
    panel: Option<String>,
    zonas: Vec<(String, D2D_RECT_F)>,
    hover: Option<String>,
    imagenes: std::collections::HashMap<String, windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    /// Oculta porque hay una app en pantalla completa en este monitor.
    oculta: bool,
    /// Desplegable que se esta cerrando con su animacion; ya no cuenta como abierto.
    cerrando: bool,
}

pub(crate) struct App {
    pub cfg: Config,
    /// Mediciones del equipo hechas en otro hilo.
    muestra: sistema::Muestra,
    cfg_mtime: Option<SystemTime>,
    pub gpu: Gpu,
    pub sis: Sistema,
    bars: Vec<Bar>,
    /// Meses de desplazamiento del calendario respecto al actual.
    pub cal_offset: i32,
    pub clima: clima::Clima,
    pub radios: radios::Radios,
    /// Ancho maximo visto de cada elemento, para que nada se mueva al cambiar los valores.
    anchos: std::collections::HashMap<String, f32>,
    pub media: media::Multimedia,
    pub bt: bt::Bluetooth,
    pub brillo: brillo::Brillo,
    medidor: audio::Medidor,
    pub vis: Vec<f32>,
    vis_t: f32,
    ultima_ventana: isize,
    pub reloj: alarmas::Reloj,
    pub inicio_confirmar: Option<String>,
    pub inicio_apagado: bool,
    pub apagado_en: Option<(std::time::Instant, String)>,
    pub portapapeles: portapapeles::Historial,
    pub notas: notas::Notas,
    pub tareas: notas::Tareas,
    pub apps: apps::Apps,
    pub google: google::Google,
    /// Dia elegido en el calendario (año, mes, dia).
    pub cal_dia: Option<(i32, i32, i32)>,
    /// Hora y minuto del evento nuevo.
    /// Evento abierto en el editor del reloj (nuevo o existente).
    pub ev_editor: Option<google::Borrador>,
    /// Evento con "borrar" pendiente de confirmar.
    pub ev_confirmar: Option<String>,
    /// Abrir el calendario en el proximo tic (despues de conectar Google).
    pub abrir_calendario: bool,
    /// Transiciones suaves (hover, entrada de paneles).
    pub anim: anim::Anim,
    /// Ultima ventana activa vista por el reloj rapido.
    ultimo_fg: isize,
    /// Firma de la ultima barra dibujada por el reloj de cada segundo.
    firma_barra: u64,
    /// El visualizador ya quedo quieto (sin sonido) en el cuadro anterior.
    vis_quieto: bool,
    pub procesos: procesos::Procesos,
    /// Campo de texto activo en el desplegable (notas o tareas).
    pub campo: Option<campo::Campo>,
    /// Minutos elegidos para apagar con temporizador.
    pub ajuste_apagado: u32,
    /// Alto al que se anima el desplegable abierto.
    alto_objetivo: i32,
}

/// Guarda lo escrito en el campo activo. `seguir`: en tareas nuevas deja el campo listo para otra.
pub(crate) fn confirmar_campo(app: &mut App, seguir: bool) {
    let Some(c) = app.campo.take() else { return };
    match c.destino {
        campo::Destino::NuevaNota => app.notas.escribir(None, &c.texto),
        campo::Destino::Nota(id) => app.notas.escribir(Some(id), &c.texto),
        campo::Destino::NuevaTarea => {
            let vacia = c.texto.trim().is_empty();
            app.tareas.escribir(None, &c.texto);
            if seguir && !vacia {
                app.campo = Some(campo::Campo::nuevo(campo::Destino::NuevaTarea, ""));
            }
        }
        campo::Destino::Tarea(id) => app.tareas.escribir(Some(id), &c.texto),
        // Los diálogos de Comprimir y Extraer tienen sus propios campos; nunca llegan a la barra.
        campo::Destino::Dialogo => {}
        // Los campos del editor de eventos solo guardan el texto en el borrador; se envia con Guardar.
        campo::Destino::EvTitulo | campo::Destino::EvLugar | campo::Destino::EvNota => {
            if let Some(b) = app.ev_editor.as_mut() {
                let t = c.texto.trim().to_string();
                match c.destino {
                    campo::Destino::EvTitulo => b.titulo = t,
                    campo::Destino::EvLugar => b.lugar = t,
                    _ => b.descripcion = t,
                }
                b.aviso = None;
            }
        }
    }
}

/// Da el teclado al desplegable cuando hay un campo activo, y repinta el cursor.
fn enfocar_campo() {
    let Some(h) = panel_hwnd() else { return };
    if con_app(|a| a.campo.is_some()).unwrap_or(false) {
        unsafe {
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(h);
            SetTimer(h, TIMER_CURSOR, 265, None);
        }
    }
}

/// Teclas especiales del campo. Devuelve true si la tecla se uso.
pub(crate) fn tecla_campo(vk: u16) -> bool {
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    let usada = con_app(|a| {
        let Some(c) = a.campo.as_mut() else { return false };
        match VIRTUAL_KEY(vk) {
            VK_RETURN if c.destino.multilinea() && !ctrl => c.insertar("\n"),
            VK_RETURN => confirmar_campo(a, true),
            VK_ESCAPE => {
                if c.destino.panel() == "tareas" && c.destino == campo::Destino::NuevaTarea {
                    confirmar_campo(a, false);
                } else {
                    a.campo = None;
                }
            }
            VK_BACK => c.atras(ctrl),
            VK_DELETE => c.adelante(),
            VK_LEFT => c.izq(ctrl),
            VK_RIGHT => c.der(ctrl),
            VK_HOME => c.inicio(),
            VK_END => c.fin(),
            VIRTUAL_KEY(0x56) if ctrl => {
                if let Some(t) = portapapeles::texto_actual() {
                    c.insertar(&t);
                }
            }
            _ => return false,
        }
        true
    })
    .unwrap_or(false);
    if usada {
        redimensionar_panel();
        if let Some(h) = panel_hwnd() {
            pintar(h);
        }
    }
    usada
}

/// Guarda la configuracion desde la barra sin que se recargue ni se cierre el desplegable.
pub(crate) fn guardar_cfg(app: &mut App) {
    config::guardar(&app.cfg);
    app.cfg_mtime = config::modificado();
}

pub(crate) fn lugar(c: &Config) -> clima::Lugar {
    let activo = c.notch.activo || c.widgets.iter().any(|w| w.id == "clima" && w.activo);
    clima::Lugar { activo, automatico: c.clima.automatico, ciudad: c.clima.ciudad.clone(), lat: c.clima.latitud, lon: c.clima.longitud }
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Deslizador que se esta arrastrando (sigue funcionando aunque el mouse salga del desplegable).
    static ARRASTRE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Iconos de ventana que no se pudieron obtener (para no reintentar en cada cuadro).
    static SIN_ICONO: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
}

fn con_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn main() {
    let codigo = match correr() {
        Ok(()) => 0,
        Err(e) => {
            // Antes solo se veia «codigo 1» en el registro del guardian, sin el motivo.
            config::log(&format!("Vantel se cerró con error: {e} ({})", std::env::args().skip(1).collect::<Vec<_>>().join(" ")));
            1
        }
    };
    // Todo lo que habia que guardar ya se guardo. Si Windows suelta los objetos de la grafica al
    // cerrar, lo hace en mal orden y el proceso termina con error (0x87A): se corta aqui.
    unsafe {
        let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), codigo);
    }
}

fn correr() -> Result<()> {
    // Diagnostico: anota cualquier panic en panic.log antes de abortar.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("PANIC: {info}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::config::carpeta().join("panic.log")) {
            use std::io::Write;
            let _ = writeln!(f, "{msg}");
        }
    }));
    // Id propio para que Windows agrupe y muestre el icono correcto en la barra de tareas.
    unsafe {
        // Cada app de la suite (Archivos, Notas, PDF, Tareas, Desinstalador) con su propio id:
        // Windows no la agrupa con Vantel y le pone su icono.
        let id = asociaciones::app_de_este_proceso().map(|a| a.3).unwrap_or("Capataz.Vantel");
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&windows::core::HSTRING::from(id));
    }
    // Lo usa el desinstalador antes de quitar los archivos.
    if std::env::args().any(|a| a == "--cerrar") {
        cierre::cerrar_vantel();
        return Ok(());
    }
    // Modo rescate (lo usa tambien el desinstalador): devuelve la barra de tareas de Windows
    // tal como estaba, quita el autoinicio y sale, sin abrir guardian ni barra.
    if std::env::args().any(|a| a == "--restaurar") {
        config::fijar_autoinicio(false);
        dock::restaurar_barra_windows();
        asociaciones::quitar_todo();
        mail::avisos::quitar_tareas();
        descargas::puente::desconectar();
        return Ok(());
    }
    // Deja a Vantel en «Abrir con» y sale.
    if std::env::args().any(|a| a == "--registrar") {
        let _ = config::cargar();
        asociaciones::registrar();
        return Ok(());
    }
    // El ayudante con permisos de Cleaner: hace lo suyo y termina, sin tocar nada mas.
    if std::env::args().nth(1).as_deref() == Some(limpiador::admin::BANDERA) {
        limpiador::admin::ejecutar();
    }
    // Una app que la persona no instalo (o quito): lo explica y ofrece instalarla.
    if modulos::atajar() {
        return Ok(());
    }
    // Sin argumentos especiales, este proceso es el guardian y la barra corre en un proceso hijo.
    if guardian::corresponde() {
        guardian::ejecutar();
        return Ok(());
    }
    let t0 = std::time::Instant::now();
    let mut tiempos = String::new();
    let mut marca = |paso: &str| tiempos.push_str(&format!(" {paso}={}ms", t0.elapsed().as_millis()));
    diag::iniciar();
    // Cleaner. Las banderas de las apps que reune siguen sirviendo (accesos directos de antes).
    if std::env::args().skip(1).any(|a| matches!(a.as_str(), "--cleaner" | "--desinstalador" | "--actualizador" | "--espacio")) {
        limpiador::ejecutar();
        return Ok(());
    }
    if let Some(i) = std::env::args().position(|a| a == "--explorador") {
        let ruta = std::env::args().nth(i + 1).map(std::path::PathBuf::from);
        explorador::ejecutar(ruta);
        return Ok(());
    }
    // Lanzadores (VantelNotas.exe, VantelPDF.exe, VantelTareas.exe…): si vienen sin su bandera
    // (por ejemplo desde «Abrir con»), el archivo es el primer argumento.
    if let Some(modo) = asociaciones::modo_por_nombre() {
        // Solo si no viene otra orden (--propiedades, --comprimir…): esas se atienden abajo aunque
        // el proceso que las pidio fuera, por ejemplo, VantelArchivos.exe.
        if !std::env::args().skip(1).any(|a| a.starts_with("--")) {
            let ruta = std::env::args().nth(1).filter(|a| !a.starts_with("--")).map(std::path::PathBuf::from);
            match modo {
                "--pdf" => pdf::ejecutar(ruta),
                "--notas" => editor::ejecutar(ruta),
                "--explorador" => explorador::ejecutar(ruta),
                "--tareas" => {
                    let _ = config::cargar();
                    tareas::ejecutar();
                }
                "--descargas" => descargas::ejecutar(),
                "--video" => video::ejecutar(),
                "--imagenes" => visor::ejecutar(),
                "--musica" => musica::ejecutar(),
                "--mail" => mail::ejecutar(),
                _ => limpiador::ejecutar(),
            }
            return Ok(());
        }
    }
    if let Some(i) = std::env::args().position(|a| a == "--notas") {
        let ruta = std::env::args().nth(i + 1).map(std::path::PathBuf::from);
        editor::ejecutar(ruta);
        return Ok(());
    }
    if let Some(i) = std::env::args().position(|a| a == "--pdf") {
        let ruta = std::env::args().nth(i + 1).map(std::path::PathBuf::from);
        pdf::ejecutar(ruta);
        return Ok(());
    }
    // Las ventanas sueltas (dialogos y tareas) leen la config para usar el idioma elegido.
    if std::env::args().any(|a| a == "--tareas" || a == "--comprimir" || a == "--extraer" || a == "--convertir" || a == "--propiedades") {
        let _ = config::cargar();
    }
    if std::env::args().any(|a| a == "--tareas") {
        tareas::ejecutar();
        return Ok(());
    }
    for (bandera, f) in [("--descargas", descargas::ejecutar as fn()), ("--video", video::ejecutar), ("--imagenes", visor::ejecutar), ("--musica", musica::ejecutar), ("--mail-fondo", mail::ejecutar_fondo), ("--mail", mail::ejecutar)] {
        if std::env::args().any(|a| a == bandera) {
            f();
            return Ok(());
        }
    }
    if std::env::args().any(|a| a == "--convertir") {
        convertir::ejecutar();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--extraer") {
        empacar::extraer();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--comprimir") {
        empacar::comprimir();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--asistente") {
        let _ = config::cargar();
        asistente::ejecutar();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--recorrido") {
        let _ = config::cargar();
        recorrido::ejecutar();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--propiedades") {
        propiedades::ejecutar();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--configurar") {
        // Antes de crear la ventana: de aqui sale el idioma de su titulo.
        let _ = config::cargar();
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _m = CreateMutexW(None, true, w!("Local\\Vantel_ajustes"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(h) = FindWindowW(w!("Window Class"), crate::i18n::w("Vantel Ajustes")) {
                    let _ = ShowWindow(h, SW_RESTORE);
                    let _ = SetForegroundWindow(h);
                }
                return Ok(());
            }
        }
        ajustes::ejecutar();
        return Ok(());
    }
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\Vantel_instancia_unica"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        menus_oscuros();

        let hinst = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASE,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        // OLE (incluye COM de un solo hilo): lo necesita el estante para soltar y arrastrar.
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        // Primera instalacion (aun no hay config): autoinicio activado de fabrica (recomendado).
        let es_nuevo = !config::ruta().exists();
        let mut cfg = config::cargar();
        // La opcion vieja del doble clic en carpetas pasa a ser el reemplazo completo.
        if asociaciones::quitar_carpetas_predeterminadas() && !cfg.explorador.reemplazar {
            cfg.explorador.reemplazar = true;
            config::guardar(&cfg);
        }
        {
            let c = cfg.clone();
            std::thread::spawn(move || {
                modulos::limpiar_apartados();
                asociaciones::revisar_al_iniciar();
                modulos::sincronizar(&c);
            });
        }
        marca("config");
        estante::iniciar(cfg.estante.vaciar_al_cerrar);
        paquetes::configurar(&cfg.paquetes, cfg.widgets.iter().any(|w| w.id == "paquetes" && w.activo));
        // si Vantel corre desde la carpeta del instalador, el
        // instalador ya decidio el autoinicio con su casilla; no se pisa esa eleccion.
        let instalado = std::env::current_exe()
            .map(|e| e.to_string_lossy().to_lowercase().contains("\\programs\\vantel\\"))
            .unwrap_or(false);
        if es_nuevo && !instalado {
            config::fijar_autoinicio(true);
            config::log("Primera instalacion: autoinicio con Windows activado (recomendado).");
        }
        actualizacion::iniciar();
        // Recien instalado: el asistente. Recien actualizado a una version grande: lo nuevo.
        recorrido::al_iniciar(es_nuevo);
        marca("previo");
        let gpu = Gpu::new()?;
        marca("gpu");
        if gpu.iconos.is_none() {
            config::log("No se pudieron cargar las fuentes de iconos (requiere Windows 10 1703 o superior).");
        }
        let muestra = sistema::medir_en_segundo_plano();
        let sis = Sistema::liviano();
        marca("sis");
        let clima_ = clima::Clima::new(lugar(&cfg));
        let media_ = media::Multimedia::new();
        marca("media");
        let bt_ = bt::Bluetooth::new();
        marca("bt");
        let medidor = audio::Medidor::new();
        marca("audio");
        let portapapeles_ = portapapeles::Historial::cargar();
        let notas_ = notas::Notas::cargar();
        let tareas_ = notas::Tareas::cargar();
        marca("datos");
        let google_ = google::Google::iniciar();
        APP.with(|a| *a.borrow_mut() = Some(App { muestra, cfg_mtime: config::modificado(), gpu, sis, bars: Vec::new(), cal_offset: 0, clima: clima_, radios: radios::Radios::default(), anchos: Default::default(), media: media_, bt: bt_, brillo: brillo::Brillo::default(), medidor, vis: Vec::new(), vis_t: 0.0, ultima_ventana: 0, reloj: alarmas::Reloj { ajuste_tmr: 10, ..Default::default() }, inicio_confirmar: None, inicio_apagado: false, apagado_en: None, portapapeles: portapapeles_, notas: notas_, tareas: tareas_, apps: Default::default(), google: google_, cal_dia: None, ev_editor: None, ev_confirmar: None, abrir_calendario: false, anim: Default::default(), ultimo_fg: 0, vis_quieto: false, firma_barra: 0, procesos: Default::default(), campo: None, ajuste_apagado: 45, alto_objetivo: 0, cfg }));
        marca("app");
        crear_barras();
        marca("barras");
        // Presentacion: el logo de Inicio llega girando a su lugar.
        animar_logo(0.0, Some(1.0));
        // Si Vantel se cerro de golpe con la barra de Windows oculta, se devuelve antes de seguir.
        dock::sincronizar_inicio();
        escritorio_widgets::sincronizar();
        marca("dock");
        // Menu Inicio propio: gancho de la tecla Windows e indice del buscador en segundo plano.
        menu_inicio::instalar_gancho();
        con_app(menu_inicio::asegurar_suite);
        menu_inicio::sincronizar();
        menu_inicio::precarga::iniciar();
        marca("inicio");
        // Menu propio del clic derecho en el escritorio (si esta activo).
        escritorio_menu::sincronizar(con_app(|a| a.cfg.fondos.menu_propio).unwrap_or(false));
        // Vantel en lugar del Explorador de Windows (si esta activo).
        explorador_windows::sincronizar(con_app(|a| a.cfg.explorador.reemplazar).unwrap_or(false));
        // Fondo de pantalla de Vantel (si esta activo).
        if let Some(f) = con_app(|a| a.cfg.fondos.clone()) {
            fondos::aplicar(&f);
        }
        // Solo la lista de apps (liviana); los archivos se indexan recien al abrir el menu Inicio.
        marca("fondo");
        indice::iniciar_apps();
        notificaciones::iniciar();
        con_app(|a| banners::sincronizar(&a.cfg));
        marca("notis");
        if app_bandeja_activa() {
            bandeja::iniciar();
        }
        marca("bandeja");
        con_app(|a| a.radios.actualizar());
        marca("radios");
        con_app(|a| a.brillo.actualizar());
        marca("brillo");
        config::log(&format!("Arranque:{tiempos}"));

        // Ctrl+Alt+Q ya no cierra Vantel: en los teclados en espanol AltGr+Q es la arroba, y
        // Windows la ve como Ctrl+Alt+Q. Se sale desde el menu del clic derecho.
        if RegisterHotKey(None, HOTKEY_FRENTE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'B' as u32).is_err() {
            config::log("No se pudo registrar Ctrl+Alt+B (otra app ya lo usa).");
        }
        registrar_buscador();

        // Bucle principal. Con el dock animandose se atiende primero TODO lo pendiente (mouse,
        // teclado, barra, temporizadores) y recien despues se dibuja un cuadro, como en un juego.
        // Antes cada cuadro se encargaba como mensaje y tapaba al mouse y a los temporizadores:
        // al pasar el mouse por el dock se trababan las dos barras.
        let mut msg = MSG::default();
        'principal: loop {
            if dock::animando() || hay_paneles_animando() || notch::animando() || barra_extras::animando() {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT || !procesar(&msg) {
                        break 'principal;
                    }
                }
                let dibujo = cuadro_paneles() | notch::cuadro() | barra_extras::cuadro();
                if dock::animando() {
                    // El dock espera el refresco de pantalla por los dos.
                    dock::bucle();
                } else if dibujo {
                    let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                }
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() || !procesar(&msg) {
                    break;
                }
            }
        }
        // Se sale a proposito: el guardian no debe volver a abrir la barra. Se avisa primero,
        // antes de cualquier limpieza que pudiera fallar.
        guardian::marcar_salida();
        grabar::terminar();
        dock::quitar();
        escritorio_widgets::quitar();
        bandeja::detener();
        explorador_windows::detener();
        // Sin Vantel, los avisos los vuelve a mostrar Windows.
        banners::devolver();
        portapapeles::terminar();
        // El escritorio vuelve a quedar como estaba: fondo de Windows e iconos a la vista.
        fondo_vivo::quitar();
        fondo_vivo::iconos(true);
        destruir_todo();
        // Se termina el proceso de una vez, sin esperar a que se liberen solos los objetos de
        // la grafica y del video (algunos fallaban al cerrarse y el proceso quedaba con error).
        std::process::exit(0);
    }
    Ok(())
}

/// Hilo con nombre: asi se puede ver cual gasta, con cualquier visor de procesos.
pub(crate) fn hilo(nombre: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(nombre.into()).spawn(f) {
        config::log(&format!("No se pudo crear el hilo {nombre}: {e}"));
    }
}

/// Atiende un mensaje del hilo principal. Devuelve false si hay que salir de Vantel.
unsafe fn procesar(msg: &MSG) -> bool {
    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_FRENTE {
        alternar_frente();
        return true;
    }
    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_BUSCAR {
        buscador::alternar();
        return true;
    }
    if msg.message == menu_inicio::WM_ABRIR_INICIO {
        menu_inicio::alternar(None);
        return true;
    }
    if msg.message == WM_ABRIR_LANZADOR {
        lanzador::alternar();
        return true;
    }
    if msg.message == WM_RECREAR_BARRAS {
        // Se hace aqui, fuera de cualquier wndproc, para no destruir una ventana mientras procesa un mensaje.
        RECREAR_PENDIENTE.store(false, std::sync::atomic::Ordering::SeqCst);
        destruir_todo();
        dock::quitar();
        con_app(|a| a.anchos.clear());
        crear_barras();
        dock::sincronizar();
        return true;
    }
    let _ = TranslateMessage(msg);
    let t0 = std::time::Instant::now();
    DispatchMessageW(msg);
    diag::mensaje(msg.hwnd, msg.message, msg.wParam.0, t0.elapsed());
    true
}

fn monitores() -> Vec<(RECT, bool)> {
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let v = &mut *(data.0 as *mut Vec<(RECT, bool)>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(hm, &mut mi).as_bool() {
            v.push((mi.rcMonitor, mi.dwFlags & MONITORINFOF_PRIMARY != 0));
        }
        TRUE
    }
    let mut v: Vec<(RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn nueva_ventana(x: i32, y: i32, w: i32, h: i32, panel: bool) -> Option<HWND> {
    let _ = panel;
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let h = CreateWindowExW(ex, CLASE, if panel { w!("Vantel panel") } else { w!("Vantel") }, WS_POPUP, x, y, w, h, None, None, hinst, None).ok()?;
        // Barra y paneles aceptan cosas arrastradas (solo las usa el estante).
        estante::registrar(h);
        Some(h)
    }
}

fn crear_barras() {
    notch::fijar_solo(con_app(|a| a.cfg.notch.activo && a.cfg.notch.barra == "solo").unwrap_or(false));
    let todos = con_app(|a| a.cfg.barra.todos_los_monitores).unwrap_or(true);
    let mons: Vec<RECT> = monitores().into_iter().filter(|(_, p)| todos || *p).map(|(r, _)| r).collect();
    for m in mons {
        let Some(hwnd) = nueva_ventana(m.left, m.top, m.right - m.left, 40, false) else { continue };
        let dpi = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        con_app(|a| a.bars.push(Bar { hwnd, monitor: m, dpi, surface: None, appbar: false, panel: None, zonas: Vec::new(), hover: None, imagenes: Default::default(), oculta: false, cerrando: false }));
        aplicar_geometria(hwnd);
        unsafe {
            // "Solo notch": la barra existe (lleva los relojes internos) pero no se ve.
            let _ = ShowWindow(hwnd, if notch::solo() { SW_HIDE } else { SW_SHOWNOACTIVATE });
            SetTimer(hwnd, TIMER_RELOJ, 1000, None);
            SetTimer(hwnd, TIMER_CONFIG, 150, None);
            SetTimer(hwnd, TIMER_VIS, 40, None);
        }
        pintar(hwnd);
    }
    if let Some(h) = con_app(|a| a.bars.first().map(|b| b.hwnd)).flatten() {
        portapapeles::escuchar(h);
    }
    notch::sincronizar();
}

fn destruir_todo() {
    notch::quitar();
    let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().map(|b| b.hwnd).collect()).unwrap_or_default();
    for h in hwnds {
        quitar_appbar(h);
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    con_app(|a| a.bars.clear());
}

fn es_panel(hwnd: HWND) -> bool {
    con_app(|a| a.bars.iter().any(|b| b.hwnd == hwnd && b.panel.is_some())).unwrap_or(false)
}

/// La ventana es el desplegable `id` abierto.
pub(crate) fn es_panel_de(hwnd: HWND, id: &str) -> bool {
    con_app(|a| a.bars.iter().any(|b| b.hwnd == hwnd && !b.cerrando && b.panel.as_deref() == Some(id))).unwrap_or(false)
}

/// El punto de pantalla `pt` cae sobre la zona `id` de la ventana.
pub(crate) fn sobre_zona(hwnd: HWND, mut pt: POINT, id: &str) -> bool {
    unsafe {
        let _ = ScreenToClient(hwnd, &mut pt);
    }
    let (x, y) = (pt.x as f32, pt.y as f32);
    con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).is_some_and(|b| b.zonas.iter().any(|(z, r)| z == id && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom))).unwrap_or(false)
}

/// Abre el panel del estante desde esa barra (si no esta abierto ya).
pub(crate) fn abrir_estante(barra: HWND) {
    if panel_id().as_deref() != Some("estante") {
        abrir_panel(barra, "estante");
    }
}

/// Algo cambio en el estante: repinta la barra (contador) y el panel abierto.
pub(crate) fn refrescar_estante() {
    if panel_id().as_deref() == Some("estante") {
        redimensionar_panel();
    }
    pintar_todo();
}

fn geometria(cfg: &config::Barra, m: RECT, dpi: f32) -> RECT {
    let s = |v: u32| (v as f32 * dpi).round() as i32;
    RECT { left: m.left, top: m.top, right: m.right, bottom: m.top + s(cfg.margen_arriba + cfg.alto + cfg.margen_abajo) }
}

fn aplicar_geometria(hwnd: HWND) {
    let Some(Some((cfg, m, dpi))) = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd && b.panel.is_none()).map(|b| (a.cfg.barra.clone(), b.monitor, b.dpi))) else { return };
    let _ = dpi;
    render::desenfoque(hwnd, tema::por_id(&cfg.estilo).desenfoque);
    let mut r = geometria(&cfg, m, dpi);
    if reserva_activa(&cfg) {
        // Windows puede mover la barra si hay otra reservando arriba: se usa la posicion que confirma.
        let final_ = poner_appbar(hwnd, r, 0);
        let alto = r.bottom - r.top;
        r.top = final_.top;
        r.bottom = final_.top + alto;
    } else {
        quitar_appbar(hwnd);
    }
    unsafe {
        let _ = SetWindowPos(hwnd, z_barra(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
    }
}

/// Reserva el espacio de la barra. `ajuste` suma o resta pixeles al espacio reservado.
fn poner_appbar(hwnd: HWND, r: RECT, ajuste: i32) -> RECT {
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, rc: r, ..Default::default() };
        let ya = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).map(|b| b.appbar).unwrap_or(false)).unwrap_or(false);
        let alto_reserva = (r.bottom - r.top + ajuste).max(0);
        // La reserva de una ventana ya registrada no cambia (comprobado):
        // cuando cambia la altura pedida, revisar_config recrea la ventana entera.
        // Aqui solo se registra si falta.
        if !ya {
            registrar_appbar(hwnd, r);
        }
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        abd.rc.bottom = abd.rc.top + alto_reserva;
        SHAppBarMessage(ABM_SETPOS, &mut abd);
        if !ya {
            avisar_area_trabajo();
        }
        abd.rc
    }
}

/// Registra la barra para reservar espacio, limpiando registros pegados. Si una
/// instancia anterior cerro mal (taskkill, crash), Windows puede guardar una o MAS
/// reservas viejas para el mismo hwnd reutilizado y ABM_NEW falla (se
/// midieron dos registros pegados a la vez y NEW fallo hasta con 4 REMOVE de por
/// medio desde fuera). Se alterna NEW/REMOVE unas veces; aunque falle, el
/// QUERYPOS/SETPOS de poner_appbar igual actualiza la reserva del registro viejo.
fn registrar_appbar(hwnd: HWND, r: RECT) {
    for _ in 0..3 {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, rc: r, ..Default::default() };
        unsafe {
            if SHAppBarMessage(ABM_NEW, &mut abd) != 0 {
                con_app(|a| a.bars.iter_mut().filter(|b| b.hwnd == hwnd).for_each(|b| b.appbar = true));
                return;
            }
            SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }
    config::log("Windows no acepto registrar la barra para reservar espacio (ABM_NEW, 3 intentos).");
}

/// Pregunta a Windows donde iria la barra ahora (sin reservar ni avisar a nadie)
/// y dice si es distinto de donde esta.
fn reserva_cambio(hwnd: HWND) -> bool {
    let Some(Some((cfg, m, dpi, ya))) = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd && b.panel.is_none()).map(|b| (a.cfg.barra.clone(), b.monitor, b.dpi, b.appbar))) else { return false };
    if !reserva_activa(&cfg) || !ya {
        return false;
    }
    let r = geometria(&cfg, m, dpi);
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, rc: r, ..Default::default() };
        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        let mut actual = RECT::default();
        if GetWindowRect(hwnd, &mut actual).is_err() {
            return true;
        }
        abd.rc.top != actual.top || abd.rc.left != actual.left || abd.rc.right != actual.right
    }
}

/// Verifica que la reserva de cada barra exista y tenga la medida pedida, y la repara
/// si Windows la perdio, la duplico o la dejo congelada (se reporto
/// dos veces el espacio mal reservado; la causa son cierres malos que dejan registros
/// viejos). Corre cada ~5 s desde TIMER_CONFIG; no toca nada si todo esta bien.
fn verificar_reservas() {
    let barras: Vec<(HWND, RECT, i32)> = con_app(|a| {
        a.bars.iter().filter(|b| b.panel.is_none() && b.appbar).map(|b| {
            (b.hwnd, geometria(&a.cfg.barra, b.monitor, b.dpi), 0)
        }).collect()
    }).unwrap_or_default();
    let mut todas_sanas = true;
    for (hwnd, r, ajuste) in barras {
        let alto = (r.bottom - r.top + ajuste).max(0);
        let (sano, _vacio) = unsafe {
            let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, rc: r, ..Default::default() };
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            // El alto no se compara: QUERYPOS devuelve el alto de la ventana, no el reservado, y con
            // un "Ajuste del espacio" distinto de 0 la reserva parecia siempre mala. Se reparaba y
            // recreaba la barra cada 5 s (las ventanas saltaban) y el ajuste no quedaba nunca. El
            // alto se comprueba con el area de trabajo, abajo.
            let _ = alto;
            (abd.rc.top == r.top && abd.rc.left == r.left && abd.rc.right == r.right, abd.rc.bottom <= abd.rc.top)
        };
        // En el monitor principal ademas se mide la workarea: si su tope no calza con el
        // final de la barra, la reserva se perdio (ventanas bajo la barra) o hay una
        // reserva duplicada/congelada ocupando de mas.
        let wa_mal = r.left == 0 && r.top == 0 && unsafe {
            let mut wa = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            // La reserva termina en el final de la barra mas el ajuste (antes no se sumaba el ajuste).
            wr.bottom > 0 && wa.top != wr.bottom + ajuste
        };
        if sano && !wa_mal {
            REPAROS_RESERVA.with(|v| v.borrow_mut().retain(|(h, _)| *h != hwnd.0 as isize));
            continue;
        }
        todas_sanas = false;
        // Pasada 1: re-aplicar por si fue un roce. Pasadas 2-3: recrear la ventana entera,
        // porque la reserva de una ventana registrada no cambia y un hwnd nuevo la fija bien
        // (comprobado). Nunca se quita el registro a mano: eso dejaba la
        // reserva en 0 y las ventanas se metian bajo la barra.
        let pasada = REPAROS_RESERVA.with(|v| {
            let mut v = v.borrow_mut();
            if let Some(e) = v.iter_mut().find(|(h, _)| *h == hwnd.0 as isize) {
                e.1 += 1;
                e.1
            } else {
                v.push((hwnd.0 as isize, 1));
                1
            }
        });
        if pasada == 1 {
            aplicar_geometria(hwnd);
        } else {
            // antes el contador volvia a 0 al recrear y esto se repetia
            // para siempre; y se recreaba dentro del wndproc de la propia barra (posible causa
            // del 0xC0000374). Ahora se recrea fuera (WM_RECREAR_BARRAS) y, tras 2 recreaciones
            // sin arreglo, se espera 10 minutos antes de volver a intentar.
            REPAROS_RESERVA.with(|v| v.borrow_mut().clear());
            if permitir_recreacion(&RECREACIONES_BARRA, "barra") {
                pedir_recrear_barras();
            }
            return;
        }
    }
    if todas_sanas {
        RECREACIONES_BARRA.with(|c| c.set((0, None)));
    }
    dock::verificar_reserva();
}

thread_local! {
    /// Pasadas de reparo de la reserva por barra (hwnd, pasadas), para quitar capas
    /// duplicadas de a una y rendirse si el espacio extra no es nuestro.
    static REPAROS_RESERVA: std::cell::RefCell<Vec<(isize, u8)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Recreaciones seguidas sin que la reserva quede bien, y desde cuando se espera.
    static RECREACIONES_BARRA: std::cell::Cell<(u32, Option<std::time::Instant>)> = const { std::cell::Cell::new((0, None)) };
}

/// Decide si se puede recrear otra vez: maximo 2 recreaciones seguidas sin arreglo; despues
/// se espera 10 minutos (se anota una sola vez en el log) y se vuelve a probar.
pub(crate) fn permitir_recreacion(c: &'static std::thread::LocalKey<std::cell::Cell<(u32, Option<std::time::Instant>)>>, que: &str) -> bool {
    let (n, desde) = c.with(|c| c.get());
    if let Some(t) = desde {
        if t.elapsed().as_secs() < 600 {
            return false;
        }
        c.with(|c| c.set((0, None)));
    } else if n >= 2 {
        config::log(&format!("La reserva de la {que} no calzo tras recrearla 2 veces; puede ser de otra app. Se reintenta en 10 minutos."));
        c.with(|c| c.set((n, Some(std::time::Instant::now()))));
        return false;
    }
    c.with(|c| c.set((c.get().0 + 1, None)));
    true
}

/// Pide recrear barras y dock desde el bucle de mensajes, nunca dentro de un wndproc.
pub(crate) fn pedir_recrear_barras() {
    if !RECREAR_PENDIENTE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        unsafe {
            let _ = PostMessageW(None, WM_RECREAR_BARRAS, WPARAM(0), LPARAM(0));
        }
    }
}

fn quitar_appbar(hwnd: HWND) {
    let ya = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).map(|b| b.appbar).unwrap_or(false)).unwrap_or(false);
    if !ya {
        return;
    }
    unsafe {
        let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
        // Puede haber mas de un registro pegado para este hwnd: se quitan todas las capas.
        for _ in 0..4 {
            if SHAppBarMessage(ABM_REMOVE, &mut abd) == 0 {
                break;
            }
        }
    }
    con_app(|a| a.bars.iter_mut().filter(|b| b.hwnd == hwnd).for_each(|b| b.appbar = false));
    avisar_area_trabajo();
}

static PASADAS_ICONOS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Tras reservar o soltar el espacio: avisa a Windows del area de trabajo para que las ventanas
/// maximizadas se acomoden al tiro (antes "No tapar las ventanas" a veces no se notaba hasta
/// reiniciar) y revisa unos segundos que los iconos ocultos del escritorio sigan ocultos.
pub(crate) fn avisar_area_trabajo() {
    unsafe {
        let mut wa = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() {
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&wa as *const RECT as *mut _), SPIF_SENDCHANGE);
        }
    }
    pedir_revision_iconos();
}

/// Ventanas maximizadas que no quedaron calzadas con el area de trabajo nueva (Windows no
/// siempre las mueve al cambiar la reserva): se ajustan sin activarlas. Antes habia que cerrar
/// y abrir las apps para que tomaran el "Ajuste del espacio para las ventanas".
fn reajustar_maximizadas() {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HWND>)).push(h);
        TRUE
    }
    let mut todas: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut todas as *mut _ as isize));
    }
    let propio = std::process::id();
    for h in todas {
        unsafe {
            if !IsWindowVisible(h).as_bool() || !IsZoomed(h).as_bool() {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == propio {
                continue;
            }
            let hm = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(hm, &mut mi).as_bool() {
                continue;
            }
            let (mut wr, mut vis) = (RECT::default(), RECT::default());
            if GetWindowRect(h, &mut wr).is_err() {
                continue;
            }
            // Borde visible (sin la sombra invisible de Windows 10/11).
            if windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS, &mut vis as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
                vis = wr;
            }
            let w = mi.rcWork;
            if (vis.top - w.top).abs() <= 1 && (vis.bottom - w.bottom).abs() <= 1 && (vis.left - w.left).abs() <= 1 && (vis.right - w.right).abs() <= 1 {
                continue;
            }
            // Solo las que siguen en su monitor de siempre, ocupando casi todo (no juegos ni raras).
            if vis.right - vis.left < (w.right - w.left) / 2 {
                continue;
            }
            let (ml, mt, mr, mb) = (vis.left - wr.left, vis.top - wr.top, wr.right - vis.right, wr.bottom - vis.bottom);
            let _ = SetWindowPos(h, None, w.left - ml, w.top - mt, (w.right - w.left) + ml + mr, (w.bottom - w.top) + mt + mb, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER);
        }
    }
}

/// Revisa ahora y durante unos segundos que los iconos ocultos del escritorio sigan ocultos.
pub(crate) fn pedir_revision_iconos() {
    fondo_vivo::respetar_iconos_ocultos();
    PASADAS_ICONOS.store(30, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn hora(cfg: &config::Reloj) -> String {
    let t = unsafe { GetLocalTime() };
    let (h, m, s) = (t.wHour as u32, t.wMinute as u32, t.wSecond as u32);
    let seg = if cfg.mostrar_segundos { format!(":{s:02}") } else { String::new() };
    let tiempo = if cfg.formato_24h {
        format!("{h:02}:{m:02}{seg}")
    } else {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        crate::i18n::hora_12(&format!("{h12}:{m:02}{seg}"), h >= 12)
    };
    let mut partes: Vec<String> = Vec::new();
    if cfg.dia_semana {
        partes.push(crate::i18n::dia_corto(t.wDayOfWeek as usize).to_string());
    }
    if cfg.fecha {
        partes.push(crate::i18n::fecha_corta(t.wDay as u32, (t.wMonth.clamp(1, 12) - 1) as usize));
    }
    if cfg.anio {
        partes.push(t.wYear.to_string());
    }
    partes.push(tiempo);
    partes.join("  ")
}

pub(crate) fn por_consumo(v: f32) -> D2D1_COLOR_F {
    use tema::Estado;
    tema::estado(if v < 50.0 {
        Estado::Bien
    } else if v < 75.0 {
        Estado::Aviso
    } else if v < 90.0 {
        Estado::Alerta
    } else {
        Estado::Peligro
    })
}

pub(crate) fn color_plan(t: TipoPlan) -> D2D1_COLOR_F {
    use tema::Estado;
    tema::estado(match t {
        TipoPlan::Ahorro => Estado::Bien,
        TipoPlan::Equilibrado => Estado::Aviso,
        TipoPlan::Rendimiento => Estado::Extra,
    })
}

pub(crate) fn num(v: f32, dec: usize) -> String {
    format!("{v:.dec$}").replace('.', ",")
}

/// Arma los elementos visibles de una zona ("izquierda", "centro", "derecha" o "flecha").
pub(crate) fn items(app: &App, zona: &str) -> Vec<Item> {
    let c = &app.cfg;
    // Con el notch activo, lo del centro vive dentro del notch.
    if zona == "centro" && c.notch.activo {
        return Vec::new();
    }
    let d = &app.sis.d;
    let tm = tema::por_id(&c.barra.estilo);
    let (tr, tg, tb) = if crate::tema::colores_propios(tm.id) { config::color(&c.barra.color_texto) } else { (tm.texto.r, tm.texto.g, tm.texto.b) };
    let blanco = rgba(tr, tg, tb, 1.0);
    let uniforme = match c.iconos.modo_color.as_str() {
        "solido" if tm.claro || tm.refinado => blanco,
        // Versiones de color de Vantel: los iconos toman el acento (el color propio esta pensado para el verde).
        "solido" if tm.id.starts_with("vantel_") => tm.acento,
        "solido" => {
            let (r, g, b) = config::color(&c.iconos.color);
            rgba(r, g, b, c.iconos.opacidad.clamp(0.05, 1.0))
        }
        _ => blanco,
    };
    let consumo = c.iconos.modo_color == "consumo";
    let mut v = Vec::new();
    for w in c.widgets.iter().filter(|w| w.activo && w.zona == zona) {
        if w.id == "apps" {
            // Un icono por programa abierto.
            let fg = unsafe { GetForegroundWindow() }.0 as isize;
            for (i, g) in app.apps.grupos.iter().enumerate() {
                if let Some(h) = g.ventanas.first() {
                    let color = if g.ventanas.contains(&fg) { tm.acento } else { blanco };
                    v.push(Item { id: format!("app:{i}"), icono: None, texto: String::new(), color, imagen: Some(Imagen::Icono(*h)), visual: false, estilo: estilo_de(c, w).to_string() });
                }
            }
            continue;
        }
        if w.id == "escritorios" {
            // Un elemento por escritorio; el que esta en uso con el color de acento.
            let e = escritorios::estado();
            let estilo = iconos::familia(estilo_de(c, w), &w.icono).to_string();
            for i in 0..e.nombres.len() {
                let actual = i == e.actual;
                let color = if actual { tm.acento } else { D2D1_COLOR_F { a: 0.55, ..blanco } };
                let icono = (w.mostrar_icono && actual).then(|| iconos::glifo(&estilo, &w.icono));
                let texto = if w.mostrar_texto || !w.mostrar_icono { escritorios::etiqueta(&e, i, w.formato == "nombres") } else { String::new() };
                v.push(Item { id: format!("esc:{i}"), icono, texto, color, imagen: None, visual: false, estilo: estilo.clone() });
            }
            continue;
        }
        if w.id == "separador" {
            // Linea fina que agrupa los widgets (como los separadores de Thaw).
            v.push(Item { id: "separador".into(), icono: None, texto: String::new(), color: D2D1_COLOR_F { a: 0.22, ..blanco }, imagen: None, visual: false, estilo: String::new() });
            continue;
        }
        if w.id == "bandeja" {
            // Un icono por cada icono de la bandeja del sistema.
            for ic in bandeja::iconos() {
                v.push(Item { id: format!("bandeja:{}", ic.clave), icono: None, texto: String::new(), color: blanco, imagen: Some(Imagen::Bandeja(ic.clave.clone(), ic.version, ic.hicon)), visual: false, estilo: estilo_de(c, w).to_string() });
            }
            continue;
        }
        let f = w.formato.as_str();
        let (texto, metrica): (String, Option<f32>) = match w.id.as_str() {
            "reloj" => (hora(&c.reloj), None),
            "cpu" => match f {
                "frecuencia" if d.cpu_ghz > 0.0 => (crate::i18n::fmt("{} GHz", &[&num(d.cpu_ghz, 2)]), Some(d.cpu)),
                "temperatura" => (temperatura::texto(d.cpu_temp), Some(d.cpu)),
                "uso_temperatura" => (format!("{} % · {}", d.cpu.round(), temperatura::texto(d.cpu_temp)), Some(d.cpu)),
                _ => (format!("{} %", d.cpu.round()), Some(d.cpu)),
            },
            "gpu" => match (f, d.gpu) {
                ("memoria", g) => (format!("{} GB", num(d.vram_usada_gb, 1)), g),
                ("temperatura", g) => (temperatura::texto(d.gpu_temp), g),
                ("uso_temperatura", g) => (format!("{} · {}", g.map(|g| format!("{} %", g.round())).unwrap_or_else(|| "--".into()), temperatura::texto(d.gpu_temp)), g),
                (_, Some(g)) => (format!("{} %", g.round()), Some(g)),
                _ => ("--".into(), None),
            },
            "ram" => match f {
                "usada" => (format!("{} GB", num(d.ram_usada_gb, 1)), Some(d.ram_pct)),
                "usada_total" => (format!("{} / {} GB", num(d.ram_usada_gb, 1), d.ram_total_gb.round()), Some(d.ram_pct)),
                _ => (format!("{} %", d.ram_pct.round()), Some(d.ram_pct)),
            },
            "discos" => {
                let libre = d.discos.iter().find(|k| k.letra == d.disco_letra).map(|k| k.libre_gb).unwrap_or(0.0);
                match f {
                    "libre" => (format!("{} GB", libre.round()), Some(d.disco_pct)),
                    "letra_porcentaje" => (format!("{} {} %", d.disco_letra, d.disco_pct.round()), Some(d.disco_pct)),
                    _ => (format!("{} %", d.disco_pct.round()), Some(d.disco_pct)),
                }
            }
            "energia" => (app.sis.nombre_plan_activo(), None),
            "bateria" => match d.bateria {
                Some((p, cargando)) => match (f, d.bateria_min, cargando) {
                    (_, _, true) => (format!("{} · {p} %", crate::i18n::tr("Cargando")), Some(100.0 - p as f32)),
                    ("tiempo", Some(m), _) => (format!("{}:{:02} h", m / 60, m % 60), Some(100.0 - p as f32)),
                    _ => (format!("{p} %"), Some(100.0 - p as f32)),
                },
                None => continue,
            },
            "sonido" => match app.sis.volumen {
                Some((v, m)) => (if m { "Silencio".into() } else { format!("{} %", v.round()) }, None),
                None => continue,
            },
            "microfono" => match app.sis.mic {
                Some((v, m)) => (if m { "Silencio".into() } else { format!("{} %", v.round()) }, None),
                None => continue,
            },
            "red" => {
                let r = &app.sis.red;
                let t = match f {
                    "bajada" => format!("↓ {}", red::velocidad(r.bajada)),
                    "subida" => format!("↑ {}", red::velocidad(r.subida)),
                    _ => format!("↓ {}  ↑ {}", red::velocidad(r.bajada), red::velocidad(r.subida)),
                };
                (t, None)
            }
            "wifi" => {
                let r = &app.sis.red;
                let t = match (f, &r.wifi, r.tipo) {
                    ("velocidad", _, _) => format!("↓ {}", red::velocidad(r.bajada)),
                    ("senal", Some(wf), _) => format!("{} %", wf.senal),
                    (_, Some(wf), _) => wf.ssid.clone(),
                    (_, None, "cable") => "Cable".into(),
                    _ => crate::i18n::tr("Sin conexión").into(),
                };
                (t, None)
            }
            "usb" => {
                let n = d.discos.iter().filter(|k| k.tipo == 2).count();
                if n == 0 {
                    continue;
                }
                (n.to_string(), None)
            }
            "idioma" => (if f == "largo" { d.idioma_largo.clone() } else { d.idioma_corto.clone() }, None),
            "clima" => match app.clima.leer() {
                Some(cl) => {
                    let (desc, _) = clima::estado(cl.codigo, cl.es_dia);
                    (if f == "temp_estado" { format!("{}° {desc}", cl.temp.round()) } else { format!("{}°", cl.temp.round()) }, None)
                }
                None => ("--°".into(), None),
            },
            "horas" => (barra_extras::horas(&c.horas, c.reloj.formato_24h), None),
            x if x.starts_with("propio") => {
                let i = barra_extras::PROPIOS.iter().position(|p| *p == x).unwrap_or(0);
                (recortar(&c.propios.get(i).map(|p| barra_extras::propio(i, p)).unwrap_or_default(), 60), None)
            }
            "cuenta" => match c.cuenta.faltan() {
                Some(seg) if seg > 0 => {
                    let (dd, hh) = (seg / 86400, (seg % 86400) / 3600);
                    (if f == "completo" { format!("{dd} d {hh} h") } else { format!("{dd} d") }, None)
                }
                Some(_) => (crate::i18n::tr("¡Llegó!").into(), None),
                None => ("--".into(), None),
            },
            "media" => {
                let m = app.media.leer();
                match m {
                    Some(m) => {
                        let t = if f == "titulo" || m.artista.is_empty() { m.titulo.clone() } else { format!("{} · {}", m.titulo, m.artista) };
                        (recortar(&t, c.multimedia.max_caracteres as usize), None)
                    }
                    None if c.multimedia.ocultar_sin_musica => continue,
                    None => (String::new(), None),
                }
            }
            "visualizador" => {
                let suena = app.media.leer().map(|m| m.reproduciendo).unwrap_or(false);
                if c.visualizador.solo_al_reproducir && !suena {
                    continue;
                }
                (String::new(), None)
            }
            "bluetooth" => {
                let ra = app.radios.leer();
                if !ra.hay_bt {
                    continue;
                }
                let lista = app.bt.leer();
                let con: Vec<_> = lista.iter().filter(|d| d.conectado).collect();
                let t = if !ra.bt {
                    "Apagado".into()
                } else if f == "nombre" {
                    con.first().map(|d| d.nombre.clone()).unwrap_or_else(|| "Sin conectar".into())
                } else {
                    con.len().to_string()
                };
                (t, None)
            }
            "ventana" => {
                if app.ultima_ventana == 0 {
                    continue;
                }
                let h = HWND(app.ultima_ventana as *mut _);
                let t = if titulo_ventana(h) == "Program Manager" { "Escritorio".to_string() } else if f == "app" { nombre_proceso(h) } else { titulo_ventana(h) };
                (recortar(&t, c.ventana.max_caracteres as usize), None)
            }
            "captura" => (String::new(), None),
            "activo" => ((if mantener_activo() { crate::i18n::tr("Siempre activo") } else { "Normal" }).to_string(), None),
            "nomolestar" => ((if notificaciones::no_molestar(c.notificaciones.no_molestar) { crate::i18n::tr("No molestar") } else { crate::i18n::tr("Avisos") }).to_string(), None),
            "inicio" => (String::new(), None),
            "alarmas" => {
                let r = &app.reloj;
                let t = if let Some(t) = r.temporizador {
                    alarmas::reloj_mm_ss(t.restante())
                } else if let Some((_, cu, _)) = r.pomodoro {
                    alarmas::reloj_mm_ss(cu.restante())
                } else if r.crono_corriendo() || !r.crono().is_zero() {
                    alarmas::reloj_mm_ss(r.crono())
                } else {
                    String::new()
                };
                (t, None)
            }
            "portapapeles" => {
                let h = &app.portapapeles;
                let t = if f == "ultimo" { h.lista.first().map(|e| e.corto(c.portapapeles.max_caracteres.clamp(5, 80) as usize)).unwrap_or_default() } else { h.lista.len().to_string() };
                (t, None)
            }
            "procesos" => (d.procesos.to_string(), None),
            "lanzador" => ("Apps".to_string(), None),
            "selector" => (app.apps.grupos.iter().map(|g| g.ventanas.len()).sum::<usize>().to_string(), None),
            "actualizaciones" => (actualizaciones::texto(), None),
            "paquetes" => (paquetes::texto(), None),
            "fondos" => (String::new(), None),
            "estante" => (estante::cantidad().to_string(), None),
            "tareas" => {
                let t = if f == "siguiente" { app.tareas.siguiente().map(|x| portapapeles::vista(&x.texto, c.portapapeles.max_caracteres.clamp(5, 80) as usize)).unwrap_or_default() } else { app.tareas.pendientes().to_string() };
                (t, None)
            }
            "notas" => {
                let n = &app.notas;
                let t = if f == "ultima" { n.ultima().map(|x| portapapeles::vista(&x.titulo(), c.portapapeles.max_caracteres.clamp(5, 80) as usize)).unwrap_or_default() } else { n.lista.len().to_string() };
                (t, None)
            }
            "brillo" => match app.brillo.leer().first() {
                Some(m) => (format!("{} %", m.porcentaje().round()), None),
                None => (String::new(), None),
            },
            _ => continue,
        };
        let mut clave = w.icono.as_str();
        if w.id == "bateria" && clave == "bateria" {
            if let Some((p, cargando)) = d.bateria {
                clave = if cargando { "bateria_carga" } else if p > 80 { "bateria_llena" } else if p > 50 { "bateria_media" } else if p > 20 { "bateria_baja" } else { "bateria_vacia" };
            }
        }
        if w.id == "sonido" && matches!(app.sis.volumen, Some((_, true))) {
            clave = "volumen_mute";
        }
        if w.id == "alarmas" && app.reloj.sonando {
            clave = "campana_alarma";
        }
        if w.id == "microfono" && matches!(app.sis.mic, Some((_, true))) {
            clave = "microfono_mute";
        }
        if w.id == "wifi" && w.icono == "wifi" {
            clave = match (app.sis.red.wifi.is_some(), app.sis.red.tipo) {
                (true, _) => "wifi",
                (false, "cable") => "ethernet",
                _ => "wifi_off",
            };
        }
        if w.id == "clima" && w.icono == "sol" {
            if let Some(cl) = app.clima.leer() {
                clave = clima::estado(cl.codigo, cl.es_dia).1;
            }
        }
        let color = if w.id == "reloj" {
            blanco
        } else if consumo {
            if w.id == "energia" {
                color_plan(sistema::tipo_plan(&app.sis.nombre_plan_activo()))
            } else {
                metrica.map(por_consumo).unwrap_or(blanco)
            }
        } else {
            uniforme
        };
        let color = if !w.color_icono.is_empty() && !consumo_visual(&w.id) {
            let (r, g, b) = config::color(&w.color_icono);
            rgba(r, g, b, 1.0)
        } else {
            color
        };
        let color = if w.id == "bluetooth" && !app.radios.leer().bt { D2D1_COLOR_F { a: 0.4, ..color } } else { color };
        // Mantener activo: del color del tema cuando esta encendido, tenue cuando no.
        let color = if w.id == "activo" { if mantener_activo() { tm.acento } else { D2D1_COLOR_F { a: 0.45, ..color } } } else { color };
        let color = if w.id == "actualizaciones" { if actualizaciones::hay_algo() { tm.acento } else { D2D1_COLOR_F { a: 0.55, ..color } } } else { color };
        let color = if w.id == "paquetes" { if paquetes::hay_algo() { tm.acento } else { D2D1_COLOR_F { a: 0.55, ..color } } } else { color };
        let color = if w.id == "nomolestar" { if notificaciones::no_molestar(c.notificaciones.no_molestar) { tm.acento } else { D2D1_COLOR_F { a: 0.45, ..color } } } else { color };
        let imagen = match w.id.as_str() {
            "media" if c.multimedia.portada => app.media.leer().and_then(|m| m.portada).map(|(k, b)| if c.multimedia.estilo_portada == "fondo" { Imagen::Fondo(k, b) } else { Imagen::Portada(k, b) }),
            "ventana" if w.mostrar_icono => Some(Imagen::Icono(app.ultima_ventana)),
            _ => None,
        };
        let visual = w.id == "visualizador";
        let color = if visual {
            if c.visualizador.usar_color_iconos {
                color
            } else {
                let (r, g, b) = config::color(&c.visualizador.color);
                rgba(r, g, b, 1.0)
            }
        } else {
            color
        };
        v.push(Item {
            id: w.id.clone(),
            icono: if w.mostrar_icono && imagen.is_none() && !visual { Some(iconos::glifo(iconos::familia(estilo_de(c, w), clave), clave)) } else { None },
            texto: if w.mostrar_texto { texto } else { String::new() },
            color,
            imagen,
            visual,
            estilo: iconos::familia(estilo_de(c, w), clave).to_string(),
        });
    }
    // Aviso de actualizacion de Vantel: se agrega solo a la zona derecha cuando hay una nueva.
    if zona == "derecha" {
        if let Some(aviso) = actualizacion::aviso() {
            // Parpadeo verde: alterna cada segundo con el color de acento.
            let seg = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            // Tras "Despues" queda fijo en verde (sin repintar cada segundo).
            let color = if !actualizacion::parpadea() || seg % 2 == 0 { tema::estado(tema::Estado::Bien) } else { tm.acento };
            v.push(Item { id: ID_ACTUALIZACION.into(), icono: Some(iconos::glifo(&c.iconos.estilo, "campana")), texto: aviso, color, imagen: None, visual: false, estilo: c.iconos.estilo.clone() });
        }
    }
    v
}

/// Capsula con la ultima notificacion (si hay una reciente y no esta en "No molestar").
fn item_capsula(app: &App, tm: &tema::Tema) -> Option<Item> {
    let c = &app.cfg.notificaciones;
    if !c.capsula || notificaciones::no_molestar(c.no_molestar) {
        return None;
    }
    let (n, _) = notificaciones::capsula(c.segundos)?;
    let texto = if n.titulo.is_empty() || n.titulo == n.app { n.app.clone() } else { format!("{}: {}", n.app, n.titulo) };
    Some(Item { id: ID_CAPSULA.into(), icono: Some(iconos::glifo(&app.cfg.iconos.estilo, "campana")), texto: recortar(&texto, 46), color: tm.acento, imagen: None, visual: false, estilo: app.cfg.iconos.estilo.clone() })
}

/// La bandeja del sistema esta en uso (widget activo).
fn app_bandeja_activa() -> bool {
    con_app(|a| a.cfg.widgets.iter().any(|w| w.id == "bandeja" && w.activo)).unwrap_or(false)
}

/// Estilo de iconos de un widget (el suyo, o el de fabrica si no eligio uno).
pub(crate) fn estilo_de<'a>(c: &'a Config, w: &'a config::Widget) -> &'a str {
    if w.estilo_icono.is_empty() {
        &c.iconos.estilo
    } else {
        &w.estilo_icono
    }
}

/// El visualizador tiene su propio color; los demas widgets aceptan un color de icono propio.
fn consumo_visual(id: &str) -> bool {
    id == "visualizador"
}

fn recortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

fn titulo_ventana(h: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

fn nombre_proceso(h: HWND) -> String {
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return titulo_ventana(h) };
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if !ok {
            return titulo_ventana(h);
        }
        let ruta = String::from_utf16_lossy(&buf[..n as usize]);
        let base = ruta.rsplit('\\').next().unwrap_or(&ruta).trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        let mut c = base.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

/// En cada monitor, si la ventana de mas arriba ocupa el monitor completo (juego, video o app en
/// pantalla completa), oculta la barra de ese monitor; al salir de la pantalla completa la vuelve a mostrar.
/// Se revisa monitor por monitor, asi funciona aunque la app en pantalla completa no sea la ventana activa.
/// Monitores con una app en pantalla completa (los usa tambien el notch, que puede ir sin barra).
pub static LLENOS: std::sync::Mutex<Vec<RECT>> = std::sync::Mutex::new(Vec::new());

fn pantalla_completa(_fg: HWND) {
    unsafe extern "system" fn cada(h: HWND, lp: LPARAM) -> BOOL {
        (*(lp.0 as *mut Vec<HWND>)).push(h);
        TRUE
    }
    let mut todas: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut todas as *mut _ as isize));
    }
    let nuestras: Vec<HWND> = con_app(|a| a.bars.iter().map(|b| b.hwnd).collect()).unwrap_or_default();
    let mut monitores: Vec<RECT> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.monitor).collect()).unwrap_or_default();
    // El notch puede estar en un monitor sin barra: tambien se revisa ese.
    for m in notch::monitores() {
        if !monitores.iter().any(|x| x.left == m.left && x.top == m.top) {
            monitores.push(m);
        }
    }
    let nuestras: Vec<HWND> = nuestras.into_iter().chain(notch::ventanas()).collect();
    let mut llenos: Vec<RECT> = Vec::new();
    let mut maximizados = Vec::new();
    for m in &monitores {
        // EnumWindows entrega las ventanas de arriba hacia abajo: decide la primera que toque este monitor.
        for &h in &todas {
            if nuestras.contains(&h) {
                continue;
            }
            unsafe {
                // Ninguna ventana de Vantel (dock, buscador, estante, avisos) cuenta: el dock queda
                // encima de todo y, al volver al juego, tapaba la revision y la barra no se ocultaba.
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == std::process::id() {
                    continue;
                }
                if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                    continue;
                }
                let mut oculta = 0u32;
                let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_CLOAKED, &mut oculta as *mut _ as *mut _, 4);
                if oculta != 0 {
                    continue;
                }
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() || r.right - r.left < 50 || r.bottom - r.top < 50 {
                    continue;
                }
                // No toca este monitor
                if r.right <= m.left || r.left >= m.right || r.bottom <= m.top || r.top >= m.bottom {
                    continue;
                }
                let mut clase = [0u16; 64];
                let n = GetClassNameW(h, &mut clase);
                let clase = String::from_utf16_lossy(&clase[..n.max(0) as usize]);
                if matches!(clase.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                    break;
                }
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                // Capas transparentes al mouse (overlays de Discord, NVIDIA, Steam) tampoco cuentan.
                if ex & WS_EX_TOOLWINDOW.0 != 0 || ex & WS_EX_TRANSPARENT.0 != 0 {
                    continue;
                }
                // Una ventana maximizada no es pantalla completa: si la barra todavia no reservo su
                // espacio (recien abierta), la maximizada tapa el monitor entero y la barra se quedaba
                // oculta para siempre, sin reserva.
                let cubre = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
                // Ventanitas "siempre encima" de otras apps (avisos, mini reproductores, contadores
                // de FPS) que no tapan el monitor: se miran las de abajo. Antes decidian ellas y la
                // barra quedaba visible sobre el juego hasta hacer clic en el.
                if !cubre && ex & WS_EX_TOPMOST.0 != 0 {
                    continue;
                }
                let estilo = GetWindowLongPtrW(h, GWL_STYLE) as u32;
                let sin_titulo = estilo & WS_CAPTION.0 != WS_CAPTION.0;
                if cubre && (!IsZoomed(h).as_bool() || sin_titulo) {
                    llenos.push(*m);
                } else if IsZoomed(h).as_bool() {
                    maximizados.push((m.left, m.top));
                }
                break;
            }
        }
    }
    *LLENOS.lock().unwrap() = llenos.clone();
    if barra_extras::poner_maximizados(maximizados) && con_app(|a| a.cfg.barra.solida_max).unwrap_or(false) {
        pedir_repintar_todo();
    }
    let cambios: Vec<(HWND, bool)> = con_app(|a| {
        let mut v = Vec::new();
        for b in a.bars.iter_mut().filter(|b| b.panel.is_none()) {
            let ocultar = llenos.iter().any(|m| m.left == b.monitor.left && m.top == b.monitor.top);
            if ocultar != b.oculta {
                b.oculta = ocultar;
                v.push((b.hwnd, ocultar));
            }
        }
        v
    })
    .unwrap_or_default();
    for (h, ocultar) in cambios {
        if ocultar {
            cerrar_panel();
        }
        unsafe {
            if ocultar {
                let _ = ShowWindow(h, SW_HIDE);
            } else if !notch::solo() {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(h, z_barra(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

fn icono_ventana(h: HWND) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    unsafe {
        let mut r = SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_SMALL2 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 50, None);
        let mut res = 0usize;
        if r.0 != 0 {
            let _ = SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_SMALL2 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 50, Some(&mut res));
        }
        if res == 0 {
            res = GetClassLongPtrW(h, GCLP_HICONSM);
        }
        if res == 0 {
            r = SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 50, Some(&mut res));
            let _ = r;
        }
        if res == 0 {
            res = GetClassLongPtrW(h, GCLP_HICON);
        }
        (res != 0).then(|| windows::Win32::UI::WindowsAndMessaging::HICON(res as *mut _))
    }
}

pub(crate) fn hay_flecha(app: &App) -> bool {
    !items(app, "flecha").is_empty()
}

/// Segundos desde ahora hasta "AAAA-MM-DD HH:MM" (hora local). Negativo si ya paso.
pub(crate) fn segundos_hasta(fecha: &str) -> Option<i64> {
    let (f, h) = fecha.trim().split_once(' ').unwrap_or((fecha.trim(), "00:00"));
    let mut p = f.split('-').map(|x| x.parse::<i64>());
    let (a, m, d) = (p.next()?.ok()?, p.next()?.ok()?, p.next()?.ok()?);
    let mut q = h.split(':').map(|x| x.parse::<i64>());
    let (hh, mm) = (q.next().and_then(|x| x.ok()).unwrap_or(0), q.next().and_then(|x| x.ok()).unwrap_or(0));
    let t = unsafe { GetLocalTime() };
    let ahora = dias_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86400 + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    let meta = dias_civil(a, m, d) * 86400 + hh * 3600 + mm * 60;
    Some(meta - ahora)
}

fn dias_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Cada medio minuto sin paneles abiertos, la tarjeta grafica devuelve la memoria que ya no se usa.
fn soltar_memoria(a: &App, panel: bool) {
    thread_local!(static SEGUNDOS: Cell<u32> = const { Cell::new(0) });
    let s = SEGUNDOS.with(|s| {
        s.set(if panel { 0 } else { s.get() + 1 });
        s.get()
    });
    if s % 30 == 5 {
        use windows::core::Interface;
        unsafe {
            a.gpu.d2d.ClearResources(5000);
            if let Ok(d) = a.gpu.dxgi.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

fn pintar(hwnd: HWND) {
    APP.with(|a| {
        let Ok(mut guard) = a.try_borrow_mut() else { return };
        let Some(app) = guard.as_mut() else { return };
        let Some(idx) = app.bars.iter().position(|b| b.hwnd == hwnd) else { return };
        tema::fijar(&app.cfg.barra.estilo);
        let tm = tema::t();
        // Con notch, la barra queda en dos burbujas (izquierda y derecha) y el notch al centro.
        // Estilo Mac: una barra continua de borde a borde y el notch encima, al centro.
        let tm = if app.cfg.notch.activo && app.cfg.notch.barra != "barra" { tema::Tema { modulo: tema::Modulo::Islas, ..tm } } else { tm };
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut rc);
        }
        let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
        if app.bars[idx].surface.is_none() {
            match Surface::new(&app.gpu, hwnd, w, h) {
                Ok(s) => app.bars[idx].surface = Some(s),
                Err(e) => {
                    config::log(&format!("No se pudo crear la superficie: {e}"));
                    return;
                }
            }
        }
        let Some(superficie) = app.bars[idx].surface.as_mut() else { return };
        if superficie.resize(w, h).is_err() {
            return;
        }
        let tipo = app.bars[idx].panel.clone();
        let panel = tipo.is_some();
        let d = app.bars[idx].dpi;
        if let Some(id) = tipo.as_deref().filter(|t| *t != ID_FLECHA) {
            let hover = app.bars[idx].hover.clone();
            let Some(surf) = app.bars[idx].surface.as_ref() else { return };
            let entrada = if app.cfg.animacion.apertura == "ninguna" { 1.0 } else { app.anim.valor_o(&format!("abrir:{}", hwnd.0 as isize), 1.0) };
            let zonas = desplegables::dibujar(app, &surf.dc, id, w as f32, h as f32, d, hover.as_deref(), entrada);
            lector::cuadro(hwnd, || lector::de_zonas(&zonas, |k| (!k.starts_with("mini:")).then(|| (String::new(), if k.starts_with("slider:") { lector::Tipo::Deslizador } else { lector::Tipo::Boton }, false))));
            let _ = surf.present();
            // Con vidrio (desenfoque de Windows), la ventana se recorta con la forma del panel pegado
            // para que el desenfoque no asome fuera de las curvas.
            // Suelto con vidrio: la ventana se recorta con el mismo radio del panel (Windows
            // redondea menos y en las esquinas asomaba el desenfoque como una segunda caja).
            if !desplegables::es_pegado(app, id) && tema::vidrio_paneles(&app.cfg.barra.estilo) && !id.starts_with("toast") {
                let tmv = tema::por_id(&app.cfg.barra.estilo);
                let rad = (16.0 * d * tmv.radio.min(1.4) * 2.0) as i32;
                unsafe {
                    let rgn = windows::Win32::Graphics::Gdi::CreateRoundRectRgn(0, 0, w as i32 + 1, h as i32 + 1, rad, rad);
                    let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(hwnd, rgn, false);
                }
            }
            if desplegables::es_pegado(app, id) && tema::por_id(&app.cfg.barra.estilo).desenfoque {
                let oreja = desplegables::OREJA * d;
                let rad = 16.0 * d * tema::t().radio.min(1.4);
                let f = desplegables::forma_pegada(w as f32 - 2.0 * oreja, h as f32, d, rad, entrada);
                let pts: Vec<POINT> = desplegables::poligono_pegado(oreja, f).into_iter().map(|(x, y)| POINT { x, y }).collect();
                unsafe {
                    let rgn = windows::Win32::Graphics::Gdi::CreatePolygonRgn(&pts, windows::Win32::Graphics::Gdi::WINDING);
                    let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(hwnd, rgn, true);
                }
            }
            if id.starts_with("app:") {
                app.apps.miniaturas(hwnd, &zonas);
            }
            app.bars[idx].zonas = zonas;
            return;
        }
        let b = app.cfg.barra.clone();
        let (x0, y0, x1, y1) = if panel {
            (0.0, 0.0, w as f32, h as f32)
        } else {
            let x0 = b.margen_izquierda as f32 * d;
            let y0 = b.margen_arriba as f32 * d;
            (x0, y0, w as f32 - b.margen_derecha as f32 * d, y0 + b.alto as f32 * d)
        };

        // Fuente: la del usuario en Vantel, la del tema en los demas (Neon, Fosforo, etc. dependen de ella).
        let fuente_barra = if crate::tema::colores_propios(tm.id) { b.fuente.clone() } else { tm.fuente.to_string() };
        let fmt_txt = text_format(&app.gpu.dwrite, &fuente_barra, b.tamano_fuente * d, tm.negrita_barra).ok();
        // Texto de la barra en mayusculas en los temas tecnicos.
        let mostrar = |s: &str| -> String { if tm.mayus { s.to_uppercase() } else { s.to_string() } };
        // Color base del texto: el del usuario en Vantel, el del tema en los demas.
        let base_txt = if crate::tema::colores_propios(tm.id) {
            let (r, g, bl) = config::color(&b.color_texto);
            rgba(r, g, bl, 1.0)
        } else {
            tm.texto
        };
        let tinta_b = |a: f32| D2D1_COLOR_F { a, ..base_txt };
        let mut fmts_ico: std::collections::HashMap<String, windows::Win32::Graphics::DirectWrite::IDWriteTextFormat> = std::collections::HashMap::new();
        for e in iconos::ESTILOS.iter() {
            if let Ok(f) = icon_format(&app.gpu, e.id, app.cfg.iconos.tamano * d) {
                fmts_ico.insert(e.id.to_string(), f);
            }
        }
        let pad = b.relleno as f32 * d;
        let gap = 5.0 * d;
        let esp = b.espaciado as f32 * d;
        // Las apps dejan lugar abajo para su indicador.
        let img_tam = (b.alto as f32 * 0.58).max(14.0) * d;
        let alto_portada = (b.alto as f32 - 6.0).max(14.0) * d;
        let proporcion = app.cfg.multimedia.ancho_portada.clamp(1.0, 4.0);
        let ancho_img = |im: &Imagen| -> f32 {
            match im {
                Imagen::Portada(..) => alto_portada * proporcion,
                Imagen::Fondo(..) => 0.0,
                Imagen::Icono(_) => img_tam,
                Imagen::Bandeja(..) => img_tam * 0.8,
            }
        };
        let vis_barras = app.cfg.visualizador.barras.clamp(4, 48) as f32;
        let es_app = |id: &str| id.starts_with("app:");
        let es_bandeja = |id: &str| id.starts_with("bandeja:");
        // Las apps van pegadas entre si y con mas aire hacia los otros widgets.
        let sep = |a: &str, b: &str| -> f32 {
            match (es_app(a), es_app(b)) {
                (true, true) => 2.0 * d,
                (false, false) if es_bandeja(a) && es_bandeja(b) => 2.0 * d,
                (false, false) => esp,
                _ => esp + 8.0 * d,
            }
        };
        let ancho = |it: &Item| -> f32 {
            let mut a = 0.0;
            if it.id == "separador" {
                return 9.0 * d;
            }
            if it.visual {
                return vis_barras * 5.0 * d + pad * 2.0;
            }

            if it.id.starts_with("app:") {
                return img_tam + 14.0 * d;
            }
            if es_bandeja(&it.id) {
                return img_tam * 0.8 + 12.0 * d;
            }
            if let Some(im) = &it.imagen {
                a += ancho_img(im);
            }
            let minimo_fondo = if matches!(it.imagen, Some(Imagen::Fondo(..))) { alto_portada * proporcion } else { 0.0 };
            if let (Some(c), Some(f)) = (it.icono, fmts_ico.get(&it.estilo)) {
                a += medir_icono(&app.gpu.dwrite, f, &c.to_string());
            }
            if !it.texto.is_empty() {
                if let Some(f) = fmt_txt.as_ref() {
                    if a > 0.0 {
                        a += gap;
                    }
                    // Ancho fijo: los digitos se miden como "0" para que nada se mueva al cambiar el valor.
                    let texto = mostrar(&it.texto);
                    let plantilla: String = texto.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
                    a += medir(&app.gpu.dwrite, f, &plantilla).max(medir(&app.gpu.dwrite, f, &texto));
                }
            }
            (a + pad * 2.0).max(minimo_fondo)
        };

        // Posiciones de cada elemento.
        let mut colocados: Vec<(Item, D2D_RECT_F)> = Vec::new();
        // Rango de elementos de cada zona (para el estilo Islas).
        let mut rangos: Vec<(usize, usize)> = Vec::new();
        let (iy0, iy1) = (y0 + 4.0 * d, y1 - 4.0 * d);
        if panel {
            let mut x = x0 + 6.0 * d;
            for it in items(app, "flecha") {
                let aw = ancho(&it);
                colocados.push((it, rect(x, iy0, x + aw, iy1)));
                x += aw + esp;
            }
        } else {
            let mut x = x0 + 6.0 * d;
            let mut prev: Option<String> = None;
            let i0 = colocados.len();
            for it in items(app, "izquierda") {
                if let Some(p) = &prev {
                    x += sep(p, &it.id);
                }
                let aw = ancho(&it);
                prev = Some(it.id.clone());
                colocados.push((it, rect(x, iy0, x + aw, iy1)));
                x += aw;
            }
            rangos.push((i0, colocados.len()));
            let centro: Vec<Item> = items(app, "centro");
            let i0 = colocados.len();
            let total: f32 = centro.iter().map(&ancho).sum::<f32>() + centro.windows(2).map(|w| sep(&w[0].id, &w[1].id)).sum::<f32>();
            let mut x = (x0 + x1) / 2.0 - total / 2.0;
            let mut prev: Option<String> = None;
            for it in centro {
                if let Some(p) = &prev {
                    x += sep(p, &it.id);
                }
                let aw = ancho(&it);
                prev = Some(it.id.clone());
                colocados.push((it, rect(x, iy0, x + aw, iy1)));
                x += aw;
            }
            rangos.push((i0, colocados.len()));
            let i0 = colocados.len();
            let mut x = x1 - 6.0 * d;
            if hay_flecha(app) {
                let it = Item { id: ID_FLECHA.into(), icono: Some(iconos::glifo(&app.cfg.iconos.estilo, "chevron_abajo")), texto: String::new(), color: tinta_b(0.8), imagen: None, visual: false, estilo: app.cfg.iconos.estilo.clone() };
                let aw = ancho(&it);
                colocados.push((it, rect(x - aw, iy0, x, iy1)));
                x -= aw + esp;
            }
            let mut prev: Option<String> = hay_flecha(app).then(|| ID_FLECHA.to_string());
            if prev.is_some() {
                x += esp;
            }
            for it in items(app, "derecha").into_iter().rev() {
                if let Some(p) = &prev {
                    x -= sep(p, &it.id);
                }
                let aw = ancho(&it);
                prev = Some(it.id.clone());
                colocados.push((it, rect(x - aw, iy0, x, iy1)));
                x -= aw;
            }
            rangos.push((i0, colocados.len()));
        }

        // Los elementos nunca se achican: asi los iconos no se mueven cuando cambian los numeros.
        if !panel {
            let clave_bar = hwnd.0 as isize;
            let mut ajustes: Vec<(usize, f32)> = Vec::new();
            for (i, (it, r)) in colocados.iter().enumerate() {
                if es_app(&it.id) || es_bandeja(&it.id) || it.id == ID_CAPSULA || it.id == ID_ACTUALIZACION {
                    continue;
                }
                let k = format!("{clave_bar}:{}", it.id);
                let w = r.right - r.left;
                let m = app.anchos.get(&k).copied().unwrap_or(0.0).max(w);
                app.anchos.insert(k, m);
                if m > w {
                    ajustes.push((i, m - w));
                }
            }
            if !ajustes.is_empty() {
                // Rearmar posiciones con los anchos guardados.
                let anchos: Vec<f32> = colocados.iter().map(|(it, r)| app.anchos.get(&format!("{clave_bar}:{}", it.id)).copied().unwrap_or(r.right - r.left)).collect();
                // La zona de cada elemento sale de `rangos` (como se armo arriba), no del id:
                // asi ningun elemento queda sin zona y fuera de lugar.
                let ids: Vec<String> = colocados.iter().map(|(it, _)| it.id.clone()).collect();
                let (rz_i, rz_c, rz_d) = (rangos[0], rangos[1], rangos[2]);
                let mut x = x0 + 6.0 * d;
                let mut prev: Option<usize> = None;
                for i in rz_i.0..rz_i.1 {
                    if let Some(p) = prev {
                        x += sep(&ids[p], &ids[i]);
                    }
                    colocados[i].1 = rect(x, iy0, x + anchos[i], iy1);
                    x += anchos[i];
                    prev = Some(i);
                }
                let idx_c: Vec<usize> = (rz_c.0..rz_c.1).collect();
                let total: f32 = idx_c.iter().map(|&i| anchos[i]).sum::<f32>() + idx_c.windows(2).map(|w| sep(&ids[w[0]], &ids[w[1]])).sum::<f32>();
                let mut x = (x0 + x1) / 2.0 - total / 2.0;
                let mut prev: Option<usize> = None;
                for &i in &idx_c {
                    if let Some(p) = prev {
                        x += sep(&ids[p], &ids[i]);
                    }
                    colocados[i].1 = rect(x, iy0, x + anchos[i], iy1);
                    x += anchos[i];
                    prev = Some(i);
                }
                let mut x = x1 - 6.0 * d;
                let mut prev: Option<usize> = None;
                for i in rz_d.0..rz_d.1 {
                    if let Some(p) = prev {
                        x -= sep(&ids[p], &ids[i]);
                    }
                    colocados[i].1 = rect(x - anchos[i], iy0, x, iy1);
                    x -= anchos[i];
                    prev = Some(i);
                }
            }
            // El bloque del centro se corre para no pisar los lados (si cabe entre ellos).
            if rangos.len() == 3 {
                let (rz_i, rz_c, rz_d) = (rangos[0], rangos[1], rangos[2]);
                if rz_c.1 > rz_c.0 {
                    let fin_izq = colocados[rz_i.0..rz_i.1].iter().map(|(_, r)| r.right).fold(x0, f32::max);
                    let ini_der = colocados[rz_d.0..rz_d.1].iter().map(|(_, r)| r.left).fold(x1, f32::min);
                    let c_ini = colocados[rz_c.0].1.left;
                    let c_fin = colocados[rz_c.1 - 1].1.right;
                    let (min_x, max_x) = (fin_izq + esp, ini_der - esp - (c_fin - c_ini));
                    let nuevo = if max_x < min_x { min_x } else { c_ini.clamp(min_x, max_x) };
                    let dx = nuevo - c_ini;
                    if dx.abs() > 0.01 {
                        for (_, r) in &mut colocados[rz_c.0..rz_c.1] {
                            r.left += dx;
                            r.right += dx;
                        }
                    }
                }
            }
        }
        // Mapas de bits de caratulas e iconos de ventanas (se crean una vez por barra).
        {
            let bar = &mut app.bars[idx];
            let Some(dc) = bar.surface.as_ref().map(|s| s.dc.clone()) else { return };
            if bar.imagenes.len() > 40 {
                bar.imagenes.clear();
            }
            for (it, _) in &colocados {
                match &it.imagen {
                    Some(Imagen::Portada(k, datos)) | Some(Imagen::Fondo(k, datos)) => {
                        let key = format!("p:{k}");
                        if !bar.imagenes.contains_key(&key) {
                            if let Some(bm) = render::bitmap_bytes(&dc, datos) {
                                bar.imagenes.insert(key, bm);
                            }
                        }
                    }
                    Some(Imagen::Bandeja(k, ver, hicon)) => {
                        let key = format!("b:{k}:{ver}");
                        if !bar.imagenes.contains_key(&key) {
                            if let Some(bm) = render::bitmap_icono(&dc, HICON(*hicon as *mut _)) {
                                bar.imagenes.insert(key, bm);
                            }
                        }
                    }
                    Some(Imagen::Icono(h)) => {
                        let key = format!("i:{h}");
                        let ya_fallo = SIN_ICONO.with(|s| s.borrow().contains(&key));
                        if !bar.imagenes.contains_key(&key) && !ya_fallo {
                            // Primero el icono de la ventana; si no da (apps de la Store), el del ejecutable real.
                            let bm = icono_ventana(HWND(*h as *mut _))
                                .and_then(|ic| render::bitmap_icono(&dc, ic))
                                .or_else(|| apps::ruta_ventana(*h).and_then(|r| portapapeles::icono_archivo(&dc, &r)));
                            match bm {
                                Some(bm) => {
                                    bar.imagenes.insert(key, bm);
                                }
                                None => SIN_ICONO.with(|s| {
                                    // Se recuerda el fallo para no reintentar en cada cuadro.
                                    let mut s = s.borrow_mut();
                                    if s.len() > 200 {
                                        s.clear();
                                    }
                                    s.insert(key);
                                }),
                            }
                        }
                    }
                    None => {}
                }
            }
        }
        let vis = app.vis.clone();
        let hover = app.bars[idx].hover.clone();
        let (r, g, bl, op) = if crate::tema::colores_propios(tm.id) {
            // Fuera de los paneles, la barra toma un tinte suave del fondo de pantalla (como Thaw).
            let (r, g, bl) = if panel || !app.cfg.notch.auto_barra { config::color(&b.color) } else { crate::tinte::aplicar(config::color(&b.color)) };
            (r, g, bl, if panel { b.opacidad.max(0.95) } else { b.opacidad.clamp(0.0, 1.0) })
        } else {
            (tm.barra.r, tm.barra.g, tm.barra.b, if panel { tm.barra.a.max(0.95) } else { tm.barra.a })
        };
        let op = if !panel && b.solida_max && barra_extras::maximizada(&app.bars[idx].monitor) { 1.0 } else { op };
        let Some(surf) = app.bars[idx].surface.as_ref() else { return };
        unsafe {
            let dc = &surf.dc;
            dc.BeginDraw();
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            // Fuera de Vantel, si el usuario no fijo radio, se parte de 8 px para que el radio del tema se note.
            let radio = if panel {
                10.0 * d
            } else if crate::tema::colores_propios(tm.id) || b.radio > 0.0 {
                b.radio * d
            } else {
                8.0 * d
            };
            let fondo = if tm.refinado { rgba(r, g, bl, op) } else { rgba(r * op, g * op, bl * op, op) };
            let pintar_rr = |rr: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F| {
                if let Ok(br) = crate::render::pincel(dc, &c) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rr, radiusX: rad, radiusY: rad }, &br);
                }
            };
            let borde_rr = |rr: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F| {
                if let Ok(br) = crate::render::pincel(dc, &c) {
                    let g = (tm.grosor * d).round().max(1.0);
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(rr.left + g / 2.0, rr.top + g / 2.0, rr.right - g / 2.0, rr.bottom - g / 2.0), radiusX: rad, radiusY: rad }, &br, g, None);
                }
            };
            // Sombra dura (neo brutalista): el mismo bloque en tinta, corrido abajo a la derecha.
            let sombra_dura = |rr: D2D_RECT_F, rad: f32| {
                if tm.sombra_dura {
                    let o = (3.0 * d).round();
                    pintar_rr(rect(rr.left + o, rr.top + o, rr.right + o, rr.bottom + o), rad, D2D1_COLOR_F { a: 1.0, ..tm.texto });
                }
            };
            // Brillo suave arriba: un degradado continuo que se desvanece hacia abajo, sin cortes.
            // Barra lisa: sin el brillo degradado de arriba (se veia mas clara en el borde superior).
            let brillo = |rr: D2D_RECT_F, rad: f32, fuerza: f32| {
                if fuerza < 1.0 {
                    return;
                }
                use windows::core::Interface;
                use windows::Win32::Graphics::Direct2D::Common::{D2D1_GRADIENT_STOP, D2D_POINT_2F};
                use windows::Win32::Graphics::Direct2D::*;
                let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { return };
                let paradas = [
                    D2D1_GRADIENT_STOP { position: 0.0, color: rgba(1.0, 1.0, 1.0, fuerza) },
                    D2D1_GRADIENT_STOP { position: 0.6, color: rgba(1.0, 1.0, 1.0, fuerza * 0.25) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: rgba(1.0, 1.0, 1.0, 0.0) },
                ];
                let Ok(col) = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: rr.top }, endPoint: D2D_POINT_2F { x: 0.0, y: rr.bottom } };
                if let Ok(g) = rt.CreateLinearGradientBrush(&props, None, &col) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rr, radiusX: rad, radiusY: rad }, &g);
                }
            };
            // Bisel de Windows clasico sobre un rectangulo en pixeles.
            let bisel = |rr: D2D_RECT_F| {
                let p = 1.0f32.max(d.round());
                let lin = |x0: f32, y0: f32, x1: f32, y1: f32, c: D2D1_COLOR_F| {
                    if let Ok(br) = crate::render::pincel(dc, &c) {
                        dc.FillRectangle(&rect(x0.round(), y0.round(), x1.round(), y1.round()), &br);
                    }
                };
                lin(rr.left, rr.top, rr.right, rr.top + p, rgba(1.0, 1.0, 1.0, 1.0));
                lin(rr.left, rr.top, rr.left + p, rr.bottom, rgba(1.0, 1.0, 1.0, 1.0));
                lin(rr.left, rr.bottom - p, rr.right, rr.bottom, rgba(0.0, 0.0, 0.0, 1.0));
                lin(rr.right - p, rr.top, rr.right, rr.bottom, rgba(0.0, 0.0, 0.0, 1.0));
                lin(rr.left + p, rr.bottom - 2.0 * p, rr.right - p, rr.bottom - p, rgba(0.5, 0.5, 0.5, 1.0));
                lin(rr.right - 2.0 * p, rr.top + p, rr.right - p, rr.bottom - p, rgba(0.5, 0.5, 0.5, 1.0));
            };
            let radio = radio * tm.radio.min(1.6);
            // Radio de una pastilla (widget o grupo de apps); el hover usa el mismo para calzar.
            let rad_pastilla = |rr: D2D_RECT_F| ((rr.bottom - rr.top) / 2.0).min(radio);
            let borde_tema = |rr: D2D_RECT_F, rad: f32| match tm.barra_borde {
                tema::Borde::Color(c) => borde_rr(rr, rad, c),
                tema::Borde::Hype => {
                    if let Some(g) = render::pincel_hype(dc, rr, 0.10) {
                        for k in 1..=2 {
                            let e = k as f32 * 1.5 * d;
                            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(rr.left - e, rr.top - e, rr.right + e, rr.bottom + e), radiusX: rad + e, radiusY: rad + e }, &g, 1.5 * d, None);
                        }
                    }
                    if let Some(g) = render::pincel_hype(dc, rr, 0.93) {
                        let t = 2.0 * d;
                        dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(rr.left + t / 2.0, rr.top + t / 2.0, rr.right - t / 2.0, rr.bottom - t / 2.0), radiusX: rad, radiusY: rad }, &g, t, None);
                    }
                }
                tema::Borde::Bisel => bisel(rr),
                tema::Borde::Ninguno => {}
            };
            if panel {
                pintar_rr(rect(x0, y0, x1, y1), radio, fondo);
            } else {
                match tm.modulo {
                    tema::Modulo::Islas => {
                        for (zi, &(a, e)) in rangos.iter().enumerate() {
                            if a >= e {
                                continue;
                            }
                            let l = colocados[a..e].iter().map(|(_, r)| r.left).fold(f32::MAX, f32::min) - 8.0 * d;
                            let rt = colocados[a..e].iter().map(|(_, r)| r.right).fold(f32::MIN, f32::max) + 8.0 * d;
                            if tm.sombra_dura {
                                // Bruto: bloque con sombra dura (sube medio corrimiento para que la sombra quepa abajo)
                                // y la isla del centro en el color de acento.
                                // La isla ocupa todo el alto (los iconos no quedan bajo el borde grueso);
                                // la sombra dura se ve a la derecha y abajo hasta donde da la ventana.
                                let cap = rect(l, y0, rt, y1);
                                let rad = radio.min((cap.bottom - cap.top) / 2.0);
                                sombra_dura(cap, rad);
                                pintar_rr(cap, rad, if zi == 1 { D2D1_COLOR_F { a: 1.0, ..tm.acento } } else { fondo });
                                borde_tema(cap, rad);
                                continue;
                            }
                            let cap = rect(l, y0 + 1.0 * d, rt, y1 - 1.0 * d);
                            let rad = radio.min((cap.bottom - cap.top) / 2.0);
                            for k in 1..=3 {
                                let e = k as f32 * 1.2 * d;
                                // La sombra no pasa del borde de la ventana (si no, se ve cortada abajo).
                                let abajo = (cap.bottom + e + 1.5 * d).min(h as f32);
                                pintar_rr(rect(cap.left - e, cap.top - e + 1.5 * d, cap.right + e, abajo), rad + e, rgba(0.0, 0.0, 0.0, 0.06));
                            }
                            pintar_rr(cap, rad, fondo);
                            brillo(cap, rad, 0.05);
                            borde_tema(cap, rad);
                        }
                    }
                    // Las pastillas se dibujan una por widget mas abajo, junto a cada elemento.
                    tema::Modulo::Pastillas => {}
                    tema::Modulo::Barra => {
                        let rr = rect(x0, y0, x1, y1);
                        pintar_rr(rr, radio, fondo);
                        if !tm.clasico {
                            brillo(rr, radio, if tm.desenfoque { 0.1 } else { 0.05 });
                        }
                        // Sin borde en ningun lado: primero se quito
                        // el de abajo porque se veia como una linea que separaba la barra de los
                        // paneles pegados; despues pidio quitar tambien arriba y los lados.
                        match tm.barra_borde {
                            tema::Borde::Color(_) => {}
                            _ => borde_tema(rr, radio),
                        }
                        if tm.barrido {
                            // Lineas de barrido CRT: estaticas, sin repintados extra.
                            if let Ok(lb) = crate::render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.22)) {
                                let paso = (3.0 * d).round().max(2.0);
                                let mut yy = y0.round() + 1.0;
                                while yy < y1 {
                                    dc.FillRectangle(&rect(x0, yy, x1, yy + 1.0), &lb);
                                    yy += paso;
                                }
                            }
                        }
                        // Sin la linea de brillo inferior: con paneles pegados se leia como un
                        // corte en la union y al usuario no le gustaba.
                    }
                }
            }
            if panel {
                if let Ok(borde) = crate::render::pincel(dc, &tinta_b(0.12)) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x0 + 0.5, y0 + 0.5, x1 - 0.5, y1 - 0.5), radiusX: radio, radiusY: radio }, &borde, 1.0, None);
                }
            }
            // Bloque de apps: un fondo comun detras de cada grupo seguido.
            let mut i = 0;
            while i < colocados.len() {
                if !es_app(&colocados[i].0.id) {
                    i += 1;
                    continue;
                }
                let (mut l, mut r_) = (colocados[i].1.left, colocados[i].1.right);
                while i < colocados.len() && es_app(&colocados[i].0.id) {
                    l = l.min(colocados[i].1.left);
                    r_ = r_.max(colocados[i].1.right);
                    i += 1;
                }
                let grupo = rect(l - 3.0 * d, iy0, r_ + 3.0 * d, iy1);
                if !panel && tm.modulo == tema::Modulo::Pastillas {
                    // En Pastillas el grupo de apps lleva su propia pastilla, igual que los demas widgets.
                    let rad = rad_pastilla(grupo);
                    sombra_dura(grupo, rad);
                    pintar_rr(grupo, rad, fondo);
                    if let tema::Borde::Color(c) = tm.barra_borde {
                        borde_rr(grupo, rad, c);
                    }
                } else if crate::tema::colores_propios(tm.id) {
                    // Vantel (estilo Mac): las apps van directo sobre la barra, sin capsula.
                } else if let Ok(fb) = crate::render::pincel(dc, &tinta_b(0.06)) {
                    let ra = (9.0 * d * tm.radio.min(1.6)).min((iy1 - iy0) / 2.0);
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: grupo, radiusX: ra, radiusY: ra }, &fb);
                }
            }
            for (it, rr) in &colocados {
                if es_app(&it.id) {
                    // Indicador bajo el icono, entre el y el borde de la barra (antes quedaba tapado por el
                    // icono): una marca del acento en la app en uso y un punto por cada ventana, hasta tres.
                    let cx = (rr.left + rr.right) / 2.0;
                    let activa = (it.color.r - tm.acento.r).abs() < 0.01 && (it.color.g - tm.acento.g).abs() < 0.01 && (it.color.b - tm.acento.b).abs() < 0.01;
                    let cuantas = it.id.strip_prefix("app:").and_then(|n| n.parse::<usize>().ok()).and_then(|n| app.apps.grupos.get(n)).map_or(1, |g| g.ventanas.len()).clamp(1, 3);
                    let (punto, aire, alto) = (3.0 * d, 2.5 * d, 2.0 * d);
                    let primero = if activa { 11.0 * d } else { punto };
                    let mut px = cx - (primero + (cuantas - 1) as f32 * (punto + aire)) / 2.0;
                    let base = y1 - 2.0 * d;
                    for n in 0..cuantas {
                        let wp = if n == 0 { primero } else { punto };
                        pintar_rr(rect(px, base - alto, px + wp, base), alto / 2.0, if activa { tm.acento } else { tinta_b(0.55) });
                        px += wp + aire;
                    }
                }
                if !panel && tm.modulo == tema::Modulo::Pastillas && !es_app(&it.id) {
                    let rad = rad_pastilla(*rr);
                    sombra_dura(*rr, rad);
                    pintar_rr(*rr, rad, fondo);
                    if let tema::Borde::Color(c) = tm.barra_borde {
                        borde_rr(*rr, rad, c);
                    }
                }
                if it.id == ID_CAPSULA {
                    let ent = app.anim.valor_o(ID_CAPSULA, 1.0);
                    let enc = (1.0 - ent) * 4.0 * d;
                    let pr = rect(rr.left + enc, rr.top + enc * 0.5, rr.right - enc, rr.bottom - enc * 0.5);
                    let rad = ((pr.bottom - pr.top) / 2.0).min(radio.max(6.0 * d) + 4.0 * d);
                    if tm.sombra_dura {
                        sombra_dura(pr, rad);
                        pintar_rr(pr, rad, D2D1_COLOR_F { a: 1.0, ..tm.acento2 });
                        borde_rr(pr, rad, D2D1_COLOR_F { a: 1.0, ..tm.texto });
                    } else {
                        pintar_rr(pr, rad, D2D1_COLOR_F { a: 0.2 * ent, ..tm.acento });
                        borde_rr(pr, rad, D2D1_COLOR_F { a: 0.55 * ent, ..tm.acento });
                    }
                    // Lo que le queda: una linea fina abajo que se acorta.
                    if let Some((_, avance)) = notificaciones::capsula(app.cfg.notificaciones.segundos) {
                        let ancho_l = (pr.right - pr.left - 2.0 * rad) * (1.0 - avance);
                        if ancho_l > 1.0 {
                            pintar_rr(rect(pr.left + rad, pr.bottom - 2.5 * d, pr.left + rad + ancho_l, pr.bottom - 1.0 * d), 0.75 * d, D2D1_COLOR_F { a: 0.7 * ent, ..tm.acento });
                        }
                    }
                }
                // Pastilla al pasar el mouse: aparece y se va suavemente, y crece un poco al aparecer.
                let hv = app.anim.valor(&it.id).max(if hover.as_deref() == Some(it.id.as_str()) && app.anim.valor_o(&it.id, -1.0) < 0.0 { 1.0 } else { 0.0 });
                if hv > 0.01 {
                    // Visible en cualquier tema: tinta del texto encima del fondo (clara en oscuros, oscura en claros).
                    let enc = (1.0 - hv) * 3.0 * d;
                    // En Bruto el relleno va por dentro del borde grueso para no taparlo.
                    let g = if tm.superficie == tema::Superficie::Bruta { tm.grosor * d } else { 0.0 };
                    let pr = rect(rr.left + enc + g, rr.top + enc * 0.6 + g, rr.right - enc - g, rr.bottom - enc * 0.6 - g);
                    let rh = if !panel && tm.modulo == tema::Modulo::Pastillas && !es_app(&it.id) {
                        // Calza con la curva de la pastilla de fondo.
                        (rad_pastilla(*rr) - enc * 0.6).max(0.0)
                    } else {
                        (7.0 * d * tm.radio.min(1.6)).min((pr.bottom - pr.top) / 2.0)
                    };
                    let (relleno, linea) = match tm.superficie {
                        tema::Superficie::Contorno => (D2D1_COLOR_F { a: 0.10 * hv, ..tm.acento }, D2D1_COLOR_F { a: 0.45 * hv, ..tm.acento }),
                        tema::Superficie::Tonal => (D2D1_COLOR_F { a: 0.16 * hv, ..tm.acento }, D2D1_COLOR_F { a: 0.0, ..tm.acento }),
                        // Bruto: el bloque se pinta entero de acento, sin transparencias tibias.
                        tema::Superficie::Bruta => (D2D1_COLOR_F { a: 0.9 * hv, ..tm.acento2 }, D2D1_COLOR_F { a: 0.0, ..tm.acento2 }),
                        _ => (tinta_b((if tm.claro { 0.08 } else { 0.10 }) * hv), tinta_b(0.08 * hv)),
                    };
                    if let Ok(hb) = crate::render::pincel(dc, &relleno) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pr, radiusX: rh, radiusY: rh }, &hb);
                    }
                    if linea.a > 0.001 {
                        if let Ok(hb) = crate::render::pincel(dc, &linea) {
                            dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(pr.left + 0.5, pr.top + 0.5, pr.right - 0.5, pr.bottom - 0.5), radiusX: rh, radiusY: rh }, &hb, 1.0, None);
                        }
                    }
                }
                if it.id == "separador" {
                    if let Ok(lb) = crate::render::pincel(dc, &it.color) {
                        let cx = ((rr.left + rr.right) / 2.0).round() + 0.5;
                        let alto = (rr.bottom - rr.top) * 0.28;
                        dc.DrawLine(windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: cx, y: rr.top + alto }, windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: cx, y: rr.bottom - alto }, &lb, 1.0, None);
                    }
                    continue;
                }
                let mut x = rr.left + pad;
                if it.visual {
                    let n = vis_barras as usize;
                    let alto = rr.bottom - rr.top - 8.0 * d;
                    if let Ok(br) = crate::render::pincel(dc, &it.color) {
                        for i in 0..n {
                            let v = vis.get(i).copied().unwrap_or(0.0).clamp(0.04, 1.0);
                            let hh = alto * v;
                            let cx = x + i as f32 * 5.0 * d;
                            let cy = (rr.top + rr.bottom) / 2.0;
                            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx, cy - hh / 2.0, cx + 3.0 * d, cy + hh / 2.0), radiusX: 1.5 * d, radiusY: 1.5 * d }, &br);
                        }
                    }
                    continue;
                }
                if let Some(Imagen::Fondo(k, _)) = &it.imagen {
                    if let Some(bm) = app.bars[idx].imagenes.get(&format!("p:{k}")) {
                        let op_img = app.cfg.multimedia.opacidad_portada;
                        render::dibujar_portada_fondo(dc, bm, *rr, 6.0 * d, op_img, rgba(r * op, g * op, bl * op, op));
                    }
                }
                if let Some(im) = it.imagen.as_ref().filter(|im| !matches!(im, Imagen::Fondo(..))) {
                    let key = match im {
                        Imagen::Portada(k, _) | Imagen::Fondo(k, _) => format!("p:{k}"),
                        Imagen::Icono(h) => format!("i:{h}"),
                        Imagen::Bandeja(k, ver, _) => format!("b:{k}:{ver}"),
                    };
                    let cy = (rr.top + rr.bottom) / 2.0 - if es_app(&it.id) { 1.5 * d } else { 0.0 };
                    let (iw, ih) = match im {
                        Imagen::Portada(..) | Imagen::Fondo(..) => (alto_portada * proporcion, alto_portada),
                        Imagen::Icono(_) => (img_tam, img_tam),
                        Imagen::Bandeja(..) => (img_tam * 0.8, img_tam * 0.8),
                    };
                    if let Some(bm) = app.bars[idx].imagenes.get(&key) {
                        let radio_img = if matches!(im, Imagen::Portada(..)) { 5.0 * d } else { 0.0 };
                        render::dibujar_imagen(dc, bm, rect(x, cy - ih / 2.0, x + iw, cy + ih / 2.0), radio_img);
                    } else if let (Imagen::Icono(_), Some(f)) = (im, fmts_ico.get(&it.estilo)) {
                        // Sin icono propio: un icono generico de ventana en vez de un hueco vacio.
                        let s = iconos::glifo(&it.estilo, "ventana").to_string();
                        render::draw_icono(dc, &app.gpu.dwrite, f, &s, rect(x, cy - ih / 2.0, x + iw, cy + ih / 2.0), it.color);
                    }
                    x += iw + if it.texto.is_empty() { 0.0 } else { gap };
                }
                if let (Some(c), Some(f)) = (it.icono, fmts_ico.get(&it.estilo)) {
                    let s = c.to_string();
                    let iw = medir_icono(&app.gpu.dwrite, f, &s);
                    // Logo de Inicio: gira un cuarto de vuelta y crece mientras el menu esta abierto
                    // (y una vez al arrancar Vantel, como presentacion).
                    // La flecha de Desbordamiento apunta a la derecha cerrada y gira hacia abajo al abrirse.
                    let (angulo, esc) = if it.id == "inicio" {
                        let g = app.anim.valor_o("logo_inicio", 0.0);
                        (-g * std::f32::consts::FRAC_PI_2, 1.0 + 0.18 * g)
                    } else if it.id == ID_FLECHA {
                        (-(1.0 - app.anim.valor_o(CLAVE_FLECHA, 0.0)) * std::f32::consts::FRAC_PI_2, 1.0)
                    } else {
                        (0.0, 1.0)
                    };
                    let girar = angulo.abs() > 0.001 || (esc - 1.0).abs() > 0.001;
                    if girar {
                        let (cx, cy) = (x + iw / 2.0, (rr.top + rr.bottom) / 2.0);
                        let (sn, cs) = angulo.sin_cos();
                        let m = windows::Foundation::Numerics::Matrix3x2 { M11: esc * cs, M12: esc * sn, M21: -esc * sn, M22: esc * cs, M31: cx - esc * (cs * cx - sn * cy), M32: cy - esc * (sn * cx + cs * cy) };
                        dc.SetTransform(&m);
                    }
                    render::draw_icono(dc, &app.gpu.dwrite, f, &s, rect(x, rr.top, x + iw, rr.bottom), it.color);
                    if girar {
                        dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
                    }
                    x += iw + gap;
                }
                if !it.texto.is_empty() {
                    if let Some(f) = fmt_txt.as_ref() {
                        let col = if it.id == "reloj" { it.color } else { tinta_b(0.92) };
                        let t = mostrar(&it.texto);
                        // En el reloj manda la hora: la fecha va antes y mas tenue.
                        let hora = if it.id == "reloj" { t.find(':').map(|p| t[..p].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |q| q + t[q..].chars().next().map_or(1, char::len_utf8))) } else { None };
                        match hora.filter(|p| *p > 0) {
                            Some(p) => {
                                let xh = x + medir(&app.gpu.dwrite, f, &t) - medir(&app.gpu.dwrite, f, &t[p..]);
                                draw_text(dc, f, t[..p].trim_end(), rect(x, rr.top, xh, rr.bottom), D2D1_COLOR_F { a: col.a * 0.62, ..col }, DWRITE_TEXT_ALIGNMENT_LEADING);
                                draw_text(dc, f, &t[p..], rect(xh, rr.top, rr.right, rr.bottom), col, DWRITE_TEXT_ALIGNMENT_LEADING);
                            }
                            None => draw_text(dc, f, &t, rect(x, rr.top, rr.right, rr.bottom), col, DWRITE_TEXT_ALIGNMENT_LEADING),
                        }
                    }
                }
            }
            let _ = dc.EndDraw(None, None);
        }
        // Cada widget con su nombre y lo que muestra: «Procesador, 12 %».
        lector::cuadro(hwnd, || {
            colocados.iter().filter(|(it, _)| it.id != "separador").map(|(it, r)| {
                let n = if it.id == ID_FLECHA { i18n::tr("Más íconos").to_string() } else if let Some(i) = it.id.strip_prefix("app:").and_then(|i| i.parse::<usize>().ok()) { app.apps.grupos.get(i).map(|g| g.nombre.clone()).unwrap_or_default() } else { notch_vistas::nombre(&it.id) };
                let n = if it.texto.is_empty() || it.texto == n { n } else { format!("{n}, {}", it.texto) };
                lector::Pieza { nombre: n, ..lector::Pieza::nueva(*r, lector::Tipo::Boton) }
            }).collect()
        });
        let _ = surf.present();
        app.bars[idx].zonas = colocados.into_iter().map(|(it, r)| (it.id, r)).collect();
    });
}

/// Firma de lo que muestra la barra: si no cambio, no hace falta redibujarla.
fn firma_barra(app: &App) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for zona in ["flecha", "izquierda", "centro", "derecha"] {
        zona.hash(&mut h);
        for it in items(app, zona) {
            it.id.hash(&mut h);
            it.icono.hash(&mut h);
            it.texto.hash(&mut h);
            it.visual.hash(&mut h);
            it.estilo.hash(&mut h);
            for c in [it.color.r, it.color.g, it.color.b, it.color.a] {
                c.to_bits().hash(&mut h);
            }
            match &it.imagen {
                Some(Imagen::Portada(k, _)) | Some(Imagen::Fondo(k, _)) => k.hash(&mut h),
                Some(Imagen::Icono(i)) => i.hash(&mut h),
                Some(Imagen::Bandeja(k, ver, _)) => {
                    k.hash(&mut h);
                    ver.hash(&mut h);
                }
                None => 0u8.hash(&mut h),
            }
        }
    }
    h.finish()
}

/// Repintado del reloj de cada segundo: los paneles abiertos siempre, las barras solo si cambio algo.
/// Pide repintar todo en la proxima vuelta (por ejemplo, cambio el color sacado del fondo).
static REPINTAR_TODO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn pedir_repintar_todo() {
    REPINTAR_TODO.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Cambio el modo claro u oscuro, o la transparencia, en Windows: Mapple se vuelve a dibujar.
fn revisar_windows() {
    thread_local!(static VISTO: Cell<Option<(bool, bool)>> = const { Cell::new(None) });
    let ahora = Some((accesible::windows_claro(), accesible::sin_transparencia()));
    let antes = VISTO.with(|v| v.replace(ahora));
    if antes.is_none() || antes == ahora {
        return;
    }
    let Some(tm) = con_app(|a| tema::por_id(&a.cfg.barra.estilo)).filter(|t| t.refinado) else { return };
    let barras: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect()).unwrap_or_default();
    for h in barras {
        render::desenfoque(h, tm.desenfoque);
    }
    REPINTAR_TODO.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn pintar_si_cambia() {
    revisar_windows();
    if REPINTAR_TODO.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if let Some(id) = con_app(|a| a.cfg.barra.estilo.clone()) {
            tema::fijar(&id);
        }
        pintar_todo();
        notch::pintar_todo();
        dock::despertar();
    }
    let (cambio, paneles, barras) = con_app(|a| {
        let f = firma_barra(a);
        let c = f != a.firma_barra;
        a.firma_barra = f;
        let p: Vec<HWND> = a.bars.iter().filter(|b| b.panel.is_some()).map(|b| b.hwnd).collect();
        let b: Vec<HWND> = a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect();
        (c, p, b)
    })
    .unwrap_or((true, vec![], vec![]));
    for h in paneles {
        pintar(h);
    }
    if cambio {
        for h in barras {
            pintar(h);
        }
    }
}

/// Capsula de notificacion: si llego una nueva entra con animacion; mientras se ve, la barra se
/// redibuja cada segundo para que la linea de tiempo avance.
fn revisar_capsula() {
    static ULTIMA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let actual = con_app(|a| {
        let c = &a.cfg.notificaciones;
        (c.capsula && !notificaciones::no_molestar(c.no_molestar)).then(|| notificaciones::capsula(c.segundos).map(|_| notificaciones::turno())).flatten()
    })
    .flatten();
    let Some(turno) = actual else {
        // Paso su tiempo (o se cerro): el aviso se recoge hacia la barra.
        if let Some(h) = toast_hwnd() {
            cerrar_toast(h);
        }
        return;
    };
    if ULTIMA.swap(turno, std::sync::atomic::Ordering::Relaxed) != turno {
        if let Some(c) = con_app(|a| a.cfg.notificaciones.clone()) {
            notificaciones::sonar(&c);
        }
        if !con_app(|a| a.cfg.notch.activo && a.cfg.notch.avisos).unwrap_or(false) {
            abrir_toast();
        }
    } else if let Some(h) = toast_hwnd() {
        // La linea de tiempo del aviso avanza.
        pintar(h);
    }
}

/// Ventana del aviso, si esta a la vista (no cuenta la que se esta recogiendo).
fn toast_hwnd() -> Option<HWND> {
    con_app(|a| a.bars.iter().find(|b| b.panel.as_deref() == Some(ID_TOAST) && !b.cerrando).map(|b| b.hwnd)).flatten()
}

/// Muestra el aviso: sale de la barra debajo del reloj (o a la derecha si no hay reloj), con
/// la misma animacion que los desplegables. Si ya habia uno, se actualiza su contenido.
fn abrir_toast() {
    if let Some(h) = toast_hwnd() {
        pintar(h);
        return;
    }
    for (h, m) in con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| (b.hwnd, b.monitor)).collect::<Vec<_>>()).unwrap_or_default() {
        barra_extras::mostrar_ya(h, m);
    }
    let datos = con_app(|a| {
        let b = a.bars.iter().find(|b| b.panel.is_none() && b.zonas.iter().any(|(z, _)| z == "reloj")).or_else(|| a.bars.iter().find(|b| b.panel.is_none()))?;
        let d = b.dpi;
        let (w, h) = desplegables::tamano(a, ID_TOAST, d);
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(b.hwnd, &mut wr);
        }
        let m = b.monitor;
        let x = match b.zonas.iter().find(|(z, _)| z == "reloj") {
            Some((_, r)) => wr.left as f32 + (r.left + r.right) / 2.0 - w / 2.0,
            None => m.right as f32 - w - 12.0 * d,
        };
        let x = x.clamp(m.left as f32 + 6.0 * d, m.right as f32 - w - 6.0 * d);
        let pegado = desplegables::es_pegado(a, ID_TOAST);
        let oreja = if pegado { desplegables::OREJA * d } else { 0.0 };
        let x = if pegado { limitar_pegado(a, &wr, x, w, oreja, d) } else { x };
        let y = wr.top as f32 + (a.cfg.barra.margen_arriba + a.cfg.barra.alto) as f32 * d + if pegado { 0.0 } else { 6.0 * d };
        Some(((x - oreja) as i32, y as i32, (w + 2.0 * oreja) as i32, h as i32, d, m))
    })
    .flatten();
    let Some((x, y, w, h, d, m)) = datos else { return };
    let Some(hwnd) = nueva_ventana(x, y, w, h, true) else { return };
    con_app(|a| a.bars.push(Bar { hwnd, monitor: m, dpi: d, surface: None, appbar: false, panel: Some(ID_TOAST.into()), zonas: Vec::new(), hover: None, imagenes: Default::default(), oculta: false, cerrando: false }));
    if con_app(|a| tema::vidrio_paneles(&a.cfg.barra.estilo)).unwrap_or(false) {
        render::desenfoque(hwnd, true);
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // La linea de tiempo del aviso baja de forma continua (unas 30 veces por segundo).
        SetTimer(hwnd, TIMER_TOAST, 33, None);
    }
    con_app(|a| {
        let ms = a.cfg.animacion.ms_abrir();
        a.anim.tramo(&format!("abrir:{}", hwnd.0 as isize), Some(0.0), 1.0, ms, anim::Curva::Posar);
    });
    animar_panel(hwnd);
    pintar(hwnd);
}

/// El aviso se recoge hacia la barra y despues se destruye.
fn cerrar_toast(h: HWND) {
    let animado = con_app(|a| {
        if a.cfg.animacion.apertura == "ninguna" {
            return false;
        }
        let ms = a.cfg.animacion.ms_cerrar();
        a.anim.tramo(&format!("abrir:{}", h.0 as isize), None, 0.0, ms, anim::Curva::Despegar);
        if let Some(b) = a.bars.iter_mut().find(|b| b.hwnd == h) {
            b.cerrando = true;
        }
        true
    })
    .unwrap_or(false);
    if animado {
        animar_panel(h);
    } else {
        destruir_panel(h);
    }
}

/// La bandeja del sistema cambio: se redibuja la barra y, si esta abierto, el panel de la flecha.
pub(crate) fn bandeja_cambio() {
    if panel_id().as_deref() == Some(ID_FLECHA) {
        ajustar_panel();
    }
    pintar_todo();
}

fn pintar_todo() {
    let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().map(|b| b.hwnd).collect()).unwrap_or_default();
    for h in hwnds {
        pintar(h);
    }
}

/// Registra la combinacion elegida para el buscador (y suelta la anterior).
fn registrar_buscador() {
    thread_local!(static PUESTO: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    let Some(k) = con_app(|a| a.cfg.inicio.atajo_buscador.clone()) else { return };
    let b = atajos::buscador(&k);
    atajos::BUSCADOR_PUESTO.store(atajos::BUSCADOR.iter().position(|x| x.0 == b.0).unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    if PUESTO.with(|p| p.replace(b.0.to_string())) == b.0 {
        return;
    }
    unsafe {
        let _ = UnregisterHotKey(None, HOTKEY_BUSCAR);
        if b.0 != "ninguno" && RegisterHotKey(None, HOTKEY_BUSCAR, b.2 | MOD_NOREPEAT, b.3 .0 as u32).is_err() {
            config::log(&format!("No se pudo registrar {} (otra app ya lo usa, por ejemplo Flow Launcher o PowerToys Run).", b.1));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Tamaño de cada desplegable: se arrastra su borde de abajo y todo lo de adentro crece con el
// ---------------------------------------------------------------------------------------------

struct Tiron {
    hwnd: HWND,
    id: String,
    /// Centro horizontal y borde de arriba del panel (no se mueven), en pixeles de pantalla.
    centro: f32,
    arriba: f32,
    /// Se tomo una esquina (manda el ancho y el alto) o el borde (solo el alto).
    esquina: bool,
    /// Escala sin el tamaño propio del widget.
    base: f32,
    /// Lo que separa el punto tomado del borde exacto (para que no salte al empezar).
    ajuste: f32,
}

thread_local! {
    static TIRON: RefCell<Option<Tiron>> = const { RefCell::new(None) };
    /// Cuando y en que ventana se solto el borde la ultima vez (para el doble clic).
    static ULTIMO_TIRON: Cell<(isize, u32)> = const { Cell::new((0, 0)) };
}

fn ajustable(id: &str) -> bool {
    desplegables::tiene(id) || id.starts_with("app:") || id == "paquetes"
}

/// El punto (de la ventana) esta en el borde que se arrastra: Some(true) en una esquina.
fn en_borde(hwnd: HWND, lp: LPARAM) -> Option<bool> {
    let (x, y) = ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    let (d, oreja) = con_app(|a| {
        let b = a.bars.iter().find(|b| b.hwnd == hwnd && !b.cerrando)?;
        let id = b.panel.as_deref().filter(|id| ajustable(id))?;
        Some((b.dpi, if desplegables::es_pegado(a, id) { desplegables::OREJA * b.dpi } else { 0.0 }))
    })
    .flatten()?;
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let (w, h) = (r.right as f32, r.bottom as f32);
    if x < oreja || x > w - oreja || y > h {
        return None;
    }
    let (borde, esquina) = ((7.0 * d).max(6.0), (16.0 * d).max(12.0));
    if y >= h - esquina && (x <= oreja + esquina || x >= w - oreja - esquina) {
        Some(true)
    } else {
        (y >= h - borde).then_some(false)
    }
}

/// Escala que pone el borde del panel bajo el mouse.
fn escala_tiron(a: &App, t: &Tiron, pt: POINT) -> f32 {
    let (w, h) = desplegables::tamano(a, &t.id, 1.0);
    let (dx, dy) = ((pt.x as f32 - t.centro).abs(), pt.y as f32 - t.arriba);
    if t.esquina {
        // Proyeccion sobre la diagonal: la esquina sigue al mouse sin deformar el panel.
        (dx * w / 2.0 + dy * h) / (w * w / 4.0 + h * h).max(1.0)
    } else {
        dy / h.max(1.0)
    }
}

fn empezar_tiron(hwnd: HWND, esquina: bool) {
    let (mut pt, mut r) = (POINT::default(), RECT::default());
    let ahora = unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = GetWindowRect(hwnd, &mut r);
        GetMessageTime() as u32
    };
    // Doble clic: vuelve a su tamaño normal.
    let (antes, cuando) = ULTIMO_TIRON.with(|u| u.replace((hwnd.0 as isize, ahora)));
    if antes == hwnd.0 as isize && ahora.wrapping_sub(cuando) < unsafe { GetDoubleClickTime() } {
        fijar_tamano(hwnd, 1.0);
        con_app(guardar_cfg);
        return;
    }
    let t = con_app(|a| {
        let b = a.bars.iter().find(|b| b.hwnd == hwnd)?;
        let id = b.panel.clone()?;
        let propio = a.cfg.escala_panel(&id) / a.cfg.barra.escala_paneles.clamp(0.8, 1.6);
        let mut t = Tiron { hwnd, centro: (r.left + r.right) as f32 / 2.0, arriba: r.top as f32, esquina, base: b.dpi / propio, ajuste: 1.0, id };
        t.ajuste = b.dpi / escala_tiron(a, &t, pt).max(0.01);
        Some(t)
    })
    .flatten();
    if t.is_some() {
        TIRON.with(|x| *x.borrow_mut() = t);
        unsafe {
            SetCapture(hwnd);
        }
    }
}

/// Sigue al mouse mientras se arrastra el borde. False si no se esta arrastrando.
fn mover_tiron() -> bool {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let r = TIRON.with(|x| {
        let x = x.borrow();
        let t = x.as_ref()?;
        Some((t.hwnd, con_app(|a| escala_tiron(a, t, pt) * t.ajuste / t.base)?))
    });
    let Some((hwnd, k)) = r else { return false };
    fijar_tamano(hwnd, k);
    true
}

fn soltar_tiron() -> bool {
    if TIRON.with(|x| x.borrow_mut().take()).is_none() {
        return false;
    }
    con_app(guardar_cfg);
    true
}

/// Cambia el tamaño propio del panel abierto: la ventana, la letra, los iconos y las zonas a la vez.
fn fijar_tamano(hwnd: HWND, k: f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let centro = (r.left + r.right) as f32 / 2.0;
    let nuevo = con_app(|a| {
        let i = a.bars.iter().position(|b| b.hwnd == hwnd)?;
        let (id, m, antes) = (a.bars[i].panel.clone()?, a.bars[i].monitor, a.bars[i].dpi);
        let general = a.cfg.barra.escala_paneles.clamp(0.8, 1.6);
        let base = antes / (a.cfg.escala_panel(&id) / general);
        // Nunca mas grande que el monitor.
        let (w1, h1) = desplegables::tamano(a, &id, 1.0);
        let cabe = ((m.right - m.left) as f32 * 0.96 / w1).min((m.bottom - r.top) as f32 * 0.98 / h1) / base;
        let k = k.min(cabe).clamp(config::PANEL_MIN, config::PANEL_MAX);
        let k = (k * 100.0).round() / 100.0;
        let clave = config::clave_panel(&id).to_string();
        if (k - 1.0).abs() < 0.005 {
            a.cfg.tamanos.remove(&clave);
        } else {
            a.cfg.tamanos.insert(clave, k);
        }
        let d = base * k;
        a.bars[i].dpi = d;
        let (w, h) = desplegables::tamano(a, &id, d);
        let pegado = desplegables::es_pegado(a, &id);
        let oreja = if pegado { desplegables::OREJA * d } else { 0.0 };
        let x = (centro - w / 2.0).clamp(m.left as f32 + 6.0, (m.right as f32 - w - 6.0).max(m.left as f32 + 6.0));
        let barra = a.bars.iter().find(|b| b.panel.is_none() && b.monitor == m).map(|b| (b.hwnd, b.dpi));
        let x = match barra {
            Some((h, db)) if pegado => {
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetWindowRect(h, &mut wr);
                }
                limitar_pegado(a, &wr, x, w, oreja, db)
            }
            _ => x,
        };
        a.alto_objetivo = h.round() as i32;
        Some(((x - oreja) as i32, (w + 2.0 * oreja) as i32, h.round() as i32))
    })
    .flatten();
    let Some((x, w, h)) = nuevo else { return };
    if (x, w, h) != (r.left, r.right - r.left, r.bottom - r.top) {
        unsafe {
            let _ = KillTimer(hwnd, TIMER_ALTO);
            // WM_SIZE repinta en el mismo paso: el contenido nunca queda atras del borde.
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, r.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOCOPYBITS);
        }
    }
}

/// Recarga la configuracion si el archivo cambio.
fn revisar_config() {
    // Una nota rapida cambiada en Vantel Notas: el panel abierto la muestra al tiro.
    if con_app(|a| a.notas.al_dia()).unwrap_or(false) && panel_id().as_deref() == Some("notas") {
        pintar_todo();
    }
    let nuevo = config::modificado();
    if con_app(|a| a.cfg_mtime == nuevo).unwrap_or(true) {
        return;
    }
    let cfg = config::cargar();
    if con_app(|a| a.cfg.nombres_cortos != cfg.nombres_cortos || a.cfg.idioma != cfg.idioma).unwrap_or(false) {
        std::thread::spawn(asociaciones::nombrar_lanzadores);
    }
    // Lo que cambia el tamano de los widgets. Si solo cambio un color, los anchos se mantienen
    // y la barra no salta.
    let firma = |c: &Config| {
        let b = &c.barra;
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}",
            b.fuente, b.tamano_fuente, b.relleno, b.espaciado, b.alto, b.margen_izquierda, b.margen_derecha, c.iconos.tamano, c.iconos.estilo, c.widgets, c.reloj, b.estilo
        )
    };
    let tamanos_iguales = con_app(|a| firma(&a.cfg) == firma(&cfg)).unwrap_or(false);
    let rehacer = con_app(|a| {
        if !tamanos_iguales {
            a.anchos.clear();
        }
        a.clima.ubicar(lugar(&cfg));
        // Si cambia lo que define el espacio reservado, la ventana se recrea entera (hwnd
        // nuevo): Windows no cambia la reserva de una ventana ya registrada, ni con SETPOS
        // ni quitando y registrando de nuevo (comprobado).
        let (vb, nb) = (&a.cfg.barra, &cfg.barra);
        // Prender o apagar el notch, o pasar a "solo notch", cambia la barra entera.
        let (vn, nn) = (&a.cfg.notch, &cfg.notch);
        let notch_barra = vn.activo != nn.activo || (nn.activo && vn.barra != nn.barra);
        let r = notch_barra
            || vb.todos_los_monitores != nb.todos_los_monitores
            || (reserva_activa(nb)
                && (vb.alto != nb.alto || vb.margen_arriba != nb.margen_arriba || vb.margen_abajo != nb.margen_abajo || !reserva_activa(vb)));
        if !nb.solo_escritorio {
            AL_FRENTE.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        a.cfg = cfg;
        a.cfg_mtime = nuevo;
        r
    })
    .unwrap_or(false);
    // El estante se guarda o se borra del disco segun su opcion.
    estante::sincronizar_disco();
    if let Some((p, activo)) = con_app(|a| (a.cfg.paquetes.clone(), a.cfg.widgets.iter().any(|w| w.id == "paquetes" && w.activo))) {
        paquetes::configurar(&p, activo);
    }
    registrar_buscador();
    con_app(|a| banners::sincronizar(&a.cfg));
    notch::sincronizar();
    // El dock se crea, se mueve o se quita segun la barra de tareas en la config.
    dock::sincronizar();
    escritorio_widgets::sincronizar();
    menu_inicio::sincronizar();
    escritorio_menu::sincronizar(con_app(|a| a.cfg.fondos.menu_propio).unwrap_or(false));
    explorador_windows::sincronizar(con_app(|a| a.cfg.explorador.reemplazar).unwrap_or(false));
    // Fondo de pantalla: solo cambia algo si cambio su configuracion.
    if let Some(f) = con_app(|a| a.cfg.fondos.clone()) {
        fondos::aplicar(&f);
    }
    // La bandeja solo escucha los iconos de las apps mientras su widget esta activo.
    if app_bandeja_activa() {
        bandeja::iniciar();
    } else {
        bandeja::detener();
    }
    // La config nueva re-arma los reparos de reserva rendidos.
    REPAROS_RESERVA.with(|v| v.borrow_mut().clear());
    if rehacer {
        destruir_todo();
        crear_barras();
        return;
    }
    let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect()).unwrap_or_default();
    for h in hwnds {
        aplicar_geometria(h);
    }
    ajustar_panel();
    pintar_todo();
}

fn zona_en(hwnd: HWND, lp: LPARAM) -> Option<String> {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    con_app(|a| {
        a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.zonas.iter().find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(id, _)| id.clone()))
    })
    .flatten()
}

/// Posicion horizontal del cursor (0 a 1) dentro de la zona `id` de la ventana.
fn fraccion(hwnd: HWND, id: &str) -> f32 {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = ScreenToClient(hwnd, &mut pt);
    }
    con_app(|a| {
        a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.zonas.iter().find(|(z, _)| z == id)).map(|(_, r)| ((pt.x as f32 - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0))
    })
    .flatten()
    .unwrap_or(0.0)
}

fn panel_hwnd() -> Option<HWND> {
    con_app(|a| a.bars.iter().find(|b| b.panel.is_some() && !b.cerrando && b.panel.as_deref() != Some(ID_TOAST)).map(|b| b.hwnd)).flatten()
}

fn panel_id() -> Option<String> {
    con_app(|a| a.bars.iter().filter(|b| !b.cerrando && b.panel.as_deref() != Some(ID_TOAST)).find_map(|b| b.panel.clone())).flatten()
}

static PANEL_ABIERTO: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static GANCHO: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
const WM_CLIC_FUERA: u32 = WM_APP + 2;
/// Ya se leyo lo copiado (lo hace otro hilo).
const WM_COPIADO: u32 = WM_APP + 31;

/// Gancho del mouse activo solo mientras hay un desplegable abierto: avisa de cada clic en la pantalla
/// para cerrarlo si fue fuera de Vantel (no se pierde ningun clic, por rapido que sea).
unsafe extern "system" fn gancho_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use std::sync::atomic::Ordering;
    if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let p = PANEL_ABIERTO.load(Ordering::Relaxed);
        if p != 0 {
            let _ = PostMessageW(HWND(p as *mut _), WM_CLIC_FUERA, WPARAM(info.pt.x as u32 as usize), LPARAM(info.pt.y as isize));
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

fn activar_gancho(panel: HWND) {
    use std::sync::atomic::Ordering;
    PANEL_ABIERTO.store(panel.0 as isize, Ordering::Relaxed);
    if GANCHO.load(Ordering::Relaxed) == 0 {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho_mouse), hinst, 0) {
                GANCHO.store(h.0 as isize, Ordering::Relaxed);
            }
        }
    }
}

fn quitar_gancho() {
    use std::sync::atomic::Ordering;
    PANEL_ABIERTO.store(0, Ordering::Relaxed);
    let h = GANCHO.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(h as *mut _));
        }
    }
}

/// Mueve la animacion del logo de Inicio de la barra hacia `objetivo` (1 = girado, 0 = normal).
fn animar_logo(objetivo: f32, desde: Option<f32>) {
    con_app(|a| match desde {
        Some(d) => a.anim.desde("logo_inicio", d, objetivo),
        None => a.anim.ir("logo_inicio", objetivo),
    });
    let barras: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).map(|b| b.hwnd).collect()).unwrap_or_default();
    for h in barras {
        animar(h);
    }
}

fn cerrar_panel() {
    desplegables::FIJADO.store(false, std::sync::atomic::Ordering::Relaxed);
    if panel_id().as_deref() == Some("inicio") {
        animar_logo(0.0, None);
    }
    if panel_id().as_deref() == Some(ID_FLECHA) {
        girar_flecha(0.0);
    }
    quitar_gancho();
    VISTA.store(false, std::sync::atomic::Ordering::Relaxed);
    // Lo que se estaba escribiendo se guarda al cerrar.
    con_app(|a| {
        confirmar_campo(a, false);
        a.apps.soltar();
        a.procesos.confirmar = None;
        a.ev_confirmar = None;
        // Un borrador sin enviar se descarta; si se esta guardando, se espera la respuesta.
        if a.ev_editor.as_ref().is_some_and(|b| b.esperando.is_none()) {
            a.ev_editor = None;
        }
    });
    if panel_id().as_deref() == Some("aviso") {
        con_app(|a| a.reloj.sonando = false);
    }
    con_app(|a| {
        a.inicio_confirmar = None;
        a.inicio_apagado = false;
    });
    if let Some(h) = panel_hwnd() {
        let clave = format!("abrir:{}", h.0 as isize);
        let animado = con_app(|a| {
            if a.cfg.animacion.apertura == "ninguna" {
                return false;
            }
            let ms = a.cfg.animacion.ms_cerrar();
            a.anim.tramo(&clave, None, 0.0, ms, anim::Curva::Despegar);
            if let Some(b) = a.bars.iter_mut().find(|b| b.hwnd == h) {
                b.cerrando = true;
            }
            true
        })
        .unwrap_or(false);
        if animado {
            // Mientras se desvanece no recibe clics: el que venga va a lo que hay detras.
            unsafe {
                let _ = KillTimer(h, 9);
            }
            animar_panel(h);
        } else {
            destruir_panel(h);
        }
    }
}

/// Quita de verdad la ventana de un desplegable.
fn destruir_panel(h: HWND) {
    con_app(|a| {
        a.bars.retain(|b| b.hwnd != h);
        a.anim.quitar(&format!("abrir:{}", h.0 as isize));
    });
    unsafe {
        let _ = DestroyWindow(h);
    }
}

/// Tamano del panel de la flecha segun sus elementos.
fn ancho_panel(app: &App, d: f32) -> f32 {
    let b = &app.cfg.barra;
    let fmt_txt = text_format(&app.gpu.dwrite, &tema::letra(&b.estilo, &b.fuente), b.tamano_fuente * d, true).ok();
    let mut total = 12.0 * d;
    let img_tam = (b.alto as f32 * 0.62).max(14.0) * d;
    for it in items(app, "flecha") {
        // Iconos de la bandeja: mismo ancho y separacion que al dibujarlos.
        if it.id.starts_with("bandeja:") {
            total += img_tam * 0.8 + 12.0 * d + 2.0 * d;
            continue;
        }
        let mut a = (b.relleno * 2 + b.espaciado) as f32 * d;
        if matches!(it.imagen, Some(Imagen::Icono(_))) {
            a += img_tam + 5.0 * d;
        }
        if let (Some(c), Ok(f)) = (it.icono, icon_format(&app.gpu, &it.estilo, app.cfg.iconos.tamano * d)) {
            a += medir_icono(&app.gpu.dwrite, &f, &c.to_string());
        }
        if let (false, Some(f)) = (it.texto.is_empty(), fmt_txt.as_ref()) {
            a += 5.0 * d + medir(&app.gpu.dwrite, f, &it.texto);
        }
        total += a;
    }
    total
}

/// Abre el desplegable `id` (o el panel de la flecha) bajo su elemento. Si ya estaba abierto, lo cierra.
fn abrir_panel(barra: HWND, id: &str) {
    let abierto = panel_id();
    if abierto.is_some() {
        cerrar_panel();
        if abierto.as_deref() == Some(id) {
            return;
        }
    }
    if id == ID_FLECHA {
        girar_flecha(1.0);
    }
    if let Some(m) = monitor_de_barra(barra) {
        barra_extras::mostrar_ya(barra, m);
    }
    let datos = con_app(|a| {
        let b = a.bars.iter().find(|b| b.hwnd == barra)?;
        // El menu contextual sale donde se hizo clic; el resto, bajo su widget.
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        let mut wr0 = RECT::default();
        unsafe {
            let _ = GetWindowRect(barra, &mut wr0);
        }
        let x_menu = (cursor.x - wr0.left) as f32;
        let r_menu = D2D_RECT_F { left: x_menu, top: 0.0, right: x_menu, bottom: 0.0 };
        let r = if id == ID_MENU { r_menu } else { b.zonas.iter().find(|(z, _)| z == id).or_else(|| b.zonas.iter().find(|(z, _)| z == ID_FLECHA))?.1 };
        // Los desplegables usan su propia escala (mas grandes y faciles de leer); la flecha sigue a la barra.
        let d = if id == ID_FLECHA { b.dpi } else { b.dpi * a.cfg.escala_panel(id) };
        let (w, h) = if id == ID_FLECHA { (ancho_panel(a, d), (a.cfg.barra.alto as f32 * d).max(30.0 * d)) } else { desplegables::tamano(a, id, d) };
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(barra, &mut wr);
        }
        let m = b.monitor;
        let centro = wr.left as f32 + (r.left + r.right) / 2.0;
        let x = if id == ID_FLECHA { wr.left as f32 + r.right - w } else if id == ID_MENU { centro - 14.0 * d } else { centro - w / 2.0 };
        let x = x.clamp(m.left as f32 + 6.0 * d, m.right as f32 - w - 6.0 * d);
        // Pegado a la barra: sin separacion, y la ventana suma una oreja a cada lado.
        let pegado = desplegables::es_pegado(a, id);
        let oreja = if pegado { desplegables::OREJA * d } else { 0.0 };
        let separacion = if pegado { 0.0 } else { 6.0 };
        // Pegado: las orejas no pueden pasar por debajo de las puntas redondeadas de la barra.
        // La barra usa su propia escala (b.dpi): con la de los paneles (mas grande) el panel
        // quedaba unos pixeles separado de la barra.
        let x = if pegado { limitar_pegado(a, &wr, x, w, oreja, b.dpi) } else { x };
        let y = wr.top as f32 + (a.cfg.barra.margen_arriba + a.cfg.barra.alto) as f32 * b.dpi + separacion * d;
        let y = if id == ID_MENU && MENU_EN_CURSOR.load(std::sync::atomic::Ordering::Relaxed) { y.max(cursor.y as f32 + 4.0 * d).min(m.bottom as f32 - h - 6.0 * d) } else { y };
        Some(((x - oreja) as i32, y as i32, (w + 2.0 * oreja) as i32, h as i32, d, m))
    })
    .flatten();
    let Some((x, y, w, h, d, m)) = datos else { return };
    let Some(hwnd) = nueva_ventana(x, y, w, h, true) else { return };
    if con_app(|a| tema::vidrio_paneles(&a.cfg.barra.estilo)).unwrap_or(false) {
        render::desenfoque(hwnd, true);
        unsafe {
            // Esquinas redondeadas de Windows 11 para que el desenfoque no asome en las esquinas.
            // Pegado a la barra, la forma la da el recorte propio: Windows no debe redondear.
            let pegado = con_app(|a| desplegables::es_pegado(a, id)).unwrap_or(false);
            let _ = pegado;
            let pref: u32 = 1;
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(33), &pref as *const _ as *const _, 4);
        }
    }
    con_app(|a| a.bars.push(Bar { hwnd, monitor: m, dpi: d, surface: None, appbar: false, panel: Some(id.to_string()), zonas: Vec::new(), hover: None, imagenes: Default::default(), oculta: false, cerrando: false }));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // Revisa cada 40 ms si se hizo clic fuera del desplegable para cerrarlo.
        SetTimer(hwnd, 9, 40, None);
        activar_gancho(hwnd);
    }
    con_app(|a| {
        let ms = a.cfg.animacion.ms_abrir();
        a.anim.tramo(&format!("abrir:{}", hwnd.0 as isize), Some(0.0), 1.0, ms, anim::Curva::Posar);
    });
    animar_panel(hwnd);
    pintar(hwnd);
    if id == "inicio" {
        animar_logo(1.0, None);
    }
}

/// Revisa alarmas, temporizador y pomodoro; muestra el aviso y hace sonar mientras este abierto.
fn revisar_alarmas() {
    let t = unsafe { GetLocalTime() };
    let dia = ((t.wDayOfWeek + 6) % 7) as u8;
    let dia_anio = dias_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) as u32;
    let aviso = con_app(|a| {
        let cfg = a.cfg.alarmas.clone();
        a.reloj.revisar(&cfg, dia, t.wHour as u32, t.wMinute as u32, dia_anio);
        let mut una = std::mem::take(&mut a.reloj.una_vez);
        if !una.is_empty() {
            una.sort_unstable();
            for i in una.into_iter().rev() {
                if i < a.cfg.alarmas.alarmas.len() {
                    a.cfg.alarmas.alarmas.remove(i);
                    a.reloj.alarma_borrada(i);
                }
            }
            guardar_cfg(a);
        }
        a.reloj.aviso.take().map(|v| (v, cfg.sonido))
    })
    .flatten();
    if let Some(((titulo, texto), sonido)) = aviso {
        con_app(|a| {
            a.reloj.sonando = true;
            a.reloj.aviso = Some((titulo, texto));
        });
        abrir_aviso();
        if sonido {
            alarmas::sonar();
        }
    } else if con_app(|a| a.reloj.sonando && a.cfg.alarmas.sonido).unwrap_or(false) && t.wSecond % 2 == 0 {
        alarmas::sonar();
    }
}

/// Muestra el aviso de alarma arriba al centro del monitor principal.
fn abrir_aviso() {
    cerrar_panel();
    let datos = con_app(|a| {
        let b = a.bars.iter().find(|b| b.panel.is_none())?;
        let d = b.dpi;
        let (w, h) = desplegables::tamano(a, "aviso", d);
        let m = b.monitor;
        let x = m.left as f32 + ((m.right - m.left) as f32 - w) / 2.0;
        let y = m.top as f32 + (a.cfg.barra.margen_arriba + a.cfg.barra.alto) as f32 * d + 12.0 * d;
        Some((x as i32, y as i32, w as i32, h as i32, d, m))
    })
    .flatten();
    let Some((x, y, w, h, d, m)) = datos else { return };
    let Some(hwnd) = nueva_ventana(x, y, w, h, true) else { return };
    con_app(|a| a.bars.push(Bar { hwnd, monitor: m, dpi: d, surface: None, appbar: false, panel: Some("aviso".into()), zonas: Vec::new(), hover: None, imagenes: Default::default(), oculta: false, cerrando: false }));
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    pintar(hwnd);
}

/// Ajusta el alto del desplegable abierto si cambio su contenido, con una animacion corta.
fn redimensionar_panel() {
    if TIRON.with(|t| t.borrow().is_some()) {
        return;
    }
    let Some(h) = panel_hwnd() else { return };
    let Some(id) = panel_id().filter(|p| p != ID_FLECHA) else { return };
    let d = con_app(|a| a.bars.iter().find(|b| b.hwnd == h).map(|b| b.dpi).unwrap_or(1.0)).unwrap_or(1.0);
    let Some((_, alto)) = con_app(|a| desplegables::tamano(a, &id, d)) else { return };
    let alto = alto.round() as i32;
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    con_app(|a| a.alto_objetivo = alto);
    if (r.bottom - r.top - alto).abs() > 1 {
        unsafe {
            SetTimer(h, TIMER_ALTO, 10, None);
        }
    }
}

/// Un paso de la animacion del alto: se acerca al objetivo suavemente.
fn paso_alto(h: HWND) {
    let objetivo = con_app(|a| a.alto_objetivo).unwrap_or(0);
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    let actual = r.bottom - r.top;
    let falta = objetivo - actual;
    let nuevo = if objetivo <= 0 || falta.abs() <= 2 {
        unsafe {
            let _ = KillTimer(h, TIMER_ALTO);
        }
        objetivo.max(1)
    } else {
        actual + (falta as f32 * 0.38).round() as i32
    };
    if nuevo != actual {
        unsafe {
            // WM_SIZE repinta con el nuevo alto.
            let _ = SetWindowPos(h, HWND_TOPMOST, r.left, r.top, r.right - r.left, nuevo, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOCOPYBITS);
        }
    }
}

/// Si cambio la configuracion con el panel abierto, lo ajusta o lo cierra.
fn ajustar_panel() {
    let Some(h) = panel_hwnd() else { return };
    if panel_id().as_deref() != Some(ID_FLECHA) {
        cerrar_panel();
        return;
    }
    let sigue = con_app(|a| hay_flecha(a)).unwrap_or(false);
    if !sigue {
        cerrar_panel();
        return;
    }
    let w = con_app(|a| {
        let d = a.bars.iter().find(|b| b.hwnd == h).map(|b| b.dpi).unwrap_or(1.0);
        ancho_panel(a, d)
    })
    .unwrap_or(100.0);
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let _ = SetWindowPos(h, HWND_TOPMOST, r.right - w as i32, r.top, w as i32, r.bottom - r.top, SWP_NOACTIVATE);
    }
}

fn clic(hwnd: HWND, id: &str) {
    if con_app(|a| a.bars.iter().any(|b| b.hwnd == hwnd && b.panel.as_deref() == Some(ID_TOAST))).unwrap_or(false) {
        let noti = notificaciones::ultima_capsula();
        notificaciones::cerrar_capsula();
        cerrar_toast(hwnd);
        // Clic en el aviso (no en la X): abre el programa que lo mando. Si no se sabe cual es, el reloj,
        // donde esta la lista de notificaciones.
        if id == "toast:abrir" && !noti.is_some_and(|n| notificaciones::abrir_programa(&n)) {
            let barra = con_app(|a| a.bars.iter().find(|b| b.panel.is_none() && b.zonas.iter().any(|(z, _)| z == "reloj")).map(|b| b.hwnd)).flatten();
            if let Some(b) = barra {
                abrir_panel(b, "reloj");
            }
        }
        return;
    }
    if let Some(p) = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.panel.clone())).flatten() {
        if p != ID_FLECHA {
            // Clic dentro de un desplegable.
            let frac = fraccion(hwnd, id);
            let (repintar, cerrar) = con_app(|a| desplegables::clic(a, id, frac)).unwrap_or((false, false));
            if cerrar {
                cerrar_panel();
            } else if repintar {
                redimensionar_panel();
                pintar_todo();
                enfocar_campo();
            }
            return;
        }
        if let Some(clave) = id.strip_prefix("bandeja:") {
            cerrar_panel();
            bandeja::clic(clave, false);
            return;
        }
        // Clic en un widget dentro del panel de la flecha: abre su desplegable desde la barra.
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let barra = con_app(|a| {
            a.bars.iter().filter(|b| b.panel.is_none()).find(|b| pt.x >= b.monitor.left && pt.x < b.monitor.right).or_else(|| a.bars.first()).map(|b| b.hwnd)
        })
        .flatten();
        cerrar_panel();
        if let (Some(b), true) = (barra, desplegables::tiene(id)) {
            abrir_panel(b, id);
        }
        return;
    }
    if let Some(i) = id.strip_prefix("esc:").and_then(|x| x.parse::<usize>().ok()) {
        cerrar_panel();
        escritorios::ir(i);
        return;
    }
    if let Some(i) = barra_extras::PROPIOS.iter().position(|p| *p == id) {
        if let Some(u) = con_app(|a| a.cfg.propios.get(i).map(|p| p.clic.trim().to_string())).flatten().filter(|u| !u.is_empty()) {
            abrir(&u, "");
        }
        return;
    }
    if id == "fondos" {
        if let Some(f) = con_app(|a| a.cfg.fondos.clone()) {
            fondos::siguiente(&f);
        }
        return;
    }
    // Las actualizaciones de programas son una pagina de Cleaner: el widget la abre.
    if id == "paquetes" {
        cerrar_panel();
        limpiador::abrir("actualizaciones");
        return;
    }
    if id == "actualizaciones" {
        actualizaciones::buscar_ahora();
        abrir("ms-settings:windowsupdate", "");
        return;
    }
    if id == "lanzador" {
        cerrar_panel();
        lanzador::alternar();
        return;
    }
    if id == "nomolestar" {
        con_app(|a| {
            let nuevo = !notificaciones::no_molestar(a.cfg.notificaciones.no_molestar);
            a.cfg.notificaciones.no_molestar = notificaciones::fijar_no_molestar(nuevo);
            guardar_cfg(a);
        });
        pintar_todo();
        return;
    }
    if let Some(i) = id.strip_prefix("app:").and_then(|x| x.parse::<usize>().ok()) {
        let ventanas = con_app(|a| a.apps.grupos.get(i).map(|g| g.ventanas.clone())).flatten().unwrap_or_default();
        let vista_de_esta = VISTA.load(std::sync::atomic::Ordering::Relaxed) && panel_id().as_deref() == Some(id);
        match ventanas.as_slice() {
            [] => {}
            // Con varias ventanas, el clic deja fija la vista previa que ya estaba abierta.
            [_, _, ..] if vista_de_esta => VISTA.store(false, std::sync::atomic::Ordering::Relaxed),
            [h] => {
                cerrar_panel();
                apps::alternar(*h);
            }
            _ => abrir_panel(hwnd, id),
        }
        return;
    }
    if id == ID_CAPSULA {
        // La capsula abre el programa que mando el aviso; si no se sabe cual es, el reloj, donde esta la
        // lista de notificaciones.
        let noti = notificaciones::ultima_capsula();
        notificaciones::cerrar_capsula();
        cerrar_panel();
        if !noti.is_some_and(|n| notificaciones::abrir_programa(&n)) {
            abrir_panel(hwnd, "reloj");
        }
        return;
    }
    if let Some(clave) = id.strip_prefix("bandeja:") {
        cerrar_panel();
        bandeja::clic(clave, false);
        return;
    }
    if id == "procesos" {
        con_app(|a| a.procesos.actualizar());
    }
    match id {
        ID_FLECHA => abrir_panel(hwnd, ID_FLECHA),
        "idioma" => {
            sistema::siguiente_idioma();
        }
        "captura" => recorte::abrir_con_demora(),
        "activo" => alternar_activo(),
        "visualizador" => abrir_panel(hwnd, "media"),
        _ if desplegables::tiene(id) => {
            if id == "reloj" {
                con_app(|a| a.cal_offset = 0);
            }
            if id == "brillo" {
                con_app(|a| a.brillo.actualizar());
            }
            if id == "bluetooth" {
                con_app(|a| a.radios.actualizar());
            }
            if id == "wifi" || id == "red" {
                con_app(|a| {
                    a.sis.red.buscar();
                    a.sis.red.listar();
                    a.radios.actualizar();
                });
            }
            abrir_panel(hwnd, id)
        }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
    match msg {
        WM_TIMER if wp.0 == TIMER_RELOJ => {
            let primera = con_app(|a| a.bars.first().map(|b| b.hwnd) == Some(hwnd)).unwrap_or(false);
            if primera {
                let wifi_abierto = matches!(panel_id().as_deref(), Some("wifi") | Some("red"));
                con_app(|a| {
                    // Lo pesado se mide en otro hilo; aqui solo se toma la ultima medicion.
                    let ultima = a.muestra.lock().ok().and_then(|mut g| g.take());
                    if let Some((d, volumen, mic)) = ultima {
                        a.sis.d = d;
                        a.sis.volumen = volumen;
                        a.sis.mic = mic;
                    }
                    a.sis.red.actualizar();
                    // Leer la tarjeta grafica es lo mas caro: solo seguido si se esta mirando.
                    let panel = a.bars.iter().any(|b| b.panel.is_some() && !b.cerrando) || notch::hay_abierto();
                    sistema::INTERES.store(if panel { 2 } else if a.cfg.widgets.iter().any(|w| w.id == "gpu" && w.activo) { 1 } else { 0 }, std::sync::atomic::Ordering::Relaxed);
                    soltar_memoria(a, panel);
                    desplegables::sincronizar_editor(a);
                    if a.bars.iter().any(|b| b.panel.as_deref() == Some("reloj") && !b.cerrando) || notch::hay_abierto() {
                        a.google.mirar();
                    }
                    if wifi_abierto {
                        a.sis.red.listar();
                    }
                });
                redimensionar_panel();
                revisar_alarmas();
                pantalla_completa(HWND::default());
                if con_app(|a| std::mem::take(&mut a.abrir_calendario)).unwrap_or(false) {
                    let barra = con_app(|a| a.bars.iter().find(|b| b.panel.is_none() && b.zonas.iter().any(|(z, _)| z == "reloj")).map(|b| b.hwnd)).flatten();
                    if let Some(b) = barra {
                        cerrar_panel();
                        abrir_panel(b, "reloj");
                    }
                }
                if con_app(|a| {
                    let c = a.cfg.portapapeles.clone();
                    let mut cambio = a.portapapeles.revisar_pendiente(&c) | a.google.hay_cambio() | actualizacion::hay_cambio() | actualizacion::parpadea() | estante::hay_cambio();
                    // Actualizacion automatica: si hay version nueva y la opcion esta activa,
                    // descarga e instala sola; el reinicio va
                    // con aviso y cuenta regresiva (se puede posponer).
                    if actualizacion::puede_auto() {
                        let est = actualizacion::estado();
                        if est.disponible && !est.descargando && !est.auto_intentado && a.cfg.barra.actualizaciones_auto {
                            actualizacion::instalar_auto();
                            cambio = true;
                        }
                    }
                    if actualizacion::salida_pendiente() {
                        // El instalador espera a que Vantel cierre para poner el exe nuevo.
                        let fin_auto = !actualizacion::estado().auto || matches!(actualizacion::cuenta_regresiva(), Some(0));
                        if fin_auto {
                            if actualizacion::abrir_instalador() {
                                unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
                            }
                            cambio = true;
                        } else {
                            cambio = true;
                        }
                    }
                    if a.google.recien_conectado() {
                        a.abrir_calendario = true;
                    }
                    fondos::revisar(&a.cfg.fondos);
                    if a.cfg.widgets.iter().any(|w| (w.id == "apps" || w.id == "selector") && w.activo) {
                        cambio |= a.apps.actualizar();
                    }
                    if a.bars.iter().any(|b| b.panel.as_deref() == Some("procesos")) {
                        a.procesos.actualizar();
                        cambio = true;
                    }
                    cambio
                })
                .unwrap_or(false)
                {
                    redimensionar_panel();
                    pintar_todo();
                }
                if panel_id().as_deref() == Some(ID_FLECHA) && !con_app(|a| hay_flecha(a)).unwrap_or(true) {
                    cerrar_panel();
                }
                revisar_capsula();
                pintar_si_cambia();
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            if con_app(|a| a.cfg.portapapeles.activo).unwrap_or(true) {
                portapapeles::pedir(hwnd, WM_COPIADO);
            }
            LRESULT(0)
        }
        actualizacion::WM_ACTUALIZAR => LRESULT(actualizacion::atender(wp.0)),
        WM_COPYDATA => LRESULT(avances::recibir(&*(lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT)) as isize),
        enviar::WM_ENVIAR => {
            enviar::recibir(wp.0, lp.0);
            LRESULT(0)
        }
        WM_COPIADO => {
            let cambio = con_app(|a| {
                let c = a.cfg.portapapeles.clone();
                a.portapapeles.recibir(&c)
            })
            .unwrap_or(false);
            if cambio {
                if panel_id().as_deref() == Some("portapapeles") {
                    redimensionar_panel();
                }
                pintar_todo();
            }
            LRESULT(0)
        }
        WM_CLIC_FUERA => {
            let pt = POINT { x: wp.0 as u32 as i32, y: lp.0 as i32 };
            let bajo = GetAncestor(WindowFromPoint(pt), GA_ROOT);
            let nuestro = con_app(|a| a.bars.iter().any(|b| b.hwnd == bajo)).unwrap_or(true);
            if !nuestro && panel_id().as_deref() != Some("aviso") && !desplegables::FIJADO.load(std::sync::atomic::Ordering::Relaxed) {
                cerrar_panel();
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_TOAST => {
            // Se le acabo el tiempo o se borro: se recoge en este mismo cuadro, sin esperar al reloj.
            let vencido = con_app(|a| notificaciones::capsula(a.cfg.notificaciones.segundos).is_none()).unwrap_or(false);
            if vencido && toast_hwnd() == Some(hwnd) {
                cerrar_toast(hwnd);
            }
            pintar(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let sigue = con_app(|a| {
                let r = a.cfg.animacion.rapidez();
                a.anim.paso(r)
            })
            .unwrap_or(false);
            pintar(hwnd);
            // Un desplegable que termino de cerrarse se destruye recien despues de pintar su ultimo cuadro.
            let k = format!("abrir:{}", hwnd.0 as isize);
            if con_app(|a| a.bars.iter().any(|b| b.hwnd == hwnd && b.cerrando) && a.anim.termino(&k)).unwrap_or(false) {
                let _ = KillTimer(hwnd, TIMER_ANIM);
                destruir_panel(hwnd);
                return LRESULT(0);
            }
            if !sigue {
                let _ = KillTimer(hwnd, TIMER_ANIM);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            if con_app(|a| a.campo.is_some()).unwrap_or(false) {
                pintar(hwnd);
            } else {
                let _ = KillTimer(hwnd, TIMER_CURSOR);
            }
            LRESULT(0)
        }
        WM_KEYDOWN if es_panel(hwnd) && con_app(|a| a.campo.is_some()).unwrap_or(false) => {
            if tecla_campo(wp.0 as u16) {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_CHAR if es_panel(hwnd) && con_app(|a| a.campo.is_some()).unwrap_or(false) => {
            let u = wp.0 as u16;
            con_app(|a| {
                if let Some(c) = a.campo.as_mut() {
                    c.caracter(u);
                }
            });
            redimensionar_panel();
            pintar(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ALTO => {
            paso_alto(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_VISTA => {
            let _ = KillTimer(hwnd, TIMER_VISTA);
            let hover = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.hover.clone())).flatten();
            let Some(id) = hover.filter(|z| z.starts_with("app:") || z == ID_FLECHA) else { return LRESULT(0) };
            let abierto = panel_id();
            // No reemplaza un desplegable que el usuario abrio con clic (solo otra vista previa).
            let libre = abierto.is_none() || VISTA.load(std::sync::atomic::Ordering::Relaxed);
            if libre && abierto.as_deref() != Some(id.as_str()) {
                abrir_panel(hwnd, &id);
                if panel_id().as_deref() == Some(id.as_str()) {
                    VISTA.store(true, std::sync::atomic::Ordering::Relaxed);
                    SALIDAS_VISTA.store(0, std::sync::atomic::Ordering::Relaxed);
                    SetTimer(hwnd, TIMER_VISTA_SALIDA, 150, None);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_VISTA_SALIDA => {
            use std::sync::atomic::Ordering;
            let (Some(id), Some(panel)) = (panel_id(), panel_hwnd()) else {
                let _ = KillTimer(hwnd, TIMER_VISTA_SALIDA);
                return LRESULT(0);
            };
            if !VISTA.load(Ordering::Relaxed) {
                // Ya no es vista previa (se cerro o el usuario la dejo fija con clic).
                let _ = KillTimer(hwnd, TIMER_VISTA_SALIDA);
                return LRESULT(0);
            }
            let mut pt = POINT::default();
            let (mut rp, mut rb) = (RECT::default(), RECT::default());
            let _ = GetCursorPos(&mut pt);
            let _ = GetWindowRect(panel, &mut rp);
            let _ = GetWindowRect(hwnd, &mut rb);
            let icono = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.zonas.iter().find(|(z, _)| *z == id).map(|(_, r)| *r))).flatten();
            let en_panel = pt.x >= rp.left && pt.x < rp.right && pt.y >= rp.top && pt.y < rp.bottom;
            // El icono y el espacio entre el icono y la vista previa cuentan como "dentro".
            let en_icono = icono.is_some_and(|r| {
                let (x, y) = ((pt.x - rb.left) as f32, (pt.y - rb.top) as f32);
                x >= r.left && x <= r.right && y >= r.top && pt.y < rp.bottom
            });
            if en_panel || en_icono {
                SALIDAS_VISTA.store(0, Ordering::Relaxed);
            } else if SALIDAS_VISTA.fetch_add(1, Ordering::Relaxed) >= 1 {
                // Dos revisiones seguidas fuera (unos 300 ms): se cierra.
                let _ = KillTimer(hwnd, TIMER_VISTA_SALIDA);
                cerrar_panel();
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == 9 => {
            let _ = KillTimer(hwnd, 9);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_VIS => {
            let primera = con_app(|a| a.bars.first().map(|b| b.hwnd) == Some(hwnd)).unwrap_or(false);
            if !primera {
                return LRESULT(0);
            }
            // Ventana activa (sin contar las de Vantel). La pantalla completa solo se revisa aqui si cambio
            // la ventana activa; el resto lo cubre la revision de cada segundo (recorrer todas las ventanas
            // 25 veces por segundo gastaba CPU sin necesidad).
            let fg = GetForegroundWindow();
            let fg_cambio = con_app(|a| {
                let c = a.ultimo_fg != fg.0 as isize;
                a.ultimo_fg = fg.0 as isize;
                c
            })
            .unwrap_or(false);
            // Tambien si la ventana activa cambio de tamaño o de estilo: al entrar o salir de
            // pantalla completa (Esc en un video) la ventana activa es la misma, y antes todo
            // esperaba la revision de cada segundo.
            let firma_fg = {
                let mut r = RECT::default();
                let _ = GetWindowRect(fg, &mut r);
                (fg.0 as isize, r.left, r.top, r.right, r.bottom, GetWindowLongPtrW(fg, GWL_STYLE))
            };
            thread_local!(static FIRMA_FG: std::cell::Cell<(isize, i32, i32, i32, i32, isize)> = const { std::cell::Cell::new((0, 0, 0, 0, 0, 0)) });
            let fg_cambio = fg_cambio | FIRMA_FG.with(|f| f.replace(firma_fg) != firma_fg);
            if fg_cambio {
                pantalla_completa(fg);
                // El notch se esconde o vuelve en el mismo instante (antes esperaba su vuelta lenta).
                notch::ordenar_ya();
                // "Solo en el escritorio": al ir al escritorio (clic en el o Win+D) la barra sube sobre
                // las ventanas normales; al activar otra app esa app la tapa sola. Traida al frente con
                // el atajo, vuelve al fondo cuando se activa otra ventana.
                if con_app(|a| a.cfg.barra.solo_escritorio).unwrap_or(false) && !fg.is_invalid() {
                    let mut c = [0u16; 64];
                    let n = GetClassNameW(fg, &mut c);
                    let clase = String::from_utf16_lossy(&c[..n.max(0) as usize]);
                    let escritorio = matches!(clase.as_str(), "Progman" | "WorkerW");
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(fg, Some(&mut pid));
                    if escritorio {
                        ordenar_barras(true);
                    } else if pid != std::process::id() && AL_FRENTE.swap(false, std::sync::atomic::Ordering::Relaxed) {
                        ordenar_barras(false);
                    }
                }
            }
            let cambio_ventana = con_app(|a| {
                let nuestra = a.bars.iter().any(|b| b.hwnd == fg) || fg.0.is_null();
                if !nuestra && a.ultima_ventana != fg.0 as isize && a.cfg.widgets.iter().any(|w| (w.id == "ventana" || w.id == "apps") && w.activo) {
                    a.ultima_ventana = fg.0 as isize;
                    return true;
                }
                false
            })
            .unwrap_or(false);
            // Cambio de escritorio virtual: solo se revisa si el widget esta en uso.
            let usa_esc = con_app(|a| a.cfg.widgets.iter().any(|w| w.id == "escritorios" && w.activo)).unwrap_or(false);
            let cambio_ventana = cambio_ventana | (usa_esc && escritorios::hubo_cambio());
            let animar = con_app(|a| {
                let activo = a.cfg.widgets.iter().any(|w| w.id == "visualizador" && w.activo);
                if !activo {
                    return false;
                }
                let n = a.cfg.visualizador.barras.clamp(4, 48) as usize;
                let nivel = a.medidor.nivel();
                a.vis_t += 0.35;
                a.vis.resize(n, 0.0);
                for i in 0..n {
                    let f = 0.6 + i as f32 * 0.37;
                    let sens = a.cfg.visualizador.sensibilidad.clamp(0.3, 3.0);
                    let caida = a.cfg.visualizador.caida.clamp(0.05, 0.6);
                    let objetivo = (nivel * sens * 1.6).powf(0.85) * (0.45 + 0.55 * ((a.vis_t * f + i as f32 * 1.7).sin() * 0.5 + 0.5));
                    let v = &mut a.vis[i];
                    *v = if objetivo > *v { objetivo } else { *v * (1.0 - caida) + objetivo * caida };
                }
                // Sin sonido y con las barras ya abajo no hay nada que redibujar.
                let quieto = nivel < 0.002 && a.vis.iter().all(|v| *v < 0.004);
                if quieto && a.vis_quieto {
                    return false;
                }
                a.vis_quieto = quieto;
                true
            })
            .unwrap_or(false);
            if panel_id().as_deref() == Some("alarmas") && con_app(|a| a.reloj.activo()).unwrap_or(false) {
                if let Some(p) = panel_hwnd() {
                    pintar(p);
                }
            }
            // 25 veces por segundo solo mientras el visualizador se mueve.
            thread_local!(static RITMO: Cell<u32> = const { Cell::new(40) });
            let ritmo = if animar { 40 } else { 120 };
            if RITMO.with(|r| r.replace(ritmo)) != ritmo {
                SetTimer(hwnd, TIMER_VIS, ritmo, None);
            }
            if let Some((m, modo, ocupada)) = con_app(|a| {
                let b = a.bars.iter().find(|b| b.hwnd == hwnd && b.panel.is_none() && !b.oculta)?;
                // Un panel o un aviso abierto en este monitor la sostiene a la vista.
                let ocupada = a.bars.iter().any(|x| x.panel.is_some() && x.monitor.left == b.monitor.left && x.monitor.top == b.monitor.top);
                Some((b.monitor, a.cfg.barra.ocultar.clone(), ocupada))
            }).flatten() {
                barra_extras::revisar(hwnd, m, &modo, ocupada || menu_a_la_vista());
            }
            if animar || cambio_ventana {
                let hwnds: Vec<HWND> = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none() && !b.oculta).map(|b| b.hwnd).collect()).unwrap_or_default();
                for h in hwnds {
                    pintar(h);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CONFIG => {
            if con_app(|a| a.bars.first().map(|b| b.hwnd) == Some(hwnd)).unwrap_or(false) {
                revisar_config();
                notch::tic();
                thread_local!(static VUELTA: Cell<u32> = const { Cell::new(100) });
                if VUELTA.with(|v| (v.replace((v.get() + 1) % 130)) == 0) {
                    con_app(|a| {
                        notch_vivo::revisar_eventos(a);
                        notificaciones::poner_calladas(&a.cfg.notificaciones.calladas);
                    });
                }
                // Unos segundos despues de cambiar el area de trabajo, Windows puede volver a mostrar
                // los iconos del escritorio: se revisa cada ~450 ms.
                let p = PASADAS_ICONOS.load(std::sync::atomic::Ordering::Relaxed);
                if p > 0 {
                    PASADAS_ICONOS.store(p - 1, std::sync::atomic::Ordering::Relaxed);
                    if p % 3 == 0 {
                        fondo_vivo::respetar_iconos_ocultos();
                    }
                    if p == 28 || p == 15 {
                        reajustar_maximizadas();
                    }
                }
                // Cada ~5 s (150 ms x 34): la reserva de espacio se verifica y repara sola.
                if TICKS_RESERVA.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 34 == 33 {
                    verificar_reservas();
                }
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if con_app(|a| a.bars.iter().any(|b| b.hwnd == hwnd && b.cerrando)).unwrap_or(false) {
                LRESULT(HTTRANSPARENT as isize)
            } else {
                LRESULT(HTCLIENT as isize)
            }
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
            let lpc = LPARAM(((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
            match en_borde(hwnd, lpc) {
                Some(esquina) => {
                    let izq = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).map(|b| b.dpi)).flatten().is_some_and(|d| (pt.x as f32) < 40.0 * d);
                    let c = if !esquina { IDC_SIZENS } else if izq { IDC_SIZENESW } else { IDC_SIZENWSE };
                    if let Ok(c) = LoadCursorW(None, c) {
                        SetCursor(c);
                    }
                    LRESULT(1)
                }
                None => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
        WM_MOUSEMOVE => {
            if mover_tiron() {
                return LRESULT(0);
            }
            // Fila del estante tomada: al alejarse unos pixeles empieza el arrastre hacia otra ventana.
            if estante::mover(hwnd, (lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32) {
                refrescar_estante();
                return LRESULT(0);
            }
            let z = zona_en(hwnd, lp);
            if let Some(id) = ARRASTRE.with(|a| a.borrow().clone()) {
                // Arrastrando: se sigue el mouse aunque salga del desplegable.
                clic(hwnd, &id);
                return LRESULT(0);
            }
            let cambio = con_app(|a| {
                let b = a.bars.iter_mut().find(|b| b.hwnd == hwnd)?;
                if b.hover != z {
                    let antes = std::mem::replace(&mut b.hover, z.clone());
                    if let Some(k) = antes {
                        a.anim.ir(&k, 0.0);
                    }
                    if let Some(k) = &z {
                        a.anim.ir(k, 1.0);
                    }
                    Some(true)
                } else {
                    Some(false)
                }
            })
            .flatten()
            .unwrap_or(false);
            if cambio {
                animar(hwnd);
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            if cambio {
                pintar(hwnd);
                // Pasar el mouse sobre una app abre la vista previa de sus ventanas tras una espera corta.
                // La flecha (iconos ocultos) tambien se abre sola al pasar, como en Thaw.
                if !es_panel(hwnd) && z.as_deref().is_some_and(|z| z.starts_with("app:") || z == ID_FLECHA) {
                    SetTimer(hwnd, TIMER_VISTA, 400, None);
                }
            }
            LRESULT(0)
        }
        WM_SALIDA_MOUSE => {
            con_app(|a| {
                let mut quitar = Vec::new();
                for b in a.bars.iter_mut().filter(|b| b.hwnd == hwnd) {
                    if let Some(k) = b.hover.take() {
                        quitar.push(k);
                    }
                }
                for k in quitar {
                    a.anim.ir(&k, 0.0);
                }
            });
            animar(hwnd);
            pintar(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            // Un clic nuevo: si quedo marcado un arrastre sin su soltar, ya no aplica.
            let _ = estante::tras_arrastre();
            if let Some(esquina) = en_borde(hwnd, lp) {
                empezar_tiron(hwnd, esquina);
                return LRESULT(0);
            }
            if let Some(i) = zona_en(hwnd, lp).and_then(|z| z.strip_prefix("es:abrir:").and_then(|x| x.parse::<usize>().ok())) {
                estante::tomar(i, (lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                SetCapture(hwnd);
            }
            if let Some(id) = zona_en(hwnd, lp).filter(|z| z.starts_with("slider:")) {
                ARRASTRE.with(|a| *a.borrow_mut() = Some(id.clone()));
                SetCapture(hwnd);
                clic(hwnd, &id);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if soltar_tiron() {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            if en_borde(hwnd, lp).is_some() {
                return LRESULT(0);
            }
            if estante::soltar_toma() {
                let _ = ReleaseCapture();
            }
            // Recien se arrastro una fila del estante hacia fuera: este soltar no es un clic
            // (si no, podia caer sobre "Vaciar" o la papelera de otra fila).
            if estante::tras_arrastre() {
                return LRESULT(0);
            }
            if ARRASTRE.with(|a| a.borrow_mut().take()).is_some() {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            let zona = zona_en(hwnd, lp).filter(|z| !z.starts_with("slider:"));
            // Clic en la barra (en un espacio vacio o en un widget sin panel): lo que estaba abierto
            // se recoge. Los widgets con panel ya lo hacen solos (abren el suyo o cierran el mismo).
            if !es_panel(hwnd) && panel_id().is_some() {
                let abre_panel = zona.as_deref().is_some_and(|z| desplegables::tiene(z) || z.starts_with("app:") || z == ID_FLECHA);
                if !abre_panel {
                    cerrar_panel();
                }
            }
            if let Some(id) = zona {
                clic(hwnd, &id);
            }
            LRESULT(0)
        }
        // Clic con la rueda: en un desplegable lo fija o lo suelta; en la barra abre ese widget ya fijado.
        WM_MBUTTONUP => {
            if es_panel(hwnd) {
                let f = !desplegables::FIJADO.load(std::sync::atomic::Ordering::Relaxed);
                desplegables::FIJADO.store(f, std::sync::atomic::Ordering::Relaxed);
                pintar(hwnd);
            } else if let Some(id) = zona_en(hwnd, lp).filter(|z| desplegables::tiene(z)) {
                if panel_id().as_deref() != Some(id.as_str()) {
                    abrir_panel(hwnd, &id);
                }
                desplegables::FIJADO.store(panel_id().is_some(), std::sync::atomic::Ordering::Relaxed);
                if let Some(p) = panel_hwnd() {
                    pintar(p);
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let _ = soltar_tiron();
            ARRASTRE.with(|a| *a.borrow_mut() = None);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let lpc = LPARAM(((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            // Rueda sobre las notificaciones: pasa a las anteriores.
            if wp.0 & 0x0008 == 0 && zona_en(hwnd, lpc).is_some_and(|z| z.starts_with("noti:")) {
                notificaciones::desplazar(if delta > 0.0 { -1 } else { 1 });
                pintar(hwnd);
                return LRESULT(0);
            }
            // Ctrl + rueda: agranda o achica el desplegable.
            let ctrl = wp.0 & 0x0008 != 0;
            if let Some(id) = con_app(|a| a.bars.iter().find(|b| b.hwnd == hwnd).and_then(|b| b.panel.clone())).flatten().filter(|id| ctrl && ajustable(id)) {
                let k = con_app(|a| a.cfg.tamanos.get(config::clave_panel(&id)).copied().unwrap_or(1.0)).unwrap_or(1.0);
                fijar_tamano(hwnd, k + 0.05 * delta);
                con_app(guardar_cfg);
                return LRESULT(0);
            }
            let objetivo = zona_en(hwnd, lpc).map(|z| z.trim_start_matches("slider:").to_string());
            if let Some(z) = objetivo.as_deref().and_then(|z| z.strip_prefix("paso:")) {
                let z = z.to_string();
                con_app(|a| desplegables::rueda(a, &z, if delta > 0.0 { 1 } else { -1 }));
                redimensionar_panel();
                pintar_todo();
                return LRESULT(0);
            }
            // Rueda sobre los escritorios: pasa al siguiente o al anterior.
            if objetivo.as_deref().is_some_and(|z| z.starts_with("esc:")) {
                escritorios::mover(if delta > 0.0 { -1 } else { 1 });
                return LRESULT(0);
            }
            if let Some(z) = objetivo.filter(|z| z == "sonido" || z == "microfono") {
                let mic = z == "microfono";
                let actual = con_app(|a| if mic { a.sis.mic } else { a.sis.volumen }).flatten().map(|v| v.0).unwrap_or(0.0);
                audio::fijar(mic, (actual + delta * 2.0).clamp(0.0, 100.0));
                con_app(|a| {
                    a.sis.volumen = audio::leer(false);
                    a.sis.mic = audio::leer(true);
                });
                pintar_todo();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let _ = wp;
            LRESULT(0)
        }
        WM_CLOSE if es_panel(hwnd) => {
            cerrar_panel();
            LRESULT(0)
        }
        WM_SIZE => {
            pintar(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xFFFF) as f32 / 96.0;
            // Al cambiar la escala tambien puede cambiar la resolucion: se vuelve a leer el monitor.
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let monitor = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool().then_some(mi.rcMonitor);
            con_app(|a| {
                let clave = format!("{}:", hwnd.0 as isize);
                a.anchos.retain(|k, _| !k.starts_with(&clave));
                for b in a.bars.iter_mut().filter(|b| b.hwnd == hwnd) {
                    b.dpi = dpi;
                    if let (Some(m), None) = (monitor, &b.panel) {
                        b.monitor = m;
                    }
                }
            });
            aplicar_geometria(hwnd);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            // Cada barra recibe este mensaje: solo se encola una recreacion, que hace el ciclo principal.
            if !es_panel(hwnd) && !RECREAR_PENDIENTE.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let _ = PostMessageW(None, WM_RECREAR_BARRAS, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if let Some(clave) = zona_en(hwnd, lp).and_then(|z| z.strip_prefix("bandeja:").map(|c| c.to_string())) {
                cerrar_panel();
                bandeja::clic(&clave, true);
                return LRESULT(0);
            }
            if !es_panel(hwnd) {
                menu_contextual(hwnd);
            }
            LRESULT(0)
        }
        WM_CONTEXTMENU | WM_NCRBUTTONUP => LRESULT(0),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_APPBAR => {
            if wp.0 as u32 == ABN_POSCHANGED {
                // Solo se reubica si de verdad cambio el lugar disponible; si no, cada barra
                // de Vantel avisaria a las otras al reservar y se reposicionarian sin fin.
                if reserva_cambio(hwnd) {
                    aplicar_geometria(hwnd);
                }
            } else if wp.0 as u32 == ABN_FULLSCREENAPP {
                let entra = lp.0 != 0;
                let _ = SetWindowPos(hwnd, if entra { HWND_BOTTOM } else { z_barra() }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            estante::quitar_registro(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Menus nativos en modo oscuro (Windows 10 1903 o superior).
/// Abre el administrador de tareas de Vantel (o el de Windows si no se puede).
/// Abre la carpeta de un archivo en el Explorador de Vantel, con el archivo marcado (o la
/// carpeta, si es una). Si no se puede, cae al Explorador de Windows.
pub(crate) fn abrir_ubicacion(ruta: &str) {
    let ok = explorador::disponible() && modulos::activa("--explorador") && asociaciones::lanzar("--explorador", &[std::ffi::OsStr::new(ruta)]);
    if !ok {
        abrir("explorer.exe", &format!("/select,\"{ruta}\""));
    }
}

/// Hace lo mismo que un clic en ese widget de la barra (lo usa el notch para lo que vive en ella).
pub(crate) fn clic_widget(id: &str) {
    if let Some(h) = con_app(|a| a.bars.iter().find(|b| b.panel.is_none()).map(|b| b.hwnd)).flatten() {
        clic(h, id);
    }
}

/// Abre el menu del clic derecho de la barra (desde el notch, donde este el mouse).
pub(crate) fn abrir_menu_barra(monitor: RECT) {
    let barra = con_app(|a| {
        let mut v = a.bars.iter().filter(|b| b.panel.is_none());
        v.clone().find(|b| b.monitor.left == monitor.left && b.monitor.top == monitor.top).or_else(|| v.next()).map(|b| b.hwnd)
    })
    .flatten();
    if let Some(h) = barra {
        MENU_EN_CURSOR.store(true, std::sync::atomic::Ordering::Relaxed);
        abrir_panel(h, ID_MENU);
        MENU_EN_CURSOR.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Abre el calendario (con lo que se este editando) bajo la barra.
pub(crate) fn abrir_calendario() {
    let barra = con_app(|a| a.bars.iter().filter(|b| b.panel.is_none()).find(|b| b.zonas.iter().any(|(z, _)| z == "reloj")).or(a.bars.iter().find(|b| b.panel.is_none())).map(|b| b.hwnd)).flatten();
    if let Some(b) = barra {
        cerrar_panel();
        abrir_panel(b, "reloj");
        enfocar_campo();
    }
}

/// El menu se pidio desde el notch: sale bajo el mouse y no bajo la barra (que puede no verse).
static MENU_EN_CURSOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn abrir_desinstalador() {
    limpiador::abrir("programas");
}

pub(crate) fn abrir_tareas() {
    let ok = modulos::activa("--tareas") && asociaciones::lanzar("--tareas", &[]);
    if !ok {
        abrir("taskmgr.exe", "");
    }
}

fn menus_oscuros() {
    menus_segun_tema(true);
}

/// Menus nativos (TrackPopupMenu) oscuros o claros segun el tema: 2 = forzar oscuro, 3 = forzar claro.
pub(crate) fn menus_segun_tema(oscuro: bool) {
    unsafe {
        let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(f) = GetProcAddress(ux, windows::core::PCSTR(135 as *const u8)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(if oscuro { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(ux, windows::core::PCSTR(136 as *const u8)) {
            let flush: extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

pub(crate) fn abrir(archivo: &str, args: &str) {
    unsafe {
        let a = windows::core::HSTRING::from(archivo);
        let p = windows::core::HSTRING::from(args);
        ShellExecuteW(None, w!("open"), &a, &p, None, SW_SHOWNORMAL);
    }
}

/// Menu del clic derecho en la barra: un desplegable propio, con el mismo vidrio y tema que los demas.
fn menu_contextual(hwnd: HWND) {
    abrir_panel(hwnd, ID_MENU);
}

/// Una App sin ventanas, para dibujar vistas en las pruebas.
#[cfg(test)]
pub(crate) fn app_de_prueba(cfg: Config) {
    let app = App { muestra: sistema::medir_en_segundo_plano(), cfg_mtime: config::modificado(), gpu: Gpu::new().unwrap(), sis: Sistema::liviano(), bars: Vec::new(), cal_offset: 0, clima: clima::Clima::new(lugar(&cfg)), radios: radios::Radios::default(), anchos: Default::default(), media: media::Multimedia::new(), bt: bt::Bluetooth::new(), brillo: brillo::Brillo::default(), medidor: audio::Medidor::new(), vis: Vec::new(), vis_t: 0.0, ultima_ventana: 0, reloj: alarmas::Reloj { ajuste_tmr: 10, ..Default::default() }, inicio_confirmar: None, inicio_apagado: false, apagado_en: None, portapapeles: portapapeles::Historial::cargar(), notas: notas::Notas::cargar(), tareas: notas::Tareas::cargar(), apps: Default::default(), google: google::Google::iniciar(), cal_dia: None, ev_editor: None, ev_confirmar: None, abrir_calendario: false, anim: Default::default(), ultimo_fg: 0, vis_quieto: false, firma_barra: 0, procesos: Default::default(), campo: None, ajuste_apagado: 45, alto_objetivo: 0, cfg };
    APP.with(|a| *a.borrow_mut() = Some(app));
}

#[cfg(test)]
mod foto {
    use super::*;

    /// La barra con sus widgets, sin mostrarla. VANTEL_FOTOS=<carpeta> cargo test foto_de_la_barra -- --ignored
    #[test]
    #[ignore]
    fn foto_de_la_barra() {
        let Some(sale) = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from) else { return };
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        let mut cfg = config::cargar();
        cfg.notch.activo = false;
        if let Ok(t) = std::env::var("VANTEL_TEMA") {
            cfg.barra.estilo = t;
        }
        app_de_prueba(cfg);
        let h = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), w!(""), WS_POPUP, -30000, -30000, 2400, 66, None, None, None, None) }.unwrap();
        con_app(|a| {
            a.apps.forzar();
            a.bars.push(Bar { hwnd: h, monitor: RECT { left: 0, top: 0, right: 2400, bottom: 1350 }, dpi: 1.5, surface: None, appbar: false, panel: None, zonas: Vec::new(), hover: None, imagenes: Default::default(), oculta: false, cerrando: false });
        });
        std::thread::sleep(std::time::Duration::from_millis(1500));
        pintar(h);
        pintar(h);
        let (w, h, px) = render::FOTO.with(|f| f.borrow_mut().take()).unwrap();
        crate::imagenes::guardar_png(&sale.join("barra.png"), w, h, &px).unwrap();
    }
}

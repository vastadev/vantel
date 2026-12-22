//! Ventana de configuracion de Vantel. Corre como proceso aparte (vantel.exe --configurar)
//! y guarda cada cambio al instante; la barra lo aplica en vivo.

use crate::config::{self, Config};
use crate::iconos;

/// Repositorio publico y enlaces de donacion de Vasta (codigo visible).
pub const URL_REPO: &str = "https://github.com/vastadev/vantel";
pub const URL_DONAR: &str = "https://vantel.capataz.cl/#apoyar";
pub const URL_KOFI: &str = "https://ko-fi.com/vastadev";
pub const URL_MP: &str = "https://link.mercadopago.cl/vastadev";
/// Invitacion permanente al Discord de la comunidad (sin vencimiento ni limite de usos).
pub const URL_DISCORD: &str = "https://discord.gg/8QFywycv9D";

/// Boton con el color de Discord (blurple) y texto blanco, para que se reconozca de un vistazo.
fn boton_discord(ui: &mut egui::Ui, texto: &str) {
    let b = egui::Button::new(RichText::new(texto).strong().color(egui::Color32::WHITE))
        .fill(egui::Color32::from_rgb(0x58, 0x65, 0xF2))
        .corner_radius(8.0)
        .min_size(egui::vec2(0.0, 30.0));
    if ui.add(b).on_hover_text(URL_DISCORD).clicked() {
        crate::abrir(URL_DISCORD, "");
    }
}
use eframe::egui;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, RichText, Stroke};

pub(crate) fn c32(c: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F) -> Color32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(f(c.r), f(c.g), f(c.b), f(c.a))
}
pub(crate) fn mezcla(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}
pub(crate) fn opaco(c: Color32) -> Color32 {
    Color32::from_rgb(c.r(), c.g(), c.b())
}
/// Acento del tema.
pub(crate) fn verde() -> Color32 {
    c32(crate::tema::acento())
}
/// Fondo de la ventana.
pub(crate) fn fondo() -> Color32 {
    let t = crate::tema::t();
    if t.refinado {
        return c32(crate::tema::lleno(t.panel_abajo));
    }
    opaco(c32(t.panel_abajo))
}
/// Fondo de las tarjetas.
pub(crate) fn tarjeta() -> Color32 {
    let t = crate::tema::t();
    if let Some(c) = t.tarjeta {
        return c32(c);
    }
    if t.clasico { Color32::from_rgb(192, 192, 192) } else { mezcla(opaco(c32(t.panel_arriba)), opaco(c32(t.texto)), 0.05) }
}
pub(crate) fn borde() -> Color32 {
    mezcla(fondo(), opaco(c32(crate::tema::t().texto)), 0.14)
}
pub(crate) fn tenue() -> Color32 {
    mezcla(fondo(), opaco(c32(crate::tema::t().texto)), crate::tema::t().tenue)
}
pub(crate) fn texto() -> Color32 {
    opaco(c32(crate::tema::t().texto))
}

/// Pestanas de arriba, por lo que la persona quiere hacer: (icono, nombre, primera seccion que abre).
const PESTANAS: [(&str, &str, Seccion); 5] = [
    ("casa", "Inicio", Seccion::Bienvenida),
    ("imagen", "Apariencia", Seccion::Estilo),
    ("monitor", "Barra y notch", Seccion::Widgets),
    ("ventana", "Dock", Seccion::Tareas),
    ("carpeta", "Apps", Seccion::Explorador),
];

/// Paginas sin pestana: siempre a mano abajo del menu.
const APARTE: [(Seccion, &str); 4] = [(Seccion::Actualizar, "Actualizar Vantel"), (Seccion::Datos, "Tus datos"), (Seccion::Apoyar, "Apoyar Vantel"), (Seccion::Acerca, "Acerca de")];

thread_local! {
    /// Opcion elegida en el buscador (texto visible) y cuando se mostro: se lleva a la vista y brilla.
    static OBJETIVO: std::cell::RefCell<Option<(String, Option<std::time::Instant>)>> = const { std::cell::RefCell::new(None) };
}

fn es_objetivo(t: &str) -> bool {
    OBJETIVO.with(|o| o.borrow().as_ref().is_some_and(|x| x.0 == t))
}

/// Si esta es la opcion buscada, la deja a la vista y la marca un momento.
fn senalar(ui: &egui::Ui, t: &str, resp: &egui::Response) {
    if !es_objetivo(t) {
        return;
    }
    const DURA: f32 = 2.6;
    let pasado = OBJETIVO.with(|o| o.borrow_mut().as_mut().map(|x| x.1.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f32())).unwrap_or(DURA);
    if pasado >= DURA {
        OBJETIVO.with(|o| *o.borrow_mut() = None);
        return;
    }
    // Los primeros cuadros: la pagina recien se esta midiendo.
    if pasado < 0.25 {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    let fuerza = ((DURA - pasado) / 0.8).min(1.0);
    ui.painter().rect_stroke(resp.rect.expand(1.0), CornerRadius::same(12), Stroke::new(2.0, verde().gamma_multiply(fuerza)), egui::StrokeKind::Outside);
    ui.ctx().request_repaint();
}

/// Los subtitulos van en mayusculas; en los resultados se leen mejor como una frase.
fn sin_mayusculas(t: &str) -> String {
    if t.len() < 5 || t.chars().any(|c| c.is_lowercase()) {
        return t.to_string();
    }
    let t = t.to_lowercase();
    let mut c = t.chars();
    c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Donde esta cada pagina, para mostrarlo en los resultados: «Barra superior › Widgets».
fn camino(s: Seccion) -> String {
    let tr = crate::i18n::tr;
    let pagina = crate::ajustes_indice::nombre(s);
    let Some(p) = PESTANAS.get(pestana_de(s)) else { return tr(pagina).to_string() };
    let pestana = tr(p.1);
    if pestana == tr(pagina) { pestana.to_string() } else { format!("{pestana} › {}", tr(pagina)) }
}

/// Opciones que calzan con lo escrito: todas las palabras, en cualquier orden y sin importar
/// tildes. Primero las que las tienen en el nombre.
fn buscar_opciones(q: &str) -> Vec<&'static (Seccion, &'static str, &'static str)> {
    use crate::indice::plegar;
    let tr = crate::i18n::tr;
    let q = plegar(q.trim());
    let palabras: Vec<&str> = q.split_whitespace().collect();
    if palabras.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<(u8, usize, &(Seccion, &str, &str))> = Vec::new();
    for (i, o) in crate::ajustes_indice::OPCIONES.iter().enumerate() {
        let nombre = plegar(tr(o.1));
        let todo = format!("{nombre} {} {} {} {}", plegar(tr(o.2)), plegar(&camino(o.0)), plegar(tr(crate::ajustes_indice::sinonimos(o.1))), plegar(&format!("{} {}", o.1, crate::ajustes_indice::sinonimos(o.1))));
        if !palabras.iter().all(|p| todo.contains(p)) {
            continue;
        }
        let orden = if nombre.starts_with(&q) { 0 } else if palabras.iter().all(|p| nombre.contains(p)) { 1 } else if palabras.iter().any(|p| nombre.contains(p)) { 2 } else { 3 };
        v.push((orden, i, o));
    }
    v.sort_by_key(|x| (x.0, x.1));
    v.into_iter().map(|x| x.2).collect()
}

/// A que pestana pertenece cada seccion (indice en PESTANAS; las de APARTE quedan fuera).
fn pestana_de(s: Seccion) -> usize {
    match s {
        Seccion::Bienvenida | Seccion::General | Seccion::Atajos => 0,
        Seccion::Estilo | Seccion::Apariencia | Seccion::Iconos | Seccion::Tamano | Seccion::Fondos => 1,
        Seccion::Widgets | Seccion::Notch | Seccion::Comportamiento | Seccion::Notificaciones | Seccion::Clima | Seccion::Multimedia | Seccion::Inicio | Seccion::Alarmas | Seccion::Portapapeles | Seccion::CuentaRegresiva | Seccion::Energia => 2,
        Seccion::Tareas => 3,
        Seccion::Explorador | Seccion::Notas | Seccion::Pdf | Seccion::Paquetes | Seccion::Predeterminadas => 4,
        Seccion::Actualizar | Seccion::Apoyar | Seccion::Datos | Seccion::Acerca => PESTANAS.len(),
    }
}

#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Seccion {
    Bienvenida,
    General,
    Predeterminadas,
    Iconos,
    Estilo,
    Apariencia,
    Atajos,
    Widgets,
    Notch,
    Tamano,
    Comportamiento,
    Tareas,
    Energia,
    Clima,
    CuentaRegresiva,
    Multimedia,
    Inicio,
    Alarmas,
    Portapapeles,
    Paquetes,
    Explorador,
    Notas,
    Pdf,
    Notificaciones,
    Fondos,
    Actualizar,
    Datos,
    Apoyar,
    Acerca,
}

struct Ajustes {
    cfg: Config,
    seccion: Seccion,
    fuentes: Vec<String>,
    filtro: String,
    planes: Vec<String>,
    busqueda: String,
    resultados: Vec<(String, f64, f64)>,
    buscado: bool,
    /// Resultado de la ultima exportacion o importacion (ok, texto).
    d_msg: Option<(bool, String)>,
    /// Exportar tambien notas, tareas y portapapeles.
    d_con_datos: bool,
    /// Zona a la que se esta agregando un widget (abre la galeria).
    agregando: Option<String>,
    buscar_widget: String,
    /// Lo escrito en el buscador de ajustes.
    buscar_ajuste: String,
    /// Pide confirmar antes de restablecer todo.
    confirmar_reset: bool,
    /// Apps abiertas que se pueden anclar al dock: (nombre, clave, que abrir).
    abiertas: Vec<(String, String, String)>,
    acceso_nombre: String,
    acceso_ruta: String,
    /// App cuyo icono se pidio cambiar desde el dock (se marca en la lista).
    app_foco: Option<String>,
    /// Hay cambios sin guardar (se esta arrastrando).
    pendiente: bool,
    ultimo_guardado: std::time::Instant,
    /// Lo ultimo que dijo la barra sobre las actualizaciones, y cuando.
    actualizar: Option<(crate::actualizacion::Situacion, std::time::Instant)>,
}

pub fn ejecutar() {
    // "--dock <app>": se abre en la pagina del dock para cambiarle el icono a esa app.
    let args: Vec<String> = std::env::args().collect();
    let foco: Option<String> = args.iter().position(|a| a == "--dock").and_then(|i| args.get(i + 1)).map(|s| s.trim_matches('"').to_string());
    // "--seccion <cuenta|fondos>": abre directo en esa pagina (para capturas y soporte).
    let seccion_arg: Option<String> = args.iter().position(|a| a == "--seccion").and_then(|i| args.get(i + 1)).map(|s| s.trim_matches('"').to_lowercase());
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::i18n::tr("Vantel Ajustes"))
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-ajustes-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([1000.0, 740.0])
            .with_min_inner_size([880.0, 620.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            estilo(&cc.egui_ctx);
            // En algunos equipos la ventana queda en blanco hasta el primer clic (el primer
            // frame no se presenta sin un evento). Forzamos repintados los primeros segundos
            // para que la configuracion se vea apenas abre.
            {
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        ctx.request_repaint();
                    }
                });
            }
            Ok(Box::new(Ajustes::nuevo(foco.clone(), seccion_arg.as_deref())))
        }),
    );
}

impl Ajustes {
    fn nuevo(foco: Option<String>, seccion: Option<&str>) -> Ajustes {
        Ajustes {
                cfg: config::cargar(),
                seccion: if foco.is_some() { Seccion::Tareas } else {
                    match seccion {
                        Some("cuenta") | Some("datos") => Seccion::Datos,
                        Some("actualizar") => Seccion::Actualizar,
                        Some("apoyar") => Seccion::Apoyar,
                        Some("fondos") => Seccion::Fondos,
                        // Modo captura: abrir otras secciones.
                        Some("estilo") | Some("tema") => Seccion::Estilo,
                        Some("iconos") => Seccion::Iconos,
                        Some("tareas") | Some("dock") => Seccion::Tareas,
                        Some("widgets") => Seccion::Widgets,
                        Some("portapapeles") => Seccion::Portapapeles,
                        Some("notificaciones") => Seccion::Notificaciones,
                        Some("alarmas") => Seccion::Alarmas,
                        Some("tamano") => Seccion::Tamano,
                        Some("notas") => Seccion::Notas,
                        Some("paquetes") | Some("actualizador") => Seccion::Paquetes,
                        Some("notch") => Seccion::Notch,
                        Some("atajos") => Seccion::Atajos,
                        Some("general") | Some("idioma") => Seccion::General,
                        Some("explorador") => Seccion::Explorador,
                        Some("predeterminadas") => Seccion::Predeterminadas,
                        _ => Seccion::Bienvenida,
                    }
                },
                fuentes: {
                    // Inter viene incluida en Vantel (no hace falta tenerla instalada).
                    let mut f = fuentes_del_sistema();
                    if !f.iter().any(|x| x == "Inter") {
                        f.insert(0, "Inter".to_string());
                    }
                    f
                },
                filtro: String::new(),
                planes: crate::sistema::planes().into_iter().map(|p| p.nombre).collect(),
                busqueda: String::new(),
                resultados: Vec::new(),
                buscado: false,
                d_msg: None,
                d_con_datos: true,
                agregando: None,
                buscar_widget: String::new(),
                buscar_ajuste: String::new(),
                confirmar_reset: false,
                abiertas: Vec::new(),
                acceso_nombre: String::new(),
                acceso_ruta: String::new(),
                pendiente: false,
                ultimo_guardado: std::time::Instant::now(),
                app_foco: foco.clone(),
                actualizar: None,
            }
    }
}

/// Ajusta el alto de la ventana a su contenido (hasta el 90 % de la pantalla). `natural` es el
/// alto que ocuparia todo sin barras de desplazamiento; `ultimo` recuerda el ultimo pedido para
/// no repetirlo en cada cuadro (y dejar que la persona la agrande a mano).
pub(crate) fn ajustar_alto(ctx: &egui::Context, natural: f32, ultimo: &mut f32) {
    // El cambio de tamaño llega un cuadro despues: se centra en cada uno de los primeros.
    crate::kit::centrar();
    let alto = natural.ceil();
    if (alto - *ultimo).abs() < 4.0 {
        return;
    }
    *ultimo = alto;
    let (ancho, max) = ctx.input(|i| {
        let v = i.viewport();
        (v.inner_rect.map(|r| r.width()).unwrap_or(560.0), v.monitor_size.map(|m| m.y * 0.9).unwrap_or(900.0))
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(ancho, alto.clamp(240.0, max))));
}

/// Icono de Windows de un archivo, carpeta o unidad como textura de egui (o nada si no hay).
pub(crate) fn textura_icono(ctx: &egui::Context, ruta: &std::path::Path, tam: i32) -> Option<egui::TextureHandle> {
    let r = ruta.to_string_lossy().to_string();
    let (w, h, px) = std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        crate::explorador::iconos::icono_app(&r, tam)
    })
    .join()
    .ok()??;
    // BGRA premultiplicado -> RGBA premultiplicado.
    let mut rgba = px;
    for c in rgba.chunks_exact_mut(4) {
        c.swap(0, 2);
    }
    let img = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba);
    Some(ctx.load_texture("icono", img, egui::TextureOptions::LINEAR))
}

pub(crate) fn estilo(ctx: &egui::Context) {
    // Cada ventana es su propio proceso: sin esto se quedaba con el tema de fabrica.
    estilo_con(ctx, &config::cargar().barra.estilo);
}

/// Una fuente de Windows proyectada en memoria en lugar de copiada: las paginas las comparte el
/// sistema con los demas procesos que la usan y no cuentan como memoria privada de la ventana.
/// La vista queda abierta mientras viva el proceso (las fuentes se usan hasta el final).
fn fuente_de_windows(ruta: &str) -> Option<FontData> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, GetFileSizeEx, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING};
    use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};
    unsafe {
        let f = CreateFileW(&HSTRING::from(ruta), GENERIC_READ.0, FILE_SHARE_READ, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, HANDLE::default()).ok()?;
        let mut tam = 0i64;
        let m = GetFileSizeEx(f, &mut tam).ok().and_then(|_| CreateFileMappingW(f, None, PAGE_READONLY, 0, 0, None).ok());
        let _ = CloseHandle(f);
        let m = m.filter(|_| tam > 0)?;
        let v = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(m);
        if v.Value.is_null() {
            // Si no se puede proyectar, se lee como antes.
            return std::fs::read(ruta).ok().map(FontData::from_owned);
        }
        Some(FontData::from_static(std::slice::from_raw_parts(v.Value as *const u8, tam as usize)))
    }
}

pub(crate) fn estilo_con(ctx: &egui::Context, tema: &str) {
    crate::tema::fijar(tema);
    let mut fonts = FontDefinitions::default();
    for (nombre, ruta) in [("segoe", "C:\\Windows\\Fonts\\SegUIVar.ttf"), ("segoe", "C:\\Windows\\Fonts\\segoeui.ttf")] {
        if let Some(datos) = fuente_de_windows(ruta) {
            fonts.font_data.insert(nombre.into(), std::sync::Arc::new(datos));
            fonts.families.entry(FontFamily::Proportional).or_default().insert(0, nombre.into());
            break;
        }
    }
    // Los temas con Inter la llevan tambien en las ventanas, con la de Windows como respaldo.
    if crate::tema::t().fuente == crate::tema::INTER {
        fonts.font_data.insert("inter".into(), std::sync::Arc::new(FontData::from_static(crate::render::INTER).tweak(egui::FontTweak { scale: crate::tema::INTER_ESCALA, ..Default::default() })));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    }
    // La letra de arriba no trae flechas, vistos ni cruces (⇧ ✓ ✔ ✕ ⚠): salian como un rectangulo.
    // Va justo despues de ella, para que todos los simbolos tengan el mismo dibujo.
    if let Some(datos) = fuente_de_windows("C:\\Windows\\Fonts\\seguisym.ttf") {
        fonts.font_data.insert("respaldo".into(), std::sync::Arc::new(datos));
        for familia in [FontFamily::Proportional, FontFamily::Monospace] {
            let f = fonts.families.entry(familia).or_default();
            f.insert(f.len().min(1), "respaldo".into());
        }
    }
    // 1.0.0: chino y japones necesitan una fuente del sistema como respaldo (la incluida no los trae).
    if matches!(crate::i18n::codigo(), "zh" | "ja") {
        let orden: [(&str, &str); 3] = if crate::i18n::codigo() == "ja" {
            [("cjk_ja", "C:\\Windows\\Fonts\\YuGothR.ttc"), ("cjk_ja2", "C:\\Windows\\Fonts\\meiryo.ttc"), ("cjk_zh", "C:\\Windows\\Fonts\\msyh.ttc")]
        } else {
            [("cjk_zh", "C:\\Windows\\Fonts\\msyh.ttc"), ("cjk_ja", "C:\\Windows\\Fonts\\YuGothR.ttc"), ("cjk_ja2", "C:\\Windows\\Fonts\\meiryo.ttc")]
        };
        for (nombre, ruta) in orden {
            if let Some(datos) = fuente_de_windows(ruta) {
                fonts.font_data.insert(nombre.into(), std::sync::Arc::new(datos));
                fonts.families.entry(FontFamily::Proportional).or_default().push(nombre.into());
            }
        }
    }
    for e in iconos::ESTILOS.iter() {
        fonts.font_data.insert(e.id.into(), std::sync::Arc::new(FontData::from_static(e.datos)));
        fonts.families.insert(FontFamily::Name(e.id.into()), vec![e.id.into()]);
    }
    // Simbolos de Windows (al azar, repetir…) que no estan en los iconos de Vantel.
    let simbolos = ["C:\\Windows\\Fonts\\SegoeIcons.ttf", "C:\\Windows\\Fonts\\segmdl2.ttf"].iter().find_map(|r| fuente_de_windows(r));
    let hay_simbolos = simbolos.is_some();
    if let Some(d) = simbolos {
        fonts.font_data.insert("simbolos".into(), std::sync::Arc::new(d));
    }
    fonts.families.insert(FontFamily::Name("simbolos".into()), vec![if hay_simbolos { "simbolos".into() } else { iconos::ESTILOS[0].id.into() }]);
    ctx.set_fonts(fonts);

    visuales(ctx);
    crate::kit::pintar_titulo();

    ctx.global_style_mut(|s| {
        use crate::diseno::{espacio, movimiento};
        // Escala de 4 y 8 del Design System.
        s.spacing.item_spacing = egui::vec2(espacio::S, espacio::S);
        s.spacing.button_padding = egui::vec2(espacio::M, 6.0);
        s.spacing.slider_width = 240.0;
        s.spacing.interact_size.y = 28.0;
        s.spacing.menu_margin = Margin::same(espacio::XS as i8 + 2);
        s.animation_time = movimiento::dur(movimiento::NORMAL);
        s.interaction.tooltip_delay = 0.35;
        use egui::{FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    });
}

fn a_rgb(hex: &str) -> [u8; 3] {
    let (r, g, b) = config::color(hex);
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

fn a_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Fila con etiqueta a la izquierda, descripcion opcional y control a la derecha.
fn fila(ui: &mut egui::Ui, titulo: &str, ayuda: &str, control: impl FnOnce(&mut egui::Ui) -> bool) -> bool {
    let mut cambio = false;
    // La tarjeta se ilumina suavemente al pasar el mouse (se recuerda el rectangulo del cuadro anterior).
    let id = ui.scope_id().with(("fila", titulo));
    let previo: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp(id));
    let encima = previo.map(|r| ui.rect_contains_pointer(r)).unwrap_or(false);
    let t = ui.ctx().animate_bool_with_time(id, encima, 0.15);
    let fondo = mezcla(tarjeta(), texto(), 0.03 * t);
    let resp = egui::Frame::new()
        .fill(fondo)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                // El texto usa como mucho algo mas de la mitad del ancho y se parte en lineas,
                // asi nunca queda debajo de los controles de la derecha.
                let max_texto = (ui.available_width() * 0.55).max(220.0);
                ui.vertical(|ui| {
                    ui.set_max_width(max_texto);
                    ui.add(egui::Label::new(RichText::new(titulo).strong().color(texto())).wrap());
                    if !ayuda.is_empty() {
                        ui.add(egui::Label::new(RichText::new(ayuda).small().color(tenue())).wrap());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cambio = control(ui);
                });
            });
        });
    ui.ctx().data_mut(|d| d.insert_temp(id, resp.response.rect));
    senalar(ui, titulo, &resp.response);
    cambio
}

/// Encabezado de seccion: barrita verde, titulo grande y descripcion.
fn titulo_seccion(ui: &mut egui::Ui, titulo: &str, desc: &str) {
    ui.label(RichText::new(titulo).size(22.0).strong().color(texto()));
    if !desc.is_empty() {
        ui.label(RichText::new(desc).color(tenue()));
    }
    ui.add_space(8.0);
}

/// Subtitulo en mayusculas para separar grupos de opciones.
pub(crate) fn subtitulo(ui: &mut egui::Ui, t: &str) {
    ui.add_space(4.0);
    let r = ui.label(RichText::new(t).small().strong().color(tenue()));
    senalar(ui, t, &r);
}

/// Recuadro con una explicacion o aviso para el usuario.
fn aviso(ui: &mut egui::Ui, t: &str) {
    egui::Frame::new().fill(mezcla(tarjeta(), verde(), 0.08)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(t).color(texto())).wrap());
    });
}

fn deslizador(ui: &mut egui::Ui, v: &mut u32, rango: std::ops::RangeInclusive<u32>, sufijo: &str) -> bool {
    ui.add(egui::Slider::new(v, rango).suffix(sufijo)).changed()
}

pub(crate) fn interruptor(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let tam = egui::vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(tam, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let fondo = if *on { verde() } else { mezcla(tarjeta(), texto(), 0.22) };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), fondo);
    let x = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), t);
    p.circle_filled(egui::pos2(x, rect.center().y), 8.0, if *on { c32(crate::tema::sobre_acento()) } else if crate::tema::t().refinado { Color32::WHITE } else { texto() });
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), CornerRadius::same(14), Stroke::new(1.5, texto()), egui::StrokeKind::Inside);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, ""));
    resp.changed()
}


/// Tarjeta contenedora (fondo tarjeta, borde suave, esquinas redondeadas).
fn panel(ui: &mut egui::Ui, contenido: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(tarjeta())
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contenido(ui);
        });
}

/// Opcion grande de ancho completo, con hover (para entrar con Google/Discord).
/// Boton "Copiar" con confirmacion breve ("Copiado") junto a un valor.
fn boton_copiar(ui: &mut egui::Ui, id: &str, texto: &str) {
    let idt = egui::Id::new(id);
    let recien = ui
        .ctx()
        .data_mut(|d| d.get_temp::<std::time::Instant>(idt))
        .map(|t| t.elapsed() < std::time::Duration::from_secs(2))
        .unwrap_or(false);
    if recien {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    let etiqueta = if recien { crate::i18n::tr("Copiado") } else { crate::i18n::tr("Copiar") };
    if ui
        .add(egui::Button::new(RichText::new(etiqueta).small()).min_size(egui::vec2(64.0, 0.0)))
        .clicked()
    {
        // El portapapeles de egui no esta habilitado en este build (eframe sin la feature
        // "clipboard"): se usa el portapapeles nativo de Windows, como el resto de la app.
        crate::portapapeles::copiar_texto(texto);
        ui.ctx().data_mut(|d| d.insert_temp(idt, std::time::Instant::now()));
    }
}

/// Vista previa de un tema: escritorio de muestra, barra con su forma de modulos y un panel en miniatura.
/// Los colores de Mapple: los listos, con su nombre, y uno propio.
fn elegir_color(ui: &mut egui::Ui, v: &mut String) -> bool {
    let mut cambio = false;
    let claro = crate::tema::t().claro;
    for (clave, nombre, a, b) in crate::tema::COLORES_MAPPLE {
        let n = if claro { a } else { b };
        let col = Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        if muestra_color(ui, col, crate::i18n::tr(nombre), v == clave) {
            *v = clave.to_string();
            cambio = true;
        }
    }
    let propio = v.starts_with('#');
    let mut rgb = if propio { a_rgb(v) } else { [verde().r(), verde().g(), verde().b()] };
    ui.horizontal(|ui| {
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            *v = a_hex(rgb);
            cambio = true;
        }
        ui.label(RichText::new(crate::i18n::tr("Otro color")).color(if propio { texto() } else { tenue() }));
    });
    cambio
}

/// Un color con su nombre. El elegido lleva un visto, para no depender solo del color.
fn muestra_color(ui: &mut egui::Ui, col: Color32, nombre: &str, elegido: bool) -> bool {
    let g = ui.painter().layout_no_wrap(nombre.to_string(), egui::FontId::proportional(13.5), texto());
    let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 46.0, 32.0), egui::Sense::click());
    let p = ui.painter();
    if elegido || resp.hovered() {
        p.rect_filled(r, CornerRadius::same(10), texto().gamma_multiply(if elegido { 0.10 } else { 0.05 }));
    }
    if resp.has_focus() {
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.5, verde()), egui::StrokeKind::Inside);
    }
    let c = egui::pos2(r.left() + 19.0, r.center().y);
    p.circle_filled(c, 9.0, col);
    if elegido {
        let f = |v: u8| v as f32 / 255.0;
        let sobre = c32(crate::tema::sobre(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: f(col.r()), g: f(col.g()), b: f(col.b()), a: 1.0 }));
        p.line(vec![c + egui::vec2(-3.8, 0.2), c + egui::vec2(-1.0, 3.0), c + egui::vec2(4.0, -2.8)], Stroke::new(1.8, sobre));
    }
    p.galley(egui::pos2(r.left() + 34.0, r.center().y - g.size().y / 2.0), g, texto());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, elegido, nombre));
    resp.clicked() && !elegido
}

/// La hoja de Mapple, rellena desde el centro.
fn hoja(p: &egui::Painter, c: egui::Pos2, s: f32, col: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, col);
    let n = crate::tema::HOJA.len() as u32;
    for (i, (x, y)) in crate::tema::HOJA.iter().enumerate() {
        m.colored_vertex(c + egui::vec2(*x * s, *y * s), col);
        m.add_triangle(0, 1 + i as u32, 1 + (i as u32 + 1) % n);
    }
    p.add(egui::Shape::mesh(m));
}

fn vista_previa(ui: &mut egui::Ui, tm: &crate::tema::Tema, w: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(w, 150.0), egui::Sense::hover());
    let p = ui.painter_at(r);
    let rad = |x: f32| CornerRadius::same((x * tm.radio).round().clamp(0.0, 40.0) as u8);
    // Escritorio: degradado vertical con un par de "luces".
    let (m0, m1) = (c32(tm.muestra.0), c32(tm.muestra.1));
    for i in 0..30 {
        let t = i as f32 / 30.0;
        let y0 = egui::lerp(r.top()..=r.bottom(), t);
        let y1 = egui::lerp(r.top()..=r.bottom(), t + 1.0 / 30.0) + 1.0;
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(r.left(), y0), egui::pos2(r.right(), y1)), CornerRadius::ZERO, mezcla(m0, m1, t));
    }
    if !tm.clasico {
        p.circle_filled(egui::pos2(r.left() + w * 0.25, r.top() + 110.0), 46.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14));
        p.circle_filled(egui::pos2(r.left() + w * 0.8, r.top() + 60.0), 30.0, c32(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { a: 0.18, ..tm.acento }));
    }
    if tm.refinado {
        hoja(&p, egui::pos2(r.left() + w * 0.25, r.top() + 96.0), 24.0, c32(tm.acento).gamma_multiply(0.75));
    }
    let txt = c32(tm.texto);
    let tenue_ = Color32::from_rgba_unmultiplied(txt.r(), txt.g(), txt.b(), 130);
    let fondo_b = c32(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { a: tm.barra.a.max(0.5), ..tm.barra });
    let bisel = |p: &egui::Painter, b: egui::Rect, hundido: bool| {
        let (l, s) = if hundido { (Color32::from_gray(128), Color32::WHITE) } else { (Color32::WHITE, Color32::from_gray(64)) };
        p.line_segment([b.left_top(), b.right_top()], Stroke::new(1.0, l));
        p.line_segment([b.left_top(), b.left_bottom()], Stroke::new(1.0, l));
        p.line_segment([b.left_bottom(), b.right_bottom()], Stroke::new(1.0, s));
        p.line_segment([b.right_top(), b.right_bottom()], Stroke::new(1.0, s));
    };
    let borde_hype = |p: &egui::Painter, b: egui::Rect, cr: CornerRadius| {
        let mitad = b.center().x;
        p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(b.left() - 2.0, b.top() - 2.0), egui::pos2(mitad, b.bottom() + 2.0))).rect_stroke(b, cr, Stroke::new(1.6, Color32::from_rgb(51, 204, 255)), egui::StrokeKind::Inside);
        p.with_clip_rect(egui::Rect::from_min_max(egui::pos2(mitad, b.top() - 2.0), egui::pos2(b.right() + 2.0, b.bottom() + 2.0))).rect_stroke(b, cr, Stroke::new(1.6, Color32::from_rgb(0, 255, 153)), egui::StrokeKind::Inside);
    };
    let marco = |p: &egui::Painter, b: egui::Rect, cr: CornerRadius, borde_: crate::tema::Borde| match borde_ {
        crate::tema::Borde::Color(c) => {
            p.rect_stroke(b, cr, Stroke::new(tm.grosor, c32(c)), egui::StrokeKind::Inside);
        }
        crate::tema::Borde::Hype => borde_hype(p, b, cr),
        crate::tema::Borde::Bisel => bisel(p, b, false),
        crate::tema::Borde::Ninguno => {}
    };
    // Barra
    let by = r.top() + 6.0;
    let bh = 20.0;
    let modulos = [(r.left() + 8.0, 70.0), (r.center().x - 28.0, 56.0), (r.right() - 86.0, 78.0)];
    match crate::tema::modulo(tm.modulo) {
        crate::tema::Modulo::Barra => {
            let b = egui::Rect::from_min_size(egui::pos2(r.left() + if tm.desenfoque || tm.clasico { 0.0 } else { 6.0 }, if tm.desenfoque || tm.clasico { r.top() } else { by }), egui::vec2(if tm.desenfoque || tm.clasico { w } else { w - 12.0 }, bh + 2.0));
            p.rect_filled(b, rad(7.0), fondo_b);
            marco(&p, b, rad(7.0), tm.barra_borde);
        }
        crate::tema::Modulo::Islas => {
            for (i, (x, mw)) in modulos.into_iter().enumerate() {
                let b = egui::Rect::from_min_size(egui::pos2(x, by), egui::vec2(mw, bh));
                // Bruto: sombra dura y la isla del centro en el acento, como en la barra.
                if tm.sombra_dura {
                    p.rect_filled(b.translate(egui::vec2(2.0, 2.0)), rad(9.0), c32(tm.texto));
                }
                let relleno = if tm.sombra_dura && i == 1 { c32(tm.acento) } else { fondo_b };
                p.rect_filled(b, rad(9.0), relleno);
                marco(&p, b, rad(9.0), tm.barra_borde);
            }
        }
        crate::tema::Modulo::Pastillas => {
            for (x, mw) in [(r.left() + 8.0, 30.0), (r.left() + 42.0, 34.0), (r.center().x - 28.0, 56.0), (r.right() - 86.0, 36.0), (r.right() - 46.0, 38.0)] {
                let b = egui::Rect::from_min_size(egui::pos2(x, by), egui::vec2(mw, bh));
                let cr = if tm.sombra_dura { CornerRadius::same(2) } else { CornerRadius::same(10) };
                // Bruto: sombra dura corrida y borde grueso, igual que en la barra.
                if tm.sombra_dura {
                    p.rect_filled(b.translate(egui::vec2(2.0, 2.0)), cr, c32(tm.texto));
                }
                p.rect_filled(b, cr, fondo_b);
                if tm.sombra_dura {
                    marco(&p, b, cr, tm.barra_borde);
                }
            }
        }
    }
    let cy = by + bh / 2.0 + if tm.clasico || tm.desenfoque { -5.0 + 1.0 } else { 0.0 };
    p.circle_filled(egui::pos2(r.left() + 22.0, cy), 4.0, c32(tm.acento));
    p.rect_filled(egui::Rect::from_center_size(egui::pos2(r.left() + 58.0, cy), egui::vec2(22.0, 4.0)), CornerRadius::same(2), tenue_);
    p.text(egui::pos2(r.center().x, cy), egui::Align2::CENTER_CENTER, "12:30", egui::FontId::proportional(11.0), txt);
    for k in 0..3 {
        p.circle_filled(egui::pos2(r.right() - 24.0 - k as f32 * 18.0, cy), 3.4, tenue_);
    }
    // Panel en miniatura
    let pr = egui::Rect::from_min_size(egui::pos2(r.right() - 150.0, r.top() + 36.0), egui::vec2(140.0, 106.0));
    if !tm.clasico {
        p.rect_filled(pr.translate(egui::vec2(0.0, 4.0)).expand(2.0), rad(14.0), Color32::from_rgba_unmultiplied(0, 0, 0, 50));
    }
    let fa = c32(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { a: tm.panel_arriba.a.max(0.75), ..tm.panel_arriba });
    p.rect_filled(pr, rad(12.0), fa);
    marco(&p, pr, rad(12.0), tm.panel_borde);
    if tm.clasico {
        let tb = egui::Rect::from_min_size(pr.min + egui::vec2(3.0, 3.0), egui::vec2(pr.width() - 6.0, 14.0));
        for i in 0..20 {
            let t = i as f32 / 20.0;
            let x0 = egui::lerp(tb.left()..=tb.right(), t);
            let x1 = egui::lerp(tb.left()..=tb.right(), t + 0.05) + 1.0;
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(x0, tb.top()), egui::pos2(x1.min(tb.right()), tb.bottom())), CornerRadius::ZERO, mezcla(c32(tm.acento), c32(tm.acento2), t));
        }
        p.text(tb.left_center() + egui::vec2(4.0, 0.0), egui::Align2::LEFT_CENTER, crate::i18n::tr("Volumen"), egui::FontId::proportional(10.0), Color32::WHITE);
    } else {
        let ic = egui::Rect::from_min_size(pr.min + egui::vec2(10.0, 10.0), egui::vec2(16.0, 16.0));
        p.rect_filled(ic, rad(5.0), c32(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { a: 0.3, ..tm.acento }));
        p.text(ic.right_center() + egui::vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, crate::i18n::tr("Volumen"), egui::FontId::proportional(11.0), txt);
    }
    // Deslizador
    let sy = pr.top() + 46.0;
    let (sx0, sx1) = (pr.left() + 12.0, pr.right() - 12.0);
    let pista = egui::Rect::from_min_max(egui::pos2(sx0, sy - 2.5), egui::pos2(sx1, sy + 2.5));
    p.rect_filled(pista, CornerRadius::same(if tm.clasico { 0 } else { 3 }), Color32::from_rgba_unmultiplied(txt.r(), txt.g(), txt.b(), 30));
    let lleno = egui::Rect::from_min_max(pista.min, egui::pos2(egui::lerp(sx0..=sx1, 0.62), pista.bottom()));
    p.rect_filled(lleno, CornerRadius::same(if tm.clasico { 0 } else { 3 }), c32(tm.acento));
    if tm.clasico {
        let k = egui::Rect::from_center_size(egui::pos2(lleno.right(), sy), egui::vec2(8.0, 16.0));
        p.rect_filled(k, CornerRadius::ZERO, Color32::from_gray(192));
        bisel(&p, k, false);
    } else {
        p.circle_filled(egui::pos2(lleno.right(), sy), 6.0, Color32::WHITE);
    }
    // Botones
    let b1 = egui::Rect::from_min_size(egui::pos2(pr.left() + 12.0, pr.bottom() - 36.0), egui::vec2(54.0, 22.0));
    let b2 = egui::Rect::from_min_size(egui::pos2(pr.right() - 66.0, pr.bottom() - 36.0), egui::vec2(54.0, 22.0));
    if tm.clasico {
        for b in [b1, b2] {
            p.rect_filled(b, CornerRadius::ZERO, Color32::from_gray(192));
            bisel(&p, b, false);
        }
        p.text(b1.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Aceptar"), egui::FontId::proportional(10.0), Color32::BLACK);
        p.text(b2.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Cancelar"), egui::FontId::proportional(10.0), Color32::BLACK);
    } else {
        p.rect_filled(b1, rad(7.0), c32(windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { a: 0.45, ..tm.acento }));
        p.rect_filled(b2, rad(7.0), Color32::from_rgba_unmultiplied(txt.r(), txt.g(), txt.b(), 22));
        p.text(b1.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Listo"), egui::FontId::proportional(10.0), txt);
        p.text(b2.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Más"), egui::FontId::proportional(10.0), txt);
    }
}

impl Ajustes {
    fn estilo_barra(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Tema"), crate::i18n::tr("El tema cambia los colores, los bordes y la forma de las barras, de sus paneles y de esta ventana. Tus widgets y el tamaño de la barra no cambian. Haz clic en uno para probarlo."));
        let b = &mut self.cfg.barra;
        c |= fila_abajo(ui, crate::i18n::tr("Forma de la barra"), crate::i18n::tr("Vale para cualquier tema. \"Según el tema\" usa la forma con que viene cada uno."), |ui| {
            let mut ch = false;
            for (k, n) in [("tema", crate::i18n::tr("Según el tema")), ("barra", crate::i18n::tr("Barra completa")), ("islas", crate::i18n::tr("Una cápsula por zona")), ("pastillas", crate::i18n::tr("Una pastilla por widget"))] {
                ch |= ui.selectable_value(&mut b.forma, k.to_string(), n).changed();
            }
            ch
        });
        ui.add_space(10.0);
        if crate::tema::por_id(&b.estilo).par.is_some() && fila(ui, crate::i18n::tr("Claro u oscuro según Windows"), crate::i18n::tr("Los temas con versión clara y oscura (Mapple y Vantel Premium) cambian solos cuando cambia el modo de Windows."), |ui| interruptor(ui, &mut b.seguir_windows)) {
            crate::tema::fijar_seguir(b.seguir_windows);
            c = true;
        }
        if crate::tema::con_color_elegible(&crate::tema::por_id(&b.estilo)) {
            ui.add_space(4.0);
            if fila_abajo(ui, crate::i18n::tr("Color de Mapple"), crate::i18n::tr("Cada color se ajusta a la versión clara y a la oscura para que siempre se lea."), |ui| elegir_color(ui, &mut b.color_mapple)) {
                crate::tema::fijar_color(&b.color_mapple);
                c = true;
            }
        }
        ui.add_space(4.0);
        let actual = crate::tema::por_id(&self.cfg.barra.estilo).id;
        // Un tema por fila, de arriba hacia abajo: miniatura a la izquierda, nombre y descripcion a la derecha.
        for tm in crate::tema::TEMAS.iter() {
            let sel = actual == tm.id;
            let tm = &crate::tema::con_color(*tm);
            let ancho = ui.available_width();
            let resp = egui::Frame::new()
                .fill(tarjeta())
                .stroke(Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { verde() } else { borde() }))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ancho - 26.0);
                    ui.horizontal(|ui| {
                        let wp = 340.0f32.min(ancho * 0.55);
                        ui.vertical(|ui| {
                            ui.set_width(wp);
                            vista_previa(ui, tm, wp);
                        });
                        ui.add_space(14.0);
                        ui.vertical(|ui| {
                            ui.set_width((ancho - 26.0 - wp - 40.0).max(120.0));
                            ui.add_space(14.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(tm.nombre)).size(20.0).strong().color(texto()));
                                if sel {
                                    ui.add_space(6.0);
                                    egui::Frame::new().fill(verde()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
                                        ui.label(RichText::new(crate::i18n::tr("En uso")).small().strong().color(fondo()));
                                    });
                                }
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new(crate::i18n::tr(tm.desc)).color(tenue())).wrap());
                            if !sel {
                                ui.add_space(10.0);
                                ui.label(RichText::new(crate::i18n::tr("Clic para usar este tema")).small().color(verde()));
                            }
                        });
                    });
                })
                .response;
            if !sel && resp.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.cfg.barra.usar_estilo(tm.id);
                // Elegir una version a mano manda sobre el modo de Windows.
                if tm.par.is_some() {
                    self.cfg.barra.seguir_windows = false;
                }
                c = true;
            }
            ui.add_space(10.0);
        }
        ui.label(RichText::new(crate::i18n::tr("Cristal usa el desenfoque de Windows: necesita que la transparencia esté activada en Personalización > Colores.")).small().color(tenue()));
        c
    }

    fn tamano(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Tamaño y forma"), crate::i18n::tr("Solo para la barra superior. Mueve los controles y mira la barra: los cambios se ven al instante."));
        let tm = crate::tema::por_id(&self.cfg.barra.estilo);
        let propio = crate::tema::colores_propios(tm.id);
        let b = &mut self.cfg.barra;
        c |= fila(ui, crate::i18n::tr("Alto"), crate::i18n::tr("Qué tan alta es la barra."), |ui| deslizador(ui, &mut b.alto, 20..=80, " px"));
        c |= fila(ui, crate::i18n::tr("Esquinas redondeadas"), crate::i18n::tr("0 deja las esquinas rectas."), |ui| {
            let mut r = b.radio.round() as u32;
            let ch = deslizador(ui, &mut r, 0..=30, " px");
            if ch {
                b.radio = r as f32;
            }
            ch
        });
        c |= fila(ui, crate::i18n::tr("Espacio entre widgets"), crate::i18n::tr("Más espacio deja la barra más despejada."), |ui| deslizador(ui, &mut b.espaciado, 0..=30, " px"));
        c |= fila(ui, crate::i18n::tr("Tamaño de los desplegables"), crate::i18n::tr("Qué tan grandes se ven los paneles que se abren desde cada widget."), |ui| {
            let mut p = (b.escala_paneles * 100.0).round() as u32;
            let ch = deslizador(ui, &mut p, 80..=160, " %");
            if ch {
                b.escala_paneles = p as f32 / 100.0;
            }
            ch
        });
        let abrir_lista = es_objetivo(crate::i18n::tr("TAMAÑO DE CADA WIDGET")).then_some(true);
        subtitulo(ui, crate::i18n::tr("TAMAÑO DE CADA WIDGET"));
        ui.label(RichText::new(crate::i18n::tr("Se suma al tamaño general. También puedes arrastrar el borde de abajo de un panel abierto, o usar Ctrl + rueda sobre él. Doble clic en el borde vuelve al tamaño normal.")).small().color(tenue()));
        ui.add_space(4.0);
        let tamanos = &mut self.cfg.tamanos;
        egui::CollapsingHeader::new(crate::i18n::tr("Ajustar cada uno")).id_salt("tamanos_widgets").open(abrir_lista).show(ui, |ui| {
            for w in crate::config::CATALOGO.iter().filter(|w| crate::desplegables::tiene(w.id)) {
                c |= fila(ui, crate::config::nombre_widget(w.id), "", |ui| {
                    let mut p = (tamanos.get(w.id).copied().unwrap_or(1.0) * 100.0).round() as u32;
                    let ch = deslizador(ui, &mut p, 50..=200, " %");
                    if ch && p == 100 {
                        tamanos.remove(w.id);
                    } else if ch {
                        tamanos.insert(w.id.to_string(), p as f32 / 100.0);
                    }
                    ch
                });
            }
            if !tamanos.is_empty() && ui.button(crate::i18n::tr("Volver todos al tamaño normal")).clicked() {
                tamanos.clear();
                c = true;
            }
        });
        subtitulo(ui, crate::i18n::tr("COLOR DE FONDO"));
        if propio {
            c |= fila(ui, crate::i18n::tr("Color"), "", |ui| {
                let mut rgb = a_rgb(&b.color);
                let r = ui.color_edit_button_srgb(&mut rgb).changed();
                if r {
                    b.color = a_hex(rgb);
                }
                r
            });
            // El control muestra la transparencia (100 % = transparente, 0 % = solido);
            // la config sigue guardando la opacidad, asi lo ya guardado se ve igual.
            // el slider estaba al reves.
            c |= fila(ui, crate::i18n::tr("Transparencia"), crate::i18n::tr("100 % es transparente; 0 % es un fondo sólido."), |ui| {
                let mut p = ((1.0 - b.opacidad) * 100.0).round() as u32;
                let r = deslizador(ui, &mut p, 0..=100, " %");
                if r {
                    b.opacidad = (100 - p) as f32 / 100.0;
                }
                r
            });
        } else {
            aviso(ui, &crate::i18n::fmt("El color de la barra lo pone el tema {}. Si quieres elegir tu propio color, usa el tema Vantel en Apariencia > Tema.", &[&crate::i18n::tr(tm.nombre)]));
        }
        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Opciones avanzadas")).color(tenue())).id_salt("avanzado_tamano").show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Para ajustes finos. Si no sabes qué hacen, puedes dejarlas como están.")).small().color(tenue()));
            c |= fila(ui, crate::i18n::tr("Margen interno de cada widget"), crate::i18n::tr("Espacio a cada lado del ícono y el texto."), |ui| deslizador(ui, &mut b.relleno, 0..=20, " px"));
            subtitulo(ui, crate::i18n::tr("SEPARACIÓN DE LOS BORDES DE LA PANTALLA"));
            c |= fila(ui, crate::i18n::tr("Arriba"), "", |ui| deslizador(ui, &mut b.margen_arriba, 0..=60, " px"));
            c |= fila(ui, crate::i18n::tr("Abajo"), "", |ui| deslizador(ui, &mut b.margen_abajo, 0..=60, " px"));
            c |= fila(ui, crate::i18n::tr("Izquierda"), "", |ui| deslizador(ui, &mut b.margen_izquierda, 0..=300, " px"));
            c |= fila(ui, crate::i18n::tr("Derecha"), "", |ui| deslizador(ui, &mut b.margen_derecha, 0..=300, " px"));
        });
        c
    }

    fn comportamiento(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Comportamiento"), crate::i18n::tr("Cómo convive la barra superior con tus ventanas y monitores."));
        let b = &mut self.cfg.barra;
        c |= fila(ui, crate::i18n::tr("Solo en el escritorio"), crate::i18n::tr("La barra queda debajo de las ventanas y se ve en el escritorio. Para traerla al frente sin ir al escritorio, aprieta Ctrl+Alt+B (otra vez para devolverla)."), |ui| interruptor(ui, &mut b.solo_escritorio));
        if !b.solo_escritorio {
            c |= fila(ui, crate::i18n::tr("No tapar las ventanas"), crate::i18n::tr("Las ventanas maximizadas empiezan debajo de la barra, como pasa con la barra de tareas de Windows."), |ui| interruptor(ui, &mut b.reservar_espacio));
        }
        c |= fila(ui, crate::i18n::tr("Mostrar en todos los monitores"), crate::i18n::tr("Si lo apagas, la barra sale solo en el monitor principal."), |ui| interruptor(ui, &mut b.todos_los_monitores));
        // El espacio para las ventanas se calcula solo: termina justo en el borde de la barra.
        // (Antes habia un "Ajuste del espacio" manual en px.)
        c
    }

    fn apariencia(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Letra y efectos"), crate::i18n::tr("Vale para la barra superior y el dock."));
        subtitulo(ui, crate::i18n::tr("LETRA"));
        c |= self.texto(ui);
        ui.add_space(6.0);
        aviso(ui, crate::i18n::tr("Los íconos se eligen aparte para cada barra: los de la barra superior en Apariencia > Íconos, y los del dock en la pestaña Dock."));
        ui.add_space(6.0);
        subtitulo(ui, crate::i18n::tr("ANIMACIONES"));
        let a = &mut self.cfg.animacion;
        c |= fila(ui, crate::i18n::tr("Al abrir un panel"), crate::i18n::tr("Efecto al tocar un widget y abrir su panel."), |ui| {
            let mut ch = false;
            let nombre = |k: &str| match k {
                "fluido" => crate::i18n::tr("Fluido (sale de la barra)"),
                "deslizar" => crate::i18n::tr("Deslizar"),
                "escalar" => crate::i18n::tr("Crecer"),
                "desplegar" => crate::i18n::tr("Desplegar (cortina)"),
                "fundido" => crate::i18n::tr("Aparecer suave"),
                "ninguna" => crate::i18n::tr("Sin animación"),
                _ => crate::i18n::tr("Deslizar"),
            };
            egui::ComboBox::from_id_salt("apertura").selected_text(nombre(&a.apertura)).width(190.0).show_ui(ui, |ui| {
                for k in ["fluido", "deslizar", "escalar", "desplegar", "fundido", "ninguna"] {
                    ch |= ui.selectable_value(&mut a.apertura, k.to_string(), nombre(k)).changed();
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("Velocidad"), crate::i18n::tr("Rapidez de las animaciones y de los efectos al pasar el mouse."), |ui| {
            let mut ch = false;
            for (k, n) in [("rapida", crate::i18n::tr("Rápida")), ("normal", crate::i18n::tr("Normal")), ("suave", crate::i18n::tr("Suave"))] {
                ch |= ui.selectable_value(&mut a.velocidad, k.to_string(), n).changed();
            }
            ch
        });
        c
    }

    fn bienvenida(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            ui.label(self.logo_inicio(52.0));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Te damos la bienvenida a Vantel")).size(26.0).strong().color(texto()));
                ui.label(RichText::new(crate::i18n::tr("Aquí eliges cómo se ve tu barra y qué muestra. Todo se guarda solo y se ve al instante: no hay botón Guardar.")).color(tenue()));
            });
        });
        ui.add_space(10.0);
        if ui.button(crate::i18n::tr("Ver el recorrido por Vantel")).clicked() {
            crate::recorrido::abrir();
        }
        ui.add_space(10.0);
        subtitulo(ui, crate::i18n::tr("EMPIEZA CON UN PERFIL"));
        ui.label(RichText::new(crate::i18n::tr("Un clic deja la barra lista para lo que más haces. Después puedes cambiar cualquier widget.")).small().color(tenue()));
        ui.add_space(4.0);
        let mut cambio = false;
        // El perfil Vantel: la configuracion de fabrica elegida por el autor. Va arriba, en
        // grande (los dos espacios de la grilla), y es el que trae la gente nueva.
        {
            let fab = crate::config::fabrica();
            let activos_fab = fab.widgets.iter().filter(|w| w.activo && w.id != "bandeja").count();
            let en_uso_v = self.cfg.widgets.iter().filter(|w| w.activo && w.id != "bandeja").count() == activos_fab
                && fab.widgets.iter().filter(|w| w.activo && w.id != "bandeja").all(|fw| self.cfg.widgets.iter().any(|w| w.id == fw.id && w.activo));
            let rv = egui::Frame::new()
                .fill(mezcla(tarjeta(), verde(), if en_uso_v { 0.12 } else { 0.0 }))
                .stroke(Stroke::new(1.5, if en_uso_v { verde() } else { borde() }))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(696.0);
                    ui.set_height(60.0);
                    ui.horizontal(|ui| {
                        ui.label(self.logo_inicio(40.0));
                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Vantel").size(17.0).strong().color(texto()));
                                ui.label(RichText::new(crate::i18n::tr("Recomendado")).small().color(verde()));
                                if en_uso_v {
                                    ui.label(RichText::new(crate::i18n::tr("En uso")).small().color(verde()));
                                }
                            });
                            ui.label(RichText::new(crate::i18n::tr("La experiencia completa, ya elegida: barra, dock, fondo de escritorio animado, iconos y colores.")).small().color(tenue()));
                        });
                    });
                })
                .response
                .interact(egui::Sense::click());
            if rv.clicked() {
                self.cfg.aplicar_perfil_vantel();
                cambio = true;
            }
            if rv.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.add_space(8.0);
        }
        egui::Grid::new("perfiles").num_columns(2).spacing(egui::vec2(8.0, 8.0)).show(ui, |ui| {
            for (i, (clave, nombre, desc, lista)) in crate::config::PERFILES.iter().enumerate() {
                let (nombre, desc) = (&crate::i18n::tr(nombre), &crate::i18n::tr(desc));
                // Un perfil esta "en uso" si sus widgets son exactamente los activos.
                let en_uso = self.cfg.widgets.iter().filter(|w| w.activo && w.id != "bandeja").count() == lista.len() && lista.iter().all(|(id, _)| self.cfg.widgets.iter().any(|w| w.id == *id && w.activo));
                let r = egui::Frame::new()
                    .fill(mezcla(tarjeta(), verde(), if en_uso { 0.12 } else { 0.0 }))
                    .stroke(Stroke::new(1.0, if en_uso { verde() } else { borde() }))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(330.0);
                        ui.set_height(52.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(*nombre).strong().color(texto()));
                                if en_uso {
                                    ui.label(RichText::new(crate::i18n::tr("En uso")).small().color(verde()));
                                }
                            });
                            ui.label(RichText::new(*desc).small().color(tenue()));
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if r.clicked() {
                    self.cfg.aplicar_perfil(clave);
                        cambio = true;
                }
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(14.0);
        subtitulo(ui, crate::i18n::tr("PRIMEROS PASOS"));
        let mut ir = None;
        for (n, t, d, s) in [
            ("1", crate::i18n::tr("Elige un tema"), crate::i18n::tr("Los colores y la forma de la barra. Puedes cambiarlo cuando quieras."), Seccion::Estilo),
            ("2", crate::i18n::tr("Elige tus widgets"), crate::i18n::tr("Qué ves en la barra: reloj, volumen, batería, música y mucho más."), Seccion::Widgets),
            ("3", crate::i18n::tr("Ajusta el tamaño"), crate::i18n::tr("El alto de la barra, sus esquinas y su color."), Seccion::Tamano),
        ] {
            egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 16.0, verde());
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(16.0), fondo());
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t).strong().color(texto()));
                        ui.label(RichText::new(d).small().color(tenue()));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Ir")).strong().color(fondo())).fill(verde()).min_size(egui::vec2(70.0, 30.0))).clicked() {
                            ir = Some(s);
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
        if let Some(s) = ir {
            self.seccion = s;
        }
        ui.add_space(12.0);
        subtitulo(ui, crate::i18n::tr("CÓMO ESTÁ ORGANIZADO"));
        egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (t, d) in [
                (crate::i18n::tr("Apariencia"), crate::i18n::tr("Cómo se ve todo: tema, letra, íconos, tamaños y fondo de escritorio.")),
                (crate::i18n::tr("Barra y notch"), crate::i18n::tr("Qué widgets hay arriba y las opciones de cada uno.")),
                (crate::i18n::tr("Dock"), crate::i18n::tr("Tus apps abajo de la pantalla.")),
                (crate::i18n::tr("Apps"), crate::i18n::tr("Explorador, Notas, PDF y el actualizador de programas.")),
                (crate::i18n::tr("Íconos ocultos"), crate::i18n::tr("Lo que pones ahí se abre al tocar la flecha al final de la barra superior.")),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t).strong().color(texto()));
                    ui.label(RichText::new(d).color(tenue()));
                });
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new(crate::i18n::tr("Consejo: para volver a esta ventana, haz clic derecho en la barra y elige Vantel Ajustes.")).small().color(tenue()));
        cambio
    }

    fn tareas(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Dock (barra de tareas)"), crate::i18n::tr("Un dock con tus apps y el tema de Vantel. Puede reemplazar la barra de tareas de Windows."));
        // El dock es gratis para todos.
        aviso(ui, crate::i18n::tr("Va abajo de la pantalla. Clic derecho sobre un ícono del dock para anclar, quitar, cerrar o agregar separadores."));
        ui.add_space(6.0);
        // Rescate: siempre a mano, por si la barra de Windows no volvio.
        egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("¿No ves la barra de tareas de Windows?")).strong().color(texto()));
                    ui.label(RichText::new(crate::i18n::tr("Este botón la vuelve a mostrar como estaba y deja de reemplazarla.")).small().color(tenue()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(crate::i18n::tr("Mostrar la barra de Windows")).clicked() {
                        self.cfg.barra_tareas.ocultar_windows = false;
                        crate::dock::restaurar_barra_windows();
                        c = true;
                    }
                });
            });
        });
        ui.add_space(6.0);
        let t = &mut self.cfg.barra_tareas;
        c |= fila(ui, crate::i18n::tr("Usar el dock de Vantel"), crate::i18n::tr("Muestra tus apps abajo de la pantalla. Si lo apagas, vuelve la barra de tareas de Windows."), |ui| interruptor(ui, &mut t.activa));
        if !t.activa {
            return c;
        }
        c |= fila(ui, crate::i18n::tr("Reemplazar la barra de tareas de Windows"), crate::i18n::tr("La oculta mientras Vantel está abierto. Al cerrar Vantel vuelve sola."), |ui| interruptor(ui, &mut t.ocultar_windows));
        c |= fila(ui, crate::i18n::tr("Mostrar el dock"), crate::i18n::tr("Oculto aparece al llevar el mouse al borde de abajo, encima de las ventanas, y no ocupa espacio."), |ui| {
            let a = ui.selectable_value(&mut t.ocultar_auto, false, crate::i18n::tr("Siempre visible")).changed();
            let b = ui.selectable_value(&mut t.ocultar_auto, true, crate::i18n::tr("Ocultar solo")).changed();
            a || b
        });
        if !t.ocultar_auto {
            c |= fila(ui, crate::i18n::tr("No tapar las ventanas"), crate::i18n::tr("Las ventanas maximizadas terminan arriba del dock."), |ui| interruptor(ui, &mut t.reservar_espacio));
        }
        c |= fila(ui, crate::i18n::tr("Mostrar también las apps abiertas"), crate::i18n::tr("Si lo apagas, el dock muestra solo lo que anclaste."), |ui| interruptor(ui, &mut t.mostrar_abiertas));
        c |= fila(ui, crate::i18n::tr("Vista previa al pasar el mouse"), crate::i18n::tr("Muestra las ventanas de la app y permite cerrarlas."), |ui| interruptor(ui, &mut t.vista_previa));
        c |= fila(ui, crate::i18n::tr("En qué monitores"), crate::i18n::tr("Si tienes más de una pantalla."), |ui| {
            let a = ui.selectable_value(&mut t.todos_los_monitores, true, crate::i18n::tr("En todos")).changed();
            let b = ui.selectable_value(&mut t.todos_los_monitores, false, crate::i18n::tr("Solo en uno")).changed();
            a || b
        });
        if !t.todos_los_monitores {
            let mons = crate::dock::lista_monitores();
            let nombre = |n: &str, p: bool| {
                let i = mons.iter().position(|(m, _)| m == n).map(|i| i + 1).unwrap_or(0);
                if p { crate::i18n::fmt("Monitor {} (principal)", &[&i]) } else { crate::i18n::fmt("Monitor {}", &[&i]) }
            };
            // Vacio o no conectado = el principal.
            let actual = mons.iter().find(|(m, _)| *m == t.monitor_dock).or_else(|| mons.iter().find(|(_, p)| *p)).map(|(m, p)| nombre(m, *p)).unwrap_or_default();
            c |= fila(ui, crate::i18n::tr("Monitor del dock"), crate::i18n::tr("Si ese monitor se desconecta, el dock pasa al principal."), |ui| {
                let mut cambio = false;
                egui::ComboBox::from_id_salt("dock_monitor").selected_text(actual).width(200.0).show_ui(ui, |ui| {
                    for (m, p) in &mons {
                        let elegido = if *p && t.monitor_dock.is_empty() { true } else { t.monitor_dock == *m };
                        if ui.selectable_label(elegido, nombre(m, *p)).clicked() {
                            // El principal se guarda vacio: asi sigue al principal aunque cambie.
                            t.monitor_dock = if *p { String::new() } else { m.clone() };
                            cambio = true;
                        }
                    }
                });
                cambio
            });
        }
        if t.todos_los_monitores {
            c |= fila(ui, crate::i18n::tr("Cada dock muestra solo sus apps"), crate::i18n::tr("Las apps abiertas aparecen en el dock del monitor donde está su ventana. Lo anclado se ve en todos."), |ui| interruptor(ui, &mut t.solo_su_monitor));
        }

        subtitulo(ui, crate::i18n::tr("ASPECTO"));
        c |= fila(ui, crate::i18n::tr("Alto"), "", |ui| deslizador(ui, &mut t.alto, 32..=96, " px"));
        c |= fila(ui, crate::i18n::tr("Separación entre íconos"), crate::i18n::tr("Cuánto espacio queda entre un ícono y el siguiente."), |ui| deslizador(ui, &mut t.espacio_iconos, 0..=40, " px"));
        c |= fila(ui, crate::i18n::tr("Forma"), crate::i18n::tr("Flotante: una pastilla sobre el borde. Notch: pegado abajo con orejas curvas, como el notch de arriba pero invertido."), |ui| {
            let mut ch = false;
            ch |= ui.selectable_value(&mut t.forma, "flotante".to_string(), crate::i18n::tr("Flotante")).changed();
            ch |= ui.selectable_value(&mut t.forma, "notch".to_string(), crate::i18n::tr("Notch inferior")).changed();
            ch
        });
        c |= fila(ui, crate::i18n::tr("Color del dock"), crate::i18n::tr("Vacío usa el de la barra (o negro con forma de notch)."), |ui| {
            let mut ch = false;
            let mut rgb = a_rgb(if t.color.is_empty() { "#000000" } else { &t.color });
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                t.color = a_hex(rgb);
                ch = true;
            }
            if !t.color.is_empty() && ui.small_button(crate::i18n::tr("Como la barra")).clicked() {
                t.color.clear();
                ch = true;
            }
            ch
        });
        c |= fila(ui, crate::i18n::tr("Transparencia del dock"), "", |ui| {
            let mut p = ((1.0 - t.opacidad) * 100.0).round() as u32;
            let r = deslizador(ui, &mut p, 0..=80, " %");
            if r {
                t.opacidad = 1.0 - p as f32 / 100.0;
            }
            r
        });
        if t.forma != "notch" {
        c |= fila(ui, crate::i18n::tr("Distancia del borde de la pantalla"), crate::i18n::tr("Cuánto queda flotando el dock sobre el borde de abajo. 0 lo deja pegado."), |ui| deslizador(ui, &mut t.distancia_borde, 0..=80, " px"));
        }
        c |= fila(ui, crate::i18n::tr("Estilo de los íconos"), crate::i18n::tr("Solo para el dock: cómo se ven sus apps (la barra superior tiene sus propios íconos)."), |ui| {
            let mut ch = false;
            for (k, n) in [("circulo", crate::i18n::tr("En círculo")), ("placa_color", crate::i18n::tr("Placa de color")), ("placa", crate::i18n::tr("Sobre placa")), ("original", crate::i18n::tr("Originales"))] {
                ch |= ui.selectable_value(&mut t.estilo_iconos, k.to_string(), n).changed();
            }
            ch
        });

        c |= self.iconos_apps(ui);
        let t = &mut self.cfg.barra_tareas;

        subtitulo(ui, crate::i18n::tr("ANIMACIONES"));
        ui.label(RichText::new(crate::i18n::tr("Prueba cada una pasando el mouse por el dock: el cambio se ve al instante. La velocidad se elige en Apariencia > Letra y efectos.")).small().color(tenue()));
        c |= fila(ui, crate::i18n::tr("Al pasar el mouse"), "", |ui| {
            let mut ch = false;
            let nombre = |k: &str| match k {
                "levantar" => crate::i18n::tr("Levantar"),
                "rebote" => crate::i18n::tr("Rebotar"),
                "brillo" => crate::i18n::tr("Brillo"),
                "ninguna" => crate::i18n::tr("Ninguna"),
                _ => crate::i18n::tr("Agrandar"),
            };
            egui::ComboBox::from_id_salt("dock_hover").selected_text(nombre(&t.animacion_hover)).width(200.0).show_ui(ui, |ui| {
                for k in ["agrandar", "levantar", "rebote", "brillo", "ninguna"] {
                    ch |= ui.selectable_value(&mut t.animacion_hover, k.to_string(), nombre(k)).changed();
                }
            });
            ch
        });
        if t.animacion_hover == "agrandar" {
            c |= fila(ui, crate::i18n::tr("Cuánto crecen"), "", |ui| {
                let mut p = ((t.aumento - 1.0) * 100.0).round() as u32;
                let r = deslizador(ui, &mut p, 10..=120, " %");
                if r {
                    t.aumento = 1.0 + p as f32 / 100.0;
                }
                r
            });
        }
        c |= fila(ui, crate::i18n::tr("Al abrir una app"), "", |ui| {
            let mut ch = false;
            let nombre = |k: &str| match k {
                "crecer" => crate::i18n::tr("Crecer"),
                "deslizar" => crate::i18n::tr("Subir desde abajo"),
                "aparecer" => crate::i18n::tr("Aparecer suave"),
                "ninguna" => crate::i18n::tr("Ninguna"),
                _ => crate::i18n::tr("Rebotar"),
            };
            egui::ComboBox::from_id_salt("dock_apertura").selected_text(nombre(&t.animacion_apertura)).width(200.0).show_ui(ui, |ui| {
                for k in ["rebote", "crecer", "deslizar", "aparecer", "ninguna"] {
                    ch |= ui.selectable_value(&mut t.animacion_apertura, k.to_string(), nombre(k)).changed();
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("Al minimizar una app"), "", |ui| {
            let mut ch = false;
            for (k, n) in [("ninguna", crate::i18n::tr("Ninguna")), ("achicar", crate::i18n::tr("Achicarse")), ("hundir", crate::i18n::tr("Hundirse"))] {
                ch |= ui.selectable_value(&mut t.animacion_minimizar, k.to_string(), n).changed();
            }
            ch
        });

        subtitulo(ui, crate::i18n::tr("TUS ÍCONOS DEL DOCK"));
        ui.label(RichText::new(crate::i18n::tr("Lo que está anclado, en orden. Los separadores dividen el dock en secciones. Las apps abiertas que no anclaste aparecen solas al final.")).small().color(tenue()));
        let mut quitar = None;
        let mut mover = None;
        let n = self.cfg.barra_tareas.anclados.len();
        for i in 0..n {
            let a = self.cfg.barra_tareas.anclados[i].clone();
            egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (ico, tipo) = match a.tipo.as_str() {
                        "separador" => ("chevron_abajo", crate::i18n::tr("Separador")),
                        "papelera" => ("basura", crate::i18n::tr("Papelera")),
                        "inicio" => ("casa", crate::i18n::tr("Botón Inicio")),
                        _ => ("ventana", crate::i18n::tr("App o acceso")),
                    };
                    if a.tipo == "inicio" {
                        let logo = |k: &str, t: f32| RichText::new(iconos::glifo("vantel", k).to_string()).family(FontFamily::Name("vantel".into())).size(t);
                        ui.label(logo(&a.icono, 18.0).color(verde()));
                        ui.label(RichText::new(tipo).strong().color(texto()));
                        let actual = iconos::LOGOS.iter().find(|l| l.0 == a.icono).map(|l| l.1).unwrap_or("Vantel");
                        egui::ComboBox::from_id_salt(("logo_dock", i)).selected_text(actual).width(170.0).show_ui(ui, |ui| {
                            for (k, n, _) in iconos::LOGOS.iter() {
                                let fila = ui.horizontal(|ui| {
                                    ui.label(logo(k, 16.0));
                                    ui.selectable_label(a.icono == *k, *n)
                                });
                                if fila.inner.clicked() {
                                    self.cfg.barra_tareas.anclados[i].icono = k.to_string();
                                    c = true;
                                }
                            }
                        });
                    } else {
                    ui.label(self.icono_txt(ico, 16.0).color(verde()));
                    }
                    if a.tipo == "app" {
                        let mut nombre = a.nombre.clone();
                        if ui.add(egui::TextEdit::singleline(&mut nombre).desired_width(200.0)).changed() {
                            self.cfg.barra_tareas.anclados[i].nombre = nombre;
                            c = true;
                        }
                        ui.label(RichText::new(&a.ruta).small().color(tenue()));
                    } else if a.tipo != "inicio" {
                        ui.label(RichText::new(tipo).strong().color(texto()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(crate::i18n::tr("Quitar")).clicked() {
                            quitar = Some(i);
                        }
                        if ui.add_enabled(i + 1 < n, egui::Button::new("→")).on_hover_text(crate::i18n::tr("Más a la derecha")).clicked() {
                            mover = Some((i, i + 1));
                        }
                        if ui.add_enabled(i > 0, egui::Button::new("←")).on_hover_text(crate::i18n::tr("Más a la izquierda")).clicked() {
                            mover = Some((i, i - 1));
                        }
                    });
                });
            });
        }
        let l = &mut self.cfg.barra_tareas.anclados;
        if let Some((a, b)) = mover {
            l.swap(a, b);
            c = true;
        }
        if let Some(i) = quitar {
            l.remove(i);
            c = true;
        }
        let hay_papelera = l.iter().any(|a| a.tipo == "papelera");
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::i18n::tr("+ Separador")).on_hover_text(crate::i18n::tr("Divide el dock en secciones")).clicked() {
                let p = if l.last().is_some_and(|a| a.tipo == "papelera") { l.len() - 1 } else { l.len() };
                l.insert(p, config::Anclado::separador());
                c = true;
            }
            if !l.iter().any(|a| a.tipo == "inicio") && ui.button(crate::i18n::tr("+ Botón Inicio")).clicked() {
                l.insert(0, config::Anclado::inicio());
                c = true;
            }
            if !hay_papelera && ui.button(crate::i18n::tr("+ Papelera de reciclaje")).clicked() {
                l.push(config::Anclado::papelera());
                c = true;
            }
        });
        let mut papelera = hay_papelera;
        if fila(ui, crate::i18n::tr("Mostrar la papelera"), crate::i18n::tr("Al final del dock, con opciones para abrirla y vaciarla."), |ui| interruptor(ui, &mut papelera)) {
            let l = &mut self.cfg.barra_tareas.anclados;
            if papelera {
                l.push(config::Anclado::papelera());
            } else {
                l.retain(|a| a.tipo != "papelera");
            }
            c = true;
        }

        subtitulo(ui, crate::i18n::tr("ANCLAR UNA APP ABIERTA"));
        if ui.button(crate::i18n::tr("Buscar apps abiertas")).clicked() || self.abiertas.is_empty() {
            let mut apps = crate::apps::Apps::default();
            apps.forzar();
            self.abiertas = apps.grupos.iter().filter_map(|g| g.ventanas.first().and_then(|h| crate::apps::destino(*h)).map(|d| (g.nombre.clone(), g.exe.clone(), d))).collect();
        }
        let anclados: Vec<String> = self.cfg.barra_tareas.anclados.iter().map(|a| a.clave.clone()).collect();
        let mut anclar = None;
        ui.horizontal_wrapped(|ui| {
            for (nombre, clave, destino) in &self.abiertas {
                if anclados.contains(clave) {
                    continue;
                }
                if ui.button(format!("+ {nombre}")).on_hover_text(destino.as_str()).clicked() {
                    anclar = Some(config::Anclado { tipo: "app".into(), nombre: nombre.clone(), ruta: destino.clone(), clave: clave.clone(), ..Default::default() });
                }
            }
        });
        subtitulo(ui, crate::i18n::tr("AGREGAR UN ACCESO DIRECTO"));
        ui.label(RichText::new(crate::i18n::tr("Una carpeta, un archivo, un programa o una página web. Ejemplo: C:\\Users\\tu_usuario\\Documents o https://capataz.cl")).small().color(tenue()));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.acceso_nombre).hint_text(crate::i18n::tr("Nombre")).desired_width(160.0));
            ui.add(egui::TextEdit::singleline(&mut self.acceso_ruta).hint_text(crate::i18n::tr("Ruta o dirección")).desired_width(300.0));
            if ui.add_enabled(!self.acceso_ruta.trim().is_empty(), egui::Button::new(crate::i18n::tr("Agregar"))).clicked() {
                let ruta = self.acceso_ruta.trim().to_string();
                let nombre = if self.acceso_nombre.trim().is_empty() { ruta.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(&ruta).to_string() } else { self.acceso_nombre.trim().to_string() };
                let clave = if ruta.to_lowercase().ends_with(".exe") { ruta.to_lowercase() } else { String::new() };
                anclar = Some(config::Anclado { tipo: "app".into(), nombre, ruta, clave, ..Default::default() });
                self.acceso_ruta.clear();
                self.acceso_nombre.clear();
            }
        });
        if let Some(a) = anclar {
            let l = &mut self.cfg.barra_tareas.anclados;
            let p = if l.last().is_some_and(|x| x.tipo == "papelera") { l.len() - 1 } else { l.len() };
            l.insert(p, a);
            c = true;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(crate::i18n::tr("Próximamente: dock a la izquierda o a la derecha, ocultarse solo e íconos de la bandeja del sistema. El tema, la letra y la velocidad de las animaciones se eligen en General. Los íconos del dock son aparte de los de la barra superior.")).small().color(tenue()));
        c
    }

    /// Elegir el icono de cada app del dock: original, otro del mismo programa, un simbolo de
    /// Vantel o una imagen propia.
    fn iconos_apps(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        subtitulo(ui, crate::i18n::tr("ÍCONOS DE LAS APPS"));
        ui.label(RichText::new(crate::i18n::tr("Cambia el ícono de cualquier app del dock. También puedes hacerlo con clic derecho sobre la app > Cambiar ícono.")).small().color(tenue()));
        if self.abiertas.is_empty() {
            let mut apps = crate::apps::Apps::default();
            apps.forzar();
            self.abiertas = apps.grupos.iter().filter_map(|g| g.ventanas.first().and_then(|h| crate::apps::destino(*h)).map(|d| (g.nombre.clone(), g.exe.clone(), d))).collect();
        }
        // Lo anclado al dock y lo abierto, sin repetir: (nombre, clave del icono, programa).
        let mut lista: Vec<(String, String, String)> = Vec::new();
        for a in self.cfg.barra_tareas.anclados.iter().filter(|a| a.tipo == "app") {
            let clave = crate::dock::clave_icono(&a.clave, &a.ruta);
            let exe = if a.clave.ends_with(".exe") { a.clave.clone() } else { a.ruta.clone() };
            if !lista.iter().any(|x| x.1 == clave) {
                lista.push((a.nombre.clone(), clave, exe));
            }
        }
        for (nombre, clave, _) in &self.abiertas {
            if !lista.iter().any(|x| &x.1 == clave) {
                lista.push((nombre.clone(), clave.clone(), clave.clone()));
            }
        }
        if let Some(f) = &self.app_foco {
            // La app pedida desde el dock va primero.
            if let Some(i) = lista.iter().position(|x| &x.1 == f) {
                let x = lista.remove(i);
                lista.insert(0, x);
            }
        }
        let estilo = self.cfg.iconos.estilo.clone();
        for (nombre, clave, exe) in lista {
            let actual = self.cfg.barra_tareas.iconos_apps.get(&clave).cloned().unwrap_or_default();
            let descripcion = if actual.is_empty() {
                crate::i18n::tr("Original").to_string()
            } else if let Some(r) = actual.strip_prefix("archivo:") {
                crate::i18n::fmt("Imagen: {}", &[&r.rsplit(['\\', '/']).next().unwrap_or(r)])
            } else if let Some(r) = actual.strip_prefix("exe:") {
                crate::i18n::fmt("Ícono {} del programa", &[&(r.rsplit_once('|').and_then(|x| x.1.parse::<i32>().ok()).unwrap_or(0) + 1)])
            } else if let Some(r) = actual.strip_prefix("glifo:") {
                let k = r.split_once(':').map(|x| x.1).unwrap_or("");
                crate::i18n::fmt("Símbolo: {}", &[&iconos::CLAVES.iter().find(|x| x.0 == k).map(|x| crate::i18n::tr(x.1)).unwrap_or(k)])
            } else {
                actual.clone()
            };
            let foco = self.app_foco.as_deref() == Some(clave.as_str());
            let mut nuevo: Option<String> = None;
            egui::Frame::new()
                .fill(tarjeta())
                .stroke(Stroke::new(if foco { 2.0 } else { 1.0 }, if foco { verde() } else { borde() }))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&nombre).strong().color(texto()));
                            ui.label(RichText::new(&descripcion).small().color(tenue()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(crate::i18n::tr("Imagen propia…")).on_hover_text(crate::i18n::tr("Un archivo PNG, JPG o ICO de tu equipo")).clicked() {
                                if let Some(r) = elegir_imagen() {
                                    nuevo = Some(format!("archivo:{r}"));
                                }
                            }
                            ui.menu_button(crate::i18n::tr("Símbolo ▾"), |ui| {
                                ui.label(RichText::new(crate::i18n::tr("Un símbolo de Vantel, en el color del tema")).small().color(tenue()));
                                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                    egui::Grid::new(("simbolos", &clave)).spacing(egui::vec2(4.0, 4.0)).show(ui, |ui| {
                                        for (i, (k, n)) in iconos::CLAVES.iter().enumerate() {
                                            let t = RichText::new(iconos::glifo(&estilo, k).to_string()).family(FontFamily::Name(iconos::estilo(&estilo).id.into())).size(20.0);
                                            if ui.add(egui::Button::new(t).min_size(egui::vec2(38.0, 38.0))).on_hover_text(crate::i18n::tr(n)).clicked() {
                                                nuevo = Some(format!("glifo:{estilo}:{k}"));
                                                ui.close();
                                            }
                                            if i % 8 == 7 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                                });
                            });
                            // Otros iconos que trae el mismo programa.
                            let cuantos = cantidad_iconos(&exe);
                            if cuantos > 1 {
                                ui.menu_button(crate::i18n::tr("Del programa ▾"), |ui| {
                                    for i in 0..cuantos.min(30) {
                                        if ui.button(crate::i18n::fmt("Ícono {}", &[&(i + 1)])).clicked() {
                                            nuevo = Some(format!("exe:{exe}|{i}"));
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            if !actual.is_empty() && ui.button(crate::i18n::tr("Original")).clicked() {
                                nuevo = Some(String::new());
                            }
                        });
                    });
                });
            if let Some(n) = nuevo {
                if n.is_empty() {
                    self.cfg.barra_tareas.iconos_apps.remove(&clave);
                } else {
                    self.cfg.barra_tareas.iconos_apps.insert(clave.clone(), n);
                }
                c = true;
            }
        }
        c
    }

    fn energia(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Plan de energía"), crate::i18n::tr("Elige qué planes aparecen al tocar el widget Plan de energía. Si no marcas ninguno, se muestran todos."));
        if self.planes.is_empty() {
            aviso(ui, crate::i18n::tr("No se encontraron planes de energía en este equipo."));
            return false;
        }
        let planes = self.planes.clone();
        for p in planes {
            let mut on = self.cfg.energia.planes.contains(&p);
            if fila(ui, &p, "", |ui| interruptor(ui, &mut on)) {
                if on {
                    self.cfg.energia.planes.push(p.clone());
                } else {
                    self.cfg.energia.planes.retain(|x| x != &p);
                }
                c = true;
            }
        }
        c
    }

    fn texto(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        let propio = crate::tema::colores_propios(crate::tema::por_id(&self.cfg.barra.estilo).id);
        let fuentes = &self.fuentes;
        let filtro = &mut self.filtro;
        let b = &mut self.cfg.barra;
        c |= fila(ui, crate::i18n::tr("Tipo de letra"), "", |ui| {
            let mut ch = false;
            egui::ComboBox::from_id_salt("fuente").width(260.0).height(320.0).selected_text(b.fuente.clone()).show_ui(ui, |ui| {
                ui.add(egui::TextEdit::singleline(filtro).hint_text(crate::i18n::tr("Buscar letra")));
                let f = filtro.to_lowercase();
                for nombre in fuentes.iter().filter(|n| f.is_empty() || n.to_lowercase().contains(&f)) {
                    if ui.selectable_label(&b.fuente == nombre, nombre.as_str()).clicked() {
                        b.fuente = nombre.clone();
                        ch = true;
                    }
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("Tamaño de letra"), "", |ui| {
            let mut t = b.tamano_fuente.round() as u32;
            let ch = deslizador(ui, &mut t, 9..=24, " pt");
            if ch {
                b.tamano_fuente = t as f32;
            }
            ch
        });
        if propio {
            c |= fila(ui, crate::i18n::tr("Color de la letra"), "", |ui| {
                let mut rgb = a_rgb(&b.color_texto);
                let r = ui.color_edit_button_srgb(&mut rgb).changed();
                if r {
                    b.color_texto = a_hex(rgb);
                }
                r
            });
        }
        c
    }

    #[allow(dead_code)]
    fn reloj(&mut self, ui: &mut egui::Ui) -> bool {
        let r = &mut self.cfg.reloj;
        let mut c = false;
        ui.heading(crate::i18n::tr("Reloj"));
        ui.add_space(4.0);
        c |= fila(ui, crate::i18n::tr("Mostrar reloj"), "", |ui| interruptor(ui, &mut r.activo));
        c |= fila(ui, crate::i18n::tr("Formato de hora"), "", |ui| {
            let a = ui.selectable_value(&mut r.formato_24h, true, crate::i18n::tr("24 horas")).changed();
            let b = ui.selectable_value(&mut r.formato_24h, false, crate::i18n::tr("12 horas (a. m. / p. m.)")).changed();
            a || b
        });
        c |= fila(ui, crate::i18n::tr("Mostrar segundos"), "", |ui| interruptor(ui, &mut r.mostrar_segundos));
        c
    }

    /// Logo de Vantel en Configurar: el mismo icono de Inicio de la barra, con el estilo de iconos y el color del tema activos.
    fn logo_inicio(&self, tam: f32) -> RichText {
        let w = self.cfg.widgets.iter().find(|w| w.id == "inicio");
        let (clave, estilo) = match w {
            Some(w) => (w.icono.clone(), if w.estilo_icono.is_empty() { self.cfg.iconos.estilo.clone() } else { w.estilo_icono.clone() }),
            None => ("logo_vantel".to_string(), self.cfg.iconos.estilo.clone()),
        };
        let estilo = iconos::familia(&estilo, &clave).to_string();
        RichText::new(iconos::glifo(&estilo, &clave).to_string()).family(FontFamily::Name(iconos::estilo(&estilo).id.into())).size(tam).color(verde())
    }

    fn icono_txt(&self, clave: &str, tam: f32) -> RichText {
        let e = &self.cfg.iconos.estilo;
        RichText::new(iconos::glifo(e, clave).to_string()).family(FontFamily::Name(iconos::estilo(e).id.into())).size(tam)
    }

    /// Selector de icono: solo los iconos que representan a este widget, en todos los estilos.
    fn selector_icono(&self, ui: &mut egui::Ui, i: usize, id: &str, icono: &mut String, estilo: &mut String) {
        let est = if estilo.is_empty() { self.cfg.iconos.estilo.clone() } else { estilo.clone() };
        let est = iconos::familia(&est, icono).to_string();
        let actual = RichText::new(iconos::glifo(&est, icono).to_string()).family(FontFamily::Name(iconos::estilo(&est).id.into())).size(17.0);
        ui.menu_button(actual, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Elige el ícono")).strong());
            ui.label(RichText::new(crate::i18n::tr("Cada columna es un estilo distinto.")).small().color(tenue()));
            ui.add_space(4.0);
            egui::Grid::new(("grid", i)).spacing(egui::vec2(4.0, 4.0)).show(ui, |ui| {
                for k in config::iconos_de(id) {
                    for e in iconos::ESTILOS.iter().filter(|e| !k.starts_with("logo_") || e.id == "vantel") {
                        let t = RichText::new(iconos::glifo(e.id, k).to_string()).family(FontFamily::Name(e.id.into())).size(20.0);
                        let sel = icono == k && est == e.id;
                        let b = egui::Button::new(t).min_size(egui::vec2(40.0, 40.0)).selected(sel);
                        if ui.add(b).on_hover_text(format!("{} · {}", iconos::CLAVES.iter().map(|c| (c.0, c.1)).chain(iconos::LOGOS.iter().map(|l| (l.0, l.1))).find(|c| c.0 == *k).map(|c| crate::i18n::tr(c.1)).unwrap_or(""), e.nombre)).clicked() {
                            *icono = k.to_string();
                            *estilo = e.id.to_string();
                            ui.close();
                        }
                    }
                    ui.end_row();
                }
            });
        })
        .response
        .on_hover_text(crate::i18n::tr("Cambiar ícono"));
    }

    /// Dibujo simple de la barra con los iconos de cada zona, para ver el orden de un vistazo.
    fn mapa_barra(&self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 40.0), egui::Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, CornerRadius::same(10), mezcla(fondo(), texto(), 0.08));
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, borde()), egui::StrokeKind::Inside);
        let est = self.cfg.iconos.estilo.clone();
        let glifos = |zona: &str| -> Vec<(String, String)> {
            self.cfg
                .widgets
                .iter()
                .filter(|w| w.activo && w.zona == zona)
                .map(|w| {
                    let e = if w.estilo_icono.is_empty() { est.clone() } else { w.estilo_icono.clone() };
                    let e = iconos::familia(&e, &w.icono).to_string();
                    (iconos::glifo(&e, &w.icono).to_string(), iconos::estilo(&e).id.to_string())
                })
                .collect()
        };
        let paso = 28.0;
        let cy = r.center().y;
        let dibujar = |x: f32, gf: &(String, String)| {
            p.text(egui::pos2(x, cy), egui::Align2::CENTER_CENTER, &gf.0, egui::FontId::new(16.0, FontFamily::Name(gf.1.as_str().into())), texto());
        };
        for (k, g) in glifos("izquierda").iter().enumerate() {
            dibujar(r.left() + 20.0 + k as f32 * paso, g);
        }
        let centro = glifos("centro");
        let x0 = r.center().x - centro.len().saturating_sub(1) as f32 * paso / 2.0;
        for (k, g) in centro.iter().enumerate() {
            dibujar(x0 + k as f32 * paso, g);
        }
        let derecha = glifos("derecha");
        let n = derecha.len();
        for (k, g) in derecha.iter().enumerate() {
            dibujar(r.right() - 20.0 - (n - 1 - k) as f32 * paso, g);
        }
    }

    fn widgets(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Widgets de la barra superior"), crate::i18n::tr("Los widgets son lo que ves en la barra: el reloj, el volumen, la batería y más. La barra tiene tres partes: izquierda, centro y derecha."));
        ui.label(RichText::new(crate::i18n::tr("Así se ve el orden de tu barra ahora:")).small().color(tenue()));
        self.mapa_barra(ui);
        ui.add_space(12.0);

        enum Accion {
            Antes(usize),
            Despues(usize),
            Quitar(usize),
            Mover(usize, String),
        }
        let mut accion: Option<Accion> = None;
        let mut agregar_en: Option<&str> = None;

        for (zona, titulo, ayuda) in [
            ("izquierda", crate::i18n::tr("Izquierda"), crate::i18n::tr("Junto al borde izquierdo de la pantalla.")),
            ("centro", crate::i18n::tr("Centro"), crate::i18n::tr("En el medio de la barra.")),
            ("derecha", crate::i18n::tr("Derecha"), crate::i18n::tr("Junto al borde derecho de la pantalla.")),
            ("flecha", crate::i18n::tr("Íconos ocultos"), crate::i18n::tr("Se abren al tocar la flecha al final de la barra, como los íconos ocultos de Windows. Útil para lo que no usas siempre.")),
        ] {
            let indices: Vec<usize> = (0..self.cfg.widgets.len()).filter(|&i| self.cfg.widgets[i].activo && self.cfg.widgets[i].zona == zona).collect();
            egui::Frame::new()
                .fill(mezcla(fondo(), texto(), 0.03))
                .stroke(Stroke::new(1.0, borde()))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(titulo).strong().color(verde()));
                            ui.label(RichText::new(ayuda).small().color(tenue()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("+ Agregar widget")).strong().color(fondo())).fill(verde())).on_hover_text(crate::i18n::fmt("Elegir un widget para {}", &[&nombre_zona(zona).to_lowercase()])).clicked() {
                                agregar_en = Some(zona);
                            }
                        });
                    });
                    if indices.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Todavía no hay widgets aquí.")).small().color(tenue()));
                        return;
                    }
                    for (pos, &i) in indices.iter().enumerate() {
                        let w = self.cfg.widgets[i].clone();
                        let mut nuevo = w.clone();
                        let mut rel = self.cfg.reloj.clone();
                        egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if nuevo.mostrar_icono {
                                    self.selector_icono(ui, i, &w.id, &mut nuevo.icono, &mut nuevo.estilo_icono);
                                } else {
                                    ui.label(self.icono_txt(&w.icono, 17.0).color(tenue()));
                                }
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(config::nombre_widget(&w.id)).strong().color(texto()));
                                    let d = config::descripcion_widget(&w.id);
                                    if !d.is_empty() {
                                        ui.label(RichText::new(d).small().color(tenue()));
                                    }
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(crate::i18n::tr("Quitar")).on_hover_text(crate::i18n::tr("Saca este widget de la barra. Puedes volver a agregarlo cuando quieras.")).clicked() {
                                        accion = Some(Accion::Quitar(i));
                                    }
                                    if ui.add_enabled(pos + 1 < indices.len(), egui::Button::new("→")).on_hover_text(crate::i18n::tr("Mover a la derecha")).clicked() {
                                        accion = Some(Accion::Despues(i));
                                    }
                                    if ui.add_enabled(pos > 0, egui::Button::new("←")).on_hover_text(crate::i18n::tr("Mover a la izquierda")).clicked() {
                                        accion = Some(Accion::Antes(i));
                                    }
                                });
                            });
                            egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Personalizar")).small().color(tenue())).id_salt(("personalizar", w.id.as_str())).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(crate::i18n::tr("Mostrar:")).small().color(tenue()));
                                    ui.checkbox(&mut nuevo.mostrar_icono, crate::i18n::tr("Ícono"));
                                    ui.checkbox(&mut nuevo.mostrar_texto, crate::i18n::tr("Texto"));
                                });
                                if !nuevo.mostrar_icono && !nuevo.mostrar_texto && w.id != "visualizador" {
                                    ui.label(RichText::new(crate::i18n::tr("Sin ícono ni texto, este widget no se verá en la barra.")).small().color(Color32::from_rgb(240, 160, 90)));
                                }
                                if nuevo.mostrar_icono {
                                    ui.label(RichText::new(crate::i18n::tr("Para cambiar el dibujo del ícono, tócalo.")).small().color(tenue()));
                                }
                                let fs = config::formatos(&w.id);
                                if nuevo.mostrar_texto && fs.len() > 1 {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(crate::i18n::tr("El texto muestra:")).small().color(tenue()));
                                        for (k, n) in fs {
                                            ui.selectable_value(&mut nuevo.formato, k.to_string(), crate::i18n::tr(n));
                                        }
                                    });
                                }
                                if w.id == "reloj" {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(crate::i18n::tr("Hora:")).small().color(tenue()));
                                        ui.selectable_value(&mut rel.formato_24h, false, "12 h (a. m./p. m.)");
                                        ui.selectable_value(&mut rel.formato_24h, true, "24 h");
                                        ui.add_space(8.0);
                                        ui.checkbox(&mut rel.mostrar_segundos, crate::i18n::tr("Segundos"));
                                        ui.checkbox(&mut rel.dia_semana, crate::i18n::tr("Día de la semana"));
                                        ui.checkbox(&mut rel.fecha, crate::i18n::tr("Día y mes"));
                                        ui.checkbox(&mut rel.anio, crate::i18n::tr("Año"));
                                    });
                                }
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(crate::i18n::tr("Llevar a:")).small().color(tenue()));
                                    for z in ["izquierda", "centro", "derecha", "flecha"] {
                                        if z != w.zona && ui.button(nombre_zona(z)).clicked() {
                                            accion = Some(Accion::Mover(i, z.to_string()));
                                        }
                                    }
                                });
                            });
                        });
                        if nuevo != w {
                            self.cfg.widgets[i] = nuevo;
                            c = true;
                        }
                        if rel.formato_24h != self.cfg.reloj.formato_24h
                            || rel.mostrar_segundos != self.cfg.reloj.mostrar_segundos
                            || rel.dia_semana != self.cfg.reloj.dia_semana
                            || rel.fecha != self.cfg.reloj.fecha
                            || rel.anio != self.cfg.reloj.anio
                        {
                            self.cfg.reloj = rel;
                            c = true;
                        }
                    }
                });
            ui.add_space(8.0);
        }

        if let Some(z) = agregar_en {
            self.agregando = Some(z.to_string());
            self.buscar_widget.clear();
        }
        if let Some(a) = accion {
            let ws = &mut self.cfg.widgets;
            let misma_zona = |ws: &Vec<config::Widget>, i: usize, dir: i32| -> Option<usize> {
                let z = &ws[i].zona;
                if dir < 0 {
                    (0..i).rev().find(|&j| ws[j].activo && &ws[j].zona == z)
                } else {
                    (i + 1..ws.len()).find(|&j| ws[j].activo && &ws[j].zona == z)
                }
            };
            match a {
                Accion::Antes(i) => {
                    if let Some(j) = misma_zona(ws, i, -1) {
                        ws.swap(i, j);
                    }
                }
                Accion::Despues(i) => {
                    if let Some(j) = misma_zona(ws, i, 1) {
                        ws.swap(i, j);
                    }
                }
                Accion::Quitar(i) => ws[i].activo = false,
                Accion::Mover(i, z) => {
                    let mut w = ws.remove(i);
                    w.activo = true;
                    w.zona = z;
                    ws.push(w);
                }
            }
            c = true;
        }
        c
    }

    /// Ventana para elegir un widget, ordenados por grupos y con buscador.
    fn galeria(&mut self, ctx: &egui::Context) -> bool {
        let Some(zona) = self.agregando.clone() else { return false };
        let mut cerrar = false;
        let mut elegido: Option<usize> = None;
        // Ventana modal: oscurece el fondo, va centrada y tiene ancho fijo (antes crecia hacia el
        // costado y se salia de la pantalla).
        const ANCHO: f32 = 700.0;
        const COLS: usize = 3;
        let marco = egui::Frame::new().fill(fondo()).stroke(Stroke::new(1.0, borde())).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(22));
        let resp = egui::Modal::new(egui::Id::NULL.with("galeria_widgets")).frame(marco).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
            ui.set_width(ANCHO);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Agregar un widget")).size(22.0).strong().color(texto()));
                    ui.label(RichText::new(crate::i18n::fmt("Va a la parte {} de la barra. Si ya está en otra parte, se mueve aquí.", &[&nombre_zona(&zona).to_lowercase()])).color(tenue()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(crate::i18n::tr("Cerrar")).clicked() {
                        cerrar = true;
                    }
                });
            });
            ui.add_space(10.0);
            ui.add(egui::TextEdit::singleline(&mut self.buscar_widget).hint_text(crate::i18n::tr("Buscar, por ejemplo: batería")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 8)));
            ui.add_space(10.0);
            let filtro = self.buscar_widget.trim().to_lowercase();
            let mut hay = false;
            egui::ScrollArea::vertical().max_height(470.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(ANCHO);
                let espacio = 10.0;
                let ancho_tarjeta = (ANCHO - espacio * (COLS as f32 - 1.0)) / COLS as f32 - 1.0;
                for (grupo, ids) in config::CATEGORIAS.iter() {
                    let grupo = &crate::i18n::tr(grupo);
                    let visibles: Vec<usize> = ids
                        .iter()
                        .filter(|id| filtro.is_empty() || config::nombre_widget(id).to_lowercase().contains(&filtro) || config::descripcion_widget(id).to_lowercase().contains(&filtro))
                        .filter_map(|id| self.cfg.widgets.iter().position(|w| w.id == *id))
                        .collect();
                    if visibles.is_empty() {
                        continue;
                    }
                    hay = true;
                    ui.label(RichText::new(grupo.to_uppercase()).small().strong().color(tenue()));
                    ui.add_space(2.0);
                    for fila in visibles.chunks(COLS) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = espacio;
                            for &i in fila {
                                let w = &self.cfg.widgets[i];
                                let ya = w.activo && w.zona == zona;
                                egui::Frame::new()
                                    .fill(tarjeta())
                                    .stroke(Stroke::new(1.0, if ya { verde() } else { borde() }))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        // Todas las tarjetas del mismo tamano. El contenido va en
                                        // columna (la fila de tarjetas es horizontal y si no se
                                        // ponia todo de lado, letra por letra).
                                        ui.set_width(ancho_tarjeta - 24.0);
                                        ui.set_height(128.0);
                                        ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(self.icono_txt(&w.icono, 22.0).color(verde()));
                                            ui.add(egui::Label::new(RichText::new(config::nombre_widget(&w.id)).strong().color(texto())).wrap());
                                        });
                                        ui.add(egui::Label::new(RichText::new(config::descripcion_widget(&w.id)).small().color(tenue())).wrap());
                                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                            if ya {
                                                ui.label(RichText::new(crate::i18n::tr("✓ Ya está aquí")).small().strong().color(verde()));
                                            } else {
                                                let txt = if w.activo { crate::i18n::fmt("Mover aquí (está en {})", &[&nombre_zona(&w.zona)]) } else { crate::i18n::tr("Agregar").to_string() };
                                                if ui.add(egui::Button::new(RichText::new(txt).strong().color(fondo())).fill(verde()).corner_radius(CornerRadius::same(8))).clicked() {
                                                    elegido = Some(i);
                                                }
                                            }
                                        });
                                        });
                                    });
                            }
                        });
                        ui.add_space(espacio);
                    }
                    ui.add_space(6.0);
                }
                if !hay {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new(crate::i18n::tr("No hay widgets con ese nombre.")).color(tenue())));
                }
            });
        });
        if resp.should_close() {
            cerrar = true;
        }
        let mut c = false;
        if let Some(i) = elegido {
            let mut w = self.cfg.widgets.remove(i);
            w.activo = true;
            w.zona = zona;
            self.cfg.widgets.push(w);
            cerrar = true;
            c = true;
        }
        if cerrar {
            self.agregando = None;
        }
        c
    }

    fn iconos(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        // Estilo de todos los iconos de la barra, con una muestra de cada uno.
        ui.label(RichText::new(crate::i18n::tr("Toca un estilo para usarlo en toda la barra superior. Después puedes cambiar un ícono puntual tocándolo en Widgets.")).small().color(tenue()));
        subtitulo(ui, crate::i18n::tr("ESTILO"));
        let muestra = ["wifi", "volumen", "bateria", "reloj", "cpu", "musica", "ajustes", "carpeta"];
        let actual = self.cfg.iconos.estilo.clone();
        let mut elegido: Option<&'static str> = None;
        for fila_e in iconos::ESTILOS.iter().filter(|e| e.id != "vantel").collect::<Vec<_>>().chunks(2) {
            ui.horizontal_top(|ui| {
                for e in fila_e {
                    let sel = actual == e.id;
                    let ancho = (ui.available_width() - 10.0) / 2.0;
                    let r = egui::Frame::new()
                        .fill(tarjeta())
                        .stroke(Stroke::new(if sel { 2.0 } else { 1.0 }, if sel { verde() } else { borde() }))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ancho - 28.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(e.nombre).strong().color(texto()));
                                    if sel {
                                        ui.label(RichText::new(crate::i18n::tr("En uso")).small().strong().color(verde()));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    for k in muestra {
                                        ui.label(RichText::new(iconos::glifo(e.id, k).to_string()).family(FontFamily::Name(e.id.into())).size(22.0).color(if sel { verde() } else { texto() }));
                                    }
                                });
                            });
                        })
                        .response;
                    if !sel && r.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        elegido = Some(e.id);
                    }
                }
            });
            ui.add_space(6.0);
        }
        if let Some(id) = elegido {
            self.cfg.iconos.estilo = id.to_string();
            // Los iconos elegidos a mano en otro estilo pasan al nuevo (salvo los logos).
            for w in self.cfg.widgets.iter_mut() {
                if !w.icono.starts_with("logo_") {
                    w.estilo_icono.clear();
                }
            }
            c = true;
        }
        ui.add_space(6.0);
        subtitulo(ui, crate::i18n::tr("TAMAÑO Y COLOR"));
        let ic = &mut self.cfg.iconos;
        c |= fila(ui, crate::i18n::tr("Tamaño de los íconos"), "", |ui| {
            let mut t = ic.tamano.round() as u32;
            let ch = deslizador(ui, &mut t, 10..=32, " px");
            if ch {
                ic.tamano = t as f32;
            }
            ch
        });
        c |= fila(ui, crate::i18n::tr("Color de los íconos"), "", |ui| {
            let mut ch = false;
            for (v, n) in [("blanco", crate::i18n::tr("Como el texto")), ("solido", crate::i18n::tr("Un color")), ("consumo", crate::i18n::tr("Según consumo"))] {
                ch |= ui.selectable_value(&mut ic.modo_color, v.to_string(), n).changed();
            }
            ch
        });
        match ic.modo_color.as_str() {
            "solido" => {
                c |= fila(ui, crate::i18n::tr("Elige el color"), crate::i18n::tr("Se aplica a todos los íconos por igual."), |ui| {
                    let mut rgb = a_rgb(&ic.color);
                    let r = ui.color_edit_button_srgb(&mut rgb).changed();
                    if r {
                        ic.color = a_hex(rgb);
                    }
                    r
                });
                // Misma inversion que la barra: muestra transparencia, guarda opacidad.
                c |= fila(ui, crate::i18n::tr("Transparencia de los íconos"), "", |ui| {
                    let mut p = ((1.0 - ic.opacidad) * 100.0).round() as u32;
                    let r = deslizador(ui, &mut p, 0..=90, " %");
                    if r {
                        ic.opacidad = (100 - p) as f32 / 100.0;
                    }
                    r
                });
            }
            "consumo" => {
                aviso(ui, crate::i18n::tr("Los íconos cambian de color según cuánto se usa cada cosa: verde bajo 50 %, amarillo hasta 75 %, naranjo hasta 90 % y rojo sobre eso."));
            }
            _ => {}
        }
        c
    }

    fn clima(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Clima"), crate::i18n::tr("Datos de Open-Meteo. Se actualizan cada 15 minutos."));
        ui.add_space(4.0);
        let cl = &mut self.cfg.clima;
        c |= fila(ui, crate::i18n::tr("Ubicación automática"), crate::i18n::tr("Estima tu ciudad con tu dirección IP (ip-api.com)."), |ui| interruptor(ui, &mut cl.automatico));
        if !cl.automatico {
            let actual = if cl.ciudad.is_empty() { crate::i18n::tr("Ninguna todavía").to_string() } else { cl.ciudad.clone() };
            fila(ui, crate::i18n::tr("Ciudad elegida"), &actual, |_| false);
            let mut buscar = false;
            egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.busqueda).hint_text(crate::i18n::tr("Escribe una ciudad")).desired_width(320.0));
                    if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button(crate::i18n::tr("Buscar")).clicked() {
                        buscar = true;
                    }
                });
                for (n, lat, lon) in self.resultados.clone() {
                    if ui.selectable_label(false, &n).clicked() {
                        let cl = &mut self.cfg.clima;
                        cl.ciudad = n.clone();
                        cl.latitud = lat;
                        cl.longitud = lon;
                        self.resultados.clear();
                        c = true;
                    }
                }
                if self.buscado && self.resultados.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("Sin resultados.")).small().color(tenue()));
                }
            });
            if buscar && !self.busqueda.trim().is_empty() {
                self.resultados = crate::clima::buscar_ciudades(self.busqueda.trim());
                self.buscado = true;
            }
        }
        c
    }

    fn fondos(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Fondo de escritorio"), crate::i18n::tr("Vantel dibuja su propio fondo detrás de tus íconos: un estilo animado, tu imagen, tu video o una carpeta que va cambiando. Si cierras Vantel, vuelve el fondo normal de Windows."));
        // Las vistas previas se mueven: se vuelve a dibujar unas 30 veces por segundo mientras se ve esta pagina.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        c |= fila(ui, crate::i18n::tr("Menú de Vantel al hacer clic derecho en el escritorio"), crate::i18n::tr("En el espacio vacío del escritorio sale un menú de Vantel con el estilo de tu tema: ver, ordenar, nuevo, pegar y accesos rápidos. Sobre un ícono sigue saliendo el de Windows, y «Mostrar más opciones» abre el menú completo de Windows."), |ui| interruptor(ui, &mut self.cfg.fondos.menu_propio));
        let t = ui.input(|i| i.time) as f32;

        // Encendido y vista previa grande.
        let activo_antes = self.cfg.fondos.activo;
        egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let f = &mut self.cfg.fondos;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Usar el fondo de Vantel")).strong().size(15.0).color(texto()));
                    ui.label(RichText::new(if f.activo { crate::i18n::tr("Encendido: lo que ves abajo es lo que tienes en el escritorio.") } else { crate::i18n::tr("Apagado: tienes el fondo normal de Windows.") }).small().color(tenue()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    c |= interruptor(ui, &mut f.activo);
                });
            });
            ui.add_space(10.0);
            let ancho = ui.available_width();
            let (r, _) = ui.allocate_exact_size(egui::vec2(ancho, (ancho * 9.0 / 16.0).min(300.0)), egui::Sense::hover());
            vista_fondo(ui.painter(), r, f, t, true);
            if !f.activo {
                ui.painter().rect_filled(r, CornerRadius::same(10), Color32::from_black_alpha(150));
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::i18n::tr("Vista previa (enciéndelo para usarlo)"), egui::FontId::proportional(14.0), Color32::WHITE);
            }
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::tr("Vista previa en vivo. El desenfoque se ve de verdad solo en el escritorio.")).small().color(tenue()));
            ui.add_space(6.0);
            c |= fila(ui, crate::i18n::tr("Ocultar íconos del escritorio"), crate::i18n::tr("Para un escritorio limpio. Vuelven al apagarlo o al cerrar Vantel."), |ui| interruptor(ui, &mut f.ocultar_iconos));
        });
        let _ = activo_antes;
        ui.add_space(14.0);

        // Paso 1: que tipo de fondo.
        paso(ui, "1", crate::i18n::tr("¿Qué quieres de fondo?"), crate::i18n::tr("Elige uno. Siempre puedes cambiarlo."));
        // Las tarjetas se reparten el ancho disponible (en pantalla completa se agrandan).
        let ancho_tarjeta = ((ui.available_width() - 3.0 * 12.0) / 4.0 - 26.0).max(150.0);
        let iconos_tipo: Vec<RichText> = ["estrella", "imagen", "video", "carpeta"].iter().map(|k| self.icono_txt(k, 16.0)).collect();
        let f = &mut self.cfg.fondos;
        ui.horizontal_wrapped(|ui| {
            for (j, (k, _ic, n, d)) in [
                ("generado", "estrella", crate::i18n::tr("Estilo animado"), crate::i18n::tr("Formas en movimiento hechas por Vantel")),
                ("imagen", "imagen", crate::i18n::tr("Mi imagen"), crate::i18n::tr("Una foto o imagen tuya")),
                ("video", "video", crate::i18n::tr("Mi video"), crate::i18n::tr("Un video en bucle, sin sonido")),
                ("carpeta", "carpeta", crate::i18n::tr("Una carpeta"), crate::i18n::tr("Va cambiando entre tus imágenes y videos")),
            ]
            .into_iter()
            .enumerate()
            {
                let sel = f.tipo == k;
                let r = egui::Frame::new()
                    .fill(mezcla(tarjeta(), verde(), if sel { 0.14 } else { 0.0 }))
                    .stroke(Stroke::new(if sel { 1.5 } else { 1.0 }, if sel { verde() } else { borde() }))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ancho_tarjeta);
                        ui.set_height(64.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(iconos_tipo[j].clone().color(if sel { verde() } else { tenue() }));
                                ui.label(RichText::new(n).strong().color(texto()));
                            });
                            ui.label(RichText::new(d).small().color(tenue()));
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() && !sel {
                    f.tipo = k.to_string();
                    if k == "generado" {
                        // Vuelve al estilo animado que tenia elegido.
                        let e = if f.estilo.is_empty() { "vantel".to_string() } else { f.estilo.clone() };
                        crate::fondo_vivo::aplicar_estilo(f, &e);
                    } else {
                        // Imagen, video o carpeta se ven tal cual; las formas encima se suman a proposito.
                        f.animacion = "ninguna".into();
                        f.desenfoque = 0.0;
                        f.oscuridad = 0.0;
                    }
                    c = true;
                }
            }
        });
        ui.add_space(14.0);

        // Paso 2: depende del tipo.
        match f.tipo.as_str() {
            "generado" => {
                // Modo captura: VANTEL_CAPTURA_FONDOS=1 baja el scroll hasta la galeria (capturas).
                let captura_fondos = std::env::var_os("VANTEL_CAPTURA_FONDOS").is_some();
                let alcance_estilos = ui.scope(|ui| {
                paso(ui, "2", crate::i18n::tr("Elige un estilo"), crate::i18n::tr("Un clic y queda puesto. Después puedes ajustar los colores y el movimiento."));
                let mut elegido = None;
                // Tantas columnas como quepan; cada miniatura crece para llenar el ancho.
                let disponible = ui.available_width();
                let columnas = ((disponible + 12.0) / 172.0).floor().clamp(2.0, 6.0) as usize;
                let mw = (disponible - 12.0 * (columnas as f32 - 1.0)) / columnas as f32 - 2.0;
                let mh = mw * 9.0 / 16.0;
                egui::Grid::new("estilos_fondo").num_columns(columnas).spacing(egui::vec2(12.0, 12.0)).show(ui, |ui| {
                    for (i, (k, n, d)) in crate::fondo_vivo::ESTILOS.iter().enumerate() {
                        let (n, d) = (&crate::i18n::tr(n), &crate::i18n::tr(d));
                        let sel = f.estilo == *k && f.tipo == "generado";
                        // El elegido se ve con tus cambios de color; los demas, como vienen.
                        let muestra = if sel {
                            f.clone()
                        } else {
                            let mut m = f.clone();
                            crate::fondo_vivo::aplicar_estilo(&mut m, k);
                            m
                        };
                        let resp = ui
                            .vertical(|ui| {
                                ui.set_width(mw);
                                let (r, resp) = ui.allocate_exact_size(egui::vec2(mw, mh), egui::Sense::click());
                                vista_fondo(ui.painter(), r, &muestra, t, false);
                                ui.painter().rect_stroke(r, CornerRadius::same(10), Stroke::new(if sel { 2.5 } else { 1.0 }, if sel { verde() } else { borde() }), egui::StrokeKind::Inside);
                                ui.label(RichText::new(*n).strong().color(if sel { verde() } else { texto() }));
                                ui.label(RichText::new(*d).small().color(tenue()));
                                resp
                            })
                            .inner;
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            elegido = Some(*k);
                        }
                        if i % columnas == columnas - 1 {
                            ui.end_row();
                        }
                    }
                });
                elegido
                });
                if captura_fondos {
                    alcance_estilos.response.scroll_to_me(Some(egui::Align::Min));
                }
                if let Some(k) = alcance_estilos.inner {
                    crate::fondo_vivo::aplicar_estilo(f, k);
                    c = true;
                }
                ui.add_space(10.0);
                ui.add_space(8.0);
                paso(ui, "", crate::i18n::tr("Tus colores"), crate::i18n::tr("Cambia los colores del estilo elegido: clic en un color para elegir otro, × para quitarlo, + Color para sumar uno."));
                c |= colores_formas(ui, f);
                ui.add_space(6.0);
                egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Más ajustes del movimiento")).strong().color(texto())).default_open(false).show(ui, |ui| {
                    c |= fila(ui, crate::i18n::tr("Color de fondo"), crate::i18n::tr("El color que queda detrás de las formas."), |ui| {
                        let mut rgb = a_rgb(&f.color_fondo);
                        let r = ui.color_edit_button_srgb(&mut rgb).changed();
                        if r {
                            f.color_fondo = a_hex(rgb);
                        }
                        r
                    });
                    c |= ajustes_formas(ui, f, false);
                });
            }
            "imagen" | "video" => {
                let video = f.tipo == "video";
                paso(ui, "2", if video { crate::i18n::tr("Elige tu video") } else { crate::i18n::tr("Elige tu imagen") }, if video { crate::i18n::tr("MP4 funciona siempre. MOV, WMV, MKV y WEBM dependen de los códecs de tu equipo. Se reproduce sin sonido y vuelve a empezar al terminar.") } else { crate::i18n::tr("JPG, PNG, BMP o WEBP. Se ajusta para llenar la pantalla sin deformarse (recorta lo que sobra).") });
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(if video { crate::i18n::tr("Elegir video…") } else { crate::i18n::tr("Elegir imagen…") }).strong().color(fondo())).fill(verde()).min_size(egui::vec2(150.0, 32.0))).clicked() {
                        if let Some(r) = elegir_ruta(video, false) {
                            f.archivo = r;
                            c = true;
                        }
                    }
                    let nombre = std::path::Path::new(&f.archivo).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| crate::i18n::tr("Ninguno elegido").into());
                    ui.label(RichText::new(nombre).color(if f.archivo.is_empty() { tenue() } else { texto() }));
                });
                ui.add_space(10.0);
                formas_encima(ui, f, &mut c);
            }
            "carpeta" => {
                paso(ui, "2", crate::i18n::tr("Elige la carpeta"), crate::i18n::tr("Se usan todas las imágenes y videos que haya dentro (y en sus subcarpetas). Se muestran en orden al azar, sin repetir hasta pasar por todos."));
                let efectiva = crate::fondos::carpeta_efectiva(&f.carpeta).to_string_lossy().to_string();
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Elegir carpeta…")).strong().color(fondo())).fill(verde()).min_size(egui::vec2(150.0, 32.0))).clicked() {
                        if let Some(r) = elegir_ruta(false, true) {
                            f.carpeta = r;
                            c = true;
                        }
                    }
                    ui.label(RichText::new(if f.carpeta.is_empty() { crate::i18n::fmt("Por ahora: {}", &[&efectiva]) } else { f.carpeta.clone() }).color(texto()));
                    if !f.carpeta.is_empty() && ui.small_button(crate::i18n::tr("Usar Imágenes")).clicked() {
                        f.carpeta.clear();
                        c = true;
                    }
                });
                ui.add_space(6.0);
                c |= fila(ui, crate::i18n::tr("Cambiar solo"), crate::i18n::tr("Si lo apagas, se queda el mismo hasta que hagas clic en el widget Fondo de pantalla de la barra."), |ui| interruptor(ui, &mut f.rotar));
                if f.rotar {
                    c |= fila(ui, crate::i18n::tr("Cada cuánto"), "", |ui| deslizador(ui, &mut f.cada_min, 1..=240, " min"));
                }
                if ui.button(crate::i18n::tr("Pasar al siguiente ahora")).clicked() {
                    f.salto = f.salto.wrapping_add(1);
                    c = true;
                }
                ui.add_space(10.0);
                formas_encima(ui, f, &mut c);
            }
            _ => {}
        }
        ui.add_space(14.0);

        // Paso 3: efectos.
        paso(ui, "3", crate::i18n::tr("Efectos"), crate::i18n::tr("Sirven para cualquier fondo. Ayudan a que los íconos y las ventanas se lean mejor encima."));
        let mut des = f.desenfoque.round() as u32;
        if fila(ui, crate::i18n::tr("Desenfoque"), crate::i18n::tr("Pone el fondo borroso, como vidrio esmerilado. 0 = nítido; 20 a 40 = suave; 60 o más = muy borroso."), |ui| deslizador(ui, &mut des, 0..=80, " px")) {
            f.desenfoque = des as f32;
            c = true;
        }
        let mut osc = (f.oscuridad * 100.0).round() as u32;
        if fila(ui, crate::i18n::tr("Oscurecer"), crate::i18n::tr("Pone una capa negra encima. 0 % = como es; 30 a 50 % = más tranquilo y legible."), |ui| deslizador(ui, &mut osc, 0..=90, " %")) {
            f.oscuridad = osc as f32 / 100.0;
            c = true;
        }
        ui.add_space(10.0);

        paso(ui, "4", crate::i18n::tr("Fluidez y definición"), crate::i18n::tr("Cuánto trabaja tu tarjeta gráfica. Más fluidez y más definición se ven mejor, pero gastan más. Si notas el equipo lento o la batería baja rápido, bájalos."));
        c |= fila_abajo(ui, crate::i18n::tr("Fluidez (cuadros por segundo)"), crate::i18n::tr("Cuántas veces por segundo se mueve. 30 basta para un fondo tranquilo. Con 60 se ve más suave y gasta el doble; 120 o 144 solo valen la pena si tu monitor llega a eso."), |ui| {
            let mut ch = false;
            for (v, n) in [(30u32, "30"), (60, "60"), (90, "90"), (120, "120"), (144, "144")] {
                ch |= ui.selectable_value(&mut f.fps, v, n).changed();
            }
            ch
        });
        c |= fila_abajo(ui, crate::i18n::tr("Definición"), crate::i18n::tr("Qué tan detallado se dibuja: bordes de las olas, líneas y resolución."), |ui| {
            let mut ch = false;
            for (k, n) in [("baja", crate::i18n::tr("Baja")), ("media", crate::i18n::tr("Media")), ("alta", crate::i18n::tr("Alta")), ("ultra", "Ultra")] {
                ch |= ui.selectable_value(&mut f.calidad, k.to_string(), n).changed();
            }
            ch
        });
        let costo = match (f.calidad.as_str(), f.fps) {
            ("baja", _) | (_, 0..=30) => crate::i18n::tr("Gasto: muy bajo. Ideal para notebooks con batería."),
            ("ultra", 90..) => crate::i18n::tr("Gasto: alto. Pensado para equipos con buena tarjeta gráfica y pantalla de alta frecuencia."),
            ("ultra", _) | (_, 90..) => crate::i18n::tr("Gasto: medio-alto. Se nota en notebooks; en un PC de escritorio va bien."),
            _ => crate::i18n::tr("Gasto: bajo. Recomendado para la mayoría."),
        };
        ui.label(RichText::new(costo).small().color(verde()));
        c |= fila(ui, crate::i18n::tr("Pausar cuando no se ve"), crate::i18n::tr("Con un juego o video a pantalla completa, o con ventanas maximizadas en todos los monitores, el fondo se detiene y no gasta nada."), |ui| interruptor(ui, &mut f.pausar_completa));
        c
    }

    fn cuenta_regresiva(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Cuenta regresiva"), crate::i18n::tr("Para verla en la barra, agrega el widget Cuenta regresiva en Barra y notch > Widgets."));
        ui.add_space(4.0);
        let cu = &mut self.cfg.cuenta;
        c |= fila(ui, crate::i18n::tr("Nombre"), "", |ui| ui.add(egui::TextEdit::singleline(&mut cu.titulo).desired_width(260.0)).changed());
        let (f, h) = cu.fecha.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((cu.fecha.clone(), "00:00".into()));
        let mut p = f.split('-').filter_map(|x| x.parse::<i32>().ok());
        let (mut a, mut m, mut d) = (p.next().unwrap_or(2027), p.next().unwrap_or(1), p.next().unwrap_or(1));
        let mut q = h.split(':').filter_map(|x| x.parse::<i32>().ok());
        let (mut hh, mut mm) = (q.next().unwrap_or(0), q.next().unwrap_or(0));
        let cambio = fila(ui, crate::i18n::tr("Fecha y hora"), crate::i18n::tr("Día / mes / año, hora y minutos."), |ui| {
            let mut ch = false;
            ch |= ui.add(egui::DragValue::new(&mut mm).range(0..=59).suffix(" min")).changed();
            ch |= ui.add(egui::DragValue::new(&mut hh).range(0..=23).suffix(" h")).changed();
            ui.add_space(8.0);
            ch |= ui.add(egui::DragValue::new(&mut a).range(2000..=2100)).changed();
            ch |= ui.add(egui::DragValue::new(&mut m).range(1..=12)).changed();
            ch |= ui.add(egui::DragValue::new(&mut d).range(1..=31)).changed();
            ch
        });
        if cambio {
            cu.fecha = format!("{a:04}-{m:02}-{d:02} {hh:02}:{mm:02}");
            c = true;
        }
        c
    }

    fn multimedia(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Multimedia"), crate::i18n::tr("Opciones de los widgets Multimedia, Barra de sonido y Ventana activa."));
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::tr("MULTIMEDIA")).small().strong().color(tenue()));
        let m = &mut self.cfg.multimedia;
        c |= fila(ui, crate::i18n::tr("Mostrar carátula"), crate::i18n::tr("Si la app la entrega (Spotify, YouTube en el navegador, etc.)."), |ui| interruptor(ui, &mut m.portada));
        c |= fila(ui, crate::i18n::tr("Ocultar cuando no suena nada"), "", |ui| interruptor(ui, &mut m.ocultar_sin_musica));
        c |= fila(ui, crate::i18n::tr("Largo máximo del texto"), crate::i18n::tr("Desactiva \"Texto\" en Widgets para ver solo la carátula."), |ui| deslizador(ui, &mut m.max_caracteres, 10..=80, " letras"));
        c |= fila(ui, crate::i18n::tr("Cómo se ve la carátula"), "", |ui| {
            let a = ui.selectable_value(&mut m.estilo_portada, "lado".to_string(), crate::i18n::tr("Al lado del texto")).changed();
            let b = ui.selectable_value(&mut m.estilo_portada, "fondo".to_string(), crate::i18n::tr("De fondo, difuminada")).changed();
            a || b
        });
        if m.estilo_portada == "fondo" {
            c |= fila(ui, crate::i18n::tr("Intensidad de la carátula"), "", |ui| {
                let mut p = (m.opacidad_portada * 100.0).round() as u32;
                let r = deslizador(ui, &mut p, 10..=100, " %");
                if r {
                    m.opacidad_portada = p as f32 / 100.0;
                }
                r
            });
        }
        c |= fila(ui, crate::i18n::tr("Ancho de la carátula"), crate::i18n::tr("1 = cuadrada. Más ancho muestra una franja recortada de la imagen."), |ui| ui.add(egui::Slider::new(&mut m.ancho_portada, 1.0..=4.0).step_by(0.1)).changed());
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("BARRA DE SONIDO")).small().strong().color(tenue()));
        let v = &mut self.cfg.visualizador;
        c |= fila(ui, crate::i18n::tr("Cantidad de barras"), "", |ui| deslizador(ui, &mut v.barras, 4..=48, ""));
        c |= fila(ui, crate::i18n::tr("Solo cuando suena algo"), crate::i18n::tr("Se oculta si no hay música ni video."), |ui| interruptor(ui, &mut v.solo_al_reproducir));
        c |= fila(ui, crate::i18n::tr("Reactividad"), crate::i18n::tr("Cuánto se mueven las barras con el sonido."), |ui| ui.add(egui::Slider::new(&mut v.sensibilidad, 0.3..=3.0).step_by(0.1)).changed());
        c |= fila(ui, crate::i18n::tr("Velocidad de caída"), crate::i18n::tr("Qué tan rápido bajan las barras."), |ui| ui.add(egui::Slider::new(&mut v.caida, 0.05..=0.6).step_by(0.01)).changed());
        c |= fila(ui, crate::i18n::tr("Usar el color de los íconos"), "", |ui| interruptor(ui, &mut v.usar_color_iconos));
        if !v.usar_color_iconos {
            c |= fila(ui, crate::i18n::tr("Color de las barras"), "", |ui| {
                let mut rgb = a_rgb(&v.color);
                let r = ui.color_edit_button_srgb(&mut rgb).changed();
                if r {
                    v.color = a_hex(rgb);
                }
                r
            });
        }
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("VENTANA ACTIVA")).small().strong().color(tenue()));
        let w = &mut self.cfg.ventana;
        c |= fila(ui, crate::i18n::tr("Largo máximo del título"), "", |ui| deslizador(ui, &mut w.max_caracteres, 10..=100, " letras"));
        c
    }

    fn general(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Idioma y arranque"), crate::i18n::tr("Lo básico de Vantel en este equipo."));
        ui.add_space(4.0);
        let mut idioma_cambio = false;
        c |= fila(ui, crate::i18n::tr("Idioma"), crate::i18n::tr("Idioma de Vantel. Se aplica al elegirlo."), |ui| {
            idioma_cambio = crate::i18n_ui::selector(ui, &mut self.cfg.idioma);
            idioma_cambio
        });
        if idioma_cambio {
            crate::i18n::fijar(&self.cfg.idioma);
            estilo(ui.ctx());
        }
        let corto = self.cfg.nombres_cortos;
        c |= fila(ui, crate::i18n::tr("Nombre de las apps"), crate::i18n::tr("Cómo se llaman en el menú Inicio, el buscador, el dock y sus ventanas. Las que ya están abiertas cambian al abrirlas de nuevo."), |ui| {
            let mut ch = false;
            for (v, t) in [(false, "Vantel Notas"), (true, "Vantel Notas")] {
                // Cada boton muestra como quedaria, con el mismo nombre traducido.
                crate::i18n::fijar_cortos(v);
                let t = crate::i18n::tr(t);
                ch |= ui.selectable_value(&mut self.cfg.nombres_cortos, v, t).changed();
            }
            crate::i18n::fijar_cortos(self.cfg.nombres_cortos);
            ch
        });
        if corto != self.cfg.nombres_cortos {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(crate::i18n::tr("Vantel Ajustes").into()));
        }
        {
            let mut auto = crate::config::autoinicio_activo();
            if fila(ui, crate::i18n::tr("Abrir Vantel al iniciar Windows (recomendado)"), crate::i18n::tr("La barra está lista cada vez que prendes el computador. Puedes apagarlo cuando quieras."), |ui| interruptor(ui, &mut auto)) {
                crate::config::fijar_autoinicio(auto);
                crate::config::log(&crate::i18n::fmt("Autoinicio con Windows: {}.", &[&if auto { "activado" } else { "apagado" }]));
            }
        }
        c
    }

    /// La version de Vantel: ver si hay una nueva, instalarla, y si se instala sola.
    fn actualizar(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::actualizacion::{preguntar, Pedido, Situacion};
        use crate::i18n::{fmt, tr};
        const CADA: std::time::Duration = std::time::Duration::from_millis(700);
        // La barra es la que revisa y descarga: aqui solo se le pregunta como va.
        let s = match self.actualizar {
            Some((s, cuando)) if cuando.elapsed() < CADA || cfg!(test) => s,
            _ => {
                let s = preguntar(Pedido::Estado);
                self.actualizar = Some((s, std::time::Instant::now()));
                s
            }
        };
        ui.ctx().request_repaint_after(CADA);
        titulo_seccion(ui, tr("Actualizar Vantel"), tr("Busca versiones nuevas e instálalas desde aquí."));
        ui.add_space(4.0);
        let actual = env!("CARGO_PKG_VERSION");
        let dice = match s {
            Situacion::SinBarra => tr("Abre Vantel para poder actualizarlo.").to_string(),
            Situacion::SinRevisar => tr("Toca «Revisar ahora» para ver si hay una versión nueva.").to_string(),
            Situacion::Revisando => tr("Revisando…").to_string(),
            Situacion::AlDia => tr("Tienes la última versión.").to_string(),
            Situacion::Disponible(a, b, c) => fmt("Hay una nueva versión: v{} (la tuya es v{}).", &[&format!("{a}.{b}.{c}"), &actual]),
            Situacion::Descargando => tr("Descargando e instalando. Vantel se reinicia solo…").to_string(),
            Situacion::Lista(n) => fmt("Lista. Vantel se reinicia en {} s para aplicarla.", &[&n.max(1)]),
            Situacion::ErrorRevisar => tr("No se pudo revisar. Comprueba tu internet e inténtalo de nuevo.").to_string(),
            Situacion::ErrorInstalar => tr("No se pudo actualizar. Inténtalo de nuevo.").to_string(),
        };
        let mut pedido = None;
        let _ = fila(ui, &fmt("Versión {}", &[&actual]), &dice, |ui| {
            match s {
                Situacion::SinBarra => {}
                Situacion::Revisando | Situacion::Descargando => {
                    ui.spinner();
                }
                Situacion::Disponible(..) | Situacion::ErrorInstalar => {
                    let t = if s == Situacion::ErrorInstalar { tr("Reintentar") } else { tr("Descargar e instalar") };
                    if crate::kit::primario(ui, t, true) {
                        pedido = Some(Pedido::Instalar);
                    }
                }
                Situacion::Lista(_) => {
                    if crate::kit::primario(ui, tr("Reiniciar ahora"), true) {
                        pedido = Some(Pedido::Reiniciar);
                    }
                    if ui.button(tr("Posponer")).clicked() {
                        pedido = Some(Pedido::Posponer);
                    }
                }
                Situacion::SinRevisar | Situacion::AlDia | Situacion::ErrorRevisar => {
                    if ui.button(tr("Revisar ahora")).clicked() {
                        pedido = Some(Pedido::Revisar);
                    }
                }
            }
            false
        });
        if let Some(p) = pedido {
            self.actualizar = Some((preguntar(p), std::time::Instant::now()));
        }
        let mut c = false;
        let b = &mut self.cfg.barra;
        c |= fila(ui, crate::i18n::tr("Actualizaciones automáticas (recomendado)"), crate::i18n::tr("Vantel descarga e instala las versiones nuevas solo, con aviso y cuenta regresiva antes de reiniciarse (puedes posponerlo)."), |ui| interruptor(ui, &mut b.actualizaciones_auto));
        c
    }

    /// Abre la pagina de una opcion y la señala.
    fn ir_a(&mut self, o: &(Seccion, &'static str, &'static str)) {
        self.seccion = o.0;
        self.agregando = None;
        self.buscar_ajuste.clear();
        OBJETIVO.with(|x| *x.borrow_mut() = Some((crate::i18n::tr(o.1).to_string(), None)));
    }

    fn resultados_ajustes(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let v = buscar_opciones(&self.buscar_ajuste);
        titulo_seccion(ui, tr("Resultados"), &if v.is_empty() { tr("No hay ningún ajuste con esas palabras. Prueba con otra más corta.").to_string() } else { tr("Toca uno para ir directo a él.").to_string() });
        let mut ir = None;
        for o in v {
            let r = egui::Frame::new().fill(tarjeta()).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(sin_mayusculas(tr(o.1))).strong().color(texto())).selectable(false));
                ui.add(egui::Label::new(RichText::new(camino(o.0)).small().color(verde())).selectable(false));
                if !o.2.is_empty() {
                    ui.add(egui::Label::new(RichText::new(tr(o.2)).small().color(tenue())).selectable(false).wrap());
                }
            });
            let resp = r.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_stroke(resp.rect, CornerRadius::same(12), Stroke::new(1.5, verde()), egui::StrokeKind::Inside);
            }
            if resp.clicked() {
                ir = Some(o);
            }
        }
        if let Some(o) = ir {
            self.ir_a(o);
        }
    }

    /// Todas las combinaciones de teclas en un solo lugar.
    fn atajos(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Atajos de teclado"), crate::i18n::tr("Las teclas que usa Vantel. Cambia o apaga las que choquen con otro programa."));
        ui.add_space(4.0);
        let ini = &mut self.cfg.inicio;
        c |= fila(ui, crate::i18n::tr("Atajo del buscador"), crate::i18n::tr("Combinación que abre el buscador flotante. Cámbiala o elige «Ninguna» si usas Flow Launcher, PowerToys Run u otro programa con la misma."), |ui| {
            let mut ch = false;
            egui::ComboBox::from_id_salt("atajo_buscador").selected_text(crate::i18n::tr(crate::atajos::buscador(&ini.atajo_buscador).1)).width(200.0).show_ui(ui, |ui| {
                for (k, n, ..) in crate::atajos::BUSCADOR {
                    ch |= ui.selectable_value(&mut ini.atajo_buscador, k.to_string(), crate::i18n::tr(n)).changed();
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("La tecla Windows abre el menú de Vantel"), crate::i18n::tr("Reemplaza el menú Inicio de Windows por el de Vantel, con su buscador de apps, ajustes y archivos. Los atajos como Windows + E siguen funcionando."), |ui| interruptor(ui, &mut ini.reemplazar_tecla_windows));
        c |= fila(ui, crate::i18n::tr("Vantel Recorte"), crate::i18n::tr("Windows + ⇧ Shift + S e Imprimir pantalla abren Vantel Recorte: anotar, copiar texto (OCR), fijar en pantalla y guardar."), |ui| interruptor(ui, &mut ini.recorte_propio));
        c |= fila(ui, crate::i18n::tr("Lista de atajos"), crate::i18n::tr("Combinación que muestra en pantalla todos los atajos de Vantel y de Windows."), |ui| {
            let mut ch = false;
            let actual = crate::atajos::texto_combinacion(&ini.atajo_lista);
            egui::ComboBox::from_id_salt("atajo_lista").selected_text(crate::i18n::tr(actual)).width(200.0).show_ui(ui, |ui| {
                for (k, n) in crate::atajos::OPCIONES {
                    ch |= ui.selectable_value(&mut ini.atajo_lista, k.to_string(), crate::i18n::tr(n)).changed();
                }
            });
            ch
        });
        c
    }

    fn inicio(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Menú Inicio"), crate::i18n::tr("Accesos que aparecen al hacer clic en el widget Inicio."));
        ui.add_space(4.0);
        if let Some(w) = self.cfg.widgets.iter_mut().find(|w| w.id == "inicio") {
            c |= fila(ui, crate::i18n::tr("Color propio del logo"), crate::i18n::tr("Si lo apagas, el logo usa el color general de los íconos."), |ui| {
                let mut propio = !w.color_icono.is_empty();
                let mut cambio = ui.add(egui::Checkbox::without_text(&mut propio)).changed();
                if cambio {
                    w.color_icono = if propio { "#2FA866".to_string() } else { String::new() };
                }
                if propio {
                    let mut rgb = a_rgb(&w.color_icono);
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        w.color_icono = a_hex(rgb);
                        cambio = true;
                    }
                }
                cambio
            });
        }
        let ini = &mut self.cfg.inicio;
        c |= fila(ui, crate::i18n::tr("Accesos del sistema"), crate::i18n::tr("Configuración de Windows, Vantel Monitor y Vantel Ajustes."), |ui| interruptor(ui, &mut ini.mostrar_sistema));
        c |= fila(ui, crate::i18n::tr("Opciones de energía"), crate::i18n::tr("Bloquear, suspender, reiniciar, apagar y apagado programado."), |ui| interruptor(ui, &mut ini.mostrar_energia));
        c |= fila(ui, crate::i18n::tr("Explorador de archivos"), crate::i18n::tr("Vacío = el predeterminado. Usa {ruta} para la carpeta."), |ui| ui.add(egui::TextEdit::singleline(&mut ini.explorador).desired_width(220.0)).changed());
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("ACCESOS")).small().strong().color(tenue()));
        ui.label(RichText::new(crate::i18n::tr("Ruta: carpeta, programa, archivo o enlace. Acepta {Escritorio}, {Descargas}, {Documentos}, %USERPROFILE%.")).small().color(tenue()));
        let iconos = ["carpeta", "documento", "imagen", "video", "musica", "bajada", "terminal", "ajustes", "casa", "estrella", "monitor", "corazon"];
        let mut quitar = None;
        let mut mover = None;
        let n = ini.entradas.len();
        egui::Grid::new("accesos_inicio").num_columns(6).spacing(egui::vec2(8.0, 8.0)).show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Nombre")).small().color(tenue()));
            ui.label(RichText::new(crate::i18n::tr("Ruta")).small().color(tenue()));
            ui.label(RichText::new(crate::i18n::tr("Ícono")).small().color(tenue()));
            ui.label("");
            ui.label("");
            ui.label("");
            ui.end_row();
            for (i, e) in ini.entradas.iter_mut().enumerate() {
                c |= ui.add_sized([170.0, 30.0], egui::TextEdit::singleline(&mut e.nombre).align(egui::Align2::LEFT_CENTER)).changed();
                c |= ui.add_sized([280.0, 30.0], egui::TextEdit::singleline(&mut e.ruta).align(egui::Align2::LEFT_CENTER)).changed();
                egui::ComboBox::from_id_salt(("ico", i)).selected_text(e.icono.clone()).width(120.0).wrap_mode(egui::TextWrapMode::Truncate).show_ui(ui, |ui| {
                    for ic in iconos {
                        c |= ui.selectable_value(&mut e.icono, ic.to_string(), ic).changed();
                    }
                });
                let flecha = egui::vec2(32.0, 28.0);
                if ui.add_enabled(i > 0, egui::Button::new("↑").min_size(flecha)).clicked() {
                    mover = Some((i, i - 1));
                }
                if ui.add_enabled(i + 1 < n, egui::Button::new("↓").min_size(flecha)).clicked() {
                    mover = Some((i, i + 1));
                }
                if ui.button(crate::i18n::tr("Quitar")).clicked() {
                    quitar = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some((a, b)) = mover {
            ini.entradas.swap(a, b);
            c = true;
        }
        if let Some(i) = quitar {
            ini.entradas.remove(i);
            c = true;
        }
        if ui.button(crate::i18n::tr("Agregar acceso")).clicked() {
            ini.entradas.push(Default::default());
            c = true;
        }
        c
    }

    fn notificaciones(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Notificaciones"), crate::i18n::tr("Cuando llega una notificación de Windows, sale un aviso desde la barra (debajo del reloj) y se recoge solo. Al abrir el reloj ves las últimas y el interruptor de No molestar."));
        ui.add_space(4.0);
        // No molestar: el de Windows (si Windows no deja cambiarlo, queda uno propio de Vantel).
        let mut nm = crate::notificaciones::no_molestar(self.cfg.notificaciones.no_molestar);
        if fila(ui, crate::i18n::tr("No molestar"), crate::i18n::tr("Silencia las notificaciones de Windows y la cápsula. También está en el panel del reloj."), |ui| interruptor(ui, &mut nm)) {
            self.cfg.notificaciones.no_molestar = crate::notificaciones::fijar_no_molestar(nm);
            c = true;
        }
        let n = &mut self.cfg.notificaciones;
        c |= fila(ui, crate::i18n::tr("Aviso al llegar"), crate::i18n::tr("Sale de la barra con la misma animación que los paneles. Clic en el aviso para abrir el reloj; clic en la X para cerrarlo."), |ui| interruptor(ui, &mut n.capsula));
        c |= fila(ui, crate::i18n::tr("Que Windows no las muestre también"), crate::i18n::tr("Evita el aviso doble: cada notificación sale solo en Vantel y queda guardada en Windows. Siguen saliendo en Windows las que necesitan sus botones, como las llamadas del teléfono y los avisos de seguridad. Se deshace al apagarlo o al cerrar Vantel."), |ui| interruptor(ui, &mut n.solo_vantel));
        if n.capsula {
            c |= fila(ui, crate::i18n::tr("Cuánto dura"), crate::i18n::tr("Después se recoge solo hacia la barra."), |ui| deslizador(ui, &mut n.segundos, 3..=20, " s"));
            c |= fila(ui, crate::i18n::tr("Sonido"), crate::i18n::tr("Suena cuando sale el aviso. Con No molestar no suena nada. Windows puede sonar también por su cuenta: eso se ajusta en Configuración de Windows > Notificaciones."), |ui| {
                let mut ch = false;
                let actual = crate::notificaciones::SONIDOS.iter().find(|s| s.0 == n.sonido).map(|s| crate::i18n::tr(s.1)).unwrap_or(crate::i18n::tr("Notificación de Windows"));
                egui::ComboBox::from_id_salt("sonido_noti").selected_text(actual).width(220.0).show_ui(ui, |ui| {
                    for (k, nombre, _) in crate::notificaciones::SONIDOS {
                        let nombre = crate::i18n::tr(nombre);
                        ch |= ui.selectable_value(&mut n.sonido, k.to_string(), nombre).changed();
                    }
                });
                if ui.button(crate::i18n::tr("Probar")).clicked() {
                    crate::notificaciones::sonar(n);
                }
                ch
            });
            if n.sonido == "propio" {
                c |= fila(ui, crate::i18n::tr("Archivo de sonido"), crate::i18n::tr("Un archivo .wav (Windows solo reproduce ese formato para avisos)."), |ui| {
                    let mut ch = false;
                    if ui.button(crate::i18n::tr("Elegir…")).clicked() {
                        if let Some(r) = elegir_wav() {
                            n.sonido_archivo = r;
                            ch = true;
                        }
                    }
                    let nombre = std::path::Path::new(&n.sonido_archivo).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| crate::i18n::tr("Ninguno elegido").into());
                    ui.label(RichText::new(nombre).color(tenue()));
                    ch
                });
            }
        }
        c |= fila(ui, crate::i18n::tr("Lista en el reloj"), crate::i18n::tr("Las últimas notificaciones en el panel del reloj, para abrirlas o borrarlas."), |ui| interruptor(ui, &mut n.en_reloj));
        c
    }

    fn alarmas(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Alarmas y pomodoro"), crate::i18n::tr("Opciones del widget Alarmas: temporizador, cronómetro, pomodoro y alarmas."));
        ui.add_space(4.0);
        let a = &mut self.cfg.alarmas;
        c |= fila(ui, crate::i18n::tr("Sonido al terminar"), "", |ui| interruptor(ui, &mut a.sonido));
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("POMODORO")).small().strong().color(tenue()));
        c |= fila(ui, crate::i18n::tr("Concentración"), "", |ui| deslizador(ui, &mut a.pomodoro_trabajo, 5..=90, " min"));
        c |= fila(ui, crate::i18n::tr("Descanso corto"), "", |ui| deslizador(ui, &mut a.pomodoro_descanso, 1..=30, " min"));
        c |= fila(ui, crate::i18n::tr("Descanso largo"), crate::i18n::tr("Cada 4 pomodoros."), |ui| deslizador(ui, &mut a.pomodoro_descanso_largo, 5..=60, " min"));
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("TEMPORIZADOR")).small().strong().color(tenue()));
        c |= fila(ui, crate::i18n::tr("Botones rápidos"), crate::i18n::tr("Minutos separados por coma. Máximo 6."), |ui| {
            let mut t = a.rapidos.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(", ");
            let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(200.0)).changed();
            if r {
                a.rapidos = t.split(',').filter_map(|x| x.trim().parse().ok()).filter(|m: &u32| *m > 0).take(6).collect();
            }
            r
        });
        ui.add_space(6.0);
        ui.label(RichText::new(crate::i18n::tr("ALARMAS")).small().strong().color(tenue()));
        let letras: [&str; 7] = std::array::from_fn(crate::i18n::dia_letra);
        let mut quitar = None;
        for (i, al) in a.alarmas.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                c |= interruptor(ui, &mut al.activa);
                c |= ui.add(egui::DragValue::new(&mut al.hora).range(0..=23).custom_formatter(|v, _| format!("{:02}", v as u32))).changed();
                ui.label(":");
                c |= ui.add(egui::DragValue::new(&mut al.minuto).range(0..=59).custom_formatter(|v, _| format!("{:02}", v as u32))).changed();
                c |= ui.add(egui::TextEdit::singleline(&mut al.nombre).desired_width(130.0)).changed();
                for (d, n) in letras.iter().enumerate() {
                    let mut on = al.dias.contains(&(d as u8));
                    if ui.toggle_value(&mut on, *n).changed() {
                        if on {
                            al.dias.push(d as u8);
                            al.dias.sort();
                        } else {
                            al.dias.retain(|x| *x != d as u8);
                        }
                        c = true;
                    }
                }
                if ui.button(crate::i18n::tr("Quitar")).clicked() {
                    quitar = Some(i);
                }
            });
        }
        ui.label(RichText::new(crate::i18n::tr("Sin días marcados suena una sola vez.")).small().color(tenue()));
        if let Some(i) = quitar {
            a.alarmas.remove(i);
            c = true;
        }
        if ui.button(crate::i18n::tr("Agregar alarma")).clicked() {
            a.alarmas.push(Default::default());
            c = true;
        }
        c
    }

    fn datos(&mut self, ui: &mut egui::Ui) -> bool {
        titulo_seccion(ui, crate::i18n::tr("Tus datos"), crate::i18n::tr("Vantel no tiene cuentas ni guarda nada en la nube: todo vive en este PC. Para llevarte tu configuración a otro equipo, o guardarla por si acaso, expórtala a un archivo."));
        ui.add_space(6.0);
        fila(ui, crate::i18n::tr("Incluir notas, tareas y portapapeles"), crate::i18n::tr("Si lo apagas, solo se exporta la configuración (barra, temas, widgets, fondos)."), |ui| interruptor(ui, &mut self.d_con_datos));
        ui.add_space(4.0);
        panel(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Exportar a un archivo…")).clicked() {
                    if let Some(ruta) = elegir_guardar() {
                        self.d_msg = Some(match crate::datos::exportar(std::path::Path::new(&ruta), self.d_con_datos) {
                            Ok(t) => (true, t),
                            Err(e) => (false, e),
                        });
                    }
                }
                if ui.button(crate::i18n::tr("Importar desde un archivo…")).clicked() {
                    if let Some(ruta) = elegir_archivo_vantel() {
                        self.d_msg = Some(match crate::datos::importar(std::path::Path::new(&ruta)) {
                            Ok(t) => {
                                self.cfg = config::cargar();
                                (true, t)
                            }
                            Err(e) => (false, e),
                        });
                    }
                }
            });
            if let Some((ok, t)) = &self.d_msg {
                ui.add_space(4.0);
                let c = if *ok { verde() } else { egui::Color32::from_rgb(240, 120, 110) };
                ui.add(egui::Label::new(RichText::new(t).small().color(c)).wrap());
            }
        });
        ui.add_space(12.0);
        fila(ui, crate::i18n::tr("Google Calendar"), crate::i18n::tr("Se conecta directo entre este PC y Google, sin pasar por ningún servidor de Vantel. Ábrelo desde el reloj de la barra: \"Conectar con Google\"."), |_| false);
        fila(ui, crate::i18n::tr("Cuenta de Google"), crate::i18n::tr("Quita la conexión con Google de este PC: borra aquí los datos de acceso guardados. Para revocar también el permiso en Google, hazlo desde tu cuenta de Google."), |ui| {
            ui.horizontal(|ui| {
                match crate::google::cuenta() {
                    Some(correo) => {
                        ui.label(RichText::new(correo).small());
                        if ui.button(crate::i18n::tr("Desconectar Google")).clicked() {
                            crate::google::desconectar();
                        }
                    }
                    None => {
                        ui.label(RichText::new(crate::i18n::tr("Sin cuenta conectada")).small());
                    }
                }
            });
            false
        });
        fila(ui, crate::i18n::tr("Código de soporte"), crate::i18n::tr("Identifica esta instalación si pides ayuda. No se envía a ningún lado: lo compartes tú si quieres."), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::soporte::codigo()).monospace().color(verde()));
                boton_copiar(ui, "copiar_codigo_datos", &crate::soporte::codigo());
            });
            false
        });
        fila(ui, crate::i18n::tr("Reporte técnico"), crate::i18n::tr("Copia un diagnóstico de Vantel y de tu PC para pegarlo cuando pides ayuda. No incluye notas, portapapeles ni archivos, y no se envía solo."), |ui| {
            let idt = egui::Id::new("copiar_reporte");
            let recien = ui.ctx().data_mut(|d| d.get_temp::<std::time::Instant>(idt)).map(|t| t.elapsed() < std::time::Duration::from_secs(2)).unwrap_or(false);
            if recien {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
            let etiqueta = if recien { crate::i18n::tr("Copiado") } else { crate::i18n::tr("Copiar reporte") };
            if ui.add(egui::Button::new(RichText::new(etiqueta).small())).clicked() {
                // Armarlo toma un momento (mide el uso de CPU): va en otro hilo.
                std::thread::spawn(|| crate::portapapeles::copiar_texto(&crate::soporte::reporte()));
                ui.ctx().data_mut(|d| d.insert_temp(idt, std::time::Instant::now()));
            }
            ui.hyperlink_to(crate::i18n::tr("Pedir ayuda en Discord"), URL_DISCORD);
            false
        });
        false
    }

    fn portapapeles(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Portapapeles"), crate::i18n::tr("Historial de textos, enlaces, archivos e imágenes. De los archivos solo se guarda la ruta: al elegir uno se vuelve a copiar el original desde su carpeta. Lo que los gestores de contraseñas marcan como privado no se guarda."));
        ui.add_space(4.0);
        let p = &mut self.cfg.portapapeles;
        c |= fila(ui, crate::i18n::tr("Elementos guardados"), crate::i18n::tr("Sin contar los fijados."), |ui| deslizador(ui, &mut p.max_entradas, 10..=200, ""));
        c |= fila(ui, crate::i18n::tr("Guardar al reiniciar"), crate::i18n::tr("Si lo apagas, el historial se borra al cerrar Vantel."), |ui| interruptor(ui, &mut p.guardar));
        c |= fila(ui, crate::i18n::tr("Largo en la barra"), crate::i18n::tr("Para el formato Último copiado."), |ui| deslizador(ui, &mut p.max_caracteres, 5..=80, " caracteres"));

        subtitulo(ui, crate::i18n::tr("ESTANTE DE ARRASTRE"));
        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Mientras arrastras algo, déjalo en el estante de la barra y después sácalo hacia otra ventana. De los archivos solo guarda la ruta, no los copia, y nada sale de tu PC.")).small().color(texto())).wrap());
        ui.add_space(4.0);
        if let Some(w) = self.cfg.widgets.iter_mut().find(|w| w.id == "estante") {
            c |= fila(ui, crate::i18n::tr("Mostrar en la barra"), crate::i18n::tr("Si arrastras algo y te quedas un momento sobre el estante, se abre solo."), |ui| interruptor(ui, &mut w.activo));
        }
        c |= fila(ui, crate::i18n::tr("Vaciar al cerrar Vantel"), crate::i18n::tr("Si lo apagas, lo que dejaste en el estante sigue ahí la próxima vez."), |ui| interruptor(ui, &mut self.cfg.estante.vaciar_al_cerrar));
        c
    }

    /// Todas las apps de Vantel que abren archivos, en un solo lugar.
    fn predeterminadas(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::asociaciones as aso;
        titulo_seccion(ui, crate::i18n::tr("Apps predeterminadas"), crate::i18n::tr("Que al hacer doble clic tus archivos se abran con Vantel. Windows pide confirmarlo: en la página que se abre, toca «Establecer predeterminado»."));
        ui.add_space(6.0);
        // Preguntarle a Windows por cada extension en cada cuadro es caro: se mira cada dos segundos.
        thread_local! {
            static VISTO: std::cell::RefCell<Option<(std::time::Instant, Vec<Vec<&'static str>>)>> = const { std::cell::RefCell::new(None) };
        }
        let faltan = VISTO.with(|v| {
            let mut v = v.borrow_mut();
            if v.as_ref().is_none_or(|x| x.0.elapsed().as_secs() >= 2) {
                *v = Some((std::time::Instant::now(), aso::TIPOS.iter().map(|t| t.4.iter().copied().filter(|e| aso::app_que_abre(e) != Some(t.3)).collect()).collect()));
            }
            v.as_ref().map(|x| x.1.clone()).unwrap_or_default()
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        for ((_, _, app, _, exts), faltan) in aso::TIPOS.iter().zip(faltan) {
            let lista = |l: &[&str]| l.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join("  ");
            let detalle = if faltan.is_empty() {
                format!("{}  {}", crate::i18n::tr("Ya se abren con Vantel."), lista(exts))
            } else if faltan.len() == exts.len() {
                lista(exts)
            } else {
                crate::i18n::fmt("Con otra app: {}", &[&lista(&faltan)])
            };
            fila(ui, app, &detalle, |ui| {
                if faltan.is_empty() {
                    ui.label(RichText::new("✔").color(verde()));
                } else if ui.button(crate::i18n::tr("Hacer predeterminada…")).clicked() {
                    aso::abrir_pagina_windows(app);
                }
                false
            });
        }
        explorador_predeterminado(ui, &mut self.cfg.explorador)
    }

    /// Bloque comun de Notas y PDF: ofrecer Vantel en «Abrir con» y elegir la predeterminada.
    fn predeterminada(&mut self, ui: &mut egui::Ui, app: &str, tipos: &[(&str, &'static str)]) {
        subtitulo(ui, crate::i18n::tr("APLICACIÓN PREDETERMINADA"));
        ui.label(RichText::new(crate::i18n::tr("Windows protege la aplicación predeterminada: ningún programa puede cambiarla por su cuenta. Vantel se ofrece en «Abrir con» y te abre el diálogo oficial, donde eliges Vantel y marcas «Usar siempre».")).color(tenue()));
        ui.add_space(4.0);
        let mut reg = crate::asociaciones::registrado();
        if fila(ui, crate::i18n::tr("Ofrecer Vantel en «Abrir con»"), crate::i18n::tr("Vantel Notas para archivos de texto (.txt, .md, .log, .json…) y Vantel PDF para .pdf aparecen al elegir con qué abrir un archivo."), |ui| interruptor(ui, &mut reg)) {
            if reg {
                if !crate::asociaciones::registrar() {
                    crate::config::log("Ajustes: no se pudo registrar Vantel en Abrir con");
                }
            } else {
                crate::asociaciones::quitar_tipos();
            }
        }
        for (ext, nombre) in tipos {
            let actual = crate::asociaciones::quien_abre(ext);
            let es = actual == "Vantel" || actual == app;
            let detalle = if es { crate::i18n::tr("Ya se abren con Vantel.").to_string() } else { crate::i18n::fmt("Hoy se abren con: {}", &[&actual]) };
            fila(ui, crate::i18n::tr(nombre), &detalle, |ui| {
                if es {
                    ui.label(RichText::new("✔").color(verde()));
                } else if ui.button(crate::i18n::tr("Hacer predeterminada…")).clicked() {
                    crate::asociaciones::elegir_predeterminada(ext);
                }
                false
            });
        }
        if ui.button(crate::i18n::fmt("Abrir {} en Aplicaciones predeterminadas de Windows", &[&app])).clicked() {
            crate::asociaciones::abrir_pagina_windows(app);
        }
    }

    fn notas(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Vantel Notas"), crate::i18n::tr("Un bloc de notas rápido, con pestañas y el estilo de tu tema."));
        ui.add_space(4.0);
        if ui.button(crate::i18n::tr("Abrir Vantel Notas")).clicked() {
            if std::env::current_exe().is_ok() {
                let _ = std::process::Command::new(crate::asociaciones::exe_para("--notas")).arg("--notas").spawn();
            }
        }
        subtitulo(ui, crate::i18n::tr("TEXTO"));
        let n = &mut self.cfg.notas;
        c |= fila(ui, crate::i18n::tr("Letra"), crate::i18n::tr("Nombre de la fuente del texto. Vacío usa Cascadia Mono."), |ui| ui.add(egui::TextEdit::singleline(&mut n.fuente).hint_text("Cascadia Mono").desired_width(200.0)).changed());
        c |= fila(ui, crate::i18n::tr("Tamaño de la letra"), crate::i18n::tr("En puntos, con el zoom al 100 %."), |ui| ui.add(egui::Slider::new(&mut n.tam, 9.0..=28.0).step_by(1.0)).changed());
        c |= fila(ui, crate::i18n::tr("Ancho de la tabulación"), crate::i18n::tr("Cuántos espacios ocupa una tabulación."), |ui| ui.add(egui::Slider::new(&mut n.tab, 2..=8)).changed());
        c |= fila(ui, crate::i18n::tr("Tab escribe espacios"), crate::i18n::tr("La tecla Tab pone espacios en vez de una tabulación."), |ui| interruptor(ui, &mut n.espacios));
        self.predeterminada(ui, "Vantel Notas", &[("txt", crate::i18n::tr("Archivos de texto (.txt)")), ("md", "Markdown (.md)"), ("log", "Registros (.log)"), ("json", "JSON (.json)"), ("ini", crate::i18n::tr("Configuración (.ini)")), ("csv", crate::i18n::tr("Tablas (.csv)"))]);
        c
    }

    fn pdf(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Vantel PDF"), crate::i18n::tr("Abre, edita y firma tus PDF. Liviano, con modo oscuro e índice."));
        ui.add_space(4.0);
        if ui.button(crate::i18n::tr("Abrir Vantel PDF")).clicked() {
            if std::env::current_exe().is_ok() {
                let _ = std::process::Command::new(crate::asociaciones::exe_para("--pdf")).arg("--pdf").spawn();
            }
        }
        subtitulo(ui, crate::i18n::tr("LECTURA"));
        let p = &mut self.cfg.pdf;
        c |= fila(ui, crate::i18n::tr("Abrir en modo oscuro"), crate::i18n::tr("Los documentos se abren con colores invertidos para leer de noche (Ctrl+D lo cambia)."), |ui| interruptor(ui, &mut p.oscuro));
        c |= fila(ui, crate::i18n::tr("Recordar la página"), crate::i18n::tr("Cada documento vuelve a la página en que lo dejaste."), |ui| interruptor(ui, &mut p.recordar));
        c |= fila(ui, crate::i18n::tr("Mostrar el índice al abrir"), crate::i18n::tr("Si el documento trae índice y la ventana es ancha, se abre el panel lateral."), |ui| interruptor(ui, &mut p.indice));
        self.predeterminada(ui, "Vantel PDF", &[("pdf", "Documentos PDF (.pdf)")]);
        c
    }

    fn explorador(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Explorador de archivos"), crate::i18n::tr("El explorador propio de Vantel: pestañas, búsqueda al instante y el estilo de tu tema. Solo en Windows 11."));
        ui.add_space(4.0);
        if !crate::explorador::disponible() {
            ui.label(RichText::new(crate::i18n::tr("Requiere Windows 11: en este equipo no está disponible.")).color(tenue()));
            return false;
        }
        if ui.button(crate::i18n::tr("Abrir el explorador")).clicked() {
            if std::env::current_exe().is_ok() {
                let _ = std::process::Command::new(crate::asociaciones::exe_para("--explorador")).arg("--explorador").spawn();
            }
        }
        ui.add_space(6.0);
        let x = &mut self.cfg.explorador;
        c |= fila(ui, crate::i18n::tr("Abrir carpetas con Vantel"), crate::i18n::tr("Las carpetas que abres desde la barra, el dock, el menú Inicio y el buscador se abren en Vantel Archivos."), |ui| interruptor(ui, &mut x.predeterminado));
        c |= fila(ui, crate::i18n::tr("Empezar en «Este equipo»"), crate::i18n::tr("Al abrir el explorador sin una carpeta se muestran tus carpetas y todas las unidades con su espacio libre. Apagado, empieza en tu carpeta personal."), |ui| interruptor(ui, &mut x.inicio_equipo));
        c |= fila(ui, crate::i18n::tr("Calcular solo el tamaño de las carpetas"), crate::i18n::tr("Al entrar a una carpeta se mide cuánto pesa cada subcarpeta, en segundo plano y con prioridad baja. No se hace en unidades de red. Se aplica a las ventanas nuevas."), |ui| interruptor(ui, &mut x.tam_auto));
        c |= fila(ui, crate::i18n::tr("Densidad"), crate::i18n::tr("Alto de cada fila de la lista."), |ui| {
            let mut ch = false;
            let nombre = |d: &str| match d {
                "compacta" => crate::i18n::tr("Compacta"),
                "comoda" => crate::i18n::tr("Cómoda"),
                _ => crate::i18n::tr("Normal"),
            };
            egui::ComboBox::from_id_salt("explorador_densidad").selected_text(nombre(&x.densidad)).width(160.0).show_ui(ui, |ui| {
                for d in ["compacta", "normal", "comoda"] {
                    ch |= ui.selectable_value(&mut x.densidad, d.to_string(), nombre(d)).changed();
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("Mostrar archivos ocultos"), crate::i18n::tr("Incluye los archivos ocultos y de sistema (se ven más tenues)."), |ui| interruptor(ui, &mut x.ocultos));
        c |= fila(ui, crate::i18n::tr("Mostrar extensiones"), crate::i18n::tr("Muestra el final del nombre que indica el tipo (.pdf, .jpg…)."), |ui| interruptor(ui, &mut x.extensiones));
        c |= fila(ui, crate::i18n::tr("Carpetas primero"), crate::i18n::tr("Las carpetas van arriba de los archivos al ordenar."), |ui| interruptor(ui, &mut x.carpetas_primero));
        c |= fila(ui, crate::i18n::tr("Vista de íconos"), crate::i18n::tr("Muestra los archivos en cuadrícula con íconos grandes en vez de lista (también con Ctrl+Shift+6 y Ctrl+Shift+2 en el explorador)."), |ui| interruptor(ui, &mut x.iconos));

        subtitulo(ui, crate::i18n::tr("BÚSQUEDA EN TODAS PARTES"));
        ui.label(RichText::new(crate::i18n::tr("Escribe en el buscador del explorador y pulsa Enter. El índice cubre Escritorio, Documentos, Descargas, Imágenes, Música, Videos y tus favoritos; aquí puedes sumar otras carpetas.")).color(tenue()));
        ui.add_space(4.0);
        let mut quitar = None;
        for (i, r) in x.indice_extra.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(r);
                if ui.small_button(crate::i18n::tr("Quitar")).clicked() {
                    quitar = Some(i);
                }
            });
        }
        if let Some(i) = quitar {
            x.indice_extra.remove(i);
            c = true;
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Agregar carpeta…")).clicked() {
                if let Some(r) = elegir_carpeta() {
                    if !x.indice_extra.contains(&r) {
                        x.indice_extra.push(r);
                        c = true;
                    }
                }
            }
            if ui.button(crate::i18n::tr("Rearmar el índice")).on_hover_text(crate::i18n::tr("Se vuelve a recorrer todo la próxima vez que abras el explorador.")).clicked() {
                let _ = std::fs::remove_file(crate::config::carpeta().join("indice.txt"));
            }
        });

        subtitulo(ui, crate::i18n::tr("ETIQUETAS"));
        let id = egui::Id::new("nombres_etiquetas");
        let mut nombres: Vec<String> = ui.data_mut(|d| d.get_temp::<Vec<String>>(id)).unwrap_or_else(|| {
            let d = crate::explorador::biblioteca::cargar();
            (0..crate::explorador::biblioteca::colores_etiquetas(&d).len()).map(|i| crate::explorador::biblioteca::nombre_etiqueta(&d, i)).collect()
        });
        let cols = crate::explorador::biblioteca::colores_etiquetas(&crate::explorador::biblioteca::cargar());
        nombres.resize(cols.len().max(nombres.len()), String::new());
        for (i, rgb) in cols.iter().enumerate().filter(|(_, c)| **c != 0) {
            ui.horizontal(|ui| {
                let col = egui::Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, *rgb as u8);
                let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 6.0, col);
                let resp = ui.add(egui::TextEdit::singleline(&mut nombres[i]).desired_width(220.0));
                if resp.lost_focus() || (resp.changed() && !resp.has_focus()) {
                    crate::explorador::biblioteca::renombrar_etiqueta(i, &nombres[i]);
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(id, nombres));

        subtitulo(ui, crate::i18n::tr("RECIENTES Y FRECUENTES"));
        ui.label(RichText::new(crate::i18n::tr("Se anota solo lo que abres desde Vantel (explorador, Notas y PDF). Nada sale de tu equipo.")).color(tenue()));
        if ui.button(crate::i18n::tr("Borrar el historial")).clicked() {
            crate::explorador::biblioteca::olvidar_usos();
        }

        // ---- Asociaciones con Windows ----
        subtitulo(ui, crate::i18n::tr("ABRIR ARCHIVOS Y CARPETAS CON VANTEL"));
        ui.label(RichText::new(crate::i18n::tr("Para abrir archivos de texto o PDF con Vantel, mira Notas y PDF en el menú de la izquierda.")).color(tenue()));
        ui.add_space(4.0);
        let mut menu = crate::asociaciones::menu_carpetas();
        if fila(ui, crate::i18n::tr("«Abrir con Vantel Archivos» en las carpetas"), crate::i18n::tr("Agrega la opción al clic derecho de carpetas, unidades y el fondo de cada carpeta en el Explorador de Windows."), |ui| interruptor(ui, &mut menu)) {
            crate::asociaciones::fijar_menu_carpetas(menu);
        }
        c |= explorador_predeterminado(ui, &mut self.cfg.explorador);

        c
    }

    fn notch(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, "Notch", crate::i18n::tr("Una isla negra arriba al centro: la hora en reposo, se estira para avisos, volumen o música, y al abrirla tiene adentro los widgets que elijas."));
        ui.add_space(4.0);
        let fuentes = self.fuentes.clone();
        let n = &mut self.cfg.notch;
        // Diseño Notched: notch arriba (sin barra) y el dock abajo como un notch invertido.
        let mut aplicar = false;
        egui::Frame::new().fill(tarjeta()).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Notched").strong().size(15.0).color(texto()));
                    ui.label(RichText::new(crate::i18n::tr("Notch negro arriba y el dock abajo con forma de notch: íconos que se agrandan y efecto líquido. Negro puro, blanco nítido y verde menta, como el Mac. Después puedes cambiar colores y elegir barra o burbujas.")).small().color(tenue()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Aplicar")).color(if crate::tema::t().refinado { c32(crate::tema::sobre_acento()) } else { Color32::BLACK })).fill(verde()).corner_radius(egui::CornerRadius::same(8))).clicked() {
                        n.activo = true;
                        n.barra = "solo".into();
                        n.colores_auto = false;
                        n.auto_notch = false;
                        n.auto_dock = false;
                        n.color = "#000000".into();
                        n.opacidad = 1.0;
                        n.liquido = n.liquido.max(1.0);
                        aplicar = true;
                    }
                });
            });
        });
        ui.add_space(6.0);
        c |= fila(ui, crate::i18n::tr("Activado"), crate::i18n::tr("Lo del centro de la barra pasa a vivir dentro del notch."), |ui| interruptor(ui, &mut n.activo));

        let combo = |ui: &mut egui::Ui, id: &str, v: &mut String, ops: &[(&'static str, &'static str)]| -> bool {
            let mut ch = false;
            let actual = ops.iter().find(|o| o.0 == v.as_str()).map(|o| crate::i18n::tr(o.1)).unwrap_or_default();
            egui::ComboBox::from_id_salt(id).selected_text(actual).width(220.0).show_ui(ui, |ui| {
                for (k, nombre) in ops {
                    if ui.selectable_label(v.as_str() == *k, crate::i18n::tr(nombre)).clicked() {
                        *v = k.to_string();
                        ch = true;
                    }
                }
            });
            ch
        };
        c |= fila(ui, crate::i18n::tr("La barra"), crate::i18n::tr("Burbujas: tu barra queda en dos islas, a la izquierda y a la derecha, con el notch al centro. Solo notch: sin barra."), |ui| combo(ui, "notch_barra", &mut n.barra, &[("barra", crate::i18n::tr("Barra y notch")), ("burbujas", crate::i18n::tr("Burbujas y notch")), ("solo", crate::i18n::tr("Solo el notch"))]));
        c |= fila(ui, crate::i18n::tr("Cómo se abre"), crate::i18n::tr("Con clic, al pasar el mouse por encima, o al dejar el mouse encima un momento (no se abre sin querer)."), |ui| combo(ui, "notch_abrir", &mut n.abrir, &[("clic", crate::i18n::tr("Con clic")), ("hover", crate::i18n::tr("Al pasar el mouse")), ("espera", crate::i18n::tr("Pasar el mouse y esperar"))]));

        c |= fila(ui, crate::i18n::tr("Ocultar solo"), crate::i18n::tr("El notch se esconde en el borde de arriba. Vuelve al llevar el mouse ahí o cuando hay algo que avisar."), |ui| interruptor(ui, &mut n.ocultar));

        subtitulo(ui, crate::i18n::tr("EN REPOSO"));
        c |= fila(ui, crate::i18n::tr("Hora"), "", |ui| interruptor(ui, &mut n.hora));
        c |= fila(ui, crate::i18n::tr("Segundos"), "", |ui| interruptor(ui, &mut n.segundos));
        c |= fila(ui, crate::i18n::tr("Día y fecha"), "", |ui| interruptor(ui, &mut n.fecha));
        c |= fila(ui, crate::i18n::tr("Carátula de la música"), crate::i18n::tr("Si suena algo, la carátula aparece a la izquierda."), |ui| interruptor(ui, &mut n.caratula));
        c |= fila(ui, crate::i18n::tr("Ondas de música"), crate::i18n::tr("Barras que se mueven a la derecha mientras suena algo."), |ui| interruptor(ui, &mut n.ondas));
        c |= fila(ui, crate::i18n::tr("Solo música"), crate::i18n::tr("No se activa con videos de Instagram, TikTok, Facebook, X y otras redes, ni con clips cortos del navegador."), |ui| interruptor(ui, &mut n.solo_musica));

        subtitulo(ui, crate::i18n::tr("POR UN MOMENTO"));
        c |= fila(ui, crate::i18n::tr("Notificaciones"), crate::i18n::tr("El notch se estira con la app, el título y el texto (reemplaza al aviso flotante)."), |ui| interruptor(ui, &mut n.avisos));
        c |= fila(ui, crate::i18n::tr("Volumen"), crate::i18n::tr("Al cambiar el volumen se ve su barra dentro del notch."), |ui| interruptor(ui, &mut n.volumen));
        c |= fila(ui, crate::i18n::tr("Cambio de canción"), crate::i18n::tr("Carátula grande, título y artista."), |ui| interruptor(ui, &mut n.cancion));
        c |= fila(ui, crate::i18n::tr("Brillo"), crate::i18n::tr("Al cambiar el brillo con las teclas del portátil, se ve su barra."), |ui| interruptor(ui, &mut n.brillo));
        c |= fila(ui, crate::i18n::tr("Dispositivos"), crate::i18n::tr("Al conectar o desconectar audífonos Bluetooth o un pendrive USB."), |ui| interruptor(ui, &mut n.dispositivos));
        // Los que se silenciaron con «No mostrar más».
        let mut reactivar = None;
        for (i, nombre) in n.disp_silenciados.iter().enumerate() {
            fila(ui, nombre, crate::i18n::tr("No avisa al conectarse ni desconectarse."), |ui| {
                if ui.button(crate::i18n::tr("Volver a avisar")).clicked() {
                    reactivar = Some(i);
                }
                false
            });
        }
        if let Some(i) = reactivar {
            n.disp_silenciados.remove(i);
            c = true;
        }
        c |= fila(ui, crate::i18n::tr("Cuánto se queda a la vista"), crate::i18n::tr("Segundos que el notch muestra el volumen, el brillo, la canción o el dispositivo antes de volver a la hora. Los avisos se quedan un poco más."), |ui| ui.add(egui::Slider::new(&mut n.duracion, 1.0..=8.0).step_by(0.5).suffix(" s")).changed());

        subtitulo(ui, crate::i18n::tr("ABIERTO"));
        ui.label(RichText::new(crate::i18n::tr("Widgets que viven dentro del notch, como pestañas. El orden es el de la lista.")).small().color(tenue()));
        ui.add_space(4.0);
        let mut quitar = None;
        let mut subir = None;
        for (i, id) in n.widgets.iter().enumerate() {
            let nombre = crate::notch_vistas::nombre(id);
            fila(ui, &nombre, "", |ui| {
                if ui.button("✕").on_hover_text(crate::i18n::tr("Quitar")).clicked() {
                    quitar = Some(i);
                }
                if i > 0 && ui.button("↑").on_hover_text(crate::i18n::tr("Subir")).clicked() {
                    subir = Some(i);
                }
                false
            });
        }
        if let Some(i) = quitar {
            n.widgets.remove(i);
            c = true;
        }
        if let Some(i) = subir {
            n.widgets.swap(i, i - 1);
            c = true;
        }
        // Primero las vistas propias del notch y despues los widgets de Vantel que tienen panel.
        let disponibles: Vec<&'static str> = crate::notch_vistas::ESPECIALES
            .iter()
            .map(|e| e.0)
            .chain(crate::config::CATALOGO.iter().filter(|d| crate::desplegables::tiene(d.id)).map(|d| d.id))
            .filter(|id| *id != "portapapeles" && !n.widgets.iter().any(|w| w == id))
            .collect();
        if !disponibles.is_empty() {
            egui::ComboBox::from_id_salt("notch_agregar").selected_text(crate::i18n::tr("Agregar…")).width(260.0).show_ui(ui, |ui| {
                for id in disponibles {
                    if ui.selectable_label(false, crate::notch_vistas::nombre(id)).clicked() {
                        n.widgets.push(id.to_string());
                        c = true;
                    }
                }
            });
        }

        subtitulo(ui, crate::i18n::tr("ASPECTO"));
        c |= fila(ui, crate::i18n::tr("Letra"), crate::i18n::tr("Inter viene incluida en Vantel."), |ui| {
            let mut ch = false;
            egui::ComboBox::from_id_salt("notch_fuente").width(220.0).height(320.0).selected_text(n.fuente.clone()).show_ui(ui, |ui| {
                for f in &fuentes {
                    if ui.selectable_label(&n.fuente == f, f.as_str()).clicked() {
                        n.fuente = f.clone();
                        ch = true;
                    }
                }
            });
            ch
        });
        subtitulo(ui, crate::i18n::tr("COLORES"));
        c |= fila(ui, crate::i18n::tr("Color del notch"), crate::i18n::tr("Negro de fábrica, como el del Mac."), |ui| {
            let mut rgb = a_rgb(if n.color.is_empty() { "#000000" } else { &n.color });
            let r = ui.color_edit_button_srgb(&mut rgb).changed();
            if r {
                n.color = a_hex(rgb);
            }
            r
        });
        c |= fila(ui, crate::i18n::tr("Transparencia del notch"), crate::i18n::tr("0 % es sólido; más alto deja ver lo de atrás."), |ui| {
            let mut p = ((1.0 - n.opacidad) * 100.0).round() as u32;
            let r = deslizador(ui, &mut p, 0..=70, " %");
            if r {
                n.opacidad = 1.0 - p as f32 / 100.0;
            }
            r
        });
        ui.label(RichText::new(crate::i18n::tr("Color automático desde el fondo de pantalla (elige qué se colorea solo):")).small().color(tenue()));
        c |= fila(ui, crate::i18n::tr("Acento de Vantel"), crate::i18n::tr("Botones, barras de avance y lo activo toman el color de tu fondo. Apagado: verde menta."), |ui| interruptor(ui, &mut n.colores_auto));
        c |= fila(ui, crate::i18n::tr("Notch"), crate::i18n::tr("Negro con un toque del color del fondo."), |ui| interruptor(ui, &mut n.auto_notch));
        c |= fila(ui, crate::i18n::tr("Barra"), crate::i18n::tr("La barra toma un tinte suave del fondo."), |ui| interruptor(ui, &mut n.auto_barra));
        c |= fila(ui, crate::i18n::tr("Dock"), crate::i18n::tr("El dock toma un tinte oscuro del fondo."), |ui| interruptor(ui, &mut n.auto_dock));
        c |= fila(ui, crate::i18n::tr("Efecto líquido"), crate::i18n::tr("Cuánto se deforma y se desenfoca al cambiar. 0 es sobrio."), |ui| ui.add(egui::Slider::new(&mut n.liquido, 0.0..=2.0).step_by(0.1)).changed());
        if aplicar {
            let t = &mut self.cfg.barra_tareas;
            t.activa = true;
            t.forma = "notch".into();
            t.animacion_hover = "agrandar".into();
            t.aumento = t.aumento.max(1.6);
            t.color = "#000000".into();
            t.opacidad = 0.96;
            self.cfg.barra.estilo = "notched".into();
            self.cfg.barra.color = "#000000".into();
            self.cfg.barra.opacidad = 0.96;
            c = true;
        }
        c
    }

    fn paquetes(&mut self, ui: &mut egui::Ui) -> bool {
        let mut c = false;
        titulo_seccion(ui, crate::i18n::tr("Actualizar programas"), crate::i18n::tr("Revisa si tus programas tienen versión nueva con winget, Scoop, Chocolatey y pip (Python). Tú eliges qué actualizar desde Vantel Actualizador; las fuentes que no tengas instaladas se saltan solas."));
        ui.add_space(4.0);
        if let Some(w) = self.cfg.widgets.iter_mut().find(|w| w.id == "paquetes") {
            c |= fila(ui, crate::i18n::tr("Activado"), crate::i18n::tr("Muestra el widget en la barra y revisa en segundo plano. Apagado, no revisa nada."), |ui| interruptor(ui, &mut w.activo));
        }
        let p = &mut self.cfg.paquetes;
        c |= fila(ui, crate::i18n::tr("Revisar cada"), crate::i18n::tr("Cada cuánto busca versiones nuevas."), |ui| {
            let nombre = |h: u32| if h == 0 { crate::i18n::tr("Solo cuando lo pida").to_string() } else if h % 24 == 0 { crate::i18n::fmt("{} días", &[&(h / 24)]) } else { crate::i18n::fmt("{} horas", &[&h]) };
            let mut ch = false;
            egui::ComboBox::from_id_salt("paquetes_cada").selected_text(nombre(p.cada_horas)).width(190.0).show_ui(ui, |ui| {
                for h in [1, 2, 4, 6, 12, 24, 72, 168, 0] {
                    ch |= ui.selectable_value(&mut p.cada_horas, h, nombre(h)).changed();
                }
            });
            ch
        });
        c |= fila(ui, crate::i18n::tr("Avisar"), crate::i18n::tr("Muestra un aviso en la barra cuando hay actualizaciones nuevas."), |ui| interruptor(ui, &mut p.avisar));
        c |= fila(ui, crate::i18n::tr("Actualizar solo"), crate::i18n::tr("Instala todo lo que encuentre sin preguntar (lo ignorado nunca). Algunos programas igual pueden pedir permiso de administrador."), |ui| interruptor(ui, &mut p.auto));

        subtitulo(ui, crate::i18n::tr("FUENTES"));
        c |= fila(ui, "winget", crate::i18n::tr("El gestor de paquetes de Windows. Viene instalado en Windows 10 y 11."), |ui| interruptor(ui, &mut p.winget));
        c |= fila(ui, crate::i18n::tr("winget: elegir versiones desconocidas"), crate::i18n::tr("Los programas cuya versión winget no sabe leer (como Roblox) siempre aparecen en la lista. Con esto activado también entran elegidos y se actualizan solos; puede reinstalar algo que ya está al día."), |ui| interruptor(ui, &mut p.desconocidos));
        c |= fila(ui, "Scoop", crate::i18n::tr("Gestor de paquetes de línea de comandos, sin administrador."), |ui| interruptor(ui, &mut p.scoop));
        c |= fila(ui, "Chocolatey", crate::i18n::tr("Pide permiso de administrador (UAC) por cada programa que actualiza."), |ui| interruptor(ui, &mut p.choco));
        c |= fila(ui, "pip (Python)", crate::i18n::tr("Paquetes de Python instalados con pip."), |ui| interruptor(ui, &mut p.pip));

        subtitulo(ui, crate::i18n::tr("IGNORADOS"));
        if p.ignorados.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Ninguno. En Vantel Actualizador, toca Ignorar en un programa.")).small().color(tenue()));
        } else {
            let mut quitar = None;
            for (i, k) in p.ignorados.iter().enumerate() {
                c |= fila(ui, k, "", |ui| {
                    if ui.button(crate::i18n::tr("Volver a ofrecer")).clicked() {
                        quitar = Some(i);
                    }
                    false
                });
            }
            if let Some(i) = quitar {
                p.ignorados.remove(i);
                c = true;
            }
        }
        c
    }

    fn apoyar(&mut self, ui: &mut egui::Ui) {
        titulo_seccion(ui, crate::i18n::tr("Apoyar Vantel"), crate::i18n::tr("Vantel es gratis y su código es público para que cualquiera lo revise: todas sus funciones son para todos, sin planes ni candados. Si te sirve y quieres que siga creciendo, puedes apoyarlo."));
        ui.add_space(6.0);
        panel(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Haz una donación")).strong().color(verde()));
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Cada aporte, del monto que sea, paga horas de desarrollo y la firma del instalador. Donar no desbloquea nada: todo ya es tuyo.")).small().color(texto())).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Ko-fi").clicked() {
                    crate::abrir(URL_KOFI, "");
                }
                if ui.button("Mercado Pago").clicked() {
                    crate::abrir(URL_MP, "");
                }
                if ui.button(crate::i18n::tr("Todas las opciones")).clicked() {
                    crate::abrir(URL_DONAR, "");
                }
            });
        });
        ui.add_space(8.0);
        panel(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Comunidad en Discord")).strong());
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Pregunta, comparte tu escritorio, propone ideas y entérate primero de las versiones nuevas.")).small().color(texto())).wrap());
            ui.add_space(6.0);
            boton_discord(ui, crate::i18n::tr("Unirme al Discord"));
        });
        ui.add_space(8.0);
        panel(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Otras formas de ayudar")).strong());
            for t in [
                crate::i18n::tr("Dale una estrella al proyecto en GitHub y compártelo."),
                crate::i18n::tr("Reporta errores o propone ideas en GitHub Issues."),
                crate::i18n::tr("Aporta código, temas, traducciones o íconos con un pull request."),
            ] {
                ui.add(egui::Label::new(RichText::new(format!("•  {t}")).small().color(texto())).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("Abrir GitHub")).clicked() {
                    crate::abrir(URL_REPO, "");
                }
                if ui.button(crate::i18n::tr("Reportar un error")).clicked() {
                    crate::abrir(&format!("{URL_REPO}/issues"), "");
                }
            });
        });
    }

    fn acerca(&mut self, ui: &mut egui::Ui) {
        ui.label(self.logo_inicio(72.0));
        ui.add_space(6.0);
        ui.heading("Vantel");
        ui.label(RichText::new("by capataz.cl").size(15.0).color(verde()));
        ui.add_space(8.0);
        ui.label(crate::i18n::fmt("Versión {}", &[&env!("CARGO_PKG_VERSION")]));
        ui.hyperlink_to("capataz.cl", "https://capataz.cl");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::fmt("Código de soporte: {}", &[&crate::soporte::codigo()])).small().color(tenue()));
            boton_copiar(ui, "copiar_codigo_acerca", &crate::soporte::codigo());
        });
        ui.add_space(8.0);
        ui.label(RichText::new(crate::i18n::tr("© 2026 capataz.cl. Software libre bajo la licencia GNU GPL v3.0 o posterior.")).color(tenue()));
        ui.horizontal(|ui| {
            ui.hyperlink_to(crate::i18n::tr("Código fuente"), URL_REPO);
            ui.hyperlink_to(crate::i18n::tr("Apoyar Vantel"), URL_DONAR);
            ui.hyperlink_to("Discord", URL_DISCORD);
        });
        ui.add_space(14.0);
        ui.label(RichText::new(crate::i18n::tr("CRÉDITOS DE ÍCONOS")).small().strong().color(tenue()));
        for (pack, licencia, url) in [
            ("Phosphor Icons", "MIT", "https://phosphoricons.com"),
            ("Lucide", "ISC", "https://lucide.dev"),
            ("Tabler Icons", "MIT", "https://tabler.io/icons"),
            ("Material Symbols (Google)", "Apache 2.0", "https://fonts.google.com/icons"),
            ("Fluent UI System Icons (Microsoft)", "MIT", "https://github.com/microsoft/fluentui-system-icons"),
            ("MingCute Icon", "Apache 2.0", "https://www.mingcute.com"),
            ("Bootstrap Icons, © The Bootstrap Authors", "MIT", "https://icons.getbootstrap.com"),
        ] {
            ui.horizontal(|ui| {
                ui.hyperlink_to(pack, url);
                ui.label(RichText::new(format!("· licencia {licencia}")).small().color(tenue()));
            });
        }
    }
}

/// Aplica los colores, radios y bordes del tema a todos los controles de Configurar.
fn visuales(ctx: &egui::Context) {
    let t = crate::tema::t();
    let mut v = if t.claro { egui::Visuals::light() } else { egui::Visuals::dark() };
    let r = (8.0 * t.radio).round().clamp(0.0, 14.0) as u8;
    v.panel_fill = fondo();
    v.window_fill = tarjeta();
    v.extreme_bg_color = if t.claro { mezcla(fondo(), Color32::WHITE, 0.6) } else { mezcla(fondo(), texto(), 0.07) };
    v.selection.bg_fill = verde();
    v.selection.stroke = Stroke::new(1.0, texto());
    v.hyperlink_color = verde();
    v.override_text_color = Some(texto());
    let base = tarjeta();
    let encima = mezcla(base, texto(), 0.12);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = CornerRadius::same(r);
        w.fg_stroke = Stroke::new(1.0, texto());
    }
    v.widgets.inactive.bg_fill = mezcla(base, texto(), 0.06);
    v.widgets.inactive.weak_bg_fill = mezcla(base, texto(), 0.06);
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_fill = encima;
    v.widgets.hovered.weak_bg_fill = encima;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, mezcla(base, texto(), 0.28));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, borde());
    v.widgets.open.bg_fill = encima;
    v.widgets.open.weak_bg_fill = encima;
    v.selection.bg_fill = if t.refinado { mezcla(base, verde(), 0.18) } else if t.claro { mezcla(base, verde(), 0.35) } else { mezcla(base, verde(), 0.45) };
    v.slider_trailing_fill = true;
    v.window_stroke = Stroke::new(1.0, borde());
    v.widgets.active.bg_fill = verde();
    v.widgets.active.weak_bg_fill = verde();
    if t.refinado {
        // Presionado o con el teclado encima: un gris mas fuerte, asi el texto se sigue leyendo.
        let hundido = mezcla(base, texto(), 0.18);
        v.widgets.active.bg_fill = hundido;
        v.widgets.active.weak_bg_fill = hundido;
        v.widgets.active.bg_stroke = Stroke::new(2.0, verde());
        if t.claro {
            v.extreme_bg_color = mezcla(base, texto(), 0.05);
        }
    }
    v.window_corner_radius = CornerRadius::same(r.saturating_add(4));
    v.menu_corner_radius = CornerRadius::same(r.saturating_add(2));
    if t.refinado {
        // Design System: radios, profundidad y estados de los tokens (diseno.rs).
        use crate::diseno::{capa, elevacion, radio};
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(radio::CONTROL);
        }
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, mezcla(base, texto(), capa::BORDE_FUERTE));
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, mezcla(fondo(), texto(), capa::BORDE));
        v.window_stroke = Stroke::new(1.0, mezcla(tarjeta(), texto(), capa::BORDE));
        v.window_corner_radius = CornerRadius::same(radio::VENTANA);
        v.menu_corner_radius = CornerRadius::same(radio::PANEL);
        v.window_shadow = elevacion::sombra(3, t.claro);
        v.popup_shadow = elevacion::sombra(2, t.claro);
        // Lo seleccionado en listas y textos: un velo del acento que deja leer la letra.
        v.selection.bg_fill = mezcla(base, verde(), if t.claro { 0.16 } else { 0.22 });
        v.selection.stroke = Stroke::new(1.0, verde());
        // Los campos se hunden un poco respecto de la tarjeta y llevan borde de un pelo en reposo.
        v.text_edit_bg_color = Some(if t.claro { mezcla(base, texto(), 0.035) } else { mezcla(fondo(), texto(), 0.04) });
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, mezcla(base, texto(), capa::BORDE));
        v.faint_bg_color = mezcla(base, texto(), 0.025);
    }
    ctx.set_visuals(v);
}

impl eframe::App for Ajustes {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut cambio = false;
        crate::tema::fijar_forma(&self.cfg.barra.forma);
        crate::tema::fijar_seguir(self.cfg.barra.seguir_windows);
        crate::tema::fijar_color(&self.cfg.barra.color_mapple);
        crate::tema::fijar(&self.cfg.barra.estilo);
        visuales(ui.ctx());
        // Pestanas en fila arriba: cada una agrupa lo de una parte de Vantel.
        let pestana = pestana_de(self.seccion);
        egui::Panel::top("pestanas").frame(egui::Frame::new().fill(crate::kit::lateral()).inner_margin(Margin::symmetric(14, 10))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, (icono, nombre, primera)) in PESTANAS.iter().enumerate() {
                    let sel = i == pestana;
                    let suave = crate::tema::t().refinado;
                    let txt = RichText::new(crate::i18n::tr(nombre)).size(14.5).strong().color(if sel && !suave { c32(crate::tema::sobre_acento()) } else { texto() });
                    let ico = self.icono_txt(icono, 16.0).color(if sel && suave { verde() } else if sel { c32(crate::tema::sobre_acento()) } else { tenue() });
                    let mut job = egui::text::LayoutJob::default();
                    ico.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    RichText::new("  ").append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    txt.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    let b = egui::Button::new(job).fill(if sel && suave { mezcla(crate::kit::lateral(), texto(), 0.10) } else if sel { verde() } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(10)).min_size(egui::vec2(0.0, 34.0));
                    if ui.add(b).clicked() && !sel {
                        self.seccion = *primera;
                        self.agregando = None;
                        self.buscar_ajuste.clear();
                    }
                }
            });
        });
        egui::Panel::left("menu").exact_size(200.0).frame(egui::Frame::new().fill(crate::kit::lateral()).inner_margin(Margin::same(14))).show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(self.logo_inicio(26.0));
                ui.label(RichText::new("Vantel").size(20.0).strong().color(texto()));
            });
            ui.add_space(10.0);
            let caja = ui.add(egui::TextEdit::singleline(&mut self.buscar_ajuste).hint_text(crate::i18n::tr("Buscar un ajuste")).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)));
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                caja.request_focus();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.buscar_ajuste.clear();
            }
            if caja.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(o) = buscar_opciones(&self.buscar_ajuste).first() {
                    self.ir_a(o);
                }
            }
            ui.add_space(6.0);
            let grupos: [(usize, &str, &str, &str, &[(Seccion, &str)]); 6] = [
                (0, "", "", "", &[
                    (Seccion::Bienvenida, crate::i18n::tr("Empezar aquí")),
                    (Seccion::General, crate::i18n::tr("Idioma y arranque")),
                    (Seccion::Atajos, crate::i18n::tr("Atajos de teclado")),
                ]),
                (1, "", "", "", &[
                    (Seccion::Estilo, crate::i18n::tr("Tema")),
                    (Seccion::Apariencia, crate::i18n::tr("Letra y efectos")),
                    (Seccion::Iconos, crate::i18n::tr("Íconos")),
                    (Seccion::Tamano, crate::i18n::tr("Tamaño y forma")),
                    (Seccion::Fondos, crate::i18n::tr("Fondo de escritorio")),
                ]),
                (2, crate::i18n::tr("Barra superior"), crate::i18n::tr("Arriba de la pantalla"), "monitor", &[
                    (Seccion::Widgets, crate::i18n::tr("Widgets")),
                    (Seccion::Notch, crate::i18n::tr("Notch")),
                    (Seccion::Comportamiento, crate::i18n::tr("Comportamiento")),
                ]),
                (2, crate::i18n::tr("Opciones de widgets"), crate::i18n::tr("Ajustes de cada widget"), "estrella", &[
                    (Seccion::Notificaciones, crate::i18n::tr("Notificaciones")),
                    (Seccion::Clima, crate::i18n::tr("Clima")),
                    (Seccion::Multimedia, crate::i18n::tr("Música y sonido")),
                    (Seccion::Inicio, crate::i18n::tr("Menú Inicio")),
                    (Seccion::Alarmas, crate::i18n::tr("Alarmas")),
                    (Seccion::Portapapeles, crate::i18n::tr("Portapapeles")),
                    (Seccion::CuentaRegresiva, crate::i18n::tr("Cuenta regresiva")),
                    (Seccion::Energia, crate::i18n::tr("Plan de energía")),
                ]),
                (3, "", "", "", &[
                    (Seccion::Tareas, crate::i18n::tr("Dock")),
                ]),
                (4, "", "", "", &[
                    (Seccion::Explorador, crate::i18n::tr("Explorador de archivos")),
                    (Seccion::Notas, crate::i18n::tr("Notas")),
                    (Seccion::Pdf, crate::i18n::tr("PDF")),
                    (Seccion::Paquetes, crate::i18n::tr("Actualizar programas")),
                    (Seccion::Predeterminadas, crate::i18n::tr("Apps predeterminadas")),
                ]),
            ];
            let alto_reset = if self.confirmar_reset { 194.0 } else { 142.0 };
            egui::ScrollArea::vertical().max_height((ui.available_height() - alto_reset).max(100.0)).auto_shrink([false, false]).show(ui, |ui| {
                for (_, grupo, sub, icono, secciones) in grupos.into_iter().filter(|g| g.0 == pestana) {
                    let activo = secciones.iter().any(|(s, _)| *s == self.seccion);
                    // Cada grupo es una tarjeta propia con su icono y titulo, y sus paginas adentro.
                    egui::Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(if grupo.is_empty() { Margin::ZERO } else { Margin::symmetric(6, 0) })
                        .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if !grupo.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            ui.label(self.icono_txt(icono, 18.0).color(if activo { verde() } else { tenue() }));
                            ui.add(egui::Label::new(RichText::new(grupo).size(13.5).strong().color(texto())).truncate()).on_hover_text(sub);
                        });
                        ui.add_space(2.0);
                    }
                    if !grupo.is_empty() {
                        // Con dos grupos, la lista entera tiene que caber sin desplazarse.
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.spacing_mut().interact_size.y = 24.0;
                        ui.spacing_mut().button_padding.y = 2.0;
                    }
                    for &(s, n) in secciones {
                        let sel = self.seccion == s;
                        let txt = RichText::new(if grupo.is_empty() { n.to_string() } else { format!("   {n}") }).size(13.5).color(if sel { texto() } else { tenue() });
                        let btn = egui::Button::new(txt)
                            .wrap_mode(egui::TextWrapMode::Truncate)
                            .fill(if sel { mezcla(crate::kit::lateral(), texto(), 0.10) } else { Color32::TRANSPARENT })
                            .stroke(Stroke::NONE)
                            .min_size(egui::vec2(ui.available_width(), if grupo.is_empty() { 30.0 } else { 24.0 }));
                        let r = ui.add(btn);
                        if r.clicked() {
                            self.seccion = s;
                            self.agregando = None;
                            self.buscar_ajuste.clear();
                        }
                    }
                        });
                    ui.add_space(2.0);
                }
            });
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let ancho = ui.available_width();
                ui.spacing_mut().item_spacing.y = 3.0;
                if self.confirmar_reset {
                    // En un layout de abajo hacia arriba, lo primero que se agrega queda abajo.
                    if ui.add(egui::Button::new(crate::i18n::tr("Cancelar")).min_size(egui::vec2(ancho, 28.0))).clicked() {
                        self.confirmar_reset = false;
                    }
                    if ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Sí, volver a lo de fábrica")).color(Color32::WHITE)).fill(Color32::from_rgb(190, 70, 60)).min_size(egui::vec2(ancho, 28.0))).clicked() {
                        self.cfg = Config::default();
                        self.confirmar_reset = false;
                        cambio = true;
                    }
                    ui.label(RichText::new(crate::i18n::tr("Se pierden todos tus ajustes.")).small().color(tenue()));
                } else if ui.add(egui::Button::new(crate::i18n::tr("Restablecer todo")).min_size(egui::vec2(ancho, 32.0))).on_hover_text(crate::i18n::tr("Vuelve todos los ajustes a como venían de fábrica")).clicked() {
                    self.confirmar_reset = true;
                }
                ui.spacing_mut().button_padding.y = 2.0;
                for (s, n) in APARTE.iter().rev() {
                    let sel = self.seccion == *s;
                    let txt = RichText::new(crate::i18n::tr(n)).size(12.5).color(if sel { texto() } else { tenue() });
                    let b = egui::Button::new(txt).fill(if sel { mezcla(crate::kit::lateral(), texto(), 0.10) } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).min_size(egui::vec2(ancho, 23.0));
                    if ui.add(b).clicked() {
                        self.seccion = *s;
                        self.agregando = None;
                        self.buscar_ajuste.clear();
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(fondo()).inner_margin(Margin::same(22))).show(ui, |ui| {
            if !self.buscar_ajuste.trim().is_empty() {
                egui::ScrollArea::vertical().id_salt("resultados").auto_shrink([false, false]).show(ui, |ui| self.resultados_ajustes(ui));
                return;
            }
            egui::ScrollArea::vertical().id_salt(self.seccion as u8).auto_shrink([false, false]).show(ui, |ui| {
                cambio |= match self.seccion {
                    Seccion::Bienvenida => self.bienvenida(ui),
                    Seccion::General => self.general(ui),
                    Seccion::Predeterminadas => self.predeterminadas(ui),
                    Seccion::Estilo => self.estilo_barra(ui),
                    Seccion::Apariencia => self.apariencia(ui),
                    Seccion::Atajos => self.atajos(ui),
                    Seccion::Widgets => self.widgets(ui),
                    Seccion::Iconos => {
                        titulo_seccion(ui, crate::i18n::tr("Íconos de la barra superior"), crate::i18n::tr("El estilo, el tamaño y el color de los íconos de arriba. Los del dock se cambian aparte, en la pestaña Dock."));
                        self.iconos(ui)
                    }
                    Seccion::Tamano => self.tamano(ui),
                    Seccion::Comportamiento => self.comportamiento(ui),
                    Seccion::Tareas => self.tareas(ui),
                    Seccion::Energia => self.energia(ui),
                    Seccion::Clima => self.clima(ui),
                    Seccion::CuentaRegresiva => self.cuenta_regresiva(ui),
                    Seccion::Fondos => self.fondos(ui),
                    Seccion::Multimedia => self.multimedia(ui),
                    Seccion::Inicio => self.inicio(ui),
                    Seccion::Alarmas => self.alarmas(ui),
                    Seccion::Portapapeles => self.portapapeles(ui),
                    Seccion::Paquetes => self.paquetes(ui),
                    Seccion::Notch => self.notch(ui),
                    Seccion::Explorador => self.explorador(ui),
                    Seccion::Notas => self.notas(ui),
                    Seccion::Pdf => self.pdf(ui),
                    Seccion::Notificaciones => self.notificaciones(ui),
                    Seccion::Actualizar => self.actualizar(ui),
                    Seccion::Datos => self.datos(ui),
                    Seccion::Apoyar => {
                        self.apoyar(ui);
                        false
                    }
                    Seccion::Acerca => {
                        self.acerca(ui);
                        false
                    }
                };
            });
        });
        // Galeria para agregar widgets (ventana encima de todo).
        let ctx = ui.ctx().clone();
        cambio |= self.galeria(&ctx);
        // Mientras se arrastra un color o un deslizador se guarda como mucho cada 250 ms (antes se
        // guardaba en cada cuadro y la barra se recargaba sin parar); al soltar se guarda al tiro.
        if cambio {
            self.pendiente = true;
        }
        if self.pendiente {
            let arrastrando = ui.ctx().input(|i| i.pointer.any_down());
            if !arrastrando || self.ultimo_guardado.elapsed() >= std::time::Duration::from_millis(250) {
                config::guardar(&self.cfg);
                self.pendiente = false;
                self.ultimo_guardado = std::time::Instant::now();
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }
}

fn fuentes_del_sistema() -> Vec<String> {
    use windows::core::w;
    use windows::Win32::Graphics::DirectWrite::*;
    let mut v = Vec::new();
    unsafe {
        let Ok(f) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return v };
        let mut col: Option<IDWriteFontCollection> = None;
        if f.GetSystemFontCollection(&mut col, false).is_err() {
            return v;
        }
        let Some(col) = col else { return v };
        for i in 0..col.GetFontFamilyCount() {
            let Ok(fam) = col.GetFontFamily(i) else { continue };
            let Ok(nombres) = fam.GetFamilyNames() else { continue };
            let mut idx = 0u32;
            let mut existe = windows::Win32::Foundation::BOOL(0);
            let _ = nombres.FindLocaleName(w!("es-es"), &mut idx, &mut existe);
            if !existe.as_bool() {
                let _ = nombres.FindLocaleName(w!("en-us"), &mut idx, &mut existe);
                if !existe.as_bool() {
                    idx = 0;
                }
            }
            let Ok(largo) = nombres.GetStringLength(idx) else { continue };
            let mut buf = vec![0u16; largo as usize + 1];
            if nombres.GetString(idx, &mut buf).is_ok() {
                v.push(String::from_utf16_lossy(&buf[..largo as usize]));
            }
        }
    }
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    v
}

/// Cuantos iconos trae un programa (.exe o .dll). 0 si no es un programa.
fn cantidad_iconos(ruta: &str) -> u32 {
    let r = ruta.to_lowercase();
    if !(r.ends_with(".exe") || r.ends_with(".dll")) {
        return 0;
    }
    unsafe { windows::Win32::UI::Shell::ExtractIconExW(&windows::core::HSTRING::from(ruta), -1, None, None, 0) }
}

/// Como `fila`, pero los controles van debajo del texto, de izquierda a derecha y partiendose en
/// lineas si no caben. Para opciones largas (varios botones o colores).
fn fila_abajo(ui: &mut egui::Ui, titulo: &str, ayuda: &str, control: impl FnOnce(&mut egui::Ui) -> bool) -> bool {
    let t = crate::tema::t();
    let mut cambio = false;
    let resp = egui::Frame::new()
        .fill(if t.claro || t.refinado { tarjeta() } else { Color32::from_rgb(26, 26, 31) })
        .stroke(Stroke::new(1.0, if t.claro || t.refinado { borde() } else { Color32::from_rgb(40, 40, 47) }))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(titulo).strong().color(texto())).wrap());
            if !ayuda.is_empty() {
                ui.add(egui::Label::new(RichText::new(ayuda).small().color(tenue())).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                cambio = control(ui);
            });
        });
    senalar(ui, titulo, &resp.response);
    cambio
}

/// Titulo de un paso numerado ("1  Que quieres de fondo") con su explicacion.
fn paso(ui: &mut egui::Ui, n: &str, titulo: &str, ayuda: &str) {
    ui.horizontal(|ui| {
        if !n.is_empty() {
            let (r, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 13.0, verde());
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(14.0), fondo());
            ui.add_space(4.0);
        }
        ui.label(RichText::new(titulo).size(16.0).strong().color(texto()));
    });
    if !ayuda.is_empty() {
        ui.label(RichText::new(ayuda).small().color(tenue()));
    }
    ui.add_space(6.0);
}

/// Controles de las formas en movimiento (cual, colores, cantidad, rapidez, tamano, intensidad).
fn ajustes_formas(ui: &mut egui::Ui, f: &mut crate::config::Fondos, con_colores: bool) -> bool {
    let mut c = false;
    let actual = crate::fondo_vivo::ANIMACIONES.iter().find(|a| a.0 == f.animacion).copied().unwrap_or(crate::fondo_vivo::ANIMACIONES[0]);
    c |= fila(ui, crate::i18n::tr("Formas"), crate::i18n::tr(actual.2), |ui| {
        let mut ch = false;
        egui::ComboBox::from_id_salt("fondo_anim").selected_text(crate::i18n::tr(actual.1)).width(220.0).show_ui(ui, |ui| {
            for (k, n, _) in crate::fondo_vivo::ANIMACIONES {
                let n = crate::i18n::tr(n);
                ch |= ui.selectable_value(&mut f.animacion, k.to_string(), n).changed();
            }
        });
        ch
    });
    if f.animacion == "ninguna" {
        return c;
    }
    if f.animacion == "capas" {
        c |= fila(ui, crate::i18n::tr("Fondo oscuro"), crate::i18n::tr("Deja el cielo casi negro y las olas más profundas, con los mismos colores."), |ui| interruptor(ui, &mut f.olas_oscuras));
    }
    if con_colores {
        c |= colores_formas(ui, f);
    }
    let que = if f.animacion == "capas" { crate::i18n::tr("Cuántas capas de olas.") } else { crate::i18n::tr("Cuántas formas hay a la vez.") };
    c |= fila(ui, crate::i18n::tr("Cantidad"), que, |ui| deslizador(ui, &mut f.cantidad, 1..=80, ""));
    let mut vel = (f.velocidad * 100.0).round() as u32;
    if fila(ui, crate::i18n::tr("Rapidez"), crate::i18n::tr("100 % es lo normal. Más bajo = más calmado."), |ui| deslizador(ui, &mut vel, 5..=400, " %")) {
        f.velocidad = vel as f32 / 100.0;
        c = true;
    }
    let mut tam = (f.tamano * 100.0).round() as u32;
    if fila(ui, crate::i18n::tr("Tamaño"), crate::i18n::tr("En las capas, qué tan altas son las olas."), |ui| deslizador(ui, &mut tam, 20..=300, " %")) {
        f.tamano = tam as f32 / 100.0;
        c = true;
    }
    let mut op = (f.opacidad * 100.0).round() as u32;
    if fila(ui, crate::i18n::tr("Intensidad"), crate::i18n::tr("Qué tan visibles son las formas. Bajo = sutil."), |ui| deslizador(ui, &mut op, 5..=100, " %")) {
        f.opacidad = op as f32 / 100.0;
        c = true;
    }
    c
}

/// Fila con los colores de las formas: cambiar, quitar o sumar.
fn colores_formas(ui: &mut egui::Ui, f: &mut crate::config::Fondos) -> bool {
    let mut c = false;
    c |= fila_abajo(ui, crate::i18n::tr("Colores"), crate::i18n::tr("Las formas usan estos colores, en este orden. Clic en un color para cambiarlo."), |ui| {
        let mut ch = false;
        let mut quitar = None;
        for (i, col) in f.colores.iter_mut().enumerate() {
            let mut rgb = a_rgb(col);
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *col = a_hex(rgb);
                ch = true;
            }
            if ui.small_button("×").on_hover_text(crate::i18n::tr("Quitar este color")).clicked() {
                quitar = Some(i);
            }
        }
        if let Some(i) = quitar.filter(|_| f.colores.len() > 1) {
            f.colores.remove(i);
            ch = true;
        }
        if f.colores.len() < 6 && ui.button(crate::i18n::tr("+ Color")).clicked() {
            f.colores.push("#FFFFFF".into());
            ch = true;
        }
        ch
    });
    c
}

/// Para imagen, video o carpeta: si se le suman formas en movimiento encima.
fn formas_encima(ui: &mut egui::Ui, f: &mut crate::config::Fondos, c: &mut bool) {
    egui::CollapsingHeader::new(RichText::new(crate::i18n::tr("Sumarle movimiento encima (opcional)")).strong().color(texto())).default_open(f.animacion != "ninguna").show(ui, |ui| {
        ui.label(RichText::new(crate::i18n::tr("Vantel puede dibujar formas en movimiento sobre tu imagen o video. Elige \"Sin formas\" para dejarlo tal cual.")).small().color(tenue()));
        *c |= ajustes_formas(ui, f, true);
    });
}

fn c32_hex(hex: &str, a: f32) -> Color32 {
    let [r, g, b] = a_rgb(hex);
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn c32_rgb((r, g, b): (f32, f32, f32), a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Relleno bajo una linea (de la linea hasta el borde de abajo del recuadro), como una franja de triangulos.
fn relleno_bajo(p: &egui::Painter, r: egui::Rect, puntos: &[egui::Pos2], color: Color32) {
    let mut m = egui::Mesh::default();
    for q in puntos {
        m.colored_vertex(*q, color);
        m.colored_vertex(egui::pos2(q.x, r.bottom()), color);
    }
    for i in 0..puntos.len().saturating_sub(1) as u32 {
        let a = i * 2;
        m.add_triangle(a, a + 1, a + 2);
        m.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(m));
}

/// Vista previa del fondo, dibujada con lo mismo que usa el escritorio (aproximado: sin desenfoque real).
fn vista_fondo(p0: &egui::Painter, r: egui::Rect, f: &crate::config::Fondos, t: f32, grande: bool) {
    use crate::fondo_vivo::{azar, onda_capa, paleta};
    let p = p0.with_clip_rect(r);
    let cr = CornerRadius::same(10);
    let (w, h) = (r.width(), r.height());
    let lado = w.min(h);
    let tt = t * f.velocidad.clamp(0.05, 5.0) * 10.0;
    let op = f.opacidad.clamp(0.0, 1.0);
    let tam = f.tamano.clamp(0.2, 4.0);
    let n = f.cantidad.clamp(1, 120);
    let col = |i: u32| -> String { f.colores.get(i as usize % f.colores.len().max(1)).cloned().unwrap_or_else(|| "#7C5CFF".to_string()) };
    p.rect_filled(r, cr, c32_hex(&f.color_fondo, 1.0));
    // Imagen, video o carpeta: no se carga el archivo aqui; se muestra un recuadro que lo representa.
    if f.tipo != "generado" {
        p.rect_filled(r, cr, Color32::from_rgb(38, 44, 56));
        let txt = match f.tipo.as_str() {
            "imagen" => crate::i18n::tr("Tu imagen"),
            "video" => crate::i18n::tr("Tu video"),
            _ => crate::i18n::tr("Tu carpeta"),
        };
        p.text(r.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(if grande { 18.0 } else { 11.0 }), Color32::from_white_alpha(120));
    }
    let en = |x: f32, y: f32| egui::pos2(r.left() + x, r.top() + y);
    match f.animacion.as_str() {
        "capas" => {
            let k = n.clamp(2, 10);
            // Cielo: degradado vertical.
            let mut m = egui::Mesh::default();
            let (a, b) = (c32_rgb(crate::fondo_vivo::paleta_olas(f, 0.0), 1.0), c32_rgb(crate::fondo_vivo::paleta_olas(f, 0.18), 1.0));
            m.colored_vertex(r.left_top(), a);
            m.colored_vertex(r.right_top(), a);
            m.colored_vertex(egui::pos2(r.left(), r.center().y), b);
            m.colored_vertex(egui::pos2(r.right(), r.center().y), b);
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 3, 2);
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(r.left(), r.center().y), r.right_bottom()), CornerRadius::ZERO, b);
            p.add(egui::Shape::mesh(m));
            for i in 0..k {
                let pts: Vec<egui::Pos2> = (0..=48).map(|j| {
                    let u = j as f32 / 48.0;
                    en(u * w, onda_capa(i, k, u, tt, tam) * h)
                }).collect();
                relleno_bajo(&p, r, &pts, c32_rgb(crate::fondo_vivo::paleta_olas(f, (i + 1) as f32 / k as f32), op.max(0.35)));
            }
        }
        "aurora" => {
            for i in 0..n {
                let (fx, fy) = (0.05 + azar(i, 1) * 0.08, 0.04 + azar(i, 2) * 0.07);
                let cx = w * (0.5 + 0.42 * (tt * fx + azar(i, 3) * 6.28).sin());
                let cy = h * (0.5 + 0.40 * (tt * fy + azar(i, 4) * 6.28).cos());
                let rad = lado * (0.25 + azar(i, 5) * 0.25) * tam;
                // Sin degradado radial en la vista previa: circulos concentricos cada vez mas tenues.
                for k in 0..6 {
                    let q = 1.0 - k as f32 / 6.0;
                    p.circle_filled(en(cx, cy), rad * q, c32_hex(&col(i), op * 0.12));
                }
            }
        }
        "degradado" => {
            let ang = tt * 0.08;
            let kk = f.colores.len().max(1) as f32;
            let u = (tt * 0.05).rem_euclid(kk) / kk;
            let (a, b) = (c32_rgb(paleta(&f.colores, u), op), c32_rgb(paleta(&f.colores, (u + 0.5).fract()), op));
            let mut m = egui::Mesh::default();
            // Cada esquina toma el color segun su posicion a lo largo de la direccion del degradado.
            let (dx, dy) = (ang.cos(), ang.sin());
            for q in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
                let s = (((q.x - r.center().x) / w * dx + (q.y - r.center().y) / h * dy) + 0.5).clamp(0.0, 1.0);
                m.colored_vertex(q, Color32::from_rgba_unmultiplied(
                    (a.r() as f32 + (b.r() as f32 - a.r() as f32) * s) as u8,
                    (a.g() as f32 + (b.g() as f32 - a.g() as f32) * s) as u8,
                    (a.b() as f32 + (b.b() as f32 - a.b() as f32) * s) as u8,
                    255,
                ));
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 3, 2);
            p.add(egui::Shape::mesh(m));
        }
        "ondas" => {
            let capas = n.clamp(1, 8);
            for i in 0..capas {
                let base = h * (0.45 + 0.5 * (i as f32 + 1.0) / (capas as f32 + 1.0));
                let amp = h * 0.05 * tam * (0.6 + azar(i, 1));
                let largo = w / (1.0 + azar(i, 2) * 1.5);
                let fase = tt * (0.3 + azar(i, 3) * 0.4) * if i % 2 == 0 { 1.0 } else { -1.0 };
                let pts: Vec<egui::Pos2> = (0..=48).map(|j| {
                    let x = w * j as f32 / 48.0;
                    en(x, base + amp * (x / largo * 6.28 + fase).sin())
                }).collect();
                relleno_bajo(&p, r, &pts, c32_hex(&col(i), op * 0.55));
            }
        }
        "burbujas" => {
            for i in 0..n {
                let vel = 0.015 + azar(i, 1) * 0.03;
                let rad = lado * (0.01 + azar(i, 2) * 0.035) * tam * 2.0;
                let y = h + rad - ((tt * vel + azar(i, 3)) % 1.0) * (h + 2.0 * rad);
                let x = w * azar(i, 4) + (tt * 0.6 + azar(i, 5) * 6.28).sin() * rad * 1.5;
                p.circle(en(x, y), rad, c32_hex(&col(i), op * 0.25), Stroke::new(1.0, c32_hex(&col(i), op * 0.7)));
            }
        }
        "particulas" => {
            let n = n.max(10).min(80);
            let pts: Vec<egui::Pos2> = (0..n).map(|i| {
                let vx = (azar(i, 1) - 0.5) * 0.02;
                let vy = (azar(i, 2) - 0.5) * 0.02;
                en(((azar(i, 3) + tt * vx).rem_euclid(1.0)) * w, ((azar(i, 4) + tt * vy).rem_euclid(1.0)) * h)
            }).collect();
            let alcance = lado * 0.16 * tam * 1.6;
            for (i, a) in pts.iter().enumerate() {
                for b in pts.iter().skip(i + 1) {
                    let d = a.distance(*b);
                    if d < alcance {
                        p.line_segment([*a, *b], Stroke::new(0.8, c32_hex(&col(0), op * (1.0 - d / alcance) * 0.6)));
                    }
                }
            }
            for (i, q) in pts.iter().enumerate() {
                p.circle_filled(*q, 1.5 + azar(i as u32, 5) * 1.5, c32_hex(&col(i as u32), op));
            }
        }
        "anillos" => {
            let max = (w * w + h * h).sqrt() / 2.0;
            let k = n.min(24);
            for i in 0..k {
                let q = (tt * 0.012 + i as f32 / k as f32).rem_euclid(1.0);
                p.circle_stroke(r.center(), q * max, Stroke::new((lado * 0.012 * tam).max(1.0), c32_hex(&col(i), op * (1.0 - q))));
            }
        }
        "neon" => {
            let k = n.clamp(1, 12);
            for i in 0..k {
                let pts: Vec<egui::Pos2> = (0..=60).map(|j| {
                    let u = j as f32 / 60.0;
                    en(u * w, crate::fondo_vivo::linea_neon(i, k, u, tt, tam) * h)
                }).collect();
                let escala = if grande { 1.0 } else { 0.5 };
                for (ancho, a) in [(10.0, 0.07), (5.0, 0.16), (2.4, 0.35), (1.0, 1.0)] {
                    p.add(egui::Shape::line(pts.clone(), Stroke::new(ancho * escala, c32_hex(&col(i), a * op))));
                }
            }
        }
        _ => {}
    }
    // El desenfoque no se puede mostrar aqui; se sugiere con un velo claro proporcional.
    if f.desenfoque > 3.0 {
        p.rect_filled(r, cr, Color32::from_white_alpha(((f.desenfoque / 80.0).min(1.0) * 18.0) as u8));
    }
    if f.oscuridad > 0.005 {
        p.rect_filled(r, cr, Color32::from_black_alpha((f.oscuridad.clamp(0.0, 0.95) * 255.0) as u8));
    }
}

/// Ventana de Windows para elegir un sonido .wav.
/// Dialogo para guardar una exportacion (.vantel).
fn elegir_guardar() -> Option<String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Vantel Ajustes"), pszSpec: w!("*.vantel") }];
        let _ = d.SetFileTypes(&f);
        let _ = d.SetDefaultExtension(w!("vantel"));
        let _ = d.SetFileName(&HSTRING::from("mi-vantel.vantel"));
        d.Show(None).ok()?;
        let r = d.GetResult().ok()?;
        let p = r.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Dialogo para abrir una exportacion (.vantel).
pub(crate) fn elegir_carpeta() -> Option<String> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS);
        d.Show(None).ok()?;
        let r = d.GetResult().ok()?;
        let p = r.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn elegir_archivo_vantel() -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let f = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Vantel Ajustes"), pszSpec: w!("*.vantel") }];
        let _ = d.SetFileTypes(&f);
        d.Show(None).ok()?;
        let r = d.GetResult().ok()?;
        let p = r.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn elegir_wav() -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let tipos = [COMDLG_FILTERSPEC { pszName: crate::i18n::w("Sonidos WAV"), pszSpec: w!("*.wav") }];
        let _ = d.SetFileTypes(&tipos);
        let _ = d.SetTitle(crate::i18n::w("Elige el sonido del aviso"));
        d.Show(None).ok()?;
        let item = d.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        r
    }
}

/// Ventana de Windows para elegir el fondo: un video, una imagen o una carpeta.
fn elegir_ruta(video: bool, carpeta: bool) -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if carpeta {
            let o = d.GetOptions().unwrap_or_default();
            let _ = d.SetOptions(o | FOS_PICKFOLDERS);
            let _ = d.SetTitle(crate::i18n::w("Elige la carpeta de fondos"));
        } else if video {
            let tipos = [
                COMDLG_FILTERSPEC { pszName: w!("Videos"), pszSpec: w!("*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm") },
                COMDLG_FILTERSPEC { pszName: crate::i18n::w("Todos los archivos"), pszSpec: w!("*.*") },
            ];
            let _ = d.SetFileTypes(&tipos);
            let _ = d.SetTitle(crate::i18n::w("Elige el video"));
        } else {
            let tipos = [
                COMDLG_FILTERSPEC { pszName: crate::i18n::w("Imágenes"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.jfif") },
                COMDLG_FILTERSPEC { pszName: crate::i18n::w("Todos los archivos"), pszSpec: w!("*.*") },
            ];
            let _ = d.SetFileTypes(&tipos);
            let _ = d.SetTitle(crate::i18n::w("Elige la imagen"));
        }
        d.Show(None).ok()?;
        let item = d.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        r
    }
}

/// Ventana de Windows para elegir una imagen.
fn elegir_imagen() -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let tipos = [
            COMDLG_FILTERSPEC { pszName: crate::i18n::w("Imágenes e íconos"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.ico;*.bmp;*.exe") },
            COMDLG_FILTERSPEC { pszName: crate::i18n::w("Todos los archivos"), pszSpec: w!("*.*") },
        ];
        let _ = d.SetFileTypes(&tipos);
        let _ = d.SetTitle(crate::i18n::w("Elige el ícono"));
        d.Show(None).ok()?;
        let item = d.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let r = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        r
    }
}

fn nombre_zona(z: &str) -> &'static str {
    match z {
        "izquierda" => crate::i18n::tr("Izquierda"),
        "centro" => crate::i18n::tr("Centro"),
        "flecha" => crate::i18n::tr("Íconos ocultos"),
        _ => crate::i18n::tr("Derecha"),
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    for sec in ["tema", "dock", "notch", "bienvenida", "atajos", "buscando", "tamano", "general", "explorador", "widgets", "datos"] {
        let mut a = Ajustes::nuevo(None, Some(sec));
        a.cfg.barra.estilo = tema.into();
        if sec == "buscando" {
            a.buscar_ajuste = "calendario".into();
        }
        if sec == "tamano" {
            OBJETIVO.with(|x| *x.borrow_mut() = Some((crate::i18n::tr("TAMAÑO DE CADA WIDGET").to_string(), None)));
        }
        crate::kit_foto::foto(&format!("ajustes-{sec}-{tema}"), 1040, 720, tema, |ui| {
            a.pendiente = false;
            eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest());
        });
    }
    use crate::actualizacion::Situacion;
    for (n, s) in [("aldia", Situacion::AlDia), ("disponible", Situacion::Disponible(9, 0, 1)), ("lista", Situacion::Lista(42))] {
        let mut a = Ajustes::nuevo(None, Some("actualizar"));
        a.cfg.barra.estilo = tema.into();
        a.actualizar = Some((s, std::time::Instant::now()));
        crate::kit_foto::foto(&format!("ajustes-actualizar-{n}-{tema}"), 1040, 720, tema, |ui| {
            a.pendiente = false;
            eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest());
        });
    }
}

#[cfg(test)]
mod pruebas_buscador {
    use super::*;

    #[test]
    fn encuentra_como_habla_la_gente() {
        let primera = |q: &str| buscar_opciones(q).first().map(|o| o.1);
        assert_eq!(primera("flow launcher"), Some("Atajo del buscador"));
        assert_eq!(primera("tamano calendario"), Some("TAMAÑO DE CADA WIDGET"));
        assert_eq!(primera("autoinicio"), Some("Abrir Vantel al iniciar Windows (recomendado)"));
        assert!(buscar_opciones("atajo").iter().any(|o| o.1 == "Atajo del buscador"));
        assert!(buscar_opciones("  ").is_empty() && buscar_opciones("zzzz").is_empty());
    }
}

/// Interruptor para usar el explorador de Vantel en lugar del de Windows. True si cambio la config.
fn explorador_predeterminado(ui: &mut egui::Ui, x: &mut crate::config::Explorador) -> bool {
    if !crate::explorador::disponible() {
        return false;
    }
    let c = fila(ui, crate::i18n::tr("Usar Vantel como explorador de archivos"), crate::i18n::tr("Reemplaza al Explorador de Windows en todo el equipo: doble clic en carpetas, Win+E, la barra de tareas y las carpetas que abren otros programas. El Panel de control y los teléfonos siguen en el de Windows. Se deshace al apagarlo o al desinstalar."), |ui| interruptor(ui, &mut x.reemplazar));
    ui.label(RichText::new(crate::i18n::tr("Windows no incluye los exploradores de archivos en «Aplicaciones predeterminadas»: se elige aquí.")).color(tenue()));
    c
}

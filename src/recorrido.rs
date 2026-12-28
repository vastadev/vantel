//! Recorrido por todo lo que trae Vantel: un dibujo animado por parada, que hace y un boton para
//! probarlo. Se abre solo la primera vez que corre una version nueva (al instalar y al actualizar:
//! la actualizacion es silenciosa, asi que no puede mostrarlo el instalador). Tambien esta en
//! Ajustes > Inicio.
//!
//! En cada version grande se cambian las PARADAS; los arreglos (2.0.1) no lo vuelven a abrir.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, RichText, Stroke, StrokeKind, TextureHandle};

use crate::asociaciones::{self as aso, APPS};
use crate::i18n::tr;
use crate::kit;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn marca() -> PathBuf {
    crate::config::carpeta().join("recorrido.txt")
}

/// «2.0.1» → (2, 0)
fn serie(v: &str) -> Option<(u32, u32)> {
    let mut p = v.trim().split('.').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??))
}

/// Lo abre si esta version (sin contar los arreglos) todavia no se mostro en este equipo.
/// A quien recien llega le abre el asistente, que ofrece el recorrido al final.
pub fn al_iniciar(nuevo: bool) {
    let visto = std::fs::read_to_string(marca()).ok().and_then(|t| serie(&t));
    if visto >= serie(VERSION) {
        return;
    }
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    let _ = std::fs::write(marca(), VERSION);
    if nuevo || visto.is_none() {
        crate::asistente::abrir();
    } else if let Ok(exe) = std::env::current_exe() {
        // Ya conoce Vantel: directo a lo nuevo, no a todas las paradas desde el principio.
        let _ = std::process::Command::new(exe).args(["--recorrido", "--novedades"]).spawn();
    }
}

pub fn abrir() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--recorrido").spawn();
    }
}

/// Lo que hace el boton de una parada.
#[derive(Clone, Copy)]
enum Probar {
    App(&'static str, &'static str),
    Ajustes(&'static str, &'static str),
}

struct Parada {
    icono: &'static str,
    nombre: &'static str,
    titulo: &'static str,
    texto: &'static str,
    /// Tecla que lo abre, si tiene.
    teclas: &'static [&'static str],
    datos: &'static [&'static str],
    /// Que se gana frente a usar programas sueltos. Solo cosas que se puedan comprobar.
    ventaja: &'static str,
    probar: &'static [Probar],
    escena: fn(&Escena),
}

const PARADAS: [Parada; 18] = [
    Parada { icono: "casa", nombre: "Bienvenida", titulo: "Esto es Vantel 2", texto: "Una barra, un dock y apps que trabajan juntas. Date una vuelta por las que te interesen.", teclas: &["←", "→"], datos: &["Recorre con las flechas o elige una parada a la izquierda.", "Puedes volver cuando quieras desde Ajustes > Inicio.", "Está hecho para Windows 11. En Windows 10 podría funcionar, pero no está pensado para él."], ventaja: "", probar: &[], escena: bienvenida },
    Parada { icono: "cohete", nombre: "Novedades", titulo: "Lo nuevo de la 2.10", texto: "Llega Vantel Cleaner, el buscador ahora también hace cosas y tus íconos se ven igual en todas las apps.", teclas: &[], datos: &["Desinstalador, Actualizador y Espacio se juntaron en Cleaner: cada uno es una página.", "Las notas rápidas de la barra ahora se abren en Vantel Notas, con tus demás notas.", "Archivos, PDF, Imágenes, Música, Video, Mail y Descargas traen funciones nuevas: están en sus paradas."], ventaja: "No perdiste nada: tus notas, tus pendientes y tu configuración siguen donde estaban.", probar: &[Probar::App("--cleaner", "Abrir Vantel Cleaner"), Probar::Ajustes("iconos", "Elegir los íconos")], escena: novedades },
    Parada { icono: "rayo", nombre: "Por qué Vantel", titulo: "Una instalación en lugar de doce", texto: "Barra, dock, explorador, buscador, lector de PDF, descargas, correo, música, video y limpieza comparten un solo programa.", teclas: &[], datos: &["Hecho en Rust y dibujado por la tarjeta gráfica: las ventanas no cargan un navegador por dentro.", "Cada app corre solo mientras la usas. Al cerrarla, devuelve toda su memoria."], ventaja: "Con programas sueltos tendrías doce instaladores, doce actualizadores y doce diseños. Aquí hay uno, sin cuentas ni publicidad.", probar: &[], escena: por_que },
    Parada { icono: "deslizadores", nombre: "Notch", titulo: "Todo a mano, arriba al centro", texto: "Wi-Fi, sonido, brillo, agenda, ventanas, música y lo que copiaste, en un solo lugar que se abre y se guarda.", teclas: &[], datos: &["Muestra cuánto lleva una descarga, una copia, una conversión o una grabación.", "Un punto verde avisa que una app usa la cámara; uno naranjo, el micrófono. Adentro dice cuál es.", "Antes de un evento te avisa, y con un clic entras a la reunión."], ventaja: "Reemplaza a varias utilidades que quedarían abiertas todo el día. Sus animaciones se detienen cuando nada se mueve.", probar: &[Probar::Ajustes("notch", "Configurar el notch")], escena: notch },
    Parada { icono: "monitor", nombre: "Barra y dock", titulo: "Tu escritorio, a tu manera", texto: "Elige qué ves arriba y qué apps llevas en el dock, que ahora también va a la izquierda o a la derecha.", teclas: &[], datos: &["Junta apps en un grupo con clic derecho, y despliega una carpeta sin abrirla.", "Acomoda las ventanas lado a lado, en columnas o en cuadros desde el notch o el dock.", "Pon widgets en el escritorio o haz el tuyo, y deja que la barra se oculte sola."], ventaja: "Barra, dock y fondo animado viven en un mismo proceso. El fondo puede pausarse cuando no se ve, para cuidar la batería.", probar: &[Probar::Ajustes("propios", "Widgets propios"), Probar::Ajustes("dock", "Configurar el dock")], escena: barra },
    Parada { icono: "carpeta", nombre: "Archivos", titulo: "Un explorador más rápido", texto: "Pestañas que vuelven al abrir, doble panel, columnas, grupos y búsqueda al instante en todo el equipo.", teclas: &["Espacio"], datos: &["Espacio muestra el archivo sin abrirlo, también lo de adentro de un ZIP.", "Agrega o quita cosas de un ZIP sin sacarlo, compara dos carpetas y comprueba tus copias.", "Ve el estado de Git y tus nubes en el panel de la izquierda."], ventaja: "Explorador, compresor y vista previa en la misma ventana. Los íconos se cargan aparte para que la lista no se trabe.", probar: &[Probar::App("--explorador", "Abrir Vantel Archivos")], escena: archivos },
    Parada { icono: "terminal", nombre: "Buscador", titulo: "Escribe y listo", texto: "Encuentra apps, archivos, ventanas abiertas, notas y correos. También hace cuentas, cambia monedas y cumple órdenes.", teclas: &["Alt", "Espacio"], datos: &["Prueba con «100 usd a clp», «hora en tokio», «:fuego» o «vaciar la papelera».", "Busca por lo que dice un documento, no solo por su nombre.", "Guarda textos que repites y escríbelos con una abreviatura."], ventaja: "Un buscador, una calculadora y un conversor en la misma tecla. Tus archivos se buscan en tu equipo, no en internet.", probar: &[Probar::Ajustes("atajos", "Configurar el buscador")], escena: buscador },
    Parada { icono: "camara", nombre: "Captura y video", titulo: "Captura o graba tu pantalla", texto: "Una zona, una ventana o una página larga entera. Anota encima, copia el texto o grábala en video o GIF.", teclas: &["Windows", "Shift", "S"], datos: &["Difumina o tapa lo que no quieres mostrar: lo tapado no se puede recuperar.", "Con la zona elegida, la tecla G la graba con sonido y micrófono.", "La pastilla para detener no sale en el video."], ventaja: "Captura, lector de texto y grabador sin instalar nada más. El video va de la tarjeta gráfica al codificador sin pasar por el procesador.", probar: &[], escena: captura },
    Parada { icono: "bajada", nombre: "Descargas", titulo: "Baja todo desde un solo lugar", texto: "Archivos, torrents, FTP y carpetas de la nube, con varias conexiones a la vez.", teclas: &[], datos: &["Pausa y sigue cuando quieras, aunque reinicies el equipo, o baja solo a ciertas horas.", "Comprueba que un archivo llegó entero con su SHA-256.", "Con la extensión del navegador, lo que bajas pasa a Vantel."], ventaja: "Un solo gestor para enlaces directos, torrents y la nube, sin anuncios. Con la ventana cerrada no usa memoria.", probar: &[Probar::App("--descargas", "Abrir Vantel Descargas")], escena: descargas },
    Parada { icono: "documento", nombre: "Mail", titulo: "Tu correo, sin ruido", texto: "Todas tus cuentas en una bandeja, con reglas, firmas y envíos programados.", teclas: &[], datos: &["Contesta invitaciones, cancela suscripciones con un clic y abre correos guardados.", "Bloquea las imágenes invisibles que avisan cuando lees un correo.", "Marca las faltas de ortografía mientras escribes."], ventaja: "Tus correos se guardan en tu equipo y tus claves van cifradas. Vantel no los lee ni los manda a ninguna parte.", probar: &[Probar::App("--mail", "Abrir Vantel Mail")], escena: mail },
    Parada { icono: "musica", nombre: "Música y video", titulo: "Para escuchar y para ver", texto: "Tu música con letras, listas, radios y podcasts. Tus videos con subtítulos y capítulos.", teclas: &[], datos: &["Ecualizador, volumen parejo entre canciones y un reproductor chico para dejar encima.", "Pasa el mouse por la línea de tiempo para ver el momento, o repite un tramo.", "Lo que suena aparece en el notch y responde a las teclas multimedia."], ventaja: "Usa los decodificadores de Windows y la tarjeta gráfica: no necesitas paquetes de códecs ni dos reproductores distintos.", probar: &[Probar::App("--musica", "Abrir Vantel Música"), Probar::App("--video", "Abrir Vantel Video")], escena: medios },
    Parada { icono: "hoja", nombre: "PDF y notas", titulo: "Lee, firma y anota", texto: "Marca, comenta, llena formularios, une, protege y firma tus PDF. Y un bloc de notas con pestañas que abre al instante.", teclas: &[], datos: &["Elige texto para copiarlo, resaltarlo o que Vantel te lo lea en voz alta.", "Tapa datos de verdad: lo que cubres se borra del archivo.", "Las notas rápidas de la barra viven junto a tus notas, en la misma app."], ventaja: "Sin suscripción, sin cuenta y sin subir tus documentos a ninguna página. Todo se procesa en tu equipo.", probar: &[Probar::App("--pdf", "Abrir Vantel PDF"), Probar::App("--notas", "Abrir Vantel Notas")], escena: pdf },
    Parada { icono: "reiniciar", nombre: "Convertir", titulo: "De un formato a otro, sin subir nada", texto: "Imágenes, videos, música, tablas y documentos, muchos a la vez y en tu propio equipo.", teclas: &[], datos: &["Clic derecho en tus archivos y elige Convertir.", "También comprime en ZIP y 7z, con contraseña o en partes."], ventaja: "Las páginas de conversión te hacen subir archivos y esperar. Aquí no hay colas, marcas de agua ni límite de tamaño impuesto por un sitio.", probar: &[Probar::App("--explorador", "Abrir Vantel Archivos")], escena: convertir },
    Parada { icono: "basura", nombre: "Cleaner", titulo: "Limpia justo lo que quieras", texto: "Archivos temporales, navegadores, programas que sobran, arranque y memoria, todo en Vantel Cleaner.", teclas: &[], datos: &["Elige de cuándo: los últimos minutos, horas, días, semanas o meses, un rango o todo.", "Antes de borrar te muestra qué es y cuánto ocupa. Nada se borra solo.", "Aquí también desinstalas, actualizas tus programas y ves qué llena el disco.", "Liberar memoria ayuda un rato: el número baja, pero tus programas vuelven a cargarla y pueden andar más lento."], ventaja: "Junta el desinstalador, el actualizador y el mapa del disco en una sola app. No deja servicios de Windows corriendo por detrás.", probar: &[Probar::App("--cleaner", "Abrir Vantel Cleaner")], escena: limpieza },
    Parada { icono: "candado", nombre: "Colores de Cleaner", titulo: "Verde, naranjo y rojo", texto: "Cleaner también apaga publicidad, telemetría y apps que vienen con Windows. El color te dice qué conviene.", teclas: &[], datos: &["Verde: recomendado. Naranjo: con cuidado, algo puede dejar de funcionar. Rojo: mejor no tocar.", "En Windows Home y Pro la telemetría baja al mínimo, pero Microsoft no deja apagarla del todo.", "Algunos cambios piden permiso de administrador al aplicarlos. Cleaner no se queda con ese permiso.", "Tu antivirus puede preguntar, porque se cambian servicios de Windows. Cleaner no apaga el antivirus, el firewall, SmartScreen ni el control de cuentas."], ventaja: "Cada opción dice qué hace y qué pierdes. Los ajustes se pueden devolver a como estaban, y puedes crear un punto de restauración antes.", probar: &[Probar::App("--cleaner", "Abrir Vantel Cleaner")], escena: colores },
    Parada { icono: "actividad", nombre: "Tu equipo", titulo: "Mira qué está pasando", texto: "Vantel Monitor muestra qué usa el procesador, la memoria, el disco y la red, programa por programa.", teclas: &[], datos: &["Cierra lo que se quedó pegado y mira los detalles de cada programa.", "Guarda un registro para ver después qué hizo lento al equipo."], ventaja: "Todo en una ventana, y al cerrarla no queda nada corriendo.", probar: &[Probar::App("--tareas", "Abrir Vantel Monitor")], escena: equipo },
    Parada { icono: "volumen", nombre: "Para todos", titulo: "Se ve y se oye como lo necesitas", texto: "El estilo de íconos que elijas vale en todas las apps, y un lector de pantalla ya puede leer cada ventana.", teclas: &[], datos: &["Funciona con Narrador, NVDA y otros lectores: botones, archivos, resultados y textos.", "En Ajustes eliges un tema de alto contraste, el tamaño de todo y si las cosas se mueven."], ventaja: "Vantel respeta lo que ya elegiste en Windows: modo claro u oscuro, transparencia y animaciones.", probar: &[Probar::Ajustes("iconos", "Elegir los íconos"), Probar::Ajustes("tema", "Elegir un tema")], escena: para_todos },
    Parada { icono: "estrella", nombre: "Listo", titulo: "Déjalo a tu gusto", texto: "Elige un perfil para empezar y decide qué abre Vantel al hacer doble clic.", teclas: &[], datos: &["Windows te pedirá confirmar cada app predeterminada.", "Todo se puede cambiar después."], ventaja: "Todo lo que viste viene incluido. Es gratis, de código abierto y no tiene versión de pago.", probar: &[Probar::Ajustes("inicio", "Elegir un perfil"), Probar::Ajustes("predeterminadas", "Apps predeterminadas")], escena: listo },
];

struct App {
    paso: usize,
    /// Cuando se entro a esta parada (negativo: recien).
    desde: f64,
    iconos: HashMap<&'static str, TextureHandle>,
}

pub fn ejecutar() {
    if !kit::unica("recorrido", &[]) {
        return;
    }
    kit::abrir(tr("Conoce Vantel"), aso::RGBA_VANTEL, [1080.0, 780.0], [940.0, 680.0], |ctx| {
        kit::vigilar("recorrido", ctx, Default::default());
        App::nueva(ctx)
    });
}

impl App {
    fn nueva(ctx: &egui::Context) -> Self {
        let carga = |n: &'static str, px: &[u8]| (n, ctx.load_texture(n, egui::ColorImage::from_rgba_unmultiplied([96, 96], px), egui::TextureOptions::LINEAR));
        let iconos = APPS.iter().map(|a| carga(a.0, a.4)).chain([carga("vantel", aso::RGBA_VANTEL)]).collect();
        // Recien actualizado: parte en «Novedades».
        let paso = std::env::args().any(|a| a == "--novedades") as usize;
        Self { paso, desde: -1.0, iconos }
    }

    fn ir(&mut self, i: usize) {
        if i < PARADAS.len() && i != self.paso {
            self.paso = i;
            self.desde = -1.0;
        }
    }

    fn pintar(&mut self, ui: &mut egui::Ui) {
        let (atras, sigue, cierra) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Escape)));
        if atras {
            self.ir(self.paso.saturating_sub(1));
        }
        if sigue {
            self.ir(self.paso + 1);
        }
        if cierra {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        kit::lienzo(ui);
        egui::Panel::left("paradas").exact_size(210.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 12))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, p) in PARADAS.iter().enumerate() {
                if kit::entrada(ui, p.icono, tr(p.nombre), None, i == self.paso).clicked() {
                    self.ir(i);
                }
            }
        });
        egui::Panel::bottom("pie").exact_size(64.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(28, 0))).show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let paso = self.paso;
                if paso + 1 == PARADAS.len() {
                    if kit::primario(ui, tr("Empezar a usar Vantel"), true) {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if kit::primario(ui, tr("Siguiente"), true) {
                    self.ir(paso + 1);
                }
                if paso > 0 && kit::secundario(ui, tr("Anterior"), true) {
                    self.ir(paso - 1);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    kit::chico(ui, crate::i18n::fmt("{} de {}", &[&(paso + 1), &PARADAS.len()]));
                });
            });
        });
        egui::CentralPanel::default().frame(kit::centro().inner_margin(egui::Margin { left: 20, right: 20, top: 20, bottom: 8 })).show(ui, |ui| self.parada(ui));
    }

    fn parada(&mut self, ui: &mut egui::Ui) {
        let ahora = ui.input(|i| i.time);
        if self.desde < 0.0 {
            self.desde = ahora;
        }
        // Cada dibujo se arma en poco mas de un segundo y despues queda quieto (no gasta nada).
        let t = (ahora - self.desde) as f32;
        if t < 1.6 {
            ui.ctx().request_repaint();
        }
        let p = &PARADAS[self.paso];
        // El texto manda; el dibujo toma lo que queda.
        let alto = (ui.available_height() - 300.0 - (p.datos.len().saturating_sub(2)) as f32 * 32.0).clamp(150.0, 480.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), alto), egui::Sense::hover());
        let pintor = ui.painter().with_clip_rect(r);
        pintor.rect_filled(r, CornerRadius::same(16), kit::mezcla(kit::fondo(), kit::acento(), 0.10));
        let s = (r.width() / 640.0).min(r.height() / 300.0);
        (p.escena)(&Escena { p: pintor, o: r.center() - vec2(320.0, 150.0) * s, s, t, iconos: &self.iconos });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(p.titulo)).size(24.0).strong().color(kit::texto()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for k in p.teclas.iter().rev() {
                    egui::Frame::new().fill(kit::control()).corner_radius(CornerRadius::same(7)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                        ui.label(RichText::new(tr(k)).size(13.0).color(kit::texto()));
                    });
                }
            });
        });
        ui.label(RichText::new(tr(p.texto)).size(15.0).color(kit::texto()));
        ui.spacing_mut().item_spacing.y = 5.0;
        for d in p.datos.iter() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("•").color(kit::tinta_acento()));
                ui.label(RichText::new(tr(d)).color(kit::tenue()));
            });
        }
        if !p.ventaja.is_empty() {
            ui.add_space(4.0);
            egui::Frame::new().fill(kit::mezcla(kit::fondo(), kit::acento(), 0.12)).corner_radius(kit::rc()).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(kit::icono("rayo", 17.0, kit::tinta_acento()));
                    ui.add(egui::Label::new(RichText::new(tr(p.ventaja)).color(kit::texto())).wrap());
                });
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for a in p.probar {
                match *a {
                    Probar::App(bandera, n) => {
                        // Sin la app no hay que probar: la parada lleva a donde se instala.
                        if !crate::modulos::instalada(bandera) {
                            if kit::secundario(ui, tr("Administrar aplicaciones"), true) {
                                if let Ok(exe) = std::env::current_exe() {
                                    let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", "aplicaciones"]).spawn();
                                }
                            }
                            break;
                        }
                        if kit::secundario(ui, tr(n), true) {
                            aso::lanzar(bandera, &[]);
                        }
                    }
                    Probar::Ajustes(seccion, n) => {
                        if kit::secundario(ui, tr(n), true) {
                            if let Ok(exe) = std::env::current_exe() {
                                let _ = std::process::Command::new(exe).args(["--configurar", "--seccion", seccion]).spawn();
                            }
                        }
                    }
                }
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.pintar(ui);
    }
}

// ---------------------------------------------------------------------------------------------
// Dibujos: en un lienzo de 640 x 300, hechos con los colores del tema elegido
// ---------------------------------------------------------------------------------------------

struct Escena<'a> {
    p: Painter,
    o: Pos2,
    s: f32,
    t: f32,
    iconos: &'a HashMap<&'static str, TextureHandle>,
}

impl Escena<'_> {
    /// Avance de 0 a 1 de algo que empieza en `desde` y dura `dura` segundos, frenando al llegar.
    fn k(&self, desde: f32, dura: f32) -> f32 {
        let x = ((self.t - desde) / dura).clamp(0.0, 1.0);
        1.0 - (1.0 - x).powi(4)
    }
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.o + vec2(x, y) * self.s
    }
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), vec2(w.max(0.0), h.max(0.0)) * self.s)
    }
    fn caja(&self, x: f32, y: f32, w: f32, h: f32, radio: f32, c: Color32) {
        self.p.rect_filled(self.r(x, y, w, h), CornerRadius::same((radio * self.s) as u8), c);
    }
    fn ico(&self, x: f32, y: f32, clave: &str, tam: f32, c: Color32) {
        kit::pintar_icono(&self.p, self.pt(x, y), clave, tam * self.s, c);
    }
    fn txt(&self, x: f32, y: f32, a: Align2, t: &str, tam: f32, c: Color32) {
        self.p.text(self.pt(x, y), a, t, FontId::proportional(tam * self.s), c);
    }
    /// El icono de una app, centrado.
    fn app(&self, x: f32, y: f32, clave: &str, lado: f32, alfa: f32) {
        if let Some(t) = self.iconos.get(clave) {
            self.p.image(t.id(), self.r(x - lado / 2.0, y - lado / 2.0, lado, lado), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alfa));
        }
    }
    /// Una ventana con su barra de titulo; su contenido parte en y + 30.
    fn ventana(&self, x: f32, y: f32, w: f32, h: f32, app: &str, alfa: f32) {
        self.caja(x, y + 4.0, w, h, 12.0, Color32::BLACK.gamma_multiply(0.18 * alfa));
        self.caja(x, y, w, h, 12.0, kit::tarjeta().gamma_multiply(alfa));
        self.app(x + 17.0, y + 15.0, app, 15.0, alfa);
        for i in 0..3 {
            self.p.circle_filled(self.pt(x + w - 16.0 - i as f32 * 13.0, y + 15.0), 3.5 * self.s, kit::tenue().gamma_multiply(0.45 * alfa));
        }
    }
    /// Renglon de texto de mentira.
    fn linea(&self, x: f32, y: f32, w: f32, alfa: f32) {
        self.caja(x, y, w, 6.0, 3.0, kit::texto().gamma_multiply(0.22 * alfa));
    }
}

fn bienvenida(e: &Escena) {
    let k = e.k(0.0, 0.7);
    e.app(320.0, 106.0, "vantel", 60.0 + 36.0 * k, k);
    for (i, a) in APPS.iter().enumerate() {
        let k = e.k(0.25 + i as f32 * 0.05, 0.6);
        // Repartidas en el ancho del lienzo, sean las que sean.
        let paso = (580.0 / APPS.len() as f32).min(62.0);
        e.app(320.0 + (i as f32 - (APPS.len() - 1) as f32 / 2.0) * paso * k, 222.0, a.0, paso * 0.76, k);
    }
}

fn novedades(e: &Escena) {
    // Al centro, una carpeta que se abre en Vantel; alrededor, lo demas.
    let k = e.k(0.0, 0.6);
    e.ventana(210.0, 44.0 + 16.0 * (1.0 - k), 220.0, 212.0, "--explorador", k);
    for (i, ic) in ["carpeta", "carpeta", "imagen", "documento"].iter().enumerate() {
        let k = e.k(0.2 + i as f32 * 0.08, 0.5);
        let y = 98.0 + i as f32 * 40.0;
        if i == 0 {
            e.caja(220.0, y - 17.0, 200.0, 34.0, 8.0, kit::acento().gamma_multiply(0.18 * k));
        }
        e.ico(240.0, y, ic, 18.0, if i < 2 { kit::acento() } else { kit::tenue() }.gamma_multiply(k));
        e.linea(260.0, y - 3.0, 120.0 - (i * 29 % 60) as f32, k);
    }
    for (i, (ic, n)) in [("basura", "Cleaner"), ("terminal", "Buscador"), ("estrella", "Íconos"), ("volumen", "Para todos")].iter().enumerate() {
        let k = e.k(0.4 + i as f32 * 0.1, 0.5);
        let lado = if i % 2 == 0 { -1.0 } else { 1.0 };
        let x = 320.0 + lado * (206.0 + 24.0 * (1.0 - k));
        let y = 96.0 + (i / 2) as f32 * 108.0;
        e.caja(x - 72.0, y - 44.0, 144.0, 88.0, 14.0, kit::tarjeta().gamma_multiply(k));
        e.ico(x, y - 12.0, ic, 26.0, kit::acento().gamma_multiply(k));
        e.txt(x, y + 24.0, Align2::CENTER_CENTER, tr(n), 12.5, kit::texto().gamma_multiply(k));
    }
}

fn por_que(e: &Escena) {
    // Doce programas sueltos que se juntan en uno.
    let junta = e.k(0.5, 1.0);
    let k = e.k(0.0, 0.5);
    let iconos = ["monitor", "ventana", "carpeta", "terminal", "camara", "bajada", "musica", "video", "documento", "nota", "actividad", "subida"];
    for (i, ic) in iconos.iter().enumerate() {
        let (x0, y0) = (110.0 + (i % 4) as f32 * 62.0, 72.0 + (i / 4) as f32 * 62.0);
        let (x, y) = (x0 + (470.0 - x0) * junta * 0.18, y0);
        let a = k * (1.0 - junta * 0.45);
        e.caja(x - 23.0, y - 23.0, 46.0, 46.0, 11.0, kit::tarjeta().gamma_multiply(a));
        e.ico(x, y, ic, 20.0, kit::tenue().gamma_multiply(a));
    }
    e.txt(215.0, 254.0, Align2::CENTER_CENTER, tr("12 programas sueltos"), 13.0, kit::tenue().gamma_multiply(k));
    let w = 44.0 * junta;
    let trazo = Stroke::new(2.5 * e.s, kit::acento().gamma_multiply(junta));
    e.p.line_segment([e.pt(372.0, 134.0), e.pt(372.0 + w, 134.0)], trazo);
    e.p.line_segment([e.pt(372.0 + w, 134.0), e.pt(364.0 + w, 126.0)], trazo);
    e.p.line_segment([e.pt(372.0 + w, 134.0), e.pt(364.0 + w, 142.0)], trazo);
    e.app(508.0, 134.0, "vantel", 70.0 + 46.0 * junta, junta);
    e.txt(508.0, 254.0, Align2::CENTER_CENTER, "Vantel · 30 MB", 13.0, kit::texto().gamma_multiply(junta));
}

fn notch(e: &Escena) {
    let k = e.k(0.15, 0.8);
    let (w, h) = (130.0 + 270.0 * k, 26.0 + 214.0 * k);
    let (negro, claro) = (Color32::BLACK, Color32::WHITE);
    // Sube mas alla del lienzo: siempre nace del borde de arriba.
    e.p.rect_filled(e.r(320.0 - w / 2.0, -300.0, w, h + 300.0), CornerRadius::same(((12.0 + 12.0 * k) * e.s) as u8), negro);
    e.txt(320.0, 13.0, Align2::CENTER_CENTER, "10:24", 12.0, claro);
    let a = e.k(0.55, 0.5);
    if a <= 0.0 {
        return;
    }
    e.caja(133.0, 32.0, 374.0, 24.0, 12.0, claro.gamma_multiply(0.07 * a));
    e.caja(133.0, 32.0, 74.0, 24.0, 12.0, claro.gamma_multiply(0.18 * a));
    for (i, n) in ["Controles", "Agenda", "Ventanas", "Equipo", "Música"].into_iter().enumerate() {
        e.txt(170.0 + i as f32 * 75.0, 44.0, Align2::CENTER_CENTER, tr(n), 10.0, claro.gamma_multiply(a * if i == 0 { 1.0 } else { 0.6 }));
    }
    for (x, filas) in [(133.0, ["wifi", "bluetooth", "luna"]), (324.0, ["nube_sol", "calendario", "alarma"])] {
        e.caja(x, 66.0, 183.0, 94.0, 12.0, claro.gamma_multiply(0.10 * a));
        for (i, ic) in filas.iter().enumerate() {
            let y = 84.0 + i as f32 * 29.0;
            let prende = x < 200.0 && i < 2;
            e.p.circle_filled(e.pt(x + 20.0, y), 10.0 * e.s, if prende { kit::acento().gamma_multiply(a) } else { claro.gamma_multiply(0.16 * a) });
            e.ico(x + 20.0, y, ic, 11.0, if prende { kit::sobre_acento().gamma_multiply(a) } else { claro.gamma_multiply(a) });
            e.caja(x + 40.0, y - 6.0, 70.0 + (i * 23 % 40) as f32, 5.0, 2.5, claro.gamma_multiply(0.7 * a));
            e.caja(x + 40.0, y + 3.0, 50.0, 4.0, 2.0, claro.gamma_multiply(0.28 * a));
        }
    }
    for (i, ic) in ["brillo", "volumen"].iter().enumerate() {
        let y = 170.0 + i as f32 * 29.0;
        let lleno = e.k(0.6 + i as f32 * 0.1, 0.7) * if i == 0 { 0.85 } else { 0.55 };
        e.caja(133.0, y, 374.0, 20.0, 10.0, claro.gamma_multiply(0.14 * a));
        e.caja(133.0, y, 20.0 + 354.0 * lleno, 20.0, 10.0, claro.gamma_multiply(0.9 * a));
        e.ico(145.0, y + 10.0, ic, 11.0, negro.gamma_multiply(a));
    }
}

fn barra(e: &Escena) {
    let k = e.k(0.0, 0.7);
    e.caja(40.0, 22.0, 560.0, 256.0, 14.0, kit::mezcla(kit::fondo(), kit::acento(), 0.24));
    let y = 44.0 - 30.0 * (1.0 - k);
    e.caja(50.0, y - 12.0, 540.0, 24.0, 10.0, kit::tarjeta().gamma_multiply(k));
    e.app(66.0, y, "vantel", 15.0, k);
    e.txt(320.0, y, Align2::CENTER_CENTER, "10:24", 11.0, kit::texto().gamma_multiply(k));
    for (i, ic) in ["bateria", "wifi", "volumen", "ram", "cpu"].iter().enumerate() {
        e.ico(574.0 - i as f32 * 24.0, y, ic, 13.0, kit::texto().gamma_multiply(0.8 * k));
    }
    let k = e.k(0.3, 0.8);
    let y = 268.0 + 50.0 * (1.0 - k);
    e.caja(150.0, y - 52.0, 340.0, 46.0, 16.0, kit::tarjeta().gamma_multiply(k));
    // El del medio crece, como al pasar el mouse.
    let crece = e.k(0.8, 0.5);
    for (i, a) in APPS.iter().take(7).enumerate() {
        let d = (i as f32 - 3.0).abs();
        let lado = 32.0 + 18.0 * crece * (1.0 - d / 2.0).max(0.0);
        e.app(320.0 + (i as f32 - 3.0) * 46.0, y - 13.0 - lado / 2.0, a.0, lado, k);
    }
}

fn archivos(e: &Escena) {
    let k = e.k(0.0, 0.6);
    let y = 24.0 + 20.0 * (1.0 - k);
    e.ventana(70.0, y, 500.0, 252.0, "--explorador", k);
    for (i, n) in [tr("Descargas"), tr("Música")].into_iter().enumerate() {
        let x = 104.0 + i as f32 * 106.0;
        if i == 0 {
            e.caja(x, y + 5.0, 100.0, 22.0, 7.0, kit::control().gamma_multiply(k));
        }
        e.txt(x + 10.0, y + 16.0, Align2::LEFT_CENTER, n, 10.5, kit::texto().gamma_multiply(k));
    }
    for (i, ic) in ["casa", "bajada", "documento", "imagen", "musica", "video"].iter().enumerate() {
        let yf = y + 50.0 + i as f32 * 30.0;
        e.ico(90.0, yf, ic, 14.0, if i == 1 { kit::acento() } else { kit::tenue() }.gamma_multiply(k));
        e.linea(106.0, yf - 3.0, 52.0, k);
    }
    for (i, (a, n)) in [("--pdf", "Contrato.pdf"), ("--video", "Viaje al sur.mp4"), ("--musica", "Demo.flac"), ("--notas", "Ideas.txt"), ("--descargas", "ubuntu.torrent")].iter().enumerate() {
        let k = e.k(0.2 + i as f32 * 0.08, 0.5);
        let yf = y + 36.0 + i as f32 * 40.0;
        let x = 14.0 * (1.0 - k);
        if i == 1 {
            e.caja(176.0, yf, 382.0, 36.0, 8.0, kit::acento().gamma_multiply(0.18 * k));
        }
        e.app(198.0 + x, yf + 18.0, a, 24.0, k);
        e.txt(220.0 + x, yf + 18.0, Align2::LEFT_CENTER, n, 12.5, kit::texto().gamma_multiply(k));
        e.linea(480.0, yf + 15.0, 60.0, k * 0.7);
    }
}

fn buscador(e: &Escena) {
    let k = e.k(0.0, 0.5);
    let abre = e.k(0.8, 0.5);
    let h = 50.0 + 150.0 * abre;
    e.caja(110.0, 54.0, 420.0, h, 16.0, Color32::BLACK.gamma_multiply(0.18 * k));
    e.caja(110.0, 50.0, 420.0, h, 16.0, kit::tarjeta().gamma_multiply(k));
    e.app(136.0, 75.0, "vantel", 20.0, k);
    // Se escribe solo, letra por letra.
    let escrito: String = "15% de 80".chars().take(((e.t - 0.2) / 0.07).max(0.0) as usize).collect();
    e.txt(158.0, 75.0, Align2::LEFT_CENTER, &escrito, 18.0, kit::texto().gamma_multiply(k));
    if abre > 0.0 {
        e.caja(120.0, 106.0, 400.0, 42.0, 10.0, kit::acento().gamma_multiply(0.18 * abre));
        e.txt(136.0, 127.0, Align2::LEFT_CENTER, "= 12", 18.0, kit::texto().gamma_multiply(abre));
        for (i, a) in ["--notas", "--explorador"].iter().enumerate() {
            let k = e.k(0.95 + i as f32 * 0.1, 0.4);
            e.app(146.0, 170.0 + i as f32 * 30.0, a, 22.0, k);
            e.linea(168.0, 167.0 + i as f32 * 30.0, 150.0 - i as f32 * 40.0, k);
        }
    }
}

fn captura(e: &Escena) {
    e.ventana(60.0, 22.0, 520.0, 256.0, "--explorador", 0.5);
    for i in 0..5 {
        e.linea(90.0, 70.0 + i as f32 * 34.0, 420.0 - (i * 67 % 160) as f32, 0.6);
    }
    let k = e.k(0.1, 0.8);
    let (w, h) = (330.0 * k, 150.0 * k);
    e.caja(150.0, 50.0, w, h, 2.0, kit::acento().gamma_multiply(0.12));
    e.p.rect_stroke(e.r(150.0, 50.0, w, h), CornerRadius::same(2), Stroke::new(2.0 * e.s, kit::acento()), StrokeKind::Inside);
    for (x, y) in [(150.0, 50.0), (150.0 + w, 50.0), (150.0, 50.0 + h), (150.0 + w, 50.0 + h)] {
        e.p.circle_filled(e.pt(x, y), 4.0 * e.s, kit::acento());
    }
    let a = e.k(0.7, 0.5);
    let y = 233.0 + 10.0 * (1.0 - a);
    let rojo = Color32::from_rgb(255, 59, 48).gamma_multiply(a);
    e.caja(200.0, y - 19.0, 230.0, 38.0, 19.0, Color32::from_rgb(28, 28, 28).gamma_multiply(a));
    e.p.circle_filled(e.pt(222.0, y), 5.0 * e.s, rojo);
    e.txt(236.0, y, Align2::LEFT_CENTER, "0:12", 13.0, Color32::WHITE.gamma_multiply(a));
    e.caja(316.0, y - 14.0, 109.0, 28.0, 14.0, rojo);
    e.txt(370.0, y, Align2::CENTER_CENTER, tr("Detener"), 12.5, Color32::WHITE.gamma_multiply(a));
}

fn descargas(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.ventana(90.0, 24.0, 460.0, 252.0, "--descargas", k);
    for (i, (ic, n, hasta)) in [("disco", "ubuntu-26.04.iso", 0.72), ("video", "Clase 12.mp4", 0.45), ("imagen", "Fotos del viaje.zip", 1.0)].iter().enumerate() {
        let k = e.k(0.15 + i as f32 * 0.1, 0.5);
        let y = 62.0 + i as f32 * 68.0;
        e.caja(106.0, y, 428.0, 58.0, 10.0, kit::control().gamma_multiply(k));
        e.ico(132.0, y + 29.0, ic, 20.0, kit::tenue().gamma_multiply(k));
        e.txt(156.0, y + 20.0, Align2::LEFT_CENTER, n, 13.0, kit::texto().gamma_multiply(k));
        let v = e.k(0.3 + i as f32 * 0.1, 1.1) * hasta;
        e.txt(518.0, y + 20.0, Align2::RIGHT_CENTER, &format!("{} %", (v * 100.0).round()), 12.0, kit::tenue().gamma_multiply(k));
        e.caja(156.0, y + 38.0, 362.0, 6.0, 3.0, kit::texto().gamma_multiply(0.12 * k));
        e.caja(156.0, y + 38.0, 362.0 * v, 6.0, 3.0, kit::acento().gamma_multiply(k));
    }
}

fn medios(e: &Escena) {
    let claro = Color32::WHITE;
    let k = e.k(0.0, 0.6);
    // El video.
    let x = 50.0 - 30.0 * (1.0 - k);
    e.caja(x, 36.0, 330.0, 200.0, 14.0, Color32::from_rgb(16, 18, 24).gamma_multiply(k));
    e.app(x + 150.0, 110.0, "--video", 64.0, k);
    e.caja(x + 24.0, 192.0, 282.0, 28.0, 14.0, claro.gamma_multiply(0.14 * k));
    e.ico(x + 42.0, 206.0, "play", 12.0, claro.gamma_multiply(k));
    e.caja(x + 60.0, 204.0, 228.0, 4.0, 2.0, claro.gamma_multiply(0.25 * k));
    e.caja(x + 60.0, 204.0, 137.0 * e.k(0.3, 0.9), 4.0, 2.0, claro.gamma_multiply(0.95 * k));
    // La musica, encima.
    let k = e.k(0.25, 0.6);
    let x = 350.0 + 30.0 * (1.0 - k);
    e.caja(x, 72.0, 240.0, 200.0, 16.0, Color32::BLACK.gamma_multiply(0.25 * k));
    e.caja(x, 68.0, 240.0, 200.0, 16.0, kit::tarjeta().gamma_multiply(k));
    e.app(x + 120.0, 122.0, "--musica", 72.0, k);
    for i in 0..24 {
        let alto = 6.0 + 26.0 * (i as f32 * 1.7).sin().abs() * e.k(0.4 + i as f32 * 0.015, 0.6);
        e.caja(x + 24.0 + i as f32 * 8.1, 194.0 - alto / 2.0, 4.5, alto, 2.2, if i < 13 { kit::acento().gamma_multiply(k) } else { kit::texto().gamma_multiply(0.2 * k) });
    }
    for (i, ic) in ["anterior", "pausa", "siguiente"].iter().enumerate() {
        e.ico(x + 80.0 + i as f32 * 40.0, 238.0, ic, if i == 1 { 22.0 } else { 16.0 }, kit::texto().gamma_multiply(k));
    }
}

fn pdf(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.ventana(80.0, 24.0, 290.0, 254.0, "--pdf", k);
    e.caja(112.0, 60.0, 226.0, 206.0, 4.0, Color32::from_gray(246).gamma_multiply(k));
    for i in 0..6 {
        e.caja(132.0, 80.0 + i as f32 * 18.0, 186.0 - (i * 41 % 70) as f32, 6.0, 3.0, Color32::from_gray(200).gamma_multiply(k));
    }
    // La firma se traza sola.
    let n = (60.0 * e.k(0.4, 0.9)) as usize;
    let firma: Vec<Pos2> = (0..=n).map(|i| i as f32 / 60.0).map(|u| e.pt(150.0 + 120.0 * u, 226.0 - 15.0 * (u * 17.0).sin() * (1.0 - u * 0.6) - 5.0 * u)).collect();
    e.p.add(egui::Shape::line(firma, Stroke::new(2.2 * e.s, Color32::from_rgb(30, 60, 160).gamma_multiply(k))));
    e.caja(144.0, 244.0, 134.0, 1.5, 0.0, Color32::from_gray(150).gamma_multiply(k));
    let k = e.k(0.25, 0.6);
    let x = 340.0 + 30.0 * (1.0 - k);
    e.ventana(x, 70.0, 230.0, 160.0, "--notas", k);
    for i in 0..4 {
        let k = e.k(0.5 + i as f32 * 0.1, 0.4);
        let y = 118.0 + i as f32 * 27.0;
        e.p.circle_stroke(e.pt(x + 26.0, y), 6.0 * e.s, Stroke::new(1.5 * e.s, kit::acento().gamma_multiply(k)));
        e.linea(x + 42.0, y - 3.0, 150.0 - (i * 37 % 70) as f32, k);
    }
}

fn convertir(e: &Escena) {
    for (i, (ic, de, a)) in [("imagen", "HEIC", "JPG"), ("video", "MOV", "MP4"), ("documento", "MD", "PDF")].iter().enumerate() {
        let i = i as f32;
        let y = 62.0 + i * 88.0;
        let k = e.k(i * 0.12, 0.5);
        let b = e.k(0.45 + i * 0.12, 0.5);
        for (x, t, k, nuevo) in [(130.0, de, k, false), (370.0 - 30.0 * (1.0 - b), a, b, true)] {
            let (caja, dibujo) = if nuevo { (kit::acento().gamma_multiply(0.22 * k), kit::acento()) } else { (kit::tarjeta().gamma_multiply(k), kit::tenue()) };
            e.caja(x, y - 32.0, 140.0, 64.0, 12.0, caja);
            e.ico(x + 34.0, y, ic, 24.0, dibujo.gamma_multiply(k));
            e.txt(x + 62.0, y, Align2::LEFT_CENTER, t, 17.0, kit::texto().gamma_multiply(k));
        }
        let w = 64.0 * e.k(0.25 + i * 0.12, 0.5);
        let trazo = Stroke::new(2.0 * e.s, kit::tenue().gamma_multiply(k));
        if w > 8.0 {
            let punta = e.pt(288.0 + w, y);
            e.p.line_segment([e.pt(288.0, y), punta], trazo);
            e.p.line_segment([punta, e.pt(281.0 + w, y - 7.0)], trazo);
            e.p.line_segment([punta, e.pt(281.0 + w, y + 7.0)], trazo);
        }
    }
}

fn equipo(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.ventana(60.0, 30.0, 320.0, 236.0, "--tareas", k);
    let n = (80.0 * e.k(0.2, 1.0)) as usize;
    let linea: Vec<Pos2> = (0..=n).map(|i| i as f32 / 80.0).map(|u| e.pt(80.0 + 280.0 * u, 120.0 - 22.0 * (u * 11.0).sin() - 14.0 * (u * 27.0).sin())).collect();
    e.p.add(egui::Shape::line(linea, Stroke::new(2.2 * e.s, kit::acento().gamma_multiply(k))));
    for (i, (a, v)) in [("--video", "8 %"), ("--explorador", "3 %"), ("--musica", "1 %")].iter().enumerate() {
        let k = e.k(0.4 + i as f32 * 0.1, 0.4);
        let y = 186.0 + i as f32 * 26.0;
        e.app(92.0, y, a, 18.0, k);
        e.linea(110.0, y - 3.0, 110.0 - i as f32 * 20.0, k);
        e.txt(360.0, y, Align2::RIGHT_CENTER, v, 11.5, kit::tenue().gamma_multiply(k));
    }
    let k = e.k(0.25, 0.6);
    let x = 400.0 + 30.0 * (1.0 - k);
    e.ventana(x, 60.0, 190.0, 176.0, "--cleaner", k);
    for i in 0..4 {
        let visto = e.k(0.5 + i as f32 * 0.14, 0.35);
        let y = 108.0 + i as f32 * 31.0;
        e.linea(x + 20.0, y - 3.0, 100.0 - (i * 31 % 50) as f32, k);
        e.p.circle_filled(e.pt(x + 164.0, y), 8.0 * visto * e.s, kit::acento());
        e.p.add(egui::Shape::line(vec![e.pt(x + 160.5, y), e.pt(x + 163.0, y + 2.8), e.pt(x + 168.0, y - 2.8)], Stroke::new(1.6 * e.s, kit::sobre_acento().gamma_multiply(visto))));
    }
}

fn mail(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.ventana(90.0, 34.0, 460.0, 232.0, "--mail", k);
    for i in 0..4 {
        let k = e.k(0.2 + i as f32 * 0.1, 0.5);
        let y = 84.0 + i as f32 * 44.0;
        if i == 0 {
            e.caja(100.0, y - 17.0, 170.0, 36.0, 8.0, kit::acento().gamma_multiply(0.18 * k));
        }
        e.p.circle_filled(e.pt(120.0, y + 1.0), 10.0 * e.s, kit::acento().gamma_multiply(k * (1.0 - i as f32 * 0.2)));
        e.linea(140.0, y - 7.0, 90.0 - (i * 23 % 40) as f32, k);
        e.linea(140.0, y + 4.0, 110.0 - (i * 31 % 50) as f32, k * 0.6);
    }
    // La invitacion, con sus respuestas.
    let k = e.k(0.5, 0.6);
    e.caja(292.0, 74.0 + 14.0 * (1.0 - k), 240.0, 118.0, 12.0, kit::acento().gamma_multiply(0.16 * k));
    e.ico(320.0, 104.0, "calendario", 28.0, kit::acento().gamma_multiply(k));
    e.linea(348.0, 92.0, 140.0, k);
    e.linea(348.0, 106.0, 90.0, k * 0.6);
    for (i, t) in ["Voy a ir", "Quizás", "No puedo"].iter().enumerate() {
        let k = e.k(0.8 + i as f32 * 0.1, 0.4);
        let x = 306.0 + i as f32 * 73.0;
        e.caja(x, 146.0, 66.0, 28.0, 9.0, if i == 0 { kit::acento() } else { kit::control() }.gamma_multiply(k));
        e.txt(x + 33.0, 160.0, Align2::CENTER_CENTER, tr(t), 11.0, if i == 0 { kit::sobre_acento() } else { kit::texto() }.gamma_multiply(k));
    }
}

fn limpieza(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.ventana(70.0, 30.0, 330.0, 240.0, "--cleaner", k);
    for (i, (ic, v)) in [("documento", 0.9), ("red", 0.6), ("basura", 0.75), ("imagen", 0.35)].iter().enumerate() {
        let y = 86.0 + i as f32 * 44.0;
        let k = e.k(0.2 + i as f32 * 0.1, 0.5);
        e.ico(98.0, y, ic, 18.0, kit::tenue().gamma_multiply(k));
        e.linea(120.0, y - 10.0, 110.0 - (i * 27 % 50) as f32, k);
        // Lo que ocupa, y como se va.
        let queda = v * (1.0 - 0.85 * e.k(0.8 + i as f32 * 0.12, 0.6));
        e.caja(120.0, y + 3.0, 256.0, 7.0, 3.5, kit::control().gamma_multiply(k));
        e.caja(120.0, y + 3.0, 256.0 * queda, 7.0, 3.5, kit::acento().gamma_multiply(k));
    }
    // De cuando.
    for (i, t) in ["Última hora", "Hoy", "Esta semana", "Este mes", "Todo"].iter().enumerate() {
        let k = e.k(0.3 + i as f32 * 0.08, 0.5);
        let y = 44.0 + i as f32 * 44.0;
        let x = 430.0 + 24.0 * (1.0 - k);
        e.caja(x, y, 140.0, 34.0, 17.0, if i == 2 { kit::acento() } else { kit::tarjeta() }.gamma_multiply(k));
        e.txt(x + 70.0, y + 17.0, Align2::CENTER_CENTER, tr(t), 12.5, if i == 2 { kit::sobre_acento() } else { kit::texto() }.gamma_multiply(k));
    }
}

fn colores(e: &Escena) {
    use crate::tema::{estado, Estado};
    for (i, (c, ic, t)) in [(Estado::Bien, "estrella", "Recomendado"), (Estado::Alerta, "campana", "Con cuidado"), (Estado::Peligro, "candado", "Mejor no tocar")].into_iter().enumerate() {
        let k = e.k(i as f32 * 0.16, 0.6);
        let c = crate::ajustes::c32(estado(c));
        let x = 62.0 + i as f32 * 178.0;
        let y = 44.0 + 18.0 * (1.0 - k);
        e.caja(x, y, 160.0, 212.0, 14.0, kit::tarjeta().gamma_multiply(k));
        e.caja(x, y, 160.0, 6.0, 3.0, c.gamma_multiply(k));
        e.p.circle_filled(e.pt(x + 80.0, y + 54.0), 26.0 * e.s, c.gamma_multiply(0.18 * k));
        e.ico(x + 80.0, y + 54.0, ic, 24.0, c.gamma_multiply(k));
        e.txt(x + 80.0, y + 98.0, Align2::CENTER_CENTER, tr(t), 14.0, kit::texto().gamma_multiply(k));
        for j in 0..3 {
            let y = y + 126.0 + j as f32 * 26.0;
            e.linea(x + 18.0, y, 78.0 - ((i + j) * 17 % 30) as f32, k);
            // El interruptor: prendido en lo verde, a medias en lo naranjo y quieto en lo rojo.
            let on = i == 0 || i == 1 && j == 0;
            let m = if on { e.k(0.7 + j as f32 * 0.12, 0.4) } else { 0.0 };
            e.caja(x + 116.0, y - 5.0, 28.0, 16.0, 8.0, if on { c.gamma_multiply(k * (0.3 + 0.7 * m)) } else { kit::control().gamma_multiply(k) });
            e.p.circle_filled(e.pt(x + 124.0 + 12.0 * m, y + 3.0), 5.5 * e.s, Color32::WHITE.gamma_multiply(k));
        }
    }
}

fn para_todos(e: &Escena) {
    // Los mismos dibujos en varios estilos.
    for (f, estilo) in ["phosphor", "mapple", "tabler", "fluent_fill"].into_iter().enumerate() {
        for (i, ic) in ["casa", "carpeta", "musica", "camara", "ajustes"].iter().enumerate() {
            let k = e.k(0.05 * (f + i) as f32, 0.5);
            let (x, y) = (72.0 + i as f32 * 56.0, 62.0 + f as f32 * 58.0);
            e.caja(x - 23.0, y - 23.0, 46.0, 46.0, 12.0, kit::tarjeta().gamma_multiply(k));
            let g = crate::iconos::glifo(estilo, ic);
            e.p.text(e.pt(x, y), Align2::CENTER_CENTER, g, FontId::new(24.0 * e.s, egui::FontFamily::Name(estilo.into())), kit::acento().gamma_multiply(k));
        }
    }
    // Y lo que dice el lector.
    let k = e.k(0.4, 0.6);
    let x = 372.0 + 24.0 * (1.0 - k);
    e.caja(x, 84.0, 212.0, 128.0, 16.0, kit::tarjeta().gamma_multiply(k));
    e.ico(x + 36.0, 118.0, "volumen", 26.0, kit::acento().gamma_multiply(k));
    for i in 0..9 {
        let alto = 8.0 + 20.0 * (i as f32 * 1.7).sin().abs() * e.k(0.6 + i as f32 * 0.05, 0.5);
        e.caja(x + 64.0 + i as f32 * 14.0, 118.0 - alto / 2.0, 7.0, alto, 3.5, kit::acento().gamma_multiply(0.7 * k));
    }
    e.txt(x + 20.0, 172.0, Align2::LEFT_CENTER, "informe.pdf, 2 MB", 14.0, kit::texto().gamma_multiply(k));
}

fn listo(e: &Escena) {
    let k = e.k(0.0, 0.6);
    e.app(320.0, 78.0, "vantel", 50.0 + 26.0 * k, k);
    for (i, (a, ic)) in [("--video", "video"), ("--musica", "musica"), ("--pdf", "documento"), ("--descargas", "bajada")].iter().enumerate() {
        let k = e.k(0.2 + i as f32 * 0.1, 0.5);
        let x = 128.0 + i as f32 * 128.0;
        let y = 204.0 + 14.0 * (1.0 - k);
        e.caja(x - 54.0, y - 40.0, 108.0, 80.0, 14.0, kit::tarjeta().gamma_multiply(k));
        e.ico(x - 24.0, y, ic, 22.0, kit::tenue().gamma_multiply(k));
        e.app(x + 22.0, y, a, 36.0, k);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cuando_se_muestra() {
        // Nunca visto o version anterior: se muestra. Un arreglo (2.0.1) no.
        assert!(None < serie("2.0.0"));
        assert!(serie("1.0.12") < serie("2.0.0"));
        assert!(serie("2.0.0\n") >= serie("2.0.1"));
        assert!(serie("2.0.9") < serie("2.1.0"));
    }

    /// Todas las paradas, en la ventana mas chica que se permite.
    #[test]
    fn foto_recorrido() {
        for (paso, w, h) in (0..PARADAS.len()).map(|p| (p, 940, 680)).chain([(0, 1080, 780), (13, 1080, 780)]) {
            let mut app = None;
            crate::kit_foto::foto(&format!("recorrido-{paso}-{w}"), w, h, "notched", |ui| {
                let a = app.get_or_insert_with(|| App { paso, ..App::nueva(ui.ctx()) });
                a.pintar(ui);
            });
        }
    }
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    let mut app = None;
    crate::kit_foto::foto(&format!("recorrido-{tema}"), 1080, 780, tema, |ui| app.get_or_insert_with(|| App { paso: 1, ..App::nueva(ui.ctx()) }).pintar(ui));
}

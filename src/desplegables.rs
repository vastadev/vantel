//! Paneles que se abren al hacer clic en cada widget.

use crate::render::{draw_text, icon_format, rect, rgba, text_format};
use crate::{clima, color_plan, iconos, num, por_consumo, red, sistema, App};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Layer, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::SystemInformation::GetLocalTime;

thread_local! {
    /// Dibujando un widget dentro del notch: sin fondo propio ni forma pegada.
    static INCRUSTADO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Dibuja el contenido de un widget sin su fondo (lo pone el notch). Mismas zonas que `dibujar`.
pub fn dibujar_incrustado(app: &App, dc: &ID2D1DeviceContext, id: &str, w: f32, h: f32, d: f32, hover: Option<&str>) -> Vec<(String, D2D_RECT_F)> {
    INCRUSTADO.with(|c| c.set(true));
    let z = dibujar(app, dc, id, w, h, d, hover, 1.0);
    INCRUSTADO.with(|c| c.set(false));
    z
}

/// El panel entero, con su fondo, en una ventana que no esta pegada a la barra (el escritorio).
pub fn dibujar_suelto(app: &App, dc: &ID2D1DeviceContext, id: &str, w: f32, h: f32, d: f32, hover: Option<&str>) -> Vec<(String, D2D_RECT_F)> {
    SUELTO.with(|c| c.set(true));
    let z = dibujar(app, dc, id, w, h, d, hover, 1.0);
    SUELTO.with(|c| c.set(false));
    z
}

/// Alto y margen lateral reales del contenido de un panel la ultima vez que se dibujo dentro del
/// notch (unidades logicas): el notch deja abajo el mismo margen que a los lados.
pub fn medido(id: &str) -> Option<(f32, f32)> {
    MEDIDOS.with(|m| m.borrow().get(id).copied())
}

thread_local! {
    static SUELTO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static MEDIDOS: std::cell::RefCell<std::collections::HashMap<String, (f32, f32)>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// Puntos suspensivos de cada formato de texto (para no crearlos en cada cuadro).
    static SIGNOS: std::cell::RefCell<std::collections::HashMap<usize, IDWriteInlineObject>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

const ANCHO: f32 = 330.0;
const M: f32 = 18.0;

pub fn tiene(id: &str) -> bool {
    matches!(id, "cpu" | "gpu" | "ram" | "discos" | "energia" | "bateria" | "reloj" | "sonido" | "microfono" | "red" | "wifi" | "usb" | "clima" | "cuenta" | "horas" | "media" | "bluetooth" | "brillo" | "inicio" | "alarmas" | "portapapeles" | "notas" | "tareas" | "procesos" | "selector" | "vantel_update" | "estante")
}

fn blanco(a: f32) -> D2D1_COLOR_F {
    crate::tema::tinta(a)
}

/// Color de acento del tema actual.
/// El desplegable abierto esta fijado: no se cierra al hacer clic fuera (clic con la rueda lo alterna).
pub static FIJADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn verde() -> D2D1_COLOR_F {
    crate::tema::acento()
}

/// Ancho y alto (en pixeles fisicos) del desplegable.
pub fn tamano(app: &App, id: &str, d: f32) -> (f32, f32) {
    let h = match id {
        "cpu" => 400.0,
        "gpu" => 470.0,
        "ram" => 420.0 + 24.0 * app.sis.d.ram_modulos.len() as f32,
        "discos" => 70.0 + 62.0 * app.sis.d.discos.len().max(1) as f32 + 96.0,
        "energia" => 70.0 + 44.0 * planes_visibles(app).len().max(1) as f32,
        "bateria" => 170.0,
        "reloj" => alto_reloj(app),
        "sonido" => 200.0 + 40.0 * crate::audio::dispositivos(false).len().max(1) as f32 + 46.0 * crate::audio::sesiones().len().max(1) as f32,
        "microfono" => 170.0 + 40.0 * crate::audio::dispositivos(true).len().max(1) as f32,
        "media" => if app.media.leer().is_some() { 330.0 } else { 120.0 },
        "bluetooth" => 180.0 + 44.0 * app.bt.leer().len().max(1) as f32,
        "brillo" => 80.0 + 64.0 * app.brillo.leer().len().max(1) as f32,
        "red" | "wifi" => alto_internet(app),
        "usb" => 70.0 + 56.0 * app.sis.d.discos.iter().filter(|k| k.tipo == 2).count().max(1) as f32,
        "clima" => 420.0,
        "cuenta" => 190.0,
        "horas" => 84.0 + 46.0 * app.cfg.horas.len().max(1) as f32,
        "inicio" => alto_inicio(app),
        "alarmas" => alto_alarmas(app),
        "portapapeles" => alto_portapapeles(app),
        "estante" => alto_estante(),
        "paquetes" => alto_paquetes(),
        "notas" => alto_notas(app),
        "tareas" => alto_tareas(app),
        "procesos" => M + 56.0 + 62.0 + 42.0 + 20.0 + PROC_FILA * app.procesos.lista.len().clamp(1, crate::procesos::FILAS) as f32 + 6.0 + 32.0 + M,
        x if x.starts_with("app:") => {
            let n = x[4..].parse::<usize>().ok().and_then(|i| app.apps.grupos.get(i)).map(|g| g.ventanas.len()).unwrap_or(0);
            M + 56.0 + APP_TARJETA * n.max(1) as f32 + M - 10.0
        }
        "aviso" => 150.0,
        "toast" => 112.0,
        "vantel_update" => 190.0,
        "menu" => alto_menu(app),
        "selector" => 70.0 + SEL_FILA * ventanas_selector(app).len().clamp(1, SEL_MAX) as f32 + 8.0,
        _ => 120.0,
    };
    let ancho = match id {
        "clima" | "reloj" => 420.0,
        "red" | "wifi" | "sonido" | "microfono" | "media" | "bluetooth" | "brillo" | "alarmas" | "portapapeles" | "notas" | "tareas" | "aviso" | "vantel_update" | "estante" => 380.0,
        "inicio" => 300.0,
        "menu" => ANCHO_MENU,
        "toast" => 360.0,
        "selector" => 420.0,
        "procesos" => 440.0,
        "paquetes" => 400.0,
        x if x.starts_with("app:") => 400.0,
        _ => ANCHO,
    };
    (ancho * d, h * d)
}

struct Lienzo<'a> {
    app: &'a App,
    dc: &'a ID2D1DeviceContext,
    d: f32,
    w: f32,
    /// Altura de la ultima fila de datos (para separar las filas seguidas con una linea fina).
    fila: std::cell::Cell<f32>,
    /// Lo mas abajo y lo mas a la izquierda que se ha dibujado.
    extremos: std::cell::Cell<(f32, f32)>,
}

impl Lienzo<'_> {
    /// Anota hasta donde llega lo dibujado.
    fn anotar(&self, x: f32, abajo: f32) {
        let (b, i) = self.extremos.get();
        self.extremos.set((b.max(abajo), i.min(x)));
    }

    fn texto(&self, s: &str, x: f32, y: f32, w: f32, h: f32, tam: f32, negrita: bool, color: D2D1_COLOR_F, alin: DWRITE_TEXT_ALIGNMENT) {
        let tam = escala(tam);
        let color = tono(color);
        if !s.is_empty() {
            // Una linea va centrada en su caja; un parrafo puede ocuparla entera.
            self.anotar(x, if h > 34.0 { y + h } else { y + h / 2.0 + tam * 0.65 });
        }
        if let Ok(f) = text_format(&self.app.gpu.dwrite, fuente_panel(tam), tam * self.d, negrita) {
            unsafe {
                // Si no cabe, se corta con puntos suspensivos en vez de cortar la letra a la mitad.
                // El signo se crea una vez por formato y se reutiliza (los formatos ya vienen de la cache).
                let clave = f.as_raw() as usize;
                let signo = SIGNOS.with(|m| {
                    let mut m = m.borrow_mut();
                    if let Some(s) = m.get(&clave) {
                        return Some(s.clone());
                    }
                    if m.len() > 300 {
                        m.clear();
                    }
                    let s = self.app.gpu.dwrite.CreateEllipsisTrimmingSign(&f).ok()?;
                    m.insert(clave, s.clone());
                    Some(s)
                });
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, signo.as_ref());
            }
            draw_text(self.dc, &f, s, rect(x * self.d, y * self.d, (x + w) * self.d, (y + h) * self.d), color, alin);
        }
    }

    /// Una cifra grande y liviana (la medida principal de un panel). Devuelve su ancho.
    fn fina(&self, s: &str, x: f32, y: f32, tam: f32, color: D2D1_COLOR_F) -> f32 {
        let Some(f) = crate::notch::fmt(self.app, tam * self.d, 200) else { return 0.0 };
        let w = crate::render::medir(&self.app.gpu.dwrite, &f, s) / self.d;
        self.anotar(x, y + tam);
        draw_text(self.dc, &f, s, rect(x * self.d, y * self.d, (x + w + 8.0) * self.d, (y + tam * 1.25) * self.d), color, DWRITE_TEXT_ALIGNMENT_LEADING);
        w
    }

    /// Fondo de una lista de datos: con el dibujo moderno no lleva tarjeta, solo un pelo que la separa de arriba.
    fn grupo(&self, x: f32, y: f32, w: f32, h: f32) {
        if crate::medida::moderna() {
            self.caja(M, y, self.w - M * 2.0, 1.0, 0.0, blanco(0.10));
        } else {
            self.tarjeta(x, y, w, h);
        }
    }

    fn icono(&self, clave: &str, x: f32, y: f32, tam: f32, color: D2D1_COLOR_F) {
        let estilo = &self.app.cfg.iconos.estilo;
        if let Ok(f) = icon_format(&self.app.gpu, estilo, tam * self.d) {
            let c = iconos::glifo(estilo, clave).to_string();
            crate::render::draw_icono(self.dc, &self.app.gpu.dwrite, &f, &c, rect(x * self.d, y * self.d, (x + tam * 1.2) * self.d, (y + tam * 1.2) * self.d), color);
        }
    }

    /// Icono centrado dentro de un recuadro.
    fn icono_centrado(&self, clave: &str, x: f32, y: f32, w: f32, h: f32, tam: f32, color: D2D1_COLOR_F) {
        let estilo = &self.app.cfg.iconos.estilo;
        if let Ok(f) = icon_format(&self.app.gpu, estilo, tam * self.d) {
            let c = iconos::glifo(estilo, clave).to_string();
            crate::render::draw_icono(self.dc, &self.app.gpu.dwrite, &f, &c, rect(x * self.d, y * self.d, (x + w) * self.d, (y + h) * self.d), color);
        }
    }

    /// Avance (0 a 1) de la animacion de hover de una zona.
    fn hv(&self, k: &str, hover: Option<&str>) -> f32 {
        let v = self.app.anim.valor_o(k, -1.0);
        if v < 0.0 {
            if hover == Some(k) { 1.0 } else { 0.0 }
        } else {
            v
        }
    }

    /// Boton con profundidad: brillo arriba, borde fino y, al pasar el mouse, un halo que crece.
    fn boton(&self, k: &str, t: &str, x: f32, y: f32, w: f32, activo: bool, hover: Option<&str>, zonas: &mut Vec<(String, D2D_RECT_F)>) {
        let h = self.hv(k, hover);
        let alto = 32.0;
        if crate::tema::t().clasico {
            self.caja(x, y, w, alto, 0.0, rgba(0.753, 0.753, 0.753, 1.0));
            self.bisel(x, y, w, alto, activo);
            let dy = if activo { 1.0 } else { 0.0 };
            self.texto(t, x + dy, y + 4.0 + dy, w, 24.0, 12.0, activo, rgba(0.0, 0.0, 0.0, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((k.to_string(), self.zona(x, y, w, alto)));
            return;
        }
        let col = if activo {
            self.relleno_activo(x, y, w, alto, 9.0, h)
        } else {
            self.relleno_inactivo(x, y, w, alto, 9.0, h);
            blanco(0.9 + 0.1 * h)
        };
        self.texto(t, x, y + 4.0, w, 24.0, 12.0, true, col, DWRITE_TEXT_ALIGNMENT_CENTER);
        zonas.push((k.to_string(), self.zona(x, y, w, alto)));
    }

    /// Fondo de un control activo segun la superficie del tema. Devuelve el color del texto que va encima.
    fn relleno_activo(&self, x: f32, y: f32, w: f32, alto: f32, r: f32, h: f32) -> D2D1_COLOR_F {
        if crate::medida::moderna() {
            // Lo encendido va en el color elegido para los controles, con la letra que se lea encima.
            let c = crate::medida::relleno();
            self.caja(x, y, w, alto, r, c);
            if h > 0.01 {
                self.caja(x, y, w, alto, r, D2D1_COLOR_F { a: 0.10 * h, ..crate::tema::sobre(c) });
            }
            return crate::tema::sobre(c);
        }
        use crate::tema::{acento_a, sobre_acento, Superficie};
        match crate::tema::t().superficie {
            Superficie::Contorno => {
                if crate::tema::t().resplandor {
                    for i in 1..=3 {
                        let e = i as f32 * 1.5;
                        self.borde(x - e, y - e, w + e * 2.0, alto + e * 2.0, r + e, acento_a((0.16 - 0.045 * i as f32) * (0.7 + 0.3 * h)));
                    }
                }
                self.caja(x, y, w, alto, r, acento_a(0.14 + 0.08 * h));
                self.borde(x, y, w, alto, r, acento_a(0.8 + 0.2 * h));
                verde()
            }
            Superficie::Tonal | Superficie::Plana => {
                self.caja(x, y, w, alto, r, verde());
                if h > 0.01 {
                    self.caja(x, y, w, alto, r, D2D1_COLOR_F { a: 0.12 * h, ..sobre_acento() });
                }
                sobre_acento()
            }
            Superficie::Bruta => {
                // Al pasar el mouse la sombra se achica: el bloque parece hundirse.
                self.bloque(x, y, w, alto, r, verde(), 3.0 - 2.0 * h);
                sobre_acento()
            }
            Superficie::Bisel => {
                self.caja(x, y, w, alto, 0.0, crate::tema::t().barra);
                self.bisel(x, y, w, alto, true);
                blanco(1.0)
            }
            Superficie::Vidrio => {
                self.caja_v(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 0.28 + 0.08 * h), rgba(1.0, 1.0, 1.0, 0.16 + 0.08 * h));
                self.borde(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 0.42 + 0.2 * h));
                blanco(1.0)
            }
            Superficie::Suave => {
                // Relleno solido del acento; al pasar el mouse se aclara un poco.
                self.caja(x, y, w, alto, r, verde());
                if h > 0.01 {
                    self.caja(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 0.14 * h));
                }
                sobre_acento()
            }
        }
    }

    /// Fondo de un control en reposo (h = avance del hover).
    fn relleno_inactivo(&self, x: f32, y: f32, w: f32, alto: f32, r: f32, h: f32) {
        use crate::tema::{acento_a, Superficie};
        match crate::tema::t().superficie {
            Superficie::Contorno => {
                self.caja(x, y, w, alto, r, blanco(0.02 + 0.05 * h));
                self.borde(x, y, w, alto, r, if h > 0.01 { acento_a(0.2 + 0.4 * h) } else { blanco(0.16) });
            }
            Superficie::Tonal => self.caja(x, y, w, alto, r, acento_a(0.1 + 0.08 * h)),
            Superficie::Plana => self.caja(x, y, w, alto, r, blanco(0.07 + 0.05 * h)),
            Superficie::Vidrio => {
                self.caja_v(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 0.1 + 0.06 * h), rgba(1.0, 1.0, 1.0, 0.05 + 0.05 * h));
                self.borde(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 0.16 + 0.1 * h));
            }
            Superficie::Bruta => {
                self.bloque(x, y, w, alto, r, rgba(1.0, 1.0, 1.0, 1.0), 2.0 - h);
                if h > 0.01 {
                    let g = crate::tema::t().grosor;
                    let rosa = crate::tema::t().acento2;
                    self.caja(x + g, y + g, w - 2.0 * g, alto - 2.0 * g, 0.0, D2D1_COLOR_F { a: 0.55 * h, ..rosa });
                }
            }
            Superficie::Bisel => {
                self.caja(x, y, w, alto, 0.0, crate::tema::t().barra);
                self.bisel(x, y, w, alto, false);
            }
            Superficie::Suave => self.caja(x, y, w, alto, r, blanco(0.08 + 0.06 * h)),
        }
    }

    /// Borde fino de 1 px alrededor de un rectangulo redondeado.
    fn borde(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F) {
        self.anotar(x, y + h);
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &color) {
                let d = self.d;
                let r = r * crate::tema::t().radio.min(1.6);
                let rr = D2D1_ROUNDED_RECT { rect: rect(x * d + 0.5, y * d + 0.5, (x + w) * d - 0.5, (y + h) * d - 0.5), radiusX: r * d, radiusY: r * d };
                self.dc.DrawRoundedRectangle(&rr, &b, 1.0, None);
            }
        }
    }

    /// Contorno de grosor `g` (en unidades logicas).
    fn trazo(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F, g: f32) {
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &color) {
                let d = self.d;
                let gp = (g * d).round().max(1.0);
                let r = r * crate::tema::t().radio.min(1.6);
                let rr = D2D1_ROUNDED_RECT { rect: rect(x * d + gp / 2.0, y * d + gp / 2.0, (x + w) * d - gp / 2.0, (y + h) * d - gp / 2.0), radiusX: r * d, radiusY: r * d };
                self.dc.DrawRoundedRectangle(&rr, &b, gp, None);
            }
        }
    }

    /// Bloque neo brutalista: sombra dura corrida `sombra` px, relleno plano y borde grueso en tinta.
    fn bloque(&self, x: f32, y: f32, w: f32, h: f32, r: f32, relleno: D2D1_COLOR_F, sombra: f32) {
        let tm = crate::tema::t();
        let tinta = D2D1_COLOR_F { a: 1.0, ..tm.texto };
        if sombra > 0.2 {
            self.caja(x + sombra, y + sombra, w, h, r, tinta);
        }
        self.caja(x, y, w, h, r, relleno);
        self.trazo(x, y, w, h, r, tinta, tm.grosor);
    }

    /// Tarjeta tipo bento: fondo apenas mas claro, brillo arriba y borde fino.
    fn tarjeta(&self, x: f32, y: f32, w: f32, h: f32) {
        if crate::tema::t().clasico {
            self.caja(x, y, w, h, 0.0, rgba(0.753, 0.753, 0.753, 1.0));
            self.bisel(x, y, w, h, true);
            return;
        }
        use crate::tema::{acento_a, Superficie};
        let tm = crate::tema::t();
        // Radio como el de los paneles (antes 12: las tarjetas se veian mas cuadradas que el panel).
        let R = (15.0 * tm.radio.min(1.4)).max(6.0);
        // Temas refinados oscuros: la tarjeta teñida del tema, borde de un pelo y un filo de luz arriba
        // (el mismo material que el notch y las ventanas).
        if let Some(tj) = tm.tarjeta.filter(|_| tm.refinado && !tm.claro && matches!(tm.superficie, Superficie::Plana | Superficie::Suave)) {
            self.caja(x, y, w, h, R, D2D1_COLOR_F { a: 0.92, ..tj });
            self.borde(x, y, w, h, R, blanco(0.07));
            self.caja(x + R * 0.8, y + 1.0, w - R * 1.6, 1.0, 0.5, rgba(1.0, 1.0, 1.0, 0.06));
            return;
        }
        match tm.superficie {
            Superficie::Contorno => {
                self.caja(x, y, w, h, R, blanco(0.02));
                self.borde(x, y, w, h, R, acento_a(0.24));
            }
            Superficie::Tonal => self.caja(x, y, w, h, R, acento_a(0.07)),
            Superficie::Plana => {
                if tm.claro {
                    self.caja(x, y, w, h, R, rgba(1.0, 1.0, 1.0, 0.92));
                    self.borde(x, y, w, h, R, blanco(0.09));
                } else {
                    self.caja(x, y, w, h, R, blanco(0.07));
                    self.borde(x, y, w, h, R, blanco(0.07));
                }
            }
            Superficie::Vidrio => {
                self.caja_v(x, y, w, h, R, rgba(1.0, 1.0, 1.0, 0.1), rgba(1.0, 1.0, 1.0, 0.04));
                self.borde(x, y, w, h, R, rgba(1.0, 1.0, 1.0, 0.16));
            }
            Superficie::Bruta => self.bloque(x, y, w, h, R, rgba(1.0, 1.0, 1.0, 1.0), 4.0),
            Superficie::Suave => {
                self.caja(x, y, w, h, R, blanco(0.05));
                self.borde(x, y, w, h, R, blanco(0.06));
            }
            // Clasico ya salio arriba con su bisel hundido.
            Superficie::Bisel => {}
        }
    }

    /// Campo de texto con cursor; se desplaza solo para que el cursor quede a la vista.
    fn campo(&self, c: &crate::campo::Campo, x: f32, y: f32, w: f32, h: f32, pista: &str) {
        use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT};
        let d = self.d;
        self.relleno_inactivo(x, y, w, h, 9.0, 0.0);
        self.caja(x + 10.0, y + h - 2.0, w - 20.0, 2.0, 1.0, verde());
        let (px, py, iw, ih) = (x + 10.0, y + 8.0, w - 20.0, h - 14.0);
        if c.texto.is_empty() {
            self.texto(pista, px + 3.0, py, iw - 3.0, 20.0, CAMPO_TAM, false, blanco(0.35), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        // Misma letra que el resto del panel (antes usaba la de la barra).
        let Ok(f) = text_format(&self.app.gpu.dwrite, fuente_panel(CAMPO_TAM), CAMPO_TAM * d, false) else { return };
        unsafe {
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let w16: Vec<u16> = c.texto.encode_utf16().collect();
            let Ok(lay) = self.app.gpu.dwrite.CreateTextLayout(&w16, &f, iw * d, 100_000.0) else { return };
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            let mut m = DWRITE_HIT_TEST_METRICS::default();
            let _ = lay.HitTestTextPosition(c.cursor_utf16(), windows::Win32::Foundation::BOOL(0), &mut cx, &mut cy, &mut m);
            let alto_linea = if m.height > 0.0 { m.height } else { CAMPO_TAM * 1.35 * d };
            let off = (cy + alto_linea - ih * d).max(0.0);
            let clip = rect(px * d, py * d, (px + iw) * d, (py + ih) * d);
            self.dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if let Ok(br) = crate::render::pincel(self.dc, &blanco(0.95)) {
                self.dc.DrawTextLayout(D2D_POINT_2F { x: px * d, y: py * d - off }, &lay, &br, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
            if c.cursor_visible() {
                if let Ok(br) = crate::render::pincel(self.dc, &verde()) {
                    let r = rect(px * d + cx, py * d + cy - off, px * d + cx + 1.6 * d, py * d + cy - off + alto_linea);
                    self.dc.FillRectangle(&r, &br);
                }
            }
            self.dc.PopAxisAlignedClip();
        }
    }

    /// Selector con botones menos y mas; la rueda del mouse sobre el valor tambien lo cambia.
    fn paso(&self, k: &str, valor: &str, x: f32, y: f32, w: f32, hover: Option<&str>, zonas: &mut Vec<(String, D2D_RECT_F)>) {
        let (km, kp, kv) = (format!("pasom:{k}"), format!("pasop:{k}"), format!("paso:{k}"));
        let sobre = [km.as_str(), kp.as_str(), kv.as_str()].contains(&hover.unwrap_or(""));
        self.relleno_inactivo(x, y, w, 32.0, 9.0, if sobre { 0.5 } else { 0.0 });
        for (kk, ic, bx) in [(&km, "−", x), (&kp, "+", x + w - 32.0)] {
            if hover == Some(kk.as_str()) {
                self.caja(bx + 3.0, y + 3.0, 26.0, 26.0, 7.0, crate::tema::acento_a(0.22));
            }
            self.texto(ic, bx, y + 2.0, 32.0, 26.0, 16.0, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((kk.to_string(), self.zona(bx, y, 32.0, 32.0)));
        }
        self.texto(valor, x + 32.0, y + 5.0, w - 64.0, 22.0, 13.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        zonas.push((kv, self.zona(x + 32.0, y, w - 64.0, 32.0)));
    }

    /// Grafico doble (bajada en verde, subida en azul) escalado al maximo de la ventana.
    fn grafico_red(&self, y: f32, baj: &std::collections::VecDeque<f64>, sub: &std::collections::VecDeque<f64>) {
        let (x0, w, h) = (M - 10.0, self.w - M * 2.0 + 20.0, 70.0);
        let (gx, gy, gw, gh) = (x0 + 10.0, y + 10.0, w - 20.0, h - 18.0);
        if crate::medida::moderna() {
            // Dos curvas sobre la misma base: la bajada con su area y la subida como una linea fina.
            let max = baj.iter().chain(sub.iter()).cloned().fold(1.0f64, f64::max) as f32;
            let serie = |s: &std::collections::VecDeque<f64>| {
                let mut v: Vec<f32> = vec![0.0; 60usize.saturating_sub(s.len())];
                v.extend(s.iter().map(|x| *x as f32));
                v
            };
            self.curva(M, y + 14.0, self.w - M * 2.0, h - 14.0, &serie(sub), max * 1.05, crate::tema::contraste(), false);
            self.curva(M, y + 14.0, self.w - M * 2.0, h - 14.0, &serie(baj), max * 1.05, verde(), true);
            self.caja(M, y + h, self.w - M * 2.0, 1.0, 0.0, blanco(0.10));
            self.texto(&crate::i18n::fmt("máx. {}", &[&red::velocidad(max as f64)]), M, y - 4.0, self.w - M * 2.0, 16.0, 11.0, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_TRAILING);
            self.anotar(M, y + h);
            return;
        }
        self.fondo_grafico(x0, y, w, h, gx, gy, gw, gh);
        let max = baj.iter().chain(sub.iter()).cloned().fold(1.0f64, f64::max) as f32;
        // Escala: el pico de la ventana, para saber cuanto representa lo alto del grafico.
        let pico = crate::i18n::fmt("máx. {}", &[&red::velocidad(max as f64)]);
        let col_pico = if crate::tema::t().grafico == crate::tema::Grafico::Monitor { rgba(0.0, 1.0, 0.0, 0.8) } else { blanco(0.45) };
        self.texto(&pico, x0 + 10.0, y + 4.0, w - 20.0, 16.0, 10.0, false, col_pico, DWRITE_TEXT_ALIGNMENT_TRAILING);
        for (serie, color, principal) in [(sub, self.color_serie(crate::tema::contraste(), true), false), (baj, self.color_serie(verde(), false), true)] {
            let mut v: Vec<f32> = vec![0.0; 60usize.saturating_sub(serie.len())];
            v.extend(serie.iter().map(|x| *x as f32));
            self.curva(gx, gy, gw, gh, &v, max * 1.1, color, principal);
        }
    }

    /// Pincel con degradado lineal entre dos puntos (en pixeles reales).
    fn degradado(&self, p0: (f32, f32), p1: (f32, f32), c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let rt: ID2D1RenderTarget = self.dc.cast().ok()?;
            let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: c0 }, D2D1_GRADIENT_STOP { position: 1.0, color: c1 }];
            let col = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: p0.0, y: p0.1 }, endPoint: D2D_POINT_2F { x: p1.0, y: p1.1 } };
            rt.CreateLinearGradientBrush(&props, None, &col).ok()
        }
    }

    /// Rectangulo redondeado con degradado vertical (c0 arriba, c1 abajo).
    fn caja_v(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) {
        self.anotar(x, y + h);
        let d = self.d;
        if let Some(b) = self.degradado((0.0, y * d), (0.0, (y + h) * d), c0, c1) {
            unsafe {
                let r = r * crate::tema::t().radio.min(1.6);
                let rr = D2D1_ROUNDED_RECT { rect: rect(x * d, y * d, (x + w) * d, (y + h) * d), radiusX: r * d, radiusY: r * d };
                self.dc.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// Rectangulo redondeado con degradado horizontal (c0 izquierda, c1 derecha).
    fn caja_h(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) {
        let d = self.d;
        if w <= 0.0 {
            return;
        }
        if let Some(b) = self.degradado((x * d, 0.0), ((x + w) * d, 0.0), c0, c1) {
            unsafe {
                let r = r * crate::tema::t().radio.min(1.6);
                let rr = D2D1_ROUNDED_RECT { rect: rect(x * d, y * d, (x + w) * d, (y + h) * d), radiusX: r * d, radiusY: r * d };
                self.dc.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// Ancho que ocupa un texto (en unidades logicas).
    fn medir(&self, s: &str, tam: f32, negrita: bool) -> f32 {
        let tam = escala(tam);
        let Ok(f) = text_format(&self.app.gpu.dwrite, fuente_panel(tam), tam, negrita) else { return 0.0 };
        unsafe {
            let w16: Vec<u16> = s.encode_utf16().collect();
            let Ok(lay) = self.app.gpu.dwrite.CreateTextLayout(&w16, &f, 10_000.0, 1_000.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace
        }
    }

    /// Barra de progreso: pista tenue y relleno con degradado que se aclara hacia la punta.
    fn progreso(&self, x: f32, y: f32, w: f32, h: f32, pct: f32, color: D2D1_COLOR_F) {
        use crate::tema::Superficie;
        // Barras un tercio mas gruesas (mas faciles de leer), centradas donde estaban.
        let (y, h) = (y - h * 0.17, h * 1.34);
        let tm = crate::tema::t();
        let lleno = (w * pct / 100.0).clamp(0.0, w);
        match tm.superficie {
            // Windows 98: canal hundido y bloques separados.
            Superficie::Bisel => {
                let hh = h.max(8.0);
                let yy = y + (h - hh) / 2.0;
                self.caja(x, yy, w, hh, 0.0, rgba(1.0, 1.0, 1.0, 1.0));
                self.bisel(x, yy, w, hh, true);
                let (bw, paso) = (6.0, 8.0);
                let fin = x + 2.0 + (lleno - 4.0).max(0.0);
                let mut bx = x + 2.0;
                while bx + bw <= fin {
                    self.caja(bx, yy + 2.0, bw, hh - 4.0, 0.0, color);
                    bx += paso;
                }
            }
            // Bruto: canal blanco con borde en tinta y relleno plano.
            Superficie::Bruta => {
                let hh = h.max(8.0);
                let yy = y + (h - hh) / 2.0;
                self.caja(x, yy, w, hh, 0.0, rgba(1.0, 1.0, 1.0, 1.0));
                if lleno > 0.5 {
                    self.caja(x, yy, lleno, hh, 0.0, color);
                }
                self.trazo(x, yy, w, hh, 0.0, blanco(1.0), tm.grosor);
            }
            _ => {
                // Sin alarma que dar, el relleno va en la tinta; con color solo cuando algo pasa.
                let propio = verde();
                let color = if crate::medida::moderna() && (color.r - propio.r).abs() + (color.g - propio.g).abs() + (color.b - propio.b).abs() < 0.01 { crate::medida::relleno() } else { color };
                self.caja(x, y, w, h, h / 2.0, blanco(0.09));
                if lleno > 0.5 {
                    self.caja(x, y, lleno.max(h), h, h / 2.0, color);
                }
            }
        }
    }

    /// Deslizador: pista, relleno con degradado y perilla blanca con sombra y centro de color.
    fn deslizador(&self, x: f32, cy: f32, w: f32, pct: f32, color: D2D1_COLOR_F, grueso: f32) {
        self.progreso(x, cy - grueso / 2.0, w, grueso, pct, color);
        let kx = x + w * pct.clamp(0.0, 100.0) / 100.0;
        let r = grueso + 3.0;
        let tm = crate::tema::t();
        match tm.superficie {
            // Pulgar rectangular con bisel, como en Windows 98.
            crate::tema::Superficie::Bisel => {
                self.caja(kx - 5.0, cy - 10.0, 10.0, 20.0, 0.0, tm.barra);
                self.bisel(kx - 5.0, cy - 10.0, 10.0, 20.0, false);
            }
            crate::tema::Superficie::Bruta => self.bloque(kx - 7.0, cy - 9.0, 14.0, 18.0, 0.0, rgba(1.0, 1.0, 1.0, 1.0), 2.0),
            _ if tm.claro => {
                // En temas claros una perilla blanca se pierde: aro de tinta y centro del color del panel.
                self.circulo(kx, cy, r, blanco(0.9));
                self.circulo(kx, cy, r - 2.0, tm.panel_arriba);
            }
            _ => {
                self.circulo(kx, cy + 1.0, r + 1.5, rgba(0.0, 0.0, 0.0, 0.25));
                self.circulo(kx, cy, r, rgba(1.0, 1.0, 1.0, 1.0));
            }
        }
    }

    /// Elemento elegido de una lista: tinte suave, borde fino y barrita de acento a la izquierda.
    fn seleccion(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        use crate::tema::{acento_a, Superficie};
        match crate::tema::t().superficie {
            Superficie::Contorno => {
                self.caja(x, y, w, h, r, acento_a(0.09));
                self.borde(x, y, w, h, r, acento_a(0.6));
            }
            Superficie::Tonal => self.caja(x, y, w, h, r, acento_a(0.2)),
            Superficie::Plana => {
                self.caja(x, y, w, h, r, acento_a(0.12));
                self.caja(x + 1.0, y + h * 0.25, 3.0, h * 0.5, 1.5, verde());
            }
            Superficie::Vidrio => {
                self.caja(x, y, w, h, r, rgba(1.0, 1.0, 1.0, 0.14));
                self.borde(x, y, w, h, r, rgba(1.0, 1.0, 1.0, 0.26));
            }
            Superficie::Bruta => self.bloque(x, y, w, h, r, verde(), 0.0),
            Superficie::Bisel => self.caja(x, y, w, h, 0.0, verde()),
            Superficie::Suave => self.caja(x, y, w, h, r, acento_a(0.17)),
        }
    }

    /// Ficha pequena con icono y texto (por ejemplo la temperatura).
    fn ficha(&self, icono: &str, texto: &str, xd: f32, y: f32, color: D2D1_COLOR_F) {
        if crate::medida::moderna() {
            // Un dato de al lado: icono en su color y el numero en la tinta, sin pastilla.
            let tw = self.medir(texto, 14.0, true);
            self.icono_centrado(icono, xd - tw - 26.0, y, 20.0, 28.0, 15.0, color);
            self.texto(texto, xd - tw - 3.0, y + 2.0, tw + 5.0, 24.0, 14.0, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
            return;
        }
        let tw = self.medir(texto, 13.0, true);
        let w = tw + 40.0;
        let x = xd - w;
        self.caja(x, y, w, 28.0, 14.0, D2D1_COLOR_F { a: 0.14, ..color });
        self.borde(x, y, w, 28.0, 14.0, D2D1_COLOR_F { a: 0.3, ..color });
        self.icono_centrado(icono, x + 6.0, y, 20.0, 28.0, 14.0, color);
        self.texto(texto, x + 28.0, y + 2.0, tw + 6.0, 24.0, 13.0, true, color, DWRITE_TEXT_ALIGNMENT_LEADING);
    }

    /// Geometria de una serie (en pixeles reales). `forma`: 0 suave, 1 recta, 2 escalones.
    /// Con `base`, la figura se cierra hasta esa altura para poder rellenarla.
    fn trazado(&self, pts: &[D2D_POINT_2F], forma: u8, base: Option<f32>) -> Option<ID2D1PathGeometry> {
        if pts.len() < 2 {
            return None;
        }
        unsafe {
            let fab: ID2D1Factory = self.dc.GetFactory().ok()?;
            let g = fab.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            s.BeginFigure(pts[0], if base.is_some() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            for i in 1..pts.len() {
                let (a, b) = (pts[i - 1], pts[i]);
                match forma {
                    2 => {
                        s.AddLine(D2D_POINT_2F { x: b.x, y: a.y });
                        s.AddLine(b);
                    }
                    1 => s.AddLine(b),
                    _ => {
                        let mx = (a.x + b.x) / 2.0;
                        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: D2D_POINT_2F { x: mx, y: a.y }, point2: D2D_POINT_2F { x: mx, y: b.y }, point3: b });
                    }
                }
            }
            if let Some(y) = base {
                s.AddLine(D2D_POINT_2F { x: pts[pts.len() - 1].x, y });
                s.AddLine(D2D_POINT_2F { x: pts[0].x, y });
            }
            s.EndFigure(if base.is_some() { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            s.Close().ok()?;
            Some(g)
        }
    }

    /// Rellena una geometria con un color plano.
    fn llenar(&self, g: &ID2D1PathGeometry, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &c) {
                self.dc.FillGeometry(g, &b, None);
            }
        }
    }

    /// Rellena una geometria con un degradado vertical entre `y0` y `y1` (en pixeles reales).
    fn llenar_v(&self, g: &ID2D1PathGeometry, y0: f32, y1: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) {
        if let Some(b) = self.degradado((0.0, y0), (0.0, y1), c0, c1) {
            unsafe {
                self.dc.FillGeometry(g, &b, None);
            }
        }
    }

    /// Traza una geometria con un color plano y el grosor dado (en pixeles reales).
    fn trazar(&self, g: &ID2D1PathGeometry, c: D2D1_COLOR_F, grosor: f32) {
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &c) {
                self.dc.DrawGeometry(g, &b, grosor, None);
            }
        }
    }

    /// Punto en pixeles reales.
    fn punto(&self, p: D2D_POINT_2F, r: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &c) {
                self.dc.FillEllipse(&D2D1_ELLIPSE { point: p, radiusX: r, radiusY: r }, &b);
            }
        }
    }

    /// Una serie del grafico de historial, dibujada segun el estilo del tema.
    /// `principal`: la serie de arriba (la que se rellena); la secundaria va solo con linea.
    fn curva(&self, x0: f32, y0: f32, w: f32, h: f32, valores: &[f32], max: f32, color: D2D1_COLOR_F, principal: bool) {
        use crate::tema::Grafico;
        if valores.len() < 2 {
            return;
        }
        let d = self.d;
        let tm = crate::tema::t();
        let n = valores.len();
        let paso = w / (n - 1) as f32;
        let alto = |v: f32| (v / max).clamp(0.0, 1.0) * h;
        let pts: Vec<D2D_POINT_2F> = valores.iter().enumerate().map(|(i, v)| D2D_POINT_2F { x: (x0 + i as f32 * paso) * d, y: (y0 + h - alto(*v)) * d }).collect();
        let base = (y0 + h) * d;
        let (arriba, abajo) = (y0 * d, base);
        let ultimo = pts[n - 1];
        let mas_claro = |c: D2D1_COLOR_F, k: f32| D2D1_COLOR_F { r: c.r + (1.0 - c.r) * k, g: c.g + (1.0 - c.g) * k, b: c.b + (1.0 - c.b) * k, a: c.a };
        match if crate::medida::moderna() { Grafico::Fino } else { tm.grafico } {
            // Linea fina y area con degradado largo; el valor actual lleva un aro.
            Grafico::Fino => {
                if principal {
                    // El area arranca en la altura del valor mas alto (no en el techo del grafico): asi
                    // el degradado se ve completo aunque el uso sea bajo.
                    let tope = pts.iter().map(|p| p.y).fold(abajo, f32::min);
                    if let Some(g) = self.trazado(&pts, 0, Some(base)) {
                        self.llenar_v(&g, tope, abajo, D2D1_COLOR_F { a: 0.34, ..color }, D2D1_COLOR_F { a: 0.0, ..color });
                    }
                }
                if let Some(g) = self.trazado(&pts, 0, None) {
                    if principal {
                        self.trazar(&g, D2D1_COLOR_F { a: 0.14, ..color }, 6.0 * d);
                    }
                    self.trazar(&g, D2D1_COLOR_F { a: if principal { 1.0 } else { 0.75 }, ..color }, if principal { 1.8 * d } else { 1.3 * d });
                }
                if principal {
                    // Guia vertical tenue hasta el valor actual y marca con aro.
                    if let Ok(b) = crate::render::pincel(self.dc, &D2D1_COLOR_F { a: 0.25, ..color }) {
                        unsafe {
                            self.dc.FillRectangle(&rect(ultimo.x - 0.5, ultimo.y, ultimo.x + 0.5, base), &b);
                        }
                    }
                    self.punto(ultimo, 8.0 * d, D2D1_COLOR_F { a: 0.14, ..color });
                    self.punto(ultimo, 4.2 * d, color);
                    self.punto(ultimo, 2.0 * d, tm.panel_abajo);
                }
            }
            // El trazo lleva el degradado cian a verde de punta a punta, con brillo debajo.
            Grafico::Degradado => {
                let (c0, c1) = (rgba(0.2, 0.8, 1.0, 1.0), rgba(0.0, 1.0, 0.6, 1.0));
                let (izq, der) = (x0 * d, (x0 + w) * d);
                if principal {
                    if let Some(g) = self.trazado(&pts, 0, Some(base)) {
                        self.llenar_v(&g, arriba, abajo, D2D1_COLOR_F { a: 0.2, ..c0 }, D2D1_COLOR_F { a: 0.0, ..c1 });
                    }
                }
                if let Some(g) = self.trazado(&pts, 0, None) {
                    let (a0, a1) = if principal { (c0, c1) } else { (D2D1_COLOR_F { a: 0.7, ..color }, D2D1_COLOR_F { a: 0.7, ..color }) };
                    unsafe {
                        if principal {
                            if let Some(b) = self.degradado((izq, 0.0), (der, 0.0), D2D1_COLOR_F { a: 0.22, ..a0 }, D2D1_COLOR_F { a: 0.22, ..a1 }) {
                                self.dc.DrawGeometry(&g, &b, 5.0 * d, None);
                            }
                        }
                        if let Some(b) = self.degradado((izq, 0.0), (der, 0.0), a0, a1) {
                            self.dc.DrawGeometry(&g, &b, if principal { 2.0 * d } else { 1.3 * d }, None);
                        }
                    }
                }
                if principal {
                    self.punto(ultimo, 3.2 * d, c1);
                }
            }
            // Area tonal maciza con borde grueso: se lee como un relieve.
            Grafico::Tonal => {
                if principal {
                    if let Some(g) = self.trazado(&pts, 0, Some(base)) {
                        self.llenar(&g, D2D1_COLOR_F { a: 0.3, ..color });
                    }
                }
                if let Some(g) = self.trazado(&pts, 0, None) {
                    self.trazar(&g, color, if principal { 3.0 * d } else { 2.0 * d });
                }
                if principal {
                    self.punto(ultimo, 4.5 * d, color);
                }
            }
            // Tramos rectos, relleno plano y parejo.
            Grafico::Cuadricula => {
                if principal {
                    if let Some(g) = self.trazado(&pts, 1, Some(base)) {
                        self.llenar(&g, D2D1_COLOR_F { a: 0.18, ..color });
                    }
                }
                if let Some(g) = self.trazado(&pts, 1, None) {
                    self.trazar(&g, color, 1.5 * d);
                }
            }
            // Linea blanca luminosa sobre area esmerilada.
            Grafico::Vidrio => {
                let c = if principal { rgba(1.0, 1.0, 1.0, 1.0) } else { color };
                if principal {
                    if let Some(g) = self.trazado(&pts, 0, Some(base)) {
                        self.llenar_v(&g, arriba, abajo, rgba(1.0, 1.0, 1.0, 0.24), rgba(1.0, 1.0, 1.0, 0.02));
                    }
                }
                if let Some(g) = self.trazado(&pts, 0, None) {
                    self.trazar(&g, D2D1_COLOR_F { a: 0.22, ..c }, 4.0 * d);
                    self.trazar(&g, c, 1.4 * d);
                }
                if principal {
                    self.punto(ultimo, 3.0 * d, c);
                }
            }
            // Administrador de tareas: escalones de un pixel, sin relleno.
            Grafico::Monitor => {
                if let Some(g) = self.trazado(&pts, 2, None) {
                    self.trazar(&g, color, 1.0f32.max(d.round()));
                }
            }
            // Linea encendida (tres pasadas de brillo) y area de magenta a cian.
            Grafico::Synth => {
                if principal {
                    if let Some(g) = self.trazado(&pts, 0, Some(base)) {
                        self.llenar_v(&g, arriba, abajo, D2D1_COLOR_F { a: 0.32, ..tm.acento }, D2D1_COLOR_F { a: 0.0, ..tm.acento2 });
                    }
                }
                if let Some(g) = self.trazado(&pts, 0, None) {
                    self.trazar(&g, D2D1_COLOR_F { a: 0.12, ..color }, 9.0 * d);
                    self.trazar(&g, D2D1_COLOR_F { a: 0.3, ..color }, 4.0 * d);
                    self.trazar(&g, mas_claro(color, 0.45), 1.4 * d);
                }
                if principal {
                    self.punto(ultimo, 6.0 * d, D2D1_COLOR_F { a: 0.25, ..color });
                    self.punto(ultimo, 2.4 * d, mas_claro(color, 0.6));
                }
            }
            // Grafico impreso: tinta fina, un punto cada 10 segundos, sin relleno.
            Grafico::Tinta => {
                if let Some(g) = self.trazado(&pts, 1, None) {
                    self.trazar(&g, color, if principal { 1.3 * d } else { 1.0 * d });
                }
                if principal {
                    for (i, p) in pts.iter().enumerate() {
                        if (n - 1 - i) % 10 == 0 {
                            self.punto(*p, 2.6 * d, tm.panel_arriba);
                            self.punto(*p, 1.8 * d, color);
                        }
                    }
                }
            }
            // Osciloscopio: trama de lineas verticales bajo la curva y escalones con brillo.
            Grafico::Fosforo => {
                if principal {
                    if let Ok(b) = crate::render::pincel(self.dc, &D2D1_COLOR_F { a: 0.22, ..color }) {
                        for (i, p) in pts.iter().enumerate() {
                            if i % 2 == 0 {
                                unsafe {
                                    self.dc.FillRectangle(&rect(p.x.round(), p.y, p.x.round() + 1.0, base), &b);
                                }
                            }
                        }
                    }
                }
                if let Some(g) = self.trazado(&pts, 2, None) {
                    self.trazar(&g, D2D1_COLOR_F { a: 0.25, ..color }, 4.0 * d);
                    self.trazar(&g, mas_claro(color, 0.25), 1.0f32.max(d.round()));
                }
            }
            // Columnas macizas con borde de tinta; la serie secundaria, solo la tapa.
            Grafico::Columnas => {
                let tinta = D2D1_COLOR_F { a: 1.0, ..tm.texto };
                let cw = (paso - 1.5).max(1.0);
                for (i, v) in valores.iter().enumerate() {
                    let hh = alto(*v);
                    if hh < 0.5 {
                        continue;
                    }
                    let xx = (x0 + i as f32 * paso - cw / 2.0).max(x0);
                    if principal {
                        self.caja(xx, y0 + h - hh, cw, hh, 0.0, color);
                        self.caja(xx, y0 + h - hh, cw, 1.0, 0.0, tinta);
                    } else {
                        self.caja(xx, y0 + h - hh - 1.0, cw, 2.5, 0.0, color);
                    }
                }
                self.caja(x0, y0 + h, w, 2.0, 0.0, tinta);
            }
        }
    }

    /// Fondo y cuadricula de un grafico segun el tema. (x, y, w, h) es la tarjeta; (gx, gy, gw, gh) el area de datos.
    /// `escala`: Some(max) para escribir la escala al costado (Papel).
    fn fondo_grafico(&self, x: f32, y: f32, w: f32, h: f32, gx: f32, gy: f32, gw: f32, gh: f32) {
        use crate::tema::Grafico;
        let tm = crate::tema::t();
        let linea = |x: f32, y: f32, w: f32, hh: f32, c: D2D1_COLOR_F| self.caja(x, y, w, hh, 0.0, c);
        match tm.grafico {
            Grafico::Monitor => {
                self.caja(x, y, w, h, 0.0, rgba(0.0, 0.0, 0.0, 1.0));
                self.bisel(x, y, w, h, true);
                let c = rgba(0.0, 0.5, 0.25, 1.0);
                for k in 1..4 {
                    linea(gx, gy + gh * k as f32 / 4.0, gw, 1.0, c);
                }
                for k in 1..12 {
                    linea(gx + gw * k as f32 / 12.0, gy, 1.0, gh, c);
                }
            }
            Grafico::Synth => {
                // Cielo oscuro y suelo con cuadricula que se aleja hacia el horizonte.
                self.caja_v(x, y, w, h, 12.0, rgba(0.1, 0.03, 0.18, 0.95), rgba(0.02, 0.02, 0.07, 0.95));
                self.borde(x, y, w, h, 12.0, crate::tema::acento_a(0.35));
                let horizonte = gy + gh * 0.45;
                let c = D2D1_COLOR_F { a: 0.22, ..tm.acento2 };
                let mut t = 0.0f32;
                for _ in 0..6 {
                    t = t * 0.6 + 0.4;
                    let yy = horizonte + (gy + gh - horizonte) * t;
                    linea(gx, yy, gw, 1.0, c);
                }
                linea(gx, horizonte, gw, 1.0, D2D1_COLOR_F { a: 0.5, ..tm.acento });
                let cx = gx + gw / 2.0;
                unsafe {
                    if let Ok(b) = crate::render::pincel(self.dc, &c) {
                        let d = self.d;
                        for k in -6..=6 {
                            let xb = cx + k as f32 * gw / 9.0;
                            let xt = cx + k as f32 * gw / 40.0;
                            self.dc.DrawLine(D2D_POINT_2F { x: xt * d, y: horizonte * d }, D2D_POINT_2F { x: xb * d, y: (gy + gh) * d }, &b, 1.0, None);
                        }
                    }
                }
            }
            Grafico::Fino => {
                self.tarjeta(x, y, w, h);
                linea(gx, gy + gh / 2.0, gw, 1.0, blanco(0.05));
                linea(gx, gy + gh, gw, 1.0, blanco(0.1));
            }
            Grafico::Degradado => {
                self.tarjeta(x, y, w, h);
                // Reticula de puntos.
                for f in 1..4 {
                    for c in 0..=12 {
                        self.circulo(gx + gw * c as f32 / 12.0, gy + gh * f as f32 / 4.0, 0.9, crate::tema::acento_a(0.3));
                    }
                }
            }
            Grafico::Tonal => self.tarjeta(x, y, w, h),
            Grafico::Cuadricula => {
                self.tarjeta(x, y, w, h);
                for k in 1..4 {
                    linea(gx, gy + gh * k as f32 / 4.0, gw, 1.0, blanco(0.07));
                }
                for k in 1..8 {
                    linea(gx + gw * k as f32 / 8.0, gy, 1.0, gh, blanco(0.07));
                }
            }
            Grafico::Vidrio => {
                self.tarjeta(x, y, w, h);
                for k in 1..4 {
                    linea(gx, gy + gh * k as f32 / 4.0, gw, 1.0, rgba(1.0, 1.0, 1.0, 0.1));
                }
            }
            Grafico::Tinta => {
                self.tarjeta(x, y, w, h);
                // Guias punteadas y linea base de tinta.
                for k in 1..4 {
                    let yy = gy + gh * k as f32 / 4.0;
                    let mut xx = gx;
                    while xx < gx + gw {
                        linea(xx, yy, 3.0f32.min(gx + gw - xx), 1.0, blanco(0.2));
                        xx += 7.0;
                    }
                }
                linea(gx, gy + gh, gw, 1.0, blanco(0.7));
            }
            Grafico::Fosforo => {
                self.tarjeta(x, y, w, h);
                for k in 1..4 {
                    let yy = gy + gh * k as f32 / 4.0;
                    let mut xx = gx;
                    while xx < gx + gw {
                        linea(xx, yy, 1.0, 1.0, crate::tema::acento_a(0.3));
                        xx += 4.0;
                    }
                }
            }
            Grafico::Columnas => {
                self.tarjeta(x, y, w, h);
                for k in 1..4 {
                    linea(gx, gy + gh * k as f32 / 4.0, gw, 1.0, blanco(0.14));
                }
            }
        }
    }

    /// Color de una serie del grafico: en Clasico el verde y el amarillo del Administrador de tareas.
    fn color_serie(&self, c: D2D1_COLOR_F, segunda: bool) -> D2D1_COLOR_F {
        if crate::tema::t().grafico == crate::tema::Grafico::Monitor {
            if segunda { rgba(1.0, 1.0, 0.0, 1.0) } else { rgba(0.0, 1.0, 0.0, 1.0) }
        } else {
            c
        }
    }

    /// Escala al costado del grafico (solo en Papel, como en un grafico impreso).
    fn escala_grafico(&self, gx: f32, gy: f32, gw: f32, gh: f32, arriba: &str, medio: &str) {
        if crate::tema::t().grafico != crate::tema::Grafico::Tinta {
            return;
        }
        self.texto(arriba, gx, gy - 7.0, gw, 14.0, 9.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
        if !medio.is_empty() {
            self.texto(medio, gx, gy + gh / 2.0 - 7.0, gw, 14.0, 9.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
    }

    fn caja(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: D2D1_COLOR_F) {
        self.anotar(x, y + h);
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &color) {
                let r = r * crate::tema::t().radio.min(1.6);
                let rr = D2D1_ROUNDED_RECT { rect: rect(x * self.d, y * self.d, (x + w) * self.d, (y + h) * self.d), radiusX: r * self.d, radiusY: r * self.d };
                self.dc.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    fn circulo(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &color) {
                self.dc.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx * self.d, y: cy * self.d }, radiusX: r * self.d, radiusY: r * self.d }, &b);
            }
        }
    }

    fn zona(&self, x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
        rect(x * self.d, y * self.d, (x + w) * self.d, (y + h) * self.d)
    }

    /// Bisel 3D de Windows clasico: luz arriba e izquierda, sombra abajo y derecha (al reves si va hundido).
    fn bisel(&self, x: f32, y: f32, w: f32, h: f32, hundido: bool) {
        let (luz, medio, sombra) = (rgba(1.0, 1.0, 1.0, 1.0), rgba(0.5, 0.5, 0.5, 1.0), rgba(0.0, 0.0, 0.0, 1.0));
        let (a1, a2, b1, b2) = if hundido { (medio, sombra, luz, rgba(0.875, 0.875, 0.875, 1.0)) } else { (luz, rgba(0.875, 0.875, 0.875, 1.0), sombra, medio) };
        let linea = |x: f32, y: f32, w: f32, h: f32, c: D2D1_COLOR_F| unsafe {
            if let Ok(b) = crate::render::pincel(self.dc, &c) {
                let d = self.d;
                self.dc.FillRectangle(&rect((x * d).round(), (y * d).round(), ((x + w) * d).round().max((x * d).round() + 1.0), ((y + h) * d).round().max((y * d).round() + 1.0)), &b);
            }
        };
        let p = 1.0 / self.d;
        linea(x, y, w, p, a1);
        linea(x, y, p, h, a1);
        linea(x + p, y + p, w - 2.0 * p, p, a2);
        linea(x + p, y + p, p, h - 2.0 * p, a2);
        linea(x, y + h - p, w, p, b1);
        linea(x + w - p, y, p, h, b1);
        linea(x + p, y + h - 2.0 * p, w - 2.0 * p, p, b2);
        linea(x + w - 2.0 * p, y + p, p, h - 2.0 * p, b2);
    }

    fn encabezado(&self, clave: &str, titulo: &str, sub: &str) -> f32 {
        if crate::tema::t().clasico {
            // Barra de titulo azul degradada, texto blanco en negrita.
            let t = crate::tema::t();
            self.caja_h(4.0, 4.0, self.w - 8.0, 24.0, 0.0, t.acento, t.acento2);
            self.icono_centrado(clave, 8.0, 4.0, 20.0, 24.0, 13.0, rgba(1.0, 1.0, 1.0, 1.0));
            self.texto(titulo, 30.0, 4.0, self.w - 40.0, 24.0, 12.0, true, rgba(1.0, 1.0, 1.0, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            if !sub.is_empty() {
                self.texto(sub, M, M + 20.0, self.w - M * 2.0, 20.0, 11.0, false, blanco(0.75), DWRITE_TEXT_ALIGNMENT_LEADING);
                return M + 48.0;
            }
            return M + 30.0;
        }
        if crate::medida::moderna() {
            // El icono suelto y el titulo: sin la plaquita de color repetida en cada panel.
            self.icono_centrado(clave, M - 3.0, M - 6.0, 24.0, 30.0, 18.0, blanco(0.9));
            self.texto(&crate::tema::titulo(titulo), M + 30.0, M - 5.0, self.w - M * 2.0 - 30.0, 28.0, 15.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            if sub.is_empty() {
                return M + 38.0;
            }
            self.texto(sub, M, M + 27.0, self.w - M * 2.0, 20.0, 12.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            return M + 56.0;
        }
        {
            use crate::tema::{acento_a, sobre_acento, Superficie};
            let (tx, ty, ts) = (M - 5.0, M - 7.0, 34.0);
            let tm = crate::tema::t();
            let ico = match tm.superficie {
                Superficie::Contorno => {
                    if tm.resplandor {
                        self.borde(tx - 2.0, ty - 2.0, ts + 4.0, ts + 4.0, 11.0, acento_a(0.14));
                    }
                    self.caja(tx, ty, ts, ts, 9.0, acento_a(0.08));
                    self.borde(tx, ty, ts, ts, 9.0, acento_a(0.6));
                    verde()
                }
                Superficie::Tonal => {
                    self.caja(tx, ty, ts, ts, 15.0, verde());
                    sobre_acento()
                }
                Superficie::Plana => {
                    self.caja(tx, ty, ts, ts, 9.0, acento_a(0.13));
                    verde()
                }
                Superficie::Vidrio => {
                    self.caja(tx, ty, ts, ts, 9.0, rgba(1.0, 1.0, 1.0, 0.14));
                    self.borde(tx, ty, ts, ts, 9.0, rgba(1.0, 1.0, 1.0, 0.24));
                    blanco(1.0)
                }
                Superficie::Bruta => {
                    // Rosa en el icono del titulo: el amarillo queda para lo activo.
                    self.bloque(tx, ty, ts, ts, 9.0, tm.acento2, 2.0);
                    blanco(1.0)
                }
                Superficie::Bisel => {
                    self.caja(tx, ty, ts, ts, 0.0, acento_a(0.16));
                    verde()
                }
                Superficie::Suave => {
                    // Solido, sin degradado.
                    self.caja(tx, ty, ts, ts, 9.0, tm.acento);
                    sobre_acento()
                }
            };
            self.icono_centrado(clave, tx, ty, ts, ts, 18.0, ico);
        }
        self.texto(&crate::tema::titulo(titulo), M + 38.0, M - 4.0, self.w - M * 2.0 - 38.0, 28.0, 17.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        let fin = if !sub.is_empty() {
            self.texto(sub, M, M + 29.0, self.w - M * 2.0, 20.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            M + 56.0
        } else {
            M + 38.0
        };
        let tm = crate::tema::t();
        if tm.superficie == crate::tema::Superficie::Bruta {
            self.caja(M - 10.0, fin - 9.0, self.w - M * 2.0 + 20.0, tm.grosor, 0.0, blanco(1.0));
        }
        fin
    }

    fn grafico(&self, y: f32, hist: &std::collections::VecDeque<f32>, color: D2D1_COLOR_F) {
        let (x0, w, h) = (M - 10.0, self.w - M * 2.0 + 20.0, 78.0);
        let (gx, gy, gw, gh) = (x0 + 10.0, y + 10.0, w - 20.0, h - 18.0);
        if crate::medida::moderna() {
            let mut v: Vec<f32> = vec![0.0; sistema::HISTORIAL.saturating_sub(hist.len())];
            v.extend(hist.iter().copied());
            // Referencias del 100 % y del 0 %: sin ellas no se sabe si una altura es mucho o poco.
            self.caja(M, y + 6.0, self.w - M * 2.0, 1.0, 0.0, blanco(0.06));
            self.curva(M, y + 8.0, self.w - M * 2.0, h - 12.0, &v, 100.0, color, true);
            self.caja(M, y + h - 4.0, self.w - M * 2.0, 1.0, 0.0, blanco(0.10));
            self.anotar(M, y + h);
            return;
        }
        self.fondo_grafico(x0, y, w, h, gx, gy, gw, gh);
        self.escala_grafico(gx, gy, gw, gh, "100 %", "50 %");
        let color = self.color_serie(color, false);
        // Se completa con ceros a la izquierda para que la curva siempre ocupe el ancho completo.
        let mut v: Vec<f32> = vec![0.0; sistema::HISTORIAL.saturating_sub(hist.len())];
        v.extend(hist.iter().copied());
        self.curva(gx, gy, gw, gh, &v, 100.0, color, true);
    }

    /// Titulo de una seccion del panel: etiqueta corta en el tono tenue y una linea fina hasta el borde.
    fn seccion(&self, titulo: &str, y: f32) {
        let tm = crate::tema::t();
        let ancho = self.w - M * 2.0;
        let t = crate::tema::titulo(titulo);
        let tw = self.medir(&t, 10.5, true);
        let color = if tm.superficie == crate::tema::Superficie::Bruta { blanco(0.85) } else { blanco(0.45) };
        self.texto(&t, M, y, tw + 6.0, 18.0, 10.5, true, color, DWRITE_TEXT_ALIGNMENT_LEADING);
        if tw + 14.0 < ancho {
            let grosor = if tm.superficie == crate::tema::Superficie::Bruta { tm.grosor } else { 1.0 };
            self.caja(M + tw + 10.0, y + 9.0, ancho - tw - 10.0, grosor, 0.0, blanco(if tm.superficie == crate::tema::Superficie::Bruta { 0.85 } else { 0.08 }));
        }
    }

    /// Linea bajo un grafico de porcentaje: el periodo a la izquierda; promedio y maximo a la derecha.
    fn resumen_grafico(&self, y: f32, hist: &std::collections::VecDeque<f32>) {
        let ancho = self.w - M * 2.0;
        self.texto(crate::i18n::tr("Último minuto"), M, y, ancho, 18.0, 11.0, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
        if hist.is_empty() {
            return;
        }
        let prom = hist.iter().sum::<f32>() / hist.len() as f32;
        let max = hist.iter().cloned().fold(0.0f32, f32::max);
        let partes = [(crate::i18n::tr("máx."), format!("{} %", max.round())), ("prom.", format!("{} %", prom.round()))];
        let mut x = M + ancho;
        for (etq, val) in partes {
            let wv = self.medir(&val, 11.0, true);
            x -= wv;
            self.texto(&val, x, y, wv + 4.0, 18.0, 11.0, true, blanco(0.75), DWRITE_TEXT_ALIGNMENT_LEADING);
            let we = self.medir(etq, 11.0, false);
            x -= we + 5.0;
            self.texto(etq, x, y, we + 4.0, 18.0, 11.0, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
            x -= 14.0;
        }
    }

    fn dato(&self, y: f32, etiqueta: &str, valor: &str) {
        let anterior = self.fila.replace(y);
        if (y - anterior - 24.0).abs() < 0.5 {
            self.caja(M, y - 2.5, self.w - M * 2.0, 1.0, 0.0, blanco(if crate::tema::t().claro { 0.08 } else { 0.06 }));
        }
        self.texto(etiqueta, M, y, 150.0, 22.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.texto(valor, M + 120.0, y, self.w - M * 2.0 - 120.0, 22.0, 12.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_TRAILING);
    }
}

/// Dibuja el desplegable y devuelve las zonas clicables.
pub fn dibujar(app: &App, dc: &ID2D1DeviceContext, id: &str, w_total: f32, h: f32, d: f32, hover: Option<&str>, entrada: f32) -> Vec<(String, D2D_RECT_F)> {
    // Pegado a la barra: la ventana es mas ancha que el panel para que quepan las orejas.
    let incrustado = INCRUSTADO.with(|c| c.get());
    let suelto = SUELTO.with(|c| c.get());
    let pegado = !incrustado && !suelto && es_pegado(app, id);
    let oreja = if pegado { OREJA * d } else { 0.0 };
    let w = w_total - 2.0 * oreja;
    let mut zonas = Vec::new();
    let l = Lienzo { app, dc, d, w: w / d, fila: std::cell::Cell::new(-100.0), extremos: std::cell::Cell::new((0.0, M)) };
    let sd = &app.sis.d;
    let consumo = app.cfg.iconos.modo_color == "consumo";
    let acento = |v: f32| if consumo { por_consumo(v) } else { verde() };
    unsafe {
        dc.BeginDraw();
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let tm = crate::tema::t();
        let (arriba, abajo) = (tm.panel_arriba, tm.panel_abajo);
        let rad = 16.0 * d * tm.radio.min(1.4);
        // Entrada: el panel aparece con un fundido y baja unos pixeles.
        let apertura = app.cfg.animacion.apertura.as_str();
        let recorte = entrada < 0.999 && apertura == "desplegar" && !pegado;
        if pegado {
            // La forma (cuerpo + orejas) se rellena con el color de la barra, asi barra y panel
            // se ven como una sola pieza. Despues el contenido se dibuja dentro de esa forma.
            let k = entrada.clamp(0.0, 1.0);
            let f = forma_pegada(w, h, d, rad, k);
            if let Some(geo) = geometria_pegada(dc, oreja, f) {
                if let Ok(b) = crate::render::pincel(dc, &color_barra(app)) {
                    dc.FillGeometry(&geo, &b, None);
                }
                if k < 0.999 {
                    // El contenido aparece cuando la forma ya casi tomo su tamano, y baja apenas al llegar.
                    let alfa = ((k - 0.35) / 0.65).clamp(0.0, 1.0);
                    let alfa = alfa * alfa * (3.0 - 2.0 * alfa);
                    let capa = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: rect(-10000.0, -10000.0, 10000.0, 10000.0),
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.clone().into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
                        opacity: alfa,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&capa, None::<&ID2D1Layer>);
                    drop(std::mem::ManuallyDrop::into_inner(capa.geometricMask));
                }
            }
            let baja = -(1.0 - k) * 8.0 * d;
            dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: oreja, M32: baja });
        } else if entrada < 0.999 {
            // Todas crecen un poco desde el borde de la barra (arriba al centro), que es de donde sale el panel.
            let escala = |e: f32, baja: f32| windows::Foundation::Numerics::Matrix3x2 { M11: e, M12: 0.0, M21: 0.0, M22: e, M31: (1.0 - e) * w / 2.0, M32: -baja };
            // Con vidrio el desenfoque de Windows ocupa la ventana entera: si el panel se achica
            // mientras entra, se ve una segunda caja borrosa alrededor. Ahi solo hay fundido.
            let apertura = if crate::tema::vidrio_paneles(tm.id) { "fundido" } else { apertura };
            let m = match apertura {
                // Crece desde el borde de la barra, como un menu de macOS.
                "escalar" => escala(0.86 + 0.14 * entrada, 0.0),
                "fundido" | "desplegar" | "fluido" => escala(1.0, 0.0),
                // Deslizar: baja unos pixeles y se agranda apenas mientras aparece.
                _ => escala(0.96 + 0.04 * entrada, (1.0 - entrada) * 10.0 * d),
            };
            dc.SetTransform(&m);
            // Fluido: el panel sale del borde de la barra como una gota que se estira. Primero baja
            // angosto y muy redondeado; despues se ensancha hasta su forma final. Al cerrar, el
            // mismo camino al reves: se encoge y se recoge hacia la barra.
            let mascara: Option<windows::Win32::Graphics::Direct2D::ID2D1Geometry> = if apertura == "fluido" {
                let k = entrada.clamp(0.0, 1.0);
                // El alto va adelante y el ancho lo sigue, como un liquido que cae y despues se expande.
                let eh = (k * 1.25).min(1.0);
                let ew = k * k * (3.0 - 2.0 * k);
                let sw = w * (0.22 + 0.78 * ew);
                let sh = (h * eh).max(4.0 * d);
                let x0 = (w - sw) / 2.0;
                let radio = (sw.min(sh) / 2.0) * (1.0 - k) + rad * k;
                dc.GetFactory().ok().and_then(|f| f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: rect(x0, 0.0, x0 + sw, sh), radiusX: radio, radiusY: radio }).ok()).and_then(|g| g.cast::<windows::Win32::Graphics::Direct2D::ID2D1Geometry>().ok())
            } else {
                None
            };
            let capa = D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect(-10000.0, -10000.0, 10000.0, 10000.0),
                geometricMask: std::mem::ManuallyDrop::new(mascara),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
                opacity: match apertura {
                    "desplegar" => 0.6 + 0.4 * entrada,
                    // La forma se ve casi entera desde el principio; el contenido no "aparece", se descubre.
                    "fluido" => (entrada * 3.0).min(1.0),
                    _ => entrada,
                },
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            dc.PushLayer(&capa, None::<&ID2D1Layer>);
            // La capa ya tomo su referencia a la mascara: se suelta la nuestra para no dejarla perdida.
            drop(std::mem::ManuallyDrop::into_inner(capa.geometricMask));
            // Desplegar: se va descubriendo de arriba hacia abajo, como una cortina.
            if recorte {
                dc.PushAxisAlignedClip(&rect(0.0, 0.0, w, h * entrada.max(0.05)), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }
        if !pegado && !incrustado {
        if let Ok(col) = dc.cast::<windows::Win32::Graphics::Direct2D::ID2D1RenderTarget>().and_then(|rt| {
            let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: arriba }, D2D1_GRADIENT_STOP { position: 1.0, color: abajo }];
            let c = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: 0.0, y: h } }, None, &c)
        }) {
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, w, h), radiusX: rad, radiusY: rad }, &col);
        }
        match tm.panel_borde {
            crate::tema::Borde::Color(c) => {
                if let Ok(b) = crate::render::pincel(dc, &c) {
                    let g = (tm.grosor * d).round().max(1.0);
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(g / 2.0, g / 2.0, w - g / 2.0, h - g / 2.0), radiusX: rad, radiusY: rad }, &b, g, None);
                }
            }
            crate::tema::Borde::Hype => {
                if let Some(g) = crate::render::pincel_hype(dc, rect(0.0, 0.0, w, h), 0.93) {
                    let t = 2.0 * d;
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(t / 2.0, t / 2.0, w - t / 2.0, h - t / 2.0), radiusX: rad, radiusY: rad }, &g, t, None);
                }
            }
            crate::tema::Borde::Bisel => l.bisel(0.0, 0.0, w / d, h / d, false),
            crate::tema::Borde::Ninguno => {}
        }
        // Linea de luz en el borde de arriba, mas intensa al centro: blanca, o del acento en los temas con resplandor.
        if !tm.clasico && !tm.claro {
            let luz = if tm.resplandor { D2D1_COLOR_F { a: 0.7, ..tm.acento } } else if tm.superficie == crate::tema::Superficie::Suave { rgba(1.0, 1.0, 1.0, 0.09) } else { rgba(1.0, 1.0, 1.0, 0.16) };
            if let Ok(col) = dc.cast::<windows::Win32::Graphics::Direct2D::ID2D1RenderTarget>().and_then(|rt| {
                let paradas = [D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { a: 0.0, ..luz } }, D2D1_GRADIENT_STOP { position: 0.5, color: luz }, D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { a: 0.0, ..luz } }];
                let c = rt.CreateGradientStopCollection(&paradas, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0.0, y: 0.0 }, endPoint: D2D_POINT_2F { x: w, y: 0.0 } }, None, &c)
            }) {
                dc.FillRectangle(&rect(rad, 0.5, w - rad, 1.5), &col);
            }
        }
        // Lineas de barrido CRT (estaticas): solo en los temas retro.
        if tm.barrido {
            if let Ok(lb) = crate::render::pincel(dc, &rgba(0.0, 0.0, 0.0, 0.2)) {
                let paso = (3.0 * d).round().max(2.0);
                let mut yy = 1.0f32;
                while yy < h {
                    dc.FillRectangle(&rect(0.0, yy, w, yy + 1.0), &lb);
                    yy += paso;
                }
            }
        }
        }
    }
    let ancho = l.w - M * 2.0;
    match id {
        "cpu" => {
            let y = l.encabezado("cpu", crate::i18n::tr("Procesador"), &sd.cpu_nombre);
            cifra(&l, y, &sd.cpu.round().to_string(), "%", crate::i18n::tr("en uso"));
            temperatura_panel(&l, y, sd.cpu_temp);
            l.grafico(y + 48.0, &sd.hist_cpu, acento(sd.cpu));
            l.resumen_grafico(y + 130.0, &sd.hist_cpu);
            // Sin temperatura, la ficha de arriba muestra la velocidad actual.
            if sd.cpu_temp.is_none() && sd.cpu_ghz > 0.0 {
                l.ficha("rayo", &crate::i18n::fmt("{} GHz", &[&num(sd.cpu_ghz, 2)]), M + ancho, y + 6.0, verde());
            }
            l.grupo(M - 10.0, y + 148.0, ancho + 20.0, 154.0);
            let ghz = if sd.cpu_ghz > 0.0 { crate::i18n::fmt("{} GHz", &[&num(sd.cpu_ghz, 2)]) } else { "--".into() };
            l.dato(y + 156.0, crate::i18n::tr("Velocidad actual"), &ghz);
            l.dato(y + 180.0, crate::i18n::tr("Velocidad base"), &crate::i18n::fmt("{} GHz", &[&num(sd.cpu_base_mhz as f32 / 1000.0, 2)]));
            l.dato(y + 204.0, crate::i18n::tr("Núcleos"), &crate::i18n::fmt("{} físicos · {} lógicos", &[&sd.nucleos_fisicos, &sd.nucleos]));
            if sd.l3_mb > 0.0 {
                l.dato(y + 228.0, crate::i18n::tr("Caché L3"), &format!("{} MB", sd.l3_mb.round()));
            }
            l.dato(y + 252.0, crate::i18n::tr("Procesos"), &crate::i18n::fmt("{} · {} subprocesos", &[&sd.procesos, &sd.subprocesos]));
            let e = sd.encendido_s;
            l.dato(y + 276.0, crate::i18n::tr("Tiempo encendido"), &crate::i18n::fmt("{} d {} h {} min", &[&(e / 86400), &((e % 86400) / 3600), &((e % 3600) / 60)]));
        }
        "gpu" => {
            let y = l.encabezado("gpu", crate::i18n::tr("Tarjeta gráfica"), &sd.gpu_nombre);
            match sd.gpu {
                Some(g) => {
                    cifra(&l, y, &g.round().to_string(), "%", crate::i18n::tr("en uso"));
                    temperatura_panel(&l, y, sd.gpu_temp);
                    l.grafico(y + 48.0, &sd.hist_gpu, acento(g));
                }
                None => l.texto(crate::i18n::tr("No se pudo leer el uso de la tarjeta gráfica."), M, y, ancho, 40.0, 12.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING),
            }
            l.resumen_grafico(y + 130.0, &sd.hist_gpu);
            let fab = [sd.gpu_fabricante.clone(), if sd.gpu_driver.is_empty() { String::new() } else { crate::i18n::fmt("driver {}", &[&sd.gpu_driver]) }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
            l.grupo(M - 10.0, y + 148.0, ancho + 20.0, 102.0);
            l.dato(y + 156.0, crate::i18n::tr("Fabricante"), if fab.is_empty() { "--" } else { &fab });
            let barra = |yy: f32, usado: f32, total: f32| {
                if total > 0.0 {
                    let p = (usado / total * 100.0).clamp(0.0, 100.0);
                    l.progreso(M, yy, ancho, 6.0, p, acento(p));
                }
            };
            l.dato(y + 182.0, crate::i18n::tr("Memoria dedicada"), &crate::i18n::fmt("{} de {} GB", &[&num(sd.vram_usada_gb, 1), &num(sd.vram_gb, 1)]));
            barra(y + 206.0, sd.vram_usada_gb, sd.vram_gb);
            l.dato(y + 216.0, crate::i18n::tr("Memoria compartida"), &crate::i18n::fmt("{} de {} GB", &[&num(sd.vram_compartida_usada_gb, 1), &num(sd.vram_compartida_gb, 1)]));
            barra(y + 240.0, sd.vram_compartida_usada_gb, sd.vram_compartida_gb);
            l.seccion(crate::i18n::tr("MOTORES"), y + 256.0);
            for (k, (n, v)) in [("3D", sd.gpu.unwrap_or(0.0)), (crate::i18n::tr("Decodificar video"), sd.gpu_decodif), (crate::i18n::tr("Codificar video"), sd.gpu_codif), (crate::i18n::tr("Copia"), sd.gpu_copia)].iter().enumerate() {
                let yy = y + 278.0 + k as f32 * 24.0;
                l.texto(n, M, yy, 140.0, 20.0, 11.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.progreso(M + 140.0, yy + 7.0, ancho - 190.0, 6.0, *v, acento(*v));
                l.texto(&format!("{} %", v.round()), M, yy, ancho, 20.0, 11.5, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        "ram" => {
            let y = l.encabezado("ram", crate::i18n::tr("Memoria"), &crate::i18n::fmt("{} GB instalados", &[&num(sd.ram_total_gb, 1)]));
            cifra(&l, y, &num(sd.ram_usada_gb, 1), "GB", &crate::i18n::fmt("en uso de {}", &[&num(sd.ram_total_gb, 0)]));
            l.ficha("ram", &format!("{} %", sd.ram_pct.round()), M + ancho, y + 6.0, acento(sd.ram_pct));
            l.grafico(y + 48.0, &sd.hist_ram, acento(sd.ram_pct));
            l.resumen_grafico(y + 130.0, &sd.hist_ram);
            let fin_ram = if !sd.ram_modulos.is_empty() {
                350.0 + 24.0 * sd.ram_modulos.len() as f32 - 2.0
            } else if sd.ram_ranuras > 0 {
                346.0
            } else {
                322.0
            };
            l.grupo(M - 10.0, y + 148.0, ancho + 20.0, fin_ram - 148.0 + 8.0);
            l.dato(y + 156.0, crate::i18n::tr("Disponible"), &format!("{} GB", num((sd.ram_total_gb - sd.ram_usada_gb).max(0.0), 1)));
            l.dato(y + 180.0, crate::i18n::tr("En caché"), &format!("{} GB", num(sd.ram_cache_gb, 1)));
            l.dato(y + 204.0, crate::i18n::tr("Comprometida"), &crate::i18n::fmt("{} de {} GB", &[&num(sd.comprometida_gb, 1), &num(sd.comprometida_max_gb, 1)]));
            l.dato(y + 228.0, crate::i18n::tr("Archivo de paginación"), &format!("{} GB", num((sd.comprometida_max_gb - sd.ram_total_gb).max(0.0), 1)));
            l.dato(y + 252.0, crate::i18n::tr("Procesos abiertos"), &sd.procesos.to_string());
            let tipo = if sd.ram_tipo.is_empty() { "--".to_string() } else { sd.ram_tipo.clone() };
            let vel = match (sd.ram_mts_config, sd.ram_mts) {
                (0, 0) => "--".to_string(),
                (c, m) if c > 0 && c != m && m > 0 => crate::i18n::fmt("{} MT/s (máx. {})", &[&c, &m]),
                (c, m) => format!("{} MT/s", c.max(m)),
            };
            l.dato(y + 276.0, "Tipo", &tipo);
            l.dato(y + 300.0, crate::i18n::tr("Velocidad"), &vel);
            if sd.ram_ranuras > 0 {
                l.dato(y + 324.0, crate::i18n::tr("Ranuras"), &crate::i18n::fmt("{} de {} en uso", &[&sd.ram_modulos.len(), &sd.ram_ranuras]));
            }
            for (k, m) in sd.ram_modulos.iter().enumerate() {
                l.texto(&crate::i18n::fmt("Módulo {} · {}", &[&(k + 1), m]), M, y + 350.0 + k as f32 * 24.0, ancho, 20.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        }
        "discos" => {
            let mut y = l.encabezado("disco", crate::i18n::tr("Discos"), "");
            for dk in &sd.discos {
                let id = format!("disco:{}", dk.letra);
                {
                    let hv = l.hv(&id, hover);
                    if hv > 0.01 {
                        l.caja(M - 8.0, y - 6.0, ancho + 16.0, 56.0, 10.0, blanco(0.06 * hv));
                    }
                }
                let usado = 100.0 * (1.0 - dk.libre_gb / dk.total_gb.max(0.01));
                let nombre = if dk.nombre.is_empty() { crate::i18n::fmt("Disco ({})", &[&dk.letra]) } else { format!("{} ({})", dk.nombre, dk.letra) };
                let clave = if dk.tipo == 2 { "usb" } else if dk.tipo == 4 { "nube" } else { "disco" };
                if crate::medida::moderna() {
                    // La letra es lo que se busca: grande y liviana. La barra muestra lo ocupado y se pone
                    // roja solo cuando de verdad queda poco.
                    let lleno = usado > 90.0;
                    let col = if lleno { crate::tema::estado(crate::tema::Estado::Peligro) } else { crate::medida::relleno() };
                    let letra = dk.letra.trim_end_matches(['\\', ':']).to_string();
                    l.fina(&letra, M, y - 4.0, 34.0, blanco(1.0));
                    let solo = if dk.nombre.is_empty() { crate::i18n::tr("Disco").to_string() } else { dk.nombre.clone() };
                    l.texto(&solo, M + 38.0, y - 4.0, ancho - 38.0 - 92.0, 20.0, 13.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&crate::i18n::fmt("{} libres", &[&format!("{} GB", num(dk.libre_gb, 0))]), M, y - 4.0, ancho, 20.0, 12.0, false, if lleno { col } else { blanco(0.6) }, DWRITE_TEXT_ALIGNMENT_TRAILING);
                    crate::medida::barra(dc, rect((M + 38.0) * d, (y + 21.0) * d, (M + ancho) * d, (y + 30.0) * d), usado / 100.0, blanco(0.13), col);
                    l.anotar(M, y + 40.0);
                } else {
                    l.icono(clave, M, y, 18.0, blanco(0.85));
                    l.texto(&nombre, M + 30.0, y - 2.0, ancho - 30.0, 22.0, 13.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&format!("{} %", usado.round()), M + 30.0, y - 2.0, ancho - 30.0, 22.0, 12.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    l.caja(M + 30.0, y + 24.0, ancho - 30.0, 6.0, 3.0, blanco(0.1));
                    l.caja(M + 30.0, y + 24.0, (ancho - 30.0) * usado / 100.0, 6.0, 3.0, if consumo { por_consumo(usado) } else { verde() });
                    l.texto(&crate::i18n::fmt("{} GB libres de {} GB", &[&num(dk.libre_gb, 0), &num(dk.total_gb, 0)]), M + 30.0, y + 32.0, ancho - 30.0, 18.0, 11.0, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                zonas.push((id, l.zona(M - 8.0, y - 6.0, ancho + 16.0, 56.0)));
                y += 62.0;
            }
            // Papelera de reciclaje al final: cuanto ocupa, abrirla o vaciarla (con confirmacion).
            l.caja(M, y - 4.0, ancho, 1.0, 0.0, blanco(0.08));
            y += 6.0;
            let (n, bytes) = papelera_info();
            l.icono("basura", M, y, 18.0, blanco(0.85));
            l.texto(crate::i18n::tr("Papelera de reciclaje"), M + 30.0, y - 2.0, ancho - 30.0, 22.0, 13.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            let detalle = if n == 0 { crate::i18n::tr("Vacía").to_string() } else { format!("{} · {}", if n == 1 { crate::i18n::tr("1 elemento").to_string() } else { crate::i18n::fmt("{} elementos", &[&n]) }, tamano_legible(bytes)) };
            l.texto(&detalle, M + 30.0, y - 2.0, ancho - 30.0, 22.0, 12.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_TRAILING);
            y += 30.0;
            let bw = (ancho - 10.0) / 2.0;
            let confirmar = app.inicio_confirmar.as_deref() == Some("papelera:vaciar");
            l.boton("papelera:abrir", crate::i18n::tr("Abrir"), M, y, bw, false, hover, &mut zonas);
            if n > 0 || confirmar {
                if confirmar {
                    l.caja(M + bw + 10.0, y, bw, 32.0, 8.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.35));
                }
                l.boton("papelera:vaciar", if confirmar { crate::i18n::tr("¿Seguro? Clic para vaciar") } else { crate::i18n::tr("Vaciar") }, M + bw + 10.0, y, bw, false, hover, &mut zonas);
            }
        }
        "energia" => {
            let mut y = l.encabezado("velocimetro", crate::i18n::tr("Plan de energía"), "");
            for (i, p) in planes_visibles(app) {
                let activo = Some(p.guid) == sd.plan_activo;
                let id = format!("plan:{i}");
                if activo {
                    l.seleccion(M - 8.0, y - 4.0, ancho + 16.0, 38.0, 10.0);
                } else {
                    let hv = l.hv(&id, hover);
                    if hv > 0.01 {
                        l.caja(M - 8.0, y - 4.0, ancho + 16.0, 38.0, 10.0, blanco(0.06 * hv));
                    }
                }
                l.circulo(M + 6.0, y + 15.0, 5.0, color_plan(sistema::tipo_plan(&p.nombre)));
                l.texto(&p.nombre, M + 22.0, y + 3.0, ancho - 22.0, 24.0, 13.0, activo, blanco(if activo { 1.0 } else { 0.8 }), DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((id, l.zona(M - 8.0, y - 4.0, ancho + 16.0, 38.0)));
                y += 44.0;
            }
        }
        "bateria" => {
            let y = l.encabezado("bateria", crate::i18n::tr("Batería"), "");
            match sd.bateria {
                Some((p, cargando)) => {
                    l.texto(&format!("{p} %"), M, y, ancho, 40.0, 28.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.caja(M, y + 46.0, ancho, 8.0, 4.0, blanco(0.1));
                    l.caja(M, y + 46.0, ancho * p as f32 / 100.0, 8.0, 4.0, if consumo { por_consumo(100.0 - p as f32) } else { verde() });
                    let estado = if cargando { crate::i18n::tr("Conectado y cargando").to_string() } else { crate::i18n::tr("Usando la batería").to_string() };
                    l.dato(y + 64.0, crate::i18n::tr("Estado"), &estado);
                    if let (Some(m), false) = (sd.bateria_min, cargando) {
                        l.dato(y + 88.0, crate::i18n::tr("Tiempo restante"), &crate::i18n::fmt("{} h {} min", &[&(m / 60), &(m % 60)]));
                    }
                }
                None => l.texto(crate::i18n::tr("Este equipo no tiene batería."), M, y, ancho, 30.0, 13.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING),
            }
        }
        "reloj" => calendario(&l, app, hover, &mut zonas),
        "sonido" | "microfono" => {
            let mic = id == "microfono";
            let estado = if mic { app.sis.mic } else { app.sis.volumen };
            let (clave, titulo) = if mic { ("microfono", crate::i18n::tr("Micrófono")) } else { ("volumen", crate::i18n::tr("Volumen")) };
            let y = l.encabezado(clave, titulo, "");
            match estado {
                Some((v, mudo)) => {
                    let zb = format!("mudo:{id}");
                    let bx = M;
                    l.relleno_inactivo(bx, y, 40.0, 40.0, 12.0, if hover == Some(zb.as_str()) { 1.0 } else { 0.0 });
                    if mudo {
                        l.caja(bx + 3.0, y + 3.0, 34.0, 34.0, 10.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.25));
                    }
                    let ic = if mudo { if mic { "microfono_mute" } else { "volumen_mute" } } else { clave };
                    l.icono_centrado(ic, bx, y, 40.0, 40.0, 18.0, blanco(0.95));
                    zonas.push((zb, l.zona(bx, y, 40.0, 40.0)));
                    let (sx, sw) = (M + 56.0, ancho - 56.0 - 46.0);
                    l.deslizador(sx, y + 20.0, sw, v, if mudo { blanco(0.35) } else { verde() }, 6.0);
                    l.texto(&format!("{} %", v.round()), sx + sw + 6.0, y + 8.0, 46.0, 24.0, 13.0, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    zonas.push((format!("slider:{id}"), l.zona(sx - 6.0, y, sw + 12.0, 40.0)));
                    l.texto(crate::i18n::tr("Usa la rueda del mouse sobre el ícono para ajustarlo."), M, y + 52.0, ancho, 18.0, 11.0, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
                    let mut yy = y + 82.0;
                    l.texto(if mic { crate::i18n::tr("MICRÓFONO A USAR") } else { crate::i18n::tr("SALIDA DE SONIDO") }, M, yy, ancho, 18.0, 10.5, true, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
                    yy += 24.0;
                    for (i, dv) in crate::audio::dispositivos(mic).iter().enumerate() {
                        let k = format!("dev:{id}:{i}");
                        if dv.predeterminado {
                            l.seleccion(M - 8.0, yy - 4.0, ancho + 16.0, 34.0, 9.0);
                        } else {
                            let hv = l.hv(&k, hover);
                            if hv > 0.01 {
                                l.caja(M - 8.0, yy - 4.0, ancho + 16.0, 34.0, 9.0, blanco(0.06 * hv));
                            }
                        }
                        l.texto(&dv.nombre, M, yy + 1.0, ancho, 24.0, 12.5, dv.predeterminado, blanco(if dv.predeterminado { 1.0 } else { 0.8 }), DWRITE_TEXT_ALIGNMENT_LEADING);
                        zonas.push((k, l.zona(M - 8.0, yy - 4.0, ancho + 16.0, 34.0)));
                        yy += 40.0;
                    }
                    if !mic {
                        yy += 6.0;
                        l.seccion(crate::i18n::tr("VOLUMEN POR APLICACIÓN"), yy);
                        yy += 24.0;
                        let ses = crate::audio::sesiones();
                        if ses.is_empty() {
                            l.texto(crate::i18n::tr("Ninguna app está usando el sonido."), M, yy, ancho, 22.0, 12.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                        for se in ses {
                            let km = format!("mudoapp:{}", se.nombre);
                            l.relleno_inactivo(M, yy, 28.0, 28.0, 8.0, if hover == Some(km.as_str()) { 1.0 } else { 0.0 });
                            if se.mudo {
                                l.caja(M + 3.0, yy + 3.0, 22.0, 22.0, 6.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.25));
                            }
                            l.icono_centrado(if se.mudo { "volumen_mute" } else { "volumen" }, M, yy, 28.0, 28.0, 14.0, blanco(0.85));
                            zonas.push((km, l.zona(M, yy, 28.0, 28.0)));
                            l.texto(&nombre_app(&se.nombre), M + 38.0, yy - 4.0, ancho - 90.0, 18.0, 11.5, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_LEADING);
                            let (sx, sw) = (M + 38.0, ancho - 38.0 - 46.0);
                            l.deslizador(sx, yy + 21.0, sw, se.volumen, if se.mudo { blanco(0.35) } else { verde() }, 4.0);
                            l.texto(&format!("{} %", se.volumen.round()), sx + sw, yy + 9.0, 46.0, 22.0, 11.5, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_TRAILING);
                            zonas.push((format!("slider:app:{}", se.nombre), l.zona(sx - 6.0, yy + 6.0, sw + 12.0, 28.0)));
                            yy += 46.0;
                        }
                    }
                }
                None => l.texto(crate::i18n::tr("No hay un dispositivo conectado."), M, y, ancho, 24.0, 13.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING),
            }
        }
        "red" | "wifi" => {
            let r = &app.sis.red;
            let ra = app.radios.leer();
            let (clave, sub) = match (&r.wifi, r.tipo) {
                (Some(w), _) => ("wifi", crate::i18n::fmt("Conectado por Wi-Fi a {} ({} %)", &[&w.ssid, &w.senal])),
                (None, "cable") => ("ethernet", crate::i18n::fmt("Conectado por cable · {}", &[&r.adaptador])),
                _ => ("wifi_off", crate::i18n::tr("Sin conexión").to_string()),
            };
            let y = l.encabezado(clave, "Internet", &sub);
            let mitad = ancho / 2.0;
            for (i, (cl, nombre, v)) in [("bajada", crate::i18n::tr("Bajada"), r.bajada), ("subida", crate::i18n::tr("Subida"), r.subida)].iter().enumerate() {
                let x = M + i as f32 * mitad;
                let color = if i == 0 { verde() } else { crate::tema::contraste() };
                l.icono(cl, x, y + 4.0, 14.0, color);
                l.texto(nombre, x + 22.0, y + 1.0, 80.0, 22.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&red::velocidad(*v), x, y + 22.0, mitad - 10.0, 30.0, 18.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            l.grafico_red(y + 60.0, &r.hist_bajada, &r.hist_subida);
            let mut y = y + 142.0;
            if r.hay_wifi || ra.hay_wifi {
                let bw = (ancho - 8.0) / 2.0;
                let wifi_on = ra.wifi || r.wifi.is_some();
                l.boton("radio:wifi", if wifi_on { crate::i18n::tr("Wi-Fi: encendido") } else { crate::i18n::tr("Wi-Fi: apagado") }, M, y, bw, wifi_on, hover, &mut zonas);
                l.boton("radio:avion", if ra.modo_avion() { crate::i18n::tr("Modo avión: activado") } else { crate::i18n::tr("Modo avión") }, M + bw + 8.0, y, bw, ra.modo_avion(), hover, &mut zonas);
                y += 44.0;
                if wifi_on {
                    l.seccion(crate::i18n::tr("REDES DISPONIBLES"), y);
                    y += 24.0;
                    for (i, w) in r.redes.iter().enumerate() {
                        let zid = format!("red:{i}");
                        if w.conectada {
                            l.seleccion(M - 8.0, y - 4.0, ancho + 16.0, 38.0, 10.0);
                        } else {
                            let hv = l.hv(&zid, hover);
                            if hv > 0.01 {
                                l.caja(M - 8.0, y - 4.0, ancho + 16.0, 38.0, 10.0, blanco(0.06 * hv));
                            }
                        }
                        l.icono("wifi", M, y + 4.0, 16.0, blanco(0.35 + 0.65 * w.senal as f32 / 100.0));
                        l.texto(&w.ssid, M + 28.0, y + 3.0, ancho - 110.0, 24.0, 13.0, w.conectada, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                        let estado = if w.conectada { crate::i18n::tr("Conectado") } else if w.segura { crate::i18n::tr("Segura") } else { crate::i18n::tr("Abierta") };
                        l.texto(estado, M, y + 3.0, ancho, 24.0, 11.5, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_TRAILING);
                        zonas.push((zid, l.zona(M - 8.0, y - 4.0, ancho + 16.0, 38.0)));
                        y += 44.0;
                    }
                    if r.redes.is_empty() {
                        l.texto(crate::i18n::tr("Buscando redes…"), M, y, ancho, 24.0, 12.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                        y += 44.0;
                    }
                }
            }
            let bw = (ancho - 8.0) / 2.0;
            l.boton("wifi:ajustes", crate::i18n::tr("Configuración de red"), M, y + 4.0, if r.wifi.is_some() { bw } else { ancho }, false, hover, &mut zonas);
            if r.wifi.is_some() {
                l.boton("wifi:desconectar", crate::i18n::tr("Desconectar"), M + bw + 8.0, y + 4.0, bw, false, hover, &mut zonas);
            }
        }
        "usb" => {
            let mut y = l.encabezado("usb", crate::i18n::tr("Dispositivos USB"), "");
            let usb: Vec<_> = sd.discos.iter().filter(|k| k.tipo == 2).collect();
            if usb.is_empty() {
                l.texto(crate::i18n::tr("No hay dispositivos extraíbles conectados."), M, y, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            for dk in usb {
                let nombre = if dk.nombre.is_empty() { crate::i18n::fmt("Unidad ({})", &[&dk.letra]) } else { format!("{} ({})", dk.nombre, dk.letra) };
                l.icono("usb", M, y + 2.0, 18.0, blanco(0.85));
                l.texto(&nombre, M + 30.0, y, ancho - 140.0, 22.0, 13.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&crate::i18n::fmt("{} GB libres", &[&num(dk.libre_gb, 1)]), M + 30.0, y + 20.0, ancho - 140.0, 18.0, 11.0, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                let k = format!("expulsar:{}", dk.letra);
                let bx = M + ancho - 96.0;
                l.boton(&k, crate::i18n::tr("Expulsar"), bx, y + 2.0, 96.0, true, hover, &mut zonas);
                y += 56.0;
            }
        }
        "clima" => match app.clima.leer() {
            Some(c) => {
                let (desc, clave) = clima::estado(c.codigo, c.es_dia);
                let y = l.encabezado("nube", crate::i18n::tr("Clima"), &c.ciudad);
                l.icono_centrado(clave, M, y - 4.0, 56.0, 56.0, 36.0, blanco(1.0));
                l.texto(&format!("{}°", c.temp.round()), M + 64.0, y - 4.0, 110.0, 54.0, 36.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(desc, M + 170.0, y + 2.0, ancho - 170.0, 22.0, 13.5, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&crate::i18n::fmt("Sensación térmica {}°", &[&c.sensacion.round()]), M + 170.0, y + 24.0, ancho - 170.0, 20.0, 11.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                let hoy = c.dias.first().cloned().unwrap_or_default();
                let fichas = [
                    (crate::i18n::tr("Humedad"), format!("{} %", c.humedad)),
                    (crate::i18n::tr("Viento"), format!("{} km/h", c.viento.round())),
                    (crate::i18n::tr("Índice UV"), format!("{}", hoy.uv.round())),
                    (crate::i18n::tr("Lluvia hoy"), format!("{} mm", num(hoy.mm as f32, 1))),
                    (crate::i18n::tr("Amanecer"), hoy.amanecer.clone()),
                    (crate::i18n::tr("Atardecer"), hoy.atardecer.clone()),
                ];
                let fw = (ancho - 12.0) / 3.0;
                for (i, (n, v)) in fichas.iter().enumerate() {
                    let (cx, cy) = (M + (i % 3) as f32 * (fw + 6.0), y + 64.0 + (i / 3) as f32 * 52.0);
                    l.tarjeta(cx, cy, fw, 46.0);
                    l.texto(n, cx + 10.0, cy + 4.0, fw - 14.0, 18.0, 10.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(v, cx + 10.0, cy + 20.0, fw - 14.0, 22.0, 13.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let mut yy = y + 178.0;
                l.texto(crate::i18n::tr("PRÓXIMOS DÍAS"), M, yy, 140.0, 18.0, 10.5, true, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(crate::i18n::tr("Prob. de lluvia"), M + 160.0, yy, 120.0, 18.0, 10.5, true, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(crate::i18n::tr("Máx / mín"), M, yy, ancho, 18.0, 10.5, true, blanco(0.4), DWRITE_TEXT_ALIGNMENT_TRAILING);
                yy += 22.0;
                for (i, dia) in c.dias.iter().enumerate() {
                    let nombre = if i == 0 { crate::i18n::tr("Hoy").to_string() } else { nombre_dia(&dia.fecha) };
                    let (_, ic) = clima::estado(dia.codigo, true);
                    l.texto(&nombre, M, yy, 100.0, 22.0, 12.5, i == 0, blanco(0.88), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.icono_centrado(ic, M + 100.0, yy, 30.0, 22.0, 15.0, blanco(0.88));
                    l.texto(&format!("{} %", dia.lluvia), M + 160.0, yy, 120.0, 22.0, 12.0, false, if dia.lluvia >= 40 { crate::tema::estado(crate::tema::Estado::Info) } else { blanco(0.5) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&format!("{}°  /  {}°", dia.max.round(), dia.min.round()), M, yy, ancho, 22.0, 12.5, false, blanco(0.88), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    yy += 26.0;
                }
            }
            None => {
                let y = l.encabezado("nube", crate::i18n::tr("Clima"), "");
                l.texto(crate::i18n::tr(if crate::lugar(&app.cfg).consulta() { "Obteniendo el clima…" } else { "Elige una ciudad en Ajustes para ver el clima." }), M, y, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        },
        "media" => match app.media.leer() {
            Some(m) => {
                let y = M;
                let tam = 120.0;
                l.caja(M, y, tam, tam, 12.0, blanco(0.06));
                match m.portada.as_ref().and_then(|(_, b)| crate::render::bitmap_bytes(dc, b)) {
                    Some(bm) => crate::render::dibujar_imagen(dc, &bm, l.zona(M, y, tam, tam), 12.0 * d),
                    None => l.icono_centrado("musica", M, y, tam, tam, 42.0, blanco(0.5)),
                }
                let tx = M + tam + 16.0;
                let tw = ancho - tam - 16.0;
                l.texto(&m.titulo, tx, y + 6.0, tw, 44.0, 15.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&m.artista, tx, y + 52.0, tw, 22.0, 12.5, false, blanco(0.65), DWRITE_TEXT_ALIGNMENT_LEADING);
                if !m.app.is_empty() {
                    let ew = (l.medir(&m.app, 11.0, true) + 20.0).min(tw);
                    l.relleno_inactivo(tx, y + 86.0, ew, 24.0, 8.0, 0.0);
                    l.texto(&m.app, tx + 10.0, y + 87.0, tw - 10.0, 22.0, 11.0, true, blanco(0.75), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                let py = y + tam + 22.0;
                let frac = if m.duracion > 0.0 { (m.posicion_ahora() / m.duracion).clamp(0.0, 1.0) as f32 } else { 0.0 };
                if m.duracion > 0.0 {
                    l.deslizador(M, py + 2.5, ancho, frac * 100.0, verde(), 4.0);
                } else {
                    l.progreso(M, py, ancho, 4.0, 0.0, verde());
                }
                if m.duracion > 0.0 {
                    zonas.push(("slider:seek".into(), l.zona(M - 4.0, py - 8.0, ancho + 8.0, 20.0)));
                    l.texto(&crate::media::tiempo(m.posicion_ahora()), M, py + 10.0, 80.0, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&crate::media::tiempo(m.duracion), M, py + 10.0, ancho, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
                let by = py + 36.0;
                let cx = M + ancho / 2.0;
                for (k, ic, x, t) in [("media:prev", "anterior", cx - 80.0, 44.0), ("media:play", if m.reproduciendo { "pausa" } else { "play" }, cx - 28.0, 56.0), ("media:next", "siguiente", cx + 36.0, 44.0)] {
                    let yy = by + (56.0 - t) / 2.0;
                    let principal = k == "media:play";
                    let hv = l.hv(k, hover);
                    if principal {
                        if crate::tema::t().resplandor {
                            l.circulo(x + t / 2.0, yy + t / 2.0, t / 2.0 + 4.0, crate::tema::acento_a(0.12 + 0.08 * hv));
                        }
                        l.circulo(x + t / 2.0, yy + t / 2.0, t / 2.0, verde());
                        if hv > 0.01 {
                            l.circulo(x + t / 2.0, yy + t / 2.0, t / 2.0, D2D1_COLOR_F { a: 0.14 * hv, ..crate::tema::sobre_acento() });
                        }
                    } else if hv > 0.01 {
                        l.circulo(x + t / 2.0, yy + t / 2.0, t / 2.0, blanco(0.12 * hv));
                    }
                    l.icono_centrado(ic, x, yy, t, t, if principal { 22.0 } else { 18.0 }, if principal { crate::tema::sobre_acento() } else { blanco(0.9) });
                    zonas.push((k.to_string(), l.zona(x, yy, t, t)));
                }
                let vy = by + 72.0;
                if let Some((v, mudo)) = app.sis.volumen {
                    l.icono_centrado(if mudo { "volumen_mute" } else { "volumen" }, M, vy - 10.0, 24.0, 24.0, 16.0, blanco(0.75));
                    let (sx, sw) = (M + 34.0, ancho - 34.0 - 46.0);
                    l.deslizador(sx, vy + 2.5, sw, v, if mudo { blanco(0.35) } else { blanco(0.85) }, 4.0);
                    l.texto(&format!("{} %", v.round()), sx + sw, vy - 10.0, 46.0, 24.0, 12.0, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    zonas.push(("slider:sonido".into(), l.zona(sx - 6.0, vy - 12.0, sw + 12.0, 28.0)));
                }
            }
            None => {
                let y = l.encabezado("musica", crate::i18n::tr("Multimedia"), "");
                l.texto(crate::i18n::tr("No se está reproduciendo nada."), M, y, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
        },
        "bluetooth" => {
            let ra = app.radios.leer();
            let lista = app.bt.leer();
            let con = lista.iter().filter(|d| d.conectado).count();
            let y = l.encabezado("bluetooth", "Bluetooth", &if ra.bt { crate::i18n::fmt("{} conectado(s)", &[&con]) } else { crate::i18n::tr("Apagado").into() });
            let bw = (ancho - 8.0) / 2.0;
            l.boton("bt:radio", if ra.bt { crate::i18n::tr("Bluetooth: encendido") } else { crate::i18n::tr("Bluetooth: apagado") }, M, y, bw, ra.bt, hover, &mut zonas);
            l.boton("bt:agregar", crate::i18n::tr("Agregar dispositivo"), M + bw + 8.0, y, bw, false, hover, &mut zonas);
            let mut yy = y + 46.0;
            l.seccion(crate::i18n::tr("DISPOSITIVOS VINCULADOS"), yy);
            yy += 24.0;
            if lista.is_empty() {
                l.texto(crate::i18n::tr("No hay dispositivos vinculados."), M, yy, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            for (i, dv) in lista.iter().enumerate() {
                let k = format!("btdev:{i}");
                if dv.conectado {
                    l.seleccion(M - 8.0, yy - 4.0, ancho + 16.0, 38.0, 9.0);
                } else {
                    let hv = l.hv(&k, hover);
                    if hv > 0.01 {
                        l.caja(M - 8.0, yy - 4.0, ancho + 16.0, 38.0, 9.0, blanco(0.06 * hv));
                    }
                }
                l.icono("bluetooth", M, yy + 5.0, 14.0, blanco(if dv.conectado { 0.95 } else { 0.45 }));
                l.texto(&dv.nombre, M + 24.0, yy + 3.0, ancho - 146.0, 24.0, 12.5, dv.conectado, blanco(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                let puntos = ".".repeat((unsafe { GetLocalTime() }.wSecond % 3 + 1) as usize);
                let accion = match dv.pendiente {
                    Some(true) => format!("{}{puntos}", crate::i18n::tr("Conectando")),
                    Some(false) => format!("{}{puntos}", crate::i18n::tr("Desconectando")),
                    None if dv.conectado => crate::i18n::tr("Desconectar").into(),
                    None => crate::i18n::tr("Conectar").into(),
                };
                let bw = 112.0;
                let principal = dv.pendiente == Some(true);
                let hv = if hover == Some(k.as_str()) { 1.0 } else { 0.0 };
                let col_txt = if principal { l.relleno_activo(M + ancho - bw, yy + 1.0, bw, 28.0, 8.0, hv) } else {
                    l.relleno_inactivo(M + ancho - bw, yy + 1.0, bw, 28.0, 8.0, hv);
                    blanco(0.92)
                };
                l.texto(&accion, M + ancho - bw, yy + 3.0, bw, 24.0, 11.5, true, col_txt, DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((k, l.zona(M - 8.0, yy - 4.0, ancho + 16.0, 38.0)));
                yy += 44.0;
            }
            l.texto(crate::i18n::tr("Conectar funciona con parlantes, barras de sonido y audífonos. Tarda unos segundos."), M, yy + 2.0, ancho, 18.0, 10.5, false, blanco(0.35), DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        "brillo" => {
            let mons = app.brillo.leer();
            let mut y = l.encabezado("brillo", crate::i18n::tr("Brillo"), "");
            if mons.is_empty() {
                l.texto(crate::i18n::tr("Tu pantalla no permite cambiar el brillo desde Windows (DDC/CI desactivado en el menú del monitor, o pantalla de notebook)."), M, y, ancho, 60.0, 12.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            for (i, mo) in mons.iter().enumerate() {
                l.texto(&mo.nombre, M, y, ancho, 20.0, 12.0, true, blanco(0.8), DWRITE_TEXT_ALIGNMENT_LEADING);
                let v = mo.porcentaje();
                let (sx, sw) = (M, ancho - 50.0);
                l.deslizador(sx, y + 33.0, sw, v, crate::tema::estado(crate::tema::Estado::Aviso), 6.0);
                l.texto(&format!("{} %", v.round()), sx + sw, y + 21.0, 50.0, 24.0, 12.5, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_TRAILING);
                zonas.push((format!("slider:brillo:{i}"), l.zona(sx - 6.0, y + 18.0, sw + 12.0, 30.0)));
                y += 64.0;
            }
        }
        "toast" => {
            // Aviso de notificacion: app, titulo, texto y una linea que marca el tiempo que le queda.
            let c = &app.cfg.notificaciones;
            // Mientras se recoge sigue mostrando la ultima (no queda un recuadro vacio).
            if let Some((n, avance)) = crate::notificaciones::capsula(c.segundos).or_else(|| crate::notificaciones::ultima_capsula().map(|n| (n, 1.0))) {
                let sobre = hover == Some("toast:abrir") || hover == Some("toast:cerrar");
                l.icono_centrado("campana", M - 4.0, 14.0, 26.0, 26.0, 15.0, verde());
                l.texto(&n.app, M + 28.0, 16.0, ancho - 60.0, 20.0, 11.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                let titulo = if n.titulo.is_empty() { n.app.clone() } else { n.titulo.clone() };
                l.texto(&recorte(&titulo, 44), M, 40.0, ancho, 22.0, 13.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                if !n.cuerpo.is_empty() {
                    l.texto(&recorte(&n.cuerpo.replace('\n', " "), 60), M, 62.0, ancho, 20.0, 12.0, false, blanco(0.7), DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                // Linea de tiempo: se va acortando hasta que el aviso se recoge.
                let largo = (ancho + 2.0 * M - 32.0) * (1.0 - avance).clamp(0.0, 1.0);
                l.caja(16.0, 112.0 - 10.0, largo, 3.0, 1.5, if sobre { verde() } else { blanco(0.25) });
                let bx = M + ancho - 26.0;
                if hover == Some("toast:cerrar") {
                    l.caja(bx, 12.0, 28.0, 26.0, 8.0, blanco(0.12));
                }
                l.texto("✕", bx, 14.0, 28.0, 22.0, 11.0, true, blanco(if sobre { 0.9 } else { 0.45 }), DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push(("toast:cerrar".to_string(), l.zona(bx, 12.0, 28.0, 26.0)));
                zonas.push(("toast:abrir".to_string(), l.zona(0.0, 0.0, ancho + 2.0 * M, 112.0)));
            }
        }
        "vantel_update" => {
            // Aviso de actualizacion de Vantel: version nueva, notas y boton para instalar.
            let est = crate::actualizacion::estado();
            let mut y = l.encabezado("campana", crate::i18n::tr("Actualización de Vantel"), "");
            if let Some(falta) = crate::actualizacion::cuenta_regresiva() {
                // Instalacion automatica lista: aviso con cuenta regresiva y opcion de posponer.
                l.texto(&crate::i18n::fmt("Lista. Vantel se reinicia en {} s para aplicarla.", &[&falta.max(1)]), M, y, ancho, 40.0, 12.0, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += 44.0;
                l.boton("upd:ahora", crate::i18n::tr("Reiniciar ahora"), M, y, ancho, true, hover, &mut zonas);
                y += 34.0;
                l.boton("upd:posponer", crate::i18n::tr("Posponer"), M, y, ancho, false, hover, &mut zonas);
            } else if est.descargando {
                l.texto(crate::i18n::tr("Descargando e instalando. Vantel se reinicia solo…"), M, y, ancho, 40.0, 12.0, false, blanco(0.7), DWRITE_TEXT_ALIGNMENT_LEADING);
            } else {
                l.texto(&crate::i18n::fmt("Hay una nueva versión: v{} (la tuya es v{}).", &[&est.version, &env!("CARGO_PKG_VERSION")]), M, y, ancho, 20.0, 12.5, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += 24.0;
                if !est.notas.is_empty() {
                    l.texto(&recorte(&est.notas, 90), M, y, ancho, 20.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                    y += 24.0;
                }
                if !est.error.is_empty() {
                    l.texto(&recorte(&est.error, 80), M, y, ancho, 20.0, 11.5, false, crate::tema::estado(crate::tema::Estado::Peligro), DWRITE_TEXT_ALIGNMENT_LEADING);
                    y += 24.0;
                }
                l.boton("upd:instalar", crate::i18n::tr("Descargar e instalar"), M, y, ancho, true, hover, &mut zonas);
                y += 34.0;
                l.boton("upd:despues", crate::i18n::tr("Después"), M, y, ancho, false, hover, &mut zonas);
            }
        }
        "selector" => {
            let v = ventanas_selector(app);
            let sub = match v.len() {
                0 => crate::i18n::tr("Ninguna").to_string(),
                1 => crate::i18n::tr("1 ventana").to_string(),
                n => crate::i18n::fmt("{} ventanas", &[&n]),
            };
            let mut y = l.encabezado("ventana", crate::i18n::tr("Ventanas abiertas"), &sub);
            if v.is_empty() {
                l.texto(crate::i18n::tr("No hay ventanas abiertas."), M, y + 8.0, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize;
            for (app_nombre, h) in v.iter().take(SEL_MAX) {
                let (ki, kc) = (format!("ven:ir:{h}"), format!("ven:cerrar:{h}"));
                let sobre = hover == Some(ki.as_str()) || hover == Some(kc.as_str());
                let fh = SEL_FILA - 4.0;
                l.caja(M - 6.0, y, ancho + 12.0, fh, 10.0, if sobre { blanco(0.10) } else if *h == fg { blanco(0.06) } else { rgba(0.0, 0.0, 0.0, 0.0) });
                // La ventana activa lleva una marca de acento a la izquierda.
                if *h == fg {
                    l.caja(M - 2.0, y + 12.0, 3.0, fh - 24.0, 1.5, verde());
                }
                l.texto(&crate::apps::titulo(*h), M + 10.0, y + 4.0, ancho - 56.0, 20.0, 12.5, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(app_nombre, M + 10.0, y + 22.0, ancho - 56.0, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                let bx = M + ancho - 34.0;
                if hover == Some(kc.as_str()) {
                    l.caja(bx, y + 9.0, 28.0, 26.0, 8.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.55));
                }
                if sobre {
                    l.texto("✕", bx, y + 11.0, 28.0, 22.0, 11.0, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
                    zonas.push((kc, l.zona(bx, y + 9.0, 28.0, 26.0)));
                }
                zonas.push((ki, l.zona(M - 6.0, y, ancho + 12.0, fh)));
                y += SEL_FILA;
            }
        }
        "menu" => {
            let mut y = MENU_BORDE;
            let ancho_fila = ANCHO_MENU - 2.0 * MENU_BORDE;
            for (k, ic, t, peligro) in filas_menu(app) {
                if k.is_empty() {
                    l.caja(MENU_BORDE + 8.0, y + 5.0, ancho_fila - 16.0, 1.0, 0.5, blanco(0.08));
                    y += MENU_SEP;
                    continue;
                }
                let sobre = hover == Some(k);
                if sobre {
                    let fondo = if peligro { crate::tema::estado_a(crate::tema::Estado::Peligro, 0.18) } else { blanco(0.08) };
                    l.caja(MENU_BORDE, y, ancho_fila, MENU_FILA, 7.0, fondo);
                }
                let tinta = if peligro && sobre { crate::tema::estado(crate::tema::Estado::Peligro) } else { blanco(0.9) };
                l.icono_centrado(ic, MENU_BORDE + 6.0, y, 22.0, MENU_FILA, 14.0, if peligro && sobre { tinta } else { blanco(0.7) });
                l.texto(&t, MENU_BORDE + 36.0, y + (MENU_FILA - 22.0) / 2.0, ancho_fila - 40.0, 22.0, 12.5, false, tinta, DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((k.to_string(), l.zona(MENU_BORDE, y, ancho_fila, MENU_FILA)));
                y += MENU_FILA;
            }
        }
        "inicio" => {
            let ini = &app.cfg.inicio;
            let mut y = M - 6.0;
            // Suite de Vantel: baldosas arriba, cada una con su «×» para desanclarla.
            let suite = crate::menu_inicio::suite_ancladas(ini);
            let titulo = |l: &Lienzo, y: f32, t: &str| l.texto(t, M, y, ancho, 18.0, 11.0, true, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
            if !suite.is_empty() {
                titulo(&l, y, "VANTEL");
                y += 22.0;
                let cols = 3usize;
                let (bw, bh) = ((ancho + 8.0 - 8.0 * (cols as f32 - 1.0)) / cols as f32, 78.0);
                for (n, (ruta, nombre, ic)) in suite.iter().enumerate() {
                    let (c, f) = (n % cols, n / cols);
                    let (x, yy) = (M - 4.0 + c as f32 * (bw + 8.0), y + f as f32 * (bh + 8.0));
                    let k = format!("vst:{ruta}");
                    let kx = format!("vsx:{ruta}");
                    let sobre = hover == Some(k.as_str()) || hover == Some(kx.as_str());
                    l.caja(x, yy, bw, bh, 12.0, if sobre { blanco(0.10) } else { blanco(0.04) });
                    let lado = 38.0;
                    let (ix, iy) = (x + (bw - lado) / 2.0, yy + 8.0);
                    let q = l.zona(ix, iy, lado, lado);
                    if !crate::menu_inicio::dibujar_icono_suite(l.dc, ruta, q) {
                        l.caja(ix, iy, lado, lado, 10.0, verde());
                        l.icono_centrado(ic, ix, iy, lado, lado, 16.0, crate::tema::sobre_acento());
                    }
                    l.texto(nombre, x + 4.0, iy + lado + 5.0, bw - 8.0, 20.0, 11.5, false, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
                    zonas.push((k, l.zona(x, yy, bw, bh)));
                    if sobre {
                        let (xx, xy) = (x + bw - 22.0, yy + 4.0);
                        l.caja(xx, xy, 18.0, 18.0, 9.0, if hover == Some(kx.as_str()) { blanco(0.25) } else { blanco(0.10) });
                        l.texto("×", xx, xy - 1.0, 18.0, 18.0, 12.0, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
                        // La «×» va antes que la baldosa para tener prioridad.
                        let z = l.zona(xx, xy, 18.0, 18.0);
                        let pos = zonas.len() - 1;
                        zonas.insert(pos, (kx, z));
                    }
                }
                y += suite.len().div_ceil(cols) as f32 * (bh + 8.0) + 6.0;
            }
            if !ini.entradas.is_empty() {
                titulo(&l, y, crate::i18n::tr("CARPETAS"));
                y += 22.0;
            }
            let fila = |l: &Lienzo, zonas: &mut Vec<(String, D2D_RECT_F)>, y: f32, k: String, icono: &str, texto: &str, peligro: bool| {
                let conf = app.inicio_confirmar.as_deref() == Some(k.as_str());
                if conf {
                    l.caja(M - 8.0, y, ancho + 16.0, FILA - 4.0, 9.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.25));
                } else if hover == Some(k.as_str()) {
                    l.caja(M - 8.0, y, ancho + 16.0, FILA - 4.0, 9.0, if peligro { crate::tema::estado_a(crate::tema::Estado::Peligro, 0.15) } else { blanco(0.07) });
                }
                l.icono_centrado(icono, M, y, 22.0, FILA - 4.0, 15.0, blanco(0.8));
                let t = if conf { crate::i18n::tr("Haz clic de nuevo para confirmar") } else { texto };
                l.texto(t, M + 32.0, y + 4.0, ancho - 32.0, 24.0, 13.0, conf, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                zonas.push((k, l.zona(M - 8.0, y, ancho + 16.0, FILA - 4.0)));
            };
            for (i, e) in ini.entradas.iter().enumerate() {
                fila(&l, &mut zonas, y, format!("ini:{i}"), &e.icono, &e.nombre, false);
                y += FILA;
            }
            if ini.mostrar_sistema {
                l.caja(M, y + 4.0, ancho, 1.0, 0.5, blanco(0.08));
                y += 12.0;
                titulo(&l, y, crate::i18n::tr("SISTEMA"));
                y += 22.0;
                let mut sis = vec![("sis:ajustes", "ajustes", crate::i18n::tr("Configuración de Windows"))];
                if suite.len() < 6 {
                    sis.push(("sis:restaurar_suite", "estrella", crate::i18n::tr("Volver a anclar las apps de Vantel")));
                }
                for (k, ic, t) in sis {
                    fila(&l, &mut zonas, y, k.into(), ic, t, false);
                    y += FILA;
                }
            }
            if ini.mostrar_energia {
                l.caja(M, y + 4.0, ancho, 1.0, 0.5, blanco(0.08));
                y += 12.0;
                titulo(&l, y, crate::i18n::tr("ENERGÍA"));
                y += 22.0;
                for (k, ic, t, p) in [("en:bloquear", "candado", crate::i18n::tr("Bloquear"), false), ("en:suspender", "luna", crate::i18n::tr("Suspender"), false), ("en:sesion", "salir", crate::i18n::tr("Cerrar sesión"), true), ("en:reiniciar", "reiniciar", crate::i18n::tr("Reiniciar"), true), ("en:apagar", "apagar", crate::i18n::tr("Apagar"), true)] {
                    fila(&l, &mut zonas, y, k.into(), ic, t, p);
                    y += FILA;
                }
                let texto = match &app.apagado_en {
                    Some((_, hora)) => crate::i18n::fmt("Apagado a las {} · Cancelar", &[hora]),
                    None => crate::i18n::tr("Apagar con temporizador").into(),
                };
                fila(&l, &mut zonas, y, "en:temporizador".into(), "reloj_arena", &texto, false);
                y += FILA;
                if app.inicio_apagado {
                    let bw = (ancho - 18.0) / 4.0;
                    for (j, m) in [15u32, 30, 60, 120].iter().enumerate() {
                        let k = format!("apg:{m}");
                        let x = M + j as f32 * (bw + 6.0);
                        l.relleno_inactivo(x, y + 2.0, bw, 32.0, 9.0, if hover == Some(k.as_str()) { 1.0 } else { 0.0 });
                        let t = if *m >= 60 { format!("{} h", m / 60) } else { format!("{m} min") };
                        l.texto(&t, x, y + 6.0, bw, 24.0, 12.0, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
                        zonas.push((k, l.zona(x, y + 2.0, bw, 32.0)));
                    }
                    let sw = ancho * 0.6;
                    l.paso("apg", &duracion_min(app.ajuste_apagado), M, y + 42.0, sw, hover, &mut zonas);
                    l.boton("apg:elegido", crate::i18n::tr("Programar"), M + sw + 8.0, y + 42.0, ancho - sw - 8.0, true, hover, &mut zonas);
                }
            }
        }
        "alarmas" => {
            let r = &app.reloj;
            let pw = (ancho - 18.0) / 4.0;
            for (i, t) in [crate::i18n::tr("Temporizador"), crate::i18n::tr("Cronómetro"), "Pomodoro", crate::i18n::tr("Alarmas")].iter().enumerate() {
                let k = format!("tab:{i}");
                let x = M + i as f32 * (pw + 6.0);
                let sel = r.pestana as usize == i;
                let hv = l.hv(&k, hover);
                let col = if sel {
                    l.relleno_activo(x, M - 4.0, pw, 32.0, 9.0, hv)
                } else {
                    l.relleno_inactivo(x, M - 4.0, pw, 32.0, 9.0, hv);
                    blanco(0.7 + 0.25 * hv)
                };
                l.texto(t, x, M, pw, 24.0, 11.5, sel, col, DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((k, l.zona(x, M - 4.0, pw, 32.0)));
            }
            let y = M + 44.0;
            let botones = |l: &Lienzo, zonas: &mut Vec<(String, D2D_RECT_F)>, y: f32, lista: &[(&str, String, bool)]| {
                let n = lista.len() as f32;
                let bw = (ancho - 8.0 * (n - 1.0)) / n;
                for (i, (k, t, prim)) in lista.iter().enumerate() {
                    l.boton(k, t, M + i as f32 * (bw + 8.0), y, bw, *prim, hover, zonas);
                }
            };
            match r.pestana {
                0 => {
                    let t = r.temporizador;
                    let resto = t.map(|t| t.restante()).unwrap_or(std::time::Duration::from_secs(r.ajuste_tmr as u64 * 60));
                    l.texto(&crate::alarmas::reloj_mm_ss(resto), M, y, ancho, 60.0, 44.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                    if let Some(t) = t {
                        let p = 1.0 - resto.as_secs_f32() / t.total.as_secs_f32().max(1.0);
                        l.caja(M, y + 68.0, ancho, 5.0, 2.5, blanco(0.1));
                        l.caja(M, y + 68.0, ancho * p, 5.0, 2.5, verde());
                    }
                    let rap = &app.cfg.alarmas.rapidos;
                    let n = rap.len().clamp(1, 6);
                    let bw = (ancho - 6.0 * (n as f32 - 1.0)) / n as f32;
                    for (i, m) in rap.iter().take(6).enumerate() {
                        let k = format!("tmr:min:{m}");
                        let x = M + i as f32 * (bw + 6.0);
                        l.relleno_inactivo(x, y + 86.0, bw, 32.0, 9.0, if hover == Some(k.as_str()) { 1.0 } else { 0.0 });
                        let tx = if t.is_some() { format!("+{m}") } else if *m >= 60 { format!("{} h", m / 60) } else { format!("{m} min") };
                        l.texto(&tx, x, y + 90.0, bw, 24.0, 11.5, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_CENTER);
                        zonas.push((k, l.zona(x, y + 86.0, bw, 32.0)));
                    }
                    if let Some(t) = t {
                        botones(&l, &mut zonas, y + 134.0, &[("tmr:pausa", if t.pausada() { crate::i18n::tr("Reanudar").into() } else { crate::i18n::tr("Pausar").into() }, true), ("tmr:cancelar", crate::i18n::tr("Cancelar").into(), false)]);
                    } else {
                        let sw = ancho * 0.6;
                        l.paso("tmr", &duracion_min(r.ajuste_tmr), M, y + 134.0, sw, hover, &mut zonas);
                        l.boton("tmr:iniciar", crate::i18n::tr("Iniciar"), M + sw + 8.0, y + 134.0, ancho - sw - 8.0, true, hover, &mut zonas);
                    }
                }
                1 => {
                    l.texto(&crate::alarmas::crono_txt(r.crono()), M, y, ancho, 60.0, 40.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                    let corre = r.crono_corriendo();
                    botones(&l, &mut zonas, y + 76.0, &[("cr:alternar", if corre { crate::i18n::tr("Pausar").into() } else { crate::i18n::tr("Iniciar").into() }, true), ("cr:vuelta", crate::i18n::tr("Vuelta").into(), false), ("cr:reiniciar", crate::i18n::tr("Reiniciar").into(), false)]);
                    for (i, v) in r.vueltas.iter().enumerate() {
                        let yy = y + 122.0 + i as f32 * 22.0;
                        l.texto(&crate::i18n::fmt("Vuelta {}", &[&(r.vueltas.len() - i)]), M, yy, ancho, 20.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                        l.texto(&crate::alarmas::crono_txt(*v), M, yy, ancho, 20.0, 11.5, true, blanco(0.85), DWRITE_TEXT_ALIGNMENT_TRAILING);
                    }
                }
                2 => match r.pomodoro {
                    Some((fase, c, ciclos)) => {
                        l.texto(fase.nombre(), M, y, ancho, 22.0, 13.0, true, if fase == crate::alarmas::Fase::Trabajo { crate::tema::estado(crate::tema::Estado::Peligro) } else { verde() }, DWRITE_TEXT_ALIGNMENT_CENTER);
                        l.texto(&crate::alarmas::reloj_mm_ss(c.restante()), M, y + 22.0, ancho, 56.0, 42.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                        l.texto(&crate::i18n::fmt("{} pomodoros completados", &[&ciclos]), M, y + 84.0, ancho, 20.0, 11.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
                        botones(&l, &mut zonas, y + 118.0, &[("pom:pausa", if c.pausada() { crate::i18n::tr("Reanudar").into() } else { crate::i18n::tr("Pausar").into() }, true), ("pom:saltar", crate::i18n::tr("Saltar").into(), false), ("pom:detener", crate::i18n::tr("Detener").into(), false)]);
                    }
                    None => {
                        let a = &app.cfg.alarmas;
                        let sw = 170.0;
                        for (j, (k, t, v)) in [("pomt", crate::i18n::tr("Concentración"), a.pomodoro_trabajo), ("pomd", crate::i18n::tr("Descanso corto"), a.pomodoro_descanso), ("poml", crate::i18n::tr("Descanso largo (cada 4)"), a.pomodoro_descanso_largo)].iter().enumerate() {
                            let yy = y + j as f32 * 40.0;
                            l.texto(t, M, yy + 6.0, ancho - sw - 8.0, 22.0, 12.5, false, blanco(0.8), DWRITE_TEXT_ALIGNMENT_LEADING);
                            l.paso(k, &format!("{v} min"), M + ancho - sw, yy, sw, hover, &mut zonas);
                        }
                        botones(&l, &mut zonas, y + 126.0, &[("pom:iniciar", crate::i18n::tr("Empezar").into(), true)]);
                    }
                },
                _ => {
                    let a = &app.cfg.alarmas.alarmas;
                    let (ah, am) = hora_nueva(app);
                    let sw = 112.0;
                    l.paso("almh", &format!("{ah:02} h"), M, y, sw, hover, &mut zonas);
                    l.texto(":", M + sw, y + 3.0, 14.0, 26.0, 16.0, true, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                    l.paso("almm", &format!("{am:02} min"), M + sw + 14.0, y, sw, hover, &mut zonas);
                    let bx = M + sw * 2.0 + 22.0;
                    l.boton("alm:nueva", crate::i18n::tr("Agregar"), bx, y, M + ancho - bx, true, hover, &mut zonas);
                    l.texto(crate::i18n::tr("Suena una vez a esa hora. Las que se repiten por día se editan abajo."), M, y + 38.0, ancho, 18.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
                    let mut yy = y + 64.0;
                    if a.is_empty() {
                        l.texto(crate::i18n::tr("No tienes alarmas."), M, yy, ancho, 24.0, 12.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                        yy += 50.0;
                    }
                    const D: [&str; 7] = ["lu", "ma", "mi", "ju", "vi", "sá", "do"];
                    for (i, al) in a.iter().enumerate() {
                        let dias = if al.dias.is_empty() { crate::i18n::tr("Una vez").to_string() } else if al.dias.len() == 7 { crate::i18n::tr("Todos los días").into() } else { al.dias.iter().map(|d| D[(*d as usize).min(6)]).collect::<Vec<_>>().join(" ") };
                        l.texto(&format!("{:02}:{:02}", al.hora, al.minuto), M, yy, 90.0, 30.0, 20.0, true, blanco(if al.activa { 1.0 } else { 0.4 }), DWRITE_TEXT_ALIGNMENT_LEADING);
                        l.texto(&format!("{} · {dias}", al.nombre), M + 90.0, yy + 6.0, ancho - 180.0, 22.0, 11.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                        let k = format!("alm:{i}");
                        let kb = format!("almdel:{i}");
                        let bx = M + ancho - 80.0;
                        if hover == Some(kb.as_str()) {
                            l.caja(bx, yy + 1.0, 30.0, 30.0, 8.0, blanco(0.12));
                        }
                        l.icono_centrado("basura", bx, yy + 1.0, 30.0, 30.0, 14.0, blanco(0.55));
                        zonas.push((kb, l.zona(bx, yy + 1.0, 30.0, 30.0)));
                        let (tx, ty) = (M + ancho - 44.0, yy + 4.0);
                        l.caja(tx, ty, 44.0, 24.0, 12.0, if al.activa { verde() } else { blanco(0.18) });
                        l.circulo(if al.activa { tx + 32.0 } else { tx + 12.0 }, ty + 12.0, 8.0, rgba(1.0, 1.0, 1.0, 1.0));
                        zonas.push((k, l.zona(tx, ty, 44.0, 24.0)));
                        yy += 50.0;
                    }
                    l.boton("alm:config", crate::i18n::tr("Agregar o editar alarmas"), M, yy, ancho, false, hover, &mut zonas);
                }
            }
        }
        "portapapeles" => {
            let h = &app.portapapeles;
            let n = h.lista.len();
            let sub = match n {
                0 => crate::i18n::tr("Vacío").to_string(),
                1 => crate::i18n::tr("1 elemento").into(),
                _ => crate::i18n::fmt("{} elementos", &[&n]),
            };
            let mut y = l.encabezado("portapapeles", crate::i18n::tr("Portapapeles"), &sub);
            if n == 0 {
                l.texto(crate::i18n::tr("Copia un texto y aparecerá aquí."), M, y, ancho, 24.0, 12.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += PP_FILA;
            }
            for i in h.visibles() {
                let e = &h.lista[i];
                let k = format!("pp:usar:{i}");
                let (kf, kb) = (format!("pp:fijar:{i}"), format!("pp:borrar:{i}"));
                let fila_h = PP_FILA - 6.0;
                let sobre = [k.as_str(), kf.as_str(), kb.as_str()].contains(&hover.unwrap_or(""));
                let existe = h.existe(e);
                l.caja(M, y, ancho, fila_h, 10.0, if sobre && existe { blanco(0.1) } else { blanco(0.045) });
                // Vista previa: miniatura, icono del archivo o icono del tipo.
                let (px, py, pt) = (M + 6.0, y + 5.0, fila_h - 10.0);
                l.caja(px, py, pt, pt, 7.0, blanco(0.06));
                match h.miniatura(dc, e) {
                    Some(bm) => {
                        if e.tipo == crate::portapapeles::Tipo::Imagen {
                            crate::render::dibujar_imagen(dc, &bm, l.zona(px, py, pt, pt), 7.0 * d);
                        } else {
                            crate::render::dibujar_imagen(dc, &bm, l.zona(px + 4.0, py + 4.0, pt - 8.0, pt - 8.0), 0.0);
                        }
                    }
                    None => {
                        let ic = match e.tipo {
                            crate::portapapeles::Tipo::Texto => "documento",
                            crate::portapapeles::Tipo::Enlace => "red",
                            crate::portapapeles::Tipo::Archivos => "carpeta",
                            crate::portapapeles::Tipo::Imagen => "imagen",
                        };
                        l.icono_centrado(ic, px, py, pt, pt, 16.0, blanco(0.7));
                    }
                }
                if e.archivos.len() > 1 {
                    l.caja(px + pt - 16.0, py + pt - 14.0, 18.0, 14.0, 7.0, verde());
                    l.texto(&e.archivos.len().min(99).to_string(), px + pt - 16.0, py + pt - 14.5, 18.0, 14.0, 9.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                let tx0 = px + pt + 10.0;
                let tx = M + ancho - 76.0 - tx0;
                let color = if e.tipo == crate::portapapeles::Tipo::Enlace { crate::tema::estado(crate::tema::Estado::Info) } else { blanco(0.95) };
                l.texto(&e.titulo(), tx0, y + 5.0, tx, 20.0, 12.5, false, if existe { color } else { blanco(0.4) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&e.detalle(existe), tx0, y + 24.0, tx, 18.0, 10.5, false, if existe { blanco(0.45) } else { crate::tema::estado_a(crate::tema::Estado::Peligro, 0.8) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                let bx = M + ancho - 70.0;
                for (j, (kk, ic, on)) in [(&kf, "estrella", e.fijada), (&kb, "basura", false)].iter().enumerate() {
                    let x = bx + j as f32 * 34.0;
                    if hover == Some(kk.as_str()) {
                        l.caja(x, y + 7.0, 30.0, 30.0, 8.0, blanco(0.12));
                    }
                    l.icono_centrado(ic, x, y + 7.0, 30.0, 30.0, 15.0, if *on { verde() } else { blanco(0.6) });
                    zonas.push((kk.to_string(), l.zona(x, y + 7.0, 30.0, 30.0)));
                }
                zonas.push((k, l.zona(M, y, ancho, fila_h)));
                y += PP_FILA;
            }
            y += 4.0;
            if h.paginas() > 1 {
                let bw = (ancho - 16.0) / 3.0;
                l.boton("pp:ant", crate::i18n::tr("Anterior"), M, y, bw, false, hover, &mut zonas);
                l.texto(&crate::i18n::fmt("{} de {}", &[&(h.pagina + 1), &h.paginas()]), M + bw + 8.0, y + 4.0, bw, 24.0, 12.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                l.boton("pp:sig", crate::i18n::tr("Siguiente"), M + (bw + 8.0) * 2.0, y, bw, false, hover, &mut zonas);
                y += 40.0;
            }
            if n > 0 {
                l.boton("pp:limpiar", crate::i18n::tr("Borrar todo"), M, y, ancho, false, hover, &mut zonas);
            }
        }
        "estante" => {
            let lista = crate::estante::lista();
            let n = lista.len();
            let sub = if n == 0 { crate::i18n::tr("Vacío").to_string() } else { crate::i18n::fmt("{} de {}", &[&n, &crate::estante::MAXIMO]) };
            let mut y = l.encabezado("carpeta", crate::i18n::tr("Estante"), &sub);
            if n == 0 {
                // Zona punteada para soltar.
                l.caja(M, y, ancho, ES_FILA * 2.0 - 6.0, 12.0, blanco(0.045));
                l.icono_centrado("bajada", M, y + 8.0, ancho, 40.0, 22.0, blanco(0.5));
                l.texto(crate::i18n::tr("Arrastra aquí archivos, textos o enlaces."), M, y + 50.0, ancho, 22.0, 12.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                y += ES_FILA * 2.0;
            }
            let pag = crate::estante::pagina().min(paginas_estante(n) - 1);
            for i in (pag * ES_POR_PAGINA)..(n.min((pag + 1) * ES_POR_PAGINA)) {
                let e = &lista[i];
                let k = format!("es:abrir:{i}");
                let kq = format!("es:quitar:{i}");
                let fila_h = ES_FILA - 6.0;
                let sobre = hover == Some(k.as_str()) || hover == Some(kq.as_str());
                let existe = e.existe();
                l.caja(M, y, ancho, fila_h, 10.0, if sobre && existe { blanco(0.1) } else { blanco(0.045) });
                let (px, py, pt) = (M + 6.0, y + 5.0, fila_h - 10.0);
                l.caja(px, py, pt, pt, 7.0, blanco(0.06));
                let bm = (e.tipo == crate::estante::Tipo::Archivos).then(|| e.archivos.first()).flatten().filter(|_| existe).and_then(|r| crate::estante::icono(dc, r));
                match bm {
                    Some(bm) => crate::render::dibujar_imagen(dc, &bm, l.zona(px + 4.0, py + 4.0, pt - 8.0, pt - 8.0), 0.0),
                    None => {
                        let ic = match e.tipo {
                            crate::estante::Tipo::Archivos => "carpeta",
                            crate::estante::Tipo::Texto => "documento",
                            crate::estante::Tipo::Enlace => "red",
                        };
                        l.icono_centrado(ic, px, py, pt, pt, 16.0, blanco(0.7));
                    }
                }
                if e.archivos.len() > 1 {
                    l.caja(px + pt - 16.0, py + pt - 14.0, 18.0, 14.0, 7.0, verde());
                    l.texto(&e.archivos.len().min(99).to_string(), px + pt - 16.0, py + pt - 14.5, 18.0, 14.0, 9.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                let tx0 = px + pt + 10.0;
                let tx = M + ancho - 42.0 - tx0;
                let color = if e.tipo == crate::estante::Tipo::Enlace { crate::tema::estado(crate::tema::Estado::Info) } else { blanco(0.95) };
                l.texto(&e.titulo(), tx0, y + 5.0, tx, 20.0, 12.5, false, if existe { color } else { blanco(0.4) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                let det = if existe { e.detalle() } else { crate::i18n::tr("Ya no está en su carpeta").to_string() };
                l.texto(&det, tx0, y + 24.0, tx, 18.0, 10.5, false, if existe { blanco(0.45) } else { crate::tema::estado_a(crate::tema::Estado::Peligro, 0.8) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                let x = M + ancho - 36.0;
                if hover == Some(kq.as_str()) {
                    l.caja(x, y + 7.0, 30.0, 30.0, 8.0, blanco(0.12));
                }
                l.icono_centrado("basura", x, y + 7.0, 30.0, 30.0, 15.0, blanco(0.6));
                zonas.push((kq, l.zona(x, y + 7.0, 30.0, 30.0)));
                zonas.push((k, l.zona(M, y, ancho, fila_h)));
                y += ES_FILA;
            }
            y += 4.0;
            if paginas_estante(n) > 1 {
                let bw = (ancho - 16.0) / 3.0;
                l.boton("es:ant", crate::i18n::tr("Anterior"), M, y, bw, false, hover, &mut zonas);
                l.texto(&crate::i18n::fmt("{} de {}", &[&(pag + 1), &paginas_estante(n)]), M + bw + 8.0, y + 4.0, bw, 24.0, 12.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                l.boton("es:sig", crate::i18n::tr("Siguiente"), M + (bw + 8.0) * 2.0, y, bw, false, hover, &mut zonas);
                y += 40.0;
            }
            if n > 0 {
                l.boton("es:vaciar", crate::i18n::tr("Vaciar"), M, y, ancho, false, hover, &mut zonas);
            }
        }
        "notas" => {
            let h = &app.notas;
            let n = h.lista.len();
            let sub = match n {
                0 => crate::i18n::tr("Sin notas").to_string(),
                1 => crate::i18n::tr("1 nota").into(),
                _ => crate::i18n::fmt("{} notas", &[&n]),
            };
            let mut y = l.encabezado("nota", crate::i18n::tr("Notas"), &sub);
            let editando = app.campo.as_ref().filter(|c| c.destino.panel() == "notas");
            if let Some(c) = editando {
                let ch = alto_campo(app, c, ancho);
                l.campo(c, M, y, ancho, ch, crate::i18n::tr("Escribe tu nota. La primera línea es el título."));
                zonas.push(("campo".into(), l.zona(M, y, ancho, ch)));
                y += ch + 8.0;
                let bw = (ancho - 8.0) / 2.0;
                l.boton("campo:cancelar", crate::i18n::tr("Cancelar"), M, y, bw, false, hover, &mut zonas);
                l.boton("campo:guardar", crate::i18n::tr("Guardar"), M + bw + 8.0, y, bw, true, hover, &mut zonas);
                y += 38.0;
                l.texto(crate::i18n::tr("Enter: nueva línea · Ctrl+Enter: guardar · Esc: cancelar"), M, y, ancho, 18.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_CENTER);
                y += 26.0;
            } else if n == 0 {
                l.texto(crate::i18n::tr("Crea una nota para tenerla siempre a mano."), M, y, ancho, 24.0, 12.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += PP_FILA;
            }
            let abierta = editando.and_then(|c| if let crate::campo::Destino::Nota(id) = c.destino { Some(id) } else { None });
            for i in h.visibles() {
                let nt = &h.lista[i];
                if Some(nt.id) == abierta {
                    continue;
                }
                let k = format!("nt:abrir:{i}");
                let (kf, kb) = (format!("nt:fijar:{i}"), format!("nt:borrar:{i}"));
                let fila_h = PP_FILA - 6.0;
                let sobre = [k.as_str(), kf.as_str(), kb.as_str()].contains(&hover.unwrap_or(""));
                l.caja(M, y, ancho, fila_h, 10.0, if sobre { blanco(0.1) } else { blanco(0.045) });
                l.icono_centrado("nota", M + 6.0, y + 5.0, fila_h - 10.0, fila_h - 10.0, 16.0, if nt.fijada { verde() } else { blanco(0.6) });
                let tx0 = M + fila_h + 2.0;
                let tw = M + ancho - 76.0 - tx0;
                l.texto(&nt.titulo(), tx0, y + 5.0, tw, 20.0, 12.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
                let res = nt.resumen();
                let det = if res.is_empty() { nt.editada.clone() } else { format!("{} · {res}", nt.editada) };
                l.texto(&det, tx0, y + 24.0, tw, 18.0, 10.5, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
                let bx = M + ancho - 70.0;
                for (j, (kk, ic, on)) in [(&kf, "estrella", nt.fijada), (&kb, "basura", false)].iter().enumerate() {
                    let x = bx + j as f32 * 34.0;
                    if hover == Some(kk.as_str()) {
                        l.caja(x, y + 7.0, 30.0, 30.0, 8.0, blanco(0.12));
                    }
                    l.icono_centrado(ic, x, y + 7.0, 30.0, 30.0, 15.0, if *on { verde() } else { blanco(0.6) });
                    zonas.push((kk.to_string(), l.zona(x, y + 7.0, 30.0, 30.0)));
                }
                zonas.push((k, l.zona(M, y, ancho, fila_h)));
                y += PP_FILA;
            }
            y += 4.0;
            if h.paginas() > 1 {
                let bw = (ancho - 16.0) / 3.0;
                l.boton("nt:ant", crate::i18n::tr("Anterior"), M, y, bw, false, hover, &mut zonas);
                l.texto(&crate::i18n::fmt("{} de {}", &[&(h.pagina + 1), &h.paginas()]), M + bw + 8.0, y + 4.0, bw, 24.0, 12.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                l.boton("nt:sig", crate::i18n::tr("Siguiente"), M + (bw + 8.0) * 2.0, y, bw, false, hover, &mut zonas);
                y += 40.0;
            }
            if editando.is_none() {
                let bw = (ancho - 8.0) / 2.0;
                if crate::modulos::activa("--notas") {
                    l.boton("nt:app", crate::i18n::tr("Abrir en Notas"), M, y, bw, false, hover, &mut zonas);
                    l.boton("nt:nueva", crate::i18n::tr("Nueva nota"), M + bw + 8.0, y, bw, true, hover, &mut zonas);
                } else {
                    l.boton("nt:nueva", crate::i18n::tr("Nueva nota"), M, y, ancho, true, hover, &mut zonas);
                }
            }
        }
        "tareas" => {
            let h = &app.tareas;
            let pend = h.pendientes();
            let sub = match (h.lista.len(), pend) {
                (0, _) => crate::i18n::tr("Sin tareas").to_string(),
                (_, 0) => crate::i18n::tr("Todo listo").into(),
                (_, 1) => crate::i18n::tr("1 pendiente").into(),
                (_, p) => crate::i18n::fmt("{} pendientes", &[&p]),
            };
            let mut y = l.encabezado("tareas", crate::i18n::tr("Tareas"), &sub);
            let editando = app.campo.as_ref().filter(|c| c.destino.panel() == "tareas");
            let abierta = editando.and_then(|c| if let crate::campo::Destino::Tarea(id) = c.destino { Some(id) } else { None });
            if let Some(c) = editando.filter(|c| c.destino == crate::campo::Destino::NuevaTarea) {
                l.campo(c, M, y, ancho, TAREA_CAMPO, crate::i18n::tr("Escribe la tarea y presiona Enter"));
                zonas.push(("campo".into(), l.zona(M, y, ancho, TAREA_CAMPO)));
                y += TAREA_CAMPO + 6.0;
                l.texto(crate::i18n::tr("Enter: guardar y seguir · Esc: terminar"), M, y, ancho, 18.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_CENTER);
                y += 24.0;
            } else if h.lista.is_empty() {
                l.texto(crate::i18n::tr("Agrega lo que tienes que hacer."), M, y, ancho, 24.0, 12.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += TAREA_FILA;
            }
            for i in h.visibles() {
                let t = &h.lista[i];
                if Some(t.id) == abierta {
                    if let Some(c) = editando {
                        l.campo(c, M, y, ancho, TAREA_CAMPO, crate::i18n::tr("Escribe la tarea"));
                        zonas.push(("campo".into(), l.zona(M, y, ancho, TAREA_CAMPO)));
                    }
                    y += TAREA_FILA;
                    continue;
                }
                let (km, ke, kb) = (format!("td:marcar:{i}"), format!("td:editar:{i}"), format!("td:borrar:{i}"));
                let sobre = [km.as_str(), ke.as_str(), kb.as_str()].contains(&hover.unwrap_or(""));
                let fh = TAREA_FILA - 4.0;
                if sobre {
                    l.caja(M, y, ancho, fh, 9.0, blanco(0.07));
                }
                let (cx, cy) = (M + 8.0, y + (fh - 20.0) / 2.0);
                if t.hecha {
                    l.caja(cx, cy, 20.0, 20.0, 10.0, verde());
                    l.texto("✓", cx, cy, 20.0, 20.0, 12.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                } else {
                    l.caja(cx, cy, 20.0, 20.0, 10.0, if hover == Some(km.as_str()) { blanco(0.45) } else { blanco(0.28) });
                    l.caja(cx + 2.0, cy + 2.0, 16.0, 16.0, 8.0, crate::tema::t().panel_abajo);
                }
                zonas.push((km, l.zona(M, y, 36.0, fh)));
                let tx0 = M + 38.0;
                let tw = M + ancho - 40.0 - tx0;
                l.texto(&t.texto, tx0, y + (fh - 20.0) / 2.0, tw, 20.0, 12.5, false, if t.hecha { blanco(0.38) } else { blanco(0.92) }, DWRITE_TEXT_ALIGNMENT_LEADING);
                let bx = M + ancho - 34.0;
                if sobre {
                    if hover == Some(kb.as_str()) {
                        l.caja(bx, y + (fh - 28.0) / 2.0, 28.0, 28.0, 8.0, blanco(0.12));
                    }
                    l.icono_centrado("basura", bx, y + (fh - 28.0) / 2.0, 28.0, 28.0, 13.0, blanco(0.55));
                }
                zonas.push((kb, l.zona(bx, y, 28.0, fh)));
                zonas.push((ke, l.zona(tx0, y, tw, fh)));
                y += TAREA_FILA;
            }
            y += 4.0;
            if h.paginas() > 1 {
                let bw = (ancho - 16.0) / 3.0;
                l.boton("td:ant", crate::i18n::tr("Anterior"), M, y, bw, false, hover, &mut zonas);
                l.texto(&crate::i18n::fmt("{} de {}", &[&(h.pagina + 1), &h.paginas()]), M + bw + 8.0, y + 4.0, bw, 24.0, 12.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                l.boton("td:sig", crate::i18n::tr("Siguiente"), M + (bw + 8.0) * 2.0, y, bw, false, hover, &mut zonas);
                y += 40.0;
            }
            let agregando = editando.map(|c| c.destino == crate::campo::Destino::NuevaTarea).unwrap_or(false);
            match (agregando, h.hay_hechas()) {
                (false, true) => {
                    let bw = (ancho - 8.0) / 2.0;
                    l.boton("td:nueva", crate::i18n::tr("Agregar tarea"), M, y, bw, true, hover, &mut zonas);
                    l.boton("td:limpiar", crate::i18n::tr("Borrar hechas"), M + bw + 8.0, y, bw, false, hover, &mut zonas);
                }
                (false, false) => l.boton("td:nueva", crate::i18n::tr("Agregar tarea"), M, y, ancho, true, hover, &mut zonas),
                (true, true) => l.boton("td:limpiar", crate::i18n::tr("Borrar hechas"), M, y, ancho, false, hover, &mut zonas),
                (true, false) => {}
            }
        }
        x if x.starts_with("app:") => {
            let gi = x[4..].parse::<usize>().unwrap_or(usize::MAX);
            let Some(g) = app.apps.grupos.get(gi) else {
                l.encabezado("ventana", crate::i18n::tr("La app se cerró"), "");
                return zonas;
            };
            let n = g.ventanas.len();
            let mut y = l.encabezado("ventana", &g.nombre, &if n == 1 { crate::i18n::tr("1 ventana").to_string() } else { crate::i18n::fmt("{} ventanas", &[&n]) });
            for h in &g.ventanas {
                let (ki, kc) = (format!("ven:ir:{h}"), format!("ven:cerrar:{h}"));
                let sobre = hover == Some(ki.as_str()) || hover == Some(kc.as_str());
                let ch = APP_TARJETA - 10.0;
                l.caja(M, y, ancho, ch, 12.0, if sobre { blanco(0.11) } else { blanco(0.05) });
                l.texto(&crate::apps::titulo(*h), M + 12.0, y + 8.0, ancho - 56.0, 20.0, 12.0, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                let bx = M + ancho - 36.0;
                if hover == Some(kc.as_str()) {
                    l.caja(bx, y + 5.0, 28.0, 26.0, 8.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.55));
                }
                l.texto("✕", bx, y + 7.0, 28.0, 22.0, 11.0, true, blanco(if sobre { 0.9 } else { 0.45 }), DWRITE_TEXT_ALIGNMENT_CENTER);
                zonas.push((kc, l.zona(bx, y + 5.0, 28.0, 26.0)));
                zonas.push((ki, l.zona(M, y, ancho, ch)));
                // La miniatura en vivo la pone DWM encima de este recuadro.
                l.caja(M + 10.0, y + 36.0, ancho - 20.0, ch - 46.0, 8.0, rgba(0.0, 0.0, 0.0, 0.35));
                zonas.push((format!("mini:{h}"), l.zona(M + 10.0, y + 36.0, ancho - 20.0, ch - 46.0)));
                y += APP_TARJETA;
            }
        }
        "procesos" => {
            let p = &app.procesos;
            let sub = if p.total == 0 { "Midiendo…".to_string() } else { crate::i18n::fmt("{} procesos · {} programas", &[&p.total, &p.lista.len()]) };
            let mut y = l.encabezado("actividad", crate::i18n::tr("Procesos"), &sub);
            // Resumen del equipo
            let bw = (ancho - 10.0) / 2.0;
            let cpu = app.sis.d.cpu;
            let ram = app.sis.d.ram_pct;
            for (j, (t, v)) in [("CPU", cpu), (crate::i18n::tr("Memoria"), ram)].iter().enumerate() {
                let x = M + j as f32 * (bw + 10.0);
                l.caja(x, y, bw, 52.0, 12.0, blanco(0.05));
                l.texto(t, x + 12.0, y + 6.0, bw - 24.0, 18.0, 11.0, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&format!("{} %", v.round()), x + 12.0, y + 6.0, bw - 24.0, 18.0, 11.5, true, por_consumo(*v), DWRITE_TEXT_ALIGNMENT_TRAILING);
                l.caja(x + 12.0, y + 34.0, bw - 24.0, 6.0, 3.0, blanco(0.1));
                l.caja(x + 12.0, y + 34.0, (bw - 24.0) * (v / 100.0).clamp(0.0, 1.0), 6.0, 3.0, por_consumo(*v));
            }
            y += 62.0;
            // Orden
            l.boton("pr:cpu", crate::i18n::tr("Ordenar por CPU"), M, y, bw, !p.orden_ram, hover, &mut zonas);
            l.boton("pr:ram", crate::i18n::tr("Ordenar por memoria"), M + bw + 10.0, y, bw, p.orden_ram, hover, &mut zonas);
            y += 42.0;
            // Columnas
            let (x_ram, x_cpu, x_fin) = (M + ancho - 156.0, M + ancho - 84.0, M + ancho - 28.0);
            l.texto(crate::i18n::tr("Programa"), M + 34.0, y, 160.0, 16.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.texto(crate::i18n::tr("Memoria"), x_ram, y, 68.0, 16.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_TRAILING);
            l.texto("CPU", x_cpu, y, 52.0, 16.0, 10.5, false, blanco(0.4), DWRITE_TEXT_ALIGNMENT_CENTER);
            y += 20.0;
            let max = p.lista.iter().take(crate::procesos::FILAS).map(|x| if p.orden_ram { x.ram as f32 } else { x.cpu }).fold(0.0f32, f32::max).max(0.0001);
            for pr in p.lista.iter().take(crate::procesos::FILAS) {
                let (kf, kr) = (format!("pr:fin:{}", pr.nombre), format!("pr:fila:{}", pr.nombre));
                let sobre = hover == Some(kf.as_str()) || hover == Some(kr.as_str());
                let confirmar = p.confirmar.as_deref() == Some(pr.nombre.as_str());
                let fh = PROC_FILA - 4.0;
                // Barra de fondo proporcional al consumo
                let v = if p.orden_ram { pr.ram as f32 } else { pr.cpu };
                l.caja(M, y, ancho, fh, 8.0, if confirmar { crate::tema::estado_a(crate::tema::Estado::Peligro, 0.2) } else if sobre { blanco(0.08) } else { blanco(0.03) });
                l.caja(M, y, (ancho * v / max).clamp(0.0, ancho), fh, 8.0, crate::tema::acento_a(0.12));
                match p.icono(dc, &pr.ruta) {
                    Some(bm) => crate::render::dibujar_imagen(dc, &bm, l.zona(M + 8.0, y + (fh - 18.0) / 2.0, 18.0, 18.0), 0.0),
                    None => l.icono_centrado("cuadricula", M + 6.0, y, 22.0, fh, 13.0, blanco(0.5)),
                }
                let nombre = if confirmar { crate::i18n::tr("Clic en ✕ otra vez para finalizar").to_string() } else if pr.pids.len() > 1 { format!("{} ({})", pr.nombre, pr.pids.len()) } else { pr.nombre.clone() };
                l.texto(&nombre, M + 34.0, y + (fh - 20.0) / 2.0, x_ram - M - 40.0, 20.0, 12.0, confirmar, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                l.texto(&crate::procesos::memoria(pr.ram), x_ram, y + (fh - 20.0) / 2.0, 68.0, 20.0, 11.5, false, blanco(0.75), DWRITE_TEXT_ALIGNMENT_TRAILING);
                let c = por_consumo(pr.cpu.min(100.0));
                l.caja(x_cpu, y + (fh - 22.0) / 2.0, 52.0, 22.0, 11.0, D2D1_COLOR_F { a: 0.18, ..c });
                l.texto(&format!("{} %", num(pr.cpu, if pr.cpu < 10.0 { 1 } else { 0 })), x_cpu, y + (fh - 20.0) / 2.0, 52.0, 20.0, 11.0, true, c, DWRITE_TEXT_ALIGNMENT_CENTER);
                if sobre || confirmar {
                    if hover == Some(kf.as_str()) || confirmar {
                        l.caja(x_fin, y + (fh - 24.0) / 2.0, 24.0, 24.0, 7.0, crate::tema::estado_a(crate::tema::Estado::Peligro, if hover == Some(kf.as_str()) { 0.7 } else { 0.4 }));
                    }
                    l.texto("✕", x_fin, y + (fh - 20.0) / 2.0, 24.0, 20.0, 10.5, true, blanco(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push((kf, l.zona(x_fin, y, 26.0, fh)));
                zonas.push((kr, l.zona(M, y, ancho, fh)));
                y += PROC_FILA;
            }
            y += 6.0;
            l.boton("pr:taskmgr", crate::i18n::tr("Abrir Vantel Monitor"), M, y, ancho, false, hover, &mut zonas);
        }
        "paquetes" => {
            use crate::paquetes::{self as pq, Resultado};
            let (lista, revisando, instalando, elegidos, resultados, pagina, halladas, ultima) =
                pq::leer(|e| (e.lista.clone(), e.revisando, e.instalando, e.elegidos.clone(), e.resultados.clone(), e.pagina, e.halladas.clone(), e.ultima));
            let sub = if revisando {
                crate::i18n::tr("Revisando…").to_string()
            } else if instalando {
                crate::i18n::tr("Actualizando…").to_string()
            } else {
                match pq::revisado_hace() {
                    Some(h) => crate::i18n::fmt("{} pendientes · revisado {}", &[&lista.len(), &h]),
                    None => crate::i18n::tr("Sin revisar todavía").to_string(),
                }
            };
            let mut y = l.encabezado("subida", crate::i18n::tr("Actualizar programas"), &sub);
            if lista.is_empty() {
                let t = if revisando {
                    crate::i18n::tr("Buscando versiones nuevas…")
                } else if ultima.is_none() {
                    crate::i18n::tr("Toca Revisar para buscar actualizaciones.")
                } else if halladas.is_empty() {
                    crate::i18n::tr("No se encontró winget, Scoop ni Chocolatey en este equipo.")
                } else {
                    crate::i18n::tr("Todo está al día.")
                };
                l.texto(t, M, y + 6.0, ancho, 36.0, 12.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
                y += PQ_VACIO;
            } else {
                let paginas = lista.len().div_ceil(PQ_POR);
                let pagina = pagina.min(paginas - 1);
                let x_der = M + ancho - 92.0;
                for p in lista.iter().skip(pagina * PQ_POR).take(PQ_POR) {
                    let k = p.clave();
                    let (ks, ki) = (format!("pq:sel:{k}"), format!("pq:ign:{k}"));
                    let sobre = hover == Some(ks.as_str()) || hover == Some(ki.as_str());
                    let fh = PQ_FILA - 4.0;
                    l.caja(M, y, ancho, fh, 8.0, if sobre { blanco(0.08) } else { blanco(0.03) });
                    let on = elegidos.contains(&k);
                    l.caja(M + 10.0, y + (fh - 18.0) / 2.0, 18.0, 18.0, 5.0, if on { crate::tema::acento_a(0.9) } else { blanco(0.12) });
                    if on {
                        l.texto("✓", M + 10.0, y + (fh - 20.0) / 2.0, 18.0, 20.0, 11.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                    let res = resultados.get(&k);
                    let detalle = match res {
                        Some(Resultado::Fallo(m)) => recorte(m, 60),
                        _ => format!("{} · {} → {}", p.fuente.nombre(), p.actual, p.nueva),
                    };
                    l.texto(&p.nombre, M + 38.0, y + 4.0, x_der - M - 42.0, 20.0, 12.5, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&detalle, M + 38.0, y + 22.0, x_der - M - 42.0, 18.0, 10.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                    let (estado, color) = match res {
                        Some(Resultado::EnCola) => (crate::i18n::tr("En cola"), blanco(0.55)),
                        Some(Resultado::Instalando) => (crate::i18n::tr("Instalando…"), crate::tema::acento_a(1.0)),
                        Some(Resultado::Listo) => (crate::i18n::tr("✓ Listo"), verde()),
                        Some(Resultado::Fallo(_)) => (crate::i18n::tr("✕ Error"), crate::tema::estado_a(crate::tema::Estado::Peligro, 1.0)),
                        None => ("", blanco(0.0)),
                    };
                    if !estado.is_empty() {
                        l.texto(estado, x_der, y + (fh - 20.0) / 2.0, 84.0, 20.0, 11.0, true, color, DWRITE_TEXT_ALIGNMENT_TRAILING);
                    } else if sobre && !instalando {
                        let hi = hover == Some(ki.as_str());
                        l.caja(x_der + 8.0, y + (fh - 24.0) / 2.0, 76.0, 24.0, 7.0, blanco(if hi { 0.18 } else { 0.09 }));
                        l.texto(crate::i18n::tr("Ignorar"), x_der + 8.0, y + (fh - 20.0) / 2.0, 76.0, 20.0, 11.0, false, blanco(0.85), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                    if !instalando {
                        if res.is_none() {
                            zonas.push((ki, l.zona(x_der + 8.0, y, 84.0, fh)));
                        }
                        zonas.push((ks, l.zona(M, y, ancho, fh)));
                    }
                    y += PQ_FILA;
                }
                if paginas > 1 {
                    l.boton("pq:ant", "‹", M, y, 60.0, false, hover, &mut zonas);
                    l.texto(&format!("{} / {}", pagina + 1, paginas), M + 60.0, y + 6.0, ancho - 120.0, 20.0, 11.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
                    l.boton("pq:sig", "›", M + ancho - 60.0, y, 60.0, false, hover, &mut zonas);
                    y += 40.0;
                }
                y += 4.0;
            }
            let bw = (ancho - 20.0) / 3.0;
            if !revisando && !instalando {
                l.boton("pq:revisar", crate::i18n::tr("Revisar"), M, y, bw, false, hover, &mut zonas);
                if !lista.is_empty() {
                    let todos = elegidos.len() == lista.len();
                    l.boton("pq:todos", if todos { crate::i18n::tr("Ninguno") } else { crate::i18n::tr("Todos") }, M + bw + 10.0, y, bw, false, hover, &mut zonas);
                    if !elegidos.is_empty() {
                        l.boton("pq:actualizar", &crate::i18n::fmt("Actualizar ({})", &[&elegidos.len()]), M + 2.0 * (bw + 10.0), y, bw, true, hover, &mut zonas);
                    }
                }
            }
        }
        "aviso" => {
            let (titulo, texto) = app.reloj.aviso.clone().unwrap_or_else(|| (crate::i18n::tr("Alarma").into(), String::new()));
            l.caja(M, M, 44.0, 44.0, 22.0, crate::tema::acento_a(0.25));
            l.icono_centrado("campana_alarma", M, M, 44.0, 44.0, 22.0, blanco(1.0));
            l.texto(&titulo, M + 58.0, M - 2.0, ancho - 58.0, 26.0, 16.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            l.texto(&texto, M + 58.0, M + 24.0, ancho - 58.0, 22.0, 12.5, false, blanco(0.65), DWRITE_TEXT_ALIGNMENT_LEADING);
            let bw = (ancho - 8.0) / 2.0;
            l.boton("aviso:posponer", crate::i18n::tr("Posponer 5 min"), M, M + 66.0, bw, false, hover, &mut zonas);
            l.boton("aviso:detener", crate::i18n::tr("Detener"), M + bw + 8.0, M + 66.0, bw, true, hover, &mut zonas);
        }
        "horas" => {
            let mut y = l.encabezado("red", crate::i18n::tr("Hora en otras ciudades"), "");
            if app.cfg.horas.is_empty() {
                l.texto(crate::i18n::tr("Agrega ciudades en Ajustes > Widgets propios y horas."), M, y, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            for z in &app.cfg.horas {
                let t = crate::barra_extras::hora_en(&z.zona);
                l.caja(M, y, ancho, 40.0, 11.0, blanco(0.05));
                l.texto(&z.nombre, M + 12.0, y + 3.0, ancho * 0.55, 20.0, 13.5, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
                if let Some((h, m, dias, min)) = t {
                    l.texto(&crate::barra_extras::diferencia(dias, min), M + 12.0, y + 20.0, ancho * 0.55, 17.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
                    l.texto(&crate::barra_extras::texto_hora(h, m, app.cfg.reloj.formato_24h), M + ancho * 0.5, y + 6.0, ancho * 0.5 - 12.0, 28.0, 18.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
                y += 46.0;
            }
        }
        "cuenta" => {
            let c = &app.cfg.cuenta;
            let y = l.encabezado("reloj_arena", &c.titulo, &c.fecha);
            match c.faltan() {
                Some(seg) if seg > 0 => {
                    let partes = [(seg / 86400, crate::i18n::tr("días")), ((seg % 86400) / 3600, crate::i18n::tr("horas")), ((seg % 3600) / 60, "min"), (seg % 60, "seg")];
                    let cw = (ancho - 18.0) / 4.0;
                    for (i, (v, n)) in partes.iter().enumerate() {
                        let x = M + i as f32 * (cw + 6.0);
                        l.caja(x, y, cw, 78.0, 12.0, blanco(0.05));
                        l.texto(&v.to_string(), x, y + 10.0, cw, 36.0, 24.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
                        l.texto(n, x, y + 46.0, cw, 20.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
                Some(_) => l.texto(crate::i18n::tr("¡Ya llegó la fecha!"), M, y, ancho, 30.0, 16.0, true, verde(), DWRITE_TEXT_ALIGNMENT_LEADING),
                None => l.texto(crate::i18n::tr("Revisa la fecha en la configuración."), M, y, ancho, 24.0, 12.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING),
            }
        }
        _ => {}
    }
    if incrustado {
        let (abajo, izq) = l.extremos.get();
        MEDIDOS.with(|m| m.borrow_mut().insert(id.to_string(), (abajo, izq.clamp(8.0, M))));
    }
    // Marca de la esquina que se arrastra para cambiar el tamaño.
    if !incrustado && !suelto && (tiene(id) || id.starts_with("app:")) {
        for (x, y) in [(8.0, 8.0), (12.5, 8.0), (8.0, 12.5)] {
            l.circulo(w / d - x, h / d - y, 1.0, blanco(0.3));
        }
    }
    // Desplegable fijado: un punto de acento arriba a la derecha.
    if !suelto && FIJADO.load(std::sync::atomic::Ordering::Relaxed) {
        l.circulo(w / d - 9.0, 9.0, 3.0, verde());
    }
    unsafe {
        if pegado {
            if entrada < 0.999 {
                dc.PopLayer();
            }
            dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        } else if entrada < 0.999 {
            if app.cfg.animacion.apertura == "desplegar" {
                dc.PopAxisAlignedClip();
            }
            dc.PopLayer();
            dc.SetTransform(&windows::Foundation::Numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        }
        let _ = dc.EndDraw(None, None);
    }
    // Las zonas se calcularon dentro del cuerpo; en la ventana estan corridas por la oreja izquierda.
    if oreja > 0.0 {
        for z in zonas.iter_mut() {
            z.1.left += oreja;
            z.1.right += oreja;
        }
    }
    zonas
}

fn alto_internet(app: &App) -> f32 {
    let r = &app.sis.red;
    let ra = app.radios.leer();
    let mut h = M + 56.0 + 142.0;
    if r.hay_wifi || ra.hay_wifi {
        h += 44.0;
        if ra.wifi || r.wifi.is_some() {
            h += 24.0 + 44.0 * r.redes.len().max(1) as f32;
        }
    }
    h + 4.0 + 32.0 + M
}

const FILA: f32 = 36.0;

const ANCHO_MENU: f32 = 250.0;

/// Radio de las orejas: las curvas concavas que unen el panel con la barra.
pub const OREJA: f32 = 14.0;

/// El panel `id` sale pegado a la barra (apertura fluida). El menu del clic derecho, el panel
/// de la flecha y el aviso de alarma siguen siendo sueltos.
pub fn es_pegado(app: &App, id: &str) -> bool {
    // Solo con barra completa: con capsulas o pastillas no hay barra continua donde pegarse,
    // y el panel sale como una gota suelta.
    app.cfg.animacion.apertura == "fluido"
        && !matches!(id, "menu" | "flecha" | "aviso")
        && crate::tema::por_id(&app.cfg.barra.estilo).modulo == crate::tema::Modulo::Barra
        // Con vidrio, Windows desenfoca la ventana entera sin respetar la forma pegada y quedaba
        // una segunda caja borrosa alrededor del panel: ahi el panel va suelto y redondeado.
        && !crate::tema::por_id(&app.cfg.barra.estilo).desenfoque
}

/// Color de la barra, el mismo con que se pinta, para que panel y barra no tengan costura.
pub fn color_barra(app: &App) -> D2D1_COLOR_F {
    let tm = crate::tema::por_id(&app.cfg.barra.estilo);
    let b = &app.cfg.barra;
    let (r, g, bl, op) = if crate::tema::colores_propios(tm.id) {
        let (r, g, bl) = crate::config::color(&b.color);
        (r, g, bl, b.opacidad.clamp(0.0, 1.0))
    } else {
        (tm.barra.r, tm.barra.g, tm.barra.b, tm.barra.a)
    };
    // El panel pegado usa la transparencia de la barra tal cual: son una sola pieza.
    if tm.refinado { rgba(r, g, bl, op) } else { rgba(r * op, g * op, bl * op, op) }
}

/// Forma del panel pegado en el avance `k` (0 a 1): (izquierda del cuerpo, ancho, alto, radio
/// de las orejas, radio de las esquinas de abajo). Todo dentro del ancho `w` del cuerpo.
/// El alto va adelante y el ancho lo sigue, como un liquido que cae y despues se abre.
pub fn forma_pegada(w: f32, h: f32, d: f32, rad: f32, k: f32) -> (f32, f32, f32, f32, f32) {
    let k = k.clamp(0.0, 1.0);
    let eh = (k * 1.15).min(1.0);
    let eh = 1.0 - (1.0 - eh).powi(3);
    let ew = k * k * (3.0 - 2.0 * k);
    let w0 = (w * 0.3).clamp(40.0 * d, 120.0 * d);
    let wb = w0 + (w - w0) * ew;
    let hb = (h * eh).max(1.0);
    let x0 = (w - wb) / 2.0;
    let r = (OREJA * d).min(hb * 0.5);
    let rb = rad.min(hb * 0.5).min(wb * 0.5);
    (x0, wb, hb, r, rb)
}

/// Geometria del panel pegado: cuerpo con esquinas redondeadas abajo, borde de arriba recto
/// contra la barra, y una curva concava a cada lado que lo une con ella.
pub fn geometria_pegada(dc: &ID2D1DeviceContext, oreja: f32, (x0, wb, hb, r, rb): (f32, f32, f32, f32, f32)) -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
    use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
    use windows::Win32::Graphics::Direct2D::{D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE};
    unsafe {
        let fab = dc.GetFactory().ok()?;
        let geo = fab.CreatePathGeometry().ok()?;
        let s = geo.Open().ok()?;
        let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
        let arco = |x: f32, y: f32, radio: f32, horario: bool| D2D1_ARC_SEGMENT {
            point: p(x, y),
            size: D2D_SIZE_F { width: radio, height: radio },
            rotationAngle: 0.0,
            sweepDirection: if horario { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
            arcSize: D2D1_ARC_SIZE_SMALL,
        };
        let (izq, der) = (oreja + x0, oreja + x0 + wb);
        s.BeginFigure(p(izq - r, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        // Oreja izquierda: baja curvandose hacia adentro hasta el costado del panel.
        s.AddArc(&arco(izq, r, r, true));
        s.AddLine(p(izq, hb - rb));
        s.AddArc(&arco(izq + rb, hb, rb, false));
        s.AddLine(p(der - rb, hb));
        s.AddArc(&arco(der, hb - rb, rb, false));
        s.AddLine(p(der, r));
        // Oreja derecha: sube curvandose hacia afuera hasta el borde de la barra.
        s.AddArc(&arco(der + r, 0.0, r, true));
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close().ok()?;
        Some(geo)
    }
}

/// La misma forma como poligono en pixeles enteros (para recortar el vidrio de Windows).
pub fn poligono_pegado(oreja: f32, (x0, wb, hb, r, rb): (f32, f32, f32, f32, f32)) -> Vec<(i32, i32)> {
    let mut v = Vec::new();
    let (izq, der) = (oreja + x0, oreja + x0 + wb);
    let arco = |v: &mut Vec<(i32, i32)>, cx: f32, cy: f32, radio: f32, a0: f32, a1: f32| {
        for i in 0..=8 {
            let a = a0 + (a1 - a0) * i as f32 / 8.0;
            v.push(((cx + radio * a.cos()).round() as i32, (cy + radio * a.sin()).round() as i32));
        }
    };
    use std::f32::consts::{FRAC_PI_2, PI};
    // Angulos con y hacia abajo: 0 = derecha, PI/2 = abajo.
    arco(&mut v, izq - r, r, r, -FRAC_PI_2, 0.0);
    arco(&mut v, izq + rb, hb - rb, rb, PI, FRAC_PI_2);
    arco(&mut v, der - rb, hb - rb, rb, FRAC_PI_2, 0.0);
    arco(&mut v, der + r, r, r, PI, PI + FRAC_PI_2);
    v
}

/// Texto cortado a `max` caracteres, con puntos suspensivos.
fn recorte(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max - 1).collect::<String>().trim_end())
    }
}
const SEL_FILA: f32 = 48.0;
const SEL_MAX: usize = 14;

/// Todas las ventanas abiertas para el selector: (nombre de la app, ventana).
pub(crate) fn ventanas_selector(app: &App) -> Vec<(String, isize)> {
    app.apps.grupos.iter().flat_map(|g| g.ventanas.iter().map(move |h| (g.nombre.clone(), *h))).collect()
}
const MENU_FILA: f32 = 32.0;
const MENU_SEP: f32 = 11.0;
const MENU_BORDE: f32 = 6.0;

/// Filas del menu del clic derecho: (zona, icono, texto, peligrosa). Zona vacia = separador.
fn filas_menu(app: &App) -> Vec<(&'static str, &'static str, String, bool)> {
    let mut v = vec![
        ("sis:vas7ab", "deslizadores", crate::i18n::tr("Vantel Ajustes").to_string(), false),
        ("sis:tareas", "tareas", crate::i18n::tr("Vantel Monitor").to_string(), false),
        ("sis:desinstalar", "basura", crate::i18n::tr("Desinstalar programas").to_string(), false),
        ("sis:ajustes", "ajustes", crate::i18n::tr("Configuración de Windows").to_string(), false),
        ("", "", String::new(), false),
    ];
    let nm = crate::notificaciones::no_molestar(app.cfg.notificaciones.no_molestar);
    v.push(("nm:alternar", "luna", if nm { crate::i18n::tr("Desactivar No molestar") } else { crate::i18n::tr("Activar No molestar") }.to_string(), false));
    v.push(("mn:lanzador", "cuadricula", crate::i18n::tr("Todas las apps (lanzador)").to_string(), false));
    v.push(("mn:escritorio", "cuadricula", crate::i18n::tr("Nuevo escritorio virtual").to_string(), false));
    if crate::escritorios::estado().nombres.len() > 1 {
        v.push(("mn:cerrar_esc", "cuadricula", crate::i18n::tr("Cerrar este escritorio").to_string(), false));
    }
    v.push(("", "", String::new(), false));
    v.push(("mn:salir", "salir", crate::i18n::tr("Salir de Vantel").to_string(), true));
    v
}

fn alto_menu(app: &App) -> f32 {
    2.0 * MENU_BORDE + filas_menu(app).iter().map(|f| if f.0.is_empty() { MENU_SEP } else { MENU_FILA }).sum::<f32>()
}

fn alto_inicio(app: &App) -> f32 {
    let i = &app.cfg.inicio;
    let suite = crate::menu_inicio::suite_ancladas(i).len();
    let mut h = M + FILA * i.entradas.len() as f32;
    if suite > 0 {
        h += 22.0 + suite.div_ceil(3) as f32 * 86.0 + 6.0;
    }
    if !i.entradas.is_empty() {
        h += 22.0;
    }
    if i.mostrar_sistema {
        h += 12.0 + 22.0 + FILA * if suite < 6 { 2.0 } else { 1.0 };
    }
    if i.mostrar_energia {
        h += 12.0 + 22.0 + FILA * 6.0;
        if app.inicio_apagado {
            h += 84.0;
        }
    }
    h + M - 6.0
}

fn alto_alarmas(app: &App) -> f32 {
    let r = &app.reloj;
    M + 44.0
        + match r.pestana {
            0 => 200.0,
            1 => 170.0 + 22.0 * r.vueltas.len() as f32,
            2 => if r.pomodoro.is_some() { 200.0 } else { 210.0 },
            _ => 134.0 + 50.0 * app.cfg.alarmas.alarmas.len().max(1) as f32,
        }
}

/// Rueda del mouse sobre un selector.
pub fn rueda(app: &mut App, k: &str, dir: i32) {
    ajustar(app, k, dir, true);
}

/// Cambia el valor de un selector. Con la rueda el paso es fino; con los botones, el habitual.
fn ajustar(app: &mut App, k: &str, dir: i32, rueda: bool) {
    let mover = |v: u32, paso: u32, min: u32, max: u32| -> u32 {
        let n = v as i64 + dir as i64 * paso as i64;
        n.clamp(min as i64, max as i64) as u32
    };
    match k {
        "apg" => {
            let p = if rueda { 1 } else if app.ajuste_apagado >= 120 { 15 } else { 5 };
            app.ajuste_apagado = mover(app.ajuste_apagado, p, 1, 24 * 60);
        }
        "tmr" => {
            let p = if rueda || app.reloj.ajuste_tmr < 10 { 1 } else if app.reloj.ajuste_tmr >= 60 { 10 } else { 5 };
            app.reloj.ajuste_tmr = mover(app.reloj.ajuste_tmr, p, 1, 24 * 60);
        }
        "pomt" | "pomd" | "poml" => {
            let a = &mut app.cfg.alarmas;
            let (v, min, max) = match k {
                "pomt" => (&mut a.pomodoro_trabajo, 5, 120),
                "pomd" => (&mut a.pomodoro_descanso, 1, 30),
                _ => (&mut a.pomodoro_descanso_largo, 5, 60),
            };
            *v = mover(*v, if rueda { 1 } else { 5.min(max - min) }, min, max);
            crate::guardar_cfg(app);
        }
        "evd" | "evh" | "evm" | "efh" | "efm" => {
            let Some(b) = app.ev_editor.as_mut().filter(|b| b.editable && b.esperando.is_none()) else { return };
            b.aviso = None;
            if k == "evd" {
                b.fecha = crate::google::mover_fecha(b.fecha, dir);
                return;
            }
            let paso = if k.ends_with('h') { 60 } else if rueda { 1 } else { 5 };
            let mover = |(h, m): (u32, u32)| {
                let n = ((h * 60 + m) as i64 + dir as i64 * paso).rem_euclid(24 * 60) as u32;
                (n / 60, n % 60)
            };
            if k.starts_with("ev") {
                // Al mover el inicio, el termino se corre igual (se conserva la duracion).
                let dur = (b.fin.0 * 60 + b.fin.1) as i64 - (b.inicio.0 * 60 + b.inicio.1) as i64;
                b.inicio = mover(b.inicio);
                if dur > 0 && b.dias_extra == 0 {
                    let f = ((b.inicio.0 * 60 + b.inicio.1) as i64 + dur).min(23 * 60 + 59) as u32;
                    b.fin = (f / 60, f % 60);
                }
            } else {
                b.fin = mover(b.fin);
            }
        }
        "almh" | "almm" => {
            let (h, m) = hora_nueva(app);
            let total = (h * 60 + m) as i64;
            let paso = if k == "almh" { 60 } else { 1 };
            let n = (total + dir as i64 * paso).rem_euclid(24 * 60) as u32;
            app.reloj.ajuste_alarma = Some((n / 60, n % 60));
        }
        _ => {}
    }
}

/// Hora elegida para una alarma nueva; si no se ha tocado, ahora + 5 minutos.
fn hora_nueva(app: &App) -> (u32, u32) {
    app.reloj.ajuste_alarma.unwrap_or_else(|| {
        let t = unsafe { GetLocalTime() };
        let n = (t.wHour as u32 * 60 + t.wMinute as u32 + 5) % (24 * 60);
        (n / 60, n % 60)
    })
}

pub(crate) fn programar_apagado(app: &mut App, m: u32) {
    crate::inicio::apagar_en(m);
    let t = unsafe { GetLocalTime() };
    let total = t.wHour as u32 * 60 + t.wMinute as u32 + m;
    app.apagado_en = Some((std::time::Instant::now() + std::time::Duration::from_secs(m as u64 * 60), format!("{:02}:{:02}", (total / 60) % 24, total % 60)));
    app.inicio_apagado = false;
}

/// "1 h 30 min", "45 min".
fn duracion_min(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, mm) => format!("{mm} min"),
        (h, 0) => format!("{h} h"),
        (h, mm) => format!("{h} h {mm} min"),
    }
}

const PP_FILA: f32 = 50.0;

/// Temperatura grande arriba a la derecha de los paneles de CPU y GPU, con color segun lo caliente.
fn temperatura_panel(l: &Lienzo, y: f32, t: Option<f32>) {
    let ancho = l.w - M * 2.0;
    let Some(t) = t else { return };
    let color = crate::tema::estado(if t < 60.0 { crate::tema::Estado::Bien } else if t < 80.0 { crate::tema::Estado::Aviso } else { crate::tema::Estado::Peligro });
    l.ficha("termometro", &format!("{} °C", t.round()), M + ancho, y + 6.0, color);
}

/// Cifra principal de un panel: numero grande, unidad mas chica pegada y una etiqueta tenue.
fn cifra(l: &Lienzo, y: f32, numero: &str, unidad: &str, etiqueta: &str) {
    // Un porcentaje se pinta con el color de su estado (bien, aviso, alto) del tema; lo demas, en blanco.
    let consumo = l.app.cfg.iconos.modo_color == "consumo";
    let color = match numero.parse::<f32>() {
        Ok(v) if unidad == "%" && consumo => por_consumo(v),
        Ok(_) if unidad == "%" => verde(),
        _ => blanco(1.0),
    };
    if crate::medida::moderna() {
        // La cifra manda: grande, liviana y en la tinta del texto. Con «color segun consumo», en el suyo.
        let color = if unidad == "%" && consumo { color } else { blanco(1.0) };
        let wn = l.fina(numero, M - 2.0, y - 11.0, 46.0, color);
        l.texto(unidad, M + wn + 4.0, y + 8.0, 40.0, 26.0, 17.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
        l.texto(etiqueta, M + wn + 10.0 + l.medir(unidad, 17.0, false), y + 11.0, 170.0, 20.0, 12.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        return;
    }
    let wn = l.medir(numero, 42.0, true);
    l.texto(numero, M - 1.0, y - 11.0, wn + 8.0, 54.0, 42.0, true, color, DWRITE_TEXT_ALIGNMENT_LEADING);
    let wu = l.medir(unidad, 18.0, true);
    l.texto(unidad, M + wn + 2.0, y + 7.0, wu + 6.0, 26.0, 18.0, true, D2D1_COLOR_F { a: 0.75, ..color }, DWRITE_TEXT_ALIGNMENT_LEADING);
    l.texto(etiqueta, M + wn + wu + 12.0, y + 11.0, 160.0, 20.0, 11.5, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
}

/// Nombre legible de una app de sonido: "WhatsApp.Root" pasa a "WhatsApp", "msedgewebview2" a "Edge WebView".
fn nombre_app(n: &str) -> String {
    let base = n.split('.').next().unwrap_or(n).trim();
    match base.to_lowercase().as_str() {
        "msedgewebview2" => "Edge WebView".into(),
        "msedge" => "Microsoft Edge".into(),
        _ => {
            let mut c = base.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// Fuente de los paneles: limpia y legible, independiente de la fuente de la barra.
pub fn fuente_panel(tam: f32) -> &'static str {
    let t = crate::tema::t();
    if tam >= 15.0 { t.fuente_titulo } else { t.fuente }
}

const CAMPO_TAM: f32 = 12.5;
const APP_TARJETA: f32 = 200.0;
const PROC_FILA: f32 = 34.0;
const PQ_FILA: f32 = 48.0;
const PQ_POR: usize = 7;
const PQ_VACIO: f32 = 50.0;

/// Alto del panel de actualizaciones de programas: encabezado, filas de la pagina, paginas y botones.
fn alto_paquetes() -> f32 {
    let n = crate::paquetes::leer(|e| e.lista.len());
    let cuerpo = if n == 0 { PQ_VACIO } else { PQ_FILA * n.min(PQ_POR) as f32 + if n > PQ_POR { 40.0 } else { 0.0 } + 4.0 };
    M + 56.0 + cuerpo + 32.0 + M
}
const TAREA_FILA: f32 = 40.0;
const TAREA_CAMPO: f32 = 36.0;

/// Alto del campo segun su texto: crece con las lineas hasta un maximo y luego se desplaza.
fn alto_campo(app: &App, c: &crate::campo::Campo, ancho: f32) -> f32 {
    let b = &app.cfg.barra;
    let t = if c.texto.is_empty() { "Ag".to_string() } else { c.texto.clone() };
    let alto = text_format(&app.gpu.dwrite, &b.fuente, CAMPO_TAM, false)
        .ok()
        .and_then(|f| unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let w16: Vec<u16> = t.encode_utf16().collect();
            let lay = app.gpu.dwrite.CreateTextLayout(&w16, &f, ancho - 20.0, 100_000.0).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            lay.GetMetrics(&mut m).ok()?;
            Some(m.height)
        })
        .unwrap_or(18.0);
    (alto + 16.0).clamp(60.0, 190.0)
}

fn alto_notas(app: &App) -> f32 {
    let h = &app.notas;
    let ancho = 380.0 - 2.0 * M;
    let mut alto = M + 56.0;
    let mut filas = h.visibles().len();
    match app.campo.as_ref().filter(|c| c.destino.panel() == "notas") {
        Some(c) => {
            alto += alto_campo(app, c, ancho) + 8.0 + 38.0 + 26.0;
            if let crate::campo::Destino::Nota(id) = c.destino {
                if h.visibles().iter().any(|i| h.lista[*i].id == id) {
                    filas -= 1;
                }
            }
        }
        None => {
            filas = filas.max(1);
            alto += 32.0;
        }
    }
    alto += PP_FILA * filas as f32 + 4.0;
    if h.paginas() > 1 {
        alto += 40.0;
    }
    alto + M
}

fn alto_tareas(app: &App) -> f32 {
    let h = &app.tareas;
    let agregando = app.campo.as_ref().map(|c| c.destino == crate::campo::Destino::NuevaTarea).unwrap_or(false);
    let mut alto = M + 56.0;
    if agregando {
        alto += TAREA_CAMPO + 6.0 + 24.0;
    }
    let filas = h.visibles().len();
    alto += TAREA_FILA * (if filas == 0 && !agregando { 1 } else { filas }) as f32 + 4.0;
    if h.paginas() > 1 {
        alto += 40.0;
    }
    if !agregando || h.hay_hechas() {
        alto += 32.0;
    }
    alto + M
}

const ES_FILA: f32 = 50.0;
const ES_POR_PAGINA: usize = 7;

fn paginas_estante(n: usize) -> usize {
    n.div_ceil(ES_POR_PAGINA).max(1)
}

fn alto_estante() -> f32 {
    let n = crate::estante::cantidad();
    let filas = if n == 0 { 2.0 } else { (n - crate::estante::pagina().min(paginas_estante(n) - 1) * ES_POR_PAGINA).min(ES_POR_PAGINA) as f32 };
    let mut alto = M + 56.0 + ES_FILA * filas + 4.0;
    if paginas_estante(n) > 1 {
        alto += 40.0;
    }
    if n > 0 {
        alto += 32.0;
    }
    alto + M
}

fn alto_portapapeles(app: &App) -> f32 {
    let h = &app.portapapeles;
    let filas = h.visibles().len().max(1) as f32;
    let mut alto = M + 56.0 + PP_FILA * filas + 4.0;
    if h.paginas() > 1 {
        alto += 40.0;
    }
    if !h.lista.is_empty() {
        alto += 32.0;
    }
    alto + M
}

fn planes_visibles(app: &App) -> Vec<(usize, &sistema::Plan)> {
    let filtro = &app.cfg.energia.planes;
    app.sis.d.planes.iter().enumerate().filter(|(_, p)| filtro.is_empty() || filtro.contains(&p.nombre)).collect()
}


fn bisiesto(a: i32) -> bool {
    (a % 4 == 0 && a % 100 != 0) || a % 400 == 0
}

fn dias_mes(a: i32, m: i32) -> i32 {
    [31, if bisiesto(a) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(m - 1) as usize]
}

/// Dia de la semana con lunes = 0.
fn dia_semana(a: i32, m: i32, d: i32) -> i32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { a - 1 } else { a };
    let dom0 = (y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + d) % 7;
    (dom0 + 6) % 7
}

/// Dia elegido en el calendario (por defecto hoy, o el 1 si se mira otro mes).
pub fn dia_elegido(app: &App) -> (i32, i32, i32) {
    let hoy = unsafe { GetLocalTime() };
    let total = hoy.wYear as i32 * 12 + (hoy.wMonth as i32 - 1) + app.cal_offset;
    let (a, m) = (total / 12, total % 12 + 1);
    match app.cal_dia {
        Some((da, dm, dd)) if da == a && dm == m => (a, m, dd),
        _ if app.cal_offset == 0 => (a, m, hoy.wDay as i32),
        _ => (a, m, 1),
    }
}

const CAL_EV_FILA: f32 = 54.0;
const CAL_FILA: f32 = 44.0;
const CAL_EV_MAX: usize = 6;

/// Alto del bloque de eventos bajo el calendario (debe calzar con `calendario`).
fn alto_eventos(app: &App) -> f32 {
    let st = app.google.estado.lock();
    let Ok(st) = st else { return 0.0 };
    let mut h = 10.0;
    if !st.conectado {
        h += 30.0 + if st.cargando { 0.0 } else { 36.0 };
    } else if let Some(b) = app.ev_editor.as_ref() {
        h += alto_editor(b);
    } else {
        let (a, m, d) = dia_elegido(app);
        let f = format!("{a}-{m:02}-{d:02}");
        let n = st.eventos.iter().filter(|e| e.fecha == f).count().min(CAL_EV_MAX);
        h += 30.0 + CAL_EV_FILA * n.max(1) as f32 + 4.0 + 36.0;
    }
    if st.error.is_some() {
        h += 58.0;
    }
    h
}

const ED_CAB: f32 = 30.0;
const ED_AVISO: f32 = 60.0;
const ED_CAMPO: f32 = 48.0;
const ED_FILA: f32 = 40.0;
const ED_BOTONES: f32 = 34.0;

fn alto_reloj(app: &App) -> f32 {
    let hoy = unsafe { GetLocalTime() };
    let total = hoy.wYear as i32 * 12 + (hoy.wMonth as i32 - 1) + app.cal_offset;
    let (a, m) = (total / 12, total % 12 + 1);
    let filas = (dia_semana(a, m, 1) + dias_mes(a, m) + 6) / 7;
    M + 66.0 + 38.0 + (filas - 1) as f32 * CAL_FILA + 24.0 + alto_notis(app) + alto_eventos(app) + M
}

/// Notificaciones que se ven en el panel del reloj (las mas nuevas).
const NOTI_MAX: usize = 3;
const NOTI_FILA: f32 = 52.0;

/// Alto de la seccion de notificaciones del panel del reloj.
fn alto_notis(app: &App) -> f32 {
    let c = &app.cfg.notificaciones;
    let mut h = 10.0 + 30.0;
    if crate::notificaciones::no_molestar(c.no_molestar) {
        h += 20.0;
    }
    if c.en_reloj {
        let n = crate::notificaciones::lista().len();
        h += if n == 0 { 26.0 } else { NOTI_FILA * n.min(NOTI_MAX) as f32 + 34.0 };
    }
    h + 6.0
}

/// Interruptor de encendido (pista y perilla) segun la superficie del tema.
fn interruptor(l: &Lienzo, x: f32, y: f32, on: bool, hv: f32) {
    use crate::tema::Superficie;
    let tm = crate::tema::t();
    let (w, h) = (40.0, 22.0);
    match tm.superficie {
        Superficie::Bisel => {
            // Casilla de Windows 98.
            l.caja(x + w - 16.0, y + 3.0, 16.0, 16.0, 0.0, rgba(1.0, 1.0, 1.0, 1.0));
            l.bisel(x + w - 16.0, y + 3.0, 16.0, 16.0, true);
            if on {
                l.texto("✓", x + w - 16.0, y + 1.0, 16.0, 18.0, 12.0, true, rgba(0.0, 0.0, 0.0, 1.0), DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
        Superficie::Bruta => {
            l.bloque(x, y, w, h, 11.0, if on { verde() } else { rgba(1.0, 1.0, 1.0, 1.0) }, 2.0 - hv);
            let kx = if on { x + w - 18.0 } else { x + 4.0 };
            l.caja(kx, y + 4.0, 14.0, 14.0, 7.0, blanco(1.0));
        }
        _ => {
            let pista = if on { verde() } else { blanco(0.16 + 0.06 * hv) };
            l.caja(x, y, w, h, 11.0, pista);
            let kx = if on { x + w - 11.0 } else { x + 11.0 };
            let perilla = if tm.claro && !on { tm.panel_arriba } else { rgba(1.0, 1.0, 1.0, 1.0) };
            l.circulo(kx, y + 11.0 + 0.6, 9.0, rgba(0.0, 0.0, 0.0, 0.18));
            l.circulo(kx, y + 11.0, 9.0, perilla);
        }
    }
}

/// Seccion de notificaciones del panel del reloj: "No molestar" y las ultimas que llegaron.
fn notis_reloj(l: &Lienzo, app: &App, hover: Option<&str>, zonas: &mut Vec<(String, D2D_RECT_F)>, y0: f32) -> f32 {
    let c = &app.cfg.notificaciones;
    let ancho = l.w - M * 2.0;
    let mut y = y0 + 4.0;
    let nm = crate::notificaciones::no_molestar(c.no_molestar);
    l.icono(if nm { "luna" } else { "campana" }, M, y + 4.0, 15.0, if nm { verde() } else { blanco(0.8) });
    l.texto(&crate::tema::titulo(crate::i18n::tr("Notificaciones")), M + 24.0, y + 1.0, ancho - 160.0, 22.0, 12.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
    // "No molestar" con su interruptor a la derecha (toda la fila es clicable).
    let k = "nm:alternar";
    let hv = if hover == Some(k) { 1.0 } else { 0.0 };
    l.texto(crate::i18n::tr("No molestar"), M, y + 1.0, ancho - 50.0, 22.0, 12.0, false, blanco(0.75), DWRITE_TEXT_ALIGNMENT_TRAILING);
    interruptor(l, M + ancho - 40.0, y, nm, hv);
    zonas.push((k.to_string(), l.zona(M + ancho - 150.0, y - 3.0, 150.0, 28.0)));
    y += 30.0;
    if nm {
        l.texto(crate::i18n::tr("Las notificaciones llegan en silencio."), M, y - 2.0, ancho, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
        y += 20.0;
    }
    if c.en_reloj {
        let lista = crate::notificaciones::lista();
        if lista.is_empty() {
            let t = if crate::notificaciones::sin_acceso() { crate::i18n::tr("Windows no dejó leer las notificaciones.") } else { crate::i18n::tr("Sin notificaciones.") };
            l.texto(t, M, y + 2.0, ancho, 20.0, 11.5, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_LEADING);
            y += 26.0;
        }
        let (desde, visibles) = crate::notificaciones::pagina(NOTI_MAX);
        for n in &visibles {
            let ka = format!("noti:abrir:{}", n.id);
            let kb = format!("noti:borrar:{}", n.id);
            let fh = NOTI_FILA - 6.0;
            let sobre = hover == Some(ka.as_str()) || hover == Some(kb.as_str());
            l.relleno_inactivo(M, y, ancho, fh, 10.0, if sobre { 0.6 } else { 0.0 });
            let cab = format!("{} · {}", n.app, crate::notificaciones::hace(n.llegada));
            l.texto(&cab, M + 12.0, y + 5.0, ancho - 50.0, 16.0, 10.5, false, blanco(0.55), DWRITE_TEXT_ALIGNMENT_LEADING);
            let cuerpo = if n.cuerpo.is_empty() { n.titulo.clone() } else { format!("{} — {}", n.titulo, n.cuerpo) };
            l.texto(&cuerpo, M + 12.0, y + 21.0, ancho - 50.0, 20.0, 12.0, true, blanco(0.92), DWRITE_TEXT_ALIGNMENT_LEADING);
            zonas.push((ka, l.zona(M, y, ancho - 34.0, fh)));
            let bx = M + ancho - 30.0;
            if hover == Some(kb.as_str()) {
                l.caja(bx, y + (fh - 24.0) / 2.0, 24.0, 24.0, 7.0, blanco(0.1));
            }
            l.texto("✕", bx, y + (fh - 20.0) / 2.0, 24.0, 20.0, 10.0, true, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
            zonas.push((kb, l.zona(bx - 4.0, y, 34.0, fh)));
            y += NOTI_FILA;
        }
        if !lista.is_empty() {
            let resto = lista.len().saturating_sub(NOTI_MAX);
            let t = if resto > 0 { format!("{}  ·  {}–{} / {}", crate::i18n::tr("Borrar todas"), desde + 1, desde + visibles.len(), lista.len()) } else { crate::i18n::tr("Borrar todas").to_string() };
            l.boton("noti:todas", &t, M, y, ancho, false, hover, zonas);
            y += 34.0;
        }
    }
    l.caja(M, y + 2.0, ancho, 1.0, 0.0, blanco(0.08));
    y + 12.0
}

fn calendario(l: &Lienzo, app: &App, hover: Option<&str>, zonas: &mut Vec<(String, D2D_RECT_F)>) {
    let offset = app.cal_offset;
    let hoy = unsafe { GetLocalTime() };
    let (ha, hm, hd) = (hoy.wYear as i32, hoy.wMonth as i32, hoy.wDay as i32);
    let total = ha * 12 + (hm - 1) + offset;
    let (a, m) = (total / 12, total % 12 + 1);
    let ancho = l.w - M * 2.0;
    let (_, _, sel) = dia_elegido(app);
    app.google.ver_mes(a, m);
    let st = app.google.estado.lock().ok();
    let fechas: Vec<String> = st.as_ref().map(|s| s.eventos.iter().map(|e| e.fecha.clone()).collect()).unwrap_or_default();

    if crate::medida::moderna() {
        // El numero del dia elegido, grande; al lado, que dia es y de que mes.
        let (n, sem) = (sel.max(1), dia_semana(a, m, sel.max(1)) as usize);
        let wn = l.fina(&n.to_string(), M - 3.0, M - 14.0, 56.0, blanco(1.0));
        let x = M + wn + 10.0;
        let dia = crate::i18n::dia_largo(sem);
        let dia = dia.chars().next().map(|c| c.to_uppercase().collect::<String>() + &dia[c.len_utf8()..]).unwrap_or_default();
        l.texto(&dia, x, M + 1.0, ancho - wn - 160.0, 24.0, 16.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        l.texto(&crate::i18n::mes_anio((m - 1) as usize, a), x, M + 23.0, ancho - wn - 160.0, 22.0, 13.0, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
    } else {
        l.texto(&crate::i18n::fecha_larga(dia_semana(ha, hm, hd) as usize, hd as u32, (hm - 1) as usize, ha), M, M - 4.0, ancho, 24.0, 13.0, true, verde(), DWRITE_TEXT_ALIGNMENT_LEADING);
        l.texto(&crate::i18n::mes_anio((m - 1) as usize, a), M, M + 18.0, ancho - 150.0, 34.0, 21.0, true, blanco(1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
    if offset != 0 {
        let x = l.w - M - 76.0 - 68.0;
        l.caja(x, M + 20.0, 60.0, 30.0, 9.0, if hover == Some("cal:hoy") { crate::tema::acento_a(0.35) } else { crate::tema::acento_a(0.18) });
        l.texto(crate::i18n::tr("Hoy"), x, M + 23.0, 60.0, 24.0, 12.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        zonas.push(("cal:hoy".into(), l.zona(x, M + 20.0, 60.0, 30.0)));
    }
    for (k, flecha, x) in [("cal:prev", "‹", l.w - M - 76.0), ("cal:next", "›", l.w - M - 36.0)] {
        l.caja(x, M + 18.0, 34.0, 34.0, 10.0, blanco(if hover == Some(k) { 0.14 } else { 0.06 }));
        l.texto(flecha, x, M + 16.0, 34.0, 32.0, 24.0, false, blanco(0.9), DWRITE_TEXT_ALIGNMENT_CENTER);
        zonas.push((k.to_string(), l.zona(x, M + 18.0, 34.0, 34.0)));
    }
    let celda = ancho / 7.0;
    let y0 = M + 66.0;
    for (i, n) in (0..7).map(crate::i18n::dia_min).enumerate() {
        l.texto(n, M + i as f32 * celda, y0, celda, 20.0, 12.0, true, blanco(0.45), DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    let primero = dia_semana(a, m, 1);
    let n = dias_mes(a, m);
    for dia in 1..=n {
        let pos = primero + dia - 1;
        let (col, fila) = (pos % 7, pos / 7);
        let cx = M + col as f32 * celda + celda / 2.0;
        let cy = y0 + 38.0 + fila as f32 * CAL_FILA;
        let es_hoy = a == ha && m == hm && dia == hd;
        let k = format!("cal:dia:{dia}");
        if es_hoy {
            l.circulo(cx, cy, 19.0, verde());
        } else if dia == sel {
            l.circulo(cx, cy, 19.0, crate::tema::acento_a(0.25));
        } else {
            let hv = l.hv(&k, hover);
            if hv > 0.01 {
                l.circulo(cx, cy, 19.0, blanco(0.08 * hv));
            }
        }
        let finde = col >= 5;
        let color = if es_hoy { crate::tema::sobre_acento() } else if finde { blanco(0.5) } else { blanco(0.88) };
        l.texto(&dia.to_string(), cx - celda / 2.0, cy - 13.0, celda, 26.0, 15.0, es_hoy || dia == sel, color, DWRITE_TEXT_ALIGNMENT_CENTER);
        if fechas.iter().any(|f| *f == format!("{a}-{m:02}-{dia:02}")) {
            l.circulo(cx, cy + 13.5, 2.6, if es_hoy { crate::tema::sobre_acento() } else { verde() });
        }
        zonas.push((k, l.zona(cx - celda / 2.0, cy - CAL_FILA / 2.0, celda, CAL_FILA)));
    }
    let filas = (primero + n + 6) / 7;
    let mut y = y0 + 38.0 + (filas - 1) as f32 * CAL_FILA + 24.0 + 10.0;
    l.caja(M, y - 6.0, ancho, 1.0, 0.0, blanco(0.08));
    y = notis_reloj(l, app, hover, zonas, y);

    let Some(st) = st else { return };
    if !st.conectado {
        let t = if st.cargando {
            crate::i18n::tr("Termina de iniciar sesión en el navegador…")
        } else {
            crate::i18n::tr("Conecta tu Google para ver, crear y editar eventos.")
        };
        l.texto(t, M, y, ancho, 22.0, 12.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
        y += 30.0;
        if !st.cargando {
            l.boton("g:login", crate::i18n::tr("Conectar con Google"), M, y, ancho, true, hover, zonas);
            y += 36.0;
        }
    } else if let Some(b) = app.ev_editor.as_ref() {
        y = editor_evento(l, app, b, st.guardando, hover, zonas, y);
    } else {
        let f = format!("{a}-{m:02}-{sel:02}");
        let titulo = if a == ha && m == hm && sel == hd { crate::i18n::tr("Hoy").to_string() } else { format!("{} {}", nombre_dia(&f), crate::i18n::dia_mes(sel as u32, (m - 1) as usize)) };
        l.texto(&titulo, M, y, ancho - 30.0, 22.0, 14.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
        if st.cargando || st.guardando {
            l.texto("…", M + ancho - 30.0, y, 30.0, 22.0, 14.0, true, verde(), DWRITE_TEXT_ALIGNMENT_TRAILING);
        }
        y += 30.0;
        let del_dia: Vec<&crate::google::Evento> = st.eventos.iter().filter(|e| e.fecha == f).take(CAL_EV_MAX).collect();
        if del_dia.is_empty() {
            l.caja(M, y, ancho, CAL_EV_FILA - 6.0, 10.0, blanco(0.03));
            l.texto(crate::i18n::tr("Sin eventos este día."), M, y + 12.0, ancho, 20.0, 12.5, false, blanco(0.45), DWRITE_TEXT_ALIGNMENT_CENTER);
            y += CAL_EV_FILA;
        }
        for e in del_dia {
            let (ka, kb) = (format!("ev:abrir:{}", e.id), format!("ev:borrar:{}", e.id));
            let conf = app.ev_confirmar.as_deref() == Some(e.id.as_str());
            let sobre = hover == Some(ka.as_str()) || hover == Some(kb.as_str());
            let fh = CAL_EV_FILA - 6.0;
            if conf {
                l.caja(M, y, ancho, fh, 10.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.2));
            } else {
                l.relleno_inactivo(M, y, ancho, fh, 10.0, if sobre { 0.7 } else { 0.0 });
            }
            l.caja(M + 6.0, y + 8.0, 4.0, fh - 16.0, 2.0, if e.editable { verde() } else { blanco(0.35) });
            let (ini, fin) = match (&e.hora, &e.fin_hora) {
                (Some(h), Some(fh)) => (h.clone(), fh.clone()),
                (Some(h), None) => (h.clone(), String::new()),
                _ => (crate::i18n::tr("Todo el día").to_string(), String::new()),
            };
            l.texto(&ini, M + 18.0, y + 6.0, 80.0, 20.0, 12.5, true, verde(), DWRITE_TEXT_ALIGNMENT_LEADING);
            if !fin.is_empty() {
                l.texto(&fin, M + 18.0, y + 25.0, 80.0, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            let tx = M + 100.0;
            let tw = ancho - 100.0 - 36.0;
            let titulo = if conf { crate::i18n::tr("Clic en ✕ otra vez para borrar").to_string() } else { e.titulo.clone() };
            l.texto(&titulo, tx, y + 6.0, tw, 20.0, 13.5, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
            let sub = if !e.editable { crate::i18n::tr("Solo lectura").to_string() } else if !e.lugar.is_empty() { e.lugar.clone() } else { crate::i18n::tr("Toca para ver o editar").to_string() };
            l.texto(&sub, tx, y + 25.0, tw, 18.0, 11.0, false, blanco(0.5), DWRITE_TEXT_ALIGNMENT_LEADING);
            if e.editable && !st.guardando {
                let bx = M + ancho - 32.0;
                if hover == Some(kb.as_str()) || conf {
                    l.caja(bx, y + (fh - 26.0) / 2.0, 26.0, 26.0, 8.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.6));
                }
                if sobre || conf {
                    l.texto("✕", bx, y + (fh - 20.0) / 2.0, 26.0, 20.0, 11.0, true, blanco(0.8), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                zonas.push((kb, l.zona(bx - 2.0, y, 32.0, fh)));
            }
            if !st.guardando {
                zonas.push((ka, l.zona(M, y, ancho, fh)));
            }
            y += CAL_EV_FILA;
        }
        y += 4.0;
        if !st.guardando {
            l.boton("ev:nuevo", crate::i18n::tr("Agregar evento"), M, y, ancho, true, hover, zonas);
        }
        y += 36.0;
    }
    if let Some(err) = &st.error {
        l.caja(M, y + 6.0, ancho, 46.0, 10.0, crate::tema::estado_a(crate::tema::Estado::Peligro, 0.16));
        l.texto(err, M + 12.0, y + 10.0, ancho - 24.0, 40.0, 11.5, false, crate::tema::estado_a(crate::tema::Estado::Peligro, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
    }
}

/// Alto del editor de eventos (debe calzar con `editor_evento`).
fn alto_editor(b: &crate::google::Borrador) -> f32 {
    let mut h = ED_CAB + 3.0 * ED_CAMPO + 2.0 * ED_FILA + ED_BOTONES;
    if !b.editable {
        h += ED_AVISO;
    }
    if !b.todo_dia {
        h += 2.0 * ED_FILA;
    }
    if b.aviso.is_some() {
        h += 26.0;
    }
    h
}

/// Editor de un evento: nuevo, existente o solo lectura.
fn editor_evento(l: &Lienzo, app: &App, b: &crate::google::Borrador, guardando: bool, hover: Option<&str>, zonas: &mut Vec<(String, D2D_RECT_F)>, mut y: f32) -> f32 {
    use crate::campo::Destino;
    let ancho = l.w - M * 2.0;
    let activo = b.editable && b.esperando.is_none() && !guardando;
    let cab = if b.id.is_none() { crate::i18n::tr("Nuevo evento") } else if b.editable { crate::i18n::tr("Editar evento") } else { crate::i18n::tr("Detalle del evento") };
    l.texto(cab, M, y, ancho, 22.0, 14.0, true, blanco(0.95), DWRITE_TEXT_ALIGNMENT_LEADING);
    y += ED_CAB;
    if !b.editable {
        l.caja(M, y, ancho, ED_AVISO - 8.0, 10.0, crate::tema::estado_a(crate::tema::Estado::Aviso, 0.16));
        l.texto(crate::i18n::tr("Solo lectura: este evento es de un calendario u organizador donde no puedes hacer cambios."), M + 12.0, y + 5.0, ancho - 24.0, ED_AVISO - 16.0, 11.5, false, crate::tema::estado_a(crate::tema::Estado::Aviso, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        y += ED_AVISO;
    }
    // Campos de texto: el que se esta escribiendo se dibuja como campo; los demas, como caja con su valor.
    let campo_txt = |dest: Destino, clave: &str, valor: &str, pista: &str, y: f32, zonas: &mut Vec<(String, D2D_RECT_F)>| {
        let h = ED_CAMPO - 8.0;
        match app.campo.as_ref().filter(|c| c.destino == dest) {
            Some(c) => {
                l.campo(c, M, y, ancho, h, pista);
                zonas.push(("campo".into(), l.zona(M, y, ancho, h)));
            }
            None => {
                let k = format!("ev:f:{clave}");
                l.relleno_inactivo(M, y, ancho, h, 9.0, if activo && hover == Some(k.as_str()) { 0.6 } else { 0.0 });
                let (t, c) = if valor.is_empty() { (pista, blanco(0.35)) } else { (valor, blanco(if activo { 0.95 } else { 0.7 })) };
                l.texto(t, M + 13.0, y + 8.0, ancho - 26.0, 20.0, CAMPO_TAM, false, c, DWRITE_TEXT_ALIGNMENT_LEADING);
                if activo {
                    zonas.push((k, l.zona(M, y, ancho, h)));
                }
            }
        }
    };
    campo_txt(Destino::EvTitulo, "titulo", &b.titulo, crate::i18n::tr("Nombre del evento"), y, zonas);
    y += ED_CAMPO;
    // Selector: con botones si se puede editar; si no, solo el valor.
    let selector = |k: &str, valor: &str, x: f32, y: f32, w: f32, zonas: &mut Vec<(String, D2D_RECT_F)>| {
        if activo {
            l.paso(k, valor, x, y, w, hover, zonas);
        } else {
            l.relleno_inactivo(x, y, w, 32.0, 9.0, 0.0);
            l.texto(valor, x, y + 5.0, w, 22.0, 13.0, true, blanco(0.7), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    };
    let (fa, fm, fd) = b.fecha;
    let fecha = format!("{} {}", nombre_dia(&format!("{fa}-{fm:02}-{fd:02}")), crate::i18n::dia_mes(fd as u32, (fm - 1) as usize));
    let fecha = if b.dias_extra > 0 { crate::i18n::fmt("{} (+{} días)", &[&fecha, &b.dias_extra]) } else { fecha };
    selector("evd", &fecha, M, y, ancho, zonas);
    y += ED_FILA;
    l.texto(crate::i18n::tr("Todo el día"), M, y + 5.0, ancho - 60.0, 22.0, 13.0, false, blanco(0.85), DWRITE_TEXT_ALIGNMENT_LEADING);
    interruptor(l, M + ancho - 44.0, y + 5.0, b.todo_dia, if activo { l.hv("ev:todo", hover) } else { 0.0 });
    if activo {
        zonas.push(("ev:todo".into(), l.zona(M, y, ancho, 32.0)));
    }
    y += ED_FILA;
    if !b.todo_dia {
        let et = 70.0;
        let sw = (ancho - et - 14.0) / 2.0;
        for (nombre, (h, mi), kh, km) in [(crate::i18n::tr("Inicio"), b.inicio, "evh", "evm"), (crate::i18n::tr("Término"), b.fin, "efh", "efm")] {
            l.texto(nombre, M, y + 6.0, et, 20.0, 12.5, false, blanco(0.6), DWRITE_TEXT_ALIGNMENT_LEADING);
            selector(kh, &format!("{h:02} h"), M + et, y, sw, zonas);
            l.texto(":", M + et + sw, y + 3.0, 14.0, 26.0, 16.0, true, blanco(0.6), DWRITE_TEXT_ALIGNMENT_CENTER);
            selector(km, &format!("{mi:02} min"), M + et + sw + 14.0, y, sw, zonas);
            y += ED_FILA;
        }
    }
    campo_txt(Destino::EvLugar, "lugar", &b.lugar, crate::i18n::tr("Lugar (opcional)"), y, zonas);
    y += ED_CAMPO;
    campo_txt(Destino::EvNota, "nota", &b.descripcion, crate::i18n::tr("Descripción (opcional)"), y, zonas);
    y += ED_CAMPO;
    if let Some(av) = &b.aviso {
        l.texto(av, M, y, ancho, 20.0, 11.5, true, crate::tema::estado_a(crate::tema::Estado::Aviso, 1.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        y += 26.0;
    }
    if b.esperando.is_some() || guardando {
        l.relleno_inactivo(M, y, ancho, 32.0, 9.0, 0.0);
        l.texto(crate::i18n::tr("Guardando en Google…"), M, y + 5.0, ancho, 22.0, 12.5, true, verde(), DWRITE_TEXT_ALIGNMENT_CENTER);
    } else if !b.editable {
        l.boton("ev:cancelar", crate::i18n::tr("Cerrar"), M, y, ancho, false, hover, zonas);
    } else {
        let id = b.id.clone().unwrap_or_default();
        let conf = !id.is_empty() && app.ev_confirmar.as_deref() == Some(id.as_str());
        let n = if b.id.is_some() { 3.0 } else { 2.0 };
        let bw = (ancho - 8.0 * (n - 1.0)) / n;
        l.boton("ev:cancelar", crate::i18n::tr("Cancelar"), M, y, bw, false, hover, zonas);
        let mut x = M + bw + 8.0;
        if b.id.is_some() {
            l.boton("ev:eliminar", if conf { crate::i18n::tr("¿Seguro?") } else { crate::i18n::tr("Borrar") }, x, y, bw, false, hover, zonas);
            x += bw + 8.0;
        }
        l.boton("ev:guardar", crate::i18n::tr("Guardar"), x, y, bw, true, hover, zonas);
    }
    y + ED_BOTONES
}

/// Cierra el editor cuando Google ya respondio el guardado (o lo deja abierto con el error).
pub fn sincronizar_editor(app: &mut App) {
    let Some(n) = app.ev_editor.as_ref().and_then(|b| b.esperando) else { return };
    let Ok((hechos, fallo)) = app.google.estado.lock().map(|e| (e.guardados + e.fallidos, e.ultimo_fallo.clone())) else { return };
    if hechos <= n {
        return;
    }
    use crate::google::Fallo;
    match fallo {
        // Salio bien, o el evento ya no existe, o hay que volver a conectar: el borrador ya no sirve.
        None | Some(Fallo::NoExiste) | Some(Fallo::Sesion) => {
            app.ev_editor = None;
            app.campo = None;
        }
        // Cambiado en otra parte: se cierra para que vea la version nueva que se recargo.
        Some(Fallo::Cambiado) => app.ev_editor = None,
        // Sin red, sin permiso u otro: queda abierto con lo escrito para reintentar.
        Some(_) => {
            if let Some(b) = app.ev_editor.as_mut() {
                b.esperando = None;
            }
        }
    }
    app.ev_confirmar = None;
}

fn nombre_dia(fecha: &str) -> String {
    let mut p = fecha.split('-').filter_map(|x| x.parse::<i32>().ok());
    match (p.next(), p.next(), p.next()) {
        (Some(a), Some(m), Some(d)) => {
            let n = crate::i18n::dia_largo(dia_semana(a, m, d) as usize);
            let mut c = n.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        _ => fecha.to_string(),
    }
}

/// Clic dentro de un desplegable. `frac` es la posicion horizontal (0 a 1) dentro de la zona. Devuelve (repintar, cerrar).
/// Elementos y bytes en la papelera de reciclaje (de todos los discos).
fn papelera_info() -> (i64, i64) {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    if unsafe { SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut info) }.is_ok() {
        (info.i64NumItems, info.i64Size)
    } else {
        (0, 0)
    }
}

fn tamano_legible(b: i64) -> String {
    let b = b.max(0) as f64;
    if b >= 1e9 {
        format!("{} GB", num((b / 1e9) as f32, 1))
    } else if b >= 1e6 {
        format!("{} MB", num((b / 1e6) as f32, 0))
    } else {
        format!("{} KB", num((b / 1e3) as f32, 0))
    }
}

pub fn clic(app: &mut App, zona: &str, frac: f32) -> (bool, bool) {
    match zona {
        "mn:lanzador" => {
            // Se abre despues de cerrar el menu, para que el lanzador quede con el foco.
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(None, crate::WM_ABRIR_LANZADOR, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
            }
            return (false, true);
        }
        "mn:escritorio" => {
            crate::escritorios::crear();
            return (false, true);
        }
        "mn:cerrar_esc" => {
            crate::escritorios::cerrar_actual();
            return (false, true);
        }
        "mn:salir" => {
            unsafe { windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0) };
            return (false, true);
        }
        _ => {}
    }
    if zona == "nm:alternar" {
        let nuevo = !crate::notificaciones::no_molestar(app.cfg.notificaciones.no_molestar);
        app.cfg.notificaciones.no_molestar = crate::notificaciones::fijar_no_molestar(nuevo);
        crate::guardar_cfg(app);
        return (true, false);
    }
    if zona == "noti:todas" {
        crate::notificaciones::borrar_todas();
        return (true, false);
    }
    if let Some(id) = zona.strip_prefix("noti:borrar:").and_then(|x| x.parse::<u32>().ok()) {
        crate::notificaciones::borrar(id);
        return (true, false);
    }
    if let Some(id) = zona.strip_prefix("noti:abrir:").and_then(|x| x.parse::<u32>().ok()) {
        // Abre la app que la envio (si se sabe cual es) y la quita de la lista.
        if let Some(n) = crate::notificaciones::lista().into_iter().find(|n| n.id == id) {
            if !crate::notificaciones::abrir_programa(&n) {
                crate::notificaciones::borrar(id);
            }
        }
        return (false, true);
    }
    if zona == "papelera:abrir" {
        crate::abrir("shell:RecycleBinFolder", "");
        return (false, true);
    }
    if zona == "papelera:vaciar" {
        // Primer clic pide confirmar; el segundo vacia sin otra pregunta de Windows.
        if app.inicio_confirmar.as_deref() == Some("papelera:vaciar") {
            app.inicio_confirmar = None;
            unsafe {
                use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
                let _ = SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
            }
        } else {
            app.inicio_confirmar = Some("papelera:vaciar".into());
        }
        return (true, false);
    }
    if let Some(nombre) = zona.strip_prefix("slider:app:") {
        crate::audio::fijar_app(nombre, (frac * 100.0).round());
        return (true, false);
    }
    if let Some(nombre) = zona.strip_prefix("mudoapp:") {
        crate::audio::silenciar_app(nombre);
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("btdev:").and_then(|x| x.parse::<usize>().ok()) {
        app.bt.alternar(i);
        return (true, false);
    }
    if let Some(r) = zona.strip_prefix("vsx:") {
        let r = r.to_string();
        crate::menu_inicio::desanclar(app, &r);
        return (true, false);
    }
    if let Some(r) = zona.strip_prefix("vst:") {
        crate::menu_inicio::abrir_suite(r);
        return (false, true);
    }
    if zona == "sis:restaurar_suite" {
        crate::menu_inicio::restaurar_suite(app);
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("ini:").and_then(|x| x.parse::<usize>().ok()) {
        if let Some(e) = app.cfg.inicio.entradas.get(i) {
            crate::inicio::abrir(&e.ruta, &app.cfg.inicio.explorador);
        }
        return (false, true);
    }
    if let Some(k) = zona.strip_prefix("pasom:") {
        ajustar(app, k, -1, false);
        return (true, false);
    }
    if let Some(k) = zona.strip_prefix("pasop:") {
        ajustar(app, k, 1, false);
        return (true, false);
    }
    if zona == "apg:elegido" {
        let m = app.ajuste_apagado;
        programar_apagado(app, m);
        return (true, false);
    }
    if let Some(m) = zona.strip_prefix("apg:").and_then(|x| x.parse::<u32>().ok()) {
        programar_apagado(app, m);
        return (true, false);
    }
    if zona == "tmr:iniciar" {
        app.reloj.temporizador = Some(crate::alarmas::Cuenta::nueva(app.reloj.ajuste_tmr as u64 * 60));
        return (true, false);
    }
    if zona == "alm:nueva" {
        let (h, m) = hora_nueva(app);
        app.cfg.alarmas.alarmas.push(crate::config::Alarma { nombre: crate::i18n::tr("Alarma").into(), hora: h, minuto: m, dias: Vec::new(), activa: true });
        app.reloj.ajuste_alarma = None;
        crate::guardar_cfg(app);
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("almdel:").and_then(|x| x.parse::<usize>().ok()) {
        if i < app.cfg.alarmas.alarmas.len() {
            app.cfg.alarmas.alarmas.remove(i);
            app.reloj.alarma_borrada(i);
            crate::guardar_cfg(app);
        }
        return (true, false);
    }
    if let Some(m) = zona.strip_prefix("tmr:min:").and_then(|x| x.parse::<u64>().ok()) {
        match app.reloj.temporizador.as_mut() {
            Some(t) => {
                let extra = std::time::Duration::from_secs(m * 60);
                t.total += extra;
                match t.restante_pausado.as_mut() {
                    Some(r) => *r += extra,
                    None => t.fin = t.fin.map(|f| f + extra),
                }
            }
            None => app.reloj.temporizador = Some(crate::alarmas::Cuenta::nueva(m * 60)),
        }
        return (true, false);
    }
    if zona == "campo" {
        return (false, false);
    }
    if let Some(d) = zona.strip_prefix("cal:dia:").and_then(|x| x.parse::<i32>().ok()) {
        let (a, m, _) = dia_elegido(app);
        app.cal_dia = Some((a, m, d));
        app.ev_confirmar = None;
        return (true, false);
    }
    if zona == "upd:instalar" {
        crate::actualizacion::instalar();
        return (true, false);
    }
    if zona == "upd:despues" {
        crate::actualizacion::marcar_visto();
        return (false, true);
    }
    if zona == "upd:ahora" {
        crate::actualizacion::reiniciar_ya();
        return (true, false);
    }
    if zona == "upd:posponer" {
        crate::actualizacion::posponer();
        return (false, true);
    }
    if zona == "g:cuenta" {
        if let Ok(exe) = std::env::current_exe() {
            crate::abrir(&exe.to_string_lossy(), "--configurar");
        }
        return (true, false);
    }
    if zona == "g:login" {
        let (id, sec) = crate::google::credenciales(&app.cfg.google);
        app.google.login(&id, &sec);
        return (true, false);
    }
    if zona == "ev:nuevo" {
        crate::confirmar_campo(app, false);
        app.ev_editor = Some(crate::google::Borrador::nuevo(dia_elegido(app)));
        app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::EvTitulo, ""));
        app.ev_confirmar = None;
        return (true, false);
    }
    if let Some(id) = zona.strip_prefix("ev:abrir:") {
        crate::confirmar_campo(app, false);
        let ev = app.google.estado.lock().ok().and_then(|e| e.eventos.iter().find(|x| x.id == id).cloned());
        if let Some(ev) = ev {
            app.ev_editor = Some(crate::google::Borrador::desde(&ev));
        }
        app.ev_confirmar = None;
        return (true, false);
    }
    if let Some(f) = zona.strip_prefix("ev:f:") {
        use crate::campo::{Campo, Destino};
        crate::confirmar_campo(app, false);
        if let Some(b) = app.ev_editor.as_ref().filter(|b| b.editable && b.esperando.is_none()) {
            let (d, t) = match f {
                "titulo" => (Destino::EvTitulo, b.titulo.clone()),
                "lugar" => (Destino::EvLugar, b.lugar.clone()),
                _ => (Destino::EvNota, b.descripcion.clone()),
            };
            app.campo = Some(Campo::nuevo(d, &t));
        }
        return (true, false);
    }
    if zona == "ev:todo" {
        if let Some(b) = app.ev_editor.as_mut().filter(|b| b.editable && b.esperando.is_none()) {
            b.todo_dia = !b.todo_dia;
            b.aviso = None;
        }
        return (true, false);
    }
    if zona == "ev:cancelar" {
        app.campo = None;
        app.ev_editor = None;
        app.ev_confirmar = None;
        return (true, false);
    }
    if zona == "ev:guardar" {
        crate::confirmar_campo(app, false);
        if let Some(b) = app.ev_editor.clone().filter(|b| b.editable && b.esperando.is_none()) {
            match b.validar() {
                Err(av) => {
                    if let Some(e) = app.ev_editor.as_mut() {
                        e.aviso = Some(av.to_string());
                    }
                }
                Ok(()) => {
                    let n = app.google.guardar(b);
                    if let Some(e) = app.ev_editor.as_mut() {
                        e.esperando = Some(n);
                    }
                }
            }
        }
        return (true, false);
    }
    if zona == "ev:eliminar" {
        crate::confirmar_campo(app, false);
        let Some(id) = app.ev_editor.as_ref().filter(|b| b.editable && b.esperando.is_none()).and_then(|b| b.id.clone()) else { return (true, false) };
        if app.ev_confirmar.as_deref() == Some(id.as_str()) {
            let n = app.google.borrar(&id);
            if let Some(e) = app.ev_editor.as_mut() {
                e.esperando = Some(n);
            }
            app.ev_confirmar = None;
        } else {
            app.ev_confirmar = Some(id);
        }
        return (true, false);
    }
    if let Some(id) = zona.strip_prefix("ev:borrar:") {
        if app.ev_confirmar.as_deref() == Some(id) {
            app.google.borrar(id);
            app.ev_confirmar = None;
        } else {
            app.ev_confirmar = Some(id.to_string());
        }
        return (true, false);
    }
    if let Some(h) = zona.strip_prefix("ven:ir:").and_then(|x| x.parse::<isize>().ok()) {
        crate::apps::activar(h);
        return (false, true);
    }
    if let Some(h) = zona.strip_prefix("ven:cerrar:").and_then(|x| x.parse::<isize>().ok()) {
        crate::apps::cerrar(h);
        std::thread::sleep(std::time::Duration::from_millis(150));
        app.apps.forzar();
        return (true, false);
    }
    if let Some(r) = zona.strip_prefix("pq:") {
        use crate::paquetes as pq;
        match r {
            "revisar" => pq::revisar_ahora(),
            "todos" => pq::alternar_todos(),
            "actualizar" => pq::actualizar_elegidos(),
            "ant" => pq::pagina(-1, PQ_POR),
            "sig" => pq::pagina(1, PQ_POR),
            _ => {
                if let Some(k) = r.strip_prefix("sel:") {
                    pq::alternar(k);
                } else if let Some(k) = r.strip_prefix("ign:") {
                    if !app.cfg.paquetes.ignorados.iter().any(|x| x == k) {
                        app.cfg.paquetes.ignorados.push(k.to_string());
                    }
                    crate::guardar_cfg(app);
                    pq::configurar(&app.cfg.paquetes, true);
                }
            }
        }
        return (true, false);
    }
    if zona == "pr:cpu" || zona == "pr:ram" {
        app.procesos.ordenar(zona == "pr:ram");
        return (true, false);
    }
    if zona == "pr:taskmgr" {
        crate::abrir_tareas();
        return (false, true);
    }
    if let Some(n) = zona.strip_prefix("pr:fin:") {
        if app.procesos.confirmar.as_deref() == Some(n) {
            let n = n.to_string();
            app.procesos.finalizar(&n);
        } else {
            app.procesos.confirmar = Some(n.to_string());
        }
        return (true, false);
    }
    if zona.starts_with("pr:fila:") {
        app.procesos.confirmar = None;
        return (true, false);
    }
    if zona == "campo:guardar" {
        crate::confirmar_campo(app, false);
        return (true, false);
    }
    if zona == "campo:cancelar" {
        app.campo = None;
        return (true, false);
    }
    if let Some(resto) = zona.strip_prefix("nt:") {
        crate::confirmar_campo(app, false);
        if resto == "app" {
            let a = std::ffi::OsString::from(crate::notas::PREFIJO);
            crate::asociaciones::lanzar("--notas", &[a.as_os_str()]);
            return (false, true);
        }
        let h = &mut app.notas;
        let mut p = resto.split(':');
        match (p.next(), p.next().and_then(|x| x.parse::<usize>().ok())) {
            (Some("abrir"), Some(i)) => {
                if let Some(n) = h.lista.get(i) {
                    app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::Nota(n.id), &n.texto));
                }
            }
            (Some("nueva"), _) => app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::NuevaNota, "")),
            (Some("fijar"), Some(i)) => h.fijar(i),
            (Some("borrar"), Some(i)) => h.borrar(i),
            (Some("ant"), _) => h.pagina = h.pagina.saturating_sub(1),
            (Some("sig"), _) => h.pagina = (h.pagina + 1).min(h.paginas() - 1),
            _ => {}
        }
        return (true, false);
    }
    if let Some(resto) = zona.strip_prefix("td:") {
        crate::confirmar_campo(app, false);
        let h = &mut app.tareas;
        let mut p = resto.split(':');
        match (p.next(), p.next().and_then(|x| x.parse::<usize>().ok())) {
            (Some("editar"), Some(i)) => {
                if let Some(t) = h.lista.get(i) {
                    app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::Tarea(t.id), &t.texto));
                }
            }
            (Some("nueva"), _) => app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::NuevaTarea, "")),
            (Some("marcar"), Some(i)) => h.marcar(i),
            (Some("borrar"), Some(i)) => h.borrar(i),
            (Some("limpiar"), _) => h.limpiar_hechas(),
            (Some("ant"), _) => h.pagina = h.pagina.saturating_sub(1),
            (Some("sig"), _) => h.pagina = (h.pagina + 1).min(h.paginas() - 1),
            _ => {}
        }
        return (true, false);
    }
    if let Some(resto) = zona.strip_prefix("es:") {
        let mut p = resto.split(':');
        match (p.next(), p.next().and_then(|x| x.parse::<usize>().ok())) {
            (Some("abrir"), Some(i)) => {
                crate::estante::abrir(i);
                return (false, true);
            }
            (Some("quitar"), Some(i)) => crate::estante::quitar(i),
            (Some("vaciar"), _) => crate::estante::vaciar(),
            (Some("ant"), _) => crate::estante::fijar_pagina(crate::estante::pagina().saturating_sub(1)),
            (Some("sig"), _) => crate::estante::fijar_pagina((crate::estante::pagina() + 1).min(paginas_estante(crate::estante::cantidad()) - 1)),
            _ => {}
        }
        return (true, false);
    }
    if let Some(resto) = zona.strip_prefix("pp:") {
        let c = app.cfg.portapapeles.clone();
        let h = &mut app.portapapeles;
        let mut p = resto.split(':');
        match (p.next(), p.next().and_then(|x| x.parse::<usize>().ok())) {
            (Some("usar"), Some(i)) => {
                if h.usar(i) {
                    return (false, true);
                }
            }
            (Some("fijar"), Some(i)) => h.fijar(i, &c),
            (Some("borrar"), Some(i)) => h.borrar(i, &c),
            (Some("limpiar"), _) => h.limpiar(&c),
            (Some("ant"), _) => h.pagina = h.pagina.saturating_sub(1),
            (Some("sig"), _) => h.pagina = (h.pagina + 1).min(h.paginas() - 1),
            _ => {}
        }
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("tab:").and_then(|x| x.parse::<u8>().ok()) {
        app.reloj.pestana = i;
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("alm:").and_then(|x| x.parse::<usize>().ok()) {
        if let Some(a) = app.cfg.alarmas.alarmas.get_mut(i) {
            a.activa = !a.activa;
            crate::guardar_cfg(app);
        }
        return (true, false);
    }
    let confirmar = |app: &mut App, k: &str| -> bool {
        if app.inicio_confirmar.as_deref() == Some(k) {
            true
        } else {
            app.inicio_confirmar = Some(k.to_string());
            false
        }
    };
    match zona {
        "sis:ajustes" => {
            crate::abrir("ms-settings:", "");
            return (false, true);
        }
        "sis:tareas" => {
            crate::abrir_tareas();
            return (false, true);
        }
        "sis:desinstalar" => {
            crate::abrir_desinstalador();
            return (false, true);
        }
        "sis:vas7ab" => {
            if let Ok(exe) = std::env::current_exe() {
                crate::abrir(&exe.to_string_lossy(), "--configurar");
            }
            return (false, true);
        }
        "en:bloquear" => {
            crate::inicio::energia(crate::inicio::Energia::Bloquear);
            return (false, true);
        }
        "en:suspender" => {
            crate::inicio::energia(crate::inicio::Energia::Suspender);
            return (false, true);
        }
        "en:sesion" | "en:reiniciar" | "en:apagar" => {
            if !confirmar(app, zona) {
                return (true, false);
            }
            crate::inicio::energia(match zona {
                "en:sesion" => crate::inicio::Energia::CerrarSesion,
                "en:reiniciar" => crate::inicio::Energia::Reiniciar,
                _ => crate::inicio::Energia::Apagar,
            });
            return (false, true);
        }
        "en:temporizador" => {
            if app.apagado_en.take().is_some() {
                crate::inicio::cancelar_apagado();
            } else {
                app.inicio_apagado = !app.inicio_apagado;
            }
            return (true, false);
        }
        "tmr:pausa" => {
            if let Some(t) = app.reloj.temporizador.as_mut() {
                t.alternar();
            }
            return (true, false);
        }
        "tmr:cancelar" => {
            app.reloj.temporizador = None;
            return (true, false);
        }
        "cr:alternar" => {
            app.reloj.crono_alternar();
            return (true, false);
        }
        "cr:vuelta" => {
            app.reloj.vuelta();
            return (true, false);
        }
        "cr:reiniciar" => {
            app.reloj.crono_reiniciar();
            return (true, false);
        }
        "pom:iniciar" => {
            let c = app.cfg.alarmas.clone();
            app.reloj.iniciar_pomodoro(&c);
            return (true, false);
        }
        "pom:pausa" => {
            if let Some((_, c, _)) = app.reloj.pomodoro.as_mut() {
                c.alternar();
            }
            return (true, false);
        }
        "pom:saltar" => {
            if let Some((_, c, _)) = app.reloj.pomodoro.as_mut() {
                *c = crate::alarmas::Cuenta::nueva(0);
            }
            return (true, false);
        }
        "pom:detener" => {
            app.reloj.pomodoro = None;
            return (true, false);
        }
        "alm:config" => {
            if let Ok(exe) = std::env::current_exe() {
                crate::abrir(&exe.to_string_lossy(), "--configurar");
            }
            return (false, true);
        }
        "aviso:detener" => {
            app.reloj.sonando = false;
            app.reloj.aviso = None;
            return (false, true);
        }
        "aviso:posponer" => {
            let nombre = app.reloj.aviso.take().map(|a| a.0).unwrap_or_else(|| crate::i18n::tr("Alarma").into());
            app.reloj.pospuesta = Some((std::time::Instant::now() + std::time::Duration::from_secs(300), nombre));
            app.reloj.sonando = false;
            return (false, true);
        }
        _ => {}
    }
    if zona == "slider:seek" {
        if let Some(m) = app.media.leer() {
            app.media.orden(crate::media::Orden::Ir(m.duracion * frac as f64));
        }
        return (true, false);
    }
    if let Some(n) = zona.strip_prefix("slider:brillo:").and_then(|s| s.parse::<usize>().ok()) {
        app.brillo.fijar(n, (frac * 100.0).round());
        return (true, false);
    }
    if let Some(resto) = zona.strip_prefix("dev:") {
        let mut p = resto.split(':');
        if let (Some(t), Some(i)) = (p.next(), p.next().and_then(|x| x.parse::<usize>().ok())) {
            if let Some(dv) = crate::audio::dispositivos(t == "microfono").get(i) {
                crate::audio::elegir(&dv.id);
            }
        }
        app.sis.volumen = crate::audio::leer(false);
        app.sis.mic = crate::audio::leer(true);
        return (true, false);
    }
    match zona {
        "media:play" => {
            app.media.orden(crate::media::Orden::PlayPausa);
            return (true, false);
        }
        "media:next" => {
            app.media.orden(crate::media::Orden::Siguiente);
            return (true, false);
        }
        "media:prev" => {
            app.media.orden(crate::media::Orden::Anterior);
            return (true, false);
        }
        "bt:radio" => {
            let on = app.radios.leer().bt;
            app.radios.bt(!on);
            return (true, false);
        }
        "bt:agregar" => {
            crate::abrir("ms-settings:bluetooth", "");
            return (false, true);
        }
        _ => {}
    }
    if let Some(dev) = zona.strip_prefix("slider:") {
        let mic = dev == "microfono";
        crate::audio::fijar(mic, (frac * 100.0).round());
        app.sis.volumen = crate::audio::leer(false);
        app.sis.mic = crate::audio::leer(true);
        return (true, false);
    }
    if let Some(dev) = zona.strip_prefix("mudo:") {
        crate::audio::alternar_silencio(dev == "microfono");
        app.sis.volumen = crate::audio::leer(false);
        app.sis.mic = crate::audio::leer(true);
        return (true, false);
    }
    if let Some(i) = zona.strip_prefix("red:").and_then(|s| s.parse::<usize>().ok()) {
        if let Some(w) = app.sis.red.redes.get(i).cloned() {
            if !w.conectada && !app.sis.red.conectar(&w) {
                crate::abrir("ms-availablenetworks:", "");
                return (false, true);
            }
        }
        return (true, false);
    }
    if let Some(letra) = zona.strip_prefix("expulsar:") {
        sistema::expulsar(letra);
        return (false, true);
    }
    match zona {
        "wifi:ajustes" => {
            crate::abrir("ms-settings:network-wifi", "");
            return (false, true);
        }
        "radio:wifi" => {
            let on = app.radios.leer().wifi || app.sis.red.wifi.is_some();
            app.radios.wifi(!on);
            return (true, false);
        }
        "radio:avion" => {
            let activo = app.radios.leer().modo_avion();
            app.radios.modo_avion(!activo);
            return (true, false);
        }
        "wifi:desconectar" => {
            app.sis.red.desconectar();
            return (true, false);
        }
        _ => {}
    }
    if let Some(i) = zona.strip_prefix("plan:").and_then(|s| s.parse::<usize>().ok()) {
        if let Some(p) = app.sis.d.planes.get(i) {
            sistema::activar_plan(&p.guid);
            app.sis.d.plan_activo = Some(p.guid);
        }
        return (true, false);
    }
    if let Some(letra) = zona.strip_prefix("disco:") {
        crate::abrir(&format!("{letra}\\"), "");
        return (false, true);
    }
    match zona {
        "cal:prev" => {
            app.cal_offset -= 1;
            app.cal_dia = None;
        }
        "cal:next" => {
            app.cal_offset += 1;
            app.cal_dia = None;
        }
        "cal:hoy" => {
            app.cal_offset = 0;
            app.cal_dia = None;
        }
        _ => return (false, false),
    }
    (true, false)
}

/// Escala tipografica de los paneles: pocos tamanos fijos en vez de medios puntos sueltos.
/// Leyendas 11, texto 12,5 y destacados 13,5; los titulos y las cifras grandes no cambian.
/// Escala tipografica de los paneles: pocos tamanos fijos, todos legibles a distancia.
/// (1.0.13: un paso mas grande en todos los niveles.)
fn escala(tam: f32) -> f32 {
    if tam < 10.25 {
        tam + 0.75
    } else if tam < 11.75 {
        11.75
    } else if tam < 13.25 {
        13.0
    } else if tam < 14.5 {
        14.0
    } else {
        tam * 1.05
    }
}

/// Tres niveles de texto (principal, secundario y terciario) en vez de muchas opacidades sueltas.
/// Solo toca el color de texto del tema; los colores de acento o de estado pasan tal cual.
fn tono(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let t = crate::tema::t();
    let igual = (c.r - t.texto.r).abs() < 0.01 && (c.g - t.texto.g).abs() < 0.01 && (c.b - t.texto.b).abs() < 0.01;
    if !igual || c.a < 0.3 || c.a > 0.98 {
        return c;
    }
    // Sobre vidrio el fondo cambia con el escritorio: los tonos tenues necesitan mas fuerza.
    let piso = if t.desenfoque { 0.68 } else if t.claro { 0.62 } else { 0.56 };
    let a = if c.a >= 0.8 {
        0.94
    } else if c.a >= 0.58 {
        0.74
    } else {
        piso
    };
    D2D1_COLOR_F { a, ..c }
}

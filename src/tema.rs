//! Temas visuales: cada tema define colores, bordes, radios, fuentes, forma de los modulos de la barra
//! y el estilo de los paneles. Se usa en la barra, en los desplegables y en Configurar.

use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

const fn c(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

/// Como se dibujan los widgets sobre la barra.
#[derive(Clone, Copy, PartialEq)]
pub enum Modulo {
    /// Una barra continua.
    Barra,
    /// Una capsula por zona (izquierda, centro, derecha).
    Islas,
    /// Una pastilla por widget, sin barra de fondo.
    Pastillas,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Borde {
    Ninguno,
    Color(D2D1_COLOR_F),
    /// Degradado cian a verde de Hyprland.
    Hype,
    /// Bisel 3D de Windows clasico.
    Bisel,
}

/// Como se ven las tarjetas, botones y selecciones dentro de los paneles.
#[derive(Clone, Copy, PartialEq)]
pub enum Superficie {
    /// Degradado tenue con borde fino (Vantel).
    Suave,
    /// Sin relleno, solo contorno en el color de acento (Hype, Neon, Fosforo).
    Contorno,
    /// Relleno tonal con el acento, sin bordes (Material You).
    Tonal,
    /// Bloques lisos sin brillo (GNOME, Papel).
    Plana,
    /// Vidrio: relleno claro translucido, borde luminoso y reflejo arriba.
    Vidrio,
    /// Biseles 3D de Windows 98.
    Bisel,
    /// Neo brutalista: bloques planos, borde negro grueso y sombra dura desplazada.
    Bruta,
}

/// Como se dibujan los graficos de historial (CPU, GPU, RAM y red). Cada tema tiene el suyo.
#[derive(Clone, Copy, PartialEq)]
pub enum Grafico {
    /// Vantel: linea fina, area con degradado largo, casi sin cuadricula y marca con aro en el valor actual.
    Fino,
    /// Hype: el trazo lleva el degradado cian a verde a lo largo y una reticula de puntos.
    Degradado,
    /// Aurora: area tonal maciza con borde grueso y redondeado.
    Tonal,
    /// Cumbre: lineas rectas, relleno plano y cuadricula completa (monitor del sistema).
    Cuadricula,
    /// Cristal: linea blanca luminosa sobre un area esmerilada.
    Vidrio,
    /// Clasico: Administrador de tareas (fondo negro, cuadricula verde, escalones).
    Monitor,
    /// Neon: horizonte con cuadricula en perspectiva, linea encendida y area de magenta a cian.
    Synth,
    /// Papel: grafico impreso, tinta con puntos, guias punteadas y escala al costado.
    Tinta,
    /// Fosforo: escalones con trama de lineas verticales, como un osciloscopio.
    Fosforo,
    /// Bruto: columnas macizas con borde de tinta.
    Columnas,
}

#[derive(Clone, Copy)]
pub struct Tema {
    pub id: &'static str,
    pub nombre: &'static str,
    pub desc: &'static str,
    pub acento: D2D1_COLOR_F,
    pub acento2: D2D1_COLOR_F,
    /// Color base del texto y los iconos (los tonos tenues salen de este con menos opacidad).
    pub texto: D2D1_COLOR_F,
    /// Fondo de la barra (o de cada capsula o pastilla).
    pub barra: D2D1_COLOR_F,
    pub barra_borde: Borde,
    pub modulo: Modulo,
    pub panel_arriba: D2D1_COLOR_F,
    pub panel_abajo: D2D1_COLOR_F,
    pub panel_borde: Borde,
    /// Multiplica todos los radios (0 = esquinas rectas).
    pub radio: f32,
    pub fuente: &'static str,
    pub fuente_titulo: &'static str,
    pub desenfoque: bool,
    pub claro: bool,
    pub clasico: bool,
    /// Fondo de escritorio de la vista previa (arriba, abajo).
    pub muestra: (D2D1_COLOR_F, D2D1_COLOR_F),
    /// Estilo de tarjetas, botones y selecciones en los paneles.
    pub superficie: Superficie,
    /// Titulos de los paneles y de las secciones en mayusculas.
    pub mayus: bool,
    /// Texto de la barra en seminegrita.
    pub negrita_barra: bool,
    /// Segundo color de datos (por ejemplo la subida en el grafico de red).
    pub contraste: D2D1_COLOR_F,
    /// Lineas de barrido de monitor CRT (estaticas, se dibujan solo al repintar).
    pub barrido: bool,
    /// Halo del acento alrededor de lo activo.
    pub resplandor: bool,
    /// Grosor de los bordes en px (1 en casi todos; grueso en Bruto).
    pub grosor: f32,
    /// Sombra dura desplazada abajo a la derecha, sin desenfoque (neo brutalista).
    pub sombra_dura: bool,
    /// Estilo de los graficos de historial.
    pub grafico: Grafico,
}

pub const TEMAS: [Tema; 14] = [
    // Notched: negro puro y blanco, contraste alto y el verde menta como unico color (estilo Apple).
    Tema {
        id: "notched",
        nombre: "Notched",
        desc: "Negro puro, texto blanco nítido y el verde menta de Vantel. Contraste alto, como el Mac. Hecho para el notch arriba y el dock-notch abajo.",
        acento: c(0.19, 0.84, 0.6, 1.0),
        acento2: c(0.55, 0.95, 0.78, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        barra: c(0.0, 0.0, 0.0, 0.96),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.0)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.06, 0.06, 0.07, 0.97),
        panel_abajo: c(0.03, 0.03, 0.035, 0.98),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.12)),
        radio: 1.3,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: true,
        claro: false,
        clasico: false,
        muestra: (c(0.05, 0.05, 0.06, 1.0), c(0.0, 0.0, 0.0, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.04, 0.52, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Degradado,
    },
    Tema {
        id: "vantel",
        nombre: "Vantel menta",
        desc: "Grafito sobrio con vidrio esmerilado, paneles claros y el verde menta de Vantel. Elegante y pulido. El único que respeta tus colores de Barra.",
        acento: c(0.196, 0.765, 0.443, 1.0),
        acento2: c(0.47, 0.9, 0.66, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        barra: c(0.13, 0.13, 0.15, 0.62),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.0)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.2, 0.2, 0.22, 0.9),
        panel_abajo: c(0.16, 0.16, 0.18, 0.92),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.1)),
        radio: 1.15,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: true,
        claro: false,
        clasico: false,
        muestra: (c(0.07, 0.2, 0.16, 1.0), c(0.02, 0.05, 0.05, 1.0)),
        superficie: Superficie::Suave,
        mayus: false,
        negrita_barra: false,
        contraste: c(0.36, 0.6, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
    },
    Tema {
        id: "vantel_turquesa",
        nombre: "Vantel turquesa",
        desc: "El mismo Vantel, en turquesa: grafito profundo, acento aguamarina y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.12, 0.78, 0.76, 1.0),
        acento2: c(0.5, 0.93, 0.9, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        barra: c(0.047, 0.047, 0.059, 0.94),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.118, 0.118, 0.13, 0.985),
        panel_abajo: c(0.082, 0.082, 0.092, 0.985),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.1)),
        radio: 1.15,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.04, 0.18, 0.2, 1.0), c(0.01, 0.04, 0.06, 1.0)),
        superficie: Superficie::Suave,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.55, 0.62, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
    },
    Tema {
        id: "vantel_lila",
        nombre: "Vantel lila",
        desc: "El mismo Vantel, en lila: grafito profundo, acento lavanda y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.69, 0.56, 1.0, 1.0),
        acento2: c(0.84, 0.77, 1.0, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        barra: c(0.047, 0.047, 0.059, 0.94),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.118, 0.118, 0.13, 0.985),
        panel_abajo: c(0.082, 0.082, 0.092, 0.985),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.1)),
        radio: 1.15,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.14, 0.09, 0.24, 1.0), c(0.03, 0.02, 0.07, 1.0)),
        superficie: Superficie::Suave,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.55, 0.62, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
    },
    Tema {
        id: "vantel_fucsia",
        nombre: "Vantel fucsia",
        desc: "El mismo Vantel, en fucsia: grafito profundo, acento fucsia y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.96, 0.33, 0.68, 1.0),
        acento2: c(1.0, 0.66, 0.84, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        barra: c(0.047, 0.047, 0.059, 0.94),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.118, 0.118, 0.13, 0.985),
        panel_abajo: c(0.082, 0.082, 0.092, 0.985),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.1)),
        radio: 1.15,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.22, 0.05, 0.14, 1.0), c(0.05, 0.01, 0.04, 1.0)),
        superficie: Superficie::Suave,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.55, 0.62, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
    },
    Tema {
        id: "hype",
        nombre: "Hype",
        desc: "Módulos flotantes y el borde degradado cian a verde.",
        acento: c(0.2, 0.8, 1.0, 1.0),
        acento2: c(0.0, 1.0, 0.6, 1.0),
        texto: c(0.88, 0.92, 1.0, 1.0),
        barra: c(0.067, 0.067, 0.106, 0.92),
        barra_borde: Borde::Hype,
        modulo: Modulo::Islas,
        panel_arriba: c(0.078, 0.078, 0.12, 0.99),
        panel_abajo: c(0.063, 0.063, 0.1, 0.99),
        panel_borde: Borde::Hype,
        radio: 0.8,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Cascadia Code",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.05, 0.1, 0.22, 1.0), c(0.02, 0.03, 0.08, 1.0)),
        superficie: Superficie::Contorno,
        mayus: false,
        negrita_barra: false,
        contraste: c(0.75, 0.5, 1.0, 1.0),
        barrido: false,
        resplandor: true,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Degradado,
    },
    Tema {
        id: "aurora",
        nombre: "Aurora",
        desc: "Material You en tonos ciruela y lavanda, con pastillas muy redondas y superficies suaves.",
        acento: c(0.816, 0.737, 1.0, 1.0),
        acento2: c(0.96, 0.72, 0.86, 1.0),
        texto: c(0.93, 0.89, 0.98, 1.0),
        barra: c(0.17, 0.14, 0.23, 0.92),
        barra_borde: Borde::Ninguno,
        modulo: Modulo::Pastillas,
        panel_arriba: c(0.13, 0.11, 0.17, 0.99),
        panel_abajo: c(0.095, 0.08, 0.125, 0.99),
        panel_borde: Borde::Color(c(0.816, 0.737, 1.0, 0.12)),
        radio: 1.5,
        fuente: "Segoe UI Variable Display",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.2, 0.1, 0.3, 1.0), c(0.05, 0.03, 0.09, 1.0)),
        superficie: Superficie::Tonal,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.96, 0.72, 0.86, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Tonal,
    },
    Tema {
        id: "cumbre",
        nombre: "Cumbre",
        desc: "Neutro y ordenado como GNOME: grises suaves, acento azul y una pastilla por elemento.",
        acento: c(0.208, 0.518, 0.894, 1.0),
        acento2: c(0.38, 0.66, 1.0, 1.0),
        texto: c(0.97, 0.97, 0.97, 1.0),
        barra: c(0.17, 0.17, 0.18, 0.9),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.06)),
        modulo: Modulo::Pastillas,
        panel_arriba: c(0.2, 0.2, 0.21, 0.99),
        panel_abajo: c(0.17, 0.17, 0.18, 0.99),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        radio: 1.2,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.55, 0.42, 0.3, 1.0), c(0.18, 0.2, 0.26, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: false,
        contraste: c(0.9, 0.55, 0.25, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Cuadricula,
    },
    Tema {
        id: "cristal",
        nombre: "Cristal",
        desc: "Vidrio esmerilado: desenfoque real del fondo en la barra y en los paneles.",
        acento: c(0.5, 0.8, 1.0, 1.0),
        acento2: c(0.85, 0.95, 1.0, 1.0),
        texto: c(1.0, 1.0, 1.0, 1.0),
        // 0,52: con menos, el texto blanco no se lee sobre fondos de pantalla claros.
        barra: c(0.12, 0.12, 0.16, 0.52),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.14)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.16, 0.16, 0.2, 0.5),
        panel_abajo: c(0.1, 0.1, 0.13, 0.58),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.2)),
        radio: 0.5,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Variable Display",
        desenfoque: true,
        claro: false,
        clasico: false,
        muestra: (c(0.25, 0.4, 0.45, 1.0), c(0.15, 0.25, 0.1, 1.0)),
        superficie: Superficie::Vidrio,
        mayus: false,
        negrita_barra: true,
        contraste: c(1.0, 0.78, 0.55, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Vidrio,
    },
    Tema {
        id: "clasico",
        nombre: "Clásico",
        desc: "Windows 98: gris con biseles 3D, barras de título azules y la fuente de siempre.",
        acento: c(0.0, 0.0, 0.5, 1.0),
        acento2: c(0.063, 0.518, 0.816, 1.0),
        texto: c(0.0, 0.0, 0.0, 1.0),
        barra: c(0.753, 0.753, 0.753, 1.0),
        barra_borde: Borde::Bisel,
        modulo: Modulo::Barra,
        panel_arriba: c(0.753, 0.753, 0.753, 1.0),
        panel_abajo: c(0.753, 0.753, 0.753, 1.0),
        panel_borde: Borde::Bisel,
        radio: 0.0,
        fuente: "Tahoma",
        fuente_titulo: "Tahoma",
        desenfoque: false,
        claro: true,
        clasico: true,
        muestra: (c(0.0, 0.5, 0.5, 1.0), c(0.0, 0.5, 0.5, 1.0)),
        superficie: Superficie::Bisel,
        mayus: false,
        negrita_barra: false,
        contraste: c(0.5, 0.0, 0.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Monitor,
    },
    Tema {
        id: "neon",
        nombre: "Neón",
        desc: "Futurista: negro profundo, magenta y cian encendidos, letra técnica en mayúsculas y contornos que brillan.",
        acento: c(1.0, 0.24, 0.72, 1.0),
        acento2: c(0.2, 0.9, 1.0, 1.0),
        texto: c(0.93, 0.91, 1.0, 1.0),
        barra: c(0.035, 0.02, 0.07, 0.94),
        barra_borde: Borde::Color(c(1.0, 0.24, 0.72, 0.4)),
        modulo: Modulo::Islas,
        panel_arriba: c(0.06, 0.035, 0.11, 0.99),
        panel_abajo: c(0.025, 0.015, 0.055, 0.99),
        panel_borde: Borde::Color(c(1.0, 0.24, 0.72, 0.45)),
        radio: 0.35,
        fuente: "Bahnschrift",
        fuente_titulo: "Bahnschrift",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.18, 0.03, 0.25, 1.0), c(0.02, 0.05, 0.12, 1.0)),
        superficie: Superficie::Contorno,
        mayus: true,
        negrita_barra: false,
        contraste: c(0.2, 0.9, 1.0, 1.0),
        barrido: false,
        resplandor: true,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Synth,
    },
    Tema {
        id: "papel",
        nombre: "Papel",
        desc: "Claro y editorial: fondo marfil, tinta oscura, títulos con serifa y acento terracota. Sobrio de día.",
        acento: c(0.78, 0.33, 0.18, 1.0),
        acento2: c(0.9, 0.5, 0.32, 1.0),
        texto: c(0.11, 0.105, 0.1, 1.0),
        barra: c(0.975, 0.965, 0.945, 0.96),
        barra_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.1)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.995, 0.99, 0.98, 0.995),
        panel_abajo: c(0.965, 0.955, 0.935, 0.995),
        panel_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.12)),
        radio: 0.9,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Georgia",
        desenfoque: false,
        claro: true,
        clasico: false,
        muestra: (c(0.86, 0.8, 0.7, 1.0), c(0.62, 0.55, 0.46, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: false,
        contraste: c(0.2, 0.42, 0.62, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Tinta,
    },
    Tema {
        id: "fosforo",
        nombre: "Fósforo",
        desc: "Retro de terminal: ámbar sobre negro, letra monoespaciada, esquinas rectas y líneas de monitor CRT.",
        acento: c(1.0, 0.7, 0.2, 1.0),
        acento2: c(1.0, 0.84, 0.5, 1.0),
        texto: c(1.0, 0.76, 0.36, 1.0),
        barra: c(0.045, 0.03, 0.01, 0.97),
        barra_borde: Borde::Color(c(1.0, 0.7, 0.2, 0.28)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.06, 0.04, 0.012, 0.995),
        panel_abajo: c(0.035, 0.022, 0.006, 0.995),
        panel_borde: Borde::Color(c(1.0, 0.7, 0.2, 0.4)),
        radio: 0.0,
        fuente: "Consolas",
        fuente_titulo: "Consolas",
        desenfoque: false,
        claro: false,
        clasico: false,
        muestra: (c(0.1, 0.06, 0.02, 1.0), c(0.02, 0.01, 0.0, 1.0)),
        superficie: Superficie::Contorno,
        mayus: true,
        negrita_barra: false,
        contraste: c(1.0, 0.45, 0.25, 1.0),
        barrido: true,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fosforo,
    },
    Tema {
        id: "bruto",
        nombre: "Bruto",
        desc: "Neo brutalista: bloques blancos con borde de tinta y sombra dura, amarillo para lo activo y rosa al pasar el mouse.",
        acento: c(1.0, 0.8, 0.16, 1.0),
        acento2: c(1.0, 0.5, 0.66, 1.0),
        texto: c(0.07, 0.07, 0.07, 1.0),
        barra: c(1.0, 1.0, 1.0, 1.0),
        barra_borde: Borde::Color(c(0.07, 0.07, 0.07, 1.0)),
        modulo: Modulo::Islas,
        panel_arriba: c(0.965, 0.953, 0.925, 1.0),
        panel_abajo: c(0.965, 0.953, 0.925, 1.0),
        panel_borde: Borde::Color(c(0.07, 0.07, 0.07, 1.0)),
        radio: 0.5,
        fuente: "Segoe UI Variable Text",
        fuente_titulo: "Segoe UI Black",
        desenfoque: false,
        claro: true,
        clasico: false,
        muestra: (c(0.55, 0.7, 1.0, 1.0), c(1.0, 0.62, 0.74, 1.0)),
        superficie: Superficie::Bruta,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.27, 0.42, 1.0, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 2.0,
        sombra_dura: true,
        grafico: Grafico::Columnas,
    },
];

thread_local! {
    static ACTUAL: RefCell<Tema> = RefCell::new(TEMAS[1]);
}

/// Forma de la barra elegida por el usuario, que manda sobre la del tema:
/// 0 = la del tema, 1 = barra completa, 2 = una capsula por zona, 3 = una pastilla por widget.
static FORMA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Fija la forma elegida en Configurar ("tema", "barra", "islas" o "pastillas").
pub fn fijar_forma(forma: &str) {
    let v = match forma {
        "barra" => 1,
        "islas" => 2,
        "pastillas" => 3,
        _ => 0,
    };
    FORMA.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// Forma con que se dibuja: la elegida, o la del tema si se dejo "segun el tema".
pub fn modulo(del_tema: Modulo) -> Modulo {
    match FORMA.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Modulo::Barra,
        2 => Modulo::Islas,
        3 => Modulo::Pastillas,
        _ => del_tema,
    }
}


/// Tema por su id ("islas" de versiones anteriores pasa a Aurora), con la forma elegida aplicada.
/// Con colores automaticos, el acento sale del fondo de pantalla.
pub fn por_id(id: &str) -> Tema {
    let id = if id == "islas" { "aurora" } else { id };
    let mut t = TEMAS.iter().find(|t| t.id == id).copied().unwrap_or(TEMAS[1]);
    t.modulo = modulo(t.modulo);
    if let Some(c) = crate::colores_auto::acento() {
        t.acento = c;
        t.acento2 = D2D1_COLOR_F { r: c.r + (1.0 - c.r) * 0.45, g: c.g + (1.0 - c.g) * 0.45, b: c.b + (1.0 - c.b) * 0.45, a: 1.0 };
    }
    t
}

/// Fija el tema con que se dibuja a continuacion.
pub fn fijar(id: &str) {
    ACTUAL.with(|a| *a.borrow_mut() = por_id(id));
}

/// Temas que usan los colores, letra y radio que elige el usuario en Barra (Vantel y Notched).
pub fn colores_propios(id: &str) -> bool {
    id.starts_with("vantel") || id == "notched"
}

/// Los paneles llevan el vidrio de Windows detras. En Notched no: el panel es negro, y el vidrio
/// (que ocupa la ventana entera) se veia como una segunda ventana mientras el panel se desplegaba.
pub fn vidrio_paneles(id: &str) -> bool {
    let t = por_id(id);
    t.desenfoque && t.id != "notched"
}

/// Tema actual.
pub fn t() -> Tema {
    ACTUAL.with(|a| *a.borrow())
}

/// Texto del tema con opacidad `a`.
pub fn tinta(a: f32) -> D2D1_COLOR_F {
    let x = t().texto;
    D2D1_COLOR_F { a, ..x }
}

pub fn acento() -> D2D1_COLOR_F {
    t().acento
}

/// Titulo segun el tema (en mayusculas en los temas tecnicos).
pub fn titulo(s: &str) -> String {
    if t().mayus { s.to_uppercase() } else { s.to_string() }
}

/// Acento con opacidad `a`.
pub fn acento_a(a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..t().acento }
}

/// Segundo color de datos del tema.
pub fn contraste() -> D2D1_COLOR_F {
    t().contraste
}

/// Colores de estado (temperatura, consumo, peligro, enlaces...). Salen del tema para que
/// Fosforo siga en ambar y los temas claros tengan contraste sobre fondo claro.
#[derive(Clone, Copy, PartialEq)]
pub enum Estado {
    /// Todo bien, bajo consumo, ahorro.
    Bien,
    /// Atencion: consumo medio, brillo, plan equilibrado.
    Aviso,
    /// Consumo alto.
    Alerta,
    /// Peligro: borrar, apagar, error, temperatura alta.
    Peligro,
    /// Informacion: enlaces, lluvia.
    Info,
    /// Tercer color de datos (plan de rendimiento).
    Extra,
}

pub fn estado(e: Estado) -> D2D1_COLOR_F {
    let tm = t();
    if tm.id == "fosforo" {
        // Monocromo: todo en tonos de ambar, del mas suave al mas rojizo.
        return match e {
            Estado::Bien => c(1.0, 0.76, 0.36, 1.0),
            Estado::Aviso | Estado::Info => c(1.0, 0.86, 0.55, 1.0),
            Estado::Alerta | Estado::Extra => c(1.0, 0.58, 0.2, 1.0),
            Estado::Peligro => c(1.0, 0.4, 0.18, 1.0),
        };
    }
    if tm.claro {
        // Versiones oscuras para leerse sobre marfil o gris claro.
        return match e {
            Estado::Bien => c(0.1, 0.5, 0.28, 1.0),
            Estado::Aviso => c(0.62, 0.44, 0.0, 1.0),
            Estado::Alerta => c(0.78, 0.33, 0.05, 1.0),
            Estado::Peligro => c(0.75, 0.14, 0.14, 1.0),
            Estado::Info => c(0.12, 0.36, 0.72, 1.0),
            Estado::Extra => c(0.45, 0.25, 0.72, 1.0),
        };
    }
    match e {
        Estado::Bien => c(0.24, 0.86, 0.52, 1.0),
        Estado::Aviso => c(0.96, 0.77, 0.26, 1.0),
        Estado::Alerta => c(1.0, 0.54, 0.24, 1.0),
        Estado::Peligro => c(0.95, 0.36, 0.34, 1.0),
        Estado::Info => c(0.45, 0.66, 1.0, 1.0),
        Estado::Extra => c(0.66, 0.44, 1.0, 1.0),
    }
}

/// Color de estado con opacidad `a` (para fondos).
pub fn estado_a(e: Estado, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a, ..estado(e) }
}

/// Texto que va encima de un relleno de acento solido: oscuro o claro segun la luminancia del acento.
pub fn sobre_acento() -> D2D1_COLOR_F {
    let a = t().acento;
    let l = 0.2126 * a.r + 0.7152 * a.g + 0.0722 * a.b;
    if l > 0.5 { c(0.06, 0.05, 0.08, 1.0) } else { c(1.0, 1.0, 1.0, 1.0) }
}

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
    /// Fondo de las tarjetas (None = una mezcla del panel con la tinta).
    pub tarjeta: Option<D2D1_COLOR_F>,
    /// Fuerza del texto secundario (0 a 1).
    pub tenue: f32,
    /// Colores de estado propios: bien, aviso, alerta, peligro, informacion y extra.
    pub estados: Option<[D2D1_COLOR_F; 6]>,
    /// La otra version del mismo tema (clara u oscura), para seguir a Windows.
    pub par: Option<&'static str>,
    /// Trazo de Mapple: el notch y el dock toman el color del tema, elegir entre opciones usa gris (el
    /// acento queda para la accion principal) y las ventanas usan la letra y los paneles del tema.
    pub refinado: bool,
}

pub const TEMAS: [Tema; 18] = [
    // Notched: negro puro y blanco, contraste alto y el verde menta como unico color (estilo Apple).
    Tema {
        id: "notched",
        nombre: "Notched",
        desc: "Negro puro, texto blanco nítido y el verde menta de Vantel. Contraste alto, como el Mac. Hecho para el notch arriba y el dock-notch abajo.",
        acento: c(0.1900, 0.8400, 0.6000, 1.0),
        acento2: c(0.5500, 0.9500, 0.7800, 1.0),
        texto: c(1.0000, 1.0000, 1.0000, 1.0),
        barra: c(0.0000, 0.0000, 0.0000, 0.9600),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.0)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.0550, 0.0550, 0.0620, 0.9700),
        panel_abajo: c(0.0270, 0.0270, 0.0310, 0.9800),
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
        tarjeta: Some(c(0.0950, 0.0950, 0.1050, 1.0)),
        tenue: 0.64,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "vantel",
        nombre: "Vantel menta",
        desc: "Grafito sobrio con vidrio esmerilado, paneles claros y el verde menta de Vantel. Elegante y pulido. El único que respeta tus colores de Barra.",
        acento: c(0.1960, 0.7650, 0.4430, 1.0),
        acento2: c(0.4700, 0.9000, 0.6600, 1.0),
        texto: c(0.9500, 0.9600, 0.9550, 1.0),
        barra: c(0.1050, 0.1100, 0.1200, 0.8400),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.0)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.1500, 0.1550, 0.1650, 0.9000),
        panel_abajo: c(0.1150, 0.1200, 0.1300, 0.9200),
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
        tarjeta: Some(c(0.1750, 0.1800, 0.1900, 1.0)),
        tenue: 0.68,
        estados: Some([c(0.3800, 0.8600, 0.6000, 1.0), c(0.9600, 0.8000, 0.4200, 1.0), c(1.0000, 0.6800, 0.4600, 1.0), c(1.0000, 0.6000, 0.5600, 1.0), c(0.6000, 0.7600, 1.0000, 1.0), c(0.8000, 0.7000, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    // Mapple: vidrio en lo que flota, superficies lisas en lo que se lee y el rojo del arce solo en lo importante.
    Tema {
        id: "mapple_claro",
        nombre: "Mapple claro",
        desc: "Blanco nieve y rojo arce, reservado para lo importante. Vidrio en lo que flota y superficies lisas en lo que se lee.",
        acento: c(0.6902, 0.1569, 0.3529, 1.0),
        acento2: c(0.8510, 0.3922, 0.5490, 1.0),
        texto: c(0.1137, 0.1020, 0.1216, 1.0),
        barra: c(0.9686, 0.9686, 0.9804, 0.8),
        barra_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.1)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.9804, 0.9804, 0.9882, 0.8),
        panel_abajo: c(0.9529, 0.9529, 0.9647, 0.8),
        panel_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.1)),
        radio: 1.2,
        fuente: INTER,
        fuente_titulo: INTER,
        desenfoque: true,
        claro: true,
        clasico: false,
        muestra: (c(0.8118, 0.8784, 0.9176, 1.0), c(0.9137, 0.7882, 0.8118, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.5608, 0.3529, 0.0000, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
        tarjeta: Some(c(1.0000, 1.0000, 1.0000, 1.0)),
        tenue: 0.72,
        estados: Some([c(0.1176, 0.4784, 0.2431, 1.0), c(0.5216, 0.3333, 0.0000, 1.0), c(0.6588, 0.2627, 0.0000, 1.0), c(0.7373, 0.2078, 0.0627, 1.0), c(0.1216, 0.3725, 0.7490, 1.0), c(0.4196, 0.2745, 0.7569, 1.0)]),
        par: Some("mapple_oscuro"),
        refinado: true,
    },
    // Mapple: vidrio en lo que flota, superficies lisas en lo que se lee y el rojo del arce solo en lo importante.
    Tema {
        id: "mapple_oscuro",
        nombre: "Mapple oscuro",
        desc: "Grafito ciruela y rojo arce, reservado para lo importante. Vidrio en lo que flota y superficies lisas en lo que se lee.",
        acento: c(1.0000, 0.4784, 0.6078, 1.0),
        acento2: c(1.0000, 0.6902, 0.7686, 1.0),
        texto: c(0.9608, 0.9490, 0.9608, 1.0),
        barra: c(0.1020, 0.0941, 0.1137, 0.8),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.13)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.1255, 0.1176, 0.1373, 0.8),
        panel_abajo: c(0.0980, 0.0902, 0.1098, 0.8),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.13)),
        radio: 1.2,
        fuente: INTER,
        fuente_titulo: INTER,
        desenfoque: true,
        claro: false,
        clasico: false,
        muestra: (c(0.2902, 0.1647, 0.2824, 1.0), c(0.0902, 0.1255, 0.2275, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.9490, 0.7216, 0.2941, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
        tarjeta: Some(c(0.1647, 0.1569, 0.1765, 1.0)),
        tenue: 0.72,
        estados: Some([c(0.2980, 0.8157, 0.4902, 1.0), c(0.9490, 0.7216, 0.2941, 1.0), c(1.0000, 0.6039, 0.3608, 1.0), c(1.0000, 0.4980, 0.3804, 1.0), c(0.5098, 0.6941, 1.0000, 1.0), c(0.7176, 0.5804, 1.0000, 1.0)]),
        par: Some("mapple_claro"),
        refinado: true,
    },
    // Vantel Premium: la identidad de Vantel llevada al Design System. Grafito con un fondo verde casi
    // imperceptible, superficies en tres alturas, menta solo en la accion principal y en lo activo.
    Tema {
        id: "premium_oscuro",
        nombre: "Vantel Dark",
        desc: "Grafito profundo con un dejo de bosque, tres alturas de superficie y el menta de Vantel solo en lo importante.",
        acento: c(0.2392, 0.8392, 0.5490, 1.0),
        acento2: c(0.5451, 0.9216, 0.7529, 1.0),
        texto: c(0.9294, 0.9451, 0.9333, 1.0),
        barra: c(0.0627, 0.0745, 0.0667, 0.84),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.09)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.0902, 0.1059, 0.0980, 0.86),
        panel_abajo: c(0.0706, 0.0824, 0.0745, 0.86),
        panel_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.10)),
        radio: 1.2,
        fuente: INTER,
        fuente_titulo: INTER,
        desenfoque: true,
        claro: false,
        clasico: false,
        muestra: (c(0.0431, 0.1686, 0.1176, 1.0), c(0.0196, 0.0314, 0.0275, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.4902, 0.7098, 1.0000, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
        tarjeta: Some(c(0.1176, 0.1373, 0.1255, 1.0)),
        tenue: 0.70,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: Some("premium_claro"),
        refinado: true,
    },
    Tema {
        id: "premium_claro",
        nombre: "Vantel Light",
        desc: "Papel cálido sobre blanco, sombras discretas y un verde bosque que se lee: Vantel a plena luz.",
        acento: c(0.0431, 0.4784, 0.2941, 1.0),
        acento2: c(0.2902, 0.6863, 0.5020, 1.0),
        texto: c(0.0824, 0.0980, 0.0902, 1.0),
        barra: c(0.9686, 0.9725, 0.9647, 0.84),
        barra_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.09)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.9765, 0.9804, 0.9725, 0.86),
        panel_abajo: c(0.9569, 0.9608, 0.9529, 0.86),
        panel_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.09)),
        radio: 1.2,
        fuente: INTER,
        fuente_titulo: INTER,
        desenfoque: true,
        claro: true,
        clasico: false,
        muestra: (c(0.8392, 0.9020, 0.8667, 1.0), c(0.9333, 0.9216, 0.8784, 1.0)),
        superficie: Superficie::Plana,
        mayus: false,
        negrita_barra: true,
        contraste: c(0.1216, 0.3725, 0.7490, 1.0),
        barrido: false,
        resplandor: false,
        grosor: 1.0,
        sombra_dura: false,
        grafico: Grafico::Fino,
        tarjeta: Some(c(1.0000, 1.0000, 1.0000, 1.0)),
        tenue: 0.72,
        estados: Some([c(0.1020, 0.4784, 0.2667, 1.0), c(0.5216, 0.3294, 0.0000, 1.0), c(0.6588, 0.2627, 0.0000, 1.0), c(0.7373, 0.2078, 0.0627, 1.0), c(0.1216, 0.3725, 0.7490, 1.0), c(0.4196, 0.2745, 0.7569, 1.0)]),
        par: Some("premium_oscuro"),
        refinado: true,
    },
    Tema {
        id: "vantel_turquesa",
        nombre: "Vantel turquesa",
        desc: "El mismo Vantel, en turquesa: grafito profundo, acento aguamarina y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.1200, 0.7800, 0.7600, 1.0),
        acento2: c(0.5000, 0.9300, 0.9000, 1.0),
        texto: c(0.9400, 0.9700, 0.9700, 1.0),
        barra: c(0.0350, 0.0650, 0.0700, 0.9200),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.0700, 0.1050, 0.1100, 0.9500),
        panel_abajo: c(0.0500, 0.0800, 0.0850, 0.9600),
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
        tarjeta: Some(c(0.0950, 0.1350, 0.1400, 1.0)),
        tenue: 0.68,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "vantel_lila",
        nombre: "Vantel lila",
        desc: "El mismo Vantel, en lila: grafito profundo, acento lavanda y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.6900, 0.5600, 1.0000, 1.0),
        acento2: c(0.8400, 0.7700, 1.0000, 1.0),
        texto: c(0.9600, 0.9500, 0.9900, 1.0),
        barra: c(0.0550, 0.0450, 0.0850, 0.9200),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.0950, 0.0850, 0.1350, 0.9500),
        panel_abajo: c(0.0700, 0.0600, 0.1050, 0.9600),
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
        tarjeta: Some(c(0.1250, 0.1150, 0.1750, 1.0)),
        tenue: 0.68,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "vantel_fucsia",
        nombre: "Vantel fucsia",
        desc: "El mismo Vantel, en fucsia: grafito profundo, acento fucsia y bordes de un pelo. Respeta tus colores de Barra.",
        acento: c(0.9800, 0.4500, 0.7500, 1.0),
        acento2: c(1.0000, 0.7200, 0.8800, 1.0),
        texto: c(0.9800, 0.9500, 0.9700, 1.0),
        barra: c(0.0750, 0.0400, 0.0650, 0.9200),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.07)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.1150, 0.0750, 0.1050, 0.9500),
        panel_abajo: c(0.0850, 0.0550, 0.0800, 0.9600),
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
        tarjeta: Some(c(0.1500, 0.1000, 0.1350, 1.0)),
        tenue: 0.68,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "hype",
        nombre: "Hype",
        desc: "Módulos flotantes y el borde degradado cian a verde.",
        acento: c(0.2000, 0.8000, 1.0000, 1.0),
        acento2: c(0.5500, 0.9500, 0.8000, 1.0),
        texto: c(0.9000, 0.9300, 1.0000, 1.0),
        barra: c(0.0500, 0.0600, 0.1000, 0.9200),
        barra_borde: Borde::Hype,
        modulo: Modulo::Islas,
        panel_arriba: c(0.0750, 0.0800, 0.1300, 0.9600),
        panel_abajo: c(0.0550, 0.0600, 0.1000, 0.9700),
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
        tarjeta: Some(c(0.1000, 0.1100, 0.1700, 1.0)),
        tenue: 0.68,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "aurora",
        nombre: "Aurora",
        desc: "Material You en tonos ciruela y lavanda, con pastillas muy redondas y superficies suaves.",
        acento: c(0.8160, 0.7370, 1.0000, 1.0),
        acento2: c(0.9300, 0.8800, 1.0000, 1.0),
        texto: c(0.9500, 0.9200, 0.9900, 1.0),
        barra: c(0.1500, 0.1200, 0.2000, 0.9200),
        barra_borde: Borde::Ninguno,
        modulo: Modulo::Pastillas,
        panel_arriba: c(0.1300, 0.1100, 0.1700, 0.9700),
        panel_abajo: c(0.0950, 0.0800, 0.1250, 0.9800),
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
        tarjeta: Some(c(0.1750, 0.1500, 0.2250, 1.0)),
        tenue: 0.70,
        estados: Some([c(0.3800, 0.8600, 0.6000, 1.0), c(0.9600, 0.8000, 0.4200, 1.0), c(1.0000, 0.6800, 0.4600, 1.0), c(1.0000, 0.6000, 0.5600, 1.0), c(0.6000, 0.7600, 1.0000, 1.0), c(0.8000, 0.7000, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "cumbre",
        nombre: "Cumbre",
        desc: "Neutro y ordenado como GNOME: grises suaves, acento azul y una pastilla por elemento.",
        acento: c(0.4700, 0.7000, 1.0000, 1.0),
        acento2: c(0.7000, 0.8400, 1.0000, 1.0),
        texto: c(0.9700, 0.9700, 0.9700, 1.0),
        barra: c(0.1400, 0.1400, 0.1500, 0.9200),
        barra_borde: Borde::Color(c(1.0, 1.0, 1.0, 0.06)),
        modulo: Modulo::Pastillas,
        panel_arriba: c(0.1850, 0.1850, 0.1950, 0.9700),
        panel_abajo: c(0.1450, 0.1450, 0.1550, 0.9800),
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
        tarjeta: Some(c(0.2150, 0.2150, 0.2250, 1.0)),
        tenue: 0.70,
        estados: Some([c(0.3800, 0.8600, 0.6000, 1.0), c(0.9600, 0.8000, 0.4200, 1.0), c(1.0000, 0.6800, 0.4600, 1.0), c(1.0000, 0.6000, 0.5600, 1.0), c(0.6000, 0.7600, 1.0000, 1.0), c(0.8000, 0.7000, 1.0000, 1.0)]),
        par: None,
        refinado: true,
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
        tarjeta: Some(c(0.1700, 0.1700, 0.2200, 1.0)),
        tenue: 0.6,
        estados: Some([c(0.3800, 0.8600, 0.6000, 1.0), c(0.9600, 0.8000, 0.4200, 1.0), c(1.0000, 0.6800, 0.4600, 1.0), c(1.0000, 0.6000, 0.5600, 1.0), c(0.6000, 0.7600, 1.0000, 1.0), c(0.8000, 0.7000, 1.0000, 1.0)]),
        par: None,
        refinado: false,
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
        tarjeta: Some(c(0.8300, 0.8300, 0.8300, 1.0)),
        tenue: 0.6,
        estados: Some([c(0.0000, 0.4000, 0.0000, 1.0), c(0.4500, 0.3000, 0.0000, 1.0), c(0.5500, 0.2200, 0.0000, 1.0), c(0.6000, 0.0000, 0.0000, 1.0), c(0.0000, 0.0000, 0.6000, 1.0), c(0.4000, 0.0000, 0.5000, 1.0)]),
        par: None,
        refinado: false,
    },
    Tema {
        id: "neon",
        nombre: "Neón",
        desc: "Futurista: negro profundo, magenta y cian encendidos, letra técnica en mayúsculas y contornos que brillan.",
        acento: c(1.0000, 0.4200, 0.8000, 1.0),
        acento2: c(0.4000, 0.9500, 1.0000, 1.0),
        texto: c(0.9400, 0.9200, 1.0000, 1.0),
        barra: c(0.0350, 0.0200, 0.0700, 0.9400),
        barra_borde: Borde::Color(c(1.0, 0.24, 0.72, 0.4)),
        modulo: Modulo::Islas,
        panel_arriba: c(0.0600, 0.0350, 0.1100, 0.9900),
        panel_abajo: c(0.0250, 0.0150, 0.0550, 0.9900),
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
        tarjeta: Some(c(0.0850, 0.0550, 0.1400, 1.0)),
        tenue: 0.70,
        estados: Some([c(0.3098, 0.8196, 0.5451, 1.0), c(0.9412, 0.7529, 0.3529, 1.0), c(1.0000, 0.6078, 0.3608, 1.0), c(1.0000, 0.4784, 0.4392, 1.0), c(0.4980, 0.6980, 1.0000, 1.0), c(0.7255, 0.6078, 1.0000, 1.0)]),
        par: None,
        refinado: true,
    },
    Tema {
        id: "papel",
        nombre: "Papel",
        desc: "Claro y editorial: fondo marfil, tinta oscura, títulos con serifa y acento terracota. Sobrio de día.",
        acento: c(0.6600, 0.2700, 0.1300, 1.0),
        acento2: c(0.8500, 0.5000, 0.3500, 1.0),
        texto: c(0.1100, 0.1050, 0.1000, 1.0),
        barra: c(0.9750, 0.9650, 0.9450, 0.9600),
        barra_borde: Borde::Color(c(0.0, 0.0, 0.0, 0.1)),
        modulo: Modulo::Barra,
        panel_arriba: c(0.9950, 0.9900, 0.9800, 0.9950),
        panel_abajo: c(0.9650, 0.9550, 0.9350, 0.9950),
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
        tarjeta: Some(c(1.0000, 0.9980, 0.9900, 1.0)),
        tenue: 0.72,
        estados: Some([c(0.1020, 0.4784, 0.2667, 1.0), c(0.5216, 0.3294, 0.0000, 1.0), c(0.6588, 0.2627, 0.0000, 1.0), c(0.7373, 0.2078, 0.0627, 1.0), c(0.1216, 0.3725, 0.7490, 1.0), c(0.4196, 0.2745, 0.7569, 1.0)]),
        par: None,
        refinado: true,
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
        tarjeta: Some(c(0.0800, 0.0550, 0.0180, 1.0)),
        tenue: 0.6,
        estados: Some([c(1.0000, 0.7600, 0.3600, 1.0), c(1.0000, 0.8600, 0.5500, 1.0), c(1.0000, 0.5800, 0.2000, 1.0), c(1.0000, 0.4000, 0.1800, 1.0), c(1.0000, 0.8600, 0.5500, 1.0), c(1.0000, 0.5800, 0.2000, 1.0)]),
        par: None,
        refinado: false,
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
        tarjeta: Some(c(1.0000, 1.0000, 1.0000, 1.0)),
        tenue: 0.6,
        estados: Some([c(0.1020, 0.4784, 0.2667, 1.0), c(0.5216, 0.3294, 0.0000, 1.0), c(0.6588, 0.2627, 0.0000, 1.0), c(0.7373, 0.2078, 0.0627, 1.0), c(0.1216, 0.3725, 0.7490, 1.0), c(0.4196, 0.2745, 0.7569, 1.0)]),
        par: None,
        refinado: false,
    },
];

/// Inter con el nombre con que Windows reconoce el archivo incluido (con «Inter» a secas no la encuentra).
pub const INTER: &str = "Inter Variable Text";
/// Inter es un 8 % mas ancha que la letra de Windows: a este tamano ocupa lo mismo y no corta textos.
pub const INTER_ESCALA: f32 = 0.95;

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
    let mut t = crate::temas_propios::buscar(id).unwrap_or(TEMAS[1]);
    if let Some(p) = t.par.filter(|_| SEGUIR.load(std::sync::atomic::Ordering::Relaxed) && crate::accesible::windows_claro() != t.claro) {
        t = crate::temas_propios::buscar(p).unwrap_or(t);
    }
    con_aspecto(&mut t);
    // Sin transparencia en Windows no hay desenfoque: los mismos colores, lisos.
    if t.refinado && crate::accesible::sin_transparencia() {
        t.desenfoque = false;
        for c in [&mut t.barra, &mut t.panel_arriba, &mut t.panel_abajo] {
            c.a = 1.0;
        }
    }
    t.modulo = modulo(t.modulo);
    if t.refinado {
        // Cualquier acento, tambien el del fondo de pantalla, queda en un tono que se lee.
        let elegido = crate::colores_auto::acento().or_else(|| crate::aspecto::acento().map(de_hex)).or_else(|| color_mapple(t.claro).filter(|_| con_color_elegible(&t)));
        return elegido.map_or(t, |c| con_acento(t, c));
    }
    if let Some(c) = crate::colores_auto::acento() {
        t.acento = c;
        t.acento2 = D2D1_COLOR_F { r: c.r + (1.0 - c.r) * 0.45, g: c.g + (1.0 - c.g) * 0.45, b: c.b + (1.0 - c.b) * 0.45, a: 1.0 };
    }
    t
}

/// Lo que la persona ajusto en Apariencia, encima de cualquier tema: transparencia, vidrio y halos.
fn con_aspecto(t: &mut Tema) {
    use crate::aspecto;
    let k = aspecto::transparencia();
    if k < 1.0 {
        for c in [&mut t.barra, &mut t.panel_arriba, &mut t.panel_abajo] {
            c.a = 1.0 - (1.0 - c.a) * k;
        }
    }
    if !aspecto::con_desenfoque() || k <= 0.0 {
        t.desenfoque = false;
        for c in [&mut t.barra, &mut t.panel_arriba, &mut t.panel_abajo] {
            c.a = 1.0;
        }
    }
    t.resplandor &= aspecto::con_halos();
}

/// Colores listos para Mapple: (clave, nombre, en claro, en oscuro). El primero es el de siempre.
pub const COLORES_MAPPLE: [(&str, &str, u32, u32); 5] = [
    ("", "Arce", 0xB0285A, 0xFF7A9B),
    ("ambar", "Ámbar", 0x8F5A00, 0xF5B342),
    ("bosque", "Bosque", 0x1F7345, 0x5FD38D),
    ("azul", "Azul", 0x1F5FBF, 0x82B1FF),
    ("ciruela", "Ciruela", 0x7A3E9D, 0xCFA0F0),
];

/// Color elegido para Mapple: 0 = el suyo, 1 a 4 = uno de la lista, o 0x01RRGGBB si es propio.
static MAPPLE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn de_hex(v: u32) -> D2D1_COLOR_F {
    let f = |d: u32| (v >> d & 255) as f32 / 255.0;
    c(f(16), f(8), f(0), 1.0)
}

/// Fija el color de Mapple: una clave de la lista o «#RRGGBB». Lo que no se entiende es el de siempre.
pub fn fijar_color(v: &str) {
    let n = match COLORES_MAPPLE.iter().position(|x| x.0 == v) {
        Some(i) => i as u32,
        None => v.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).map_or(0, |h| 0x0100_0000 | h),
    };
    MAPPLE.store(n, std::sync::atomic::Ordering::Relaxed);
}

fn color_mapple(claro: bool) -> Option<D2D1_COLOR_F> {
    match MAPPLE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        n if n >= 0x0100_0000 => Some(de_hex(n)),
        n => COLORES_MAPPLE.get(n as usize).map(|x| de_hex(if claro { x.2 } else { x.3 })),
    }
}

/// El tema tal como se vera con el color elegido (para su miniatura).
pub fn con_color(t: Tema) -> Tema {
    color_mapple(t.claro).filter(|_| con_color_elegible(&t)).map_or(t, |c| con_acento(t, c))
}

/// Solo Mapple deja elegir su color: Premium lleva siempre el menta de Vantel.
pub fn con_color_elegible(t: &Tema) -> bool {
    t.refinado && t.id.starts_with("mapple")
}

pub(crate) fn luz(c: D2D1_COLOR_F) -> f32 {
    let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * l(c.r) + 0.7152 * l(c.g) + 0.0722 * l(c.b)
}

/// Contraste entre dos colores (WCAG): 4,5 o mas para textos.
pub(crate) fn contraste_de(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
    let (x, y) = (luz(a), luz(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Pone `color` de acento, mas oscuro en claro o mas claro en oscuro hasta que se lea como texto sobre
/// sus fondos y con letra encima.
pub(crate) fn con_acento(mut t: Tema, color: D2D1_COLOR_F) -> Tema {
    let hacia = if t.claro { 0.0 } else { 1.0 };
    let tono = |k: f32| c(color.r + (hacia - color.r) * k, color.g + (hacia - color.g) * k, color.b + (hacia - color.b) * k, 1.0);
    let fondos = [t.tarjeta.unwrap_or(t.panel_arriba), lleno(t.panel_arriba), lleno(t.panel_abajo), lleno(t.barra)];
    t.acento = (0..=50).map(|i| tono(i as f32 / 50.0)).find(|a| fondos.iter().all(|f| contraste_de(*a, *f) >= 4.5) && contraste_de(sobre(*a), *a) >= 4.5).unwrap_or(t.texto);
    let a = t.acento;
    t.acento2 = c(a.r + (1.0 - a.r) * 0.45, a.g + (1.0 - a.g) * 0.45, a.b + (1.0 - a.b) * 0.45, 1.0);
    t
}

/// Los temas con version clara y oscura cambian con el modo de Windows.
static SEGUIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn fijar_seguir(si: bool) {
    SEGUIR.store(si, std::sync::atomic::Ordering::Relaxed);
}

/// El tema como se usa dentro del notch. El notch es negro salvo en Mapple: ahi adentro los temas
/// claros dibujaban su tinta oscura sobre negro y no se leia nada.
pub fn para_notch(mut t: Tema) -> Tema {
    if t.claro && !t.refinado {
        if t.clasico {
            t.acento = t.acento2;
        }
        t.texto = c(1.0, 1.0, 1.0, 1.0);
        t.claro = false;
        t.clasico = false;
        t.superficie = Superficie::Plana;
        t.sombra_dura = false;
        t.grosor = 1.0;
        t.panel_arriba = c(0.06, 0.06, 0.07, 1.0);
        t.panel_abajo = c(0.03, 0.03, 0.035, 1.0);
    }
    t
}

/// Dibuja `f` con el tema del notch y despues deja el que estaba.
pub fn en_notch<R>(id: &str, f: impl FnOnce() -> R) -> R {
    let antes = ACTUAL.with(|a| a.replace(para_notch(por_id(id))));
    let r = f();
    ACTUAL.with(|a| *a.borrow_mut() = antes);
    r
}

/// Letra de las ventanas: la que eligio la persona, salvo en los temas que traen la suya.
pub fn letra(id: &str, elegida: &str) -> String {
    let t = por_id(id);
    if t.refinado && !colores_propios(id) {
        t.fuente.into()
    } else if elegida.trim().is_empty() {
        "Segoe UI Variable Text".into()
    } else {
        elegida.into()
    }
}

/// El mismo color sin transparencia.
pub fn lleno(x: D2D1_COLOR_F) -> D2D1_COLOR_F {
    D2D1_COLOR_F { a: 1.0, ..x }
}

/// Fija el tema con que se dibuja a continuacion.
pub fn fijar(id: &str) {
    let t = por_id(id);
    crate::caracter::fijar(&t);
    ACTUAL.with(|a| *a.borrow_mut() = t);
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

/// Temas de alto contraste: los bordes se dibujan marcados.
pub fn fuerte() -> bool {
    t().id.starts_with("contraste")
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
    if let Some(v) = tm.estados {
        return v[match e {
            Estado::Bien => 0,
            Estado::Aviso => 1,
            Estado::Alerta => 2,
            Estado::Peligro => 3,
            Estado::Info => 4,
            Estado::Extra => 5,
        }];
    }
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
    sobre(t().acento)
}

/// Texto que se lee encima de un relleno de color `a`.
pub fn sobre(a: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let l = 0.2126 * a.r + 0.7152 * a.g + 0.0722 * a.b;
    let (oscuro, claro) = (c(0.06, 0.05, 0.08, 1.0), c(1.0, 1.0, 1.0, 1.0));
    let (uno, otro) = if l > 0.5 { (oscuro, claro) } else { (claro, oscuro) };
    // Con los tonos medios no basta la luz: si no llega a leerse, se usa la otra cuando contrasta mas.
    if contraste_de(uno, a) < 4.5 && contraste_de(otro, a) > contraste_de(uno, a) { otro } else { uno }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn mezcla(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
        c(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
    }

    #[test]
    fn mapple_se_lee() {
        for t in TEMAS.iter().filter(|t| t.refinado) {
            let tarjeta = t.tarjeta.unwrap();
            for fondo in [tarjeta, lleno(t.panel_abajo), lleno(t.panel_arriba)] {
                assert!(contraste_de(t.texto, fondo) >= 7.0, "{}: texto", t.id);
                assert!(contraste_de(mezcla(fondo, t.texto, t.tenue), fondo) >= 4.5, "{}: tenue", t.id);
                assert!(contraste_de(t.acento, fondo) >= 4.5, "{}: acento", t.id);
                for (i, e) in t.estados.unwrap().iter().enumerate() {
                    assert!(contraste_de(*e, fondo) >= 4.5, "{}: estado {i}", t.id);
                }
            }
            assert!(contraste_de(sobre(t.acento), t.acento) >= 4.5, "{}: sobre el acento", t.id);
            // Sobre el vidrio, aunque atras haya blanco o negro puro.
            for atras in [0.0, 1.0] {
                for v in [t.barra, t.panel_arriba, t.panel_abajo] {
                    let f = mezcla(c(atras, atras, atras, 1.0), v, v.a);
                    assert!(contraste_de(mezcla(f, t.texto, t.tenue), f) >= 4.5, "{}: vidrio sobre {atras}", t.id);
                }
            }
        }
    }

    /// Con cualquier color elegido, por raro que sea, los botones y los enlaces se leen.
    #[test]
    fn cualquier_color_de_mapple_se_lee() {
        let listos = COLORES_MAPPLE.iter().flat_map(|x| [x.2, x.3]);
        for v in listos.chain([0x000000, 0xFFFFFF, 0xFFFF00, 0x0000FF, 0x00FF00, 0xFF0000, 0x00FFFF, 0x808080, 0x123456]) {
            for t in TEMAS.iter().filter(|t| t.refinado) {
                let n = con_acento(*t, de_hex(v));
                for f in [n.tarjeta.unwrap(), lleno(n.panel_abajo), lleno(n.barra)] {
                    assert!(contraste_de(n.acento, f) >= 4.5, "{} con {v:06X}", t.id);
                }
                assert!(contraste_de(sobre(n.acento), n.acento) >= 4.5, "{} con {v:06X}: letra encima", t.id);
            }
        }
        // Los de la lista ya se leen: se usan tal cual.
        for x in COLORES_MAPPLE {
            for t in TEMAS.iter().filter(|t| t.refinado) {
                let v = de_hex(if t.claro { x.2 } else { x.3 });
                assert_eq!(con_acento(*t, v).acento, v, "{} en {}", x.1, t.id);
            }
        }
        // Los demas temas no tienen color que elegir.
        assert_eq!(con_color(TEMAS[1]).acento, TEMAS[1].acento);
    }

    #[test]
    fn mapple_va_despues_de_vantel() {
        let ids: Vec<&str> = TEMAS.iter().take(4).map(|t| t.id).collect();
        assert_eq!(ids, ["notched", "vantel", "mapple_claro", "mapple_oscuro"]);
    }

    /// Vantel Premium va justo despues de Mapple, y solo Mapple deja elegir su color.
    #[test]
    fn premium_va_despues_de_mapple() {
        let ids: Vec<&str> = TEMAS.iter().skip(4).take(2).map(|t| t.id).collect();
        assert_eq!(ids, ["premium_oscuro", "premium_claro"]);
        assert!(TEMAS.iter().filter(|t| t.id.starts_with("premium")).all(|t| t.refinado && !con_color_elegible(t)));
        assert!(con_color_elegible(&TEMAS[2]) && con_color_elegible(&TEMAS[3]));
    }

    #[test]
    fn mapple_tiene_sus_dos_versiones() {
        for t in TEMAS.iter() {
            let Some(p) = t.par else { continue };
            let o = TEMAS.iter().find(|x| x.id == p).unwrap();
            assert_eq!(o.par, Some(t.id));
            assert_ne!(o.claro, t.claro);
        }
        // Siguiendo a Windows (en las pruebas, claro) la oscura pasa a la clara; los demas temas no cambian.
        // Va en un solo bloque porque el ajuste es del proceso entero.
        assert_eq!(por_id("mapple_oscuro").id, "mapple_oscuro");
        assert_eq!(por_id("neon").id, "neon");
    }

    /// Todo es premium: cada tema trae sus superficies y colores de estado; los modernos van por la
    /// via refinada (y por eso pasan las pruebas de contraste de arriba). El predeterminado sigue siendo Vantel.
    #[test]
    fn todos_premium() {
        for t in TEMAS.iter() {
            assert!(t.tarjeta.is_some() && t.estados.is_some(), "{}", t.id);
        }
        let estilo: Vec<&str> = TEMAS.iter().filter(|t| !t.refinado).map(|t| t.id).collect();
        assert_eq!(estilo, ["cristal", "clasico", "fosforo", "bruto"]);
        assert_eq!(TEMAS[1].id, "vantel");
    }

    #[test]
    fn el_notch_se_lee_con_temas_claros() {
        for t in TEMAS.iter() {
            let n = para_notch(*t);
            let fondo = if n.refinado { lleno(n.barra) } else { c(0.0, 0.0, 0.0, 1.0) };
            assert!(contraste_de(n.texto, fondo) >= 7.0, "{}: texto", t.id);
            assert!(contraste_de(n.acento, fondo) >= 3.0, "{}: acento", t.id);
        }
    }

    /// La letra incluida se encuentra con el nombre que usa Mapple.
    #[test]
    fn inter_se_encuentra() {
        let Ok(g) = crate::render::Gpu::new() else { return eprintln!("saltada: sin tarjeta gráfica") };
        let col = crate::render::coleccion_inter(&g.dwrite).unwrap();
        let (mut i, mut hay) = (0, false.into());
        unsafe { col.FindFamilyName(&windows::core::HSTRING::from(INTER), &mut i, &mut hay) }.unwrap();
        assert!(hay.as_bool());
    }
}

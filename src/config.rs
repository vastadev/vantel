//! Configuracion de Vantel en %APPDATA%\Vantel\config.toml (se crea con valores por defecto).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Barra {
    /// Forma de la barra en cualquier tema: "tema" (la del tema), "barra" (completa),
    /// "islas" (una capsula por zona) o "pastillas" (una por widget).
    pub forma: String,
    /// Alto de la barra en pixeles (a 100 % de escala).
    pub alto: u32,
    /// Tamano de los desplegables de los widgets (1 = como antes; 1.15 de fabrica, mas legible).
    pub escala_paneles: f32,
    /// Color de fondo en formato #RRGGBB.
    pub color: String,
    /// Opacidad del fondo, de 0.0 (invisible) a 1.0 (solido).
    pub opacidad: f32,
    /// Radio de las esquinas en pixeles.
    pub radio: f32,
    pub margen_arriba: u32,
    pub margen_abajo: u32,
    pub margen_izquierda: u32,
    pub margen_derecha: u32,
    /// Fuente usada en toda la barra y sus menus.
    pub fuente: String,
    pub tamano_fuente: f32,
    /// Color del texto e iconos en formato #RRGGBB.
    pub color_texto: String,
    /// Reserva espacio para que las ventanas maximizadas no queden debajo.
    pub reservar_espacio: bool,
    /// La barra queda en el escritorio, debajo de las ventanas (no reserva espacio). Ctrl+Alt+B la
    /// trae al frente.
    pub solo_escritorio: bool,
    /// Se esconde en el borde de arriba: "nunca", "siempre" o "maximizada" (solo con una ventana
    /// maximizada). Escondida no reserva espacio.
    pub ocultar: String,
    /// Con una ventana maximizada, el fondo pasa a solido.
    pub solida_max: bool,
    pub todos_los_monitores: bool,
    /// Descargar e instalar sola las actualizaciones (con aviso y cuenta regresiva).
    pub actualizaciones_auto: bool,
    /// Separacion entre widgets en pixeles.
    pub espaciado: u32,
    /// Margen interno de cada widget (izquierda y derecha) en pixeles.
    pub relleno: u32,
    /// Ya no se usa: el espacio se calcula solo. Se conserva para leer configs viejas.
    pub ajuste_reserva: i32,
    /// Estilo visual: "vantel", "cristal" o "islas".
    pub estilo: String,
    /// En los temas con version clara y oscura (Mapple), usar la que corresponda al modo de Windows.
    pub seguir_windows: bool,
    /// Color de Mapple: vacio (arce), una clave de tema::COLORES_MAPPLE o «#RRGGBB».
    pub color_mapple: String,
}

/// Estilos de barra disponibles: (id, nombre, descripcion).
#[allow(dead_code)]
pub const ESTILOS_BARRA: [(&str, &str, &str); 4] = [
    ("vantel", "Vantel", "Sobria y sólida, con esquinas suaves. La de siempre, más fina."),
    ("cristal", "Cristal", "Translúcida con desenfoque real del fondo, de borde a borde, como la barra de macOS."),
    ("islas", "Islas", "Cada grupo de widgets flota en su propia cápsula, como Zebar o las barras de Linux."),
    ("hype", "Hype", "Módulos flotantes oscuros con el borde degradado cian a verde."),
];

impl Barra {
    /// Cambia solo el estilo visual; el alto, los colores, los bordes y los margenes del usuario se respetan.
    pub fn usar_estilo(&mut self, estilo: &str) {
        self.estilo = estilo.into();
    }
}

impl Default for Barra {
    fn default() -> Self {
        Self {
            forma: "tema".into(),
            alto: 34,
            escala_paneles: 1.15,
            color: "#0C0C0F".into(),
            opacidad: 0.92,
            radio: 0.0,
            margen_arriba: 6,
            margen_abajo: 0,
            margen_izquierda: 8,
            margen_derecha: 8,
            fuente: "Segoe UI Variable Text".into(),
            tamano_fuente: 13.0,
            color_texto: "#FFFFFF".into(),
            reservar_espacio: true,
            solo_escritorio: false,
            ocultar: "nunca".into(),
            solida_max: false,
            seguir_windows: false,
            color_mapple: String::new(),
            estilo: "vantel".into(),
            todos_los_monitores: true,
            actualizaciones_auto: true,
            espaciado: 4,
            relleno: 8,
            ajuste_reserva: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reloj {
    pub activo: bool,
    pub formato_24h: bool,
    pub mostrar_segundos: bool,
    pub dia_semana: bool,
    pub fecha: bool,
    pub anio: bool,
}

impl Default for Reloj {
    fn default() -> Self {
        Self { activo: true, formato_24h: false, mostrar_segundos: false, dia_semana: false, fecha: false, anio: false }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Iconos {
    /// Estilo de iconos (ver iconos::ESTILOS).
    pub estilo: String,
    pub tamano: f32,
    /// "blanco", "solido" o "consumo".
    pub modo_color: String,
    pub color: String,
    pub opacidad: f32,
}

impl Default for Iconos {
    fn default() -> Self {
        Self { estilo: "phosphor".into(), tamano: 16.0, modo_color: "blanco".into(), color: "#2FA866".into(), opacidad: 1.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Widget {
    pub id: String,
    pub activo: bool,
    /// "izquierda", "centro", "derecha" o "flecha" (dentro del panel de la flecha).
    pub zona: String,
    pub icono: String,
    pub mostrar_icono: bool,
    pub mostrar_texto: bool,
    /// Que muestra el texto (ver `formatos`).
    pub formato: String,
    /// Estilo de iconos de este widget. Vacio = el de fabrica.
    pub estilo_icono: String,
    /// Color propio del icono de este widget (hex). Vacio = el color general de los iconos.
    pub color_icono: String,
}

impl Default for Widget {
    fn default() -> Self {
        Self { id: String::new(), activo: true, zona: "derecha".into(), icono: "circulo".into(), mostrar_icono: true, mostrar_texto: true, formato: String::new(), estilo_icono: String::new(), color_icono: String::new() }
    }
}

pub struct Def {
    pub id: &'static str,
    pub nombre: &'static str,
    pub icono: &'static str,
    pub zona: &'static str,
    pub ver_icono: bool,
    pub ver_texto: bool,
    pub activo: bool,
}

const fn def(id: &'static str, nombre: &'static str, icono: &'static str, zona: &'static str, ver_icono: bool, ver_texto: bool, activo: bool) -> Def {
    Def { id, nombre, icono, zona, ver_icono, ver_texto, activo }
}

/// Widgets disponibles.
pub const CATALOGO: [Def; 43] = [
    def("reloj", "Reloj y calendario", "reloj", "centro", false, true, true),
    def("cpu", "Procesador (CPU)", "cpu", "derecha", true, true, true),
    def("gpu", "Tarjeta gráfica (GPU)", "gpu", "derecha", true, true, true),
    def("ram", "Memoria (RAM)", "ram", "derecha", true, true, true),
    def("discos", "Discos", "disco", "derecha", true, false, true),
    def("energia", "Plan de energía", "velocimetro", "derecha", true, false, true),
    def("bateria", "Batería", "bateria", "derecha", true, true, true),
    def("sonido", "Volumen", "volumen", "derecha", true, false, false),
    def("microfono", "Micrófono", "microfono", "derecha", true, false, false),
    def("red", "Velocidad de red", "bajada", "derecha", true, true, false),
    def("wifi", "Internet (Wi-Fi o cable)", "wifi", "derecha", true, false, false),
    def("usb", "Expulsar USB", "usb", "derecha", true, false, false),
    def("idioma", "Idioma del teclado", "teclado", "derecha", false, true, false),
    def("clima", "Clima", "sol", "derecha", true, true, false),
    def("cuenta", "Cuenta regresiva", "reloj_arena", "derecha", true, true, false),
    def("media", "Multimedia", "musica", "derecha", true, true, false),
    def("visualizador", "Barra de sonido", "ondas", "derecha", false, false, false),
    def("bluetooth", "Bluetooth", "bluetooth", "derecha", true, false, false),
    def("ventana", "Ventana activa", "ventana", "izquierda", true, true, false),
    def("captura", "Captura de pantalla", "camara", "derecha", true, false, false),
    def("brillo", "Brillo del monitor", "brillo", "derecha", true, false, false),
    def("inicio", "Menú Inicio", "logo_vantel", "izquierda", true, false, true),
    def("alarmas", "Alarmas, temporizador y cronómetro", "alarma", "derecha", true, false, false),
    def("portapapeles", "Portapapeles (historial)", "portapapeles", "derecha", true, false, false),
    def("notas", "Notas", "nota", "derecha", true, false, false),
    def("tareas", "Tareas (lista de pendientes)", "tareas", "derecha", true, false, false),
    def("apps", "Apps abiertas (con vista previa)", "ventana", "izquierda", true, false, false),
    def("procesos", "Procesos (administrador de tareas)", "actividad", "derecha", true, false, false),
    def("activo", "Mantener activo", "sol", "derecha", true, false, false),
    def("bandeja", "Bandeja del sistema (íconos de apps)", "chevron_arriba", "flecha", true, false, true),
    def("escritorios", "Escritorios virtuales", "cuadricula", "izquierda", false, true, false),
    def("nomolestar", "No molestar", "luna", "derecha", true, false, false),
    def("lanzador", "Lanzador de apps (pantalla completa)", "cuadricula", "izquierda", true, false, false),
    def("selector", "Selector de ventanas", "ventana", "izquierda", true, false, false),
    def("actualizaciones", "Actualizaciones de Windows", "reiniciar", "derecha", true, true, false),
    def("paquetes", "Actualizar programas (winget, Scoop, Chocolatey, pip)", "subida", "derecha", true, true, false),
    def("fondos", "Fondo de pantalla (cambiar)", "imagen", "derecha", true, false, false),
    def("horas", "Hora en otras ciudades", "red", "derecha", false, true, false),
    def("propio", "Widget propio 1", "estrella", "derecha", true, true, false),
    def("propio2", "Widget propio 2", "estrella", "derecha", true, true, false),
    def("propio3", "Widget propio 3", "estrella", "derecha", true, true, false),
    def("estante", "Estante de arrastre", "carpeta", "derecha", true, true, false),
    def("separador", "Separador (línea fina entre grupos)", "menu", "derecha", false, false, false),
];

/// Opciones de lo que puede mostrar el texto de cada widget: (clave, nombre visible). La primera es la de fabrica.
pub fn formatos(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "cpu" => &[("porcentaje", "Porcentaje de uso"), ("frecuencia", "Velocidad (GHz)"), ("temperatura", "Temperatura"), ("uso_temperatura", "Uso y temperatura")],
        "gpu" => &[("porcentaje", "Porcentaje de uso"), ("memoria", "Memoria en uso (GB)"), ("temperatura", "Temperatura"), ("uso_temperatura", "Uso y temperatura")],
        "ram" => &[("porcentaje", "Porcentaje de uso"), ("usada", "GB en uso"), ("usada_total", "GB en uso de total")],
        "discos" => &[("porcentaje", "Porcentaje usado"), ("libre", "GB libres"), ("letra_porcentaje", "Letra y porcentaje")],
        "bateria" => &[("porcentaje", "Porcentaje"), ("tiempo", "Tiempo restante")],
        "energia" => &[("nombre", "Nombre del plan")],
        "sonido" | "microfono" => &[("porcentaje", "Porcentaje")],
        "red" => &[("ambas", "Bajada y subida"), ("bajada", "Solo bajada"), ("subida", "Solo subida")],
        "wifi" => &[("nombre", "Nombre de la red"), ("senal", "Intensidad de la señal"), ("velocidad", "Velocidad")],
        "idioma" => &[("corto", "Abreviado (ES)"), ("largo", "Nombre completo")],
        "clima" => &[("temp", "Temperatura"), ("temp_estado", "Temperatura y estado")],
        "cuenta" => &[("dias", "Días"), ("completo", "Días y horas")],
        "media" => &[("titulo_artista", "Canción y artista"), ("titulo", "Solo la canción")],
        "bluetooth" => &[("conectados", "Cantidad conectados"), ("nombre", "Nombre del dispositivo")],
        "ventana" => &[("titulo", "Título de la ventana"), ("app", "Nombre de la app")],
        "brillo" => &[("porcentaje", "Porcentaje")],
        "portapapeles" => &[("cantidad", "Cantidad de elementos"), ("ultimo", "Último copiado")],
        "notas" => &[("cantidad", "Cantidad de notas"), ("ultima", "Última nota")],
        "tareas" => &[("pendientes", "Pendientes"), ("siguiente", "Siguiente tarea")],
        "procesos" => &[("cantidad", "Cantidad de procesos")],
        "escritorios" => &[("numeros", "Números"), ("nombres", "Nombres (si tienen)")],
        "nomolestar" => &[("estado", "Activado o desactivado")],
        "estante" => &[("cantidad", "Cantidad de elementos")],
        _ => &[],
    }
}

/// Iconos que representan a cada widget (el selector solo ofrece estos, en todos los estilos).
pub fn iconos_de(id: &str) -> &'static [&'static str] {
    match id {
        "reloj" => &["reloj", "calendario", "alarma"],
        "activo" => &["sol", "rayo", "monitor", "luna"],
        "cpu" => &["cpu", "chip", "actividad", "velocimetro", "termometro"],
        "gpu" => &["gpu", "monitor", "chip", "termometro"],
        "ram" => &["ram", "chip", "base_datos"],
        "discos" => &["disco", "base_datos"],
        "energia" => &["velocimetro", "rayo", "hoja", "cohete", "enchufe"],
        "bateria" => &["bateria", "bateria_llena", "enchufe"],
        "sonido" => &["volumen"],
        "microfono" => &["microfono"],
        "red" => &["bajada", "actividad", "red", "grafico"],
        "wifi" => &["wifi", "red", "ethernet"],
        "usb" => &["usb"],
        "idioma" => &["teclado", "red"],
        "clima" => &["sol", "nube", "nube_sol"],
        "cuenta" => &["reloj_arena", "calendario", "estrella"],
        "media" => &["musica", "ondas"],
        "visualizador" => &["ondas"],
        "bluetooth" => &["bluetooth"],
        "ventana" => &["ventana", "cuadricula"],
        "captura" => &["camara"],
        "brillo" => &["brillo", "sol"],
        "inicio" => &["logo_vantel", "logo_win11", "logo_win10", "logo_winclasico", "logo_apple", "logo_arch", "logo_pacman", "logo_tux", "logo_ubuntu", "logo_debian", "logo_fedora", "logo_mint", "cuadricula", "casa", "menu", "estrella", "circulo"],
        "alarmas" => &["alarma", "cronometro", "reloj", "reloj_arena", "tomate"],
        "portapapeles" => &["portapapeles", "documento", "nota"],
        "notas" => &["nota", "documento", "estrella"],
        "tareas" => &["tareas", "nota", "estrella"],
        "procesos" => &["actividad", "grafico", "cpu", "tareas"],
        "apps" => &["ventana", "cuadricula"],
        "escritorios" => &["cuadricula", "monitor", "ventana"],
        "nomolestar" => &["luna", "campana"],
        "lanzador" => &["cuadricula", "cohete", "menu"],
        "selector" => &["ventana", "menu", "cuadricula"],
        "actualizaciones" => &["reiniciar", "subida", "estrella"],
        "paquetes" => &["subida", "bajada", "cuadricula", "estrella"],
        "fondos" => &["imagen", "estrella", "monitor"],
        "estante" => &["carpeta", "bajada", "documento", "estrella"],
        "horas" => &["red", "reloj", "luna"],
        "propio" | "propio2" | "propio3" => &["estrella", "terminal", "rayo", "corazon", "nota", "red", "grafico", "actividad", "cohete", "casa", "circulo"],
        _ => &["circulo"],
    }
}

/// Explicacion corta de cada widget, para quien no sabe que hace.
pub fn descripcion_widget(id: &str) -> &'static str {
    match id {
        "reloj" => crate::i18n::tr("La hora y la fecha. Al tocarlo se abre un calendario."),
        "cpu" => crate::i18n::tr("Cuánto está trabajando el procesador."),
        "gpu" => crate::i18n::tr("Cuánto está trabajando la tarjeta gráfica."),
        "ram" => crate::i18n::tr("Cuánta memoria se está usando."),
        "discos" => crate::i18n::tr("Espacio libre en tus discos."),
        "energia" => crate::i18n::tr("Cambia entre ahorro de batería y máximo rendimiento."),
        "bateria" => crate::i18n::tr("Carga de la batería (en notebooks)."),
        "sonido" => crate::i18n::tr("Sube o baja el volumen. También con la rueda del mouse."),
        "microfono" => crate::i18n::tr("Volumen del micrófono y silenciarlo."),
        "red" => crate::i18n::tr("Velocidad de subida y bajada de internet."),
        "wifi" => crate::i18n::tr("Estado de la conexión y redes Wi-Fi cercanas."),
        "usb" => crate::i18n::tr("Expulsa memorias USB de forma segura."),
        "idioma" => crate::i18n::tr("Cambia el idioma del teclado."),
        "clima" => crate::i18n::tr("Temperatura y pronóstico de tu ciudad."),
        "cuenta" => crate::i18n::tr("Cuántos días faltan para una fecha importante."),
        "media" => crate::i18n::tr("La canción o video que suena, con botones para pausar."),
        "visualizador" => crate::i18n::tr("Barras que se mueven con el sonido."),
        "bluetooth" => crate::i18n::tr("Enciende el Bluetooth y conecta audífonos u otros equipos."),
        "ventana" => crate::i18n::tr("El nombre de la ventana que estás usando."),
        "captura" => crate::i18n::tr("Saca una captura de pantalla."),
        "brillo" => crate::i18n::tr("Brillo de tus monitores externos."),
        "inicio" => crate::i18n::tr("Menú con tus carpetas, apps y opciones de apagado."),
        "alarmas" => crate::i18n::tr("Alarmas, temporizador, cronómetro y pomodoro."),
        "portapapeles" => crate::i18n::tr("Lo último que copiaste, para pegarlo de nuevo."),
        "notas" => crate::i18n::tr("Notas rápidas que quedan guardadas."),
        "tareas" => crate::i18n::tr("Una lista de pendientes para marcar."),
        "apps" => crate::i18n::tr("Las apps abiertas; al pasar el mouse ves sus ventanas."),
        "procesos" => crate::i18n::tr("Qué programas usan más procesador y memoria."),
        "activo" => crate::i18n::tr("Un clic y el equipo no se suspende ni apaga la pantalla. Otro clic y vuelve a lo normal."),
        "estante" => crate::i18n::tr("Suelta ahí archivos, textos o enlaces mientras arrastras y después sácalos hacia otra ventana."),
        "horas" => crate::i18n::tr("Qué hora es ahora en las ciudades que elijas."),
        "propio" | "propio2" | "propio3" => crate::i18n::tr("Un texto tuyo o el resultado de una orden, cada cierto tiempo."),
        "paquetes" => crate::i18n::tr("Revisa si tus programas tienen versión nueva (winget, Scoop, Chocolatey y pip) y elige cuáles actualizar."),
        _ => "",
    }
}

/// Grupos para elegir widgets de forma ordenada: (nombre del grupo, widgets).
pub const CATEGORIAS: [(&str, &[&str]); 4] = [
    ("Lo esencial", &["inicio", "reloj", "apps", "sonido", "wifi", "bateria", "activo"]),
    ("Música y sonido", &["media", "visualizador", "microfono", "bluetooth"]),
    ("Productividad", &["alarmas", "notas", "tareas", "portapapeles", "estante", "cuenta", "captura", "clima", "horas", "ventana", "idioma", "propio", "propio2", "propio3"]),
    ("Estado del equipo", &["cpu", "gpu", "ram", "discos", "procesos", "red", "energia", "brillo", "usb"]),
];

pub fn nombre_widget(id: &str) -> &'static str {
    CATALOGO.iter().find(|w| w.id == id).map(|w| crate::i18n::tr(w.nombre)).unwrap_or("Widget")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Clima {
    /// Ubicacion automatica (segun la conexion a internet).
    pub automatico: bool,
    pub ciudad: String,
    pub latitud: f64,
    pub longitud: f64,
}

impl Default for Clima {
    fn default() -> Self {
        Self { automatico: true, ciudad: String::new(), latitud: 0.0, longitud: 0.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Multimedia {
    pub portada: bool,
    pub max_caracteres: u32,
    pub ocultar_sin_musica: bool,
    /// Ancho de la caratula respecto a su alto (1 = cuadrada, 3 = franja ancha recortada).
    pub ancho_portada: f32,
    /// "fondo" (caratula detras del texto, difuminada) o "lado" (caratula al lado del texto).
    pub estilo_portada: String,
    pub opacidad_portada: f32,
}

impl Default for Multimedia {
    fn default() -> Self {
        Self { portada: true, max_caracteres: 30, ocultar_sin_musica: true, ancho_portada: 2.2, estilo_portada: "fondo".into(), opacidad_portada: 0.55 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Visualizador {
    pub barras: u32,
    pub color: String,
    /// true: usa el color de los iconos; false: usa `color`.
    pub usar_color_iconos: bool,
    pub solo_al_reproducir: bool,
    /// Cuanto reacciona al sonido (0,3 a 3).
    pub sensibilidad: f32,
    /// Que tan rapido bajan las barras (0,05 lento a 0,6 rapido).
    pub caida: f32,
}

impl Default for Visualizador {
    fn default() -> Self {
        Self { barras: 16, color: "#2FA866".into(), usar_color_iconos: false, solo_al_reproducir: true, sensibilidad: 1.0, caida: 0.18 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Ventana {
    pub max_caracteres: u32,
}

impl Default for Ventana {
    fn default() -> Self {
        Self { max_caracteres: 40 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Entrada {
    pub nombre: String,
    /// Carpeta, programa, archivo o enlace. Acepta {Escritorio}, {Descargas}, %USERPROFILE%, etc.
    pub ruta: String,
    pub icono: String,
}

impl Default for Entrada {
    fn default() -> Self {
        Self { nombre: "Nueva".into(), ruta: "{Personal}".into(), icono: "carpeta".into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Inicio {
    pub entradas: Vec<Entrada>,
    pub mostrar_sistema: bool,
    pub mostrar_energia: bool,
    /// Programa para abrir carpetas. Vacio = el predeterminado de Windows. Use {ruta} para la carpeta.
    pub explorador: String,
    /// La tecla Windows abre el menu Inicio de Vantel en vez del de Windows.
    pub reemplazar_tecla_windows: bool,
    /// Windows + Shift + S e Imprimir pantalla abren el recorte de Vantel.
    pub recorte_propio: bool,
    /// Combinacion que abre la lista de atajos (ver `atajos::OPCIONES`).
    pub atajo_lista: String,
    /// Combinacion que abre el buscador flotante (ver `atajos::BUSCADOR`).
    pub atajo_buscador: String,
    /// Donde se busca «en la web» (ver `indice::BUSCADORES`) o "propio", con la direccion en `web_propia`.
    pub buscador_web: String,
    pub web_propia: String,
    /// Buscar tambien dentro de los documentos (le pregunta al indice de Windows).
    pub buscar_dentro: bool,
    /// Apps y accesos anclados al menu Inicio (aparte de los del dock).
    pub ancladas: Vec<Entrada>,
    /// Ya se armo la lista de ancladas de fabrica (si el usuario las quita todas, no vuelven).
    pub ancladas_iniciadas: bool,
    /// Ya se anclaron de fabrica las apps de la suite de Vantel (si se desanclan, no vuelven).
    pub suite_iniciada: bool,
    /// El Actualizador (app nueva) ya se anclo una vez en la suite.
    pub suite_actualizador: bool,
    pub suite_medios: bool,
    pub suite_mail: bool,
    /// Vantel Imágenes (app nueva) ya se anclo una vez en la suite.
    pub suite_imagenes: bool,
    /// Apps que el usuario oculto del lanzador (por lo que abren). Se pueden volver a mostrar.
    pub ocultas_lanzador: Vec<String>,
}

impl Default for Inicio {
    fn default() -> Self {
        let e = |n: &str, r: &str, i: &str| Entrada { nombre: n.into(), ruta: r.into(), icono: i.into() };
        Self {
            entradas: vec![
                e(crate::i18n::tr("Carpeta personal"), "{Personal}", "casa"),
                e("Escritorio", "{Escritorio}", "monitor"),
                e("Descargas", "{Descargas}", "bajada"),
                e("Documentos", "{Documentos}", "documento"),
                e(crate::i18n::tr("Imágenes"), "{Imagenes}", "imagen"),
                e("Terminal", "wt.exe", "terminal"),
            ],
            mostrar_sistema: true,
            mostrar_energia: true,
            explorador: String::new(),
            reemplazar_tecla_windows: true,
            recorte_propio: true,
            atajo_lista: "ctrl_alt_k".into(),
            atajo_buscador: "alt_espacio".into(),
            buscador_web: "google".into(),
            web_propia: String::new(),
            buscar_dentro: true,
            ancladas: Vec::new(),
            ancladas_iniciadas: false,
            suite_iniciada: false,
            suite_actualizador: false, suite_medios: false, suite_mail: false, suite_imagenes: false,
            ocultas_lanzador: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Alarma {
    pub nombre: String,
    pub hora: u32,
    pub minuto: u32,
    /// Dias activos, lunes = 0. Vacio = solo una vez.
    pub dias: Vec<u8>,
    pub activa: bool,
}

impl Default for Alarma {
    fn default() -> Self {
        Self { nombre: "Alarma".into(), hora: 7, minuto: 0, dias: vec![0, 1, 2, 3, 4], activa: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarmas {
    pub alarmas: Vec<Alarma>,
    /// Minutos de los botones rapidos del temporizador.
    pub rapidos: Vec<u32>,
    pub pomodoro_trabajo: u32,
    pub pomodoro_descanso: u32,
    pub pomodoro_descanso_largo: u32,
    pub sonido: bool,
}

impl Default for Alarmas {
    fn default() -> Self {
        Self { alarmas: Vec::new(), rapidos: vec![1, 5, 10, 15, 30, 60], pomodoro_trabajo: 25, pomodoro_descanso: 5, pomodoro_descanso_largo: 15, sonido: true }
    }
}

/// Notificaciones de Windows junto al reloj.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notificaciones {
    /// Mostrar cada notificacion nueva como una capsula junto al reloj.
    pub capsula: bool,
    /// Segundos que se ve la capsula.
    pub segundos: u32,
    /// No molestar propio de Vantel (se usa solo si no se pudo cambiar el de Windows).
    pub no_molestar: bool,
    /// Windows no saca su propio aviso: cada notificacion se ve solo en Vantel (ver `banners`).
    pub solo_vantel: bool,
    /// Lista de las ultimas notificaciones en el panel del reloj.
    pub en_reloj: bool,
    /// Sonido al llegar un aviso: "ninguno", "predeterminado", "correo", "mensaje", "recordatorio"
    /// o "propio" (el archivo de `sonido_archivo`).
    pub sonido: String,
    /// Archivo .wav propio para el aviso.
    pub sonido_archivo: String,
    /// Apps (por nombre) que no sacan aviso: quedan igual en la lista.
    pub calladas: Vec<String>,
    /// Minutos antes de un evento del calendario en que se avisa (0 = nunca).
    pub antes_evento: u32,
}

impl Default for Notificaciones {
    fn default() -> Self {
        Self { capsula: true, segundos: 7, no_molestar: false, solo_vantel: false, en_reloj: true, sonido: "predeterminado".into(), sonido_archivo: String::new(), calladas: Vec::new(), antes_evento: 10 }
    }
}

/// Como se mueven las cosas: forma de abrir los paneles y rapidez de las transiciones.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Animacion {
    /// "fluido", "deslizar", "escalar", "desplegar", "fundido" o "ninguna".
    pub apertura: String,
    /// "suave", "normal", "rapida".
    pub velocidad: String,
}

impl Default for Animacion {
    fn default() -> Self {
        Self { apertura: "fluido".into(), velocidad: "normal".into() }
    }
}

impl Animacion {
    /// Milisegundos que tarda un desplegable en abrirse.
    pub fn ms_abrir(&self) -> f32 {
        let base = match self.velocidad.as_str() {
            "suave" => 300.0,
            "rapida" => 150.0,
            _ => 220.0,
        };
        // La gota necesita un poco mas de tiempo para que se lea el estiramiento.
        if self.apertura == "fluido" {
            base * 1.4
        } else {
            base
        }
    }

    /// Cerrar es mas corto que abrir: lo que se va no necesita que lo miren.
    pub fn ms_cerrar(&self) -> f32 {
        self.ms_abrir() * if self.apertura == "fluido" { 0.8 } else { 0.65 }
    }

    /// Rapidez para el motor de animacion (mas alto, mas rapido).
    pub fn rapidez(&self) -> f32 {
        match self.velocidad.as_str() {
            "suave" => 10.0,
            "rapida" => 26.0,
            _ => 16.0,
        }
    }
}

/// Credenciales OAuth propias (Google Cloud, tipo "App de escritorio").
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Google {
    pub cliente_id: String,
    pub cliente_secreto: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Portapapeles {
    /// Guardar lo que se copia. Apagado, Vantel ni lo lee.
    pub activo: bool,
    /// Elementos sin fijar que se conservan.
    pub max_entradas: u32,
    /// Guardar el historial en disco para que siga despues de reiniciar.
    pub guardar: bool,
    /// Largo del ultimo copiado en la barra.
    pub max_caracteres: u32,
    /// Textos que se escriben desde el buscador con una abreviatura.
    pub textos: Vec<TextoGuardado>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TextoGuardado {
    pub abrevia: String,
    pub texto: String,
}

/// Estante de arrastre (lo que se suelta ahi vive en estante.rs).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EstanteCfg {
    /// Vaciarlo al cerrar Vantel. Apagado, se guarda en estante.json (solo rutas y textos).
    pub vaciar_al_cerrar: bool,
}

/// Actualizaciones de programas (paquetes.rs). Se enciende con el widget "paquetes".
/// Vantel Notas (el editor de texto).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct NotasCfg {
    /// Letra del texto ("" = Cascadia Mono).
    pub fuente: String,
    /// Tamano de la letra en puntos (al 100 % de zoom).
    pub tam: f32,
    /// Ancho de la tabulacion en espacios.
    pub tab: u32,
    /// Tab escribe espacios en vez de una tabulacion.
    pub espacios: bool,
}

impl Default for NotasCfg {
    fn default() -> Self {
        Self { fuente: String::new(), tam: 14.0, tab: 4, espacios: false }
    }
}

/// Vantel PDF.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PdfCfg {
    /// Abrir los documentos en modo oscuro.
    pub oscuro: bool,
    /// Volver a la pagina en que se quedo cada archivo.
    pub recordar: bool,
    /// Mostrar el indice al abrir si el documento lo trae.
    pub indice: bool,
    /// Los documentos se abren en pestanas de la misma ventana.
    pub pestanas: bool,
}

impl Default for PdfCfg {
    fn default() -> Self {
        Self { oscuro: false, recordar: true, indice: true, pestanas: true }
    }
}

/// Explorador de archivos de Vantel (Windows 11).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Explorador {
    /// Abrir las carpetas (desde Vantel, el dock y el menu Inicio) con el explorador de Vantel.
    pub predeterminado: bool,
    /// Usar Vantel en lugar del Explorador de Windows en todo el equipo.
    pub reemplazar: bool,
    /// "compacta", "normal" o "comoda".
    pub densidad: String,
    pub ocultos: bool,
    pub extensiones: bool,
    pub carpetas_primero: bool,
    /// Vista de iconos grandes en cuadricula (en vez de detalles).
    pub iconos: bool,
    /// Doble panel (dos carpetas lado a lado).
    pub doble: bool,
    /// Carpetas que se suman al indice de busqueda (ademas de las del usuario y los favoritos).
    pub indice_extra: Vec<String>,
    /// Lado de los iconos en la vista de iconos (puntos). Ctrl + rueda lo cambia.
    pub tam_icono: f32,
    /// Panel de detalles a la derecha (vista previa, datos y hash).
    pub detalles: bool,
    /// Sin carpeta pedida, abrir «Este equipo» (si no, la carpeta personal).
    pub inicio_equipo: bool,
    /// Calcular solo el tamaño de las carpetas que se ven.
    pub tam_auto: bool,
    /// Abrir con las pestañas de la última vez.
    pub recordar: bool,
    /// "" (sin grupos), "tipo", "fecha", "tamano" o "letra".
    pub agrupar: String,
    /// Vista de columnas: la carpeta de arriba a la izquierda y lo elegido a la derecha.
    pub columnas: bool,
    /// Columna con medidas, duración, artista o páginas.
    pub col_detalles: bool,
    /// Rama y cambios de Git.
    pub git: bool,
    /// Comparar cada copia con su original al terminar.
    pub comprobar: bool,
    /// Botones escondidos de la barra de herramientas.
    pub barra_sin: Vec<u8>,
}

impl Default for Explorador {
    fn default() -> Self {
        Self { predeterminado: false, reemplazar: false, densidad: "normal".into(), ocultos: false, extensiones: true, carpetas_primero: true, iconos: false, doble: false, indice_extra: Vec::new(), tam_icono: 96.0, detalles: true, inicio_equipo: true, tam_auto: false, recordar: true, agrupar: String::new(), columnas: false, col_detalles: true, git: false, comprobar: false, barra_sin: Vec::new() }
    }
}

/// Isla dinamica (notch) arriba al centro.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notch {
    pub activo: bool,
    /// "burbujas": la barra queda en dos islas (izquierda y derecha) con el notch al centro.
    /// "solo": no hay barra, solo el notch. "barra": barra continua con el notch al centro.
    pub barra: String,
    /// Como se abre: "clic", "hover" (al pasar el mouse) o "espera" (pasar el mouse y esperar un poco).
    pub abrir: String,
    pub hora: bool,
    pub segundos: bool,
    pub fecha: bool,
    /// Cuando suena musica: caratula a la izquierda y ondas a la derecha.
    pub caratula: bool,
    pub ondas: bool,
    /// La lista de notificaciones al final de la pestaña principal.
    pub lista_avisos: bool,
    /// Lo que aparece un momento y vuelve a reposo.
    pub avisos: bool,
    pub volumen: bool,
    pub cancion: bool,
    /// Solo musica: los videos de redes sociales y los clips cortos del navegador no cuentan.
    pub solo_musica: bool,
    /// Se esconde en el borde y aparece al acercar el mouse o cuando tiene algo que avisar.
    pub ocultar: bool,
    /// Junto a la hora: cuanto falta de lo que hacen las apps de Vantel.
    pub en_vivo: bool,
    /// Un punto cuando alguna app usa la camara (verde) o el microfono (naranjo).
    pub uso: bool,
    /// La letra de la cancion en la pestaña Musica. Manda titulo, artista y duracion a LRCLIB.
    pub letra: bool,
    pub brillo: bool,
    /// Aparece un momento al conectar audifonos Bluetooth o un USB.
    pub dispositivos: bool,
    /// Dispositivos Bluetooth (por nombre) que no avisan al conectarse ni desconectarse.
    pub disp_silenciados: Vec<String>,
    /// Segundos que dura lo momentaneo.
    pub duracion: f32,
    /// Widgets que viven dentro del notch abierto (pestañas), en orden.
    pub widgets: Vec<String>,
    /// Version de la lista de widgets (para sumar las pestañas nuevas una sola vez).
    #[serde(default)]
    pub widgets_v: u32,
    /// "Inter" (incluida en Vantel) o cualquier fuente del sistema.
    pub fuente: String,
    /// Opacidad del negro del notch (0.5 a 1).
    pub opacidad: f32,
    /// Exageracion del efecto liquido (0 = sobrio, 1 = normal, 2 = mucho).
    pub liquido: f32,
    /// Colores automaticos (del fondo de pantalla): el acento de Vantel.
    pub colores_auto: bool,
    /// Color del notch (#RRGGBB). Negro de fabrica.
    pub color: String,
    /// El notch toma un tinte oscuro del fondo de pantalla.
    pub auto_notch: bool,
    /// La barra toma un tinte del fondo de pantalla.
    pub auto_barra: bool,
    /// El dock toma un tinte oscuro del fondo de pantalla.
    pub auto_dock: bool,
}

impl Default for Notch {
    fn default() -> Self {
        Self {
            activo: false,
            barra: "barra".into(),
            abrir: "clic".into(),
            hora: true,
            segundos: false,
            fecha: false,
            caratula: true,
            ondas: true,
            lista_avisos: true,
            avisos: true,
            en_vivo: true,
            uso: true,
            letra: false,
            volumen: true,
            cancion: true,
            solo_musica: true,
            ocultar: false,
            brillo: true,
            dispositivos: true,
            disp_silenciados: Vec::new(),
            duracion: 2.5,
            widgets: vec!["control".into(), "interruptores".into(), "bluetooth_nt".into(), "musica".into(), "selector".into(), "reloj".into(), "alarmas".into(), "portapapeles_nt".into(), "estante".into(), "mas".into()],
            widgets_v: 1,
            fuente: "Inter".into(),
            opacidad: 0.94,
            liquido: 1.0,
            colores_auto: false,
            color: "#000000".into(),
            auto_notch: false,
            auto_barra: true,
            auto_dock: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Paquetes {
    /// Horas entre una revision y otra. 0 = solo cuando se pide.
    pub cada_horas: u32,
    pub winget: bool,
    pub scoop: bool,
    pub choco: bool,
    pub pip: bool,
    /// winget: incluir programas cuya version instalada no se conoce.
    pub desconocidos: bool,
    /// Avisar en la barra cuando hay actualizaciones nuevas.
    pub avisar: bool,
    /// Actualizar solo todo lo encontrado (lo ignorado nunca).
    pub auto: bool,
    /// Programas que no se ofrecen nunca ("fuente:id").
    pub ignorados: Vec<String>,
}

impl Default for Paquetes {
    fn default() -> Self {
        Self { cada_horas: 6, winget: true, scoop: true, choco: true, pip: true, desconocidos: true, avisar: true, auto: false, ignorados: Vec::new() }
    }
}

impl Default for EstanteCfg {
    fn default() -> Self {
        Self { vaciar_al_cerrar: true }
    }
}

impl Default for Portapapeles {
    fn default() -> Self {
        Self { activo: true, max_entradas: 50, guardar: true, max_caracteres: 20, textos: Vec::new() }
    }
}

/// Fondo de pantalla de Vantel: una imagen, un video, una carpeta que rota, o un fondo generado
/// con formas en movimiento. Sobre cualquiera se puede sumar la animacion, el desenfoque y el oscurecido.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Fondos {
    /// Usar el fondo de Vantel (si no, queda el de Windows).
    pub activo: bool,
    /// "generado", "imagen", "video" o "carpeta".
    pub tipo: String,
    /// Imagen o video elegido (tipos "imagen" y "video").
    pub archivo: String,
    /// Carpeta con imagenes y videos (tipo "carpeta"). Vacia = Imagenes del usuario.
    pub carpeta: String,
    /// En una carpeta: ir cambiando solo. Si no, queda el actual hasta hacer clic en el widget.
    pub rotar: bool,
    /// Minutos entre un cambio y otro al rotar.
    pub cada_min: u32,
    /// Estilo listo del que se partio (solo para marcarlo en Configurar).
    pub estilo: String,
    /// Formas en movimiento: "ninguna", "aurora", "burbujas", "ondas", "particulas" o "degradado".
    pub animacion: String,
    /// Colores de las formas (hex).
    pub colores: Vec<String>,
    /// Color de fondo del tipo "generado".
    pub color_fondo: String,
    /// Cuantas formas.
    pub cantidad: u32,
    /// Rapidez del movimiento (1 = normal).
    pub velocidad: f32,
    /// Tamano de las formas (1 = normal).
    pub tamano: f32,
    /// Opacidad de las formas (0 a 1).
    pub opacidad: f32,
    /// Desenfoque en pixeles (0 = nitido).
    pub desenfoque: f32,
    /// Capa negra encima (0 a 0.9).
    pub oscuridad: f32,
    /// Cuadros por segundo de la animacion y del video (menos = mas liviano).
    pub fps: u32,
    /// Definicion del dibujo: "baja", "media", "alta" o "ultra" (mas alta, mas trabajo para la grafica).
    pub calidad: String,
    /// Pausar el movimiento mientras una app ocupa toda la pantalla.
    pub pausar_completa: bool,
    /// Esconder los iconos del escritorio (como Ver > Mostrar iconos del escritorio).
    pub ocultar_iconos: bool,
    /// Se sube desde Configurar para pedir "el siguiente ahora".
    pub salto: u32,
    /// Clic derecho en el escritorio vacio: menu de Vantel en vez del de Windows.
    pub menu_propio: bool,
    /// Capas de olas con el cielo casi negro y las olas mas profundas.
    pub olas_oscuras: bool,
}

impl Default for Fondos {
    fn default() -> Self {
        Self {
            activo: false,
            tipo: "generado".into(),
            archivo: String::new(),
            carpeta: String::new(),
            rotar: true,
            cada_min: 30,
            estilo: "vantel".into(),
            animacion: "capas".into(),
            colores: vec!["#0B2B1E".into(), "#1F5E3A".into(), "#4E9A5B".into(), "#A8D98A".into()],
            color_fondo: "#0B2B1E".into(),
            cantidad: 5,
            velocidad: 0.5,
            tamano: 1.0,
            opacidad: 1.0,
            desenfoque: 0.0,
            oscuridad: 0.0,
            fps: 30,
            calidad: "alta".into(),
            pausar_completa: true,
            ocultar_iconos: false,
            salto: 0,
            menu_propio: false,
            olas_oscuras: false,
        }
    }
}

/// Un widget de la barra hecho por la persona.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Propio {
    /// Muestra lo que responde `orden`; si no, `texto`.
    pub es_orden: bool,
    pub texto: String,
    pub orden: String,
    /// Segundos entre una vez y la siguiente.
    pub cada: u32,
    /// Que se abre al hacer clic: un programa, una carpeta o una pagina.
    pub clic: String,
}

impl Default for Propio {
    fn default() -> Self {
        Self { es_orden: false, texto: String::new(), orden: String::new(), cada: 60, clic: String::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EnEscritorio {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub escala: f32,
}

impl Default for EnEscritorio {
    fn default() -> Self {
        Self { id: String::new(), x: 60, y: 80, escala: 1.0 }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Horas {
    pub nombre: String,
    /// La zona, con el nombre que le da Windows («Tokyo Standard Time»).
    pub zona: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Cuenta {
    pub titulo: String,
    /// "AAAA-MM-DD HH:MM"
    pub fecha: String,
    /// Cada año vuelve a empezar (un cumpleaños, el año nuevo).
    pub anual: bool,
}

impl Cuenta {
    /// Segundos que faltan. Las que se repiten cada año pasan solas a la siguiente, un dia despues de llegar.
    pub fn faltan(&self) -> Option<i64> {
        let s = crate::segundos_hasta(&self.fecha)?;
        // El año nuevo que venia de fabrica no decia que se repite.
        if s > -86_400 || !(self.anual || self.fecha.trim().ends_with("-01-01 00:00")) {
            return Some(s);
        }
        let (a, resto) = self.fecha.trim().split_once('-')?;
        let a = a.parse::<i32>().ok()?;
        (1..400).find_map(|k| crate::segundos_hasta(&format!("{}-{resto}", a + k)).filter(|s| *s > -86_400))
    }
}

impl Default for Cuenta {
    fn default() -> Self {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        Self { titulo: crate::i18n::tr("Año nuevo").into(), fecha: format!("{}-01-01 00:00", t.wYear + 1), anual: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Energia {
    /// Planes que se recorren al hacer clic. Vacio = todos los del equipo.
    pub planes: Vec<String>,
}

impl Default for Energia {
    fn default() -> Self {
        Self { planes: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    /// Idioma de la interfaz (1.0.0): "en", "es", "pt", "zh", "ru", "de", "fr" o "ja". Vacio = el de Windows.
    pub idioma: String,
    /// Las apps se llaman «Notas» en vez de «Vantel Notas».
    #[serde(default)]
    pub nombres_cortos: bool,
    pub barra: Barra,
    /// Apariencia global, por encima del tema (ver `aspecto`).
    pub aspecto: crate::aspecto::Aspecto,
    /// Apps que no estan instaladas o activas (ver `modulos`).
    pub modulos: crate::modulos::Modulos,
    pub reloj: Reloj,
    pub iconos: Iconos,
    pub energia: Energia,
    pub clima: Clima,
    pub cuenta: Cuenta,
    /// Los widgets «propio», «propio2» y «propio3».
    pub propios: Vec<Propio>,
    /// Widgets puestos sobre el fondo de pantalla.
    pub escritorio: Vec<EnEscritorio>,
    /// Otras ciudades, para el widget de la hora.
    pub horas: Vec<Horas>,
    pub multimedia: Multimedia,
    pub visualizador: Visualizador,
    pub ventana: Ventana,
    pub inicio: Inicio,
    pub alarmas: Alarmas,
    pub portapapeles: Portapapeles,
    pub estante: EstanteCfg,
    pub paquetes: Paquetes,
    pub notch: Notch,
    pub explorador: Explorador,
    #[serde(default)]
    pub notas: NotasCfg,
    #[serde(default)]
    pub pdf: PdfCfg,
    pub google: Google,
    pub animacion: Animacion,
    pub notificaciones: Notificaciones,
    pub widgets: Vec<Widget>,
    pub fondos: Fondos,
    /// Barra de tareas propia de Vantel (todavia no existe: solo se guardan las opciones).
    pub barra_tareas: BarraTareas,
    /// Tamaño propio de cada desplegable (1 = el general). Se cambia arrastrando su borde de abajo.
    #[serde(default)]
    pub tamanos: std::collections::BTreeMap<String, f32>,
}

impl Config {
    /// Escala del desplegable `id`: la general por la suya.
    pub fn escala_panel(&self, id: &str) -> f32 {
        self.barra.escala_paneles.clamp(0.8, 1.6) * self.tamanos.get(clave_panel(id)).copied().unwrap_or(1.0).clamp(PANEL_MIN, PANEL_MAX)
    }
}

pub const PANEL_MIN: f32 = 0.5;
pub const PANEL_MAX: f32 = 2.0;

/// Todas las vistas previas de apps comparten su tamaño.
pub fn clave_panel(id: &str) -> &str {
    if id.starts_with("app:") {
        "app"
    } else {
        id
    }
}

/// Opciones de la futura barra de tareas de Vantel. Tema, letra, iconos y colores se comparten
/// con la barra superior; aqui va solo lo propio de la barra de tareas.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BarraTareas {
    /// Usar la barra de tareas de Vantel.
    pub activa: bool,
    /// Ocultar la barra de tareas de Windows mientras se usa la de Vantel.
    pub ocultar_windows: bool,
    /// "abajo", "izquierda" o "derecha".
    pub posicion: String,
    /// "centro" o "izquierda".
    pub alineacion: String,
    pub alto: u32,
    pub mostrar_nombres: bool,
    pub agrupar: bool,
    pub vista_previa: bool,
    /// Ocultar el dock solo: aparece al llevar el mouse al borde de abajo. Oculto no reserva espacio.
    pub ocultar_auto: bool,
    pub todos_los_monitores: bool,
    /// Monitor elegido cuando no esta en todos (nombre que le da Windows, por ejemplo DISPLAY2). Vacio = el principal.
    pub monitor_dock: String,
    /// En cada monitor, solo las apps que estan en ese monitor.
    pub solo_su_monitor: bool,
    pub boton_inicio: bool,
    pub reloj: bool,
    pub bandeja: bool,
    /// Reservar el espacio del dock para que las ventanas maximizadas no queden debajo.
    pub reservar_espacio: bool,
    /// Mostrar tambien las apps abiertas que no estan ancladas.
    pub mostrar_abiertas: bool,
    /// Animacion al pasar el mouse: "agrandar", "levantar", "rebote", "brillo" o "ninguna".
    pub animacion_hover: String,
    /// Cuanto crece el icono con "agrandar" (1,6 = 60 % mas grande).
    pub aumento: f32,
    /// Animacion al abrir una app: "rebote", "crecer", "deslizar", "aparecer" o "ninguna".
    pub animacion_apertura: String,
    /// Animacion al minimizar una app: "hundir", "achicar" o "ninguna".
    pub animacion_minimizar: String,
    /// Como se ven los iconos: "original", "mapple", "placa", "placa_color" o "circulo".
    pub estilo_iconos: String,
    /// Elementos fijos del dock, en orden: apps, accesos, separadores y la papelera.
    pub anclados: Vec<Anclado>,
    /// Espacio entre los iconos del dock (px a 100 % de escala).
    pub espacio_iconos: u32,
    /// Distancia entre el dock y el borde de abajo de la pantalla (px a 100 % de escala).
    pub distancia_borde: u32,
    /// Icono elegido para cada app (la clave es la de la app). Valores: "exe:<ruta>|<n>" (otro icono
    /// del mismo programa), "glifo:<estilo>:<icono>" (un simbolo de Vantel) o "archivo:<ruta>"
    /// (una imagen propia). Sin entrada = el icono original.
    pub iconos_apps: std::collections::BTreeMap<String, String>,
    /// Ya se trajeron los anclados de la barra de tareas de Windows (se hace una sola vez).
    pub anclados_importados: bool,
    /// "flotante" (pastilla separada del borde) o "notch" (pegado abajo, con orejas curvas, como
    /// el notch de arriba pero invertido).
    pub forma: String,
    /// Color de fondo del dock (#RRGGBB). Vacio = el de la barra.
    pub color: String,
    /// Opacidad del fondo del dock (0 a 1).
    pub opacidad: f32,
}

/// Elemento fijo del dock.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Anclado {
    /// "app" (programa o acceso), "separador" o "papelera".
    pub tipo: String,
    pub nombre: String,
    /// Lo que se abre al hacer clic: un programa, carpeta, archivo o "shell:AppsFolder\..." para apps de la Store.
    pub ruta: String,
    /// Clave para reconocer sus ventanas abiertas (ruta del programa en minusculas).
    pub clave: String,
    /// Icono del boton Inicio (uno de los logos, por ejemplo "logo_win11").
    pub icono: String,
    /// Las apps de un "grupo".
    pub dentro: Vec<Anclado>,
}

impl Anclado {
    pub fn separador() -> Self {
        Self { tipo: "separador".into(), ..Default::default() }
    }
    pub fn inicio() -> Self {
        Self { tipo: "inicio".into(), nombre: "Inicio".into(), icono: "logo_vantel".into(), ..Default::default() }
    }
    pub fn papelera() -> Self {
        Self { tipo: "papelera".into(), nombre: crate::i18n::tr("Papelera de reciclaje").into(), ..Default::default() }
    }
}

impl Default for BarraTareas {
    fn default() -> Self {
        Self {
            activa: false,
            ocultar_windows: true,
            posicion: "abajo".into(),
            alineacion: "centro".into(),
            alto: 48,
            mostrar_nombres: false,
            agrupar: true,
            vista_previa: true,
            ocultar_auto: false,
            todos_los_monitores: true,
            monitor_dock: String::new(),
            solo_su_monitor: false,
            boton_inicio: true,
            reloj: true,
            bandeja: true,
            reservar_espacio: true,
            mostrar_abiertas: true,
            animacion_hover: "agrandar".into(),
            aumento: 1.6,
            animacion_apertura: "rebote".into(),
            animacion_minimizar: "hundir".into(),
            estilo_iconos: "original".into(),
            anclados: vec![Anclado::inicio(), Anclado::separador(), Anclado::papelera()],
            espacio_iconos: 10,
            distancia_borde: 0,
            iconos_apps: Default::default(),
            anclados_importados: false,
            forma: "flotante".into(),
            color: String::new(),
            opacidad: 0.92,
        }
    }
}

/// La configuracion de fabrica: el perfil Vantel, elegido por el autor como lo que recibe
/// la gente nueva. Es su configuracion real sin datos personales: barra, dock,
/// fondo de escritorio, iconos, colores y widgets. Si el texto no calza con esta version
/// del codigo, se arma a mano como antes.
pub const PERFIL_VANTEL_TOML: &str = r##"# Perfil Vantel: configuracion de fabrica. Es la configuracion real del
# autor sin datos personales; es lo primero que ve una instalacion nueva.
# Configuracion de Vantel. Los cambios se aplican al guardar.

version = 10

[barra]
forma = "tema"
alto = 30
color = "#000000"
opacidad = 0.79
radio = 0.0
margen_arriba = 0
margen_abajo = 0
margen_izquierda = 0
margen_derecha = 0
fuente = "Segoe UI Variable Text"
tamano_fuente = 13.0
color_texto = "#FFFFFF"
reservar_espacio = true
solo_escritorio = false
todos_los_monitores = true
actualizaciones_auto = true
espaciado = 0
relleno = 7
ajuste_reserva = 0
estilo = "vantel"

[reloj]
activo = true
formato_24h = false
mostrar_segundos = false
dia_semana = true
fecha = true
anio = false

[iconos]
estilo = "phosphor_fill"
tamano = 16.0
modo_color = "solido"
color = "#00D87B"
opacidad = 1.0

[energia]
planes = []

[clima]
automatico = true
ciudad = ""
latitud = 0.0
longitud = 0.0

[cuenta]
titulo = "Año nuevo"
fecha = "2027-01-01 00:00"

[multimedia]
portada = true
max_caracteres = 30
ocultar_sin_musica = true
ancho_portada = 2.2
estilo_portada = "fondo"
opacidad_portada = 0.55

[visualizador]
barras = 16
color = "#2FA866"
usar_color_iconos = false
solo_al_reproducir = true
sensibilidad = 1.0
caida = 0.18

[ventana]
max_caracteres = 40

[inicio]
mostrar_sistema = true
mostrar_energia = true
explorador = ""
reemplazar_tecla_windows = true
ancladas_iniciadas = false
ocultas_lanzador = []

[[inicio.entradas]]
nombre = "Carpeta personal"
ruta = "{Personal}"
icono = "casa"

[[inicio.entradas]]
nombre = "Escritorio"
ruta = "{Escritorio}"
icono = "monitor"

[[inicio.entradas]]
nombre = "Descargas"
ruta = "{Descargas}"
icono = "bajada"

[[inicio.entradas]]
nombre = "Documentos"
ruta = "{Documentos}"
icono = "documento"

[[inicio.entradas]]
nombre = "Imágenes"
ruta = "{Imagenes}"
icono = "imagen"

[[inicio.entradas]]
nombre = "Terminal"
ruta = "wt.exe"
icono = "terminal"

[alarmas]
alarmas = []
rapidos = [
    1,
    5,
    10,
    15,
    30,
    60,
]
pomodoro_trabajo = 25
pomodoro_descanso = 5
pomodoro_descanso_largo = 15
sonido = true

[portapapeles]
max_entradas = 50
guardar = true
max_caracteres = 20

[google]
cliente_id = ""
cliente_secreto = ""

[animacion]
apertura = "fluido"
velocidad = "normal"

[notificaciones]
capsula = true
segundos = 7
no_molestar = false
en_reloj = true
sonido = "predeterminado"
sonido_archivo = ""

[[widgets]]
id = "inicio"
activo = true
zona = "izquierda"
icono = "logo_vantel"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "ventana"
activo = false
zona = "izquierda"
icono = "ventana"
mostrar_icono = true
mostrar_texto = false
formato = "titulo"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "reloj"
activo = true
zona = "centro"
icono = "reloj"
mostrar_icono = false
mostrar_texto = true
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "clima"
activo = true
zona = "derecha"
icono = "sol"
mostrar_icono = true
mostrar_texto = true
formato = "temp"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "portapapeles"
activo = true
zona = "derecha"
icono = "portapapeles"
mostrar_icono = true
mostrar_texto = false
formato = "cantidad"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "cpu"
activo = true
zona = "derecha"
icono = "cpu"
mostrar_icono = true
mostrar_texto = true
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "gpu"
activo = true
zona = "derecha"
icono = "gpu"
mostrar_icono = true
mostrar_texto = true
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "ram"
activo = true
zona = "derecha"
icono = "ram"
mostrar_icono = true
mostrar_texto = true
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "procesos"
activo = false
zona = "derecha"
icono = "actividad"
mostrar_icono = true
mostrar_texto = false
formato = "cantidad"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "discos"
activo = true
zona = "derecha"
icono = "disco"
mostrar_icono = true
mostrar_texto = false
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "wifi"
activo = false
zona = "derecha"
icono = "wifi"
mostrar_icono = true
mostrar_texto = false
formato = "nombre"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "bateria"
activo = false
zona = "derecha"
icono = "bateria"
mostrar_icono = true
mostrar_texto = true
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "media"
activo = false
zona = "izquierda"
icono = "musica"
mostrar_icono = true
mostrar_texto = true
formato = "titulo_artista"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "visualizador"
activo = false
zona = "izquierda"
icono = "ondas"
mostrar_icono = false
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "microfono"
activo = false
zona = "derecha"
icono = "microfono"
mostrar_icono = true
mostrar_texto = false
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "lanzador"
activo = false
zona = "izquierda"
icono = "cuadricula"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "escritorios"
activo = false
zona = "izquierda"
icono = "cuadricula"
mostrar_icono = false
mostrar_texto = true
formato = "numeros"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "tareas"
activo = false
zona = "derecha"
icono = "tareas"
mostrar_icono = true
mostrar_texto = false
formato = "pendientes"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "notas"
activo = false
zona = "derecha"
icono = "nota"
mostrar_icono = true
mostrar_texto = false
formato = "cantidad"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "nomolestar"
activo = false
zona = "derecha"
icono = "luna"
mostrar_icono = true
mostrar_texto = false
formato = "estado"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "idioma"
activo = false
zona = "derecha"
icono = "teclado"
mostrar_icono = false
mostrar_texto = true
formato = "corto"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "cuenta"
activo = false
zona = "derecha"
icono = "reloj_arena"
mostrar_icono = true
mostrar_texto = true
formato = "dias"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "captura"
activo = false
zona = "derecha"
icono = "camara"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "brillo"
activo = false
zona = "derecha"
icono = "brillo"
mostrar_icono = true
mostrar_texto = false
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "alarmas"
activo = false
zona = "derecha"
icono = "alarma"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "bandeja"
activo = true
zona = "flecha"
icono = "chevron_arriba"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "selector"
activo = false
zona = "izquierda"
icono = "ventana"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "actualizaciones"
activo = false
zona = "derecha"
icono = "reiniciar"
mostrar_icono = true
mostrar_texto = true
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "fondos"
activo = false
zona = "derecha"
icono = "imagen"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "apps"
activo = true
zona = "izquierda"
icono = "ventana"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "activo"
activo = false
zona = "izquierda"
icono = "sol"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "red"
activo = true
zona = "derecha"
icono = "bajada"
mostrar_icono = true
mostrar_texto = false
formato = "ambas"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "sonido"
activo = true
zona = "derecha"
icono = "volumen"
mostrar_icono = true
mostrar_texto = false
formato = "porcentaje"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "usb"
activo = true
zona = "flecha"
icono = "usb"
mostrar_icono = true
mostrar_texto = false
formato = ""
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "bluetooth"
activo = true
zona = "derecha"
icono = "bluetooth"
mostrar_icono = true
mostrar_texto = false
formato = "conectados"
estilo_icono = ""
color_icono = ""

[[widgets]]
id = "energia"
activo = true
zona = "derecha"
icono = "rayo"
mostrar_icono = true
mostrar_texto = false
formato = "nombre"
estilo_icono = "phosphor_fill"
color_icono = ""

[fondos]
activo = true
tipo = "generado"
archivo = ""
carpeta = ""
rotar = true
cada_min = 30
estilo = "vantel"
animacion = "capas"
colores = [
    "#0B2B1E",
    "#1F5E3A",
    "#4E9A5B",
    "#A8D98A",
]
color_fondo = "#0B2B1E"
cantidad = 5
velocidad = 0.5
tamano = 1.0
opacidad = 1.0
desenfoque = 0.0
oscuridad = 0.0
fps = 30
calidad = "alta"
pausar_completa = true
ocultar_iconos = false
salto = 0

[barra_tareas]
activa = true
ocultar_windows = true
posicion = "abajo"
alineacion = "centro"
alto = 40
mostrar_nombres = false
agrupar = true
vista_previa = true
ocultar_auto = false
todos_los_monitores = true
solo_su_monitor = false
boton_inicio = true
reloj = true
bandeja = true
reservar_espacio = true
mostrar_abiertas = true
animacion_hover = "agrandar"
aumento = 1.4
animacion_apertura = "rebote"
animacion_minimizar = "hundir"
estilo_iconos = "original"
espacio_iconos = 16
distancia_borde = 0
anclados_importados = false

[[barra_tareas.anclados]]
tipo = "inicio"
nombre = "Inicio"
ruta = ""
clave = ""
icono = "logo_vantel"

[[barra_tareas.anclados]]
tipo = "separador"
nombre = ""
ruta = ""
clave = ""
icono = ""

[[barra_tareas.anclados]]
tipo = "papelera"
nombre = "Papelera de reciclaje"
ruta = ""
clave = ""
icono = ""

[barra_tareas.iconos_apps]
"##;

/// La configuracion de fabrica (perfil Vantel), armada una sola vez por proceso.
/// Ojo: no puede ser Config::default(), porque serde(default) usa Default como base al
/// deserializar y eso seria recursivo (0xC00000FD comprobado).
pub fn fabrica() -> &'static Config {
    static F: std::sync::OnceLock<Config> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        // el error queda en el log (antes se perdia) y el perfil se
        // normaliza como cualquier config, para que los widgets nuevos del catalogo aparezcan.
        let mut c = toml::from_str::<Config>(PERFIL_VANTEL_TOML).unwrap_or_else(|e| {
            log(&format!("El perfil Vantel de fabrica no calza con esta version, uso el armado a mano: {e}"));
            Config::default()
        });
        c.normalizar();
        c
    })
}

impl Default for Config {
    fn default() -> Self {
        let mut c = Self { nombres_cortos: false, tamanos: Default::default(), version: 0, idioma: String::new(), barra: Barra::default(), aspecto: Default::default(), modulos: Default::default(), reloj: Reloj::default(), iconos: Iconos::default(), energia: Energia::default(), clima: Clima::default(), cuenta: Cuenta::default(), propios: Vec::new(), horas: Vec::new(), escritorio: Vec::new(), multimedia: Multimedia::default(), visualizador: Visualizador::default(), ventana: Ventana::default(), inicio: Inicio::default(), alarmas: Alarmas::default(), portapapeles: Portapapeles::default(), estante: EstanteCfg::default(), paquetes: Paquetes::default(), notch: Notch::default(), explorador: Explorador::default(), notas: NotasCfg::default(), pdf: PdfCfg::default(), google: Google::default(), animacion: Animacion::default(), notificaciones: Notificaciones::default(), widgets: Vec::new(), fondos: Fondos::default(), barra_tareas: BarraTareas::default() };
        c.normalizar();
        c
    }
}

impl Config {
    /// Agrega los widgets nuevos que falten y quita los desconocidos.
    pub fn normalizar(&mut self) {
        self.propios.resize_with(3, Default::default);
        if self.version < 2 {
            for w in self.widgets.iter_mut().filter(|w| w.id == "energia" && w.icono == "rayo") {
                w.icono = "velocimetro".into();
            }
            self.version = 2;
        }
        // Una sola familia de iconos para todo: se quitan los estilos sueltos por widget.
        if self.version < 3 {
            for w in self.widgets.iter_mut() {
                w.estilo_icono.clear();
            }
            self.version = 3;
        }
        // El dock trae el boton Inicio al principio.
        if self.version < 4 {
            let l = &mut self.barra_tareas.anclados;
            if !l.iter().any(|a| a.tipo == "inicio") {
                l.insert(0, Anclado::inicio());
                if l.len() > 1 && l[1].tipo != "separador" {
                    l.insert(1, Anclado::separador());
                }
            }
            self.version = 4;
        }
        // El boton Inicio del dock pasa a usar el logo de Vantel por defecto.
        if self.version < 5 {
            for a in self.barra_tareas.anclados.iter_mut().filter(|a| a.tipo == "inicio" && (a.icono.is_empty() || a.icono == "logo_win11")) {
                a.icono = "logo_vantel".into();
            }
            self.version = 5;
        }
        // Nuevos valores de fabrica del dock (solo si seguian los anteriores).
        if self.version < 6 {
            let t = &mut self.barra_tareas;
            if t.espacio_iconos == 6 && t.distancia_borde == 6 {
                t.espacio_iconos = 10;
                t.distancia_borde = 0;
            }
            self.version = 6;
        }
        // Version 7: la apertura fluida (sale de la barra como una gota) pasa a ser la de siempre.
        if self.version < 7 {
            if self.animacion.apertura == "deslizar" {
                self.animacion.apertura = "fluido".into();
            }
            self.version = 7;
        }
        // Version 8: el fondo pasa a 60 cuadros por segundo de fabrica, y la apertura fluida se
        // aplica a todos (antes solo a quien tenia "deslizar").
        if self.version < 8 {
            if self.fondos.fps == 30 {
                self.fondos.fps = 60;
            }
            if self.animacion.apertura != "ninguna" {
                self.animacion.apertura = "fluido".into();
            }
            self.version = 8;
        }
        // Version 9: los paneles pegados a la barra son la forma de Vantel; se activan una vez
        // aunque antes se hubiera elegido "Sin animacion" (despues se puede volver a cambiar).
        if self.version < 9 {
            self.animacion.apertura = "fluido".into();
            self.version = 9;
        }
        // Version 10: el fondo baja a 30 cuadros por segundo. Se mueve lento y no se nota, y gasta la
        // mitad. Quien habia elegido 90 o mas lo conserva.
        if self.version < 10 {
            if self.fondos.fps == 60 {
                self.fondos.fps = 30;
            }
            self.version = 10;
        }
        // El estilo de fondo "geometrico" (Cristales) se elimino: quien lo tuviera elegido vuelve al
        // estilo Vantel sin romperse. Si solo quedaba la etiqueta, se borra (la galeria no marca nada).
        if self.fondos.animacion == "geometrico" && self.fondos.tipo != "generado" {
            // Cristales encima de una imagen, video o carpeta
            // se quita sin poner otras formas encima de lo del usuario.
            self.fondos.animacion = "ninguna".into();
            if self.fondos.estilo == "geometrico" {
                self.fondos.estilo = String::new();
            }
        } else if self.fondos.animacion == "geometrico" {
            self.fondos.estilo = "vantel".into();
            self.fondos.animacion = "capas".into();
            self.fondos.colores = vec!["#0B2B1E".into(), "#1F5E3A".into(), "#4E9A5B".into(), "#A8D98A".into()];
            self.fondos.color_fondo = "#0B2B1E".into();
        } else if self.fondos.estilo == "geometrico" {
            self.fondos.estilo = String::new();
        }
        // El Desinstalador y el Actualizador ahora son Cleaner: lo anclado cambia en su mismo lugar.
        crate::modulos::unir_en_cleaner(&mut self.modulos);
        let mut ya = self.inicio.ancladas.iter().any(|x| x.ruta == "vantel:cleaner");
        self.inicio.ancladas.retain_mut(|x| {
            if !matches!(x.ruta.as_str(), "vantel:desinstalador" | "vantel:actualizador") {
                return true;
            }
            *x = Entrada { nombre: "Vantel Cleaner".into(), ruta: "vantel:cleaner".into(), icono: "hoja".into() };
            !std::mem::replace(&mut ya, true)
        });
        let mut ya = self.barra_tareas.anclados.iter().any(|x| x.ruta.to_lowercase().ends_with("vantelcleaner.exe"));
        self.barra_tareas.anclados.retain_mut(|x| {
            let Some(v) = crate::asociaciones::EXES_VIEJOS.iter().find(|v| x.ruta.to_lowercase().ends_with(&format!("\\{}", v.to_lowercase()))) else { return true };
            x.ruta = format!("{}{}", &x.ruta[..x.ruta.len() - v.len()], crate::asociaciones::EXE_CLEANER);
            (x.nombre, x.clave) = ("Vantel Cleaner".into(), x.ruta.to_lowercase());
            !std::mem::replace(&mut ya, true)
        });
        self.widgets.retain(|w| CATALOGO.iter().any(|c| c.id == w.id));
        let mut vistos = std::collections::HashSet::new();
        self.widgets.retain(|w| vistos.insert(w.id.clone()));
        for c in CATALOGO.iter() {
            if !self.widgets.iter().any(|w| w.id == c.id) {
                self.widgets.push(Widget {
                    id: c.id.into(),
                    activo: c.activo,
                    zona: c.zona.into(),
                    icono: c.icono.into(),
                    mostrar_icono: c.ver_icono,
                    mostrar_texto: c.ver_texto,
                    formato: String::new(),
                    estilo_icono: String::new(),
                    color_icono: String::new(),
                });
            }
        }
        for w in self.widgets.iter_mut() {
            let f = formatos(&w.id);
            if !f.is_empty() && !f.iter().any(|(k, _)| *k == w.formato) {
                w.formato = f[0].0.into();
            }
        }
    }
}

pub fn carpeta() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let nueva = base.join("Vantel");
    // Antes la carpeta tenia otro nombre: se mueve la carpeta una sola vez para no perder nada.
    let vieja = base.join(concat!("VAS", "7AB"));
    if !nueva.exists() && vieja.exists() {
        let _ = std::fs::rename(&vieja, &nueva);
    }
    nueva
}

pub fn ruta() -> PathBuf {
    carpeta().join("config.toml")
}

const CABECERA: &str = "# Configuracion de Vantel. Los cambios se aplican al guardar.\n\n";

pub fn cargar() -> Config {
    // El instalador deja el idioma elegido en `idioma-instalador` junto al exe. Se aplica una vez
    // y se borra la marca, para que despues mande Configurar. El idioma se fija antes de leer la
    // configuracion para que los nombres de fabrica del primer arranque salgan en ese idioma.
    let marca = std::env::current_exe().ok().map(|exe| exe.with_file_name("idioma-instalador"));
    let del_instalador = marca
        .as_ref()
        .and_then(|m| std::fs::read_to_string(m).ok())
        .map(|t| t.trim().to_lowercase())
        .filter(|cod| crate::i18n::indice_de(cod).is_some());
    crate::i18n::fijar(del_instalador.as_deref().unwrap_or(""));
    let mut c = cargar_archivo();
    // Los modulos marcados en el instalador, tambien al reinstalar encima.
    if let Some(m) = std::env::current_exe().ok().map(|e| e.with_file_name("modulos-instalador")) {
        if let Ok(t) = std::fs::read_to_string(&m) {
            // Si no se puede borrar la marca no se aplica: pisaria lo que se elija despues en Ajustes.
            if std::fs::remove_file(&m).is_ok() {
                crate::modulos::del_instalador(&t, &mut c);
                guardar(&c);
            }
        }
    }
    crate::i18n::fijar_cortos(c.nombres_cortos);
    if let Some(cod) = del_instalador {
        c.idioma = cod;
        guardar(&c);
    }
    if let Some(m) = marca {
        let _ = std::fs::remove_file(m);
    }
    crate::i18n::fijar(&c.idioma);
    crate::tema::fijar_forma(&c.barra.forma);
    crate::tema::fijar_seguir(c.barra.seguir_windows);
    crate::tema::fijar_color(&c.barra.color_mapple);
    crate::aspecto::fijar(&c.aspecto);
    crate::iconos::elegir(&c.iconos.estilo);
    crate::modulos::fijar(&c.modulos);
    crate::temas_propios::olvidar();
    c
}

fn cargar_archivo() -> Config {
    let r = ruta();
    match std::fs::read_to_string(&r) {
        Ok(t) => {
            let mut c: Config = toml::from_str(&t).unwrap_or_else(|e| {
                log(&format!("Error en config.toml, uso valores por defecto: {e}"));
                // Lo siguiente que se guarde pisa el archivo: se deja aparte lo que habia.
                let _ = std::fs::copy(&r, r.with_extension("toml.danado"));
                Config::default()
            });
            c.normalizar();
            // la casilla del instalador tambien vale al reinstalar sobre una
            // config existente. La marca se aplica una vez y se borra, para que despues mande Ajustes.
            if let Ok(exe) = std::env::current_exe() {
                let marca = exe.with_file_name("sin-actualizaciones-auto");
                if marca.exists() {
                    c.barra.actualizaciones_auto = false;
                    if std::fs::remove_file(&marca).is_ok() {
                        guardar(&c);
                    }
                }
                let marca = exe.with_file_name("sin-ubicacion");
                if marca.exists() {
                    c.clima.automatico = false;
                    if std::fs::remove_file(&marca).is_ok() {
                        guardar(&c);
                    }
                }
            }
            c
        }
        // solo "no existe" es primer arranque. Si el archivo existe pero no
        // se pudo leer (bloqueado, sin permiso), se usa la fabrica en memoria SIN guardar encima.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log(&format!("No se pudo leer config.toml ({e}); uso la fabrica sin tocar el archivo."));
            fabrica().clone()
        }
        Err(_) => {
            // Sin config propia: se parte del perfil Vantel de fabrica.
            let mut c = fabrica().clone();
            // Los nombres del perfil vienen en espanol: se guardan ya en el idioma elegido.
            for n in c.inicio.entradas.iter_mut().map(|e| &mut e.nombre).chain(c.barra_tareas.anclados.iter_mut().map(|a| &mut a.nombre)).chain([&mut c.cuenta.titulo]) {
                for conocido in ["Carpeta personal", "Escritorio", "Descargas", "Documentos", "Imágenes", "Terminal", "Inicio", "Papelera de reciclaje", "Año nuevo"] {
                    if n == conocido {
                        *n = crate::i18n::tr(conocido).into();
                        break;
                    }
                }
            }
            // Casilla del instalador: si desmarco las actualizaciones automaticas, parten apagadas.
            if let Ok(exe) = std::env::current_exe() {
                if exe.with_file_name("sin-actualizaciones-auto").exists() {
                    c.barra.actualizaciones_auto = false;
                }
                // Lo mismo con «usar mi ubicacion aproximada»: el clima espera a que se elija una ciudad.
                if exe.with_file_name("sin-ubicacion").exists() {
                    c.clima.automatico = false;
                }
            }
            guardar(&c);
            c
        }
    }
}

/// Perfiles de arranque rapido: (clave, nombre, descripcion, widgets que activa con su zona).
pub const PERFILES: [(&str, &str, &str, &[(&str, &str)]); 4] = [
    ("minima", "Mínima", "Solo lo esencial: inicio, reloj, volumen e internet.", &[("inicio", "izquierda"), ("reloj", "centro"), ("wifi", "derecha"), ("sonido", "derecha"), ("bateria", "derecha")]),
    (
        "trabajo",
        "Trabajo",
        "Escritorios, apps abiertas, calendario, tareas y no molestar.",
        &[("inicio", "izquierda"), ("lanzador", "izquierda"), ("escritorios", "izquierda"), ("apps", "izquierda"), ("reloj", "centro"), ("tareas", "derecha"), ("notas", "derecha"), ("nomolestar", "derecha"), ("portapapeles", "derecha"), ("wifi", "derecha"), ("sonido", "derecha"), ("bateria", "derecha")],
    ),
    (
        "monitor",
        "Monitor del sistema",
        "Procesador, gráfica, memoria, discos y red a la vista.",
        &[("inicio", "izquierda"), ("ventana", "izquierda"), ("reloj", "centro"), ("cpu", "derecha"), ("gpu", "derecha"), ("ram", "derecha"), ("discos", "derecha"), ("red", "derecha"), ("procesos", "derecha"), ("sonido", "derecha")],
    ),
    (
        "musica",
        "Música",
        "Lo que suena, la barra de sonido, el volumen y el clima.",
        &[("inicio", "izquierda"), ("media", "izquierda"), ("visualizador", "izquierda"), ("reloj", "centro"), ("clima", "derecha"), ("bluetooth", "derecha"), ("sonido", "derecha"), ("microfono", "derecha"), ("wifi", "derecha")],
    ),
];

impl Config {
    /// Activa solo los widgets del perfil, en sus zonas y en ese orden. La bandeja se queda como estaba.
    pub fn aplicar_perfil(&mut self, clave: &str) {
        let Some((_, _, _, lista)) = PERFILES.iter().find(|p| p.0 == clave) else { return };
        for w in self.widgets.iter_mut().filter(|w| w.id != "bandeja") {
            w.activo = false;
        }
        // Los del perfil van primero y en orden; el resto conserva su orden detras.
        let mut nuevos = Vec::new();
        for (id, zona) in lista.iter() {
            if let Some(i) = self.widgets.iter().position(|w| w.id == *id) {
                let mut w = self.widgets.remove(i);
                w.activo = true;
                w.zona = zona.to_string();
                nuevos.push(w);
            }
        }
        nuevos.append(&mut self.widgets);
        self.widgets = nuevos;
    }

    /// Aplica el perfil Vantel: la configuracion de fabrica completa (barra, dock, fondo,
    /// iconos, colores y widgets), conservando lo personal: cuenta atras, clima, llaves de
    /// Google, alarmas y las apps ancladas del inicio y del dock.
    pub fn aplicar_perfil_vantel(&mut self) {
        let vieja = std::mem::replace(self, fabrica().clone());
        self.cuenta = vieja.cuenta;
        self.clima = vieja.clima;
        self.google = vieja.google;
        self.alarmas = vieja.alarmas;
        self.barra.actualizaciones_auto = vieja.barra.actualizaciones_auto;
        // Si la persona pidio ver la barra de Windows, el perfil no la vuelve a ocultar.
        self.barra_tareas.ocultar_windows = vieja.barra_tareas.ocultar_windows;
        self.inicio.entradas = vieja.inicio.entradas;
        self.inicio.ancladas = vieja.inicio.ancladas;
        self.inicio.ancladas_iniciadas = vieja.inicio.ancladas_iniciadas;
        self.inicio.ocultas_lanzador = vieja.inicio.ocultas_lanzador;
        self.inicio.explorador = vieja.inicio.explorador;
        self.barra_tareas.anclados = vieja.barra_tareas.anclados;
        self.barra_tareas.iconos_apps = vieja.barra_tareas.iconos_apps;
        self.barra_tareas.anclados_importados = vieja.barra_tareas.anclados_importados;
    }
}

pub fn guardar(c: &Config) {
    let _ = std::fs::create_dir_all(carpeta());
    if let Ok(t) = toml::to_string_pretty(c) {
        if let Err(e) = escribir_entero(&ruta(), format!("{CABECERA}{t}").as_bytes()) {
            log(&format!("No se pudo guardar config.toml: {e}"));
        }
    }
}

/// Escribe el archivo entero o no lo toca: va a uno temporal al lado y despues ocupa su lugar. Con
/// `fs::write`, un corte de luz (u otra app de Vantel leyendo justo entonces) veia medio archivo, y
/// media configuracion se lee como una de fabrica.
pub fn escribir_entero(ruta: &std::path::Path, datos: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static VEZ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut nombre = ruta.file_name().unwrap_or_default().to_os_string();
    nombre.push(format!(".{}-{}.tmp", std::process::id(), VEZ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let tmp = ruta.with_file_name(nombre);
    let r = std::fs::File::create(&tmp).and_then(|mut f| f.write_all(datos).and_then(|_| f.sync_all())).and_then(|_| {
        // Un antivirus o un respaldo pueden tenerlo tomado un instante.
        let mut r = std::fs::rename(&tmp, ruta);
        for _ in 0..5 {
            if r.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            r = std::fs::rename(&tmp, ruta);
        }
        r
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

pub fn modificado() -> Option<SystemTime> {
    std::fs::metadata(ruta()).and_then(|m| m.modified()).ok()
}

/// La llave de registro del autoinicio con Windows.
const RUN_CLAVE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// true si Vantel quedo registrado para abrirse al iniciar Windows.
pub fn autoinicio_activo() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(RUN_CLAVE), windows::core::w!("Vantel"), RRF_RT_REG_SZ, None, None, None).is_ok()
    }
}

/// Registra o quita Vantel del arranque de Windows (HKCU\\...\\Run).
pub fn fijar_autoinicio(activo: bool) {
    use windows::Win32::System::Registry::{RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ};
    unsafe {
        let mut clave = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(RUN_CLAVE), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, &mut clave).is_err() {
            log(crate::i18n::tr("No se pudo abrir la llave de autoinicio de Windows."));
            return;
        }
        if activo {
            if let Ok(exe) = std::env::current_exe() {
                let valor: Vec<u16> = format!("\"{}\"", exe.to_string_lossy()).encode_utf16().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(valor.as_ptr() as *const u8, valor.len() * 2);
                if RegSetValueExW(clave, windows::core::w!("Vantel"), 0, REG_SZ, Some(bytes)).is_err() {
                    log(crate::i18n::tr("No se pudo registrar el autoinicio de Vantel."));
                }
            }
        } else {
            let _ = RegDeleteValueW(clave, windows::core::w!("Vantel"));
        }
        let _ = RegCloseKey(clave);
    }
}

pub fn log(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(carpeta());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(carpeta().join("vantel.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

/// Convierte "#RRGGBB" a (r, g, b) entre 0 y 1.
pub fn color(hex: &str) -> (f32, f32, f32) {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    (p(0), p(2), p(4))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Las configuraciones de antes de la 2.6 (sin las secciones nuevas) se leen igual y no pierden nada.
    #[test]
    fn config_vieja_se_conserva() {
        let vieja = "version = 10\n[barra]\nestilo = \"mapple_oscuro\"\nalto = 41\n";
        let mut c: Config = toml::from_str(vieja).unwrap();
        c.normalizar();
        assert_eq!((c.barra.estilo.as_str(), c.barra.alto), ("mapple_oscuro", 41));
        assert_eq!(c.aspecto, Default::default());
        let otra: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(otra.barra.alto, 41);
    }

    #[test]
    fn escribir_no_deja_restos() {
        let d = std::env::temp_dir().join(format!("vantel-escribir-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("config.toml");
        for t in ["uno", "dos mas largo", "3"] {
            escribir_entero(&f, t.as_bytes()).unwrap();
            assert_eq!(std::fs::read_to_string(&f).unwrap(), t);
        }
        assert!(escribir_entero(&d.join("no/existe.toml"), b"x").is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }
}

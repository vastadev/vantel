//! Indice del buscador del menu Inicio: apps instaladas, ajustes de Windows y archivos.
//!
//! Todo se arma en segundo plano. Las apps salen de la carpeta de apps de Windows
//! (incluye las de la Store). Los archivos se recorren primero en las carpetas del usuario
//! y despues en los demas discos fijos; el resultado se guarda en un archivo para que la
//! proxima vez la busqueda funcione al instante, mientras se vuelve a indexar.

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock};

#[path = "indice_vigia.rs"]
mod vigia;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clase {
    App,
    Ajuste,
    Carpeta,
    Archivo,
    /// Resultado de una cuenta escrita en el buscador ("12*3+4").
    Calculo,
    /// Buscar lo escrito en la web.
    Web,
    /// Una ventana, una orden, una nota, un correo… (ver `buscar_mas`).
    Mas,
}

/// Un resultado del buscador.
#[derive(Clone, Debug)]
pub struct Entrada {
    pub nombre: String,
    /// Lo que se abre (ruta, "shell:AppsFolder\..." o "ms-settings:...").
    pub ruta: String,
    /// Texto de apoyo: "App", "Ajuste de Windows" o la carpeta donde esta.
    pub detalle: String,
    pub clase: Clase,
}

/// Un archivo o carpeta del indice. Ocupa 20 bytes: el nombre y su carpeta estan guardados aparte.
#[derive(Clone, Copy)]
struct Item {
    /// Carpeta donde esta (posicion en `Archivos::carpetas`).
    padre: u32,
    /// Donde empieza el nombre en `Archivos::nombres` y en `Archivos::minus`.
    ini: u32,
    ini_m: u32,
    largo: u16,
    largo_m: u16,
    es_dir: bool,
}

/// Indice compacto de archivos: cada carpeta se guarda una sola vez y todos los nombres van
/// seguidos en un mismo texto (en vez de cientos de miles de textos sueltos con la ruta
/// completa repetida, que ocupaba varias veces mas memoria).
#[derive(Default)]
struct Archivos {
    carpetas: Vec<Box<str>>,
    nombres: String,
    minus: String,
    items: Vec<Item>,
    /// Lo que se borro o cambio de nombre despues de armarlo: ruta en minusculas -> cuantos elementos
    /// habia entonces. Los de antes, en esa ruta o adentro, ya no valen; los agregados despues si.
    borrados: std::collections::HashMap<String, usize>,
}

impl Archivos {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn carpeta(&mut self, ruta: &str) -> u32 {
        self.carpetas.push(ruta.into());
        (self.carpetas.len() - 1) as u32
    }

    fn agregar(&mut self, padre: u32, nombre: &str, es_dir: bool) {
        let m = plegar(nombre);
        if nombre.len() > u16::MAX as usize || m.len() > u16::MAX as usize || self.nombres.len() > u32::MAX as usize - 70_000 {
            return;
        }
        let it = Item { padre, ini: self.nombres.len() as u32, ini_m: self.minus.len() as u32, largo: nombre.len() as u16, largo_m: m.len() as u16, es_dir };
        self.nombres.push_str(nombre);
        self.minus.push_str(&m);
        self.items.push(it);
    }

    fn nombre(&self, it: &Item) -> &str {
        &self.nombres[it.ini as usize..it.ini as usize + it.largo as usize]
    }

    fn minus(&self, it: &Item) -> &str {
        &self.minus[it.ini_m as usize..it.ini_m as usize + it.largo_m as usize]
    }

    fn carpeta_de(&self, it: &Item) -> &str {
        &self.carpetas[it.padre as usize]
    }

    fn ruta(&self, it: &Item) -> String {
        let c = self.carpeta_de(it);
        if c.ends_with('\\') {
            format!("{c}{}", self.nombre(it))
        } else {
            format!("{c}\\{}", self.nombre(it))
        }
    }

    /// ¿El elemento `i`, que esta en `ruta`, se borro despues de anotarlo?
    fn borrado(&self, i: usize, ruta: &str) -> bool {
        if self.borrados.is_empty() {
            return false;
        }
        let r = ruta.to_lowercase();
        let mut hasta = r.len();
        loop {
            if self.borrados.get(&r[..hasta]).is_some_and(|n| i < *n) {
                return true;
            }
            match r[..hasta].rfind('\\') {
                Some(p) if p > 2 => hasta = p,
                _ => return false,
            }
        }
    }

    /// Anota un cambio que aviso Windows. `dir`: None si ya no esta.
    fn cambiar(&mut self, ruta: &str, dir: Option<bool>) {
        let Some((padre, nombre)) = ruta.rsplit_once('\\') else { return };
        if nombre.is_empty() {
            return;
        }
        // Tambien al crear: asi, si ya estaba anotado, no sale dos veces.
        self.borrados.insert(ruta.to_lowercase(), self.items.len());
        if let Some(es_dir) = dir.filter(|_| self.items.len() < MAXIMO) {
            let padre = if padre.ends_with(':') { format!("{padre}\\") } else { padre.to_string() };
            // Varios archivos seguidos en la misma carpeta (copiar, descomprimir) la comparten.
            let id = match self.carpetas.last() {
                Some(u) if **u == *padre => (self.carpetas.len() - 1) as u32,
                _ => self.carpeta(&padre),
            };
            self.agregar(id, nombre, es_dir);
        }
    }

    /// Devuelve la memoria que sobro al armarlo.
    fn ajustar(&mut self) {
        self.carpetas.shrink_to_fit();
        self.nombres.shrink_to_fit();
        self.minus.shrink_to_fit();
        self.items.shrink_to_fit();
    }
}

#[derive(Default)]
struct Datos {
    apps: Vec<App>,
    /// Rutas (en minusculas) de todas las apps instaladas, tambien las de nombre repetido.
    instaladas: std::collections::HashSet<String>,
    archivos: Archivos,
}

/// Una app instalada.
#[derive(Clone)]
struct App {
    /// Nombre plegado, para buscar.
    plegado: String,
    entrada: Entrada,
    /// Programa al que apunta, si esta en un disco fijo de este equipo.
    destino: Option<String>,
}

impl App {
    /// False si el programa ya no existe. Algunos desinstaladores (Discord, por ejemplo) dejan sus
    /// accesos directos, y Windows los sigue entregando como apps instaladas.
    fn existe(&self) -> bool {
        self.destino.as_deref().map_or(true, sigue_estando)
    }
}

static DATOS: OnceLock<RwLock<Datos>> = OnceLock::new();
/// Veces que se abrio cada cosa desde el menu Inicio (ruta en minusculas): sube lo mas usado.
static USOS: OnceLock<RwLock<std::collections::HashMap<String, u32>>> = OnceLock::new();

/// Actualiza los usos que ordenan los resultados (lo llama el menu Inicio al abrirse).
pub fn fijar_usos(u: std::collections::HashMap<String, u32>) {
    if let Ok(mut g) = USOS.get_or_init(|| RwLock::new(Default::default())).write() {
        *g = u;
    }
}

fn usos_de(ruta: &str) -> u32 {
    USOS.get().and_then(|u| u.read().ok().and_then(|g| g.get(&ruta.to_lowercase()).copied())).unwrap_or(0)
}

/// Minusculas y sin tildes: "Configuración" y "configuracion" se buscan igual.
pub fn plegar(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            otro => otro,
        })
        .collect()
}

/// Resultado de una cuenta escrita en el buscador. Acepta + - * x × / ÷ : ^ % !, parentesis,
/// coma o punto decimal, un "=" al principio o al final, constantes (pi, e) y funciones
/// (raiz/sqrt, sin, cos, tan, asin, acos, atan, ln, log, abs, redondear/round, piso/floor,
/// techo/ceil). Los angulos van en grados. "20% de 150" da 30. None si no es una cuenta.
pub fn calcular(texto: &str) -> Option<f64> {
    let mut t = plegar(texto.trim()).trim_start_matches('=').trim_end_matches('=').trim().to_string();
    // "20% de 150" -> 20%*150
    for de in [" de ", " of "] {
        if let Some(p) = t.find(de) {
            if t[..p].trim_end().ends_with('%') {
                t = format!("({})*({})", &t[..p], &t[p + de.len()..]);
            }
        }
    }
    let t: String = t.replace('×', "*").replace('÷', "/").replace('√', "raiz").chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() || !t.chars().any(|c| c.is_ascii_digit() || c == 'p') {
        return None;
    }
    let toks = fichas(&t)?;
    // Tiene que haber una operacion o una funcion: un numero solo no es una cuenta.
    if !toks.iter().any(|k| matches!(k, F::Op(_) | F::Fun(_))) {
        return None;
    }
    let mut i = 0usize;
    let v = expr(&toks, &mut i)?;
    (i == toks.len() && v.is_finite()).then_some(v)
}

#[derive(Clone, Debug, PartialEq)]
enum F {
    Num(f64),
    Op(char),
    Fun(&'static str),
    Abre,
    Cierra,
}

fn fichas(t: &str) -> Option<Vec<F>> {
    const FUNS: &[(&str, &str)] = &[
        ("sqrt", "raiz"), ("raiz", "raiz"), ("asin", "asin"), ("acos", "acos"), ("atan", "atan"), ("sin", "sin"), ("sen", "sin"), ("cos", "cos"), ("tan", "tan"), ("ln", "ln"),
        ("log", "log"), ("abs", "abs"), ("redondear", "round"), ("round", "round"), ("piso", "floor"), ("floor", "floor"), ("techo", "ceil"), ("ceil", "ceil"),
    ];
    let c: Vec<char> = t.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_ascii_digit() || ch == '.' || ch == ',' {
            let ini = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || c[i] == ',') {
                i += 1;
            }
            let s: String = c[ini..i].iter().collect::<String>().replace(',', ".");
            out.push(F::Num(s.parse().ok()?));
            continue;
        }
        if ch.is_alphabetic() {
            let ini = i;
            while i < c.len() && c[i].is_alphabetic() {
                i += 1;
            }
            let w: String = c[ini..i].iter().collect();
            match w.as_str() {
                "pi" | "π" => out.push(F::Num(std::f64::consts::PI)),
                "e" => out.push(F::Num(std::f64::consts::E)),
                // "x" entre numeros es multiplicar (2x2).
                "x" => out.push(F::Op('*')),
                _ => {
                    let f = FUNS.iter().find(|(n, _)| *n == w)?.1;
                    out.push(F::Fun(f));
                }
            }
            continue;
        }
        match ch {
            '+' | '-' | '*' | '/' | '^' | '%' | '!' => out.push(F::Op(ch)),
            ':' => out.push(F::Op('/')),
            '(' | '[' => out.push(F::Abre),
            ')' | ']' => out.push(F::Cierra),
            _ => return None,
        }
        i += 1;
    }
    // Multiplicacion implicita: 2(3), 2pi, (1)(2), 3raiz(4).
    let mut r: Vec<F> = Vec::with_capacity(out.len());
    for k in out {
        let antes_valor = matches!(r.last(), Some(F::Num(_)) | Some(F::Cierra) | Some(F::Op('!')));
        if antes_valor && matches!(k, F::Num(_) | F::Abre | F::Fun(_)) {
            r.push(F::Op('*'));
        }
        r.push(k);
    }
    Some(r)
}

fn expr(b: &[F], i: &mut usize) -> Option<f64> {
    let mut v = term(b, i)?;
    while let Some(F::Op(op @ ('+' | '-'))) = b.get(*i) {
        let op = *op;
        *i += 1;
        // "100 + 10%" suma el 10 % de 100, como las calculadoras de bolsillo.
        let r = if matches!(b.get(*i), Some(F::Num(_))) && b.get(*i + 1) == Some(&F::Op('%')) && !matches!(b.get(*i + 2), Some(F::Num(_)) | Some(F::Abre) | Some(F::Fun(_))) {
            let F::Num(n) = b[*i] else { unreachable!() };
            *i += 2;
            v * n / 100.0
        } else {
            term(b, i)?
        };
        v = if op == '+' { v + r } else { v - r };
    }
    Some(v)
}

fn term(b: &[F], i: &mut usize) -> Option<f64> {
    let mut v = unario(b, i)?;
    while let Some(F::Op(op @ ('*' | '/' | '%'))) = b.get(*i) {
        let op = *op;
        *i += 1;
        let r = unario(b, i)?;
        v = match op {
            '*' => v * r,
            '/' => v / r,
            _ => v % r,
        };
    }
    Some(v)
}

fn unario(b: &[F], i: &mut usize) -> Option<f64> {
    match b.get(*i) {
        Some(F::Op('-')) => {
            *i += 1;
            unario(b, i).map(|v| -v)
        }
        Some(F::Op('+')) => {
            *i += 1;
            unario(b, i)
        }
        _ => potencia(b, i),
    }
}

fn potencia(b: &[F], i: &mut usize) -> Option<f64> {
    let base = postfijo(b, i)?;
    if b.get(*i) == Some(&F::Op('^')) {
        *i += 1;
        let e = unario(b, i)?;
        return Some(base.powf(e));
    }
    Some(base)
}

fn postfijo(b: &[F], i: &mut usize) -> Option<f64> {
    let mut v = atomo(b, i)?;
    loop {
        match b.get(*i) {
            Some(F::Op('!')) => {
                *i += 1;
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                    return None;
                }
                v = (1..=v as u64).fold(1.0, |a, k| a * k as f64);
            }
            // Porcentaje: "20%" al final o antes de otra operacion.
            Some(F::Op('%')) if !matches!(b.get(*i + 1), Some(F::Num(_)) | Some(F::Abre) | Some(F::Fun(_)) | Some(F::Op('-'))) => {
                *i += 1;
                v /= 100.0;
            }
            _ => return Some(v),
        }
    }
}

fn atomo(b: &[F], i: &mut usize) -> Option<f64> {
    match b.get(*i)?.clone() {
        F::Num(n) => {
            *i += 1;
            Some(n)
        }
        F::Abre => {
            *i += 1;
            let v = expr(b, i)?;
            if b.get(*i) == Some(&F::Cierra) {
                *i += 1;
            }
            Some(v)
        }
        F::Fun(f) => {
            *i += 1;
            let x = unario(b, i)?;
            let g = x.to_radians();
            Some(match f {
                "raiz" => x.sqrt(),
                "sin" => g.sin(),
                "cos" => g.cos(),
                "tan" => g.tan(),
                "asin" => x.asin().to_degrees(),
                "acos" => x.acos().to_degrees(),
                "atan" => x.atan().to_degrees(),
                "ln" => x.ln(),
                "log" => x.log10(),
                "abs" => x.abs(),
                "round" => x.round(),
                "floor" => x.floor(),
                _ => x.ceil(),
            })
        }
        _ => None,
    }
}

/// Conversion de unidades: "10 km a mi", "100 f en c", "2 gb a mb", "5 h a min".
/// Devuelve el valor convertido y la unidad de destino.
pub fn convertir(texto: &str) -> Option<(f64, String)> {
    let t = plegar(texto.trim()).replace(',', ".");
    let (izq, der) = [" a ", " en ", " to ", " in "].iter().find_map(|s| t.split_once(s))?;
    let izq = izq.trim();
    let corte = izq.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == ' '))?;
    let n: f64 = izq[..corte].trim().parse().ok()?;
    let (de, a) = (unidad(izq[corte..].trim())?, unidad(der.trim())?);
    if de.0 != a.0 {
        return None;
    }
    let v = if de.0 == "temp" {
        let c = match de.1 as i32 { 0 => n, 1 => (n - 32.0) * 5.0 / 9.0, _ => n - 273.15 };
        match a.1 as i32 { 0 => c, 1 => c * 9.0 / 5.0 + 32.0, _ => c + 273.15 }
    } else {
        n * de.1 / a.1
    };
    Some((v, der.trim().to_string()))
}

/// (magnitud, factor a la unidad base). En temperatura el factor es 0=C, 1=F, 2=K.
fn unidad(u: &str) -> Option<(&'static str, f64)> {
    let u = u.trim_end_matches('.');
    Some(match u {
        "mm" | "milimetro" | "milimetros" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => ("lon", 0.001), "cm" | "centimetro" | "centimetros" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => ("lon", 0.01),
        "m" | "metro" | "metros" | "meter" | "meters" | "metre" | "metres" => ("lon", 1.0), "km" | "kilometro" | "kilometros" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => ("lon", 1000.0),
        "in" | "pulgada" | "pulgadas" | "inch" | "inches" => ("lon", 0.0254), "ft" | "pie" | "pies" | "foot" | "feet" => ("lon", 0.3048), "yd" | "yarda" | "yardas" | "yard" | "yards" => ("lon", 0.9144), "mi" | "milla" | "millas" | "mile" | "miles" => ("lon", 1609.344),
        "mg" => ("masa", 0.001), "g" | "gramo" | "gramos" | "gram" | "grams" => ("masa", 1.0), "kg" | "kilo" | "kilos" | "kilogramo" | "kilogramos" | "kilogram" | "kilograms" => ("masa", 1000.0), "t" | "ton" => ("masa", 1e6), "lb" | "lbs" | "libra" | "libras" | "pound" | "pounds" => ("masa", 453.59237), "oz" | "onza" | "onzas" | "ounce" | "ounces" => ("masa", 28.349523125),
        "ml" => ("vol", 0.001), "l" | "litro" | "litros" | "liter" | "liters" | "litre" | "litres" => ("vol", 1.0), "gal" | "galon" | "galones" | "gallon" | "gallons" => ("vol", 3.785411784),
        "c" | "°c" | "celsius" => ("temp", 0.0), "f" | "°f" | "fahrenheit" => ("temp", 1.0), "k" | "kelvin" => ("temp", 2.0),
        "ms" => ("tiempo", 0.001), "s" | "seg" | "segundo" | "segundos" | "sec" | "second" | "seconds" => ("tiempo", 1.0), "min" | "minuto" | "minutos" | "minute" | "minutes" => ("tiempo", 60.0), "h" | "hora" | "horas" | "hour" | "hours" => ("tiempo", 3600.0), "dia" | "dias" | "d" | "day" | "days" => ("tiempo", 86400.0), "semana" | "semanas" | "week" | "weeks" => ("tiempo", 604800.0),
        "b" | "bytes" => ("dato", 1.0), "kb" => ("dato", 1024.0), "mb" => ("dato", 1024f64.powi(2)), "gb" => ("dato", 1024f64.powi(3)), "tb" => ("dato", 1024f64.powi(4)),
        "kmh" | "km/h" => ("vel", 1.0 / 3.6), "m/s" => ("vel", 1.0), "mph" => ("vel", 0.44704),
        _ => return None,
    })
}

/// Numero sin ceros de sobra, con la coma o el punto decimal del idioma activo ("1234,5").
pub fn numero(v: f64) -> String {
    escribir_numero(v, crate::i18n::decimal_con_punto())
}

fn escribir_numero(v: f64, punto: bool) -> String {
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let s = if s == "-0" { "0" } else { s };
    if punto { s.to_string() } else { s.replace('.', ",") }
}

/// Direccion de busqueda en la web para lo escrito.
fn url_web(q: &str) -> String {
    let mut c = String::new();
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => c.push(b as char),
            b' ' => c.push('+'),
            _ => c.push_str(&format!("%{b:02X}")),
        }
    }
    let (b, propia) = crate::con_app(|a| (a.cfg.inicio.buscador_web.clone(), a.cfg.inicio.web_propia.clone())).unwrap_or_default();
    // El de la persona, si es una direccion de verdad.
    let base = if b == "propio" && propia.starts_with("https://") && propia.contains("{q}") { propia } else { BUSCADORES.iter().find(|x| x.0 == b).unwrap_or(&BUSCADORES[0]).2.to_string() };
    base.replace("{q}", &c)
}

/// (clave, nombre, direccion)
pub const BUSCADORES: [(&str, &str, &str); 8] = [
    ("google", "Google", "https://www.google.com/search?q={q}"),
    ("bing", "Bing", "https://www.bing.com/search?q={q}"),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q={q}"),
    ("brave", "Brave Search", "https://search.brave.com/search?q={q}"),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q={q}"),
    ("startpage", "Startpage", "https://www.startpage.com/sp/search?query={q}"),
    ("yandex", "Yandex", "https://yandex.com/search/?text={q}"),
    ("baidu", "Baidu", "https://www.baidu.com/s?wd={q}"),
];
static INDEXANDO: AtomicBool = AtomicBool::new(false);
static APPS_LISTAS: AtomicBool = AtomicBool::new(false);
static CONTADOS: AtomicUsize = AtomicUsize::new(0);
/// Sube cada vez que cambian las apps o los archivos.
pub(crate) static VERSION: AtomicU64 = AtomicU64::new(0);

/// Numero que cambia cuando cambian las apps o los archivos: las ventanas abiertas lo comparan
/// para mostrar lo nuevo sin tener que cerrarse.
pub fn version() -> u64 {
    VERSION.load(Ordering::SeqCst)
}

/// False solo si es seguro que el archivo ya no esta (sin permiso para mirarlo cuenta como que esta).
fn no_falta(ruta: &str) -> bool {
    !matches!(std::fs::metadata(ruta), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Como `no_falta`, pero sin detener la ventana: solo mira el disco de Windows. Los demas pueden
/// estar dormidos y tardar segundos; esos se revisan en segundo plano.
fn sigue_estando(ruta: &str) -> bool {
    static SISTEMA: OnceLock<String> = OnceLock::new();
    let s = SISTEMA.get_or_init(|| std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()));
    !ruta.get(..s.len()).is_some_and(|r| r.eq_ignore_ascii_case(s)) || no_falta(ruta)
}
/// Tope de archivos en el indice.
const MAXIMO: usize = 1_500_000;

fn datos() -> &'static RwLock<Datos> {
    DATOS.get_or_init(|| RwLock::new(Datos::default()))
}

/// Ajustes de Windows que se pueden buscar por su nombre en espanol.
const AJUSTES: &[(&str, &str)] = &[
    ("Configuración", "ms-settings:"),
    ("Wi-Fi", "ms-settings:network-wifi"),
    ("Red e internet", "ms-settings:network"),
    ("VPN", "ms-settings:network-vpn"),
    ("Bluetooth y dispositivos", "ms-settings:bluetooth"),
    ("Pantalla y resolución", "ms-settings:display"),
    ("Sonido", "ms-settings:sound"),
    ("Fondo de pantalla", "ms-settings:personalization-background"),
    ("Colores y modo oscuro", "ms-settings:colors"),
    ("Temas", "ms-settings:themes"),
    ("Aplicaciones instaladas (desinstalar)", "ms-settings:appsfeatures"),
    ("Aplicaciones predeterminadas", "ms-settings:defaultapps"),
    ("Aplicaciones de inicio", "ms-settings:startupapps"),
    ("Opciones de inicio de sesión y contraseña", "ms-settings:signinoptions"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("Fecha y hora", "ms-settings:dateandtime"),
    ("Idioma y región", "ms-settings:regionlanguage"),
    ("Teclado y escritura", "ms-settings:typing"),
    ("Mouse", "ms-settings:mousetouchpad"),
    ("Energía y batería", "ms-settings:powersleep"),
    ("Almacenamiento", "ms-settings:storagesense"),
    ("Notificaciones", "ms-settings:notifications"),
    ("Privacidad y seguridad", "ms-settings:privacy"),
    ("Impresoras y escáneres", "ms-settings:printers"),
    ("Accesibilidad", "ms-settings:easeofaccess"),
    ("Cuentas", "ms-settings:yourinfo"),
    ("Acerca del equipo", "ms-settings:about"),
    ("Panel de control", "control"),
    ("Administrador de tareas", "taskmgr"),
    ("Administrador de dispositivos", "devmgmt.msc"),
];

/// Lista las apps instaladas en segundo plano (rapido y liviano). Se llama al iniciar Vantel
/// para que el dock y el menu tengan los nombres de las apps.
pub fn iniciar_apps() {
    if APPS_LISTAS.swap(true, Ordering::SeqCst) {
        return;
    }
    refrescar_apps();
}

/// Vuelve a leer las apps instaladas (como mucho cada 3 s, en segundo plano). Asi lo que se
/// desinstala o se instala aparece o desaparece del menu, el lanzador y el notch sin reiniciar.
/// Si algo cambio, sube `version`.
pub fn refrescar_apps() {
    static ULTIMA: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    static LEYENDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    {
        let mut u = ULTIMA.lock().unwrap_or_else(|e| e.into_inner());
        if u.is_some_and(|t| t.elapsed().as_secs() < 3) {
            return;
        }
        *u = Some(std::time::Instant::now());
    }
    if LEYENDO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        // Si Windows no pudo dar la lista, se conserva la que habia.
        if let Some((apps, instaladas)) = unsafe { listar_apps() } {
            if let Ok(mut d) = datos().write() {
                let iguales = d.instaladas == instaladas && d.apps.len() == apps.len() && d.apps.iter().zip(&apps).all(|(a, b)| a.entrada.ruta == b.entrada.ruta && a.entrada.nombre == b.entrada.nombre);
                d.apps = apps;
                d.instaladas = instaladas;
                if !iguales {
                    VERSION.fetch_add(1, Ordering::SeqCst);
                }
            }
        }
        unsafe { windows::Win32::System::Com::CoUninitialize() };
        LEYENDO.store(false, Ordering::SeqCst);
    });
}

/// Un recorrido completo vale este rato; entre medio, los cambios los avisa Windows.
const VIGENCIA: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// Si Windows no alcanzo a avisar todo (miles de cambios juntos), se recorre de nuevo, pero no seguido.
const ESPERA: std::time::Duration = std::time::Duration::from_secs(600);
static RECORRIDO: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// Se perdieron avisos: el proximo que abra el buscador recorre de nuevo.
static PERDIDOS: AtomicBool = AtomicBool::new(false);

/// ¿Hace falta recorrer los discos? `hace`: hace cuanto se recorrieron en esta sesion.
fn toca_recorrer(hace: Option<std::time::Duration>, perdidos: bool) -> bool {
    hace.map_or(true, |h| h > VIGENCIA || (perdidos && h > ESPERA))
}

/// Arranca el indice de archivos en segundo plano. Se llama recien al abrir el menu Inicio
/// (antes se cargaba al prender el equipo y ocupaba memoria aunque nunca se buscara nada).
///
/// Los discos se recorren una vez por sesion, sin molestar a lo demas. Despues `vigia` anota lo que
/// se crea, se borra o cambia de nombre: abrir el menu o el buscador ya no vuelve a leer el disco.
pub fn iniciar() {
    iniciar_apps();
    let hace = RECORRIDO.lock().unwrap_or_else(|e| e.into_inner()).map(|t| t.elapsed());
    if !toca_recorrer(hace, PERDIDOS.load(Ordering::SeqCst)) || INDEXANDO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // Antes de recorrer: lo que cambie mientras tanto queda en la cola y se anota al final.
        vigia::iniciar();
        PERDIDOS.store(false, Ordering::SeqCst);
        if datos().read().map(|d| d.archivos.len() == 0).unwrap_or(true) {
            cargar_cache();
        }
        // Sin indice guardado (primera vez), los archivos se van mostrando a medida que se encuentran.
        let directo = datos().read().map(|d| d.archivos.len() == 0).unwrap_or(true);
        let calma = if directo { None } else { Some(Calma::nueva()) };
        let mut nuevos = recorrer(directo);
        if directo {
            if let Ok(mut d) = datos().write() {
                d.archivos.ajustar();
            }
            // Guardar solo necesita leer: el buscador puede seguir usandolo mientras tanto.
            if let Ok(d) = datos().read() {
                guardar_cache(&d.archivos);
            }
        } else {
            nuevos.ajustar();
            guardar_cache(&nuevos);
            // Con el indice tomado no se puede ir lento: el buscador lo estaria esperando.
            drop(calma);
            if let Ok(mut d) = datos().write() {
                d.archivos = nuevos;
            }
        }
        *RECORRIDO.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        VERSION.fetch_add(1, Ordering::SeqCst);
        INDEXANDO.store(false, Ordering::SeqCst);
    });
}

/// Mientras existe, este hilo cede el procesador y el disco a todo lo demas.
struct Calma;

impl Calma {
    fn nueva() -> Self {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        }
        Self
    }
}

impl Drop for Calma {
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_END};
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
        }
    }
}

/// Los cambios que Windows aviso, ya filtrados: (ruta, Some(es carpeta) si esta; None si se fue).
fn anotar(cambios: Vec<(String, Option<bool>)>) {
    if cambios.is_empty() {
        return;
    }
    // Mientras se recorren los discos, el indice que se esta armando va a reemplazar a este: se espera.
    while INDEXANDO.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if let Ok(mut d) = datos().write() {
        for (r, dir) in &cambios {
            d.archivos.cambiar(r, *dir);
        }
    }
    VERSION.fetch_add(1, Ordering::SeqCst);
}

/// (cantidad de apps, cantidad de archivos, sigue indexando, archivos recorridos en esta vuelta).
pub fn estado() -> (usize, usize, bool, usize) {
    let (a, f) = datos().read().map(|d| (d.apps.len(), d.archivos.len())).unwrap_or((0, 0));
    (a, f, INDEXANDO.load(Ordering::Relaxed), CONTADOS.load(Ordering::Relaxed))
}

/// Nombre de la app instalada que se abre con `ruta` (por ejemplo "shell:AppsFolder\\...").
pub fn nombre_de(ruta: &str) -> Option<String> {
    datos().read().ok()?.apps.iter().find(|a| a.entrada.ruta.eq_ignore_ascii_case(ruta)).map(|a| a.entrada.nombre.clone())
}

/// Todas las apps, en orden alfabetico.
pub fn apps() -> Vec<Entrada> {
    refrescar_apps();
    datos().read().map(|d| d.apps.iter().filter(|a| a.existe()).map(|a| a.entrada.clone()).collect()).unwrap_or_default()
}

/// True si lo que se abre con `ruta` es una app que ya no esta instalada.
pub fn desinstalada(ruta: &str) -> bool {
    let r = ruta.to_lowercase();
    if !r.starts_with("shell:appsfolder\\") {
        return false;
    }
    let Ok(d) = datos().read() else { return false };
    // Con la lista vacia (recien iniciado) no se puede saber.
    !d.apps.is_empty() && (!d.instaladas.contains(&r) || d.apps.iter().any(|a| a.entrada.ruta.eq_ignore_ascii_case(ruta) && !a.existe()))
}

/// Programa al que apunta una app del menu Inicio, si es un archivo en un disco fijo.
unsafe fn destino_de(it: &windows::Win32::UI::Shell::IShellItem) -> Option<String> {
    use windows::core::{Interface, GUID, HSTRING};
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    // System.Link.TargetParsingPath
    const DESTINO: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
    let p = it.cast::<windows::Win32::UI::Shell::IShellItem2>().ok()?.GetString(&DESTINO).ok()?;
    let t = p.to_string().ok();
    windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
    let t = t?;
    let b = t.as_bytes();
    let en_disco = b.len() > 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\";
    // 3 = disco fijo (los de red o extraibles pueden no estar conectados ahora).
    (en_disco && windows::Win32::Storage::FileSystem::GetDriveTypeW(&HSTRING::from(&t[..3])) == 3).then_some(t)
}

/// Apps instaladas, desde "shell:AppsFolder" (las mismas que lista el menu Inicio de Windows).
/// Deja fuera las que apuntan a un programa borrado. Devuelve las apps y todas las rutas vigentes;
/// None si Windows no dio la lista.
unsafe fn listar_apps() -> Option<(Vec<App>, std::collections::HashSet<String>)> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
    use windows::Win32::UI::Shell::*;
    let mut v: Vec<App> = Vec::new();
    let carpeta = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None::<&IBindCtx>).ok()?;
    let lista = carpeta.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems).ok()?;
    let texto = |it: &IShellItem, s: SIGDN| -> Option<String> {
        let p = it.GetDisplayName(s).ok()?;
        let t = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        t
    };
    loop {
        let mut items: [Option<IShellItem>; 1] = [None];
        let mut n = 0u32;
        if lista.Next(&mut items, Some(&mut n)).is_err() || n == 0 {
            break;
        }
        let Some(it) = items[0].take() else { break };
        let (Some(nombre), Some(id)) = (texto(&it, SIGDN_NORMALDISPLAY), texto(&it, SIGDN_PARENTRELATIVEPARSING)) else { continue };
        if nombre.trim().is_empty() {
            continue;
        }
        let destino = destino_de(&it);
        if destino.as_deref().is_some_and(|d| !no_falta(d)) {
            continue;
        }
        let e = Entrada { nombre: nombre.clone(), ruta: format!("shell:AppsFolder\\{id}"), detalle: "App".into(), clase: Clase::App };
        v.push(App { plegado: plegar(&nombre), entrada: e, destino });
    }
    if v.is_empty() {
        return None;
    }
    let instaladas = v.iter().map(|a| a.entrada.ruta.to_lowercase()).collect();
    v.sort_by(|a, b| a.plegado.cmp(&b.plegado));
    v.dedup_by(|a, b| a.plegado == b.plegado);
    Some((v, instaladas))
}

fn ruta_cache() -> std::path::PathBuf {
    crate::config::carpeta().join("indice_archivos.txt")
}

/// Carga el indice guardado. Las lineas de una misma carpeta vienen seguidas, asi cada carpeta
/// se guarda una sola vez.
fn cargar_cache() {
    let Ok(f) = std::fs::File::open(ruta_cache()) else { return };
    let mut a = Archivos::default();
    let mut ultima = String::new();
    let mut id = 0u32;
    for linea in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        let (tipo, ruta) = linea.split_at(linea.len().min(2));
        let Some((padre, nombre)) = ruta.rsplit_once('\\') else { continue };
        if nombre.is_empty() {
            continue;
        }
        if padre != ultima || a.carpetas.is_empty() {
            id = a.carpeta(padre);
            ultima = padre.to_string();
        }
        a.agregar(id, nombre, tipo == "d|");
        if a.len() >= MAXIMO {
            break;
        }
    }
    a.ajustar();
    if let Ok(mut d) = datos().write() {
        d.archivos = a;
    }
}

fn guardar_cache(a: &Archivos) {
    // Aparte y despues a su lugar: cerrar Vantel a la mitad no deja un indice cortado.
    let tmp = ruta_cache().with_extension("nuevo");
    let Ok(f) = std::fs::File::create(&tmp) else { return };
    let mut w = std::io::BufWriter::new(f);
    for (i, it) in a.items.iter().enumerate() {
        let ruta = a.ruta(it);
        if !a.borrado(i, &ruta) {
            let _ = writeln!(w, "{}{ruta}", if it.es_dir { "d|" } else { "f|" });
        }
    }
    if w.flush().is_ok() {
        drop(w);
        let _ = std::fs::rename(&tmp, ruta_cache());
    }
}

/// Carpetas que no vale la pena recorrer (sistema, programas, caches y repositorios).
fn saltar(nombre: &str) -> bool {
    let n = nombre.to_lowercase();
    n.starts_with('$')
        || n.starts_with('.')
        || matches!(
            n.as_str(),
            "windows" | "windows.old" | "program files" | "program files (x86)" | "programdata" | "appdata" | "system volume information" | "node_modules" | "target" | "__pycache__" | "recovery" | "perflogs" | "msocache" | "config.msi"
                // Cachés de programas y juegos, y paquetes de Python: miles de nombres que nadie busca.
                | "cache" | "caches" | "cache2" | "code cache" | "gpucache" | "shadercache" | "dxcache" | "cachestorage" | "librarycache" | "appcache" | "httpcache" | "htmlcache" | "depotcache"
                | "site-packages" | "dist-packages" | "venv"
        )
        || n.ends_with(".dist-info")
        || n.ends_with(".egg-info")
}

/// Recorre los discos. Con `directo`, cada carpeta se agrega al indice compartido apenas se lee
/// (primera vez, sin indice guardado); si no, se arma aparte y se cambia al final.
fn recorrer(directo: bool) -> Archivos {
    use std::os::windows::fs::MetadataExt;
    CONTADOS.store(0, Ordering::Relaxed);
    let mut local = Archivos::default();
    let mut raices: Vec<std::path::PathBuf> = Vec::new();
    // Primero la carpeta del usuario (lo que mas se busca), despues los discos fijos.
    if let Ok(p) = std::env::var("USERPROFILE") {
        raices.push(std::path::PathBuf::from(p));
    }
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
        let mascara = GetLogicalDrives();
        for i in 0..26u32 {
            if mascara & (1 << i) != 0 {
                let raiz = format!("{}:\\", (b'A' + i as u8) as char);
                // 3 = disco fijo
                if GetDriveTypeW(&HSTRING::from(raiz.as_str())) == 3 {
                    raices.push(std::path::PathBuf::from(raiz));
                }
            }
        }
    }
    let mut vistos = std::collections::HashSet::new();
    let mut lote: Vec<(String, bool)> = Vec::new();
    for raiz in raices {
        let mut pila = vec![raiz];
        while let Some(dir) = pila.pop() {
            if CONTADOS.load(Ordering::Relaxed) >= MAXIMO {
                break;
            }
            let ruta_dir = dir.to_string_lossy().to_string();
            if !vistos.insert(ruta_dir.to_lowercase()) {
                continue;
            }
            let Ok(lista) = std::fs::read_dir(&dir) else { continue };
            lote.clear();
            for e in lista.flatten() {
                let nombre = e.file_name().to_string_lossy().to_string();
                let Ok(tipo) = e.file_type() else { continue };
                if tipo.is_symlink() {
                    continue;
                }
                let es_dir = tipo.is_dir();
                if es_dir {
                    if saltar(&nombre) {
                        continue;
                    }
                    // Carpetas ocultas o del sistema, fuera.
                    if let Ok(m) = e.metadata() {
                        if m.file_attributes() & 0x6 != 0 {
                            continue;
                        }
                    }
                    pila.push(e.path());
                }
                lote.push((nombre, es_dir));
            }
            if lote.is_empty() {
                continue;
            }
            CONTADOS.fetch_add(lote.len(), Ordering::Relaxed);
            let agregar = |a: &mut Archivos| {
                let id = a.carpeta(&ruta_dir);
                for (n, d) in &lote {
                    a.agregar(id, n, *d);
                }
            };
            if directo {
                if let Ok(mut d) = datos().write() {
                    agregar(&mut d.archivos);
                }
            } else {
                agregar(&mut local);
            }
        }
    }
    local
}

/// Que tan bien coincide `nombre` (ya plegado) con la busqueda. None si no coincide.
/// 0 = empieza igual, 1 = una palabra empieza igual (o las iniciales, si `iniciales`), 2 = aparece en el medio.
pub(crate) fn puntaje(nombre: &str, q: &str, palabras: &[&str], iniciales: bool) -> Option<u8> {
    const SEP: [char; 5] = [' ', '-', '_', '.', '('];
    if palabras.iter().all(|p| nombre.contains(p)) {
        return Some(if nombre.starts_with(q) {
            0
        } else if nombre.split(SEP).any(|w| w.starts_with(palabras[0])) {
            1
        } else {
            2
        });
    }
    // Iniciales: "vsc" encuentra "Visual Studio Code".
    if iniciales && palabras.len() == 1 && q.chars().count() >= 2 {
        let ini: String = nombre.split(SEP).filter_map(|w| w.chars().next()).collect();
        if ini.starts_with(q) {
            return Some(1);
        }
    }
    None
}

/// Busca en apps, ajustes y archivos. Devuelve primero las apps, despues ajustes y al final archivos.
/// Apps de Vantel para el buscador: (ruta, nombre, otros nombres con que se buscan, separados por |).
const SUITE_BUSQUEDA: [(&str, &str, &str); 11] = [
    ("vantel:archivos", "Vantel Archivos", "archivos|explorador|explorador de archivos|vantel archivos|carpetas"),
    ("vantel:notas", "Vantel Notas", "notas|vantel notas|bloc de notas|notepad|editor de texto|texto"),
    ("vantel:pdf", "Vantel PDF", "pdf|visor pdf|lector pdf|firmar|firma"),
    ("vantel:tareas", "Vantel Monitor", "tareas|monitor|administrador de tareas|procesos|task manager"),
    ("vantel:cleaner", "Vantel Cleaner", "cleaner|ccleaner|limpiar|limpieza|desinstalador|desinstalar|desinstalar programas|quitar programas|actualizador|actualizar programas|updates|winget|uninstall|clean|espacio|disco lleno|duplicados|temporales|telemetria|bloatware"),
    ("vantel:descargas", "Vantel Descargas", "descargas|gestor de descargas|bajar|download"),
    ("vantel:video", "Vantel Video", "video|reproductor de video|pelicula|player"),
    ("vantel:imagenes", "Vantel Imágenes", "imagenes|imágenes|fotos|visor de imagenes|visor de fotos|galeria|photos|imageglass"),
    ("vantel:musica", "Vantel Música", "musica|reproductor de musica|canciones|music"),
    ("vantel:mail", "Vantel Mail", "connect|correo|correos|email|mail|mensajes|bandeja de entrada|chat|telegram|matrix|slack|discord"),
    ("vantel:configurar", "Vantel Ajustes", "ajustes de vantel|ajustes|configuracion|configurar vantel|vantel"),
];

pub fn buscar(texto: &str, max: usize) -> Vec<Entrada> {
    let q = plegar(texto.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let palabras: Vec<&str> = q.split_whitespace().collect();
    let mut res: Vec<Entrada> = Vec::new();
    // Una cuenta va primero, con su resultado listo para copiar.
    if let Some(v) = calcular(texto) {
        let n = numero(v);
        res.push(Entrada { nombre: format!("= {n}"), ruta: format!("vantel:calc:{n}"), detalle: texto.trim().to_string(), clase: Clase::Calculo });
    } else if let Some((v, u)) = convertir(texto) {
        let n = numero(v);
        res.push(Entrada { nombre: format!("= {n} {u}"), ruta: format!("vantel:calc:{n}"), detalle: texto.trim().to_string(), clase: Clase::Calculo });
    }
    res.extend(crate::buscar_mas::antes(texto));
    // Apps de Vantel (no estan en el menu Inicio de Windows: se abren por dentro).
    let mut suite: Vec<(u8, usize, Entrada)> = SUITE_BUSQUEDA
        .iter()
        .filter(|s| crate::modulos::activa(s.0))
        .filter_map(|(ruta, nombre, otros)| {
            let nombre = crate::i18n::tr(nombre);
            let mejor = std::iter::once(nombre.to_string()).chain(otros.split('|').map(|s| s.to_string())).filter_map(|n| puntaje(&plegar(&n), &q, &palabras, true)).min()?;
            Some((mejor, nombre.len(), Entrada { nombre: nombre.to_string(), ruta: ruta.to_string(), detalle: "Vantel".into(), clase: Clase::App }))
        })
        .collect();
    suite.sort_by_key(|x| (x.0, x.1));
    res.extend(suite.into_iter().map(|x| x.2));
    let Ok(d) = datos().read() else { return res };
    // Apps: mejor coincidencia primero; a igual coincidencia, la mas usada.
    let mut apps: Vec<(u8, std::cmp::Reverse<u32>, usize, &App)> = d.apps.iter().filter_map(|a| puntaje(&a.plegado, &q, &palabras, true).map(|p| (p, std::cmp::Reverse(usos_de(&a.entrada.ruta)), a.plegado.len(), a))).collect();
    apps.sort_by_key(|x| (x.0, x.1, x.2));
    res.extend(apps.iter().filter(|x| x.3.existe()).take(8).map(|x| x.3.entrada.clone()));
    res.extend(crate::buscar_mas::medio(&q, &palabras));
    let mut aj: Vec<(u8, usize, Entrada)> = AJUSTES
        .iter()
        .filter_map(|(n, r)| {
            let n = &crate::i18n::tr(n);
            let m = plegar(n);
            puntaje(&m, &q, &palabras, true).map(|p| (p, m.len(), Entrada { nombre: n.to_string(), ruta: r.to_string(), detalle: crate::i18n::tr("Ajuste de Windows").into(), clase: Clase::Ajuste }))
        })
        .collect();
    aj.sort_by_key(|x| (x.0, x.1));
    res.extend(aj.into_iter().take(4).map(|x| x.2));
    res.extend(crate::buscar_mas::propio(texto, &q, &palabras));
    // Archivos: se juntan los mejores sin ordenar todo el indice.
    let quedan = max.saturating_sub(res.len());
    if quedan > 0 {
        let a = &d.archivos;
        let mut f: Vec<(u8, bool, usize, usize)> = Vec::new();
        for (i, it) in a.items.iter().enumerate() {
            if let Some(p) = puntaje(a.minus(it), &q, &palabras, false) {
                f.push((p, !it.es_dir, a.carpeta_de(it).len() + it.largo as usize, i));
                if f.len() > 4000 {
                    f.sort_by_key(|x| (x.0, x.1, x.2));
                    // Con margen, por si algunos ya se borraron.
                    f.truncate(quedan * 4 + 64);
                }
            }
        }
        f.sort_by_key(|x| (x.0, x.1, x.2));
        // Lo que se borro despues de armar el indice no se muestra.
        let vivos = f.into_iter().map(|x| (x.3, a.items[x.3])).filter(|(i, it)| {
            let ruta = a.ruta(it);
            !a.borrado(*i, &ruta) && sigue_estando(&ruta)
        });
        for (_, it) in vivos.take(quedan) {
            res.push(Entrada {
                nombre: a.nombre(&it).to_string(),
                ruta: a.ruta(&it),
                detalle: a.carpeta_de(&it).to_string(),
                clase: if it.es_dir { Clase::Carpeta } else { Clase::Archivo },
            });
        }
    }
    // Los que lo dicen por dentro y no salieron ya por el nombre.
    let dentro: Vec<Entrada> = crate::buscar_mas::adentro(texto).into_iter().filter(|e| !res.iter().any(|x| x.ruta.eq_ignore_ascii_case(&e.ruta))).collect();
    res.extend(dentro);
    // Al final, buscarlo en la web.
    res.push(Entrada { nombre: crate::i18n::fmt("Buscar «{}» en la web", &[&texto.trim()]), ruta: url_web(texto), detalle: crate::i18n::tr("Se abre en tu navegador").into(), clase: Clase::Web });
    res
}

#[cfg(test)]
mod pruebas_archivos {
    use super::*;
    use std::time::Duration;

    #[test]
    fn se_recorre_una_vez() {
        let m = |x: u64| Some(Duration::from_secs(x * 60));
        assert!(toca_recorrer(None, false));
        // Abrir el menu mil veces en el dia no vuelve a leer el disco.
        assert!(!toca_recorrer(m(0), false) && !toca_recorrer(m(600), false));
        assert!(toca_recorrer(m(24 * 60 + 1), false));
        assert!(!toca_recorrer(m(5), true) && toca_recorrer(m(11), true));
    }

    #[test]
    fn cambios_sin_recorrer() {
        let mut a = Archivos::default();
        let c = a.carpeta("D:\\casa");
        a.agregar(c, "fotos", true);
        a.agregar(c, "cuentas.xlsx", false);
        let f = a.carpeta("D:\\casa\\fotos");
        a.agregar(f, "mar.jpg", false);
        let vivos = |a: &Archivos| {
            let mut v: Vec<String> = a.items.iter().enumerate().map(|(i, x)| (i, a.ruta(x))).filter(|(i, r)| !a.borrado(*i, r)).map(|x| x.1).collect();
            v.sort();
            v
        };
        a.cambiar("D:\\casa\\nuevo.txt", Some(false));
        a.cambiar("D:\\casa\\nuevo.txt", Some(false));
        assert_eq!(vivos(&a).iter().filter(|r| r.ends_with("nuevo.txt")).count(), 1);
        // Borrar una carpeta se lleva lo de adentro, tambien con otras mayusculas.
        a.cambiar("D:\\Casa\\Fotos", None);
        assert_eq!(vivos(&a), ["D:\\casa\\cuentas.xlsx", "D:\\casa\\nuevo.txt"]);
        // Volver a crearla no revive lo que tenia.
        a.cambiar("D:\\casa\\fotos", Some(true));
        a.cambiar("D:\\casa\\fotos\\sol.jpg", Some(false));
        assert_eq!(vivos(&a), ["D:\\casa\\cuentas.xlsx", "D:\\casa\\fotos", "D:\\casa\\fotos\\sol.jpg", "D:\\casa\\nuevo.txt"]);
        a.cambiar("D:\\suelto.txt", Some(false));
        assert!(vivos(&a).contains(&"D:\\suelto.txt".to_string()));
    }
}

#[cfg(test)]
mod pruebas_calculo {
    use super::*;

    #[test]
    fn cuentas() {
        let c = |t: &str| calcular(t).map(|v| (v * 1e6).round() / 1e6);
        assert_eq!(c("2x2="), Some(4.0));
        assert_eq!(c("3 * 4 / 2"), Some(6.0));
        assert_eq!(c("10:4"), Some(2.5));
        assert_eq!(c("2^10"), Some(1024.0));
        assert_eq!(c("-2^2"), Some(-4.0));
        assert_eq!(c("raiz(16)+1"), Some(5.0));
        assert_eq!(c("5!"), Some(120.0));
        assert_eq!(c("20% de 150"), Some(30.0));
        assert_eq!(c("100 + 10%"), Some(110.0));
        assert_eq!(c("7 % 3"), Some(1.0));
        assert_eq!(c("2(3+1)"), Some(8.0));
        assert_eq!(c("sin(30)"), Some(0.5));
        assert_eq!(c("1,5*2"), Some(3.0));
        assert_eq!(c("42"), None);
        assert_eq!(c("hola"), None);
    }

    #[test]
    fn conversiones() {
        let v = |t: &str| convertir(t).map(|(v, _)| (v * 1000.0).round() / 1000.0);
        assert_eq!(v("1 km a m"), Some(1000.0));
        assert_eq!(v("100 c a f"), Some(212.0));
        assert_eq!(v("1 gb en mb"), Some(1024.0));
        assert_eq!(v("2 h a min"), Some(120.0));
        assert_eq!(v("1 kg a m"), None);
        // En ingles, con las palabras completas.
        assert_eq!(v("10 km to miles"), Some(6.214));
        assert_eq!(v("6 feet to inches"), Some(72.0));
        assert_eq!(v("2 pounds in ounces"), Some(32.0));
        assert_eq!(v("3 days to hours"), Some(72.0));
    }

    #[test]
    fn decimales_segun_el_idioma() {
        assert_eq!(escribir_numero(6.25, true), "6.25");
        assert_eq!(escribir_numero(6.25, false), "6,25");
        assert_eq!(escribir_numero(12.0, true), "12");
    }
}

#[cfg(test)]
mod pruebas_apps {
    use super::*;
    use std::time::{Duration, Instant};

    /// Espera a que se cumpla, releyendo las apps como lo hacen las ventanas abiertas.
    fn esperar(que: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(40), "no llego: {que}");
            refrescar_apps();
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{que}: {} ms", t.elapsed().as_millis());
    }

    /// Instala y desinstala una app de mentira en el menu Inicio de este usuario (y la limpia).
    /// cargo test apps_al_dia -- --ignored --nocapture
    #[test]
    #[ignore]
    fn apps_al_dia() {
        struct Limpiar(std::path::PathBuf, std::path::PathBuf);
        impl Drop for Limpiar {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        const NOMBRE: &str = "Vantel Prueba Fantasma";
        let dir = std::env::temp_dir().join("vantel-prueba-fantasma");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("fantasma.exe");
        let lnk = std::path::Path::new(&std::env::var("APPDATA").unwrap()).join(format!("Microsoft\\Windows\\Start Menu\\Programs\\{NOMBRE}.lnk"));
        let _l = Limpiar(lnk.clone(), dir.clone());
        let origen = std::path::Path::new(&std::env::var("WINDIR").unwrap()).join("System32\\where.exe");
        std::fs::copy(&origen, &exe).unwrap();

        let t = Instant::now();
        iniciar_apps();
        while apps().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("primera lectura: {} ms, {} apps", t.elapsed().as_millis(), apps().len());
        let muertas: Vec<String> = datos().read().unwrap().apps.iter().filter(|a| a.destino.as_deref().is_some_and(|d| !no_falta(d))).map(|a| a.entrada.nombre.clone()).collect();
        assert!(muertas.is_empty(), "{muertas:?}");
        println!("Discord en la lista: {}", apps().iter().any(|e| e.nombre == "Discord"));

        let esta = || apps().iter().any(|e| e.nombre == NOMBRE);
        let en_busqueda = || buscar(NOMBRE, 40).iter().any(|e| e.clase == Clase::App && e.nombre == NOMBRE);
        let antes = version();
        let orden = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Save()", lnk.display(), exe.display());
        assert!(std::process::Command::new("powershell").args(["-NoProfile", "-Command", &orden]).status().unwrap().success());
        esperar("instalada, aparece", || esta() && en_busqueda());
        assert!(version() > antes, "las ventanas abiertas se enteran");
        let ruta = apps().into_iter().find(|e| e.nombre == NOMBRE).unwrap().ruta;
        assert!(!desinstalada(&ruta));

        // Desinstalador que deja el acceso directo, como el de Discord: desaparece en el acto.
        let antes = version();
        std::fs::remove_file(&exe).unwrap();
        let t = Instant::now();
        assert!(!esta() && !en_busqueda() && desinstalada(&ruta));
        println!("borrado el programa, desaparece: {} ms", t.elapsed().as_millis());
        esperar("y avisa a las ventanas abiertas", || version() > antes);

        // Se reinstala, y despues un desinstalador normal que quita el acceso directo.
        std::fs::copy(&origen, &exe).unwrap();
        esperar("reinstalada, vuelve", &esta);
        std::fs::remove_file(&lnk).unwrap();
        esperar("quitado el acceso directo, desaparece", || !esta() && desinstalada(&ruta));
    }
}

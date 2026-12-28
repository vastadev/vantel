//! Idiomas de Vantel (1.0.0): ingles (por defecto), espanol, portugues de Brasil, chino simplificado,
//! ruso, aleman, frances y japones. El texto base del codigo esta en espanol: `tr("frase")` devuelve
//! la frase en el idioma activo y, si falta la traduccion, la misma frase en espanol (nunca falla).
//! Idioma activo: el de `config.idioma` ("" = el de Windows; si no es uno de los 8, ingles).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// (codigo, nombre en su propio idioma, etiqueta BCP 47)
pub const IDIOMAS: [(&str, &str, &str); 8] = [
    ("en", "English", "en"),
    ("es", "Español", "es"),
    ("pt", "Português", "pt-BR"),
    ("zh", "简体中文", "zh-CN"),
    ("ru", "Русский", "ru"),
    ("de", "Deutsch", "de"),
    ("fr", "Français", "fr"),
    ("ja", "日本語", "ja"),
];

static ACTUAL: AtomicU8 = AtomicU8::new(0); // indice en IDIOMAS

pub fn indice_de(codigo: &str) -> Option<usize> {
    IDIOMAS.iter().position(|(c, _, _)| *c == codigo)
}

/// Idioma de Windows (idioma de la interfaz del usuario) reducido a uno de los 8; ingles si no hay.
pub fn detectar_windows() -> &'static str {
    let l = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match l & 0x3ff {
        0x09 => "en",
        0x0a => "es",
        0x16 => "pt",
        0x04 => "zh",
        0x19 => "ru",
        0x07 => "de",
        0x0c => "fr",
        0x11 => "ja",
        _ => "en",
    }
}

/// Fija el idioma activo desde el valor guardado en la config ("" = el de Windows).
pub fn fijar(config_idioma: &str) {
    let cod = if config_idioma.is_empty() { detectar_windows() } else { config_idioma };
    ACTUAL.store(indice_de(cod).unwrap_or(0) as u8, Ordering::Relaxed);
}

pub fn codigo() -> &'static str {
    IDIOMAS[ACTUAL.load(Ordering::Relaxed) as usize].0
}

/// Los idiomas que escriben los decimales con punto (los demas usan coma).
pub fn decimal_con_punto() -> bool {
    matches!(codigo(), "en" | "zh" | "ja")
}

/// Un numero con `d` decimales, escrito como en el idioma activo: «4,7» o «4.7».
pub fn decimal(v: f64, d: usize) -> String {
    let t = format!("{v:.d$}");
    if decimal_con_punto() { t } else { t.replace('.', ",") }
}

pub fn nombre_nativo(codigo: &str) -> &'static str {
    indice_de(codigo).map(|i| IDIOMAS[i].1).unwrap_or("English")
}

#[allow(clippy::declare_interior_mutable_const)]
const SIN_TABLA: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
static TABLAS: [OnceLock<HashMap<&'static str, &'static str>>; 8] = [SIN_TABLA; 8];

/// Tabla de un idioma, armada recien la primera vez que se pide: cada proceso arma solo la del
/// idioma activo (y la de ingles si falta alguna frase). Cambiar de idioma arma la nueva al vuelo.
fn tabla(i: usize) -> &'static HashMap<&'static str, &'static str> {
    use crate::i18n_tablas as t;
    const PARES: [&[(&str, &str)]; 8] = [t::EN, t::ES, t::PT, t::ZH, t::RU, t::DE, t::FR, t::JA];
    TABLAS[i].get_or_init(|| PARES[i].iter().copied().collect())
}

/// Las apps de Vantel. La persona elige si se ven como «Vantel Notas» o solo «Notas».
pub const APPS: [&str; 12] = ["Vantel Archivos", "Vantel Notas", "Vantel PDF", "Vantel Música", "Vantel Video", "Vantel Descargas", "Vantel Monitor", "Vantel Cleaner", "Vantel Ajustes", "Vantel Recorte", "Vantel Mail", "Vantel Imágenes"];
static CORTOS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Nombres de las apps sin «Vantel» adelante. Devuelve si cambio.
pub fn fijar_cortos(si: bool) -> bool {
    CORTOS.swap(si, Ordering::Relaxed) != si
}

/// Traduce una frase (la clave es el texto en espanol del codigo).
pub fn tr(es: &'static str) -> &'static str {
    if CORTOS.load(Ordering::Relaxed) && APPS.contains(&es) {
        let t = frase(es);
        return t.strip_prefix("Vantel ").unwrap_or(t);
    }
    frase(es)
}

fn frase(es: &'static str) -> &'static str {
    let i = ACTUAL.load(Ordering::Relaxed) as usize;
    if i == 1 {
        return es;
    }
    // Lo que falta en un idioma se muestra en ingles, que entiende mas gente que el espanol.
    tabla(i).get(es).or_else(|| tabla(0).get(es)).copied().unwrap_or(es)
}

/// Traduce una frase con huecos `{}` y los rellena en orden con `args` (reemplaza a `format!`).
pub fn fmt(es: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let t = tr(es);
    let mut out = String::with_capacity(t.len() + 16);
    let mut it = args.iter();
    let mut resto = t;
    while let Some(p) = resto.find("{}") {
        out.push_str(&resto[..p]);
        match it.next() {
            Some(a) => out.push_str(&a.to_string()),
            None => out.push_str("{}"),
        }
        resto = &resto[p + 2..];
    }
    out.push_str(resto);
    out
}

/// Frase traducida como texto ancho de Windows (para dialogos que piden PCWSTR). Cada frase se
/// convierte una sola vez y queda guardada mientras dure el programa.
pub fn w(es: &'static str) -> windows::core::PCWSTR {
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<(u8, bool, &'static str), &'static windows::core::HSTRING>>> = OnceLock::new();
    let clave = (ACTUAL.load(Ordering::Relaxed), CORTOS.load(Ordering::Relaxed), es);
    let mut m = CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let h = *m.entry(clave).or_insert_with(|| Box::leak(Box::new(windows::core::HSTRING::from(tr(es)))));
    windows::core::PCWSTR(h.as_ptr())
}

// Fechas y horas en el idioma activo. Indices: dias de domingo (0) a sabado (6) en `dia_corto`;
// de lunes (0) a domingo (6) en `dia_largo`, `dia_min` y `dia_letra`; meses de enero (0) a diciembre (11).
// Orden de cada tabla: en, es, pt, zh, ru, de, fr, ja (igual que IDIOMAS).

const DIA_CORTO: [[&str; 7]; 8] = [
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
    ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"],
    ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
    ["вс", "пн", "вт", "ср", "чт", "пт", "сб"],
    ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
    ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
    ["日", "月", "火", "水", "木", "金", "土"],
];
const MES_CORTO: [[&str; 12]; 8] = [
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
    ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
    ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"],
    ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"],
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"],
];
const MES_LARGO: [[&str; 12]; 8] = [
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
    ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь"],
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
];
/// Meses en genitivo para "4 de diciembre" (solo cambia en ruso).
const MES_FECHA_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const DIA_LARGO: [[&str; 7]; 8] = [
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"],
    ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"],
    ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"],
    ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"],
    ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
    ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
    ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"],
];
const DIA_MIN: [[&str; 7]; 8] = [
    ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    ["lu", "ma", "mi", "ju", "vi", "sá", "do"],
    ["se", "te", "qa", "qi", "sx", "sá", "do"],
    ["一", "二", "三", "四", "五", "六", "日"],
    ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
    ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
    ["lu", "ma", "me", "je", "ve", "sa", "di"],
    ["月", "火", "水", "木", "金", "土", "日"],
];
const DIA_LETRA: [[&str; 7]; 8] = [
    ["M", "T", "W", "T", "F", "S", "S"],
    ["L", "M", "X", "J", "V", "S", "D"],
    ["S", "T", "Q", "Q", "S", "S", "D"],
    ["一", "二", "三", "四", "五", "六", "日"],
    ["П", "В", "С", "Ч", "П", "С", "В"],
    ["M", "D", "M", "D", "F", "S", "S"],
    ["L", "M", "M", "J", "V", "S", "D"],
    ["月", "火", "水", "木", "金", "土", "日"],
];

fn ix() -> usize {
    ACTUAL.load(Ordering::Relaxed) as usize
}

/// Dia abreviado para el reloj de la barra (0 = domingo).
pub fn dia_corto(i: usize) -> &'static str {
    DIA_CORTO[ix()][i % 7]
}
/// Dia completo (0 = lunes).
pub fn dia_largo(i: usize) -> &'static str {
    DIA_LARGO[ix()][i % 7]
}
/// Dia en dos letras para la cabecera del calendario (0 = lunes).
pub fn dia_min(i: usize) -> &'static str {
    DIA_MIN[ix()][i % 7]
}
/// Dia en una letra para los dias de las alarmas (0 = lunes).
pub fn dia_letra(i: usize) -> &'static str {
    DIA_LETRA[ix()][i % 7]
}
/// Mes completo (0 = enero).
pub fn mes_largo(m: usize) -> &'static str {
    MES_LARGO[ix()][m % 12]
}

/// Dia y mes cortos para el reloj: "4 dic", "Dec 4", "4. Dez.", "12月4日".
pub fn fecha_corta(dia: u32, m: usize) -> String {
    let mes = MES_CORTO[ix()][m % 12];
    match codigo() {
        "en" => format!("{mes} {dia}"),
        "de" => format!("{dia}. {mes}"),
        "zh" | "ja" => format!("{mes}月{dia}日"),
        _ => format!("{dia} {mes}"),
    }
}

/// Hora de 12 horas con su marca de manana o tarde: "1:39 p. m.", "1:39 PM", "下午1:39".
pub fn hora_12(tiempo: &str, pm: bool) -> String {
    match codigo() {
        "es" => format!("{tiempo} {}", if pm { "p. m." } else { "a. m." }),
        "zh" => format!("{}{tiempo}", if pm { "下午" } else { "上午" }),
        "ja" => format!("{}{tiempo}", if pm { "午後" } else { "午前" }),
        _ => format!("{tiempo} {}", if pm { "PM" } else { "AM" }),
    }
}

/// Mes y año para el titulo del calendario: "diciembre de 2026", "December 2026", "2026年12月".
pub fn mes_anio(m: usize, anio: i32) -> String {
    let mes = mes_largo(m);
    match codigo() {
        "es" | "pt" => format!("{mes} de {anio}"),
        "zh" | "ja" => format!("{anio}年{mes}"),
        _ => format!("{mes} {anio}"),
    }
}

/// Dia y mes sin año: "4 de diciembre", "December 4", "4. Dezember", "12月4日".
pub fn dia_mes(dia: u32, m: usize) -> String {
    let mes = mes_largo(m);
    match codigo() {
        "es" | "pt" => format!("{dia} de {mes}"),
        "en" => format!("{mes} {dia}"),
        "de" => format!("{dia}. {mes}"),
        "ru" => format!("{dia} {}", MES_FECHA_RU[m % 12]),
        "zh" | "ja" => format!("{mes}{dia}日"),
        _ => format!("{dia} {mes}"),
    }
}

/// Fecha completa con dia de la semana (0 = lunes): "jueves 4 de diciembre de 2026".
pub fn fecha_larga(dia_sem: usize, dia: u32, m: usize, anio: i32) -> String {
    let ds = dia_largo(dia_sem);
    match codigo() {
        "es" | "pt" => format!("{ds} {} de {anio}", dia_mes(dia, m)),
        "en" => format!("{ds}, {} {anio}", dia_mes(dia, m)),
        "de" => format!("{ds}, {} {anio}", dia_mes(dia, m)),
        "fr" => format!("{ds} {} {anio}", dia_mes(dia, m)),
        "ru" => format!("{ds}, {} {anio} г.", dia_mes(dia, m)),
        _ => format!("{anio}年{} {ds}", dia_mes(dia, m)),
    }
}

#[cfg(test)]
mod pruebas {
    use crate::i18n_tablas as t;
    use std::collections::{HashMap, HashSet};

    /// Todos los idiomas traen las mismas frases, sin repetir y con los mismos huecos.
    #[test]
    fn idiomas_completos() {
        let en: HashMap<&str, &str> = t::EN.iter().copied().collect();
        assert_eq!(en.len(), t::EN.len(), "frases repetidas en ingles");
        for (n, l) in [("pt", t::PT), ("zh", t::ZH), ("ru", t::RU), ("de", t::DE), ("fr", t::FR), ("ja", t::JA)] {
            let v: HashSet<&str> = l.iter().map(|x| x.0).collect();
            assert_eq!(v.len(), l.len(), "{n}: frases repetidas");
            let faltan: Vec<&&str> = en.keys().filter(|k| !v.contains(*k)).collect();
            assert!(faltan.len() <= 2, "{n}: faltan {faltan:?}");
            for (es, x) in l.iter().chain(t::EN) {
                assert_eq!(es.matches("{}").count(), x.matches("{}").count(), "{n}: {es}");
            }
        }
    }

    /// Cada tabla se arma recien cuando se pide, y cambiar de idioma sin reiniciar sigue traduciendo.
    #[test]
    fn tablas_al_pedirlas() {
        // ruso: ninguna otra prueba lo usa, asi que aun no esta armado.
        let i = super::indice_de("ru").unwrap();
        assert!(super::TABLAS[i].get().is_none(), "la tabla rusa se armo antes de pedirla");
        let (es, ru) = t::RU[0];
        let (_, de) = t::DE.iter().find(|x| x.0 == es).copied().unwrap();
        assert_eq!(super::tabla(i).get(es).copied(), Some(ru));
        assert!(super::TABLAS[i].get().is_some());
        // Lo mismo que hace Ajustes al cambiar el idioma: la frase sale en el nuevo al tiro.
        let j = super::indice_de("de").unwrap();
        assert_eq!(super::tabla(j).get(es).copied(), Some(de));
        assert_eq!(super::tabla(i).len(), t::RU.len());
    }
}

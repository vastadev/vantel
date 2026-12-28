//! Lo que el buscador y el menu Inicio encuentran ademas de apps y archivos: ventanas abiertas, ordenes,
//! textos guardados, emojis, monedas, la hora de otras ciudades, lo copiado, notas, pendientes, correos y
//! lo que dicen los archivos por dentro.
//!
//! Lo lento (correos, archivos por dentro y el cambio de monedas) se busca en otro hilo: cuando llega, sube
//! la version del indice y la lista se rehace sola.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;

use crate::i18n::{fmt, tr};
use crate::indice::{numero, plegar, puntaje, Clase, Entrada, VERSION};

/// Lo que empieza asi no es una ruta: lo atiende `hacer`.
pub const PREFIJO: &str = "vantel:hacer:";

fn mas(que: impl AsRef<str>, nombre: impl Into<String>, detalle: impl Into<String>) -> Entrada {
    Entrada { nombre: nombre.into(), ruta: format!("{PREFIJO}{}", que.as_ref()), detalle: detalle.into(), clase: Clase::Mas }
}

/// Una sola linea y sin pasarse.
fn corto(t: &str, max: usize) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max { format!("{}…", t.chars().take(max).collect::<String>()) } else { t }
}

// --------------------------------------------------------------------------------- lo primero

/// Ciudades que se preguntan mas, con su zona de Windows. Windows da los nombres en su propio idioma, y
/// de muchas zonas no nombra ninguna ciudad («Hora del este»).
const CIUDADES: [(&str, &str); 38] = [
    ("Tokyo Standard Time", "Tokyo|Tokio|Osaka"),
    ("Korea Standard Time", "Seoul|Seúl"),
    ("China Standard Time", "Beijing|Pekín|Shanghai|Shanghái|Hong Kong"),
    ("Taipei Standard Time", "Taipei|Taipéi"),
    ("Singapore Standard Time", "Singapore|Singapur|Kuala Lumpur"),
    ("SE Asia Standard Time", "Bangkok|Jakarta|Yakarta|Hanoi"),
    ("India Standard Time", "Mumbai|Delhi|New Delhi|Nueva Delhi|Bangalore"),
    ("Arabian Standard Time", "Dubai|Dubái|Abu Dhabi"),
    ("Israel Standard Time", "Jerusalem|Jerusalén|Tel Aviv"),
    ("Turkey Standard Time", "Istanbul|Estambul"),
    ("Russian Standard Time", "Moscow|Moscú"),
    ("Egypt Standard Time", "Cairo|El Cairo"),
    ("South Africa Standard Time", "Johannesburg|Johannesburgo|Cape Town|Ciudad del Cabo"),
    ("W. Central Africa Standard Time", "Lagos"),
    ("GTB Standard Time", "Athens|Atenas|Bucharest|Bucarest"),
    ("FLE Standard Time", "Helsinki|Kyiv|Kiev"),
    ("GMT Standard Time", "London|Londres|Lisbon|Lisboa|Dublin|Dublín"),
    ("Romance Standard Time", "Madrid|Paris|París|Barcelona|Brussels|Bruselas"),
    ("W. Europe Standard Time", "Berlin|Berlín|Rome|Roma|Amsterdam|Ámsterdam|Vienna|Viena|Zurich|Zúrich|Stockholm|Estocolmo|Milan|Milán"),
    ("Central European Standard Time", "Warsaw|Varsovia"),
    ("Central Europe Standard Time", "Prague|Praga|Budapest"),
    ("Argentina Standard Time", "Buenos Aires"),
    ("E. South America Standard Time", "São Paulo|Sao Paulo|Rio de Janeiro|Río de Janeiro|Brasilia"),
    ("Montevideo Standard Time", "Montevideo"),
    ("Pacific SA Standard Time", "Santiago"),
    ("SA Western Standard Time", "La Paz"),
    ("Paraguay Standard Time", "Asunción"),
    ("Venezuela Standard Time", "Caracas"),
    ("SA Pacific Standard Time", "Bogotá|Lima|Quito|Panamá|Panama"),
    ("Central Standard Time (Mexico)", "Ciudad de México|Mexico City|México|Guadalajara|Monterrey"),
    ("Eastern Standard Time", "New York|Nueva York|Miami|Washington|Boston|Toronto|Atlanta"),
    ("Central Standard Time", "Chicago|Houston|Dallas"),
    ("Mountain Standard Time", "Denver"),
    ("Pacific Standard Time", "Los Angeles|Los Ángeles|San Francisco|Seattle|Las Vegas|Vancouver"),
    ("Hawaiian Standard Time", "Honolulu|Hawaii|Hawái"),
    ("AUS Eastern Standard Time", "Sydney|Sídney|Melbourne"),
    ("W. Australia Standard Time", "Perth"),
    ("New Zealand Standard Time", "Auckland|Wellington"),
];

/// Respuestas directas: un texto guardado, un emoji, un cambio de moneda, la hora en otra parte.
pub fn antes(texto: &str) -> Vec<Entrada> {
    let t = plegar(texto.trim());
    let mut v = Vec::new();
    for (i, x) in crate::con_app(|a| a.cfg.portapapeles.textos.clone()).unwrap_or_default().iter().enumerate() {
        if !x.abrevia.trim().is_empty() && plegar(x.abrevia.trim()) == t {
            v.push(mas(format!("texto:{i}"), corto(&x.texto, 80), tr("Texto guardado · Enter lo escribe")));
        }
    }
    if let Some(q) = t.strip_prefix(':').or_else(|| t.strip_prefix("emoji ")).map(str::trim) {
        v.extend(emojis(q, 12).into_iter().map(|(e, n)| mas(format!("emoji:{e}"), format!("{e}  {}", n.split(' ').take(2).collect::<Vec<_>>().join(" ")), tr("Enter lo escribe"))));
    }
    if let Some((n, de, a)) = moneda(&t) {
        v.extend(cambio(n, &de, a.as_deref()));
    }
    for p in ["hora en ", "que hora es en ", "time in ", "hora de "] {
        if let Some(q) = t.strip_prefix(p).map(str::trim).filter(|q| q.chars().count() > 2) {
            let de_24 = crate::con_app(|a| a.cfg.reloj.formato_24h).unwrap_or(false);
            // Primero las ciudades por su nombre en español o en ingles; despues, como las llama Windows.
            let ciudad = CIUDADES.iter().find_map(|(k, n)| n.split('|').find(|c| plegar(c).starts_with(q)).map(|c| (*k, c)));
            if let Some((k, c)) = ciudad {
                if let Some((h, m, d, min)) = crate::barra_extras::hora_en(k) {
                    let h = crate::barra_extras::texto_hora(h, m, de_24);
                    v.push(mas(format!("copiar:{h}"), h, format!("{c} · {}", crate::barra_extras::diferencia(d, min))));
                    break;
                }
            }
            for (k, n) in crate::barra_extras::zonas().iter().filter(|z| plegar(&z.1).split([' ', ',', ')', '(']).any(|w| w.starts_with(q)) || plegar(&z.1).contains(q)).take(3) {
                if let Some((h, m, d, min)) = crate::barra_extras::hora_en(k) {
                    let h = crate::barra_extras::texto_hora(h, m, de_24);
                    v.push(mas(format!("copiar:{h}"), h, format!("{} · {}", n, crate::barra_extras::diferencia(d, min))));
                }
            }
            break;
        }
    }
    v
}

// ------------------------------------------------------------------------- ventanas y ordenes

/// (que, nombre, otros nombres)
const ORDENES: [(&str, &str, &str); 21] = [
    ("en:bloquear", "Bloquear el equipo", "lock"),
    ("en:suspender", "Suspender el equipo", "dormir|sleep"),
    ("en:reiniciar", "Reiniciar el equipo", "restart|reboot"),
    ("en:apagar", "Apagar el equipo", "shutdown"),
    ("en:sesion", "Cerrar la sesión", "salir|logout|sign out"),
    ("sonido", "Silenciar o activar el sonido", "mute|volumen|silencio"),
    ("sw:mic", "Silenciar o activar el micrófono", "mute|mic"),
    ("sw:oscuro", "Cambiar entre modo claro y oscuro", "dark mode|tema"),
    ("sw:nomolestar", "No molestar", "do not disturb|silenciar avisos"),
    ("sw:despierto", "Mantener el equipo activo", "caffeine|no dormir|awake"),
    ("sw:papelera", "Vaciar la papelera", "empty trash|recycle bin"),
    ("sw:portapapeles", "Vaciar el portapapeles", "clipboard"),
    ("sw:ocultos", "Mostrar u ocultar los archivos ocultos", "hidden files"),
    ("sw:escritorio", "Mostrar u ocultar los íconos del escritorio", "desktop icons"),
    ("captura", "Capturar la pantalla", "screenshot|recorte|pantallazo"),
    ("grabar", "Grabar la pantalla", "record"),
    ("aco:mitades", "Acomodar ventanas: lado a lado", "split|dividir|mitad"),
    ("aco:columnas", "Acomodar ventanas: columnas", "columns"),
    ("aco:principal", "Acomodar ventanas: una grande y las demás", "main"),
    ("aco:cuadros", "Acomodar ventanas: en cuadros", "grid|cuadricula|mosaico"),
    ("aco:volver", "Acomodar ventanas: volver a como estaban", "undo"),
];

pub fn medio(q: &str, palabras: &[&str]) -> Vec<Entrada> {
    let mut v: Vec<(u8, usize, Entrada)> = Vec::new();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let ventanas = crate::con_app(|a| crate::desplegables::ventanas_selector(a)).unwrap_or_default();
    for (app, h) in ventanas {
        let titulo = crate::apps::titulo(h);
        let p = [&titulo, &app].iter().filter_map(|t| puntaje(&plegar(t), q, palabras, false)).min();
        if let Some(p) = p {
            let exe = crate::apps::ruta_ventana(h).unwrap_or_default();
            v.push((p, 0, mas(format!("win:{h}:{exe}"), corto(if titulo.is_empty() { &app } else { &titulo }, 90), fmt("Ventana abierta · {}", &[&app]))));
        }
    }
    v.sort_by_key(|x| x.0);
    v.truncate(4);
    let mut o: Vec<(u8, usize, Entrada)> = ORDENES
        .iter()
        .filter(|x| x.0 != "aco:volver" || crate::acomodar::se_puede_volver())
        .filter_map(|(k, original, otros)| {
            // Con el idioma elegido, en español y con los nombres en ingles.
            let n = tr(original);
            let p = [n, original].into_iter().chain(otros.split('|')).filter_map(|t| puntaje(&plegar(t), q, palabras, false)).min()?;
            // Con una sola letra coincidente al medio de una palabra seria puro ruido.
            (p < 2 || q.chars().count() > 3).then(|| (p, n.len(), mas(k, n, tr("Acción"))))
        })
        .collect();
    o.sort_by_key(|x| (x.0, x.1));
    v.extend(o.into_iter().take(4));
    v.into_iter().map(|x| x.2).collect()
}

// ------------------------------------------------------------------------------ lo de la persona

struct Aparte {
    /// Para que texto son.
    texto: String,
    correos: Vec<Entrada>,
    adentro: Vec<Entrada>,
}
static APARTE: Mutex<Aparte> = Mutex::new(Aparte { texto: String::new(), correos: Vec::new(), adentro: Vec::new() });
static PEDIDO: Mutex<String> = Mutex::new(String::new());

/// Notas, pendientes, lo copiado y correos.
pub fn propio(texto: &str, q: &str, palabras: &[&str]) -> Vec<Entrada> {
    if q.chars().count() < 3 {
        return Vec::new();
    }
    let calza = |t: &str| palabras.iter().all(|p| plegar(t).contains(p));
    let mut v = crate::con_app(|a| {
        let mut v = Vec::new();
        v.extend(a.notas.lista.iter().filter(|n| calza(&n.texto)).take(3).map(|n| mas(format!("nota:{}", n.id), corto(&n.titulo(), 80), tr("Nota"))));
        v.extend(a.tareas.lista.iter().filter(|n| calza(&n.texto)).take(3).map(|n| mas("tareas", corto(&n.texto, 80), if n.hecha { tr("Pendiente · ya está hecho") } else { tr("Pendiente") })));
        v.extend(a.portapapeles.lista.iter().filter(|e| !e.texto.is_empty() && calza(e.texto.get(..e.texto.len().min(20_000)).unwrap_or(&e.texto))).take(3).map(|e| mas(format!("copiado:{:016x}", huella(&e.texto)), corto(&e.texto, 90), tr("Lo copiaste antes · Enter lo escribe"))));
        v
    })
    .unwrap_or_default();
    let l = APARTE.lock().unwrap_or_else(|e| e.into_inner());
    if l.texto == texto.trim() {
        v.extend(l.correos.iter().cloned());
    } else {
        drop(l);
        pedir(texto.trim());
    }
    v
}

/// Los archivos que dicen por dentro lo que se busca.
pub fn adentro(texto: &str) -> Vec<Entrada> {
    let l = APARTE.lock().unwrap_or_else(|e| e.into_inner());
    if l.texto == texto.trim() { l.adentro.clone() } else { Vec::new() }
}

fn huella(t: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn pedir(t: &str) {
    if cfg!(test) {
        return;
    }
    {
        let mut p = PEDIDO.lock().unwrap_or_else(|e| e.into_inner());
        if *p == t {
            return;
        }
        *p = t.to_string();
    }
    let t = t.to_string();
    let dentro = crate::con_app(|a| a.cfg.inicio.buscar_dentro).unwrap_or(false);
    std::thread::spawn(move || {
        // Se espera a que deje de escribir.
        std::thread::sleep(Duration::from_millis(320));
        if *PEDIDO.lock().unwrap_or_else(|e| e.into_inner()) != t {
            return;
        }
        let correos = crate::mail::buscar_rapido(&t, 4).into_iter().map(|(id, asunto, de)| mas(format!("correo:{id}"), corto(&asunto, 90), fmt("Correo · {}", &[&de]))).collect::<Vec<_>>();
        let adentro = if dentro { por_dentro(&t, 8).unwrap_or_default() } else { Vec::new() };
        let algo = !correos.is_empty() || !adentro.is_empty();
        *APARTE.lock().unwrap_or_else(|e| e.into_inner()) = Aparte { texto: t, correos, adentro };
        if algo {
            VERSION.fetch_add(1, Ordering::Relaxed);
        }
    });
}

/// Le pregunta al indice de Windows, que ya leyo los documentos. No abre ningun archivo.
fn por_dentro(t: &str, max: u32) -> windows::core::Result<Vec<Entrada>> {
    use windows::core::HSTRING;
    use windows::Storage::Search::{CommonFileQuery, IndexerOption, QueryOptions};
    use windows::Storage::StorageFolder;
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let Some(casa) = std::env::var_os("USERPROFILE") else { return Ok(Vec::new()) };
    let c = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(casa.as_os_str()))?.get()?;
    let tipos: windows::Foundation::Collections::IIterable<HSTRING> = vec![HSTRING::from("*")].try_into()?;
    let o = QueryOptions::CreateCommonFileQuery(CommonFileQuery::OrderBySearchRank, &tipos)?;
    o.SetIndexerOption(IndexerOption::OnlyUseIndexer)?;
    let limpio: String = t.chars().filter(|c| *c != '"').collect();
    o.SetApplicationSearchFilter(&HSTRING::from(format!("System.Search.Contents:\"{limpio}\"")))?;
    let l = c.CreateFileQueryWithOptions(&o)?.GetFilesAsync(0, max)?.get()?;
    let mut v = Vec::new();
    for f in l {
        let ruta = f.Path()?.to_string();
        let carpeta = std::path::Path::new(&ruta).parent().map(|p| p.display().to_string()).unwrap_or_default();
        if !ruta.is_empty() {
            v.push(Entrada { nombre: f.Name()?.to_string(), ruta, detalle: fmt("Lo dice adentro · {}", &[&carpeta]), clase: Clase::Archivo });
        }
    }
    Ok(v)
}

// -------------------------------------------------------------------------------------- hacer

/// Lo que se dibuja si no hay un icono propio (ver `iconos::glifo`).
pub fn simbolo(ruta: &str) -> &'static str {
    let k = ruta.strip_prefix(PREFIJO).unwrap_or("");
    match k.split(':').next().unwrap_or("") {
        "win" | "aco" => "ventana",
        "texto" | "copiado" | "copiar" => "portapapeles",
        "emoji" => "corazon",
        "moneda" => "grafico",
        "nota" => "nota",
        "tareas" => "tareas",
        "correo" => "documento",
        "sonido" => "volumen",
        "captura" => "camara",
        "grabar" => "video",
        "en" => match k {
            "en:bloquear" => "candado",
            "en:suspender" => "luna",
            "en:reiniciar" => "reiniciar",
            "en:sesion" => "salir",
            _ => "apagar",
        },
        "sw" => crate::interruptores::LISTA.iter().find(|x| k.ends_with(x.0)).map_or("rayo", |x| x.2),
        _ => "rayo",
    }
}

/// De donde sacar el icono: el de una ventana es el de su programa.
pub fn imagen(e: &Entrada) -> &str {
    e.ruta.strip_prefix(PREFIJO).and_then(|r| r.strip_prefix("win:")).and_then(|r| r.split_once(':')).map_or(&e.ruta, |x| x.1)
}

/// Se eligio uno de estos resultados. La ventana del buscador ya se cerro.
pub fn hacer(ruta: &str) {
    let Some(k) = ruta.strip_prefix(PREFIJO) else { return };
    let (que, resto) = k.split_once(':').unwrap_or((k, ""));
    match que {
        "win" => {
            if let Some(h) = resto.split(':').next().and_then(|h| h.parse::<isize>().ok()) {
                crate::apps::activar(h);
            }
        }
        "texto" => {
            if let Some(t) = resto.parse::<usize>().ok().and_then(|i| crate::con_app(|a| a.cfg.portapapeles.textos.get(i).map(|t| t.texto.clone())).flatten()) {
                escribir(&t);
            }
        }
        "emoji" => escribir(resto),
        "copiado" => {
            if let Some(t) = crate::con_app(|a| a.portapapeles.lista.iter().map(|e| e.texto.clone()).find(|t| format!("{:016x}", huella(t)) == resto)).flatten() {
                escribir(&t);
            }
        }
        "copiar" | "moneda" => crate::portapapeles::copiar_texto(resto),
        "nota" => {
            crate::asociaciones::lanzar("--notas", &[format!("{}{resto}", crate::notas::PREFIJO).as_ref()]);
        }
        "tareas" => crate::clic_widget("tareas"),
        "correo" => {
            crate::asociaciones::lanzar("--mail", &[format!("vantel-mail:{resto}").as_ref()]);
        }
        "sonido" => crate::audio::alternar_silencio(false),
        "captura" => crate::recorte::abrir_con_demora(),
        "grabar" => crate::recorte::grabar_con_demora(),
        "sw" => {
            crate::con_app(|a| crate::interruptores::alternar(a, resto));
        }
        "aco" if resto == "volver" => crate::acomodar::volver(),
        "aco" => crate::acomodar::de_la_pantalla(resto),
        "en" => energia(resto),
        _ => {}
    }
}

/// Lo que cierra todo se pregunta: en el buscador un Enter de mas es facil.
fn energia(k: &str) {
    use crate::inicio::Energia::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let (e, pregunta) = match k {
        "bloquear" => (Bloquear, ""),
        "suspender" => (Suspender, ""),
        "reiniciar" => (Reiniciar, tr("¿Reiniciar el equipo? Se cierran todas las apps.")),
        "apagar" => (Apagar, tr("¿Apagar el equipo? Se cierran todas las apps.")),
        "sesion" => (CerrarSesion, tr("¿Cerrar la sesión? Se cierran todas las apps.")),
        _ => return,
    };
    if !pregunta.is_empty() && unsafe { MessageBoxW(None, &windows::core::HSTRING::from(pregunta), windows::core::w!("Vantel"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND) } != IDYES {
        return;
    }
    crate::inicio::energia(e);
}

/// Lo copia y lo pega en la app donde se estaba escribiendo.
fn escribir(t: &str) {
    crate::portapapeles::copiar_texto(t);
    crate::notch::pegar_atras();
}

// ------------------------------------------------------------------------------------ monedas

type Tasas = HashMap<String, f64>;
/// (cuando se leyeron, unidades de cada moneda por un dolar)
static TASAS: Mutex<Option<(u64, Tasas)>> = Mutex::new(None);

const NOMBRES: [(&str, &str); 25] = [
    ("dolar", "USD"), ("dolares", "USD"), ("dollar", "USD"), ("dollars", "USD"), ("us$", "USD"), ("euro", "EUR"), ("euros", "EUR"), ("€", "EUR"), ("libra esterlina", "GBP"), ("libras esterlinas", "GBP"), ("£", "GBP"),
    ("yen", "JPY"), ("yenes", "JPY"), ("yuan", "CNY"), ("yuanes", "CNY"), ("real", "BRL"), ("reales", "BRL"), ("pesos chilenos", "CLP"), ("pesos argentinos", "ARS"), ("pesos mexicanos", "MXN"), ("pesos colombianos", "COP"), ("soles", "PEN"), ("rublos", "RUB"), ("francos suizos", "CHF"), ("rupias", "INR"),
];
/// Con tres letras: para no confundir «10 min» con una moneda antes de tener la lista.
const CODIGOS: &str = "USD EUR GBP JPY CNY BRL CLP ARS MXN COP PEN RUB CHF INR CAD AUD NZD UYU PYG BOB VES CRC GTQ DOP CUP HNL NIO PAB SEK NOK DKK PLN CZK HUF RON BGN TRY ILS AED SAR EGP ZAR KRW TWD HKD SGD THB VND IDR MYR PHP UAH KZT MAD NGN";

fn codigo(t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(x) = NOMBRES.iter().find(|x| x.0 == t) {
        return Some(x.1.into());
    }
    if t == "pesos" || t == "peso" || t == "$" {
        // Los del pais.
        return Some(moneda_local()).filter(|m| ["CLP", "ARS", "MXN", "COP", "UYU", "DOP", "CUP", "PHP"].contains(&m.as_str())).or(Some("MXN".into()));
    }
    let c = t.to_uppercase();
    (c.len() == 3 && CODIGOS.split(' ').any(|x| x == c)).then_some(c)
}

/// «100 usd a clp», «50 euros», «$20 en eur». Devuelve cuanto, de que y a que.
fn moneda(t: &str) -> Option<(f64, String, Option<String>)> {
    let t = t.trim();
    // El signo puede ir adelante.
    let (signo, t) = ["us$", "€", "£", "$"].iter().find_map(|s| t.strip_prefix(s).map(|r| (Some(*s), r.trim()))).unwrap_or((None, t));
    let corte = t.find(|c: char| !(c.is_ascii_digit() || ".,".contains(c))).unwrap_or(t.len());
    let n = leer_numero(&t[..corte])?;
    let resto = t[corte..].trim();
    let (de, a) = [" a ", " en ", " to ", " in "].iter().find_map(|s| format!(" {resto}").split_once(s).map(|(x, y)| (x.trim().to_string(), Some(y.trim().to_string())))).unwrap_or((resto.to_string(), None));
    let de = match signo {
        Some(s) if de.is_empty() => codigo(s)?,
        None => codigo(&de)?,
        _ => return None,
    };
    let a = match a {
        Some(x) => Some(codigo(&x)?),
        None => None,
    };
    Some((n, de, a))
}

/// «1.500,50», «1,500.50», «1500» o «1.500» (mil quinientos).
fn leer_numero(t: &str) -> Option<f64> {
    if !t.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let ultimo = t.rfind(['.', ',']);
    let limpio = |x: &str| x.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
    let Some(i) = ultimo else { return t.parse().ok() };
    let (sep, cola) = (&t[i..i + 1], &t[i + 1..]);
    // Un solo tipo de separador con grupos de tres: son miles.
    let miles = cola.len() == 3 && !t.contains(if sep == "." { ',' } else { '.' });
    if miles { limpio(t).parse().ok() } else { format!("{}.{}", limpio(&t[..i]), cola).parse().ok() }
}

fn moneda_local() -> String {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SINTLSYMBOL};
    let mut b = [0u16; 16];
    let n = unsafe { GetLocaleInfoEx(None, LOCALE_SINTLSYMBOL, Some(&mut b)) };
    let m = String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
    if m.len() == 3 { m } else { "USD".into() }
}

fn cambio(n: f64, de: &str, a: Option<&str>) -> Vec<Entrada> {
    let local = moneda_local();
    let destinos: Vec<String> = match a {
        Some(a) => vec![a.to_string()],
        None => [local.as_str(), "USD", "EUR"].iter().filter(|m| **m != de).map(|m| m.to_string()).fold(Vec::new(), |mut v, m| {
            if !v.contains(&m) {
                v.push(m);
            }
            v
        }),
    };
    let t = TASAS.lock().unwrap_or_else(|e| e.into_inner());
    let Some((cuando, tasas)) = t.as_ref() else {
        drop(t);
        traer_tasas();
        return Vec::new();
    };
    let v = destinos.iter().filter_map(|a| {
        let x = convertir(tasas, n, de, a)?;
        let n = numero(x);
        Some(mas(format!("moneda:{n}"), format!("{n} {a}"), tr("Cambio del día, de ExchangeRate-API · Enter copia el resultado")))
    }).collect();
    let viejo = ahora().saturating_sub(*cuando) > 12 * 3600;
    drop(t);
    if viejo {
        traer_tasas();
    }
    v
}

fn convertir(t: &Tasas, n: f64, de: &str, a: &str) -> Option<f64> {
    let x = n / t.get(de).filter(|x| **x > 0.0)? * t.get(a)?;
    // Lo chico con mas decimales: 1 peso en dolares no es cero.
    let d = if x >= 1.0 { 100.0 } else { 1_000_000.0 };
    Some((x * d).round() / d)
}

fn ahora() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Las guardadas si son de hoy; si no, se piden. Una sola vez a la vez.
fn traer_tasas() {
    static OCUPADO: Mutex<bool> = Mutex::new(false);
    if cfg!(test) || std::mem::replace(&mut *OCUPADO.lock().unwrap_or_else(|e| e.into_inner()), true) {
        return;
    }
    std::thread::spawn(|| {
        let f = crate::config::carpeta().join("monedas.json");
        let guardadas = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<(u64, Tasas)>(&t).ok());
        let r = guardadas.clone().filter(|g| ahora().saturating_sub(g.0) < 12 * 3600).or_else(|| {
            let v: serde_json::Value = ureq::get("https://open.er-api.com/v6/latest/USD").set("User-Agent", "Vantel").timeout(Duration::from_secs(12)).call().ok()?.into_json().ok()?;
            let t: Tasas = v["rates"].as_object()?.iter().filter_map(|(k, x)| Some((k.clone(), x.as_f64()?))).collect();
            let r = (ahora(), t);
            let _ = crate::config::escribir_entero(&f, serde_json::to_string(&r).ok()?.as_bytes());
            Some(r)
        });
        // Sin internet sirven las ultimas que haya.
        if let Some(r) = r.or(guardadas) {
            *TASAS.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            VERSION.fetch_add(1, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_secs(20));
        *OCUPADO.lock().unwrap_or_else(|e| e.into_inner()) = false;
    });
}

// ------------------------------------------------------------------------------------- emojis

/// Emoji y palabras con que se busca, en español e ingles.
const EMOJIS: &str = include_str!("emojis.txt");

fn emojis(q: &str, max: usize) -> Vec<(&'static str, &'static str)> {
    let palabras: Vec<&str> = q.split_whitespace().collect();
    let mut v: Vec<(usize, &str, &str)> = EMOJIS.lines().filter_map(|l| l.split_once(' ')).enumerate().filter_map(|(i, (e, n))| {
        let p = plegar(n);
        let empieza = palabras.iter().all(|w| p.split(' ').any(|x| x.starts_with(w)));
        // Primero lo que se llama asi.
        empieza.then(|| (if palabras.first().is_some_and(|w| p.starts_with(w)) { i } else { i + 1000 }, e, n))
    }).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().take(max).map(|x| (x.1, x.2)).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con el indice de Windows de este equipo: solo mira que responda y que no se cuelgue.
    #[test]
    #[ignore]
    fn pregunta_al_indice_de_windows() {
        let t = std::time::Instant::now();
        let r = por_dentro("factura", 8);
        println!("{:?} en {:?}", r.map(|v| v.len()), t.elapsed());
    }

    /// Todas las ciudades de la lista tienen una zona que Windows conoce.
    #[test]
    fn ciudades_con_hora() {
        for (k, n) in CIUDADES {
            assert!(crate::barra_extras::hora_en(k).is_some(), "{k}: {n}");
        }
    }

    #[test]
    fn entiende_monedas() {
        let m = |t: &str| moneda(&plegar(t)).map(|x| (x.0, x.1, x.2.unwrap_or_default()));
        let r = |n: f64, a: &str, b: &str| Some((n, a.to_string(), b.to_string()));
        assert_eq!(m("100 usd a clp"), r(100.0, "USD", "CLP"));
        assert_eq!(m("50 dólares en euros"), r(50.0, "USD", "EUR"));
        assert_eq!(m("€20"), r(20.0, "EUR", ""));
        assert_eq!(m("1.500,50 eur to usd"), r(1500.5, "EUR", "USD"));
        assert_eq!(m("1,500.50 eur to usd"), r(1500.5, "EUR", "USD"));
        assert_eq!(m("1.500 clp"), r(1500.0, "CLP", ""));
        // Nada de esto es plata.
        for t in ["10 km a mi", "usd", "hola", "10 min", "2 gb a mb", "12*3", "2026"] {
            assert_eq!(m(t), None, "{t}");
        }
        let t: Tasas = [("USD", 1.0), ("CLP", 950.0), ("EUR", 0.9)].map(|(k, v)| (k.to_string(), v)).into();
        assert_eq!(convertir(&t, 100.0, "USD", "CLP"), Some(95000.0));
        assert_eq!(convertir(&t, 1.0, "CLP", "USD"), Some(0.001053));
        assert_eq!(convertir(&t, 1.0, "CLP", "XXX"), None);
        assert_eq!(moneda_local().len(), 3);
    }

    #[test]
    fn encuentra_emojis() {
        let n = |q: &str| emojis(q, 5).first().map(|x| x.0).unwrap_or("");
        assert_eq!((n("corazon"), n("heart"), n("risa"), n("fuego")), ("❤️", "❤️", "😂", "🔥"));
        assert!(emojis("", 12).len() == 12 && emojis("zzzz", 5).is_empty());
        // Ninguno repetido ni sin nombre.
        let mut v: Vec<&str> = EMOJIS.lines().map(|l| l.split_once(' ').expect(l).0).collect();
        let n = v.len();
        v.sort();
        v.dedup();
        assert!(v.len() == n && n > 200, "{n} {}", v.len());
    }

    #[test]
    fn encuentra_ordenes() {
        let b = |t: &str| {
            let q = plegar(t);
            medio(&q, &q.split_whitespace().collect::<Vec<_>>()).first().map(|e| e.ruta.replace(PREFIJO, "")).unwrap_or_default()
        };
        assert_eq!((b("apagar"), b("modo oscuro"), b("mute"), b("vaciar papelera"), b("columnas")), ("en:apagar".into(), "sw:oscuro".into(), "sonido".into(), "sw:papelera".into(), "aco:columnas".into()));
        assert_eq!(b("a"), "");
        assert!(ORDENES.iter().all(|o| o.0.strip_prefix("sw:").is_none_or(|k| crate::interruptores::LISTA.iter().any(|x| x.0 == k))));
        let e = mas("win:123:C:\\a\\x.exe", "X", "");
        assert_eq!(imagen(&e), "C:\\a\\x.exe");
    }
}

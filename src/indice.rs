//! Indice del buscador del menu Inicio: apps instaladas, ajustes de Windows y archivos.
//!
//! Todo se arma en segundo plano. Las apps salen de la carpeta de apps de Windows
//! (incluye las de la Store). Los archivos se recorren primero en las carpetas del usuario
//! y despues en los demas discos fijos; el resultado se guarda en un archivo para que la
//! proxima vez la busqueda funcione al instante, mientras se vuelve a indexar.

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock};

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
    apps: Vec<(String, Entrada)>,
    archivos: Archivos,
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

/// Resultado de una cuenta simple escrita en el buscador: + - * / ^ %, parentesis y coma decimal.
/// None si no es una cuenta (tiene que haber al menos un numero y una operacion).
pub fn calcular(texto: &str) -> Option<f64> {
    let t: String = texto.trim().trim_start_matches('=').replace(',', ".").replace(['x', '×'], "*").replace('÷', "/").chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() || !t.chars().any(|c| c.is_ascii_digit()) || !t.chars().any(|c| "+-*/^%".contains(c)) || !t.chars().all(|c| c.is_ascii_digit() || "+-*/^%().".contains(c)) {
        return None;
    }
    let b = t.as_bytes();
    let mut i = 0usize;
    let v = expr(b, &mut i)?;
    (i == b.len() && v.is_finite()).then_some(v)
}

fn expr(b: &[u8], i: &mut usize) -> Option<f64> {
    let mut v = term(b, i)?;
    while *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') {
        let op = b[*i];
        *i += 1;
        let r = term(b, i)?;
        v = if op == b'+' { v + r } else { v - r };
    }
    Some(v)
}

fn term(b: &[u8], i: &mut usize) -> Option<f64> {
    let mut v = potencia(b, i)?;
    while *i < b.len() && (b[*i] == b'*' || b[*i] == b'/' || b[*i] == b'%') {
        let op = b[*i];
        *i += 1;
        // "20%" al final o antes de otra operacion es un porcentaje; si no, es el resto.
        if op == b'%' && (*i >= b.len() || b"+-*/)".contains(&b[*i])) {
            v /= 100.0;
            continue;
        }
        let r = potencia(b, i)?;
        v = match op {
            b'*' => v * r,
            b'/' => v / r,
            _ => v % r,
        };
    }
    Some(v)
}

fn potencia(b: &[u8], i: &mut usize) -> Option<f64> {
    let base = unario(b, i)?;
    if *i < b.len() && b[*i] == b'^' {
        *i += 1;
        let e = potencia(b, i)?;
        return Some(base.powf(e));
    }
    Some(base)
}

fn unario(b: &[u8], i: &mut usize) -> Option<f64> {
    if *i < b.len() && b[*i] == b'-' {
        *i += 1;
        return unario(b, i).map(|v| -v);
    }
    if *i < b.len() && b[*i] == b'(' {
        *i += 1;
        let v = expr(b, i)?;
        if *i < b.len() && b[*i] == b')' {
            *i += 1;
        }
        return Some(v);
    }
    let ini = *i;
    while *i < b.len() && (b[*i].is_ascii_digit() || b[*i] == b'.') {
        *i += 1;
    }
    std::str::from_utf8(&b[ini..*i]).ok()?.parse().ok()
}

/// Numero con coma decimal y sin ceros de sobra ("1234,5").
pub fn numero(v: f64) -> String {
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let s = if s == "-0" { "0" } else { s };
    s.replace('.', ",")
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
    format!("https://www.google.com/search?q={c}")
}
static INDEXANDO: AtomicBool = AtomicBool::new(false);
static APPS_LISTAS: AtomicBool = AtomicBool::new(false);
static CONTADOS: AtomicUsize = AtomicUsize::new(0);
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
    std::thread::spawn(|| {
        let apps = unsafe { listar_apps() };
        if let Ok(mut d) = datos().write() {
            d.apps = apps;
        }
    });
}

/// Arranca el indice de archivos en segundo plano. Se llama recien al abrir el menu Inicio
/// (antes se cargaba al prender el equipo y ocupaba memoria aunque nunca se buscara nada).
pub fn iniciar() {
    iniciar_apps();
    if INDEXANDO.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        cargar_cache();
        // Sin indice guardado (primera vez), los archivos se van mostrando a medida que se encuentran.
        let directo = datos().read().map(|d| d.archivos.len() == 0).unwrap_or(true);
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
            if let Ok(mut d) = datos().write() {
                d.archivos = nuevos;
            }
        }
        INDEXANDO.store(false, Ordering::SeqCst);
    });
}

/// (cantidad de apps, cantidad de archivos, sigue indexando, archivos recorridos en esta vuelta).
pub fn estado() -> (usize, usize, bool, usize) {
    let (a, f) = datos().read().map(|d| (d.apps.len(), d.archivos.len())).unwrap_or((0, 0));
    (a, f, INDEXANDO.load(Ordering::Relaxed), CONTADOS.load(Ordering::Relaxed))
}

/// Nombre de la app instalada que se abre con `ruta` (por ejemplo "shell:AppsFolder\\...").
pub fn nombre_de(ruta: &str) -> Option<String> {
    datos().read().ok()?.apps.iter().find(|(_, e)| e.ruta.eq_ignore_ascii_case(ruta)).map(|(_, e)| e.nombre.clone())
}

/// Todas las apps, en orden alfabetico.
pub fn apps() -> Vec<Entrada> {
    datos().read().map(|d| d.apps.iter().map(|(_, e)| e.clone()).collect()).unwrap_or_default()
}

/// Apps instaladas, desde "shell:AppsFolder" (las mismas que lista el menu Inicio de Windows).
unsafe fn listar_apps() -> Vec<(String, Entrada)> {
    use windows::core::w;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IBindCtx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::*;
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let mut v: Vec<(String, Entrada)> = Vec::new();
    let Ok(carpeta) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None::<&IBindCtx>) else { return v };
    let Ok(lista) = carpeta.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems) else { return v };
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
        let e = Entrada { nombre: nombre.clone(), ruta: format!("shell:AppsFolder\\{id}"), detalle: "App".into(), clase: Clase::App };
        v.push((plegar(&nombre), e));
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.dedup_by(|a, b| a.0 == b.0);
    v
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
    let Ok(f) = std::fs::File::create(ruta_cache()) else { return };
    let mut w = std::io::BufWriter::new(f);
    for it in &a.items {
        let _ = writeln!(w, "{}{}", if it.es_dir { "d|" } else { "f|" }, a.ruta(it));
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
        )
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
fn puntaje(nombre: &str, q: &str, palabras: &[&str], iniciales: bool) -> Option<u8> {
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
    }
    let Ok(d) = datos().read() else { return res };
    // Apps: mejor coincidencia primero; a igual coincidencia, la mas usada.
    let mut apps: Vec<(u8, std::cmp::Reverse<u32>, usize, &Entrada)> = d.apps.iter().filter_map(|(m, e)| puntaje(m, &q, &palabras, true).map(|p| (p, std::cmp::Reverse(usos_de(&e.ruta)), m.len(), e))).collect();
    apps.sort_by_key(|x| (x.0, x.1, x.2));
    res.extend(apps.iter().take(8).map(|x| x.3.clone()));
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
    // Archivos: se juntan los mejores sin ordenar todo el indice.
    let quedan = max.saturating_sub(res.len());
    if quedan > 0 {
        let a = &d.archivos;
        let mut f: Vec<(u8, bool, usize, Item)> = Vec::new();
        for it in &a.items {
            if let Some(p) = puntaje(a.minus(it), &q, &palabras, false) {
                f.push((p, !it.es_dir, a.carpeta_de(it).len() + it.largo as usize, *it));
                if f.len() > 4000 {
                    f.sort_by_key(|x| (x.0, x.1, x.2));
                    f.truncate(quedan);
                }
            }
        }
        f.sort_by_key(|x| (x.0, x.1, x.2));
        for (_, _, _, it) in f.into_iter().take(quedan) {
            res.push(Entrada {
                nombre: a.nombre(&it).to_string(),
                ruta: a.ruta(&it),
                detalle: a.carpeta_de(&it).to_string(),
                clase: if it.es_dir { Clase::Carpeta } else { Clase::Archivo },
            });
        }
    }
    // Al final, buscarlo en la web.
    res.push(Entrada { nombre: crate::i18n::fmt("Buscar «{}» en la web", &[&texto.trim()]), ruta: url_web(texto), detalle: crate::i18n::tr("Se abre en tu navegador").into(), clase: Clase::Web });
    res
}

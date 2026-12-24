//! Uso del disco y duplicados (`--espacio [ruta]`, `--espacio --duplicados [ruta]`).
//!
//! - Recorre una unidad o carpeta con varios hilos (FindFirstFileEx con lectura grande, sin seguir
//!   enlaces de carpeta) y arma un arbol en un solo vector (pocas asignaciones).
//! - «Uso»: lista ordenada por tamano a la izquierda y mapa de rectangulos (squarified) a la
//!   derecha. Clic en una carpeta entra; clic derecho abre, muestra en el Explorador de Vantel,
//!   copia la ruta o manda a la papelera (con confirmacion).
//! - «Duplicados»: agrupa por tamano, luego por un hash del principio y el final, y al final por
//!   el hash completo, todo en paralelo. Nada se borra sin confirmar y todo va a la papelera.

use std::collections::HashMap;
use std::hash::Hasher;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::*;

use crate::kit;

const NINGUNO: u32 = u32::MAX;

#[derive(Clone)]
struct Nodo {
    nombre: Box<str>,
    padre: u32,
    tam: u64,
    archivos: u32,
    dir: bool,
    /// Segundos desde 1970 (de la ultima escritura).
    fecha: u64,
    hijos: Vec<u32>,
}

#[derive(Default)]
struct Arbol {
    nodos: Vec<Nodo>,
    raiz: PathBuf,
}

impl Arbol {
    fn ruta(&self, mut i: u32) -> PathBuf {
        let mut partes = Vec::new();
        while i != NINGUNO && i != 0 {
            partes.push(self.nodos[i as usize].nombre.to_string());
            i = self.nodos[i as usize].padre;
        }
        let mut p = self.raiz.clone();
        for x in partes.iter().rev() {
            p.push(x);
        }
        p
    }
}

/// Estado compartido del recorrido.
#[derive(Default)]
struct Escaneo {
    archivos: AtomicU64,
    bytes: AtomicU64,
    carpetas: AtomicU64,
    actual: Mutex<String>,
    listo: AtomicBool,
    cancelar: AtomicBool,
    arbol: Mutex<Option<Arbol>>,
    inicio: Mutex<Option<Instant>>,
    segundos: Mutex<f32>,
}

fn segundos(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    let v = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (v / 10_000_000).saturating_sub(11_644_473_600)
}

/// Lista una carpeta: (nombre, es carpeta, tamano, fecha). Salta "." "..", y los enlaces.
fn listar(dir: &Path) -> Vec<(String, bool, u64, u64)> {
    let mut v = Vec::new();
    let patron = HSTRING::from(dir.join("*").as_os_str());
    let mut d = WIN32_FIND_DATAW::default();
    unsafe {
        let Ok(h) = FindFirstFileExW(&patron, FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) else { return v };
        loop {
            let n = String::from_utf16_lossy(&d.cFileName[..d.cFileName.iter().position(|c| *c == 0).unwrap_or(0)]);
            if n != "." && n != ".." {
                let attr = d.dwFileAttributes;
                let es_dir = attr & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                let enlace = attr & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
                if !(es_dir && enlace) {
                    let tam = ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64;
                    v.push((n, es_dir, if es_dir { 0 } else { tam }, segundos(d.ftLastWriteTime)));
                }
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    v
}

/// Recorre `raiz` con varios hilos y deja el arbol en `e.arbol`.
fn escanear(raiz: PathBuf, e: Arc<Escaneo>) {
    *e.inicio.lock().unwrap() = Some(Instant::now());
    let nombre_raiz: Box<str> = raiz.display().to_string().into();
    let mut nodos = vec![Nodo { nombre: nombre_raiz, padre: NINGUNO, tam: 0, archivos: 0, dir: true, fecha: 0, hijos: Vec::new() }];
    let cola: Arc<Mutex<Vec<(u32, PathBuf)>>> = Arc::new(Mutex::new(vec![(0, raiz.clone())]));
    let pendientes = Arc::new(AtomicUsize::new(1));
    let (tx, rx) = std::sync::mpsc::channel::<(u32, PathBuf, Vec<(String, bool, u64, u64)>)>();
    let hilos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 16);
    for _ in 0..hilos {
        let (cola, pendientes, tx, e) = (cola.clone(), pendientes.clone(), tx.clone(), e.clone());
        std::thread::spawn(move || loop {
            if e.cancelar.load(Ordering::Relaxed) {
                return;
            }
            let trabajo = cola.lock().unwrap().pop();
            match trabajo {
                Some((id, p)) => {
                    let l = listar(&p);
                    if tx.send((id, p, l)).is_err() {
                        return;
                    }
                }
                None => {
                    if pendientes.load(Ordering::Acquire) == 0 {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        });
    }
    drop(tx);
    let mut ultimo = Instant::now();
    while pendientes.load(Ordering::Acquire) > 0 {
        let Ok((id, p, lista)) = rx.recv_timeout(std::time::Duration::from_millis(200)) else {
            if e.cancelar.load(Ordering::Relaxed) {
                break;
            }
            continue;
        };
        let mut nuevas = Vec::new();
        let mut hijos = Vec::with_capacity(lista.len());
        for (n, es_dir, tam, fecha) in lista {
            let i = nodos.len() as u32;
            if es_dir {
                nuevas.push((i, p.join(&n)));
                e.carpetas.fetch_add(1, Ordering::Relaxed);
            } else {
                e.archivos.fetch_add(1, Ordering::Relaxed);
                e.bytes.fetch_add(tam, Ordering::Relaxed);
            }
            nodos.push(Nodo { nombre: n.into(), padre: id, tam, archivos: if es_dir { 0 } else { 1 }, dir: es_dir, fecha, hijos: Vec::new() });
            hijos.push(i);
        }
        nodos[id as usize].hijos = hijos;
        pendientes.fetch_add(nuevas.len(), Ordering::AcqRel);
        if !nuevas.is_empty() {
            cola.lock().unwrap().extend(nuevas);
        }
        pendientes.fetch_sub(1, Ordering::AcqRel);
        if ultimo.elapsed().as_millis() > 100 {
            *e.actual.lock().unwrap() = p.display().to_string();
            ultimo = Instant::now();
        }
    }
    // Tamanos de las carpetas: los hijos siempre van despues del padre, asi que de atras hacia
    // adelante cada nodo ya tiene su total cuando se suma a su padre.
    for i in (1..nodos.len()).rev() {
        let (t, a, f) = (nodos[i].tam, nodos[i].archivos, nodos[i].fecha);
        let p = nodos[i].padre as usize;
        nodos[p].tam += t;
        nodos[p].archivos += a;
        nodos[p].fecha = nodos[p].fecha.max(f);
    }
    // Hijos de mayor a menor.
    let tams: Vec<u64> = nodos.iter().map(|n| n.tam).collect();
    for n in nodos.iter_mut() {
        n.hijos.sort_by(|a, b| tams[*b as usize].cmp(&tams[*a as usize]));
    }
    *e.segundos.lock().unwrap() = e.inicio.lock().unwrap().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
    *e.arbol.lock().unwrap() = Some(Arbol { nodos, raiz });
    e.listo.store(true, Ordering::Release);
}

// ---------------------------------------------------------------------------------------------
// Duplicados
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct BusquedaDup {
    fase: Mutex<String>,
    hechos: AtomicU64,
    total: AtomicU64,
    listo: AtomicBool,
    cancelar: AtomicBool,
    grupos: Mutex<Vec<Grupo>>,
}

#[derive(Clone)]
struct Grupo {
    tam: u64,
    /// (ruta, fecha, marcado para borrar)
    archivos: Vec<(PathBuf, u64, bool)>,
}

/// Hash rapido (FNV-1a de 64 bits en bloques de 8 bytes): no es criptografico, basta para separar
/// candidatos; los que coinciden se confirman con un segundo hash completo distinto.
#[derive(Default)]
struct Fnv(u64);
impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf29ce484222325 } else { self.0 };
        let mut it = b.chunks_exact(8);
        for c in &mut it {
            h ^= u64::from_le_bytes(c.try_into().unwrap());
            h = h.wrapping_mul(0x100000001b3).rotate_left(29);
        }
        for x in it.remainder() {
            h ^= *x as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }
}

/// Hash del principio y del final (64 KB cada uno).
fn hash_parcial(p: &Path, tam: u64) -> Option<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; 65536];
    let mut h = Fnv::default();
    let n = f.read(&mut buf).ok()?;
    h.write(&buf[..n]);
    if tam > 131072 {
        f.seek(SeekFrom::End(-65536)).ok()?;
        let n = f.read(&mut buf).ok()?;
        h.write(&buf[..n]);
    }
    Some(h.finish())
}

/// Hash completo (con SipHash, distinto del parcial).
fn hash_completo(p: &Path) -> Option<u64> {
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; 1 << 20];
    let mut h = std::collections::hash_map::DefaultHasher::new();
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.write(&buf[..n]);
    }
    Some(h.finish())
}

/// Procesa en paralelo una lista de trabajos y junta los resultados.
fn en_paralelo<T: Send + Sync, R: Send>(items: &[T], b: &BusquedaDup, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let hilos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 12);
    let sig = AtomicUsize::new(0);
    let res: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..hilos {
            s.spawn(|| loop {
                if b.cancelar.load(Ordering::Relaxed) {
                    return;
                }
                let i = sig.fetch_add(1, Ordering::Relaxed);
                let Some(x) = items.get(i) else { return };
                let r = f(x);
                b.hechos.fetch_add(1, Ordering::Relaxed);
                res.lock().unwrap().push((i, r));
            });
        }
    });
    let mut v = res.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn buscar_duplicados(arbol: &Arbol, minimo: u64, b: Arc<BusquedaDup>) {
    *b.fase.lock().unwrap() = crate::i18n::tr("Agrupando por tamaño").into();
    let mut por_tam: HashMap<u64, Vec<u32>> = HashMap::new();
    for (i, n) in arbol.nodos.iter().enumerate() {
        if !n.dir && n.tam >= minimo.max(1) {
            por_tam.entry(n.tam).or_default().push(i as u32);
        }
    }
    let candidatos: Vec<(u32, u64)> = por_tam.into_iter().filter(|(_, v)| v.len() > 1).flat_map(|(t, v)| v.into_iter().map(move |i| (i, t))).collect();
    // Fase 2: principio y final.
    *b.fase.lock().unwrap() = crate::i18n::tr("Comparando el principio y el final").into();
    b.hechos.store(0, Ordering::Relaxed);
    b.total.store(candidatos.len() as u64, Ordering::Relaxed);
    let rutas: Vec<(PathBuf, u64, u64)> = candidatos.iter().map(|(i, t)| (arbol.ruta(*i), *t, arbol.nodos[*i as usize].fecha)).collect();
    let parciales = en_paralelo(&rutas, &b, |(p, t, _)| hash_parcial(p, *t));
    let mut por_parcial: HashMap<(u64, u64), Vec<usize>> = HashMap::new();
    for (k, h) in parciales.iter().enumerate() {
        if let Some(h) = h {
            por_parcial.entry((rutas[k].1, *h)).or_default().push(k);
        }
    }
    // Fase 3: contenido completo (solo los que aun coinciden y pasan de 128 KB; los chicos ya se
    // leyeron enteros en la fase 2).
    let mut finales: Vec<Vec<usize>> = Vec::new();
    let mut a_leer: Vec<usize> = Vec::new();
    for v in por_parcial.values().filter(|v| v.len() > 1) {
        if rutas[v[0]].1 <= 131072 {
            finales.push(v.clone());
        } else {
            a_leer.extend(v.iter().copied());
        }
    }
    *b.fase.lock().unwrap() = crate::i18n::tr("Confirmando el contenido completo").into();
    b.hechos.store(0, Ordering::Relaxed);
    b.total.store(a_leer.len() as u64, Ordering::Relaxed);
    let completos = en_paralelo(&a_leer, &b, |k| hash_completo(&rutas[*k].0));
    let mut por_completo: HashMap<(u64, u64), Vec<usize>> = HashMap::new();
    for (j, h) in completos.iter().enumerate() {
        if let Some(h) = h {
            let k = a_leer[j];
            por_completo.entry((rutas[k].1, *h)).or_default().push(k);
        }
    }
    finales.extend(por_completo.into_values().filter(|v| v.len() > 1));
    let mut grupos: Vec<Grupo> = finales
        .into_iter()
        .map(|v| {
            let mut a: Vec<(PathBuf, u64, bool)> = v.iter().map(|k| (rutas[*k].0.clone(), rutas[*k].2, false)).collect();
            a.sort_by(|x, y| x.0.cmp(&y.0));
            Grupo { tam: rutas[v[0]].1, archivos: a }
        })
        .collect();
    grupos.sort_by(|a, b| (b.tam * (b.archivos.len() as u64 - 1)).cmp(&(a.tam * (a.archivos.len() as u64 - 1))));
    *b.grupos.lock().unwrap() = grupos;
    b.listo.store(true, Ordering::Release);
}

// ---------------------------------------------------------------------------------------------
// Ventana
// ---------------------------------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum Pest {
    Uso,
    Duplicados,
}

struct App {
    unidades: Vec<(String, f32, u64)>,
    raiz: PathBuf,
    escaneo: Arc<Escaneo>,
    arbol: Option<Arbol>,
    actual: u32,
    elegido: Option<u32>,
    pest: Pest,
    dup: Option<Arc<BusquedaDup>>,
    grupos: Vec<Grupo>,
    minimo_kb: u64,
    aviso: Option<(String, Instant)>,
    confirmar: Option<Vec<PathBuf>>,
    ruta_texto: String,
    ayuda: bool,
}

fn tam_txt(b: u64) -> String {
    let u = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < u.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} {}", u[0])
    } else {
        format!("{v:.1} {}", u[i])
    }
}

/// Color de un archivo segun su tipo (las carpetas van en gris oscuro).
/// Color por tipo de archivo, en la gama del tema.
fn color_tipo(nombre: &str) -> Color32 {
    let ext = Path::new(nombre).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::kit::tono(match ext.as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" => 6,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "raw" | "psd" => 5,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" => 1,
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "cab" => 3,
        "exe" | "dll" | "sys" | "msi" | "bin" | "pak" | "dat" => 4,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" => 2,
        "vhd" | "vhdx" | "vmdk" | "img" => 0,
        _ => 7,
    })
}

/// Reparte `items` (tamanos) en `r` con el algoritmo squarified. Devuelve un rectangulo por item.
fn squarify(tams: &[f64], r: Rect) -> Vec<Rect> {
    let mut out = vec![Rect::NOTHING; tams.len()];
    let total: f64 = tams.iter().sum();
    if total <= 0.0 || r.width() < 1.0 || r.height() < 1.0 {
        return out;
    }
    let escala = (r.width() as f64 * r.height() as f64) / total;
    let areas: Vec<f64> = tams.iter().map(|t| t * escala).collect();
    let mut libre = r;
    let mut i = 0;
    while i < areas.len() {
        let lado = libre.width().min(libre.height()) as f64;
        if lado <= 0.0 {
            break;
        }
        // Agranda la fila mientras la peor proporcion mejore.
        let peor = |fila: &[f64]| -> f64 {
            let s: f64 = fila.iter().sum();
            let (mx, mn) = fila.iter().fold((0.0f64, f64::MAX), |(a, b), x| (a.max(*x), b.min(*x)));
            ((lado * lado * mx) / (s * s)).max((s * s) / (lado * lado * mn.max(1e-9)))
        };
        let mut j = i + 1;
        while j < areas.len() && peor(&areas[i..j + 1]) <= peor(&areas[i..j]) {
            j += 1;
        }
        let s: f64 = areas[i..j].iter().sum();
        let grosor = (s / lado) as f32;
        let horizontal = libre.width() >= libre.height();
        let mut pos = 0.0f32;
        for k in i..j {
            let largo = (areas[k] / s * lado) as f32;
            out[k] = if horizontal {
                Rect::from_min_size(Pos2::new(libre.left(), libre.top() + pos), Vec2::new(grosor, largo))
            } else {
                Rect::from_min_size(Pos2::new(libre.left() + pos, libre.top()), Vec2::new(largo, grosor))
            };
            pos += largo;
        }
        libre = if horizontal { Rect::from_min_max(Pos2::new(libre.left() + grosor, libre.top()), libre.max) } else { Rect::from_min_max(Pos2::new(libre.left(), libre.top() + grosor), libre.max) };
        i = j;
    }
    out
}

/// Unidades del equipo: (raiz, usado de 0 a 1, libre). Solo las fijas y extraibles: preguntarle a una de
/// red puede tardar segundos.
fn unidades() -> Vec<(String, f32, u64)> {
    let mascara = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|k| mascara & (1 << k) != 0)
        .filter_map(|k| {
            let r = format!("{}:\\", (b'A' + k as u8) as char);
            let h = HSTRING::from(&r);
            if !matches!(unsafe { GetDriveTypeW(&h) }, 2 | 3) {
                return None;
            }
            let (mut libre, mut total) = (0u64, 0u64);
            unsafe { GetDiskFreeSpaceExW(&h, Some(&mut libre), Some(&mut total), None) }.ok()?;
            (total > 0).then(|| (r, 1.0 - libre as f32 / total as f32, libre))
        })
        .collect()
}

pub fn ejecutar(ruta: Option<PathBuf>, duplicados: bool) {
    let raiz = ruta.filter(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from("C:\\"));
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(crate::i18n::tr("Vantel Espacio"))
            .with_icon(egui::IconData { rgba: include_bytes!("../assets/logo/apps/rgba/vantel-explorador-96.rgba").to_vec(), width: 96, height: 96 })
            .with_inner_size([1280.0, 780.0])
            .with_min_inner_size([820.0, 480.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Vantel",
        opts,
        Box::new(move |cc| {
            crate::ajustes::estilo(&cc.egui_ctx);
            let mut a = App {
                raiz: raiz.clone(),
                escaneo: Arc::default(),
                arbol: None,
                actual: 0,
                elegido: None,
                pest: if duplicados { Pest::Duplicados } else { Pest::Uso },
                dup: None,
                grupos: Vec::new(),
                minimo_kb: 64,
                aviso: None,
                confirmar: None,
                ruta_texto: raiz.display().to_string(),
                ayuda: false,
                unidades: unidades(),
            };
            a.analizar(raiz);
            Ok(Box::new(a))
        }),
    );
}

impl App {
    fn analizar(&mut self, raiz: PathBuf) {
        self.escaneo.cancelar.store(true, Ordering::Relaxed);
        if let Some(d) = &self.dup {
            d.cancelar.store(true, Ordering::Relaxed);
        }
        self.dup = None;
        self.grupos.clear();
        self.raiz = raiz.clone();
        self.ruta_texto = raiz.display().to_string();
        self.arbol = None;
        self.actual = 0;
        self.elegido = None;
        let e: Arc<Escaneo> = Arc::default();
        self.escaneo = e.clone();
        std::thread::spawn(move || escanear(raiz, e));
    }

    fn buscar_dups(&mut self) {
        let Some(arbol) = self.arbol.as_ref() else { return };
        let b: Arc<BusquedaDup> = Arc::default();
        self.dup = Some(b.clone());
        self.grupos.clear();
        // El arbol se copia (solo nombres y numeros) para no bloquear la ventana.
        let copia = Arbol { nodos: arbol.nodos.clone(), raiz: arbol.raiz.clone() };
        let minimo = self.minimo_kb * 1024;
        std::thread::spawn(move || buscar_duplicados(&copia, minimo, b));
    }

    fn avisar(&mut self, t: impl Into<String>) {
        self.aviso = Some((t.into(), Instant::now()));
    }

    /// Menu de clic derecho de un elemento del arbol.
    fn menu_nodo(&mut self, ui: &mut egui::Ui, i: u32) {
        let Some(a) = self.arbol.as_ref() else { return };
        let p = a.ruta(i);
        let dir = a.nodos[i as usize].dir;
        if dir && ui.button(crate::i18n::tr("Ver adentro")).clicked() {
            self.actual = i;
            self.elegido = None;
            ui.close();
        }
        if ui.button(crate::i18n::tr("Abrir")).clicked() {
            if dir {
                crate::asociaciones::lanzar("--explorador", &[p.as_os_str()]);
            } else {
                crate::inicio::abrir(&p.to_string_lossy(), "");
            }
            ui.close();
        }
        if ui.button(crate::i18n::tr("Abrir la ubicación")).clicked() {
            crate::abrir_ubicacion(&p.to_string_lossy());
            ui.close();
        }
        crate::enviar::menu(ui, "", || crate::enviar::Paquete::archivos(vec![p.clone()]));
        if ui.button(crate::i18n::tr("Copiar la ruta")).clicked() {
            ui.ctx().copy_text(p.display().to_string());
            self.avisar(crate::i18n::tr("Ruta copiada"));
            ui.close();
        }
        if dir && ui.button(crate::i18n::tr("Buscar duplicados aquí")).clicked() {
            self.pest = Pest::Duplicados;
            self.analizar(p.clone());
            ui.close();
        }
        ui.separator();
        if ui.button(RichText::new(crate::i18n::tr("Mover a la papelera…")).color(crate::kit::peligro())).clicked() {
            self.confirmar = Some(vec![p]);
            ui.close();
        }
    }

    fn lateral(&mut self, ui: &mut egui::Ui) {
        use crate::i18n::{fmt, tr};
        for (p, i, n) in [(Pest::Uso, "disco", tr("Uso del disco")), (Pest::Duplicados, "documento", tr("Duplicados"))] {
            if kit::entrada(ui, i, n, None, self.pest == p).clicked() {
                self.pest = p;
            }
        }
        ui.add_space(12.0);
        if ui.available_width() > 80.0 {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                kit::rotulo(ui, tr("Unidades"));
            });
        }
        // Cada unidad con lo llena que esta: se elige cual analizar mirandolas.
        let mut elegida = None;
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for (r, f, libre) in &self.unidades {
                let col = if *f > 0.9 { kit::peligro() } else { kit::acento() };
                let n = r.trim_end_matches('\\');
                if kit::medidor(ui, n, &fmt("{} libres", &[&tam_txt(*libre)]), *f, col).clicked() {
                    elegida = Some(PathBuf::from(r));
                }
            }
        });
        if let Some(p) = elegida {
            self.analizar(p);
        }
    }

    fn barra(&mut self, ui: &mut egui::Ui) {
        use crate::i18n::tr;
        let t = if self.pest == Pest::Uso { tr("Uso del disco") } else { tr("Duplicados") };
        let detalle = self.arbol.as_ref().map(|a| format!("{} · {} {} · {:.1} s", tam_txt(a.nodos[0].tam), a.nodos[0].archivos, tr("archivos"), *self.escaneo.segundos.lock().unwrap())).unwrap_or_default();
        let mut elegida = None;
        kit::cabecera(ui, t, &detalle, |ui| {
            if crate::ayuda::boton(ui) {
                self.ayuda = !self.ayuda;
            }
            let ir = kit::secundario(ui, tr("Analizar"), true);
            let r = ui.add(egui::TextEdit::singleline(&mut self.ruta_texto).desired_width(280.0).hint_text(tr("Ruta de una carpeta")).margin(egui::Margin::symmetric(10, 7)));
            if ir || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let p = PathBuf::from(self.ruta_texto.trim());
                if p.is_dir() {
                    elegida = Some(p);
                } else {
                    self.avisar(tr("Esa carpeta no existe"));
                }
            }
        });
        if let Some(p) = elegida {
            self.analizar(p);
        }
    }

    fn uso(&mut self, ui: &mut egui::Ui) {
        let Some(a) = self.arbol.as_ref() else { return };
        // Ruta actual con segmentos clicables.
        let mut ir_a = None;
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(self.actual != 0, |ui| kit::boton_icono(ui, "chevron_arriba", crate::i18n::tr("Subir"), false).clicked()).inner {
                ir_a = Some(a.nodos[self.actual as usize].padre);
            }
            let mut cadena = Vec::new();
            let mut k = self.actual;
            while k != NINGUNO {
                cadena.push(k);
                k = a.nodos[k as usize].padre;
            }
            for (n, k) in cadena.iter().rev().enumerate() {
                if n > 0 {
                    ui.label(RichText::new("›").weak());
                }
                if ui.link(a.nodos[*k as usize].nombre.as_ref()).clicked() {
                    ir_a = Some(*k);
                }
            }
            let n = &a.nodos[self.actual as usize];
            ui.label(RichText::new(format!("   {} · {} {}", tam_txt(n.tam), n.archivos, crate::i18n::tr("archivos"))).weak());
        });
        ui.add_space(4.0);
        let total = a.nodos[self.actual as usize].tam.max(1);
        let hijos = a.nodos[self.actual as usize].hijos.clone();
        let mut menu: Option<u32> = None;
        let alto = ui.available_height();
        ui.horizontal_top(|ui| {
            // Lista.
            ui.allocate_ui_with_layout(Vec2::new(390.0, alto), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("lista").auto_shrink([false, false]).show_rows(ui, 30.0, hijos.len(), |ui, filas| {
                    for k in filas {
                        let i = hijos[k];
                        let n = &a.nodos[i as usize];
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                        let marcado = self.elegido == Some(i);
                        let (_, tinta) = kit::resaltar(ui.painter(), r, marcado as u8 as f32, resp.hovered() as u8 as f32);
                        let tinta = if marcado { tinta } else { kit::texto() };
                        let tinta2 = if marcado { kit::mezcla(tinta, kit::hoja(), 0.25) } else { kit::tenue() };
                        let p = ui.painter();
                        let col_icono = if n.dir { crate::kit::aviso() } else { color_tipo(&n.nombre) };
                        // Icono dibujado: carpeta (pestana + cuerpo) o documento.
                        let c = r.left_center() + Vec2::new(14.0, 0.0);
                        if n.dir {
                            p.rect_filled(Rect::from_min_size(c + Vec2::new(-7.0, -6.0), Vec2::new(6.0, 3.0)), CornerRadius::same(1), col_icono);
                            p.rect_filled(Rect::from_min_size(c + Vec2::new(-7.0, -4.0), Vec2::new(14.0, 10.0)), CornerRadius::same(2), col_icono);
                        } else {
                            p.rect_filled(Rect::from_min_size(c + Vec2::new(-5.0, -7.0), Vec2::new(10.0, 14.0)), CornerRadius::same(2), col_icono);
                        }
                        let nombre_r = Rect::from_min_max(r.min + Vec2::new(28.0, 0.0), Pos2::new(r.right() - 170.0, r.bottom()));
                        p.with_clip_rect(nombre_r).text(nombre_r.left_center(), egui::Align2::LEFT_CENTER, n.nombre.as_ref(), egui::FontId::proportional(13.0), tinta);
                        p.text(Pos2::new(r.right() - 104.0, r.center().y), egui::Align2::RIGHT_CENTER, tam_txt(n.tam), egui::FontId::proportional(12.5), tinta);
                        let frac = n.tam as f32 / total as f32;
                        let bar = Rect::from_min_size(Pos2::new(r.right() - 96.0, r.center().y - 2.5), Vec2::new(44.0, 5.0));
                        p.rect_filled(bar, kit::rchico(2), tinta.gamma_multiply(0.12));
                        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(44.0 * frac.clamp(0.0, 1.0), 5.0)), kit::rchico(2), if marcado { tinta } else { kit::acento() });
                        p.text(Pos2::new(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{:.0} %", frac * 100.0), egui::FontId::proportional(11.5), tinta2);
                        if resp.clicked() {
                            self.elegido = Some(i);
                        }
                        if resp.double_clicked() && n.dir {
                            ir_a = Some(i);
                        }
                        if resp.secondary_clicked() {
                            menu = Some(i);
                        }
                        let tip = format!("{}\n{} · {} {}", a.ruta(i).display(), tam_txt(n.tam), n.archivos, crate::i18n::tr("archivos"));
                        resp.on_hover_text(tip);
                    }
                });
            });
            ui.add_space(6.0);
            // Mapa.
            let (r, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
            let mut sobre: Option<u32> = None;
            let puntero = resp.hover_pos();
            let p = ui.painter_at(r);
            p.rect_filled(r, kit::rt(), kit::fondo());
            dibujar_mapa(&p, a, self.actual, r.shrink(2.0), 0, puntero, &mut sobre, self.elegido);
            if let Some(i) = sobre {
                let n = &a.nodos[i as usize];
                let resp = resp.clone().on_hover_text(format!("{}\n{} · {} {}", a.ruta(i).display(), tam_txt(n.tam), n.archivos, crate::i18n::tr("archivos")));
                if resp.clicked() {
                    // Clic: entra a la carpeta (o a la carpeta del archivo) mas cercana al nivel actual.
                    let mut k = i;
                    while k != NINGUNO && a.nodos[k as usize].padre != self.actual {
                        k = a.nodos[k as usize].padre;
                    }
                    if k != NINGUNO && a.nodos[k as usize].dir {
                        ir_a = Some(k);
                    } else {
                        self.elegido = Some(i);
                    }
                }
                if resp.secondary_clicked() {
                    menu = Some(i);
                }
            }
        });
        if let Some(k) = ir_a.filter(|k| *k != NINGUNO) {
            self.actual = k;
            self.elegido = None;
        }
        if let Some(i) = menu {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("menu_nodo"), i));
        }
    }

    fn duplicados(&mut self, ui: &mut egui::Ui) {
        if self.arbol.is_none() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Tamaño mínimo"));
            ui.add(egui::DragValue::new(&mut self.minimo_kb).range(0..=10_000_000).suffix(" KB").speed(16.0));
            let corriendo = self.dup.as_ref().is_some_and(|d| !d.listo.load(Ordering::Acquire));
            if kit::primario(ui, crate::i18n::tr("Buscar duplicados"), !corriendo) {
                self.buscar_dups();
            }
            if corriendo && kit::secundario(ui, crate::i18n::tr("Detener"), true) {
                if let Some(d) = &self.dup {
                    d.cancelar.store(true, Ordering::Relaxed);
                }
            }
            if !self.grupos.is_empty() {
                ui.separator();
                if kit::secundario(ui, crate::i18n::tr("Conservar el más reciente"), true) {
                    for g in &mut self.grupos {
                        let mejor = g.archivos.iter().enumerate().max_by_key(|x| x.1 .1).map(|x| x.0).unwrap_or(0);
                        for (k, a) in g.archivos.iter_mut().enumerate() {
                            a.2 = k != mejor;
                        }
                    }
                }
                if kit::secundario(ui, crate::i18n::tr("Conservar el más antiguo"), true) {
                    for g in &mut self.grupos {
                        let mejor = g.archivos.iter().enumerate().min_by_key(|x| x.1 .1).map(|x| x.0).unwrap_or(0);
                        for (k, a) in g.archivos.iter_mut().enumerate() {
                            a.2 = k != mejor;
                        }
                    }
                }
                if kit::secundario(ui, crate::i18n::tr("Desmarcar todo"), true) {
                    for g in &mut self.grupos {
                        for a in &mut g.archivos {
                            a.2 = false;
                        }
                    }
                }
                let marcados: Vec<PathBuf> = self.grupos.iter().flat_map(|g| g.archivos.iter().filter(|a| a.2).map(|a| a.0.clone())).collect();
                let bytes: u64 = self.grupos.iter().map(|g| g.tam * g.archivos.iter().filter(|a| a.2).count() as u64).sum();
                let txt = crate::i18n::fmt("Mover {} a la papelera ({})", &[&marcados.len().to_string(), &tam_txt(bytes)]);
                if kit::destructivo(ui, &txt, !marcados.is_empty()) {
                    self.confirmar = Some(marcados);
                }
            }
        });
        if let Some(d) = self.dup.clone() {
            if d.listo.load(Ordering::Acquire) {
                if self.grupos.is_empty() {
                    self.grupos = std::mem::take(&mut *d.grupos.lock().unwrap());
                    if self.grupos.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("No se encontraron archivos duplicados.")).weak());
                    }
                }
            } else {
                let (h, t) = (d.hechos.load(Ordering::Relaxed), d.total.load(Ordering::Relaxed).max(1));
                ui.add(egui::ProgressBar::new(h as f32 / t as f32).text(format!("{} · {h} / {t}", d.fase.lock().unwrap())).animate(true));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        } else {
            ui.label(RichText::new(crate::i18n::tr("Compara el contenido real de los archivos (no solo el nombre). Elige un tamaño mínimo y presiona «Buscar duplicados».")).weak());
        }
        if self.grupos.is_empty() {
            return;
        }
        let desperdicio: u64 = self.grupos.iter().map(|g| g.tam * (g.archivos.len() as u64 - 1)).sum();
        ui.label(RichText::new(crate::i18n::fmt("{} grupos · {} se pueden liberar", &[&self.grupos.len().to_string(), &tam_txt(desperdicio)])).weak());
        ui.add_space(4.0);
        let mut abrir: Option<PathBuf> = None;
        let mut ubicar: Option<PathBuf> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (gi, g) in self.grupos.iter_mut().enumerate().take(2000) {
                kit::marco().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let nombre = g.archivos[0].0.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        ui.label(RichText::new(nombre).strong());
                        ui.label(RichText::new(format!("{} × {}", g.archivos.len(), tam_txt(g.tam))).weak());
                    });
                    for (k, a) in g.archivos.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            crate::kit::marca(ui, &mut a.2, "");
                            let r = ui.add(egui::Label::new(RichText::new(a.0.display().to_string()).size(12.5)).sense(Sense::click()).truncate());
                            if r.double_clicked() {
                                abrir = Some(a.0.clone());
                            }
                            r.context_menu(|ui| {
                                if ui.button(crate::i18n::tr("Abrir")).clicked() {
                                    abrir = Some(a.0.clone());
                                    ui.close();
                                }
                                if ui.button(crate::i18n::tr("Abrir la ubicación")).clicked() {
                                    ubicar = Some(a.0.clone());
                                    ui.close();
                                }
                            });
                            let _ = (gi, k);
                        });
                    }
                });
                ui.add_space(4.0);
            }
        });
        if let Some(p) = abrir {
            crate::inicio::abrir(&p.to_string_lossy(), "");
        }
        if let Some(p) = ubicar {
            crate::abrir_ubicacion(&p.to_string_lossy());
        }
    }

    fn panel_ayuda(&mut self, ctx: &egui::Context) {
        let mut abierta = self.ayuda;
        egui::Window::new(crate::i18n::tr("Comandos y ayuda")).open(&mut abierta).collapsible(false).resizable(false).default_width(420.0).show(ctx, |ui| {
            let filas = [
                (crate::i18n::tr("Uso del disco"), crate::i18n::tr("Muestra qué ocupa más espacio. Elige una unidad o escribe una ruta y presiona Analizar.")),
                (crate::i18n::tr("Clic en el mapa"), crate::i18n::tr("Entra a la carpeta. Los rectángulos más grandes son lo que más pesa.")),
                (crate::i18n::tr("Doble clic en la lista"), crate::i18n::tr("Entra a la carpeta.")),
                (crate::i18n::tr("Clic derecho"), crate::i18n::tr("Abrir, abrir la ubicación en Vantel Archivos, copiar la ruta o mandar a la papelera.")),
                (crate::i18n::tr("↑ y la ruta de arriba"), crate::i18n::tr("Vuelven a una carpeta anterior.")),
                (crate::i18n::tr("Duplicados"), crate::i18n::tr("Busca archivos con el mismo contenido. Marca los que sobran y muévelos a la papelera.")),
                (crate::i18n::tr("Colores"), crate::i18n::tr("Rojo video · turquesa imágenes · rosado música · ámbar comprimidos · violeta programas · verde documentos.")),
                (crate::i18n::tr("Seguridad"), crate::i18n::tr("Nada se borra sin confirmar y todo va a la papelera (se puede recuperar).")),
            ];
            egui::Grid::new("ayuda").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                for (a, b) in filas {
                    ui.label(RichText::new(crate::i18n::tr(a)).strong());
                    ui.add(egui::Label::new(crate::i18n::tr(b)).wrap());
                    ui.end_row();
                }
            });
        });
        self.ayuda = abierta;
    }
}

/// Dibuja el mapa de `nodo` dentro de `r`, hasta 3 niveles y sin rectangulos de menos de 3 px.
#[allow(clippy::too_many_arguments)]
fn dibujar_mapa(p: &egui::Painter, a: &Arbol, nodo: u32, r: Rect, nivel: u32, puntero: Option<Pos2>, sobre: &mut Option<u32>, elegido: Option<u32>) {
    let hijos: Vec<u32> = a.nodos[nodo as usize].hijos.iter().copied().filter(|i| a.nodos[*i as usize].tam > 0).take(400).collect();
    let tams: Vec<f64> = hijos.iter().map(|i| a.nodos[*i as usize].tam as f64).collect();
    let rects = squarify(&tams, r);
    for (k, i) in hijos.iter().enumerate() {
        let rr = rects[k];
        if rr.width() < 3.0 || rr.height() < 3.0 {
            continue;
        }
        let n = &a.nodos[*i as usize];
        let hover = puntero.is_some_and(|q| rr.contains(q));
        if hover {
            *sobre = Some(*i);
        }
        let caja = rr.shrink(1.0);
        if n.dir {
            let suelo = kit::mezcla(kit::fondo(), kit::texto(), 0.06 + nivel as f32 * 0.03);
            p.rect_filled(caja, kit::rchico(6), suelo);
            p.rect_stroke(caja, kit::rchico(6), Stroke::new(1.0, kit::mezcla(suelo, kit::texto(), 0.10)), egui::StrokeKind::Inside);
            let titulo = caja.height() > 30.0 && caja.width() > 50.0;
            if titulo {
                let t = Rect::from_min_size(caja.min + Vec2::new(5.0, 3.0), Vec2::new(caja.width() - 8.0, 14.0));
                p.with_clip_rect(t).text(t.left_center(), egui::Align2::LEFT_CENTER, format!("{}  {}", n.nombre, tam_txt(n.tam)), egui::FontId::proportional(11.0), kit::texto());
            }
            if nivel < 2 && caja.width() > 24.0 && caja.height() > 30.0 {
                let dentro = Rect::from_min_max(caja.min + Vec2::new(3.0, if titulo { 19.0 } else { 3.0 }), caja.max - Vec2::new(3.0, 3.0));
                dibujar_mapa(p, a, *i, dentro, nivel + 1, puntero, sobre, elegido);
            }
        } else {
            let col = color_tipo(&n.nombre);
            let relleno = kit::mezcla(kit::fondo(), col, 0.78);
            p.rect_filled(caja, kit::rchico(5), relleno);
            if caja.width() > 60.0 && caja.height() > 30.0 {
                let t = caja.shrink(5.0);
                p.with_clip_rect(t).text(t.left_top(), egui::Align2::LEFT_TOP, format!("{}\n{}", tam_txt(n.tam), n.nombre), egui::FontId::proportional(11.0), kit::sobre(relleno));
            }
        }
        if hover || elegido == Some(*i) {
            p.rect_stroke(caja, kit::rchico(6), Stroke::new(2.0, kit::texto()), egui::StrokeKind::Inside);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Recoge el arbol cuando termina el recorrido.
        if self.arbol.is_none() && self.escaneo.listo.load(Ordering::Acquire) {
            self.arbol = self.escaneo.arbol.lock().unwrap().take();
            if self.pest == Pest::Duplicados && self.dup.is_none() {
                self.buscar_dups();
            }
        }
        kit::lienzo(ui);
        kit::panel_lateral(ui, "--espacio", |ui| self.lateral(ui));
        egui::CentralPanel::default().frame(kit::centro()).show(ui, |ui| {
            self.barra(ui);
            if self.arbol.is_none() {
                let e = &self.escaneo;
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(crate::i18n::fmt("Analizando {}…", &[&self.raiz.display().to_string()])).size(16.0));
                    ui.label(format!("{} {} · {} {} · {}", e.archivos.load(Ordering::Relaxed), crate::i18n::tr("archivos"), e.carpetas.load(Ordering::Relaxed), crate::i18n::tr("carpetas"), tam_txt(e.bytes.load(Ordering::Relaxed))));
                    ui.label(RichText::new(e.actual.lock().unwrap().clone()).weak().size(11.5));
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
                return;
            }
            match self.pest {
                Pest::Uso => self.uso(ui),
                Pest::Duplicados => self.duplicados(ui),
            }
        });
        // Menu contextual pedido desde la lista o el mapa.
        let id_menu = egui::Id::new("menu_nodo");
        if let Some(i) = ctx.data(|d| d.get_temp::<u32>(id_menu)) {
            let pos = ctx.data(|d| d.get_temp::<Pos2>(egui::Id::new("menu_pos"))).unwrap_or_else(|| ctx.pointer_latest_pos().unwrap_or_default());
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("menu_pos"), pos));
            let mut cerrar = false;
            let r = egui::Area::new(egui::Id::new("menu_area")).order(egui::Order::Foreground).fixed_pos(pos).show(&ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(200.0);
                    let antes = (self.actual, self.confirmar.is_some(), self.pest);
                    self.menu_nodo(ui, i);
                    if (self.actual, self.confirmar.is_some(), self.pest) != antes || ui.input(|x| x.pointer.any_click()) && ui.ui_contains_pointer() {
                        cerrar = true;
                    }
                });
            });
            let fuera = ctx.input(|x| x.pointer.any_pressed()) && !r.response.contains_pointer();
            if cerrar || fuera || ctx.input(|x| x.key_pressed(egui::Key::Escape)) {
                ctx.data_mut(|d| {
                    d.remove::<u32>(id_menu);
                    d.remove::<Pos2>(egui::Id::new("menu_pos"));
                });
            }
        }
        // Confirmacion antes de mandar a la papelera.
        if let Some(lista) = self.confirmar.clone() {
            let mut cerrar = false;
            egui::Window::new(crate::i18n::tr("Mover a la papelera")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                ui.label(crate::i18n::fmt("Se moverán {} elementos a la papelera de reciclaje. Se pueden recuperar desde ahí.", &[&lista.len().to_string()]));
                for p in lista.iter().take(6) {
                    ui.label(RichText::new(p.display().to_string()).weak().size(12.0));
                }
                if lista.len() > 6 {
                    ui.label(RichText::new(format!("… +{}", lista.len() - 6)).weak());
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if kit::destructivo(ui, crate::i18n::tr("Mover a la papelera"), true) {
                        let ok = unsafe { crate::explorador::ops::papelera_sin_dialogo(&lista).is_ok() };
                        if ok {
                            let quitados: std::collections::HashSet<PathBuf> = lista.iter().cloned().collect();
                            for g in &mut self.grupos {
                                g.archivos.retain(|a| !quitados.contains(&a.0));
                            }
                            self.grupos.retain(|g| g.archivos.len() > 1);
                            self.avisar(crate::i18n::fmt("{} elementos movidos a la papelera", &[&lista.len().to_string()]));
                            if self.pest == Pest::Uso {
                                // El arbol queda viejo: se vuelve a analizar la carpeta.
                                let r = self.raiz.clone();
                                let actual = self.arbol.as_ref().map(|a| a.ruta(self.actual));
                                self.analizar(r);
                                if let Some(a) = actual {
                                    self.ruta_texto = self.raiz.display().to_string();
                                    let _ = a;
                                }
                            }
                        } else {
                            self.avisar(crate::i18n::tr("Windows no dejó mover algunos elementos"));
                        }
                        cerrar = true;
                    }
                    if kit::secundario(ui, crate::i18n::tr("Cancelar"), true) {
                        cerrar = true;
                    }
                });
            });
            if cerrar {
                self.confirmar = None;
            }
        }
        if self.ayuda {
            self.panel_ayuda(&ctx);
        }
        if let Some((t, cuando)) = self.aviso.clone() {
            if cuando.elapsed().as_secs() < 3 {
                egui::Area::new(egui::Id::new("aviso")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -16.0]).show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(t);
                    });
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            } else {
                self.aviso = None;
            }
        }
    }
}

/// Abre la ventana de uso del disco (o de duplicados) para una carpeta.
pub(crate) fn abrir(ruta: &Path, duplicados: bool) {
    let mut c = std::process::Command::new(crate::asociaciones::exe_para("--explorador"));
    c.arg("--espacio");
    if duplicados {
        c.arg("--duplicados");
    }
    let _ = c.arg(ruta).spawn();
}

#[cfg(test)]
pub(crate) fn foto(tema: &str) {
    // Un arbol inventado: la raiz, tres carpetas y sus archivos.
    let mut nodos = vec![Nodo { nombre: "C:".into(), padre: NINGUNO, tam: 0, archivos: 0, dir: true, fecha: 0, hijos: vec![] }];
    for (carpeta, archivos) in [("Videos", [("viaje.mkv", 5200u64), ("clase.mp4", 2100), ("corto.webm", 700)]), ("Fotos", [("playa.heic", 1900), ("cerro.jpg", 900), ("album.psd", 1400)]), ("Programas", [("motor.dll", 1500), ("datos.pak", 2600), ("copia.zip", 1200)])] {
        let d = nodos.len() as u32;
        nodos.push(Nodo { nombre: carpeta.into(), padre: 0, tam: 0, archivos: 3, dir: true, fecha: 0, hijos: vec![] });
        nodos[0].hijos.push(d);
        for (n, mb) in archivos {
            let i = nodos.len() as u32;
            nodos.push(Nodo { nombre: n.into(), padre: d, tam: mb << 20, archivos: 1, dir: false, fecha: 0, hijos: vec![] });
            nodos[d as usize].hijos.push(i);
            nodos[d as usize].tam += mb << 20;
        }
        nodos[0].tam += nodos[d as usize].tam;
        nodos[0].archivos += 3;
    }
    for (n, pest) in [("uso", Pest::Uso), ("duplicados", Pest::Duplicados)] {
        let e: Arc<Escaneo> = Arc::default();
        e.listo.store(true, Ordering::SeqCst);
        let mut a = App { unidades: vec![("C:\\".into(), 0.62, 180 << 30), ("D:\\".into(), 0.94, 12 << 30)], raiz: "C:\\".into(), escaneo: e, arbol: Some(Arbol { nodos: nodos.clone(), raiz: "C:\\".into() }), actual: 0, elegido: Some(1), pest, dup: None, grupos: Vec::new(), minimo_kb: 64, aviso: None, confirmar: None, ruta_texto: "C:\\".into(), ayuda: false };
        crate::kit_foto::foto(&format!("espacio-{n}-{tema}"), 1180, 680, tema, |ui| eframe::App::ui(&mut a, ui, &mut eframe::Frame::_new_kittest()));
    }
}

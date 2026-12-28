//! Varios documentos en una ventana. El que se ve vive en `Visor`; los demas esperan en su `Hoja` con
//! su propio motor. Cambiar de pestana es intercambiar una por otra: el resto del visor no se entera.

use super::*;

macro_rules! hoja {
    ($($campo:ident: $tipo:ty),* $(,)?) => {
        /// Lo que es de cada documento y no de la ventana.
        pub struct Hoja { $(pub $campo: $tipo,)* }
        impl Hoja {
            /// Deja en `v` lo de esta hoja, y aqui lo que habia.
            fn cambiar(&mut self, v: &mut Visor) {
                $(std::mem::swap(&mut self.$campo, &mut v.$campo);)*
            }
        }
    };
}

hoja! {
    id: u32, tx: Sender<Pedido>, ruta: Option<PathBuf>, clave: String, titulo: String, estado: Estado, tams: Vec<Tam>,
    indice: Vec<Entrada>, adjuntos: Vec<String>, firmado: bool, pila: Vec<navegar::Nivel>, pasos: std::collections::VecDeque<gotoe::Paso>,
    enlaces: HashMap<i32, Vec<([f32; 4], Destino)>>, letras: HashMap<i32, Vec<marcas::Letra>>, marcas: HashMap<i32, Vec<marcas::Marca>>, campos: HashMap<i32, Vec<marcas::CampoForm>>,
    sel: Option<leer::Sel>, minis: HashMap<i32, ID2D1Bitmap1>, minis_pedidas: HashSet<i32>, mini_scroll: f32,
    cambios: bool, editando: bool, edicion: Option<navegar::Edicion>, propios: HashMap<i32, Vec<extra::Propio>>, elegido: Option<mover::Elegido>, por_elegir: Option<(i32, i32)>,
    historia: (usize, usize), ajuste: Ajuste, zoom: f32, giro: i32, scroll: f32, scroll_obj: f32, scroll_x: f32, indice_scroll: f32,
    cache: HashMap<i32, (i32, ID2D1Bitmap1)>, pedidas: HashSet<(i32, i32)>, gen: u64, foco: Foco, campo: Campo, texto_busq: String, busq_gen: u64, busq_lista: bool,
    resultados: Vec<(i32, Vec<[f32; 4]>)>, actual: Option<usize>, ir_al_abrir: Option<i32>,
}

fn nueva(hwnd: HWND) -> Hoja {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let id = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Hoja {
        id, tx: motor::iniciar(hwnd, id), ruta: None, clave: String::new(), titulo: String::new(), estado: Estado::Vacio, tams: Vec::new(), indice: Vec::new(), adjuntos: Vec::new(), firmado: false, pila: Vec::new(), pasos: Default::default(),
        enlaces: HashMap::new(), letras: HashMap::new(), marcas: HashMap::new(), campos: HashMap::new(), sel: None, minis: HashMap::new(), minis_pedidas: HashSet::new(), mini_scroll: 0.0,
        cambios: false, editando: false, edicion: None, propios: HashMap::new(), elegido: None, por_elegir: None, historia: (0, 0), ajuste: Ajuste::Ancho, zoom: 1.0, giro: 0, scroll: 0.0, scroll_obj: 0.0, scroll_x: 0.0, indice_scroll: 0.0,
        cache: HashMap::new(), pedidas: HashSet::new(), gen: 1, foco: Foco::Doc, campo: Campo::default(), texto_busq: String::new(), busq_gen: 0, busq_lista: false, resultados: Vec::new(), actual: None, ir_al_abrir: None,
    }
}

fn nombre(ruta: &Option<PathBuf>) -> String {
    ruta.as_ref().and_then(|r| r.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| crate::i18n::tr("Sin documento").into())
}

/// (nombre, con cambios sin guardar) de cada pestana, en orden.
pub fn lista(v: &Visor) -> Vec<(String, bool)> {
    v.hojas.iter().enumerate().map(|(i, h)| if i == v.hoja { (nombre(&v.ruta), v.cambios) } else { (nombre(&h.ruta), h.cambios) }).collect()
}

fn poner_titulo(v: &Visor) {
    let t = match &v.ruta {
        Some(_) => format!("{} — {}", nombre(&v.ruta), crate::i18n::tr("Vantel PDF")),
        None => crate::i18n::tr("Vantel PDF").into(),
    };
    unsafe {
        let _ = SetWindowTextW(v.hwnd, &HSTRING::from(t));
    }
}

pub fn ir(i: usize) {
    navegar::terminar_texto();
    con(|v| {
        if i == v.hoja || i >= v.hojas.len() {
            return;
        }
        let mut hojas = std::mem::take(&mut v.hojas);
        // El de ahora vuelve a su lugar y sale el pedido.
        hojas[v.hoja].cambiar(v);
        hojas[i].cambiar(v);
        v.hojas = hojas;
        v.hoja = i;
        v.voz = None;
        (v.arrastre, v.lienzo, v.mano, v.eligiendo_doc, v.nota_sobre, v.hover) = (None, None, None, None, None, None);
        // La ventana pudo cambiar de tamano o de tema mientras esperaba.
        v.gen += 1;
        v.pedidas.clear();
        reajustar(v);
        limitar(v);
        poner_titulo(v);
    });
    // Lo que su motor respondio mientras no se veia.
    recibir();
}

pub fn siguiente(atras: bool) {
    let (n, i) = con(|v| (v.hojas.len(), v.hoja)).unwrap_or((1, 0));
    ir(if atras { (i + n - 1) % n } else { (i + 1) % n });
}

/// Abre un archivo elegido por la persona: en su pestana si ya estaba, en esta si esta vacia, o en una nueva.
pub fn abrir_archivo(ruta: PathBuf) {
    let misma = |a: &Option<PathBuf>| a.as_ref().is_some_and(|a| a.to_string_lossy().eq_ignore_ascii_case(&ruta.to_string_lossy()));
    let (ya, vacia) = con(|v| (v.hojas.iter().enumerate().position(|(i, h)| if i == v.hoja { misma(&v.ruta) } else { misma(&h.ruta) }), v.ruta.is_none())).unwrap_or((None, true));
    if let Some(i) = ya {
        ir(i);
        return pintar();
    }
    if !vacia {
        let i = con(|v| {
            v.hojas.push(nueva(v.hwnd));
            v.hojas.len() - 1
        });
        ir(i.unwrap_or(0));
    }
    navegar::abrir_nuevo(ruta);
}

/// Cierra una pestana. false = la persona se arrepintio. Con una sola, cierra la ventana.
pub fn cerrar(i: usize) -> bool {
    ir(i);
    if !navegar::permitir_salir() {
        return false;
    }
    guardar_posicion();
    let ultima = con(|v| v.hojas.len() <= 1).unwrap_or(true);
    if ultima {
        if let Some(h) = con(|v| v.hwnd) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
        return true;
    }
    ir(if i > 0 { i - 1 } else { 1 });
    con(|v| {
        // Al soltarla se corta su canal y su motor termina.
        v.hojas.remove(i);
        if v.hoja > i {
            v.hoja -= 1;
        }
    });
    pintar();
    true
}

/// Antes de cerrar la ventana: pregunta por cada documento con cambios y anota en que pagina quedo cada uno.
pub fn cerrar_todas() -> bool {
    let n = con(|v| v.hojas.len()).unwrap_or(1);
    let con_cambios: Vec<usize> = con(|v| lista(v).iter().enumerate().filter(|(_, x)| x.1).map(|x| x.0).collect()).unwrap_or_default();
    for i in con_cambios {
        ir(i);
        if !navegar::permitir_salir() {
            return false;
        }
    }
    for i in 0..n {
        ir(i);
        guardar_posicion();
    }
    true
}

/// La primera hoja, al abrir la ventana: su lugar en la lista esta vacio mientras se ve.
pub fn primera(hwnd: HWND) -> (Hoja, u32, Sender<Pedido>) {
    let (a, mut hueco) = (nueva(hwnd), nueva(hwnd));
    hueco.id = 0;
    (hueco, a.id, a.tx)
}

//! Pasar de un documento a otro (enlaces, indice y archivos incrustados, a cualquier nivel), editar
//! el texto y guardar.
//!
//! Un documento incrustado se saca a una carpeta temporal y se abre desde ahi. La `pila` recuerda
//! por donde se vino: sirve para volver y para guardar, porque al guardar uno de adentro hay que
//! actualizar tambien a los que lo contienen.

use super::extra::{Destino, Entrada, Origen, TextoEn};
use super::gotoe::Paso;
use super::*;

/// Un documento por el que se paso para llegar al actual.
pub struct Nivel {
    pub ruta: PathBuf,
    pub clave: String,
    pub pag: i32,
    pub firmado: bool,
    /// Donde esta, dentro de este, el que sigue. None = el que sigue es un archivo aparte.
    pub origen: Option<Origen>,
}

/// Texto de la pagina que se esta escribiendo.
pub struct Edicion {
    pub pag: i32,
    pub x: f32,
    pub y: f32,
    pub hay: TextoEn,
    /// Lo escrito antes y lo deshecho, dentro del cuadro.
    pub atras: Vec<Campo>,
    pub adelante: Vec<Campo>,
    pub uso: Uso,
}

/// Para que es el cuadro de texto abierto sobre la pagina.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Uso {
    /// El texto del documento.
    Texto,
    /// Un campo de formulario.
    Campo(i32),
    /// Un comentario suelto, uno sobre lo elegido, o cambiar uno que ya esta.
    Nota,
    Comentar,
    EditarNota(i32),
}

/// El documento abierto esta incrustado en otro (su archivo es temporal).
pub fn incrustado(v: &Visor) -> bool {
    v.pila.last().is_some_and(|n| n.origen.is_some())
}

/// El archivo de verdad en que vive el documento abierto.
pub fn archivo_real(v: &Visor) -> Option<PathBuf> {
    let mut r = v.ruta.clone();
    for n in v.pila.iter().rev() {
        if n.origen.is_none() {
            break;
        }
        r = Some(n.ruta.clone());
    }
    r
}

fn nombre_de(r: &Path) -> String {
    r.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// "principal.pdf › anexo.pdf › plano.pdf", si se llego por otro documento.
pub fn recorrido(v: &Visor) -> Option<String> {
    if v.pila.is_empty() {
        return None;
    }
    let mut p: Vec<String> = v.pila.iter().map(|n| nombre_de(&n.ruta)).collect();
    p.extend(v.ruta.as_deref().map(nombre_de));
    // Con muchos niveles, los ultimos son los que orientan.
    if p.len() > 3 {
        p.drain(..p.len() - 3);
        p.insert(0, "…".into());
    }
    Some(p.join(" › "))
}

/// El indice con los documentos de adentro al principio.
pub fn con_adjuntos(indice: Vec<Entrada>, adjuntos: &[String]) -> Vec<Entrada> {
    adjuntos.iter().enumerate().map(|(i, n)| Entrada { nivel: 0, titulo: format!("📎 {n}"), destino: Destino::Interno(Origen::Adjunto(i as i32)) }).chain(indice).collect()
}

// ---------------------------------------------------------------------------------------------
// Entrar y volver
// ---------------------------------------------------------------------------------------------

fn carpeta_temporal() -> PathBuf {
    std::env::temp_dir().join("Vantel PDF").join(std::process::id().to_string())
}

pub fn limpiar_temporales() {
    let _ = std::fs::remove_dir_all(carpeta_temporal());
}

fn nombre_seguro(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let n: String = n.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(120).collect();
    let n = n.trim_matches([' ', '.']).to_string();
    if n.is_empty() {
        "documento".into()
    } else {
        n
    }
}

/// Abre un archivo elegido por la persona: se olvida por donde se venia.
pub fn abrir_nuevo(ruta: PathBuf) {
    if !permitir_salir() {
        return;
    }
    guardar_posicion();
    con(|v| {
        v.estado = Estado::Cargando;
        v.pila.clear();
        v.pasos.clear();
    });
    abrir(ruta, String::new());
}

fn entrar(ruta: PathBuf, origen: Option<Origen>) {
    guardar_posicion();
    con(|v| {
        let Some(actual) = v.ruta.clone() else { return };
        let n = Nivel { ruta: actual, clave: v.clave.clone(), pag: pagina_actual(v), firmado: v.firmado, origen };
        v.estado = Estado::Cargando;
        v.pila.push(n);
    });
    abrir(ruta, String::new());
}

pub fn volver() {
    if con(|v| v.pila.is_empty()).unwrap_or(true) || !permitir_salir() {
        return;
    }
    guardar_posicion();
    let n = con(|v| {
        v.estado = Estado::Cargando;
        v.pila.pop()
    })
    .flatten();
    if let Some(n) = n {
        abrir(n.ruta, n.clave);
        con(|v| v.ir_al_abrir = Some(n.pag));
    }
}

fn aviso(m: &'static str) {
    con(|v| avisar(v, crate::i18n::tr(m).into()));
    pintar();
}

/// Va a donde apunta una entrada del indice o un enlace de la pagina.
pub fn ir(d: Destino) {
    match d {
        Destino::Pagina(p) => {
            con(|v| ir_a_pagina(v, p, true));
        }
        Destino::Interno(o) => {
            if permitir_salir() {
                operar(motor::Op::Sacar(o));
            }
        }
        Destino::Camino(pasos) => {
            con(|v| v.pasos = pasos.into());
            avanzar();
        }
        Destino::Archivo(s) => ir_a_archivo(&s),
        Destino::Web(u) => ir_a_web(&u),
        Destino::Perdido => {
            con(|v| {
                v.lateral = v.lateral || !v.adjuntos.is_empty();
                reajustar(v);
            });
            aviso(crate::i18n::tr("No se pudo saber a qué documento apunta. Búscalo en el índice."));
        }
        Destino::Nada => {}
    }
}

/// Da el paso siguiente de un camino entre documentos (sigue cada vez que termina de abrir uno).
pub fn avanzar() {
    match con(|v| v.pasos.pop_front()).flatten() {
        Some(Paso::Sube) => volver(),
        Some(Paso::Baja(n)) => {
            if permitir_salir() {
                operar(motor::Op::SacarNombre(n));
            }
        }
        None => {}
    }
}

/// Llego un archivo incrustado: si es PDF se abre; si no, se ofrece guardarlo (nunca se ejecuta).
pub fn sacado(origen: Origen, nombre: String, datos: Vec<u8>) {
    let nombre = nombre_seguro(&nombre);
    let es_pdf = datos[..datos.len().min(1024)].windows(5).any(|w| w == b"%PDF-");
    if !es_pdf {
        con(|v| v.pasos.clear());
        let (h, dir) = con(|v| (v.hwnd, archivo_real(v).and_then(|r| r.parent().map(|p| p.to_path_buf())))).unwrap_or_default();
        if let Some(Some(d)) = crate::explorador::elegir(h, true, dir, Some(nombre)) {
            let r = motor::escribir(&d, &datos);
            con(|v| avisar(v, r.map(|_| crate::i18n::tr("Archivo guardado").to_string()).unwrap_or_else(|e| format!("⚠ {e}"))));
            pintar();
        }
        return;
    }
    // Cada uno en su carpeta: dos documentos de adentro pueden llamarse igual.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = carpeta_temporal().join(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string());
    let nombre = if nombre.to_lowercase().ends_with(".pdf") { nombre } else { format!("{nombre}.pdf") };
    let ruta = dir.join(nombre);
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&ruta, datos)) {
        Ok(()) => entrar(ruta, Some(origen)),
        Err(e) => {
            con(|v| avisar(v, format!("⚠ {e}")));
            pintar();
        }
    }
}

/// "%20" y parecidos.
fn sin_porcentajes(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ir_a_archivo(s: &str) {
    let Some(base) = con(|v| archivo_real(v).and_then(|r| r.parent().map(|p| p.to_path_buf()))).flatten() else { return };
    let limpio = s.strip_prefix("file:///").or_else(|| s.strip_prefix("file:")).unwrap_or(s);
    let limpio = limpio.split("#page=").next().unwrap_or(limpio).replace('/', "\\");
    let red = |p: &Path| p.to_string_lossy().starts_with("\\\\");
    let hallado = [limpio.clone(), sin_porcentajes(&limpio)].into_iter().map(|r| base.join(r)).find(|p| (!red(p) || red(&base)) && p.is_file());
    let Some(r) = hallado else {
        // Muchos documentos nombran asi a uno que llevan adentro.
        let nombre = nombre_de(Path::new(&sin_porcentajes(&limpio))).to_lowercase();
        let i = con(|v| v.adjuntos.iter().position(|a| a.to_lowercase() == nombre)).flatten();
        match i {
            Some(i) => ir(Destino::Interno(Origen::Adjunto(i as i32))),
            None => {
                con(|v| avisar(v, crate::i18n::fmt("No se encontró «{}» junto a este PDF.", &[&nombre])));
                pintar();
            }
        }
        return;
    };
    if r.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        if permitir_salir() {
            entrar(r, None);
        }
    } else {
        // Otro tipo de archivo: se muestra, no se ejecuta.
        crate::abrir_ubicacion(&r.to_string_lossy());
    }
}

fn ir_a_web(u: &str) {
    let m = u.trim().to_lowercase();
    if !["http://", "https://", "mailto:"].iter().any(|p| m.starts_with(p)) {
        aviso(crate::i18n::tr("Ese tipo de enlace no se abre desde Vantel PDF."));
        return;
    }
    let h = con(|v| v.hwnd).unwrap_or_default();
    let t = crate::i18n::fmt("Este enlace sale del documento:\n\n{}\n\n¿Abrirlo?", &[&u]);
    if unsafe { MessageBoxW(h, &HSTRING::from(t), crate::i18n::w("Vantel PDF"), MB_OKCANCEL | MB_ICONQUESTION) } == IDOK {
        crate::abrir(u, "");
    }
}

// ---------------------------------------------------------------------------------------------
// Guardar
// ---------------------------------------------------------------------------------------------

/// Guarda en el mismo archivo y, si esta incrustado, en todos los que lo contienen.
pub fn guardar() -> bool {
    terminar_texto();
    let Some((h, ruta, cambios, firmado, padres)) = con(|v| {
        let dentro: Vec<&Nivel> = v.pila.iter().rev().take_while(|n| n.origen.is_some()).collect();
        let firmado = v.firmado || dentro.iter().any(|n| n.firmado);
        let padres: Vec<motor::Padre> = dentro.iter().filter_map(|n| n.origen.map(|o| (n.ruta.clone(), n.clave.clone(), o))).collect();
        (v.hwnd, v.ruta.clone(), v.cambios, firmado, padres)
    }) else {
        return false;
    };
    let Some(ruta) = ruta else { return false };
    if !cambios {
        aviso(crate::i18n::tr("No hay cambios por guardar"));
        return true;
    }
    if obrar::es_comic(&ruta) {
        // Un comic no se puede escribir de vuelta: los cambios van a un PDF aparte.
        let Some(d) = elegir_destino("", "pdf") else { return false };
        operar(motor::Op::Copia(d));
        con(|v| v.cambios = false);
        return true;
    }
    if firmado {
        let t = crate::i18n::w("Este documento está firmado digitalmente. Si lo guardas con cambios, la firma deja de ser válida.\n\n¿Guardar igual? (Con «Guardar una copia» conservas el original.)");
        if unsafe { MessageBoxW(h, t, crate::i18n::w("Vantel PDF"), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) } != IDOK {
            return false;
        }
    }
    let (aviso_tx, aviso_rx) = std::sync::mpsc::channel();
    con(|v| {
        let _ = v.tx.send(Pedido::Guardar { ruta, padres, aviso: aviso_tx });
    });
    let r = aviso_rx.recv().unwrap_or_else(|_| Err(crate::i18n::tr("El motor de PDF no respondió").into()));
    let ok = r.is_ok();
    con(|v| {
        if ok {
            v.cambios = false;
        }
        avisar(v, match r {
            Ok(()) => crate::i18n::tr("Guardado").into(),
            Err(e) => format!("⚠ {e}"),
        });
    });
    pintar();
    ok
}

/// Con cambios sin guardar, pregunta antes de dejar el documento. false = quedarse.
pub fn permitir_salir() -> bool {
    terminar_texto();
    let Some((h, true)) = con(|v| (v.hwnd, v.cambios)) else { return true };
    let r = unsafe { MessageBoxW(h, crate::i18n::w("Este documento tiene cambios sin guardar. ¿Guardarlos?"), crate::i18n::w("Vantel PDF"), MB_YESNOCANCEL | MB_ICONQUESTION) };
    if r == IDYES {
        guardar()
    } else if r == IDNO {
        con(|v| v.cambios = false);
        true
    } else {
        con(|v| v.pasos.clear());
        false
    }
}

// ---------------------------------------------------------------------------------------------
// La pagina: enlaces y texto
// ---------------------------------------------------------------------------------------------

/// Donde se ve una pagina en la ventana.
pub fn rect_pagina(v: &Visor, pag: i32) -> Option<D2D_RECT_F> {
    let i = usize::try_from(pag).ok().filter(|i| *i < v.tams.len())?;
    let k = escala(v);
    let (pw, ph) = tam_girado(v, i);
    let (w, h) = (pw * k, ph * k);
    let y = area(v).top + posiciones_paginas(v).0[i] - v.scroll;
    let x = izquierda(v, i, ancho_total(v));
    Some(rect(x, y, x + w, y + h))
}

/// Pagina bajo un punto de la ventana y posicion en ella (0..1, sin el giro de la vista).
pub fn en_pagina(v: &Visor, x: f32, y: f32) -> Option<(i32, f32, f32)> {
    if !matches!(v.estado, Estado::Listo) {
        return None;
    }
    let (a, k) = (area(v), escala(v));
    let (tops, _) = posiciones_paginas(v);
    let total_w = ancho_total(v);
    for (i, t) in tops.iter().enumerate() {
        let (pw, ph) = tam_girado(v, i);
        let (w, h) = (pw * k, ph * k);
        let y0 = a.top + t - v.scroll;
        let x0 = izquierda(v, i, total_w);
        let (p, q) = ((x - x0) / w, (y - y0) / h);
        if (0.0..1.0).contains(&p) && (0.0..1.0).contains(&q) {
            let (p, q) = match v.giro {
                1 => (q, 1.0 - p),
                2 => (1.0 - p, 1.0 - q),
                3 => (1.0 - q, p),
                _ => (p, q),
            };
            return Some((i as i32, p, q));
        }
    }
    None
}

pub fn enlace_en(v: &Visor, x: f32, y: f32) -> Option<Destino> {
    let (pag, p, q) = en_pagina(v, x, y)?;
    v.enlaces.get(&pag)?.iter().find(|(r, _)| p >= r[0] && p <= r[2] && q >= r[1] && q <= r[3]).map(|e| e.1.clone())
}

/// Clic (sin arrastrar) en una pagina.
pub fn clic_pagina(x: f32, y: f32) {
    if con(|v| v.editando).unwrap_or(false) {
        if let Some((pag, p, q)) = con(|v| en_pagina(v, x, y)).flatten() {
            con(|v| v.tx.send(Pedido::Operar(motor::Op::TextoEn { pag, x: p, y: q })));
        }
    } else if let Some(d) = con(|v| enlace_en(v, x, y)).flatten() {
        ir(d);
    } else {
        leer::clic(x, y);
    }
}

pub fn alternar_edicion() {
    terminar_texto();
    let si = con(|v| {
        v.elegido = None;
        v.editando = !v.editando && matches!(v.estado, Estado::Listo);
        v.editando
    })
    .unwrap_or(false);
    if si {
        aviso(crate::i18n::tr("Clic en un texto para cambiarlo, o en un lugar vacío para escribir. Lo que agregas se puede arrastrar."));
    } else {
        pintar();
    }
}

pub fn empezar_texto(pag: i32, x: f32, y: f32, hay: TextoEn) {
    con(|v| {
        if !v.editando {
            return;
        }
        // El cursor queda donde se hizo clic (Ctrl+A elige todo; doble clic, una palabra).
        let n = hay.texto.chars().count();
        let ancho = (hay.rect[2] - hay.rect[0]).max(0.0001);
        v.campo = Campo::con(&hay.texto);
        v.campo.cursor = (((x - hay.rect[0]) / ancho).clamp(0.0, 1.0) * n as f32).round() as usize;
        v.campo.ancla = None;
        v.foco = Foco::Texto;
        v.cursor_vis = true;
        v.edicion = Some(Edicion { pag, x, y, hay, atras: Vec::new(), adelante: Vec::new(), uso: Uso::Texto });
    });
}

/// El texto del cuadro cambio: se recuerda como estaba.
pub fn anotar_texto(v: &mut Visor, antes: Campo) {
    if let Some(e) = v.edicion.as_mut() {
        if antes.texto != v.campo.texto {
            e.atras.push(antes);
            e.adelante.clear();
            if e.atras.len() > 1000 {
                e.atras.remove(0);
            }
        }
    }
}

/// Deshace o rehace: dentro del cuadro, lo escrito; si no, el ultimo cambio del documento.
pub fn deshacer(adelante: bool) {
    let en_cuadro = con(|v| {
        let Some(e) = v.edicion.as_mut() else { return false };
        let (de, a) = if adelante { (&mut e.adelante, &mut e.atras) } else { (&mut e.atras, &mut e.adelante) };
        if let Some(c) = de.pop() {
            a.push(std::mem::replace(&mut v.campo, c));
        }
        v.cursor_vis = true;
        true
    })
    .unwrap_or(false);
    if !en_cuadro {
        con(|v| v.elegido = None);
        con(|v| v.tx.send(Pedido::Operar(if adelante { motor::Op::Rehacer } else { motor::Op::Deshacer })));
    }
    pintar();
}

/// Letra del cuadro de texto.
fn letra_cuadro(v: &Visor) -> Option<IDWriteTextFormat> {
    let f = &crate::tema::letra(&v.cfg.barra.estilo, &v.cfg.barra.fuente);
    render::text_format(&v.gpu.dwrite, f, 13.0 * v.dpi, false).ok()
}

/// Posicion del texto que hay bajo la x del mouse.
fn posicion_en_cuadro(v: &Visor, x: f32) -> Option<usize> {
    let (r, f) = (v.caja_texto?, letra_cuadro(v)?);
    let medir = |s: &str| render::medir(&v.gpu.dwrite, &f, s);
    // El mismo corrimiento con que se dibuja cuando el texto no cabe.
    let corr = (medir(&v.campo.antes_cursor()) - (r.right - r.left - 12.0 * v.dpi)).max(0.0);
    let x = x - r.left - 6.0 * v.dpi + corr;
    let n = v.campo.texto.chars().count();
    let mut previo = 0.0;
    for i in 1..=n {
        let w = medir(&v.campo.hasta(i));
        if x < (previo + w) / 2.0 {
            return Some(i - 1);
        }
        previo = w;
    }
    Some(n)
}

/// Boton apretado en el cuadro: pone el cursor (doble clic: elige la palabra).
pub fn apretar_cuadro(x: f32, doble: bool, extender: bool) {
    con(|v| {
        let Some(i) = posicion_en_cuadro(v, x) else { return };
        if doble {
            v.campo.elegir_palabra(i);
        } else {
            v.campo.ancla = if extender { v.campo.ancla.or(Some(v.campo.cursor)) } else { Some(i) };
            v.campo.cursor = i;
        }
        v.eligiendo = !doble;
        v.cursor_vis = true;
    });
}

/// Arrastrando con el boton apretado: elige desde donde se apreto hasta aqui.
pub fn arrastrar_cuadro(x: f32) {
    con(|v| {
        if let Some(i) = posicion_en_cuadro(v, x) {
            v.campo.cursor = i;
        }
    });
}

/// Aplica lo que se estaba escribiendo en la pagina.
pub fn terminar_texto() {
    con(|v| {
        let Some(e) = v.edicion.take() else { return };
        v.foco = Foco::Doc;
        let texto = v.campo.texto.clone();
        if leer::aceptar(v, &e, texto.clone()) {
            return;
        }
        if texto == e.hay.texto || (e.hay.objeto.is_none() && texto.trim().is_empty()) {
            return;
        }
        v.cambios = true;
        let _ = v.tx.send(Pedido::Operar(motor::Op::PonerTexto { pag: e.pag, objeto: e.hay.objeto, texto, x: e.x, y: e.y }));
    });
}

pub fn cancelar_texto() {
    con(|v| {
        v.edicion = None;
        v.foco = Foco::Doc;
    });
}

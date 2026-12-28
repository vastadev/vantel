//! Acciones de la barra de herramientas y sus menus (Nuevo, Ordenar, Vista, Mas opciones), las
//! subcarpetas de la ruta, "Abrir con" y el menu completo de Windows ("Mostrar mas opciones").

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use windows::core::{Interface, HSTRING, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::*;

/// Muestra un menu y devuelve el id elegido (0 = nada).
unsafe fn mostrar(m: HMENU, x: i32, y: i32) -> usize {
    let Some(h) = con(|e| e.hwnd) else { return 0 };
    let r = BOOL(crate::menu::seguir_con(m, x, y, h, &[], false) as i32);
    let _ = DestroyMenu(m);
    r.0 as usize
}

fn item(m: HMENU, id: usize, t: &str, activo: bool, marcado: bool) {
    let mut f = MF_STRING;
    if !activo {
        f |= MF_GRAYED;
    }
    if marcado {
        f |= MF_CHECKED;
    }
    unsafe {
        let _ = AppendMenuW(m, f, id, &HSTRING::from(t));
    }
}

fn sep(m: HMENU) {
    unsafe {
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

/// Esquina de abajo a la izquierda de una zona, en pantalla (para abrir su menu ahi).
fn bajo(z: &Zona) -> (i32, i32) {
    con(|e| {
        let r = e.zonas.iter().find(|x| &x.0 == z).map(|x| x.1).unwrap_or_default();
        let mut pt = POINT { x: r.left as i32, y: r.bottom as i32 + 2 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(e.hwnd, &mut pt);
        }
        (pt.x, pt.y)
    })
    .unwrap_or((0, 0))
}

pub(super) fn accion(id: u8) {
    let (hwnd, dir, mut sel) = seleccion_actual();
    if papelera::mirando() && matches!(id, 5 | 7 | 42..=45) {
        return avisar(crate::i18n::tr("Está en la papelera: restáuralo primero."), false);
    }
    if dentro::mirando(&dir) {
        match id {
            1 | 41 => return copiar(false),
            // Un ZIP si se puede cambiar.
            3 | 6 | 46 if dentro::se_edita(&dir) => {}
            0 | 3 | 4 | 6 | 42 | 43 | 44 | 46 => return avisar(ops::solo_mirar(), true),
            // Compartir, propiedades y hash trabajan con una copia.
            5 | 7 | 45 if !sel.is_empty() => match ops::listos(hwnd, &sel) {
                Some(v) => sel = v,
                None => return,
            },
            _ => {}
        }
    }
    match id {
        0 => menu_nuevo(),
        1 => copiar(true),
        2 => copiar(false),
        3 => pegar(),
        4 => empezar_renombrar(),
        5 => {
            if !sel.is_empty() && !invocar_verbo(hwnd, &sel, "Windows.ModernShare") {
                avisar(crate::i18n::tr("Windows no ofrece compartir para esto."), true);
            }
        }
        6 => borrar(false),
        7 => ops::propiedades(hwnd, sel.first().unwrap_or(&dir)),
        8 => menu_mas(),
        10 => menu_ordenar(),
        11 => menu_vista(),
        12 => alternar_doble(),
        13 => alternar_detalles(),
        20 => {
            let t = if sel.is_empty() { dir.display().to_string() } else { sel.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n") };
            ops::texto_poner(&t);
            avisar(crate::i18n::tr("Ruta copiada"), false);
        }
        21 => terminal(&dir),
        22 => super::ventana::menu_comandos(),
        30 => {
            let r = con(|e| e.det.as_ref().and_then(|d| d.item.as_ref()).filter(|it| !it.dir).map(|it| it.ruta.clone())).flatten();
            if let Some(r) = r {
                // Se calcula en el panel y ademas se abre la ventanita con los valores copiables.
                con(|e| e.hashes = Some((r.clone(), None)));
                super::detalles::calcular(hwnd, r.clone());
                ops::ventana_hash(&r);
                pintar();
            }
        }
        // Barra que aparece al elegir varios.
        40 => copiar(false),
        41 => copiar(true),
        42 => empezar_renombrar(),
        43 => {
            ops::dialogo_convertir(&dir, &sel);
        }
        44 => {
            ops::dialogo_comprimir(&dir, &sel);
        }
        45 => accion(5),
        46 => borrar(false),
        47 => ninguno(),
        50 => {
            ops::PAUSA.fetch_xor(true, Ordering::Relaxed);
            pintar();
        }
        31..=33 => {
            let v = con(|e| e.hashes.as_ref().and_then(|h| h.1.as_ref()).and_then(|v| v.get((id - 31) as usize).cloned())).flatten();
            if let Some((alg, val)) = v {
                ops::texto_poner(&val);
                avisar(crate::i18n::fmt("{} copiado", &[&alg]), false);
            }
        }
        _ => {}
    }
}

pub(super) fn alternar_detalles() {
    con(|e| {
        e.cfg.explorador.detalles = !e.cfg.explorador.detalles;
        e.det = None;
        for lado in 0..2 {
            if lado == 0 || e.derecha.is_some() {
                limitar_scroll(e, lado);
            }
        }
    });
    guardar_preferencias();
    pintar();
}

/// Terminal con permisos de administrador (Windows pide confirmarlo).
pub(super) fn terminal_admin(dir: &Path) {
    if vistas::es_virtual(dir) || dentro::mirando(dir) {
        return;
    }
    let d = dir.display().to_string();
    // Con la barra final, la comilla de cierre quedaria escapada.
    let d = if d.ends_with('\\') { format!("{d}.") } else { d };
    unsafe {
        use windows::core::w;
        use windows::Win32::UI::Shell::ShellExecuteW;
        let r = ShellExecuteW(None, w!("runas"), w!("wt.exe"), &HSTRING::from(format!("-d \"{d}\"")), None, SW_SHOWNORMAL);
        // 2 y 3: no esta instalado. Otro error es que la persona dijo que no.
        if matches!(r.0 as usize, 2 | 3) {
            let orden = format!("-NoExit -Command \"Set-Location -LiteralPath '{}'\"", d.replace('\'', "''"));
            ShellExecuteW(None, w!("runas"), w!("powershell.exe"), &HSTRING::from(orden), None, SW_SHOWNORMAL);
        }
    }
}

fn terminal(dir: &Path) {
    if vistas::es_virtual(dir) || dentro::mirando(dir) {
        return;
    }
    let d = dir.display().to_string();
    let ok = std::process::Command::new("wt.exe").args(["-d", &d]).spawn().is_ok();
    if !ok {
        let _ = std::process::Command::new("powershell.exe").current_dir(dir).spawn();
    }
}

// ---------------------------------------------------------------------------------------------
// Nuevo
// ---------------------------------------------------------------------------------------------

/// Un tipo que Windows sabe crear vacio (lo registran los programas en "ShellNew").
#[derive(Clone)]
struct Plantilla {
    ext: String,
    nombre: String,
    contenido: Vec<u8>,
}

fn plantillas() -> &'static Vec<Plantilla> {
    static P: std::sync::OnceLock<Vec<Plantilla>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let mut v = Vec::new();
        for ext in [".docx", ".xlsx", ".pptx", ".odt", ".ods", ".odp", ".rtf", ".md", ".bmp", ".zip", ".psd", ".accdb", ".pub", ".vsdx"] {
            if let Some(p) = plantilla(ext) {
                v.push(p);
            }
        }
        v
    })
}

fn reg_leer(sub: &str, valor: &str) -> Option<(u32, Vec<u8>)> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut tipo = REG_VALUE_TYPE(0);
        let mut tam = 0u32;
        let s = HSTRING::from(sub);
        let v = HSTRING::from(valor);
        let pv = if valor.is_empty() { PCWSTR::null() } else { PCWSTR(v.as_ptr()) };
        if RegGetValueW(HKEY_CLASSES_ROOT, &s, pv, RRF_RT_ANY, Some(&mut tipo), None, Some(&mut tam)).is_err() {
            return None;
        }
        let mut buf = vec![0u8; tam as usize];
        if RegGetValueW(HKEY_CLASSES_ROOT, &s, pv, RRF_RT_ANY, Some(&mut tipo), Some(buf.as_mut_ptr() as *mut _), Some(&mut tam)).is_err() {
            return None;
        }
        buf.truncate(tam as usize);
        Some((tipo.0, buf))
    }
}

fn texto_reg(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&w)
}

fn existe_clave(sub: &str) -> bool {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut k = HKEY::default();
        let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, &HSTRING::from(sub), 0, KEY_READ, &mut k).is_ok();
        if ok {
            let _ = RegCloseKey(k);
        }
        ok
    }
}

fn plantilla(ext: &str) -> Option<Plantilla> {
    let progid = reg_leer(ext, "").map(|(_, b)| texto_reg(&b)).unwrap_or_default();
    let mut sub = format!("{ext}\\ShellNew");
    if !existe_clave(&sub) {
        sub = format!("{ext}\\{progid}\\ShellNew");
        if progid.is_empty() || !existe_clave(&sub) {
            return None;
        }
    }
    let mut contenido = Vec::new();
    if let Some((_, b)) = reg_leer(&sub, "FileName") {
        let n = texto_reg(&b);
        let p = PathBuf::from(&n);
        let candidatas = [p.clone(), PathBuf::from(std::env::var("WINDIR").unwrap_or("C:\\Windows".into())).join("ShellNew").join(&n)];
        if let Some(c) = candidatas.iter().find(|c| c.is_absolute() && c.is_file()) {
            contenido = std::fs::read(c).unwrap_or_default();
        }
    } else if let Some((tipo, b)) = reg_leer(&sub, "Data") {
        contenido = if tipo == 1 { texto_reg(&b).into_bytes() } else { b };
    }
    // Nombre amigable del tipo ("Documento de Microsoft Word").
    let nombre = if datos::tipos_propios() { datos::tipo_de(ext.trim_start_matches('.')) } else { unsafe {
        let mut buf = vec![0u16; 260];
        let mut n = buf.len() as u32;
        if AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_FRIENDLYDOCNAME, &HSTRING::from(ext), None, PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
            String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize])
        } else {
            ext.trim_start_matches('.').to_uppercase()
        }
    } };
    Some(Plantilla { ext: ext.trim_start_matches('.').to_string(), nombre, contenido })
}

fn menu_nuevo() {
    let (x, y) = bajo(&Zona::Herr(0));
    let tr = crate::i18n::tr;
    let lista = plantillas();
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        item(m, 1, tr("Carpeta\tCtrl+Shift+N"), true, false);
        sep(m);
        item(m, 2, tr("Documento de texto"), true, false);
        for (k, p) in lista.iter().enumerate() {
            item(m, 10 + k, &p.nombre, true, false);
        }
        mostrar(m, x, y)
    };
    match id {
        0 => {}
        1 => crear_carpeta(),
        2 => crear_archivo(tr("Documento de texto"), "txt", &[]),
        k => {
            if let Some(p) = lista.get(k - 10) {
                crear_archivo(&p.nombre, &p.ext, &p.contenido);
            }
        }
    }
}

/// Crea "Nuevo <tipo>.ext" (sin pisar nada) y abre el cambio de nombre.
fn crear_archivo(tipo: &str, ext: &str, contenido: &[u8]) {
    let (_, dir, _) = seleccion_actual();
    if vistas::es_virtual(&dir) || dentro::mirando(&dir) {
        avisar(crate::i18n::tr("Aquí no se pueden crear archivos."), true);
        return;
    }
    let base = crate::i18n::fmt("Nuevo {}", &[&tipo]);
    let mut n = 1;
    let ruta = loop {
        let nombre = if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") };
        let r = dir.join(&nombre);
        if !r.exists() {
            break r;
        }
        n += 1;
    };
    match std::fs::write(&ruta, contenido) {
        Ok(()) => {
            let nombre = datos::nombre_de(&ruta);
            con(|e| e.pest().reseleccionar = vec![nombre.clone()]);
            cargar_actual(false);
            con(|e| {
                e.campo = Campo::con(&nombre);
                e.foco = Foco::Renombrar(ruta);
            });
        }
        Err(err) => avisar(crate::i18n::fmt("No se pudo crear: {}", &[&err]), true),
    }
}

// ---------------------------------------------------------------------------------------------
// Ordenar, Vista y Mas
// ---------------------------------------------------------------------------------------------

fn menu_ordenar() {
    let (x, y) = bajo(&Zona::Herr(10));
    let tr = crate::i18n::tr;
    let Some((col, asc, primero)) = con(|e| (e.col, e.asc, e.cfg.explorador.carpetas_primero)) else { return };
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (k, (c, n)) in [(Columna::Nombre, tr("Nombre")), (Columna::Fecha, tr("Fecha de modificación")), (Columna::Tipo, tr("Tipo")), (Columna::Tam, tr("Tamaño"))].iter().enumerate() {
            item(m, 1 + k, n, true, col == *c);
        }
        sep(m);
        item(m, 5, tr("Ascendente"), true, asc);
        item(m, 6, tr("Descendente"), true, !asc);
        sep(m);
        item(m, 7, tr("Carpetas primero"), true, primero);
        if let Ok(sub) = CreatePopupMenu() {
            let ahora = GRUPO.with(|g| g.get());
            for (k, (por, _, n)) in grupos::TODOS.iter().enumerate() {
                item(sub, 20 + k, tr(n), true, *por == ahora);
            }
            let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Agrupar por")));
        }
        mostrar(m, x, y)
    };
    con(|e| match id {
        1 => e.col = Columna::Nombre,
        2 => e.col = Columna::Fecha,
        3 => e.col = Columna::Tipo,
        4 => e.col = Columna::Tam,
        5 => e.asc = true,
        6 => e.asc = false,
        7 => e.cfg.explorador.carpetas_primero = !e.cfg.explorador.carpetas_primero,
        20.. => {
            if let Some(g) = grupos::TODOS.get(id - 20) {
                GRUPO.with(|x| x.set(g.0));
                e.cfg.explorador.agrupar = g.1.into();
            }
        }
        _ => {}
    });
    if id != 0 {
        reordenar();
        guardar_preferencias();
    }
}

/// Tamanos de la vista de iconos que ofrece el menu.
const TAMANOS: [f32; 4] = [48.0, 80.0, 128.0, 200.0];

fn menu_vista() {
    let (x, y) = bajo(&Zona::Herr(11));
    let tr = crate::i18n::tr;
    let (cols, col_det, git_, comprobar) = con(|e| (e.cfg.explorador.columnas, e.cfg.explorador.col_detalles, e.cfg.explorador.git, e.cfg.explorador.comprobar)).unwrap_or_default();
    let Some((iconos_, tam, dens, ocultos, ext, det, doble)) = con(|e| (e.iconos_grandes(), tam_icono(e), e.cfg.explorador.densidad.clone(), e.cfg.explorador.ocultos, e.cfg.explorador.extensiones, e.cfg.explorador.detalles, e.derecha.is_some())) else { return };
    let cerca = |t: f32| iconos_ && TAMANOS.iter().map(|x| (x - tam).abs()).fold(f32::MAX, f32::min) == (t - tam).abs();
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        item(m, 1, tr("Detalles\tCtrl+Shift+2"), true, !iconos_ && !cols);
        item(m, 14, tr("Columnas\tCtrl+Shift+3"), !doble, !iconos_ && cols);
        for (k, n) in [tr("Íconos pequeños"), tr("Íconos medianos\tCtrl+Shift+6"), tr("Íconos grandes"), tr("Íconos muy grandes")].iter().enumerate() {
            item(m, 2 + k, n, true, cerca(TAMANOS[k]));
        }
        sep(m);
        item(m, 6, tr("Compacta"), !iconos_, dens == "compacta");
        item(m, 7, tr("Normal"), !iconos_, dens == "normal");
        item(m, 8, tr("Cómoda"), !iconos_, dens == "comoda");
        sep(m);
        item(m, 9, tr("Archivos ocultos"), true, ocultos);
        item(m, 10, tr("Extensiones de archivo"), true, ext);
        item(m, 15, tr("Columna con medidas y duración"), !iconos_, col_det);
        item(m, 16, tr("Estado de Git (necesita Git instalado)"), true, git_);
        item(m, 17, tr("Comprobar cada copia contra su original"), true, comprobar);
        sep(m);
        item(m, 11, tr("Panel de detalles\tAlt+P"), true, det);
        item(m, 12, tr("Doble panel\tCtrl+Shift+U"), true, doble);
        sep(m);
        item(m, 13, tr("Zoom: Ctrl + rueda del mouse"), false, false);
        mostrar(m, x, y)
    };
    match id {
        1 => {
            con(|e| e.cfg.explorador.columnas = false);
            poner_vista(false, None)
        }
        14 => ver_columnas(),
        15..=17 => {
            con(|e| {
                let x = &mut e.cfg.explorador;
                let b = [&mut x.col_detalles, &mut x.git, &mut x.comprobar];
                *b.into_iter().nth(id - 15).unwrap() ^= true;
            });
            guardar_preferencias();
            cargar_visibles(true);
        }
        2..=5 => poner_vista(true, Some(TAMANOS[id - 2])),
        6..=8 => {
            con(|e| e.cfg.explorador.densidad = ["compacta", "normal", "comoda"][id - 6].to_string());
            guardar_preferencias();
            pintar();
        }
        9 => {
            con(|e| e.cfg.explorador.ocultos = !e.cfg.explorador.ocultos);
            reordenar();
            guardar_preferencias();
        }
        10 => {
            con(|e| e.cfg.explorador.extensiones = !e.cfg.explorador.extensiones);
            guardar_preferencias();
            pintar();
        }
        11 => alternar_detalles(),
        12 => alternar_doble(),
        _ => {}
    }
}

pub(super) fn ver_columnas() {
    con(|e| e.cfg.explorador.columnas = true);
    poner_vista(false, None);
}

/// Clic derecho en la barra: que botones se ven.
pub(super) fn menu_barra(x: i32, y: i32) {
    const BOTONES: [(u8, &str); 9] = [(1, "Cortar"), (2, "Copiar"), (3, "Pegar"), (4, "Cambiar nombre"), (5, "Compartir"), (6, "Eliminar"), (7, "Propiedades"), (12, "Doble panel"), (13, "Panel de detalles")];
    let sin = con(|e| e.cfg.explorador.barra_sin.clone()).unwrap_or_default();
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (id, n) in BOTONES {
            item(m, id as usize, crate::i18n::tr(n), true, !sin.contains(&id));
        }
        mostrar(m, x, y) as u8
    };
    if id != 0 {
        con(|e| {
            let s = &mut e.cfg.explorador.barra_sin;
            match s.iter().position(|x| *x == id) {
                Some(i) => {
                    s.remove(i);
                }
                None => s.push(id),
            }
        });
        guardar_preferencias();
        pintar();
    }
}

/// Clic derecho en una pestana.
pub(super) fn menu_pestana(x: i32, y: i32, i: usize) {
    let tr = crate::i18n::tr;
    let Some((fija, varias, ruta)) = con(|e| e.pestanas.get(i).map(|p| (p.fija, e.pestanas.len() > 1, p.ruta().to_path_buf()))).flatten() else { return };
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        item(m, 1, if fija { tr("Soltar la pestaña") } else { tr("Fijar la pestaña") }, true, false);
        item(m, 2, tr("Duplicar la pestaña"), true, false);
        item(m, 3, tr("Pasar a otra ventana"), varias, false);
        sep(m);
        item(m, 4, tr("Cerrar pestaña\tCtrl+W"), !fija, false);
        item(m, 5, tr("Cerrar las demás pestañas"), varias, false);
        item(m, 6, tr("Reabrir la pestaña cerrada\tCtrl+Shift+T"), true, false);
        mostrar(m, x, y)
    };
    match id {
        1 => extras::fijar(i),
        2 => nueva_pestana(ruta, true),
        3 => sacar_pestana(i),
        4 => cerrar_pestana(i),
        5 => {
            con(|e| e.activa = i.min(e.pestanas.len() - 1));
            cerrar_otras();
        }
        6 => reabrir_pestana(),
        _ => {}
    }
}

/// Cambia entre detalles e iconos (y su tamano), manteniendo a la vista lo que tiene el foco.
pub(super) fn poner_vista(iconos_: bool, tam: Option<f32>) {
    con(|e| {
        e.cfg.explorador.iconos = iconos_;
        if let Some(t) = tam {
            e.cfg.explorador.tam_icono = t.clamp(40.0, 256.0);
        }
        for lado in 0..2 {
            if lado == 0 || e.derecha.is_some() {
                limitar_scroll(e, lado);
                asegurar_visible(e, lado);
            }
        }
    });
    guardar_preferencias();
    pintar();
}

/// Ctrl + rueda: agranda o achica; por debajo del tamano mas chico vuelve a detalles.
pub(super) fn zoom(pasos: f32) {
    let Some((iconos_, tam)) = con(|e| (e.iconos_grandes(), tam_icono(e))) else { return };
    if !iconos_ {
        if pasos > 0.0 {
            poner_vista(true, Some(48.0));
        }
        return;
    }
    let nuevo = tam * 1.12f32.powf(pasos);
    if nuevo < 40.0 {
        poner_vista(false, None);
    } else {
        poner_vista(true, Some(nuevo.min(256.0)));
    }
}

pub(super) fn ninguno() {
    con(|e| e.pest().sel.clear());
    pintar();
}

pub(super) fn invertir() {
    con(|e| {
        let p = e.pest();
        let nueva: HashSet<usize> = p.vista.iter().copied().filter(|i| !p.sel.contains(i)).collect();
        p.sel = nueva;
    });
    pintar();
}

/// Marca todo lo que tiene la misma extension que lo elegido (o todas las carpetas).
pub(super) fn mismo_tipo() {
    con(|e| {
        let p = e.pest();
        let tipos: HashSet<(bool, String)> = p.sel.iter().filter_map(|i| p.items.get(*i)).map(|x| (x.dir, x.ext.clone())).collect();
        let nueva: HashSet<usize> = p.vista.iter().copied().filter(|i| p.items.get(*i).map(|x| tipos.contains(&(x.dir, x.ext.clone()))).unwrap_or(false)).collect();
        p.sel = nueva;
    });
    pintar();
}

fn menu_mas() {
    let (x, y) = bajo(&Zona::Herr(8));
    let tr = crate::i18n::tr;
    let Some((hay_sel, virtual_)) = con(|e| (!e.pest_ref().sel.is_empty(), vistas::es_virtual(e.pest_ref().ruta()))) else { return };
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        item(m, 13, tr("Deshacer\tCtrl+Z"), super::historial::hay_deshacer(), false);
        item(m, 14, tr("Rehacer\tCtrl+Y"), super::historial::hay_rehacer(), false);
        sep(m);
        item(m, 1, tr("Seleccionar todo\tCtrl+A"), true, false);
        item(m, 2, tr("No seleccionar ninguno"), hay_sel, false);
        item(m, 3, tr("Invertir selección"), true, false);
        item(m, 4, tr("Seleccionar el mismo tipo"), hay_sel, false);
        sep(m);
        item(m, 5, tr("Duplicar\tCtrl+D"), hay_sel, false);
        item(m, 6, tr("Comprimir en ZIP"), hay_sel, false);
        item(m, 15, tr("Comprimir…"), hay_sel && !virtual_, false);
        item(m, 7, tr("Renombrar varios…"), hay_sel, false);
        if let Ok(sub) = CreatePopupMenu() {
            item(sub, 16, tr("Por tipo (Imágenes, Documentos, Música…)"), true, false);
            item(sub, 17, tr("Por mes (2026-12, 2026-11…)"), true, false);
            let _ = AppendMenuW(m, if virtual_ { MF_POPUP | MF_GRAYED } else { MF_POPUP }, sub.0 as usize, &HSTRING::from(tr("Ordenar esta carpeta en subcarpetas")));
        }
        item(m, 18, tr("Comparar los dos paneles"), true, false);
        sep(m);
        item(m, 8, tr("Copiar ruta"), true, false);
        item(m, 9, tr("Abrir una terminal aquí"), !virtual_, false);
        item(m, 10, tr("Abrir en el Explorador de Windows"), !virtual_, false);
        sep(m);
        item(m, 11, tr("Ajustes del explorador"), true, false);
        item(m, 12, tr("Cerrar ventana"), true, false);
        mostrar(m, x, y)
    };
    let (hwnd, dir, sel) = seleccion_actual();
    match id {
        13 => super::deshacer_rehacer(true),
        14 => super::deshacer_rehacer(false),
        1 => seleccionar_todo(),
        2 => ninguno(),
        3 => invertir(),
        4 => mismo_tipo(),
        5 => ops::lanzar(hwnd, ops::Tipo::Duplicar, sel, None),
        6 => {
            if comprimir::comprimir(hwnd, sel, dir) {
                avisar(crate::i18n::tr("Comprimiendo…"), false);
            }
        }
        15 => {
            ops::dialogo_comprimir(&dir, &sel);
        }
        7 => empezar_renombrar(),
        16 | 17 => extras::ordenar(id == 17),
        18 => extras::comparar(),
        8 => accion(20),
        9 => terminal(&dir),
        10 => {
            crate::asociaciones::permitir_explorador_windows();
            crate::abrir("explorer.exe", &format!("\"{}\"", dir.display()))
        }
        11 => {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--configurar").spawn();
            }
        }
        12 => unsafe {
            super::devolver_foco();
            let _ = DestroyWindow(hwnd);
        },
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Ruta: subcarpetas
// ---------------------------------------------------------------------------------------------

pub(super) fn menu_subcarpetas(ruta: PathBuf) {
    let (x, y) = bajo(&Zona::Chevron(ruta.clone()));
    let actual = con(|e| e.pest_ref().ruta().to_path_buf()).unwrap_or_default();
    let mut subs: Vec<PathBuf> = std::fs::read_dir(&ruta)
        .map(|rd| {
            rd.flatten()
                .filter(|x| x.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .filter(|x| {
                    use std::os::windows::fs::MetadataExt;
                    x.metadata().map(|m| m.file_attributes() & 0x6 == 0).unwrap_or(true)
                })
                .map(|x| x.path())
                .collect()
        })
        .unwrap_or_default();
    subs.sort_by_key(|p| datos::nombre_de(p).to_lowercase());
    subs.truncate(80);
    if subs.is_empty() {
        avisar(crate::i18n::tr("No tiene subcarpetas."), false);
        return;
    }
    let id = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (k, s) in subs.iter().enumerate() {
            let marcado = actual.starts_with(s);
            item(m, 1 + k, &datos::nombre_de(s).replace('&', "&&"), true, marcado);
        }
        mostrar(m, x, y)
    };
    if id > 0 {
        if let Some(s) = subs.get(id - 1) {
            ir(s.clone());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Abrir con
// ---------------------------------------------------------------------------------------------

thread_local! {
    static MANEJADORES: RefCell<Vec<IAssocHandler>> = const { RefCell::new(Vec::new()) };
}

/// Agrega al menu el submenu "Abrir con" (ids 100..=199) para la extension dada.
pub(super) fn submenu_abrir_con(m: HMENU, ext: &str) {
    let tr = crate::i18n::tr;
    let mut lista = Vec::new();
    unsafe {
        let Ok(sub) = CreatePopupMenu() else { return };
        // Vantel primero: no depende de que este registrado en Windows.
        let e = ext.to_lowercase();
        let propia = if crate::asociaciones::PDF.contains(&e.as_str()) {
            Some((191, "Vantel PDF"))
        } else if crate::asociaciones::TEXTO.contains(&e.as_str()) {
            Some((190, "Vantel Notas"))
        } else if crate::asociaciones::VIDEO.contains(&e.as_str()) {
            Some((192, "Vantel Video"))
        } else if crate::asociaciones::MUSICA.contains(&e.as_str()) {
            Some((193, "Vantel Música"))
        } else if crate::asociaciones::TORRENT.contains(&e.as_str()) {
            Some((194, "Vantel Descargas"))
        } else {
            None
        };
        // Las que la persona no tiene instaladas o desactivo no se ofrecen.
        let ofrece = |n: &str| crate::modulos::LISTA.iter().any(|m| m.nombre == n && matches!(m.clase, crate::modulos::Clase::App(b, _) if crate::modulos::activa(b)));
        let propia = propia.filter(|p| ofrece(p.1));
        if let Some((id, n)) = propia {
            item(sub, id, n, true, false);
        }
        if let Ok(en) = SHAssocEnumHandlers(&HSTRING::from(format!(".{ext}")), ASSOC_FILTER_RECOMMENDED) {
            loop {
                let mut h: [Option<IAssocHandler>; 1] = [None];
                let mut n = 0u32;
                if en.Next(&mut h, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(h) = h[0].take() else { break };
                if let Ok(nombre) = h.GetUIName() {
                    let s = nombre.to_string().unwrap_or_default();
                    windows::Win32::System::Com::CoTaskMemFree(Some(nombre.0 as _));
                    if !s.is_empty() && lista.len() < 40 && !s.starts_with("Vantel") {
                        item(sub, 100 + lista.len(), &s.replace('&', "&&"), true, false);
                        lista.push(h);
                    }
                }
            }
        }
        if !lista.is_empty() || propia.is_some() {
            sep(sub);
        }
        if propia.map(|p| p.0) != Some(190) && ofrece("Vantel Notas") {
            item(sub, 198, tr("Vantel Notas (como texto)"), true, false);
            sep(sub);
        }
        // Que el doble clic lo abra siempre con Vantel.
        if let Some((_, n)) = propia.filter(|_| crate::asociaciones::app_que_abre(&e).is_none()) {
            item(sub, 197, &crate::i18n::fmt("Usar siempre {}…", &[&n]), true, false);
        }
        item(sub, 199, tr("Elegir otra aplicación…"), true, false);
        let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Abrir con")));
    }
    MANEJADORES.with(|v| *v.borrow_mut() = lista);
}

/// Atiende un id del submenu "Abrir con".
pub(super) fn abrir_con(id: usize, ruta: &Path) {
    let hwnd = con(|e| e.hwnd).unwrap_or_default();
    if id == 197 {
        let ext = ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        std::thread::spawn(move || unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            crate::asociaciones::elegir_predeterminada(&ext);
        });
        return;
    }
    if (190..=198).contains(&id) {
        let modo = match id {
            191 => "--pdf",
            192 => "--video",
            193 => "--musica",
            194 => "--descargas",
            _ => "--notas",
        };
        {
            if std::process::Command::new(crate::asociaciones::exe_para(modo)).arg(modo).arg(ruta).spawn().is_ok() {
                super::biblioteca::registrar(ruta);
                return;
            }
        }
        avisar(crate::i18n::tr("No se pudo abrir con esa aplicación."), true);
        return;
    }
    if id == 199 {
        let r = HSTRING::from(ruta.as_os_str());
        let info = OPENASINFO { pcszFile: PCWSTR(r.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION };
        unsafe {
            let _ = SHOpenWithDialog(hwnd, &info);
        }
        return;
    }
    let h = MANEJADORES.with(|v| v.borrow().get(id - 100).cloned());
    if let Some(h) = h {
        unsafe {
            let item: Result<IShellItem, _> = SHCreateItemFromParsingName(&HSTRING::from(ruta.as_os_str()), None);
            if let Ok(item) = item {
                if let Ok(datos) = item.BindToHandler::<_, windows::Win32::System::Com::IDataObject>(None, &BHID_DataObject) {
                    if h.Invoke(&datos).is_ok() {
                        super::biblioteca::registrar(ruta);
                        return;
                    }
                }
            }
        }
        avisar(crate::i18n::tr("No se pudo abrir con esa aplicación."), true);
    }
}

// ---------------------------------------------------------------------------------------------
// Menu de Windows
// ---------------------------------------------------------------------------------------------

thread_local! {
    /// Menu de Windows abierto (algunos submenus, como "Enviar a", se dibujan con sus mensajes).
    pub(super) static MENU_SHELL: RefCell<Option<IContextMenu2>> = const { RefCell::new(None) };
}

/// IContextMenu de Windows para varias rutas de la misma carpeta.
unsafe fn contexto(hwnd: HWND, rutas: &[PathBuf]) -> Option<IContextMenu> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for r in rutas {
        let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(r.as_os_str()), None, &mut p, 0, None).is_ok() && !p.is_null() {
            pidls.push(p);
        }
    }
    let liberar = |v: &Vec<*mut ITEMIDLIST>| {
        for p in v {
            ILFree(Some(*p));
        }
    };
    if pidls.is_empty() {
        return None;
    }
    let mut ultimo: *mut ITEMIDLIST = std::ptr::null_mut();
    let carpeta: Result<IShellFolder, _> = SHBindToParent(pidls[0], Some(&mut ultimo));
    let Ok(carpeta) = carpeta else {
        liberar(&pidls);
        return None;
    };
    let hijos: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| ILFindLastID(*p) as *const ITEMIDLIST).collect();
    let cm: Option<IContextMenu> = carpeta.GetUIObjectOf(hwnd, &hijos, None).ok();
    liberar(&pidls);
    cm
}

/// Ejecuta un verbo del menu de Windows (p. ej. "Windows.ModernShare" para compartir).
pub(super) fn invocar_verbo(hwnd: HWND, rutas: &[PathBuf], verbo: &str) -> bool {
    unsafe {
        let Some(cm) = contexto(hwnd, rutas) else { return false };
        let Ok(m) = CreatePopupMenu() else { return false };
        let _ = cm.QueryContextMenu(m, 0, 1, 0x7FFF, CMF_NORMAL);
        let v = std::ffi::CString::new(verbo).unwrap_or_default();
        let info = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd, lpVerb: PCSTR(v.as_ptr() as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let ok = cm.InvokeCommand(&info).is_ok();
        let _ = DestroyMenu(m);
        ok
    }
}

/// "Mostrar mas opciones": el menu completo de Windows con lo que agregan los programas.
pub(super) fn menu_windows(x: i32, y: i32, rutas: Vec<PathBuf>) {
    let Some(hwnd) = con(|e| e.hwnd) else { return };
    unsafe {
        let Some(cm) = contexto(hwnd, &rutas) else { return };
        let Ok(m) = CreatePopupMenu() else { return };
        if cm.QueryContextMenu(m, 0, 1, 0x7FFF, CMF_NORMAL | CMF_CANRENAME).is_err() {
            let _ = DestroyMenu(m);
            return;
        }
        MENU_SHELL.with(|c| *c.borrow_mut() = cm.cast::<IContextMenu2>().ok());
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, hwnd, None);
        MENU_SHELL.with(|c| *c.borrow_mut() = None);
        let id = r.0 as usize;
        if id > 0 {
            // "Cambiar nombre" se hace con el renombrado propio.
            let mut verbo = [0u8; 64];
            let _ = cm.GetCommandString(id - 1, GCS_VERBA, None, PSTR(verbo.as_mut_ptr()), verbo.len() as u32);
            let v = String::from_utf8_lossy(&verbo[..verbo.iter().position(|b| *b == 0).unwrap_or(0)]).to_string();
            if v.eq_ignore_ascii_case("rename") {
                empezar_renombrar();
            } else {
                let info = CMINVOKECOMMANDINFO { cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32, hwnd, lpVerb: PCSTR((id - 1) as *const u8), nShow: SW_SHOWNORMAL.0, ..Default::default() };
                let _ = cm.InvokeCommand(&info);
                cargar_visibles(true);
            }
        }
        let _ = DestroyMenu(m);
    }
}

use windows::core::PSTR;

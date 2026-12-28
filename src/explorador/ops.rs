//! Operaciones de archivo del explorador.
//!
//! Copiar, mover, borrar y renombrar usan IFileOperation, el motor del propio Windows: muestra
//! el progreso con boton Cancelar, pregunta en los choques de nombre, respeta permisos y deja
//! deshacer en el Explorador. Corren en un hilo aparte para que la ventana nunca se trabe; al
//! terminar avisan con un mensaje para recargar la carpeta.
//!
//! El portapapeles usa el formato de archivos de Windows (CF_HDROP), asi que copiar aqui y pegar
//! en el Explorador de Windows (o al reves) funciona.

use std::path::{Path, PathBuf};

use super::{comprimir, dentro};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Avance de la copia o movimiento en curso: (fraccion, texto). La barra de estado lo dibuja.
static AVANCE: std::sync::Mutex<Option<(f32, String)>> = std::sync::Mutex::new(None);
/// Mensaje que avisa que cambio el avance (solo para volver a pintar).
// Tenia el mismo numero que WM_TAM: cada avance de una copia hacia ademas el trabajo de los tamanos.
pub const WM_OP_AVANCE: u32 = WM_APP + 62;

/// Copias en pausa (todas las de esta ventana).
pub static PAUSA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn avance() -> Option<(f32, String)> {
    AVANCE.lock().ok()?.clone()
}

/// Recibe de Windows el avance de IFileOperation.
#[windows::core::implement(IFileOperationProgressSink)]
struct Avance {
    hwnd: isize,
    texto: String,
}

impl IFileOperationProgressSink_Impl for Avance_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: windows::core::HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Option<&IShellItem>, _: Option<&IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Option<&IShellItem>, _: Option<&IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Option<&IShellItem>, _: Option<&IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Option<&IShellItem>, _: Option<&IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Option<&IShellItem>, _: windows::core::HRESULT, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Option<&IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: windows::core::HRESULT, _: Option<&IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, total: u32, hecho: u32) -> windows::core::Result<()> {
        // Windows espera a que esto vuelva para seguir copiando: asi se pausa.
        while PAUSA.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        if total > 0 {
            let nuevo = AVANCE.lock().is_ok_and(|mut a| a.replace((hecho as f32 / total as f32, self.texto.clone())).is_none());
            if nuevo {
                crate::avances::seguir("copia", "--explorador", self.texto.clone(), || avance().map(|a| (Some(a.0), if PAUSA.load(std::sync::atomic::Ordering::Relaxed) { crate::i18n::tr("En pausa").into() } else { String::new() })));
            }
            unsafe {
                let _ = PostMessageW(HWND(self.hwnd as *mut _), WM_OP_AVANCE, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Mensaje que recibe la ventana cuando termina una operacion (wparam = 1 si se cancelo o fallo algo).
pub const WM_OP_LISTA: u32 = WM_APP + 41;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tipo {
    Copiar,
    Mover,
    /// A la papelera (se puede recuperar).
    Papelera,
    /// Borrado permanente (no se puede recuperar).
    Borrar,
    /// Copia junto al original con nombre nuevo.
    Duplicar,
}

/// Lanza una operacion en un hilo aparte. `destino` es la carpeta (no se usa al borrar).
pub fn lanzar(hwnd: HWND, tipo: Tipo, origen: Vec<PathBuf>, destino: Option<PathBuf>) {
    if origen.is_empty() {
        return;
    }
    let h = hwnd.0 as isize;
    if origen.iter().any(|o| super::papelera::adentro(o)) {
        return comprimir::avisar_desde(h, crate::i18n::tr("Está en la papelera: restáuralo primero.").into());
    }
    // De un comprimido solo se saca: nada se borra, se mueve ni se guarda adentro.
    let (mut tipo, mut origen) = (tipo, origen);
    PAUSA.store(false, std::sync::atomic::Ordering::Relaxed);
    // Un ZIP si se puede cambiar por dentro.
    if let Some(d) = destino.clone().filter(|d| dentro::se_edita(d)) {
        std::thread::spawn(move || {
            let r = dentro::sacar(&origen).and_then(|v| dentro::meter(&d, &v));
            match &r {
                Ok(n) => comprimir::avisar_bien(h, crate::i18n::fmt("{} agregados al ZIP (los originales quedaron donde estaban)", &[n])),
                Err(e) => comprimir::avisar_desde(h, e.clone()),
            }
            unsafe {
                let _ = PostMessageW(HWND(h as *mut _), WM_OP_LISTA, WPARAM(0), LPARAM(0));
            }
        });
        return;
    }
    if matches!(tipo, Tipo::Borrar | Tipo::Papelera) && origen.iter().all(|o| dentro::adentro(o) && dentro::se_edita(o)) {
        std::thread::spawn(move || {
            match dentro::quitar(&origen) {
                Ok(n) => comprimir::avisar_bien(h, crate::i18n::fmt("{} quitados del ZIP", &[&n])),
                Err(e) => comprimir::avisar_desde(h, e),
            }
            unsafe {
                let _ = PostMessageW(HWND(h as *mut _), WM_OP_LISTA, WPARAM(0), LPARAM(0));
            }
        });
        return;
    }
    if destino.as_deref().is_some_and(dentro::mirando) {
        return comprimir::avisar_desde(h, solo_mirar().into());
    }
    let sacar = origen.iter().any(|o| dentro::adentro(o));
    if sacar {
        if !matches!(tipo, Tipo::Copiar | Tipo::Mover) {
            return comprimir::avisar_desde(h, solo_mirar().into());
        }
        tipo = Tipo::Copiar;
    }
    std::thread::spawn(move || {
        if sacar {
            match dentro::sacar(&origen) {
                Ok(v) => origen = v,
                Err(e) => return comprimir::avisar_desde(h, e),
            }
        }
        let hwnd = HWND(h as *mut _);
        let ok = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            // Foto del destino para anotar en el historial lo que se creo.
            let dir_dest = match tipo {
                Tipo::Duplicar => origen.first().and_then(|o| o.parent().map(Path::to_path_buf)),
                Tipo::Copiar => destino.clone(),
                _ => None,
            };
            let antes = dir_dest.as_deref().map(super::historial::foto);
            let r = realizar(hwnd, tipo, &origen, destino.as_deref());
            if r.is_ok() || tipo == Tipo::Mover {
                anotar(tipo, &origen, destino.as_deref(), dir_dest.as_deref(), antes.as_ref());
            }
            CoUninitialize();
            r
        };
        // «Comprobar las copias»: byte a byte contra el original.
        if let (true, Tipo::Copiar, Some(d)) = (ok.is_ok() && crate::config::cargar().explorador.comprobar, tipo, &destino) {
            if let Ok(mut a) = AVANCE.lock() {
                *a = Some((1.0, crate::i18n::tr("Comprobando…").into()));
            }
            let r = super::extras::comprobar(&origen, d);
            if let Ok(mut a) = AVANCE.lock() {
                *a = None;
            }
            match r {
                Ok(n) => comprimir::avisar_bien(h, crate::i18n::fmt("Copia comprobada: {} archivos idénticos al original", &[&n])),
                Err(e) => comprimir::avisar_desde(h, crate::i18n::fmt("«{}» no quedó igual al original. Cópialo de nuevo.", &[&e])),
            }
        }
        if let Err(e) = &ok {
            crate::config::log(&format!("Explorador: operacion {tipo:?} con error: {e}"));
        }
        unsafe {
            let _ = PostMessageW(hwnd, WM_OP_LISTA, WPARAM(ok.is_err() as usize), LPARAM(0));
        }
    });
}

fn anotar(tipo: Tipo, origen: &[PathBuf], destino: Option<&Path>, dir_dest: Option<&Path>, antes: Option<&std::collections::HashSet<PathBuf>>) {
    use super::historial::{anotar, nuevos, pares_movidos, Accion};
    match tipo {
        Tipo::Mover => {
            if let Some(d) = destino {
                let p = pares_movidos(origen, d);
                if !p.is_empty() {
                    anotar(Accion::Mover(p));
                }
            }
        }
        Tipo::Copiar | Tipo::Duplicar => {
            if let (Some(d), Some(a)) = (dir_dest, antes) {
                let creados = nuevos(d, a);
                if !creados.is_empty() {
                    anotar(Accion::Copiar { origen: origen.to_vec(), destino: destino.map(Path::to_path_buf), creados });
                }
            }
        }
        _ => {}
    }
}

/// Para el historial: mueve, copia o manda a la papelera sin anotar (ya en un hilo con COM).
pub unsafe fn mover_sin_dialogo(a: &Path, dir: &Path) -> windows::core::Result<()> {
    realizar(HWND::default(), Tipo::Mover, &[a.to_path_buf()], Some(dir))
}
pub unsafe fn copiar_sin_dialogo(origen: &[PathBuf], dir: &Path) -> windows::core::Result<()> {
    realizar(HWND::default(), Tipo::Copiar, origen, Some(dir))
}
pub unsafe fn papelera_sin_dialogo(lista: &[PathBuf]) -> windows::core::Result<()> {
    realizar(HWND::default(), Tipo::Papelera, lista, None)
}

unsafe fn item(p: &Path) -> windows::core::Result<IShellItem> {
    SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None)
}

unsafe fn realizar(hwnd: HWND, tipo: Tipo, origen: &[PathBuf], destino: Option<&Path>) -> windows::core::Result<()> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    op.SetOwnerWindow(hwnd)?;
    let mut flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMMKDIR.0;
    match tipo {
        // La confirmacion ya la hizo el explorador con su propio aviso.
        Tipo::Papelera => flags |= FOF_NOCONFIRMATION.0 | FOFX_RECYCLEONDELETE.0,
        Tipo::Borrar => flags = FOF_NOCONFIRMATION.0 | FOF_NOCONFIRMMKDIR.0,
        Tipo::Duplicar => flags |= FOF_RENAMEONCOLLISION.0,
        _ => {}
    }
    op.SetOperationFlags(FILEOPERATION_FLAGS(flags))?;
    // Copiar y mover informan su avance a la barra de estado del explorador.
    let texto = match tipo {
        Tipo::Copiar | Tipo::Duplicar => Some(crate::i18n::tr("Copiando…")),
        Tipo::Mover => Some(crate::i18n::tr("Moviendo…")),
        _ => None,
    };
    let aviso = match texto {
        Some(t) => {
            let sink: IFileOperationProgressSink = Avance { hwnd: hwnd.0 as isize, texto: t.to_string() }.into();
            op.Advise(&sink).ok()
        }
        None => None,
    };
    let dest = match destino {
        Some(d) => Some(item(d)?),
        None => None,
    };
    for p in origen {
        let Ok(it) = item(p) else { continue };
        match tipo {
            Tipo::Copiar | Tipo::Duplicar => {
                let d = match (&dest, tipo) {
                    (Some(d), _) => d.clone(),
                    (None, _) => item(p.parent().unwrap_or(p))?,
                };
                op.CopyItem(&it, &d, PCWSTR::null(), None)?
            }
            Tipo::Mover => {
                if let Some(d) = &dest {
                    op.MoveItem(&it, d, PCWSTR::null(), None)?
                }
            }
            Tipo::Papelera | Tipo::Borrar => op.DeleteItem(&it, None)?,
        }
    }
    let r = op.PerformOperations();
    if let Some(c) = aviso {
        let _ = op.Unadvise(c);
    }
    if let Ok(mut a) = AVANCE.lock() {
        *a = None;
    }
    r?;
    if op.GetAnyOperationsAborted()?.as_bool() {
        return Err(windows::core::Error::from(E_ABORT));
    }
    Ok(())
}

pub(super) fn solo_mirar() -> &'static str {
    crate::i18n::tr("Dentro de un comprimido solo se puede mirar y copiar hacia afuera. Para cambiarlo, extráelo.")
}

/// Lo de adentro de un comprimido, ya extraido y listo para que otro programa lo use. El mouse
/// muestra que se espera.
pub fn listos(hwnd: HWND, rutas: &[PathBuf]) -> Option<Vec<PathBuf>> {
    if !rutas.iter().any(|r| dentro::adentro(r)) {
        return Some(rutas.to_vec());
    }
    // Mas que esto tendria la ventana detenida mucho rato.
    let r = if dentro::peso(rutas) > 400 << 20 {
        Err(crate::i18n::tr("Es muy grande para sacarlo así: usa «Extraer aquí».").to_string())
    } else {
        unsafe {
            let antes = SetCursor(LoadCursorW(None, IDC_WAIT).unwrap_or_default());
            let r = dentro::sacar(rutas);
            SetCursor(antes);
            r
        }
    };
    r.map_err(|e| comprimir::avisar_desde(hwnd.0 as isize, e)).ok()
}

/// Renombra un archivo o carpeta. Devuelve un texto claro si no se puede.
pub fn renombrar(ruta: &Path, nuevo: &str) -> Result<PathBuf, String> {
    if dentro::adentro(ruta) {
        return Err(solo_mirar().into());
    }
    let nuevo = nuevo.trim();
    if nuevo.is_empty() {
        return Err(crate::i18n::tr("El nombre no puede estar vacío.").into());
    }
    if nuevo.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
        return Err(crate::i18n::tr("El nombre no puede tener estos caracteres: \\ / : * ? \" < > |").into());
    }
    let destino = ruta.with_file_name(nuevo);
    if destino == ruta {
        return Ok(destino);
    }
    // Solo cambia mayusculas: Windows lo permite directo.
    let solo_mayus = destino.to_string_lossy().to_lowercase() == ruta.to_string_lossy().to_lowercase();
    if destino.exists() && !solo_mayus {
        return Err(crate::i18n::tr("Ya existe un elemento con ese nombre.").into());
    }
    std::fs::rename(ruta, &destino).map_err(|e| crate::explorador::datos::error_claro(&e))?;
    Ok(destino)
}

/// Crea "Nueva carpeta" (o "Nueva carpeta (2)"...) y devuelve su ruta.
pub fn nueva_carpeta(dir: &Path) -> Result<PathBuf, String> {
    if dentro::mirando(dir) {
        return Err(solo_mirar().into());
    }
    let base = crate::i18n::tr("Nueva carpeta");
    let mut n = 1;
    loop {
        let nombre = if n == 1 { base.to_string() } else { format!("{base} ({n})") };
        let p = dir.join(&nombre);
        if !p.exists() {
            return std::fs::create_dir(&p).map(|_| p).map_err(|e| crate::explorador::datos::error_claro(&e));
        }
        n += 1;
    }
}

/// Abre un archivo con su programa (o un programa directamente).
pub fn abrir(ruta: &Path) {
    // Modo selector (Guardar como / Abrir de Notas): abrir un archivo es elegirlo.
    if super::selector().is_some() {
        super::sel_archivo(ruta.to_path_buf());
        return;
    }
    if dentro::adentro(ruta) {
        // Se abre una copia: los cambios no vuelven al comprimido.
        if let Some(v) = listos(super::ventana_principal(), &[ruta.to_path_buf()]) {
            abrir(&v[0]);
        }
        return;
    }
    // Para Recientes y Frecuentes (en otro hilo: escribe un archivo).
    let r = ruta.to_path_buf();
    std::thread::spawn(move || super::biblioteca::registrar(&r));
    // Las notas de texto (.txt, .log) se abren en Vantel Notas.
    if ruta.extension().map(|e| e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("log")).unwrap_or(false) && crate::modulos::activa("--notas") {
        if std::env::current_exe().is_ok() {
            if std::process::Command::new(crate::asociaciones::exe_para("--notas")).arg("--notas").arg(ruta).spawn().is_ok() {
                return;
            }
        }
    }
    // Las imagenes se abren en Vantel Imagenes, como los PDF en Vantel PDF: asi no depende de que
    // Windows la muestre en su «Abrir con» (no siempre aparece en seguida tras registrarla).
    if ruta.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| crate::visor::EXTENSIONES.contains(&e.as_str())) && crate::modulos::activa("--imagenes") {
        if std::process::Command::new(crate::asociaciones::exe_para("--imagenes")).arg("--imagenes").arg(ruta).spawn().is_ok() {
            return;
        }
    }
    // Los PDF se abren en Vantel PDF (otro proceso) si el motor esta instalado.
    if ruta.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) && crate::modulos::activa("--pdf") && crate::pdf::pdfium::disponible() {
        if std::env::current_exe().is_ok() {
            if std::process::Command::new(crate::asociaciones::exe_para("--pdf")).arg("--pdf").arg(ruta).spawn().is_ok() {
                return;
            }
        }
    }
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(ruta.as_os_str()), None, None, SW_SHOWNORMAL);
    }
}

/// Ventana de Propiedades de Windows del archivo o carpeta.
/// Propiedades de Vantel (ventana propia). Si no se puede lanzar, la hoja de Windows.
pub fn propiedades(hwnd: HWND, ruta: &Path) {
    if !lanzar_propiedades(ruta, false) {
        propiedades_windows(hwnd, ruta);
    }
}

/// Dialogo «Comprimir…» (formato, nivel y contrasena), en su propio proceso.
pub fn dialogo_comprimir(dir: &Path, rutas: &[PathBuf]) -> bool {
    dialogo("--comprimir", dir, rutas)
}

/// Dialogo «Convertir…»: imagenes, tablas y documentos.
pub fn dialogo_convertir(dir: &Path, rutas: &[PathBuf]) -> bool {
    dialogo("--convertir", dir, rutas)
}

/// El centro del explorador en la pantalla: ahi se abren sus dialogos.
pub(super) fn centro(h: HWND) -> String {
    let mut r = windows::Win32::Foundation::RECT::default();
    match unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r) } {
        Ok(()) => format!("{},{}", (r.left + r.right) / 2, (r.top + r.bottom) / 2),
        Err(_) => String::new(),
    }
}

fn dialogo(bandera: &str, dir: &Path, rutas: &[PathBuf]) -> bool {
    if dentro::mirando(dir) || rutas.iter().any(|r| dentro::adentro(r)) {
        comprimir::avisar_desde(super::ventana_principal().0 as isize, solo_mirar().into());
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let lista = std::env::temp_dir().join(format!("vantel_comprimir_{}_{}.txt", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    let mut t = format!("{}\n", dir.display());
    for r in rutas {
        t.push_str(&format!("{}\n", r.display()));
    }
    std::fs::write(&lista, t).is_ok() && std::process::Command::new(exe).arg(bandera).arg(&lista).env(crate::kit::SOBRE, centro(super::ventana_principal())).spawn().is_ok()
}

/// Ventanita del hash de un archivo (copiable).
pub fn ventana_hash(ruta: &Path) {
    lanzar_propiedades(ruta, true);
}

fn lanzar_propiedades(ruta: &Path, hash: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut c = std::process::Command::new(exe);
    c.arg("--propiedades").arg(ruta).env(crate::kit::SOBRE, centro(super::ventana_principal()));
    if hash {
        c.arg("--hash");
    }
    c.spawn().is_ok()
}

/// La hoja de propiedades de Windows (permisos, versiones anteriores...).
pub fn propiedades_windows(hwnd: HWND, ruta: &Path) {
    unsafe {
        let _ = SHObjectProperties(hwnd, SHOP_FILEPATH, &HSTRING::from(ruta.as_os_str()), None);
    }
}

/// Muestra el archivo marcado en el Explorador de Windows.
pub fn en_explorador_windows(ruta: &Path) {
    crate::asociaciones::permitir_explorador_windows();
    let args = HSTRING::from(format!("/select,\"{}\"", ruta.display()));
    unsafe {
        ShellExecuteW(None, w!("open"), w!("explorer.exe"), &args, None, SW_SHOWNORMAL);
    }
}

/// Crea en `dir` un acceso directo a `destino`. Devuelve su nombre.
pub fn acceso_directo(destino: &Path, dir: &Path) -> Option<String> {
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    let base = destino.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| destino.to_string_lossy().replace([':', '\\'], ""));
    let nombre = (1..1000).map(|i| if i == 1 { format!("{base}.lnk") } else { format!("{base} ({i}).lnk") }).find(|n| !dir.join(n).exists())?;
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.SetPath(&HSTRING::from(destino.as_os_str())).ok()?;
        if let Some(p) = destino.parent() {
            let _ = l.SetWorkingDirectory(&HSTRING::from(p.as_os_str()));
        }
        l.cast::<IPersistFile>().ok()?.Save(&HSTRING::from(dir.join(&nombre).as_os_str()), true).ok()?;
    }
    Some(nombre)
}

/// Copia (o corta) archivos al portapapeles de Windows.
pub fn portapapeles_poner(hwnd: HWND, rutas: &[PathBuf], cortar: bool) -> bool {
    if rutas.is_empty() {
        return false;
    }
    let cortar = cortar && !rutas.iter().any(|r| dentro::adentro(r));
    let Some(rutas) = listos(hwnd, rutas) else { return false };
    // DROPFILES (20 bytes) + rutas UTF-16 separadas por 0 + 0 final.
    let mut texto: Vec<u16> = Vec::new();
    for r in &rutas {
        texto.extend(r.as_os_str().to_string_lossy().encode_utf16());
        texto.push(0);
    }
    texto.push(0);
    unsafe {
        if !crate::portapapeles::abrir_con(hwnd) {
            return false;
        }
        let _ = EmptyClipboard();
        let tam = 20 + texto.len() * 2;
        let ok = (|| -> Option<()> {
            let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, tam).ok()?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return None;
            }
            // pFiles = 20, fWide = 1.
            *(p as *mut u32) = 20;
            *(p.add(16) as *mut u32) = 1;
            std::ptr::copy_nonoverlapping(texto.as_ptr() as *const u8, p.add(20), texto.len() * 2);
            let _ = GlobalUnlock(h);
            SetClipboardData(CF_HDROP.0 as u32, HANDLE(h.0)).ok()?;
            // "Preferred DropEffect": 2 = mover (cortar), 5 = copiar.
            let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let h2 = GlobalAlloc(GMEM_MOVEABLE, 4).ok()?;
            let p2 = GlobalLock(h2) as *mut u32;
            if !p2.is_null() {
                *p2 = if cortar { 2 } else { 5 };
                let _ = GlobalUnlock(h2);
                let _ = SetClipboardData(fmt, HANDLE(h2.0));
            }
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

/// Archivos del portapapeles de Windows y si venian cortados.
pub fn portapapeles_leer(hwnd: HWND) -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
            return None;
        }
        if !crate::portapapeles::abrir_con(hwnd) {
            return None;
        }
        let res = (|| {
            let h = GetClipboardData(CF_HDROP.0 as u32).ok()?;
            let hd = HDROP(h.0);
            let n = DragQueryFileW(hd, u32::MAX, None);
            let mut v = Vec::new();
            for i in 0..n {
                let largo = DragQueryFileW(hd, i, None) as usize;
                let mut buf = vec![0u16; largo + 1];
                DragQueryFileW(hd, i, Some(&mut buf));
                v.push(PathBuf::from(String::from_utf16_lossy(&buf[..largo])));
            }
            let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let mut cortar = false;
            if let Ok(h2) = GetClipboardData(fmt) {
                let p = GlobalLock(HGLOBAL(h2.0)) as *const u32;
                if !p.is_null() {
                    cortar = *p & 2 != 0;
                    let _ = GlobalUnlock(HGLOBAL(h2.0));
                }
            }
            Some((v, cortar))
        })();
        let _ = CloseClipboard();
        res
    }
}

/// Texto del portapapeles (para pegar en la ruta, la busqueda o al renombrar).
pub fn texto_leer(hwnd: HWND) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if !crate::portapapeles::abrir_con(hwnd) {
            return None;
        }
        let r = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(HGLOBAL(h.0));
            Some(s)
        })();
        let _ = CloseClipboard();
        r
    }
}

/// Copia texto (la ruta) al portapapeles.
pub fn texto_poner(texto: &str) {
    crate::portapapeles::copiar_texto(texto);
}


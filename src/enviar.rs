//! «Enviar a…»: pasar algo de una app de Vantel a otra sin guardarlo, buscarlo ni volver a escribirlo.
//!
//! Una app arma un `Paquete` (archivos o texto) y ofrece los destinos que sirven para eso: `submenu` en
//! las ventanas Direct2D y `menu` en las de egui. Cada app es un proceso aparte, asi que el paquete viaja
//! en un sobre: un archivo en la carpeta de Vantel que el destino lee y borra. Por la linea de comandos
//! solo pasa el numero del sobre.
//!
//! Un sobre se abre unicamente con ese numero al azar y desde esa carpeta. Una pagina web que llame a
//! `mailto:` o `vantel-mail:` no puede armar uno: esos enlaces llegan con su propio prefijo, y los
//! adjuntos que pidan se ignoran (`redactor::de_mailto`).
//!
//! Para sumar un destino: una fila en `DESTINOS`, su condicion en `sirve` y que hacer en `entregar`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::tr;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paquete {
    pub archivos: Vec<PathBuf>,
    pub titulo: String,
    pub texto: String,
    /// Para el calendario: cuando empieza y termina (segundos desde 1970; 0 = no dice).
    pub desde: i64,
    pub hasta: i64,
}

impl Paquete {
    pub fn archivos(v: Vec<PathBuf>) -> Self {
        Self { archivos: v, ..Default::default() }
    }

    pub fn texto(titulo: &str, texto: &str) -> Self {
        Self { titulo: titulo.trim().into(), texto: texto.trim().into(), ..Default::default() }
    }

    fn con_texto(&self) -> bool {
        !self.titulo.is_empty() || !self.texto.is_empty()
    }

    /// Una linea que lo resume: el titulo, la primera linea del texto o el nombre del archivo.
    pub fn resumen(&self) -> String {
        let t = if self.titulo.is_empty() { self.texto.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default() } else { &self.titulo };
        let t = if t.is_empty() { self.archivos.first().and_then(|a| a.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { t.to_string() };
        let corto: String = t.chars().take(160).collect();
        corto.trim().to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destino {
    Correo,
    Notas,
    Pendientes,
    Calendario,
    Estante,
    Convertir,
    Comprimir,
}

/// (destino, nombre, icono, modulo que tiene que estar activo).
const DESTINOS: [(Destino, &str, &str, &str); 7] = [
    (Destino::Correo, "Un correo nuevo", "sobre", "mail"),
    (Destino::Notas, "Vantel Notas", "nota", "notas"),
    (Destino::Pendientes, "Pendientes", "tareas", ""),
    (Destino::Calendario, "Un evento del calendario", "calendario", ""),
    (Destino::Estante, "Estante", "bandeja", ""),
    (Destino::Convertir, "Convertir…", "reiniciar", ""),
    (Destino::Comprimir, "Comprimir…", "carpeta", ""),
];

const TEXTOS: [&str; 14] = ["txt", "md", "markdown", "log", "csv", "json", "xml", "ini", "toml", "yaml", "yml", "html", "css", "srt"];
/// Un texto mas largo que esto se corta: es para pasar algo, no para mover un libro.
const TOPE: usize = 2 << 20;

fn es_texto(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| TEXTOS.contains(&e.to_lowercase().as_str())) && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 20 << 20)
}

/// Si ese destino puede hacer algo con el paquete.
fn sirve(d: Destino, p: &Paquete, calendario: bool) -> bool {
    let hay = !p.archivos.is_empty();
    match d {
        // Una carpeta no se puede adjuntar.
        Destino::Correo => if hay { p.archivos.iter().all(|a| a.is_file()) } else { p.con_texto() },
        Destino::Notas => if hay { p.archivos.len() <= 10 && p.archivos.iter().all(|a| es_texto(a)) } else { p.con_texto() },
        Destino::Pendientes => p.con_texto() || (hay && p.archivos.len() <= 5),
        Destino::Calendario => calendario && !hay && p.con_texto(),
        Destino::Estante => hay || p.con_texto(),
        Destino::Convertir => hay && p.archivos.iter().any(|a| crate::convertir::se_puede(a)),
        Destino::Comprimir => hay,
    }
}

/// Los destinos para este paquete, sin la app de la que sale (`desde`: el id de su modulo).
pub fn destinos(p: &Paquete, desde: &str) -> Vec<(Destino, &'static str, &'static str)> {
    let calendario = crate::config::carpeta().join("google.json").exists();
    DESTINOS
        .iter()
        // Archivos ya trae Convertir y Comprimir en su propio menu.
        .filter(|x| x.3 != desde || x.3.is_empty())
        .filter(|x| !(desde == "archivos" && matches!(x.0, Destino::Convertir | Destino::Comprimir)))
        .filter(|x| x.3.is_empty() || crate::modulos::buscar(x.3).is_some_and(|m| matches!(m.clase, crate::modulos::Clase::App(b, _) if crate::modulos::activa(b))))
        .filter(|x| sirve(x.0, p, calendario))
        .map(|x| (x.0, tr(x.1), x.2))
        .collect()
}

/// Destinos de un archivo que todavia no esta en el disco (un adjunto): se decide por su nombre.
pub fn para_nombre(nombre: &str) -> Vec<(Destino, &'static str)> {
    let p = Path::new(nombre);
    let texto = p.extension().and_then(|e| e.to_str()).is_some_and(|e| TEXTOS.contains(&e.to_lowercase().as_str()));
    let mut v = vec![(Destino::Estante, tr("Estante")), (Destino::Pendientes, tr("Pendientes"))];
    if texto {
        v.insert(0, (Destino::Notas, tr("Vantel Notas")));
    }
    if crate::convertir::se_puede(p) {
        v.push((Destino::Convertir, tr("Convertir…")));
    }
    v
}

// ---------------------------------------------------------------------------------------------
// El sobre
// ---------------------------------------------------------------------------------------------

pub const PREFIJO: &str = "vantel-enviar:";

fn carpeta() -> PathBuf {
    crate::config::carpeta().join("enviar")
}

fn archivo(id: u64) -> PathBuf {
    carpeta().join(format!("{id:016x}.json"))
}

fn numero() -> Option<u64> {
    // La semilla de las tablas de Rust sale del generador al azar de Windows: no hace falta otra dependencia.
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    Some(h.finish().max(1))
}

/// Deja el paquete para que otro proceso lo tome.
fn cerrar_sobre(p: &Paquete) -> Option<u64> {
    let dir = carpeta();
    std::fs::create_dir_all(&dir).ok()?;
    // Lo que nadie recogio (la app no abrio) no se queda para siempre.
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 3600) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let mut p = p.clone();
    if p.texto.len() > TOPE {
        let fin = (0..=TOPE).rev().find(|i| p.texto.is_char_boundary(*i)).unwrap_or(0);
        p.texto.truncate(fin);
    }
    let id = numero()?;
    std::fs::write(archivo(id), serde_json::to_vec(&p).ok()?).ok()?;
    Some(id)
}

/// Abre un sobre por su numero y lo borra: solo se entrega una vez.
pub fn abrir_sobre(id: u64) -> Option<Paquete> {
    let f = archivo(id);
    let p = serde_json::from_slice(&std::fs::read(&f).ok()?).ok();
    let _ = std::fs::remove_file(f);
    p
}

/// Si el argumento de una app es un sobre, lo que trae.
pub fn de_argumento(a: &str) -> Option<Paquete> {
    let id = a.strip_prefix(PREFIJO).filter(|i| i.len() == 16)?;
    abrir_sobre(u64::from_str_radix(id, 16).ok()?)
}

// ---------------------------------------------------------------------------------------------
// Entregar
// ---------------------------------------------------------------------------------------------

/// La barra recibe lo que vive en ella: pendientes, estante y calendario. wparam: el sobre; lparam: a donde.
pub const WM_ENVIAR: u32 = WM_APP + 91;

/// Lleva el paquete a su destino. False si no se pudo.
pub fn enviar(d: Destino, p: &Paquete) -> bool {
    let rutas: Vec<PathBuf> = p.archivos.iter().filter(|a| a.exists()).cloned().collect();
    if rutas.len() < p.archivos.len() && rutas.is_empty() {
        return false;
    }
    let p = Paquete { archivos: rutas, ..p.clone() };
    let lanzar = |bandera: &str| cerrar_sobre(&p).is_some_and(|id| crate::asociaciones::lanzar(bandera, &[format!("{PREFIJO}{id:016x}").as_ref()]));
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    match d {
        Destino::Correo => lanzar("--mail"),
        Destino::Notas if !p.archivos.is_empty() => p.archivos.iter().all(|a| crate::asociaciones::lanzar("--notas", &[a.as_os_str()])),
        Destino::Notas => lanzar("--notas"),
        Destino::Convertir => crate::explorador::ops::dialogo_convertir(p.archivos[0].parent().unwrap_or(Path::new("")), &p.archivos),
        Destino::Comprimir => crate::explorador::ops::dialogo_comprimir(p.archivos[0].parent().unwrap_or(Path::new("")), &p.archivos),
        Destino::Pendientes | Destino::Calendario | Destino::Estante => {
            let Some(id) = cerrar_sobre(&p) else { return false };
            unsafe {
                let Ok(h) = FindWindowW(crate::CLASE, None) else {
                    let _ = abrir_sobre(id);
                    return false;
                };
                PostMessageW(h, WM_ENVIAR, WPARAM(id as usize), LPARAM(d as isize)).is_ok()
            }
        }
    }
}

/// En la barra: abre el sobre y lo deja donde va.
pub fn recibir(id: usize, a: isize) {
    let Some(p) = abrir_sobre(id as u64) else { return };
    if a == Destino::Pendientes as isize {
        let nuevas: Vec<String> = if p.con_texto() { vec![p.resumen()] } else { p.archivos.iter().filter_map(|x| x.file_name()).map(|n| n.to_string_lossy().to_string()).collect() };
        crate::con_app(|app| {
            for t in &nuevas {
                app.tareas.escribir(None, t);
            }
        });
        crate::notificaciones::notificar_propio(tr("Agregado a Pendientes"), &nuevas.join(" · "));
    } else if a == Destino::Estante as isize {
        use crate::estante::{agregar, Elem, Tipo};
        let texto = if p.titulo.is_empty() || p.texto.starts_with(&p.titulo) { p.texto.clone() } else { format!("{}\n\n{}", p.titulo, p.texto).trim().to_string() };
        agregar(if p.archivos.is_empty() { Elem { tipo: Tipo::Texto, archivos: Vec::new(), texto } } else { Elem { tipo: Tipo::Archivos, archivos: p.archivos.iter().map(|x| x.display().to_string()).collect(), texto: String::new() } });
        crate::notificaciones::notificar_propio(tr("Guardado en el Estante"), &p.resumen());
    } else if a == Destino::Calendario as isize {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let mut b = crate::google::Borrador::nuevo((t.wYear as i32, t.wMonth as i32, t.wDay as i32));
        if p.desde > 0 {
            b.poner_horario(p.desde, p.hasta);
        }
        b.titulo = p.resumen();
        b.descripcion = p.texto.chars().take(4000).collect();
        crate::con_app(|app| {
            crate::confirmar_campo(app, false);
            app.campo = Some(crate::campo::Campo::nuevo(crate::campo::Destino::EvTitulo, &b.titulo));
            app.cal_offset = 0;
            app.ev_editor = Some(b);
        });
        if !crate::notch::abrir_pestana("reloj") {
            crate::abrir_calendario();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Menus
// ---------------------------------------------------------------------------------------------

/// Primer id de las opciones en un menu de Windows: ningun menu de las apps llega tan arriba.
const BASE: usize = 9100;

/// Agrega «Enviar a…» a un menu, si hay a donde.
pub unsafe fn submenu(m: HMENU, p: &Paquete, desde: &str) {
    let l = destinos(p, desde);
    if l.is_empty() {
        return;
    }
    let Ok(sub) = CreatePopupMenu() else { return };
    for (d, n, _) in l {
        let _ = AppendMenuW(sub, MF_STRING, BASE + d as usize, &HSTRING::from(n.replace('&', "&&")));
    }
    let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr("Enviar a…")));
}

/// Atiende lo elegido en ese submenu. None si el id no es suyo; Some(false) si no se pudo.
pub fn elegido(id: i32, p: &Paquete) -> Option<bool> {
    let n = (id as usize).checked_sub(BASE)?;
    DESTINOS.iter().find(|x| x.0 as usize == n).map(|x| enviar(x.0, p))
}

/// Solo los destinos, sueltos bajo el mouse (el boton de una barra de herramientas).
pub fn menu_en_cursor(h: HWND, p: &Paquete, desde: &str) -> Option<bool> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (d, n, _) in destinos(p, desde) {
            let _ = AppendMenuW(m, MF_STRING, BASE + d as usize, &HSTRING::from(n));
        }
        let mut pt = Default::default();
        let _ = GetCursorPos(&mut pt);
        let r = crate::menu::seguir(m, pt.x, pt.y, h, &[]);
        let _ = DestroyMenu(m);
        elegido(r as i32, p)
    }
}

/// Menu de un archivo que acaba de crear Vantel (una captura, una grabacion): abrirlo o mandarlo.
pub fn menu_de_archivo(h: HWND, ruta: &Path) {
    let p = Paquete::archivos(vec![ruta.to_path_buf()]);
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Abrir")));
        let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Mostrar en la carpeta")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for (d, n, _) in destinos(&p, "") {
            let _ = AppendMenuW(m, MF_STRING, BASE + d as usize, &HSTRING::from(n));
        }
        let mut pt = Default::default();
        let _ = GetCursorPos(&mut pt);
        let r = crate::menu::seguir(m, pt.x, pt.y, h, &[]);
        let _ = DestroyMenu(m);
        match r {
            1 => crate::abrir(&ruta.to_string_lossy(), ""),
            2 => crate::abrir_ubicacion(&ruta.to_string_lossy()),
            r => {
                elegido(r as i32, &p);
            }
        }
    }
}

/// «Enviar a…» en los menus de egui. `p` se arma solo si se abre. Devuelve lo que paso al elegir.
pub fn menu(ui: &mut eframe::egui::Ui, desde: &str, p: impl FnOnce() -> Paquete) -> Option<bool> {
    let mut r = None;
    ui.menu_button(tr("Enviar a…"), |ui| {
        ui.set_min_width(200.0);
        let p = p();
        let l = destinos(&p, desde);
        if l.is_empty() {
            ui.weak(tr("Nada que pueda recibirlo"));
        }
        for (d, n, _) in l {
            if ui.button(n).clicked() {
                r = Some(enviar(d, &p));
                ui.close();
            }
        }
    });
    r
}

/// Lo que recibiria por la linea de comandos la app de destino.
#[cfg(test)]
pub fn argumento(p: &Paquete) -> String {
    format!("{PREFIJO}{:016x}", cerrar_sobre(p).unwrap())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Lo que recibe la barra. Escribe en los datos de Vantel: solo corre con una carpeta de prueba.
    /// APPDATA=<carpeta> VANTEL_DATOS_DE_PRUEBA=1 cargo test la_barra_recibe -- --ignored
    #[test]
    #[ignore]
    fn la_barra_recibe() {
        assert!(std::env::var_os("VANTEL_DATOS_DE_PRUEBA").is_some(), "usa una carpeta de prueba en APPDATA");
        crate::app_de_prueba(Default::default());
        let mandar = |d: Destino, p: &Paquete| recibir(cerrar_sobre(p).unwrap() as usize, d as isize);
        mandar(Destino::Pendientes, &Paquete::texto("Llamar al contador", "por el IVA"));
        let t = std::fs::read_to_string(crate::config::carpeta().join("tareas.json")).unwrap();
        assert!(t.contains("Llamar al contador"), "{t}");
        mandar(Destino::Estante, &Paquete::archivos(vec!["C:\\Windows\\win.ini".into()]));
        mandar(Destino::Estante, &Paquete::texto("Idea", "un texto"));
        let l = crate::estante::lista();
        assert_eq!((l.len(), l[0].texto.as_str(), l[1].archivos.len()), (2, "Idea\n\nun texto", 1));
        mandar(Destino::Calendario, &Paquete::texto("Reunión", "a las 10"));
        let e = crate::con_app(|a| a.ev_editor.as_ref().map(|b| (b.titulo.clone(), b.descripcion.clone()))).flatten();
        assert_eq!(e, Some(("Reunión".into(), "a las 10".into())));
    }

    #[test]
    fn cada_cosa_a_donde_sirve() {
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
        let v = |p: &Paquete, c: bool| DESTINOS.iter().map(|x| x.0).filter(|d| sirve(*d, p, c)).collect::<Vec<_>>();
        use Destino::*;
        assert_eq!(v(&Paquete::texto("Reunión", "a las 10"), true), [Correo, Notas, Pendientes, Calendario, Estante]);
        // Sin calendario conectado no se ofrece.
        assert!(!v(&Paquete::texto("Reunión", ""), false).contains(&Calendario));
        assert_eq!(v(&Paquete::archivos(vec![raiz.join("README.md")]), true), [Correo, Notas, Pendientes, Estante, Convertir, Comprimir]);
        // Una carpeta no va por correo ni a Notas.
        assert_eq!(v(&Paquete::archivos(vec![raiz.join("src")]), true), [Pendientes, Estante, Comprimir]);
        assert!(v(&Paquete::default(), true).is_empty());
    }

    #[test]
    fn el_sobre_se_abre_una_vez() {
        let p = Paquete { archivos: vec!["C:\\a\\ñandú.pdf".into()], titulo: "Hola".into(), texto: "línea 1\nlínea 2".into(), desde: 5, hasta: 9 };
        let id = cerrar_sobre(&p).unwrap();
        assert_eq!(de_argumento(&format!("{PREFIJO}{id:016x}")).as_ref(), Some(&p));
        assert!(abrir_sobre(id).is_none());
        // Nada que no sea un numero de sobre: ni rutas ni prefijos de otros.
        for a in ["vantel-enviar:", "vantel-enviar:..\\..\\config", "vantel-enviar:zzzzzzzzzzzzzzzz", "vantel-mail:vantel-enviar:0000000000000001", "mailto:a@b.cl"] {
            assert!(de_argumento(a).is_none(), "{a}");
        }
        // Un texto enorme se corta sin partir una letra.
        let id = cerrar_sobre(&Paquete::texto("", &"ñ".repeat(TOPE))).unwrap();
        let t = abrir_sobre(id).unwrap().texto;
        assert!(t.len() <= TOPE && t.chars().all(|c| c == 'ñ'));
    }

    #[test]
    fn resumen_en_una_linea() {
        assert_eq!(Paquete::texto("", "\n\n  Comprar pan \nleche").resumen(), "Comprar pan");
        assert_eq!(Paquete::texto("Asunto", "cuerpo").resumen(), "Asunto");
        assert_eq!(Paquete::archivos(vec!["C:\\x\\foto.png".into()]).resumen(), "foto.png");
    }
}

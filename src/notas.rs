//! Notas rapidas y pendientes. Se escriben en el desplegable de la barra (ver campo.rs) y las notas
//! tambien en Vantel Notas, que las abre como pestanas.
//!
//! Se guardan en %APPDATA%\Vantel\notas.json y tareas.json. La barra y Vantel Notas son procesos
//! aparte: cada cambio vuelve a leer el archivo, toca solo lo suyo y lo guarda, de a uno a la vez.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// Con esto delante, Vantel Notas abre una nota rapida y no un archivo: «vantel-nota:123».
pub const PREFIJO: &str = "vantel-nota:";
pub const NOTAS_POR_PAGINA: usize = 5;
pub const TAREAS_POR_PAGINA: usize = 8;

fn segundos() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn id_nuevo<T>(lista: &[T], id: impl Fn(&T) -> u64) -> u64 {
    let mut n = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
    while lista.iter().any(|x| id(x) == n) {
        n += 1;
    }
    n
}

fn ahora_txt() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}/{:02}/{} {:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute)
}

fn ruta(nombre: &str) -> PathBuf {
    crate::config::carpeta().join(nombre)
}

fn leer<T: for<'de> Deserialize<'de>>(nombre: &str) -> Vec<T> {
    leer_de(&ruta(nombre))
}

/// Si el archivo llega danado se guarda una copia al lado (`.danado`): la lista parte vacia, pero lo que
/// habia no se pierde con el siguiente guardado.
fn leer_de<T: for<'de> Deserialize<'de>>(r: &std::path::Path) -> Vec<T> {
    let Ok(b) = std::fs::read(r) else { return Vec::new() };
    match serde_json::from_slice(&b) {
        Ok(v) => v,
        Err(e) => {
            let mut copia = r.as_os_str().to_owned();
            copia.push(".danado");
            let _ = std::fs::write(&copia, &b);
            crate::config::log(&format!("{}: no se pudo leer ({e}); quedo una copia en .danado", r.display()));
            Vec::new()
        }
    }
}

fn escribir<T: Serialize>(nombre: &str, l: &[T]) {
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    if let Ok(t) = serde_json::to_string_pretty(l) {
        // Entero o nada: con un corte de luz a la mitad queda lo anterior, no un archivo cortado.
        if let Err(e) = crate::config::escribir_entero(&ruta(nombre), t.as_bytes()) {
            crate::config::log(&format!("{nombre}: no se pudo guardar ({e})"));
        }
    }
}

/// Mientras dura `f`, ningun otro proceso de Vantel cambia las notas.
fn a_solas<R>(f: impl FnOnce() -> R) -> R {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
    unsafe {
        let m = CreateMutexW(None, false, windows::core::w!("Local\\Vantel_notas_rapidas")).ok();
        if let Some(m) = m {
            let _ = WaitForSingleObject(m, 2000);
        }
        let r = f();
        if let Some(m) = m {
            let _ = ReleaseMutex(m);
            let _ = CloseHandle(m);
        }
        r
    }
}

fn cuando(nombre: &str) -> Option<SystemTime> {
    std::fs::metadata(ruta(nombre)).and_then(|m| m.modified()).ok()
}

fn paginas(n: usize, por: usize) -> usize {
    n.div_ceil(por).max(1)
}

// ---------------------------------------------------------------- Notas

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Nota {
    pub id: u64,
    pub texto: String,
    pub fijada: bool,
    /// "dd/mm/aaaa hh:mm" de la ultima edicion.
    pub editada: String,
    /// Segundos desde 1970 de la ultima edicion (para ordenar).
    pub marca: u64,
}

impl Nota {
    pub fn titulo(&self) -> String {
        self.texto.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| crate::portapapeles::vista(l, 60)).unwrap_or_else(|| crate::i18n::tr("Nota vacía").into())
    }

    /// Lo que sigue despues del titulo, en una linea.
    pub fn resumen(&self) -> String {
        let mut lineas = self.texto.lines().map(str::trim).filter(|l| !l.is_empty());
        lineas.next();
        crate::portapapeles::vista(&lineas.collect::<Vec<_>>().join(" "), 90)
    }
}

/// Crea la nota, la cambia o la borra si quedo vacia. Devuelve su id si sigue existiendo.
fn poner(lista: &mut Vec<Nota>, id: Option<u64>, texto: &str) -> Option<u64> {
    let vacia = texto.trim().is_empty();
    match id.and_then(|id| lista.iter().position(|n| n.id == id)) {
        Some(i) if vacia => {
            lista.remove(i);
            None
        }
        Some(i) => {
            let n = &mut lista[i];
            if n.texto != texto {
                n.texto = texto.to_string();
                n.editada = ahora_txt();
                n.marca = segundos();
            }
            Some(n.id)
        }
        None if vacia => None,
        None => {
            // Borrada desde la otra ventana mientras se escribia: lo escrito vuelve con su mismo id.
            let id = id.unwrap_or_else(|| id_nuevo(lista, |n| n.id));
            lista.push(Nota { id, texto: texto.to_string(), fijada: false, editada: ahora_txt(), marca: segundos() });
            Some(id)
        }
    }
}

/// Las notas rapidas, para Vantel Notas: fijadas primero y despues la mas reciente.
pub fn rapidas() -> Vec<Nota> {
    let n = Notas::cargar();
    n.orden().into_iter().map(|i| n.lista[i].clone()).collect()
}

/// Guarda una nota rapida desde Vantel Notas. Devuelve su id (None si quedo vacia y se borro).
pub fn guardar_rapida(id: Option<u64>, texto: &str) -> Option<u64> {
    a_solas(|| {
        let mut l: Vec<Nota> = leer("notas.json");
        let antes = l.clone();
        let r = poner(&mut l, id, texto);
        if l != antes {
            escribir("notas.json", &l);
        }
        r
    })
}

#[derive(Default)]
pub struct Notas {
    pub lista: Vec<Nota>,
    pub pagina: usize,
    /// Fecha del archivo cuando se leyo: si cambia, lo escribio Vantel Notas.
    visto: Option<SystemTime>,
}

impl Notas {
    pub fn cargar() -> Self {
        Self { visto: cuando("notas.json"), lista: leer("notas.json"), pagina: 0 }
    }

    /// Vuelve a leer si otra ventana las cambio. Devuelve si hubo cambios.
    pub fn al_dia(&mut self) -> bool {
        let c = cuando("notas.json");
        if c == self.visto {
            return false;
        }
        self.visto = c;
        self.lista = leer("notas.json");
        self.ajustar_pagina();
        true
    }

    /// Cambia algo sobre lo que hay ahora en el disco, no sobre lo que se leyo hace rato.
    fn cambiar(&mut self, f: impl FnOnce(&mut Self)) {
        a_solas(|| {
            self.al_dia();
            let antes = self.lista.clone();
            f(self);
            self.ajustar_pagina();
            if self.lista != antes {
                escribir("notas.json", &self.lista);
                self.visto = cuando("notas.json");
            }
        });
    }

    /// Fijadas primero, luego la mas reciente.
    fn orden(&self) -> Vec<usize> {
        let l = &self.lista;
        let mut v: Vec<usize> = (0..l.len()).collect();
        v.sort_by(|a, b| l[*b].fijada.cmp(&l[*a].fijada).then(l[*b].marca.cmp(&l[*a].marca)));
        v
    }

    pub fn paginas(&self) -> usize {
        paginas(self.lista.len(), NOTAS_POR_PAGINA)
    }

    pub fn visibles(&self) -> Vec<usize> {
        self.orden().into_iter().skip(self.pagina * NOTAS_POR_PAGINA).take(NOTAS_POR_PAGINA).collect()
    }

    fn ajustar_pagina(&mut self) {
        self.pagina = self.pagina.min(self.paginas() - 1);
    }

    /// Guarda lo escrito: crea la nota, la actualiza o la borra si quedo vacia.
    pub fn escribir(&mut self, id: Option<u64>, texto: &str) {
        self.cambiar(|s| {
            let n = s.lista.len();
            poner(&mut s.lista, id, texto);
            if s.lista.len() > n {
                s.pagina = 0;
            }
        });
    }

    pub fn fijar(&mut self, i: usize) {
        // Por su id: si otra ventana cambio la lista, el lugar `i` puede ser de otra nota.
        let Some(id) = self.lista.get(i).map(|n| n.id) else { return };
        self.cambiar(|s| {
            if let Some(n) = s.lista.iter_mut().find(|n| n.id == id) {
                n.fijada = !n.fijada;
            }
        });
    }

    pub fn borrar(&mut self, i: usize) {
        let Some(id) = self.lista.get(i).map(|n| n.id) else { return };
        self.cambiar(|s| s.lista.retain(|n| n.id != id));
    }

    /// La nota mas reciente (para el texto del widget).
    pub fn ultima(&self) -> Option<&Nota> {
        self.lista.iter().max_by_key(|n| n.marca)
    }
}

// ---------------------------------------------------------------- Tareas

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Tarea {
    pub id: u64,
    pub texto: String,
    pub hecha: bool,
    /// Segundos desde 1970 en que se creo (o se completo).
    pub marca: u64,
}

#[derive(Default)]
pub struct Tareas {
    pub lista: Vec<Tarea>,
    pub pagina: usize,
}

impl Tareas {
    pub fn cargar() -> Self {
        Self { lista: leer("tareas.json"), pagina: 0 }
    }

    fn guardar(&self) {
        escribir("tareas.json", &self.lista);
    }

    /// Pendientes primero (en el orden en que se agregaron), luego las hechas (la ultima arriba).
    fn orden(&self) -> Vec<usize> {
        let l = &self.lista;
        let mut v: Vec<usize> = (0..l.len()).collect();
        v.sort_by(|a, b| {
            let (x, y) = (&l[*a], &l[*b]);
            x.hecha.cmp(&y.hecha).then(if x.hecha { y.marca.cmp(&x.marca) } else { x.marca.cmp(&y.marca) })
        });
        v
    }

    pub fn pendientes(&self) -> usize {
        self.lista.iter().filter(|t| !t.hecha).count()
    }

    pub fn hay_hechas(&self) -> bool {
        self.lista.iter().any(|t| t.hecha)
    }

    pub fn paginas(&self) -> usize {
        paginas(self.lista.len(), TAREAS_POR_PAGINA)
    }

    pub fn visibles(&self) -> Vec<usize> {
        self.orden().into_iter().skip(self.pagina * TAREAS_POR_PAGINA).take(TAREAS_POR_PAGINA).collect()
    }

    fn ajustar_pagina(&mut self) {
        self.pagina = self.pagina.min(self.paginas() - 1);
    }

    /// Guarda lo escrito: crea la tarea, la cambia o la borra si quedo vacia.
    pub fn escribir(&mut self, id: Option<u64>, texto: &str) {
        let texto = texto.trim();
        match id.and_then(|id| self.lista.iter().position(|t| t.id == id)) {
            Some(i) if texto.is_empty() => {
                self.lista.remove(i);
            }
            Some(i) => self.lista[i].texto = texto.to_string(),
            None if texto.is_empty() => return,
            None => {
                let id = id_nuevo(&self.lista, |t| t.id);
                self.lista.push(Tarea { id, texto: texto.to_string(), hecha: false, marca: segundos() });
            }
        }
        self.ajustar_pagina();
        self.guardar();
    }

    pub fn marcar(&mut self, i: usize) {
        if let Some(t) = self.lista.get_mut(i) {
            t.hecha = !t.hecha;
            t.marca = segundos();
            self.guardar();
        }
    }

    pub fn borrar(&mut self, i: usize) {
        if i < self.lista.len() {
            self.lista.remove(i);
            self.ajustar_pagina();
            self.guardar();
        }
    }

    pub fn limpiar_hechas(&mut self) {
        self.lista.retain(|t| !t.hecha);
        self.ajustar_pagina();
        self.guardar();
    }

    /// Primera pendiente (para el texto del widget).
    pub fn siguiente(&self) -> Option<&Tarea> {
        self.orden().into_iter().map(|i| &self.lista[i]).find(|t| !t.hecha)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// La barra y Vantel Notas cambian cosas distintas al mismo tiempo: no se pisan.
    #[test]
    fn dos_ventanas() {
        let mut l = vec![Nota { id: 1, texto: "a".into(), ..Default::default() }];
        assert_eq!(poner(&mut l, Some(1), "a2"), Some(1));
        let nueva = poner(&mut l, None, "b").unwrap();
        assert!(nueva != 1 && l.len() == 2);
        assert_eq!(poner(&mut l, None, "  "), None);
        // Se borro en la barra mientras se escribia en Notas: vuelve, sin inventar otro id.
        l.retain(|n| n.id != 1);
        assert_eq!(poner(&mut l, Some(1), "a3"), Some(1));
        assert_eq!(poner(&mut l, Some(1), ""), None);
        assert_eq!(l.iter().map(|n| n.texto.as_str()).collect::<Vec<_>>(), ["b"]);
    }

    /// Un archivo a medias (corte de luz, disco lleno) no se pierde al guardar la lista siguiente.
    #[test]
    fn lo_danado_se_conserva() {
        let r = std::env::temp_dir().join(format!("vantel-notas-{}.json", std::process::id()));
        let copia = std::path::PathBuf::from(format!("{}.danado", r.display()));
        assert!(leer_de::<Nota>(&r).is_empty() && !copia.exists());
        let n = vec![Nota { id: 1, texto: "Clave del portón".into(), ..Default::default() }];
        crate::config::escribir_entero(&r, serde_json::to_string(&n).unwrap().as_bytes()).unwrap();
        assert_eq!(leer_de::<Nota>(&r), n);
        assert!(!copia.exists());
        std::fs::write(&r, "[{\"id\":1,\"texto\":\"Clave del por").unwrap();
        assert!(leer_de::<Nota>(&r).is_empty());
        assert!(std::fs::read_to_string(&copia).unwrap().contains("Clave del por"));
        let _ = (std::fs::remove_file(&r), std::fs::remove_file(&copia));
    }
}

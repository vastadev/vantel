//! Notas y tareas. Se escriben dentro del desplegable de la barra (ver campo.rs).
//! Se guardan en %APPDATA%\Vantel\notas.json y tareas.json.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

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
    std::fs::read_to_string(ruta(nombre)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn escribir<T: Serialize>(nombre: &str, l: &[T]) {
    let _ = std::fs::create_dir_all(crate::config::carpeta());
    if let Ok(t) = serde_json::to_string_pretty(l) {
        let _ = std::fs::write(ruta(nombre), t);
    }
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

#[derive(Default)]
pub struct Notas {
    pub lista: Vec<Nota>,
    pub pagina: usize,
}

impl Notas {
    pub fn cargar() -> Self {
        Self { lista: leer("notas.json"), pagina: 0 }
    }

    fn guardar(&self) {
        escribir("notas.json", &self.lista);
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
        let vacia = texto.trim().is_empty();
        match id.and_then(|id| self.lista.iter().position(|n| n.id == id)) {
            Some(i) if vacia => {
                self.lista.remove(i);
            }
            Some(i) => {
                let n = &mut self.lista[i];
                if n.texto == texto {
                    return;
                }
                n.texto = texto.to_string();
                n.editada = ahora_txt();
                n.marca = segundos();
            }
            None if vacia => return,
            None => {
                let id = id_nuevo(&self.lista, |n| n.id);
                self.lista.push(Nota { id, texto: texto.to_string(), fijada: false, editada: ahora_txt(), marca: segundos() });
                self.pagina = 0;
            }
        }
        self.ajustar_pagina();
        self.guardar();
    }

    pub fn fijar(&mut self, i: usize) {
        if let Some(n) = self.lista.get_mut(i) {
            n.fijada = !n.fijada;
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

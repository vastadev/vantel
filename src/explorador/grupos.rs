//! Lista separada en grupos: por tipo, fecha, tamano o letra. El orden elegido se respeta dentro de cada uno.

use std::time::{Duration, SystemTime};

use super::datos::Item;
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Por {
    #[default]
    Nada,
    Tipo,
    Fecha,
    Tam,
    Letra,
}

pub const TODOS: [(Por, &str, &str); 5] = [(Por::Nada, "", "Sin grupos"), (Por::Tipo, "tipo", "Tipo"), (Por::Fecha, "fecha", "Fecha de modificación"), (Por::Tam, "tamano", "Tamaño"), (Por::Letra, "letra", "Letra inicial")];

pub fn de_texto(s: &str) -> Por {
    TODOS.iter().find(|t| t.1 == s).map_or(Por::Nada, |t| t.0)
}

/// Alto del titulo de cada grupo, sin la escala.
pub const TITULO: f32 = 34.0;

/// Segundos que pasaron hoy, para que «hoy» y «ayer» sean dias de verdad.
fn desde_medianoche() -> Duration {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    Duration::from_secs(t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64)
}

/// Orden del grupo y su titulo.
fn clave(it: &Item, por: Por, ahora: SystemTime, hoy: Duration) -> (String, String) {
    let n = |k: u32, t: &'static str| (k.to_string(), tr(t).to_string());
    const DIA: u64 = 86_400;
    match por {
        Por::Nada => Default::default(),
        // Las carpetas van primero, y despues los tipos por su nombre.
        Por::Tipo if it.dir => n(0, "Carpetas"),
        Por::Tipo => {
            let t = it.tipo();
            (format!("1{}", t.to_lowercase()), t)
        }
        Por::Fecha => {
            let Some(e) = it.fecha.map(|f| ahora.duration_since(f).unwrap_or_default()) else { return n(9, "Sin fecha") };
            let d = |k: u64| hoy + Duration::from_secs(DIA * k);
            if e < hoy {
                n(0, "Hoy")
            } else if e < d(1) {
                n(1, "Ayer")
            } else if e < d(7) {
                n(2, "Últimos 7 días")
            } else if e < d(30) {
                n(3, "Últimos 30 días")
            } else if e < d(365) {
                n(4, "Último año")
            } else {
                n(5, "Más antiguos")
            }
        }
        Por::Tam if it.dir => n(0, "Carpetas"),
        Por::Tam => match it.tam {
            0 => n(6, "Vacíos"),
            t if t >= 1 << 30 => n(1, "Enormes (más de 1 GB)"),
            t if t >= 100 << 20 => n(2, "Grandes (100 MB a 1 GB)"),
            t if t >= 1 << 20 => n(3, "Medianos (1 a 100 MB)"),
            _ => n(4, "Chicos (menos de 1 MB)"),
        },
        Por::Letra => match crate::indice::plegar(&it.nombre).chars().next() {
            Some(c) if c.is_alphabetic() => {
                let c = c.to_uppercase().to_string();
                (format!("1{c}"), c)
            }
            _ => ("0".into(), "#".into()),
        },
    }
}

/// Junta `vista` (indices de `items`) por grupos y devuelve donde empieza cada uno.
pub fn armar(items: &[Item], vista: &mut [usize], por: Por) -> Vec<(String, usize)> {
    if por == Por::Nada || vista.is_empty() {
        return Vec::new();
    }
    let (ahora, hoy) = (SystemTime::now(), desde_medianoche());
    let claves: Vec<(String, String)> = items.iter().map(|i| clave(i, por, ahora, hoy)).collect();
    // Estable: dentro del grupo queda el orden que tenian.
    vista.sort_by(|a, b| claves[*a].0.cmp(&claves[*b].0));
    let mut v: Vec<(String, usize)> = Vec::new();
    let mut antes: Option<&str> = None;
    for (k, i) in vista.iter().enumerate() {
        if antes != Some(claves[*i].0.as_str()) {
            antes = Some(&claves[*i].0);
            v.push((claves[*i].1.clone(), k));
        }
    }
    v
}

/// Columna y altura del elemento `k`: `cols` por linea, cada linea de `linea`, y `cab` por titulo.
pub fn lugar(grupos: &[(String, usize)], n: usize, k: usize, cols: usize, linea: f32, cab: f32) -> (usize, f32) {
    let mut y = 0.0;
    for (g, (_, desde)) in grupos.iter().enumerate() {
        let hasta = grupos.get(g + 1).map_or(n, |s| s.1);
        y += cab;
        if k < hasta || g + 1 == grupos.len() {
            let i = k - desde.min(&k);
            return (i % cols, y + (i / cols) as f32 * linea);
        }
        y += (hasta - desde).div_ceil(cols) as f32 * linea;
    }
    (k % cols, (k / cols) as f32 * linea)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn it(nombre: &str, dir: bool, tam: u64, dias: u64) -> Item {
        Item { nombre: nombre.into(), ruta: nombre.into(), dir, tam, fecha: Some(SystemTime::now() - Duration::from_secs(dias * 86_400)), oculto: false, sistema: false, ext: nombre.rsplit_once('.').map(|x| x.1.to_string()).unwrap_or_default() }
    }

    #[test]
    fn agrupa_sin_perder_el_orden() {
        crate::i18n::fijar("es");
        let v = [it("b.txt", false, 10, 0), it("foto.jpg", false, 3 << 20, 40), it("Carpeta", true, 0, 2), it("álbum.txt", false, 0, 400), it("9.txt", false, 2 << 30, 1)];
        let g = |por| {
            let mut o: Vec<usize> = (0..v.len()).collect();
            let g = armar(&v, &mut o, por);
            (g, o)
        };
        let (l, o) = g(Por::Letra);
        assert_eq!(l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["#", "A", "B", "C", "F"]);
        assert_eq!(o, [4, 3, 0, 2, 1]);
        let (l, o) = g(Por::Tam);
        assert_eq!(l.iter().map(|x| x.1).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!((o[0], l[0].0.as_str(), l[4].0.as_str()), (2, "Carpetas", "Vacíos"));
        assert_eq!(g(Por::Fecha).0.last().unwrap().0, "Más antiguos");
        assert_eq!(g(Por::Nada), (vec![], vec![0, 1, 2, 3, 4]));
        // Tipo: los tres de texto juntos y en su orden.
        let (l, o) = g(Por::Tipo);
        assert_eq!((l.len(), l[0].0.as_str(), o[0]), (3, "Carpetas", 2));
        let p = o.iter().position(|x| *x == 0).unwrap();
        assert_eq!(o[p..p + 3], [0, 3, 4]);
    }

    #[test]
    fn cada_elemento_en_su_lugar() {
        let g = vec![("a".to_string(), 0), ("b".to_string(), 5), ("c".to_string(), 6)];
        let l = |k| lugar(&g, 9, k, 3, 100.0, 30.0);
        // Dos lineas en el primero, una en el segundo.
        assert_eq!((l(0), l(4), l(5), l(6), l(8)), ((0, 30.0), (1, 130.0), (0, 260.0), (0, 390.0), (2, 390.0)));
        assert_eq!(lugar(&[], 9, 7, 3, 100.0, 30.0), (1, 200.0));
        // Hacia abajo nunca se devuelve: de eso depende buscar lo visible.
        assert!((1..9).all(|k| l(k).1 >= l(k - 1).1));
    }
}

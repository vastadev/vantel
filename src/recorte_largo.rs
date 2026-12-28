//! Captura larga: baja sola por la ventana elegida y junta las fotos en una sola, de arriba a abajo.
//!
//! Se rueda el mouse sobre la zona, se espera a que se quede quieta y se busca cuanto subio el
//! contenido comparando filas. Lo que no se mueve (un encabezado o un pie fijos) sale una sola vez.

/// Lo que no cambia de lugar entre dos fotos y cuanto subio lo demas.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Paso {
    pub cabeza: usize,
    pub pie: usize,
    pub sube: usize,
}

/// Una huella por fila, sin el borde derecho: ahi va la barra de desplazamiento.
fn huellas(px: &[u8], w: usize) -> Vec<u64> {
    let util = (w - (w / 25).max(1).min(w / 2)) * 4;
    px.chunks_exact(w * 4)
        .map(|f| f[..util].chunks_exact(4).fold(0xcbf2_9ce4_8422_2325u64, |h, p| (h ^ u32::from_le_bytes([p[0], p[1], p[2], 0]) as u64).wrapping_mul(0x0000_0100_0000_01b3)))
        .collect()
}

/// None si no se encuentra como calzan (algo mas cambio en la pantalla). `sube` 0: esta igual.
pub fn calzar(antes: &[u8], ahora: &[u8], w: usize) -> Option<Paso> {
    let (a, b) = (huellas(antes, w), huellas(ahora, w));
    let h = a.len().min(b.len());
    if a == b {
        return Some(Paso { cabeza: 0, pie: 0, sube: 0 });
    }
    let cabeza = (0..h).take_while(|i| a[*i] == b[*i]).count();
    let pie = (0..h - cabeza).take_while(|i| a[h - 1 - i] == b[h - 1 - i]).count();
    // Las filas en blanco calzan con cualquiera: cuentan las que cambian respecto de la anterior.
    let dice = |v: &[u64], i: usize| i > 0 && v[i] != v[i - 1];
    // Un fondo liso arriba o abajo tambien parece fijo; se prueba con y sin el.
    for (c, p) in [(cabeza, pie), (0, pie), (cabeza, 0), (0, 0)] {
        let m = h - c - p;
        let mejor = (1..m.saturating_sub(8))
            .filter_map(|d| {
                let utiles: Vec<bool> = (c..h - p - d).filter(|i| dice(&b, *i)).map(|i| b[i] == a[i + d]).collect();
                let bien = utiles.iter().filter(|x| **x).count();
                (utiles.len() >= 6 && bien * 20 >= utiles.len() * 19).then_some((d, bien))
            })
            .max_by_key(|x| (x.1, std::cmp::Reverse(x.0)));
        if let Some((d, _)) = mejor {
            return Some(Paso { cabeza: c, pie: p, sube: d });
        }
    }
    None
}

/// Va juntando las fotos.
pub struct Rollo {
    pub w: usize,
    h: usize,
    ultima: Vec<u8>,
    /// Lo juntado, sin el pie de la ultima.
    px: Vec<u8>,
    pie: usize,
}

impl Rollo {
    pub fn nuevo(px: Vec<u8>, w: usize) -> Self {
        Self { w, h: px.len() / (w * 4), px: px.clone(), ultima: px, pie: 0 }
    }

    /// Suma una foto. false: ya no baja mas, o no se pudo calzar.
    pub fn sumar(&mut self, foto: Vec<u8>) -> bool {
        let fila = self.w * 4;
        let Some(p) = calzar(&self.ultima, &foto, self.w).filter(|p| p.sube > 0) else { return false };
        // El pie de la anterior se cambia por lo que aparecio, y queda el de esta.
        self.px.truncate(self.px.len() - p.pie * fila);
        self.px.extend(&foto[(self.h - p.pie - p.sube) * fila..]);
        self.pie = p.pie;
        self.ultima = foto;
        true
    }

    pub fn alto(&self) -> usize {
        self.px.len() / (self.w * 4)
    }

    pub fn terminar(self) -> Vec<u8> {
        self.px
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Una pagina larga donde cada fila es distinta, con renglones en blanco entre medio.
    fn fila(i: usize, w: usize) -> Vec<u8> {
        let v = if i % 5 == 0 { 255 } else { (i * 37 % 251) as u8 };
        (0..w).flat_map(|x| [v, (i / 251) as u8, if v == 255 { 255 } else { (x * i % 256) as u8 }, 255]).collect()
    }

    fn ventana(desde: usize, w: usize, h: usize, cabeza: usize, pie: usize) -> Vec<u8> {
        (0..h).flat_map(|y| if y < cabeza || y >= h - pie { [9, y as u8, 200, 255].repeat(w) } else { fila(desde + y, w) }).collect()
    }

    #[test]
    fn junta_con_encabezado_y_pie_fijos() {
        let (w, h) = (60, 200);
        assert_eq!(calzar(&ventana(0, w, h, 0, 0), &ventana(70, w, h, 0, 0), w).map(|p| p.sube), Some(70));
        assert_eq!(calzar(&ventana(0, w, h, 20, 12), &ventana(43, w, h, 20, 12), w), Some(Paso { cabeza: 20, pie: 12, sube: 43 }));
        let mut r = Rollo::nuevo(ventana(0, w, h, 20, 12), w);
        for d in [43, 100, 131] {
            assert!(r.sumar(ventana(d, w, h, 20, 12)));
        }
        // Al llegar al final no se mueve mas.
        assert!(!r.sumar(ventana(131, w, h, 20, 12)));
        assert_eq!(r.alto(), h + 131);
        let px = r.terminar();
        let en = |y: usize| &px[y * w * 4..(y + 1) * w * 4];
        assert!((20..188 + 131).all(|y| en(y) == fila(y, w)), "quedo un corte o una repeticion");
        assert_eq!(en(h + 130)[..3], [9, 199, 200]);
        // Otra cosa: no calza.
        assert_eq!(calzar(&ventana(0, w, h, 0, 0), &ventana(5000, w, h, 0, 0), w), None);
    }
}

//! Vista con formato de Notas: lee el Markdown de una linea y dice que tramos van en negrita,
//! cursiva, tachado, etc., y cuales son marcas (`**`, `#`, `~~`...) que se esconden.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Md {
    /// Marca de formato: se dibuja invisible y casi sin ancho.
    Oculto,
    Negrita,
    Cursiva,
    Tachado,
    Subrayado,
    Destacado,
    Codigo,
    /// Encabezado de nivel 1 a 6.
    Titulo(u8),
    Enlace,
    /// Viñeta de lista ("- " o "* " al inicio).
    Vineta,
    /// Numero de lista ("1. ").
    Numero,
    /// Casilla de tareas ("- [ ] " o "- [x] "), marcada o no.
    Casilla(bool),
}

/// Linea de tabla (empieza con '|').
pub fn es_tabla(l: &str) -> bool {
    l.trim_start().starts_with('|')
}

/// Linea que separa el encabezado de una tabla: | --- | :--: |
pub fn es_separador(l: &str) -> bool {
    es_tabla(l) && l.contains('-') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

/// Celdas de una fila de tabla, sin las barras de los bordes ni espacios.
pub fn celdas(l: &str) -> Vec<String> {
    let s = l.trim();
    let s = s.strip_prefix('|').unwrap_or(s);
    let s = s.strip_suffix('|').unwrap_or(s);
    s.split('|').map(|c| c.trim().to_string()).collect()
}

/// Rehace las filas de una tabla con las columnas rellenas de espacios, para que la cuadricula de
/// la vista con formato (que toma las columnas del encabezado) calce con todas las filas.
pub fn alinear(filas: &[&str]) -> Vec<String> {
    let c: Vec<Vec<String>> = filas.iter().map(|l| celdas(l)).collect();
    let ncol = c.iter().map(|f| f.len()).max().unwrap_or(1);
    let mut ancho = vec![3usize; ncol];
    for (i, f) in c.iter().enumerate() {
        if !es_separador(filas[i]) {
            for (k, x) in f.iter().enumerate() {
                ancho[k] = ancho[k].max(x.chars().count());
            }
        }
    }
    c.iter()
        .enumerate()
        .map(|(i, f)| {
            let sep = es_separador(filas[i]);
            let partes: Vec<String> = (0..ncol)
                .map(|k| {
                    if sep {
                        format!(" {} ", "-".repeat(ancho[k]))
                    } else {
                        let x = f.get(k).map(String::as_str).unwrap_or("");
                        format!(" {x}{} ", " ".repeat(ancho[k] - x.chars().count()))
                    }
                })
                .collect();
            format!("|{}|", partes.join("|"))
        })
        .collect()
}

/// Todo el documento con sus tablas alineadas. Lo que no es tabla queda igual (incluidos los
/// bloques de codigo).
pub fn alinear_tablas(texto: &str) -> String {
    let lineas: Vec<&str> = texto.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lineas.len());
    let (mut i, mut codigo) = (0, false);
    while i < lineas.len() {
        let l = lineas[i];
        if l.trim_start().starts_with("```") {
            codigo = !codigo;
        }
        if !codigo && es_tabla(l) {
            let mut j = i;
            while j < lineas.len() && es_tabla(lineas[j]) {
                j += 1;
            }
            // Solo tablas de verdad (con su linea separadora); se respeta el \r de cada linea.
            if j - i >= 2 && es_separador(lineas[i + 1].trim_end_matches('\r')) {
                let cr = l.ends_with('\r');
                let sin: Vec<&str> = lineas[i..j].iter().map(|x| x.trim_end_matches('\r')).collect();
                out.extend(alinear(&sin).into_iter().map(|x| if cr { x + "\r" } else { x }));
            } else {
                out.extend(lineas[i..j].iter().map(|x| x.to_string()));
            }
            i = j;
            continue;
        }
        out.push(l.to_string());
        i += 1;
    }
    out.join("\n")
}

/// Nivel de encabezado de la linea (0 = cuerpo).
pub fn nivel(l: &str) -> u8 {
    let s = l.trim_start();
    let h = s.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&h) && s[h..].starts_with(' ') { h as u8 } else { 0 }
}

/// Marca escondida que contiene la posicion `c` por dentro (no en sus bordes).
pub fn oculto_en(linea: &str, c: usize) -> Option<(usize, usize)> {
    tramos(linea).into_iter().find(|(a, b, m)| *m == Md::Oculto && *a < c && c < *b).map(|(a, b, _)| (a, b))
}

/// Estilos que tiene el texto en la posicion `c` (para marcar los botones de la barra).
pub fn estilos_en(linea: &str, c: usize) -> Vec<Md> {
    tramos(linea).into_iter().filter(|(a, b, m)| *m != Md::Oculto && *a <= c && c <= *b).map(|(_, _, m)| m).collect()
}

/// Tramos (desde, hasta, estilo) en posiciones de caracteres.
pub fn tramos(linea: &str) -> Vec<(usize, usize, Md)> {
    let c: Vec<char> = linea.chars().collect();
    let n = c.len();
    let mut v = Vec::new();
    let ini = c.iter().position(|x| !x.is_whitespace()).unwrap_or(n);
    let mut i = ini;
    // Encabezados.
    let hashes = c[ini..].iter().take_while(|x| **x == '#').count();
    if (1..=6).contains(&hashes) && c.get(ini + hashes) == Some(&' ') {
        v.push((ini, ini + hashes + 1, Md::Oculto));
        v.push((ini + hashes + 1, n, Md::Titulo(hashes as u8)));
        i = ini + hashes + 1;
    } else if matches!(c.get(ini), Some('-') | Some('*')) && c.get(ini + 1) == Some(&' ') && c.get(ini + 2) == Some(&'[') && matches!(c.get(ini + 3), Some(' ') | Some('x') | Some('X')) && c.get(ini + 4) == Some(&']') {
        let fin = (ini + 5 + (c.get(ini + 5) == Some(&' ')) as usize).min(n);
        v.push((ini, fin, Md::Casilla(c[ini + 3] != ' ')));
        if c[ini + 3] != ' ' {
            v.push((fin, n, Md::Tachado));
        }
        i = fin;
    } else if matches!(c.get(ini), Some('-') | Some('*') | Some('+')) && c.get(ini + 1) == Some(&' ') {
        v.push((ini, ini + 1, Md::Vineta));
        i = ini + 2;
    } else if let Some(d) = Some(c[ini..].iter().take_while(|x| x.is_ascii_digit()).count()).filter(|d| *d > 0 && c.get(ini + d) == Some(&'.') && c.get(ini + d + 1) == Some(&' ')) {
        v.push((ini, ini + d + 1, Md::Numero));
        i = ini + d + 2;
    } else if c.get(ini) == Some(&'>') {
        v.push((ini, ini + 1 + (c.get(ini + 1) == Some(&' ')) as usize, Md::Oculto));
        v.push((ini, n, Md::Cursiva));
        i = ini + 1;
    }
    // Tablas: las barras quedan como estan.
    while i < n {
        let resto = &c[i..];
        let empieza = |s: &str| s.chars().enumerate().all(|(k, ch)| resto.get(k) == Some(&ch));
        // Pares de marcas: (abre, cierra, estilo).
        let pares: [(&str, &str, Md); 7] = [
            ("`", "`", Md::Codigo),
            ("**", "**", Md::Negrita),
            ("__", "__", Md::Negrita),
            ("~~", "~~", Md::Tachado),
            ("==", "==", Md::Destacado),
            ("<u>", "</u>", Md::Subrayado),
            ("*", "*", Md::Cursiva),
        ];
        let mut hecho = false;
        for (abre, cierra, estilo) in pares {
            if !empieza(abre) {
                continue;
            }
            let la = abre.chars().count();
            let lc = cierra.chars().count();
            let cuerpo = i + la;
            // Busca el cierre en la misma linea (con algo adentro).
            // Los pares vacios (`****`) tambien se esconden: son lo que deja un boton sin seleccion.
            let desde = cuerpo + (estilo == Md::Cursiva) as usize;
            let fin = (desde..=n.saturating_sub(lc)).find(|&k| cierra.chars().enumerate().all(|(j, ch)| c.get(k + j) == Some(&ch)));
            if let Some(k) = fin {
                if estilo == Md::Cursiva && c.get(cuerpo).is_some_and(|x| x.is_whitespace()) {
                    break;
                }
                v.push((i, cuerpo, Md::Oculto));
                v.push((cuerpo, k, estilo));
                v.push((k, k + lc, Md::Oculto));
                i = k + lc;
                hecho = true;
            }
            break;
        }
        if hecho {
            continue;
        }
        // Enlaces [texto](url).
        if c[i] == '[' {
            if let Some(cb) = (i + 1..n).find(|&k| c[k] == ']') {
                if c.get(cb + 1) == Some(&'(') {
                    if let Some(cp) = (cb + 2..n).find(|&k| c[k] == ')') {
                        v.push((i, i + 1, Md::Oculto));
                        v.push((i + 1, cb, Md::Enlace));
                        v.push((cb, cp + 1, Md::Oculto));
                        i = cp + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn negrita_y_titulo() {
        let t = tramos("# Hola **mundo**");
        assert!(t.contains(&(0, 2, Md::Oculto)));
        assert!(t.contains(&(2, 16, Md::Titulo(1))));
        assert!(t.contains(&(9, 14, Md::Negrita)));
        assert!(t.contains(&(7, 9, Md::Oculto)));
    }

    #[test]
    fn enlace_y_cursiva() {
        let t = tramos("ver [aqui](https://x) *ya*");
        assert!(t.contains(&(5, 9, Md::Enlace)));
        assert!(t.contains(&(23, 25, Md::Cursiva)));
    }
}

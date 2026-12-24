//! Temas armados desde unos pocos colores: la coleccion (Midnight, Nord, Dracula...) y los que crea o
//! importa la persona.
//!
//! Un tema de Vantel tiene mas de treinta valores. Pedirlos todos a mano da temas a medias, asi que
//! aqui se dan cinco colores (fondo, superficie, texto, acento y acento secundario) y el resto sale
//! de ellos. Con cualquier entrada, por rara que sea, el resultado se lee: el fondo se aleja del gris
//! medio, y texto, acento y colores de estado se corren hasta cumplir el contraste.
//!
//! Los propios viven en `%APPDATA%\Vantel\temas\<nombre>.vanteltema` (TOML) y se eligen con el id
//! `propio:<nombre>`. El archivo solo trae colores y numeros: no puede ejecutar ni cargar nada.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use serde::{Deserialize, Serialize};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F as Color;

use crate::tema::{contraste_de, de_hex, luz, Borde, Grafico, Modulo, Superficie, Tema, INTER, TEMAS};

/// Los colores de los que sale un tema.
#[derive(Clone, Copy)]
pub struct Semillas {
    pub id: &'static str,
    pub nombre: &'static str,
    pub desc: &'static str,
    pub fondo: u32,
    pub superficie: u32,
    pub texto: u32,
    pub acento: u32,
    pub acento2: u32,
    pub par: Option<&'static str>,
    pub radio: f32,
    /// Lineas marcadas y sin vidrio.
    pub fuerte: bool,
}

#[allow(clippy::too_many_arguments)]
const fn s(id: &'static str, nombre: &'static str, desc: &'static str, fondo: u32, superficie: u32, texto: u32, acento: u32, acento2: u32, par: Option<&'static str>, radio: f32, fuerte: bool) -> Semillas {
    Semillas { id, nombre, desc, fondo, superficie, texto, acento, acento2, par, radio, fuerte }
}

const D_NORD: &str = "La paleta ártica de Nord: azules fríos y poco contraste entre superficies, para jornadas largas.";
const D_DRACULA: &str = "La paleta de Dracula, con violeta y rosa sobre un gris azulado. La versión clara es Alucard.";
const D_CATPPUCCIN: &str = "Los pasteles de Catppuccin: Mocha de noche y Latte de día.";
const D_SOLARIZED: &str = "La paleta de Solarized, pensada para que el claro y el oscuro cansen lo mismo. El texto lleva más contraste que el original.";
const D_FLUENT: &str = "Grises neutros y azul, como las apps de Windows 11. Vantel pasa desapercibido junto al resto del sistema.";
const D_CONTRASTE: &str = "Blanco y negro puros, bordes marcados y nada de transparencia. Para leer sin esfuerzo.";

#[rustfmt::skip]
pub const COLECCION: [Semillas; 14] = [
    s("midnight", "Midnight", "Azul noche profundo con un acento celeste. Descansa la vista a oscuras.", 0x0A0E1A, 0x131A2C, 0xE6EBF7, 0x7AA2FF, 0xB4C8FF, None, 1.2, false),
    s("graphite", "Graphite", "Grafito neutro, sin color: el acento es gris claro y lo que resalta es tu contenido.", 0x18191B, 0x232527, 0xECEDEE, 0xC8CCD2, 0x9AA0A8, None, 1.1, false),
    s("nord_oscuro", "Nord", D_NORD, 0x2E3440, 0x3B4252, 0xECEFF4, 0x88C0D0, 0x81A1C1, Some("nord_claro"), 1.1, false),
    s("nord_claro", "Nord Snow", D_NORD, 0xE5E9F0, 0xF7F9FC, 0x2E3440, 0x5E81AC, 0x81A1C1, Some("nord_oscuro"), 1.1, false),
    s("dracula_oscuro", "Dracula", D_DRACULA, 0x282A36, 0x343746, 0xF8F8F2, 0xBD93F9, 0xFF79C6, Some("dracula_claro"), 1.1, false),
    s("dracula_claro", "Alucard", D_DRACULA, 0xF3EFDD, 0xFFFBEB, 0x1F1F1F, 0x644AC9, 0xA3144D, Some("dracula_oscuro"), 1.1, false),
    s("catppuccin_oscuro", "Catppuccin Mocha", D_CATPPUCCIN, 0x1E1E2E, 0x2A2B3D, 0xCDD6F4, 0xCBA6F7, 0x89B4FA, Some("catppuccin_claro"), 1.3, false),
    s("catppuccin_claro", "Catppuccin Latte", D_CATPPUCCIN, 0xE6E9EF, 0xF7F8FB, 0x4C4F69, 0x8839EF, 0x1E66F5, Some("catppuccin_oscuro"), 1.3, false),
    s("solarized_oscuro", "Solarized Dark", D_SOLARIZED, 0x002B36, 0x073642, 0xEEE8D5, 0x2AA198, 0x268BD2, Some("solarized_claro"), 0.9, false),
    s("solarized_claro", "Solarized Light", D_SOLARIZED, 0xEEE8D5, 0xFDF6E3, 0x073642, 0x268BD2, 0x2AA198, Some("solarized_oscuro"), 0.9, false),
    s("fluent_oscuro", "Fluent Dark", D_FLUENT, 0x202020, 0x2B2B2B, 0xFFFFFF, 0x60CDFF, 0x99EBFF, Some("fluent_claro"), 0.8, false),
    s("fluent_claro", "Fluent Light", D_FLUENT, 0xF3F3F3, 0xFFFFFF, 0x1B1B1B, 0x005FB8, 0x0078D4, Some("fluent_oscuro"), 0.8, false),
    s("contraste_oscuro", "Contrast Dark", D_CONTRASTE, 0x000000, 0x0B0B0B, 0xFFFFFF, 0xFFD60A, 0x5CE1FF, Some("contraste_claro"), 0.8, true),
    s("contraste_claro", "Contrast Light", D_CONTRASTE, 0xFFFFFF, 0xFFFFFF, 0x000000, 0x0036A8, 0x6B0F8E, Some("contraste_oscuro"), 0.8, true),
];

fn mezcla(a: Color, b: Color, t: f32) -> Color {
    Color { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: 1.0 }
}

fn gris(v: f32) -> Color {
    Color { r: v, g: v, b: v, a: 1.0 }
}

/// `color` corrido hacia `polo` lo justo para llegar a `minimo` de contraste sobre todos los `fondos`.
fn legible(color: Color, polo: Color, fondos: &[Color], minimo: f32) -> Color {
    (0..=40).map(|i| mezcla(color, polo, i as f32 / 40.0)).find(|x| fondos.iter().all(|f| contraste_de(*x, *f) >= minimo)).unwrap_or(polo)
}

/// Arma el tema completo.
pub fn armar(s: &Semillas) -> Tema {
    let claro = luz(de_hex(s.fondo)) > 0.18;
    // Los estados y los valores que no dependen de los colores vienen de Vantel Dark o Vantel Light.
    let base = *TEMAS.iter().find(|t| t.id == if claro { "premium_claro" } else { "premium_oscuro" }).unwrap_or(&TEMAS[1]);
    let (tinta, papel) = if claro { (gris(0.0), gris(1.0)) } else { (gris(1.0), gris(0.0)) };
    // Un fondo a medio camino no admite texto legible encima: se aclara o se oscurece hasta que si.
    let apto = |x: Color| (0..=40).map(|i| mezcla(x, papel, i as f32 / 40.0)).find(|x| contraste_de(tinta, *x) >= 9.5).unwrap_or(papel);
    let fondo = apto(de_hex(s.fondo));
    let tarjeta = apto(de_hex(s.superficie));
    let arriba = mezcla(fondo, tarjeta, 0.35);
    let alfa = if s.fuerte { 1.0 } else { 0.93 };
    let con_alfa = |x: Color, a: f32| Color { a, ..x };
    let barra = if claro { mezcla(fondo, tarjeta, 0.5) } else { mezcla(fondo, gris(0.0), 0.18) };
    let solidos = [tarjeta, fondo, arriba, barra];
    let texto = legible(de_hex(s.texto), tinta, &solidos, if s.fuerte { 15.0 } else { 7.2 });
    // El texto secundario: lo mas tenue que se siga leyendo, tambien sobre vidrio con blanco o negro detras.
    let mut todos = solidos.to_vec();
    for atras in [0.0, 1.0] {
        todos.extend([barra, arriba, fondo].map(|v| mezcla(gris(atras), v, alfa)));
    }
    let tenue = (60..=100).map(|i| i as f32 / 100.0).find(|k| todos.iter().all(|f| contraste_de(mezcla(*f, texto, *k), *f) >= if s.fuerte { 9.0 } else { 4.6 })).unwrap_or(1.0);
    let estados = base.estados.map(|v| v.map(|e| legible(e, tinta, &solidos, 4.6)));
    let borde = |a: f32| Borde::Color(Color { a, ..tinta });
    let mut t = Tema {
        id: s.id,
        nombre: s.nombre,
        desc: s.desc,
        texto,
        barra: con_alfa(barra, alfa),
        barra_borde: borde(if s.fuerte { 0.7 } else { 0.08 }),
        modulo: Modulo::Barra,
        panel_arriba: con_alfa(arriba, alfa),
        panel_abajo: con_alfa(fondo, alfa),
        panel_borde: borde(if s.fuerte { 0.7 } else { 0.10 }),
        radio: s.radio,
        fuente: INTER,
        fuente_titulo: INTER,
        desenfoque: !s.fuerte,
        claro,
        muestra: (mezcla(fondo, de_hex(s.acento), 0.30), mezcla(fondo, de_hex(s.acento2), 0.12)),
        superficie: Superficie::Plana,
        contraste: legible(de_hex(s.acento2), tinta, &solidos, 4.6),
        grafico: Grafico::Fino,
        tarjeta: Some(tarjeta),
        tenue,
        estados,
        par: s.par,
        refinado: true,
        ..base
    };
    t = crate::tema::con_acento(t, de_hex(s.acento));
    // El secundario elegido se respeta si se ve; el resto lo deriva `con_acento`.
    t.acento2 = legible(de_hex(s.acento2), tinta, &solidos, 3.0);
    t
}

/// Todos los temas incluidos: los de siempre y la coleccion.
pub fn incluidos() -> &'static [Tema] {
    static T: LazyLock<Vec<Tema>> = LazyLock::new(|| TEMAS.iter().copied().chain(COLECCION.iter().map(armar)).collect());
    &T
}

// ---------------------------------------------------------------------------------------------
// Temas de la persona
// ---------------------------------------------------------------------------------------------

pub const PREFIJO: &str = "propio:";
pub const EXTENSION: &str = "vanteltema";
/// Un tema son unas diez lineas; nada mas grande se lee.
const MAX_ARCHIVO: u64 = 16 * 1024;

/// Lo que guarda un archivo `.vanteltema`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Propio {
    pub formato: u32,
    pub nombre: String,
    pub fondo: String,
    pub superficie: String,
    pub texto: String,
    pub acento: String,
    pub acento2: String,
    #[serde(default = "uno")]
    pub radio: f32,
    /// Como se marca lo elegido (claves de `caracter::ESTILOS`). Vacio o desconocido = la marca de Vantel.
    #[serde(default)]
    pub estilo: String,
}

fn uno() -> f32 {
    1.0
}

impl Propio {
    /// Parte de un tema existente, para ajustarlo.
    pub fn desde(t: &Tema, nombre: String) -> Self {
        let h = |x: Color| format!("#{:02X}{:02X}{:02X}", (x.r * 255.0).round() as u8, (x.g * 255.0).round() as u8, (x.b * 255.0).round() as u8);
        Self { formato: 1, nombre, fondo: h(t.panel_abajo), superficie: h(t.tarjeta.unwrap_or(t.panel_arriba)), texto: h(t.texto), acento: h(t.acento), acento2: h(t.acento2), radio: t.radio, estilo: format!("{:?}", crate::caracter::de(t).seleccion).to_lowercase() }
    }

    /// Comprueba lo que viene de afuera. El nombre queda en una linea y con un largo razonable.
    fn revisar(mut self) -> Option<Self> {
        self.nombre = self.nombre.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string();
        let colores = [&self.fondo, &self.superficie, &self.texto, &self.acento, &self.acento2];
        let bien = self.formato == 1 && !self.nombre.is_empty() && self.radio.is_finite() && colores.iter().all(|c| crate::aspecto::leer_hex(c).is_some());
        self.radio = self.radio.clamp(0.0, 1.6);
        if !crate::caracter::ESTILOS.iter().any(|e| e.0 == self.estilo) {
            self.estilo = "marca".into();
        }
        bien.then_some(self)
    }

    pub fn tema(&self, id: &'static str) -> Tema {
        let h = |v: &str| crate::aspecto::leer_hex(v).unwrap_or(0x808080);
        armar(&Semillas { id, nombre: fijo(&self.nombre), desc: "Tu tema.", fondo: h(&self.fondo), superficie: h(&self.superficie), texto: h(&self.texto), acento: h(&self.acento), acento2: h(&self.acento2), par: None, radio: self.radio, fuerte: false })
    }
}

/// `Tema` lleva textos fijos. Los pocos nombres propios se guardan una vez cada uno.
fn fijo(v: &str) -> &'static str {
    static VISTOS: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());
    let mut g = VISTOS.write().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = g.iter().find(|x| **x == v) {
        return x;
    }
    let x: &'static str = Box::leak(v.to_string().into_boxed_str());
    g.push(x);
    x
}

pub fn carpeta() -> PathBuf {
    crate::config::carpeta().join("temas")
}

/// Nombre de archivo a partir del nombre del tema: solo letras, numeros y guiones. Asi un tema
/// importado no puede escribir fuera de su carpeta ni usar un nombre reservado de Windows.
fn clave(nombre: &str) -> String {
    let mut c: String = nombre.to_lowercase().chars().map(|x| if x.is_alphanumeric() { x } else { '-' }).collect();
    while c.contains("--") {
        c = c.replace("--", "-");
    }
    format!("tema-{}", c.trim_matches('-'))
}

/// El id guardado en la configuracion apunta a un archivo de la carpeta de temas, nunca a otra parte.
fn archivo_de(id: &str) -> Option<PathBuf> {
    let c = id.strip_prefix(PREFIJO)?;
    (!c.is_empty() && c.chars().all(|x| x.is_alphanumeric() || x == '-')).then(|| carpeta().join(format!("{c}.{EXTENSION}")))
}

pub fn leer(ruta: &Path) -> Option<Propio> {
    if std::fs::metadata(ruta).ok()?.len() > MAX_ARCHIVO {
        return None;
    }
    toml::from_str::<Propio>(&std::fs::read_to_string(ruta).ok()?).ok()?.revisar()
}

pub fn escribir(ruta: &Path, p: &Propio) -> std::io::Result<()> {
    let t = toml::to_string_pretty(p).map_err(std::io::Error::other)?;
    crate::config::escribir_entero(ruta, format!("# Tema de Vantel. Se importa en Ajustes > Apariencia > Tema.\n{t}").as_bytes())
}

/// Los temas de la persona: (id, contenido), por nombre.
pub fn lista() -> Vec<(String, Propio)> {
    let mut v: Vec<(String, Propio)> = std::fs::read_dir(carpeta())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
        .filter_map(|p| Some((format!("{PREFIJO}{}", p.file_stem()?.to_string_lossy()), leer(&p)?)))
        .filter(|x| archivo_de(&x.0).is_some())
        .collect();
    v.sort_by_key(|x| x.1.nombre.to_lowercase());
    v
}

/// Guarda un tema y devuelve su id. `id`: el que se esta editando; sin el, un nombre repetido recibe
/// un numero en vez de pisar al que ya habia.
pub fn guardar(p: &Propio, id: Option<&str>) -> Option<String> {
    let p = p.clone().revisar()?;
    std::fs::create_dir_all(carpeta()).ok()?;
    let id = match id {
        Some(i) => i.to_string(),
        None => {
            let c = clave(&p.nombre);
            (1..100).map(|n| format!("{PREFIJO}{c}{}", if n == 1 { String::new() } else { format!("-{n}") })).find(|i| archivo_de(i).is_some_and(|a| !a.exists()))?
        }
    };
    escribir(&archivo_de(&id)?, &p).ok()?;
    olvidar();
    Some(id)
}

pub fn borrar(id: &str) {
    if let Some(a) = archivo_de(id) {
        let _ = std::fs::remove_file(a);
    }
    olvidar();
}

/// Temas propios ya leidos (se consultan en cada cuadro). None = no existe o no sirve.
static LEIDOS: LazyLock<RwLock<HashMap<String, Option<(Tema, String)>>>> = LazyLock::new(Default::default);

/// Se vuelven a leer del disco la proxima vez.
pub fn olvidar() {
    LEIDOS.write().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Tema por su id, incluido o propio.
pub fn buscar(id: &str) -> Option<Tema> {
    if !id.starts_with(PREFIJO) {
        return incluidos().iter().find(|t| t.id == id).copied();
    }
    if let Some(t) = LEIDOS.read().unwrap_or_else(|e| e.into_inner()).get(id) {
        return t.as_ref().map(|t| t.0);
    }
    let t = archivo_de(id).and_then(|a| leer(&a)).map(|p| (p.tema(fijo(id)), p.estilo));
    let r = t.as_ref().map(|t| t.0);
    LEIDOS.write().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), t);
    r
}

/// Como marca lo elegido un tema propio. None si es uno de los incluidos.
pub fn estilo(id: &str) -> Option<String> {
    if !id.starts_with(PREFIJO) {
        return None;
    }
    buscar(id)?;
    LEIDOS.read().unwrap_or_else(|e| e.into_inner()).get(id)?.as_ref().map(|t| t.1.clone())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::tema::{lleno, sobre};

    fn revisar(t: &Tema, minimo_texto: f32) {
        let tarjeta = t.tarjeta.unwrap();
        for f in [tarjeta, lleno(t.panel_abajo), lleno(t.panel_arriba), lleno(t.barra)] {
            assert!(contraste_de(t.texto, f) >= minimo_texto, "{}: texto {}", t.id, contraste_de(t.texto, f));
            assert!(contraste_de(mezcla(f, t.texto, t.tenue), f) >= 4.5, "{}: tenue", t.id);
            assert!(contraste_de(t.acento, f) >= 4.5, "{}: acento", t.id);
            for (i, e) in t.estados.unwrap().iter().enumerate() {
                assert!(contraste_de(*e, f) >= 4.5, "{}: estado {i}", t.id);
            }
        }
        assert!(contraste_de(sobre(t.acento), t.acento) >= 4.5, "{}: letra sobre el acento", t.id);
    }

    #[test]
    fn la_coleccion_se_lee() {
        for s in &COLECCION {
            revisar(&armar(s), if s.fuerte { 15.0 } else { 7.0 });
        }
    }

    #[test]
    fn ids_unicos_y_pares_completos() {
        let t = incluidos();
        for x in t {
            assert_eq!(t.iter().filter(|y| y.id == x.id).count(), 1, "{}", x.id);
            if let Some(p) = x.par {
                let o = t.iter().find(|y| y.id == p).unwrap();
                assert_eq!((o.par, o.claro), (Some(x.id), !x.claro), "{}", x.id);
            }
        }
    }

    /// Lo que elija la persona, por raro que sea, se lee.
    #[test]
    fn cualquier_combinacion_se_lee() {
        let v = [0x000000, 0xFFFFFF, 0x808080, 0x767676, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x123456, 0xC0A080];
        for fondo in v {
            for superficie in v {
                for texto in [0x000000, 0xFFFFFF, 0x808080, 0xFF0000] {
                    for acento in [0x000000, 0xFFFFFF, 0x808080, 0x0000FF, 0xFFFF00] {
                        revisar(&armar(&Semillas { id: "x", nombre: "x", desc: "", fondo, superficie, texto, acento, acento2: acento, par: None, radio: 1.0, fuerte: false }), 7.0);
                    }
                }
            }
        }
    }

    #[test]
    fn archivo_ida_y_vuelta() {
        let d = std::env::temp_dir().join(format!("vantel-tema-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.vanteltema");
        let p = Propio::desde(&TEMAS[0], "Mi tema ñandú".into());
        escribir(&f, &p).unwrap();
        assert_eq!(leer(&f), Some(p.clone()));
        // Colores malos, otro formato, sin nombre, muy grande o que no es un tema: no se acepta.
        let texto = std::fs::read_to_string(&f).unwrap();
        let malos = [texto.replace(&p.fondo, "rojo"), texto.replace("formato = 1", "formato = 9"), texto.replace("Mi tema ñandú", "  "), format!("{texto}#{}", "x".repeat(20_000)), "hola".into()];
        for m in malos {
            std::fs::write(&f, m).unwrap();
            assert_eq!(leer(&f), None);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn un_nombre_no_sale_de_la_carpeta() {
        for n in ["..\\..\\Windows\\x", "C:\\x", "CON", "a/b", "ñandú 2"] {
            let id = format!("{PREFIJO}{}", clave(n));
            assert_eq!(archivo_de(&id).unwrap().parent().unwrap(), carpeta(), "{n}");
        }
        for malo in ["propio:", "propio:..\\x", "propio:a/b", "propio:C:x", "nord"] {
            assert!(archivo_de(malo).is_none(), "{malo}");
        }
        assert!(buscar("propio:no-existe").is_none());
    }
}

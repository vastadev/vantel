//! «Configuración recomendada por Vantel AI»: un motor local de reglas y estadisticas. No usa
//! internet ni modelos: mira el disco, lo que hay guardado y como se usa, y explica cada decision.

use std::collections::BTreeMap;

use super::modelo::{Categoria, DIA};
use super::retencion::{Bajar, Limpieza, Politica, Reglas, GB, MB};
use crate::explorador::datos::tamano;
use crate::i18n::{fmt, tr};

/// Lo que se midio en este equipo.
#[derive(Clone, Debug, Default)]
pub struct Senales {
    pub disco_libre: u64,
    pub disco_total: u64,
    pub cuentas: usize,
    pub mensajes: u64,
    /// Mensajes nuevos al dia (promedio del ultimo mes).
    pub por_dia: f64,
    /// De los ultimos 30 dias, en cuantos se abrio Mail.
    pub dias_de_uso: u32,
    /// Desde hace cuantos dias se usa.
    pub dias_midiendo: u32,
    pub adjunto_medio: u64,
    /// Antigüedad (dias) bajo la que esta el 90 % de los mensajes guardados.
    pub antiguedad_p90: u32,
    /// Lo que ocupa hoy cada carpeta.
    pub consumo: BTreeMap<Categoria, u64>,
    /// Cuanto crece cada carpeta al dia.
    pub crecimiento: BTreeMap<Categoria, f64>,
    /// Que tan viejos eran los mensajes que se abrieron, en dias.
    pub accesos: BTreeMap<Categoria, Vec<u32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recomendacion {
    pub total: u64,
    pub general: BTreeMap<Categoria, Politica>,
    pub razones: Vec<String>,
}

pub const PLAZOS: [u32; 10] = [1, 3, 7, 15, 30, 60, 90, 180, 365, 730];
/// Con menos aperturas que estas no hay costumbre que leer.
const MUESTRA: usize = 12;

/// Punto de partida cuando todavia no hay historial de uso.
fn base(c: Categoria) -> u32 {
    match c {
        Categoria::Entrada => 180,
        Categoria::Enviados => 90,
        Categoria::Archivados => 365,
        Categoria::Papelera => 30,
        Categoria::Personalizadas => 180,
        Categoria::Adjuntos => 60,
        Categoria::Descargas => 180,
        Categoria::Cache => 30,
        _ => 1,
    }
}

/// Parte del total que le toca a cada carpeta si no hay nada medido.
fn peso(c: Categoria) -> f64 {
    match c {
        Categoria::Entrada => 0.20,
        Categoria::Enviados => 0.08,
        Categoria::Archivados => 0.10,
        Categoria::Papelera => 0.03,
        Categoria::Personalizadas => 0.07,
        Categoria::Adjuntos => 0.25,
        Categoria::Descargas => 0.10,
        Categoria::Cache => 0.07,
        _ => 0.03,
    }
}

/// El plazo de la lista igual o mayor que `d`.
fn plazo(d: f64) -> u32 {
    PLAZOS.into_iter().find(|p| *p as f64 >= d).unwrap_or(730)
}

/// Un tamaño facil de leer, hacia abajo: 47 MB, 350 MB, 2.5 GB.
fn redondo(b: u64) -> u64 {
    let paso = match b {
        0..=104_857_600 => MB,
        104_857_601..=1_073_741_823 => 50 * MB,
        _ => 256 * MB,
    };
    (b / paso * paso).max(MB)
}

fn percentil(v: &[u32], p: f64) -> u32 {
    let mut v = v.to_vec();
    v.sort_unstable();
    v.get(((v.len() as f64 * p) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0)
}

pub fn recomendar(s: &Senales, limpieza: Limpieza) -> Recomendacion {
    let mut razones = Vec::new();
    let usado: u64 = s.consumo.values().sum();
    let libre = s.disco_libre as f64 / s.disco_total.max(1) as f64;

    // 1. Cuanto se puede pedir: una parte de lo libre, menor mientras mas lleno este el disco.
    let parte = match libre {
        l if l < 0.05 => 0.01,
        l if l < 0.10 => 0.02,
        l if l < 0.25 => 0.04,
        _ => 0.08,
    };
    let disponible = ((s.disco_libre.saturating_sub(GB) + usado) as f64 * parte).min(s.disco_total as f64 * 0.10) as u64;
    let apretado = libre < 0.10 || s.disco_libre < 15 * GB;
    let holgado = libre > 0.30 && s.disco_libre > 150 * GB;
    razones.push(fmt("Tu disco tiene {} libres de {}.", &[&tamano(s.disco_libre), &tamano(s.disco_total)]));
    if apretado {
        razones.push(tr("Queda poco espacio, así que los plazos son más cortos.").into());
    } else if holgado {
        razones.push(tr("Hay espacio de sobra, así que los plazos son más largos.").into());
    }

    // 2. Cuanto tiempo conviene guardar cada cosa.
    let intenso = s.por_dia > 120.0;
    let a_diario = s.dias_midiendo >= 7 && s.dias_de_uso as f64 >= s.dias_midiendo.min(30) as f64 * 0.7;
    if intenso {
        razones.push(fmt("Recibes unos {} mensajes al día: lo antiguo se acumula rápido.", &[&(s.por_dia.round() as u64)]));
    }
    let mut dias: BTreeMap<Categoria, u32> = BTreeMap::new();
    for c in Categoria::CON_LIMITE {
        if c == Categoria::Temporales {
            dias.insert(c, if apretado { 1 } else { 3 });
            continue;
        }
        let mut d = base(c) as f64;
        let mut medido = false;
        if let Some(v) = s.accesos.get(&c).filter(|v| v.len() >= MUESTRA) {
            // Lo que de verdad se vuelve a mirar, con margen.
            let p = percentil(v, 0.95);
            d = (p as f64 * 1.5).max(7.0);
            medido = true;
            razones.push(fmt("{}: casi todo lo que abres tiene menos de {} días.", &[&c.nombre(), &p.max(1)]));
        }
        if apretado {
            d *= 0.5;
        } else if holgado && !medido {
            d *= 1.5;
        }
        if intenso && !medido {
            d *= 0.5;
        }
        // Quien entra a diario ya vio lo de hace meses; quien entra poco lo busca despues.
        if !a_diario && s.dias_midiendo >= 14 && s.dias_de_uso * 4 < s.dias_midiendo.min(30) && !medido {
            d *= 1.5;
        }
        dias.insert(c, plazo(d));
    }
    if s.mensajes > 0 && s.antiguedad_p90 > 0 {
        razones.push(fmt("Tienes {} mensajes en este equipo y el 90 % tiene menos de {} días.", &[&s.mensajes, &s.antiguedad_p90]));
    }

    // 3. Cuanto hace falta: lo que hay y lo que llegara en ese plazo.
    let necesita = |c: Categoria| -> f64 {
        let hoy = s.consumo.get(&c).copied().unwrap_or(0) as f64;
        let llega = s.crecimiento.get(&c).copied().unwrap_or(0.0) * dias[&c] as f64;
        hoy.max(llega) * 1.3
    };
    // Un piso por cuenta para que empezar no sea quedarse sin lugar.
    let piso = 150.0 * MB as f64 * s.cuentas.max(1) as f64 + s.adjunto_medio as f64 * 40.0;
    let suma: f64 = Categoria::CON_LIMITE.into_iter().map(necesita).sum();
    let total = redondo((suma + piso).min(disponible as f64).max(50.0 * MB as f64) as u64);
    if suma + piso > disponible as f64 {
        razones.push(fmt("Harían falta unos {}, pero el límite se ajusta a lo que tu disco permite.", &[&tamano((suma + piso) as u64)]));
    } else if usado > 0 {
        razones.push(fmt("Mail usa {} hoy; el límite deja margen para crecer.", &[&tamano(usado)]));
    }
    if s.adjunto_medio > 0 {
        razones.push(fmt("Tus adjuntos pesan {} en promedio.", &[&tamano(s.adjunto_medio)]));
    }
    if s.cuentas > 1 {
        razones.push(fmt("Con {} cuentas, ninguna puede ocupar más de la mitad del total.", &[&s.cuentas]));
    }

    // 4. Repartir: lo que cada carpeta necesita y lo que sobra, segun su peso. La suma es el total.
    let factor = if suma > 0.0 { (total as f64 * 0.85 / suma).min(1.0) } else { 0.0 };
    let resto = total as f64 - suma * factor;
    let mut general = BTreeMap::new();
    for c in Categoria::CON_LIMITE {
        let max = redondo((necesita(c) * factor + resto * peso(c)) as u64);
        let archivos = matches!(c, Categoria::Adjuntos | Categoria::Descargas);
        let mut p = Politica { max_bytes: Some(max), dias: Some(dias[&c]), limpieza: if c == Categoria::Temporales { Limpieza::Automatica } else { limpieza }, ..Default::default() };
        if archivos {
            p.max_adjunto = Some(redondo((max / 4).min(100 * MB)));
        }
        if c.de_mensajes() {
            // Lo que llega a borrarse pronto no se baja de antemano.
            p.bajar = if apretado || c == Categoria::Papelera { Bajar::Nada } else { Bajar::Texto };
        }
        general.insert(c, p);
    }
    Recomendacion { total, general, razones }
}

impl Recomendacion {
    /// Pone lo recomendado sin tocar los limites propios de cuentas, carpetas y espacios.
    pub fn aplicar(&self, r: &mut Reglas) {
        r.global = Some(self.total);
        for (c, p) in &self.general {
            let antes = r.general.get(c).cloned().unwrap_or_default();
            r.general.insert(*c, Politica { max_items: antes.max_items, historial: antes.historial, ..p.clone() });
        }
        r.revisada = true;
    }
}

/// Antigüedad en dias, sin negativos.
pub fn edad(ahora: i64, fecha: i64) -> u32 {
    ((ahora - fecha).max(0) / DIA) as u32
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn equipo(libre: u64, total: u64) -> Senales {
        Senales { disco_libre: libre * GB, disco_total: total * GB, cuentas: 1, por_dia: 20.0, dias_de_uso: 20, dias_midiendo: 30, adjunto_medio: MB, ..Default::default() }
    }
    fn r(s: &Senales) -> Recomendacion {
        recomendar(s, Limpieza::Preguntar)
    }
    fn suma(r: &Recomendacion) -> u64 {
        r.general.values().filter_map(|p| p.max_bytes).sum()
    }

    #[test]
    fn se_adapta_al_disco() {
        let (chico, medio, grande) = (r(&equipo(4, 120)), r(&equipo(60, 250)), r(&equipo(900, 2000)));
        assert!(chico.total < medio.total, "{} {}", chico.total, medio.total);
        let d = |x: &Recomendacion, c| x.general[&c].dias.unwrap();
        assert!(d(&chico, Categoria::Entrada) < d(&medio, Categoria::Entrada));
        assert!(d(&medio, Categoria::Entrada) < d(&grande, Categoria::Entrada));
        assert_eq!(chico.general[&Categoria::Entrada].bajar, Bajar::Nada);
        for x in [&chico, &medio, &grande] {
            assert!(suma(x) <= x.total, "{} > {}", suma(x), x.total);
        }
        // Nunca pide mas de lo que el disco puede dar.
        assert!(chico.total <= 4 * GB / 10);
    }

    #[test]
    fn se_adapta_al_consumo_y_las_cuentas() {
        let poco = equipo(400, 1000);
        let mut mucho = poco.clone();
        mucho.cuentas = 12;
        mucho.consumo.insert(Categoria::Adjuntos, 3 * GB);
        mucho.crecimiento.insert(Categoria::Entrada, 20.0 * MB as f64);
        let (a, b) = (r(&poco), r(&mucho));
        assert!(b.total > a.total * 3);
        assert!(b.general[&Categoria::Adjuntos].max_bytes.unwrap() > 3 * GB);
        assert!(b.general[&Categoria::Entrada].max_bytes > a.general[&Categoria::Entrada].max_bytes);
    }

    #[test]
    fn aprende_de_lo_que_se_abre() {
        let mut s = equipo(100, 500);
        s.accesos.insert(Categoria::Entrada, vec![1; 40]);
        s.accesos.insert(Categoria::Archivados, (0..40).map(|i| i * 12).collect());
        s.accesos.insert(Categoria::Enviados, vec![1; 3]); // muy pocas: no cuentan
        let x = r(&s);
        assert_eq!(x.general[&Categoria::Entrada].dias, Some(7));
        assert_eq!(x.general[&Categoria::Archivados].dias, Some(730));
        assert_eq!(x.general[&Categoria::Enviados].dias, Some(90));
        assert!(x.razones.len() >= 3);
    }

    #[test]
    fn mucho_correo_acorta_plazos() {
        let mut s = equipo(100, 500);
        let antes = r(&s).general[&Categoria::Entrada].dias;
        s.por_dia = 400.0;
        assert!(r(&s).general[&Categoria::Entrada].dias < antes);
    }

    #[test]
    fn casos_extremos() {
        for s in [Senales::default(), equipo(0, 1), equipo(100_000, 100_000)] {
            let x = r(&s);
            assert!(x.total >= 50 * MB && x.general.values().all(|p| p.dias.unwrap() >= 1));
        }
    }

    #[test]
    fn aplicar_respeta_lo_propio() {
        let mut g = Reglas::default();
        g.cuentas.insert(3, GB);
        g.general.get_mut(&Categoria::Entrada).unwrap().max_items = Some(99);
        let x = r(&equipo(100, 500));
        x.aplicar(&mut g);
        assert_eq!((g.global, g.cuentas[&3], g.general[&Categoria::Entrada].max_items, g.revisada), (Some(x.total), GB, Some(99), true));
    }
}
